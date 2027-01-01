//! Os arquivos que o `.worktreeinclude` do projeto leva para a worktree de uma tarefa (o `.env` e afins).
//!
//! O arquivo fica na raiz do checkout de onde a tarefa parte, com a sintaxe do `.gitignore` (a convenção do Claude Code).
//!
//! # Regras
//!
//! - **Só vai o que casa com um padrão e o Git ignora ali.** O versionado já está na worktree, e o que não é ignorado
//!   apareceria no diff.
//! - **O conteúdo do projeto não é confiável**: tudo passa por [`crate::nofollow`], nada sai de `.git`, nada é sobrescrito e há
//!   teto de arquivos, de bytes e de entradas visitadas.
//! - Numa pasta ignorada (`node_modules`, `target`) a busca só entra se um padrão a pede pelo caminho ([`Patterns::reach`]).
//! - **O que foi copiado nunca entra no diff, no merge nem no pull request**, mesmo que o agent mude o `.gitignore`. A lista
//!   fica em [`LIST`], na pasta de controle da worktree, e todo repositório de worktree abre por [`open`] ou [`open_from`], que
//!   os ignora só em memória. O `info/exclude` não serve: é um só para o projeto e todas as worktrees.
//! - Um commit do agent com um deles não dá para esconder: [`check_commits`] recusa levá-lo adiante.
//! - A lista é de caminhos: uma cópia que o agent faça com outro nome é trabalho dele.
//! - Nomes podem ir para o log e para a conversa; conteúdo, nunca.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::Path;

use git2::{ErrorCode, Index, ObjectType, Odb, Oid, Repository, Tree};

use super::{GitError, merge_heads, start_point};
use crate::model::TaskWorktree;
use crate::nofollow::{Dir, Kind, is_git};

pub const FILE: &str = ".worktreeinclude";
/// Na pasta de controle da worktree (`.git/worktrees/<nome>`), e sai com ela.
const LIST: &str = "agent-vision-included";

const MAX_PATTERNS_BYTES: u64 = 64 * 1024;
const MAX_LIST_BYTES: u64 = 4 * 1024 * 1024;
const MAX_FILES: usize = 1_000;
const MAX_FILE_BYTES: u64 = 10 << 20;
const MAX_TOTAL_BYTES: u64 = 100 << 20;
/// Entradas de pasta visitadas atrás dos arquivos.
const MAX_SEEN: usize = 50_000;
/// Nomes de cada lado do aviso.
const MAX_SHOWN: usize = 8;

/// O que foi para a worktree e o que ficou de fora, com o motivo. Caminhos relativos à raiz, com `/`.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Included {
    pub copied: Vec<String>,
    pub skipped: Vec<(String, String)>,
    /// A busca parou em [`MAX_SEEN`].
    pub stopped: bool,
}

impl Included {
    /// O aviso da conversa, em uma linha; `None` se não há o que contar.
    pub fn notice(&self) -> Option<String> {
        let list = |items: Vec<String>| {
            let more = items.len().saturating_sub(MAX_SHOWN);
            let shown = items.into_iter().take(MAX_SHOWN).collect::<Vec<_>>().join(", ");
            if more > 0 { format!("{shown} e mais {more}") } else { shown }
        };
        let mut parts = Vec::new();
        if !self.copied.is_empty() {
            parts.push(format!("Copiado do projeto para a worktree pelo `{FILE}`: {}.", list(self.copied.clone())));
        }
        if !self.skipped.is_empty() {
            let skipped = self.skipped.iter().map(|(path, why)| format!("{} ({why})", path.replace(char::is_control, "?"))).collect();
            parts.push(format!("Ficou de fora do `{FILE}`: {}.", list(skipped)));
        }
        if self.stopped {
            parts.push(format!("A busca pelos arquivos do `{FILE}` parou em {MAX_SEEN} entradas; pode faltar algum."));
        }
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

/// Leva para `wt`, recém-criada, os arquivos que o `.worktreeinclude` do checkout de origem pede.
pub(crate) fn copy_included(wt: &TaskWorktree) -> Result<Included, GitError> {
    copy_within(wt, MAX_FILES, MAX_FILE_BYTES, MAX_TOTAL_BYTES, MAX_SEEN)
}

fn copy_within(wt: &TaskWorktree, max_files: usize, max_file: u64, max_total: u64, max_seen: usize) -> Result<Included, GitError> {
    let mut out = Included::default();
    let root = Dir::open(Path::new(&wt.repo))?;
    let Some(text) = read_patterns(&root)? else { return Ok(out) };
    let patterns = Patterns::parse(&text)?;
    let mut found = scan(&open(&wt.repo)?, &root, &patterns, max_seen, &mut out)?;
    if found.len() > max_files {
        let over = found.split_off(max_files);
        out.skipped.extend(over.into_iter().map(|path| (path, format!("passa de {max_files} arquivos"))));
    }
    if found.is_empty() {
        return Ok(out);
    }

    // A lista vem antes: sem ela, um arquivo copiado poderia acabar no diff.
    let list = Repository::open(&wt.path)?.path().join(LIST);
    let save = |paths: &[String]| std::fs::write(&list, serde_json::to_vec(paths).map_err(io::Error::from)?);
    save(&found)?;
    let dest = Dir::open(Path::new(&wt.path))?;
    let mut total = 0;
    for path in found {
        match copy_file(&root, &dest, &path, max_file, max_total - total) {
            Ok(bytes) => {
                total += bytes;
                out.copied.push(path);
            }
            Err(Skip::TooBig) => out.skipped.push((path, format!("passa de {} MiB", max_file >> 20))),
            Err(Skip::Total) => out.skipped.push((path, format!("o total passa de {} MiB", max_total >> 20))),
            Err(Skip::Link) => out.skipped.push((path, NOT_REGULAR.into())),
            Err(Skip::Io(e)) if e.kind() == io::ErrorKind::AlreadyExists => out.skipped.push((path, "já existe na worktree".into())),
            Err(Skip::Io(e)) => out.skipped.push((path, format!("não deu para copiar: {e}"))),
        }
    }
    save(&out.copied)?;
    Ok(out)
}

const NOT_REGULAR: &str = "é um link ou não é um arquivo comum";

fn read_patterns(root: &Dir) -> Result<Option<String>, GitError> {
    let name = OsStr::new(FILE);
    match root.kind(name) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
        Ok(_) => {}
    }
    let file = root.open_regular(name)?.ok_or_else(|| GitError::Invalid(format!("o `{FILE}` {NOT_REGULAR}")))?;
    let mut bytes = Vec::new();
    file.take(MAX_PATTERNS_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PATTERNS_BYTES {
        return Err(GitError::Invalid(format!("o `{FILE}` passa de {} KiB", MAX_PATTERNS_BYTES >> 10)));
    }
    Ok(Some(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_owned()))
}

/// Regras com a sintaxe do `.gitignore`, conferidas pela libgit2 num repositório que só existe na memória.
struct Rules(Repository);

impl Rules {
    fn new<'a>(lines: impl IntoIterator<Item = &'a str>) -> Result<Self, git2::Error> {
        let repo = Repository::from_odb(Odb::new()?)?;
        // Responde por todo caminho antes do `core.excludesFile` do usuário, que não tem nada com isto.
        let mut text = String::from("!*\n");
        for line in lines {
            text.push_str(line);
            text.push('\n');
        }
        repo.add_ignore_rule(&text)?;
        Ok(Self(repo))
    }

    /// `path` com `/` no fim se for pasta. As pastas acima dele não são conferidas.
    fn matches(&self, path: &str) -> Result<bool, git2::Error> {
        self.0.is_path_ignored(path)
    }
}

struct Patterns {
    /// Sem as regras só de pasta (`x/`), que a libgit2 decidiria olhando o disco.
    files: Rules,
    dirs: Rules,
    /// As pastas no caminho de um padrão com barra: `config/chaves/*.pem` passa por `config` e `config/chaves`.
    reach: Rules,
}

impl Patterns {
    fn parse(text: &str) -> Result<Self, git2::Error> {
        let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty() && !line.starts_with('#')).collect();
        let mut reach = Vec::new();
        for line in lines.iter().filter(|line| !line.starts_with('!')) {
            let parts: Vec<&str> = line.trim().trim_matches('/').split('/').collect();
            let mut prefix = String::new();
            for part in &parts[..parts.len() - 1] {
                if *part == "**" {
                    if !prefix.is_empty() {
                        reach.push(format!("{prefix}/**"));
                    }
                    break;
                }
                prefix = format!("{prefix}/{part}");
                reach.push(prefix.clone());
            }
        }
        Ok(Self {
            files: Rules::new(lines.iter().copied().filter(|line| !line.trim_end().ends_with('/')))?,
            dirs: Rules::new(lines.iter().copied())?,
            reach: Rules::new(reach.iter().map(String::as_str))?,
        })
    }
}

/// Os arquivos ignorados pelo Git que casam com os padrões, os mais perto da raiz primeiro.
fn scan(repo: &Repository, root: &Dir, patterns: &Patterns, max_seen: usize, out: &mut Included) -> Result<Vec<String>, GitError> {
    let index = repo.index()?;
    let mut found = Vec::new();
    let mut seen = 0;
    // Caminho da pasta, se um padrão a pede inteira e se o Git a ignora.
    let mut pending = VecDeque::from([(String::new(), false, false)]);
    while let Some((at, wanted, ignored)) = pending.pop_front() {
        let entries = open_dir(root, &at).and_then(|dir| {
            // Um a mais, para saber que passou.
            let mut entries = dir.entries()?.take(max_seen - seen + 1).collect::<io::Result<Vec<_>>>()?;
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Ok(entries)
        });
        let entries = match entries {
            Ok(entries) => entries,
            Err(e) => {
                if wanted && ignored {
                    out.skipped.push((format!("{at}/"), format!("não deu para ler: {e}")));
                }
                continue;
            }
        };
        // Outro repositório dentro do projeto: o que ele ignora é assunto dele.
        if !at.is_empty() && !wanted && entries.iter().any(|(name, _)| is_git(name)) {
            continue;
        }
        for (name, kind) in entries {
            if seen == max_seen {
                out.stopped = true;
                return Ok(found);
            }
            seen += 1;
            if is_git(&name) {
                continue;
            }
            let path = |name: &str| if at.is_empty() { name.to_owned() } else { format!("{at}/{name}") };
            // Sem um nome que caiba numa linha de regra, não haveria como mantê-lo fora do diff.
            let Some(name) = name.to_str().filter(|name| !name.contains(char::is_control)) else {
                if wanted && ignored {
                    out.skipped.push((path(&name.to_string_lossy()), "nome que não dá para registrar".into()));
                }
                continue;
            };
            let path = path(name);
            let tracked = index.get_path(Path::new(&path), 0).is_some();
            if tracked {
                // Versionado, ou um submódulo.
                continue;
            }
            if kind == Kind::Dir {
                let dir = format!("{path}/");
                let wanted = wanted || patterns.dirs.matches(&dir)?;
                let ignored = ignored || repo.is_path_ignored(&dir)?;
                if !ignored || wanted || patterns.reach.matches(&dir)? {
                    pending.push_back((path, wanted, ignored));
                }
            } else if (wanted || patterns.files.matches(&path)?) && (ignored || repo.is_path_ignored(&path)?) {
                if kind == Kind::File {
                    found.push(path);
                } else {
                    out.skipped.push((path, NOT_REGULAR.into()));
                }
            }
        }
    }
    Ok(found)
}

fn open_dir(root: &Dir, path: &str) -> io::Result<Dir> {
    let mut dir = root.try_clone()?;
    for part in path.split('/').filter(|part| !part.is_empty()) {
        dir = dir.open_dir(OsStr::new(part))?;
    }
    Ok(dir)
}

enum Skip {
    TooBig,
    Total,
    Link,
    Io(io::Error),
}

impl From<io::Error> for Skip {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Copia `path` de `from` para `to`, com as permissões dele e as das pastas que faltavam. Devolve os bytes.
fn copy_file(from: &Dir, to: &Dir, path: &str, max_file: u64, left: u64) -> Result<u64, Skip> {
    let (dirs, name) = path.rsplit_once('/').unwrap_or(("", path));
    let name = OsStr::new(name);
    let mut file = open_dir(from, dirs)?.open_regular(name)?.ok_or(Skip::Link)?;
    let meta = file.metadata()?;
    let check = |bytes: u64| if bytes > max_file { Err(Skip::TooBig) } else if bytes > left { Err(Skip::Total) } else { Ok(bytes) };
    check(meta.len())?;

    let (mut source, mut dest) = (from.try_clone()?, to.try_clone()?);
    for part in dirs.split('/').filter(|part| !part.is_empty()).map(OsStr::new) {
        source = source.open_dir(part)?;
        dest = match dest.open_dir(part) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                dest.create_dir(part)?;
                let created = dest.open_dir(part)?;
                created.copy_dir_permissions(&source)?;
                created
            }
            other => other?,
        };
    }
    // Só do dono até ter o conteúdo e as permissões do original.
    let mut copy = dest.create_new(name)?;
    let done = io::copy(&mut (&mut file).take(max_file.min(left) + 1), &mut copy)
        .map_err(Skip::from)
        // O arquivo pode ter crescido desde a conferência.
        .and_then(check)
        .and_then(|bytes| Dir::copy_permissions(&copy, &meta).map(|()| bytes).map_err(Skip::from));
    drop(copy);
    if done.is_err() {
        let _ = dest.remove_file(name);
    }
    done
}

/// Os arquivos copiados para a worktree de `repo`; vazio fora de uma. Uma lista ilegível é erro: sem ela, um segredo
/// passaria por trabalho da tarefa.
fn listed(repo: &Repository) -> Result<Vec<String>, git2::Error> {
    if !repo.is_worktree() {
        return Ok(Vec::new());
    }
    let read = || -> io::Result<Vec<String>> {
        let file = match std::fs::File::open(repo.path().join(LIST)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            other => other?,
        };
        let mut bytes = Vec::new();
        file.take(MAX_LIST_BYTES).read_to_end(&mut bytes)?;
        Ok(serde_json::from_slice(&bytes)?)
    };
    read().map_err(|e| git2::Error::from_str(&format!("a lista dos arquivos copiados pelo `{FILE}` está ilegível: {e}")))
}

/// A regra do `.gitignore` que casa só com `path`.
fn rule(path: &str) -> String {
    let mut rule = String::from("/");
    for c in path.chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']' | ' ') {
            rule.push('\\');
        }
        rule.push(c);
    }
    rule
}

/// Os copiados que as leituras de `repo` não mostram: fica o que `tree` já versiona.
fn hidden(repo: &Repository, tree: Option<&Tree<'_>>) -> Result<Vec<String>, git2::Error> {
    let mut paths = listed(repo)?;
    // Uma pasta no lugar do arquivo é trabalho do agent, e a regra esconderia tudo dentro dela.
    let is_dir = |path: &str| repo.workdir().is_some_and(|dir| dir.join(path).symlink_metadata().is_ok_and(|m| m.is_dir()));
    paths.retain(|path| tree.is_none_or(|tree| tree.get_path(Path::new(path)).is_err()) && !is_dir(path));
    Ok(paths)
}

fn unstage(index: &mut Index, paths: &[String]) -> Result<(), git2::Error> {
    for path in paths.iter().map(Path::new) {
        if index.get_path(path, 0).is_some() {
            index.remove(path, 0)?;
        }
    }
    Ok(())
}

/// Tira os arquivos copiados de toda leitura feita por `repo`, só em memória.
fn hide(repo: &Repository, tree: Option<&Tree<'_>>) -> Result<(), git2::Error> {
    let hidden = hidden(repo, tree)?;
    if hidden.is_empty() {
        return Ok(());
    }
    // As regras internas da libgit2 vêm antes das de qualquer `.gitignore`, até de um `!.env`.
    let rules: Vec<String> = hidden.iter().map(|path| rule(path)).collect();
    repo.add_ignore_rule(&(rules.join("\n") + "\n"))?;
    // E o que o agent já pôs no índice (`git add -f`).
    unstage(&mut repo.index()?, &hidden)
}

/// Lê a árvore do último commit em `index`, sem os copiados que o agent versionou depois de `start`.
pub(super) fn read_head(repo: &Repository, index: &mut Index, start: Oid) -> Result<(), git2::Error> {
    index.read_tree(&repo.head()?.peel_to_tree()?)?;
    unstage(index, &hidden(repo, Some(&repo.find_commit(start)?.tree()?))?)
}

/// [`hide`] num repositório já aberto: fica o que o último commit versiona.
pub(crate) fn hide_included(repo: &Repository) -> Result<(), git2::Error> {
    let head = match repo.head().and_then(|head| head.peel_to_tree()) {
        Ok(tree) => Some(tree),
        Err(e) if matches!(e.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => None,
        Err(e) => return Err(e),
    };
    hide(repo, head.as_ref())
}

/// Abre a worktree de uma tarefa sem os arquivos copiados para ela.
pub(crate) fn open(path: impl AsRef<Path>) -> Result<Repository, git2::Error> {
    let repo = Repository::open(path)?;
    hide_included(&repo)?;
    Ok(repo)
}

/// Como [`open`], para comparar com o commit `start`: esconde também o que o agent versionou depois dele.
pub(crate) fn open_from(path: impl AsRef<Path>, start: Oid) -> Result<Repository, git2::Error> {
    let repo = Repository::open(path)?;
    hide(&repo, Some(&repo.find_commit(start)?.tree()?))?;
    Ok(repo)
}

/// Recusa levar adiante os commits da tarefa se algum tem um arquivo copiado: mesmo apagado depois, ele ficaria no histórico.
/// Conta também o outro lado de um `git merge` sem commit, que vira pai do que o daemon grava. O commit de antes da worktree não
/// é da tarefa: uma branch antiga pode ter versionado um arquivo com esse nome.
pub(super) fn check_commits(repo: &Repository, wt: &TaskWorktree) -> Result<(), GitError> {
    let listed = listed(repo)?;
    if listed.is_empty() {
        return Ok(());
    }
    // O que já é do projeto não veio da tarefa.
    let project = Repository::open(&wt.repo)?;
    let project = super::receiver(&project, wt).ok().and_then(|into| into.head.target());
    let known: Vec<_> = [Oid::from_str(&wt.base).ok(), start_point(wt).ok(), project]
        .into_iter()
        .flatten()
        .filter_map(|id| repo.find_commit(id).ok())
        .collect();
    // Sem a hora, confere todos.
    let made = std::fs::metadata(repo.path().join(LIST)).and_then(|m| m.modified()).ok();
    let made = made.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |at| at.as_secs() as i64);
    let mut walk = repo.revwalk()?;
    walk.push_head()?;
    for commit in merge_heads(repo)? {
        walk.push(commit.id())?;
    }
    for commit in &known {
        walk.hide(commit.id())?;
    }
    let trees = known.iter().map(|commit| commit.tree()).collect::<Result<Vec<_>, _>>()?;
    let listed: Vec<&Path> = listed.iter().map(Path::new).filter(|path| !trees.iter().any(|tree| tree.get_path(path).is_ok())).collect();
    for id in walk {
        let commit = repo.find_commit(id?)?;
        if commit.time().seconds() < made {
            continue;
        }
        let tree = commit.tree()?;
        let has = |path: &&&Path| tree.get_path(path).is_ok_and(|entry| entry.kind() != Some(ObjectType::Tree));
        if let Some(path) = listed.iter().find(has) {
            return Err(GitError::Invalid(format!(
                "um commit da tarefa tem {}, copiado do projeto pelo `{FILE}` e que não deve sair da sua máquina. Continue a tarefa pedindo ao agent \
                 para tirá-lo do histórico da branch (refazer os commits sem ele)",
                path.display()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{carry, commit_work, contains_work, create_worktree, merge, merge_check, patch, review, review_since, snapshot, snapshot_tree};

    struct Scene {
        _dir: tempfile::TempDir,
        root: std::path::PathBuf,
        wts: std::path::PathBuf,
    }

    impl Scene {
        /// Um projeto com estes arquivos, os de `tracked` num commit.
        fn new(tracked: &[(&str, &str)], loose: &[(&str, &str)]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let base = crate::paths::canonicalize(dir.path()).unwrap();
            let scene = Self { _dir: dir, root: base.join("projeto"), wts: base.join("wt") };
            let repo = Repository::init(&scene.root).unwrap();
            // No Windows o git trocaria o fim de linha ao criar a worktree.
            repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
            for (path, text) in tracked {
                put(&scene.root, path, text);
            }
            commit(&repo, "início");
            for (path, text) in loose {
                put(&scene.root, path, text);
            }
            scene
        }

        fn worktree(&self, id: &str) -> TaskWorktree {
            create_worktree(&self.root, &self.wts.join(id), id).unwrap()
        }

        /// A worktree de uma tarefa com o `.env` copiado.
        fn with_env() -> (Self, TaskWorktree) {
            let scene = Self::new(&[(".gitignore", ".env\n"), (FILE, ".env\n"), ("a.txt", "a\n")], &[(".env", "SEGREDO=1\n")]);
            let wt = scene.worktree("a");
            assert_eq!(copy_included(&wt).unwrap().copied, [".env"]);
            (scene, wt)
        }
    }

    fn put(root: &Path, path: &str, text: &str) {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Um commit com tudo o que o Git não ignora, como o do agent: sem passar pelo [`open`].
    fn commit(repo: &Repository, message: &str) -> Oid {
        let mut index = repo.index().unwrap();
        index.add_all(["*"], git2::IndexAddOption::DEFAULT, None).unwrap();
        index.update_all(["*"], None).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
        let parent = repo.head().ok().map(|head| head.peel_to_commit().unwrap());
        repo.commit(Some("HEAD"), &who, &who, message, &tree, &parent.iter().collect::<Vec<_>>()).unwrap()
    }

    fn has(wt: &TaskWorktree, path: &str) -> bool {
        Path::new(&wt.path).join(path).symlink_metadata().is_ok()
    }

    fn paths(review: crate::git::TaskReview) -> Vec<String> {
        review.files.into_iter().map(|file| file.path).collect()
    }

    #[test]
    fn copia_so_o_ignorado_que_casa_com_um_padrao() {
        let scene = Scene::new(
            &[(".gitignore", ".env*\nconfig/\nsegredos/\n*.log\n"), ("versionado.txt", "v\n")],
            &[
                (FILE, "# comentário\n\n.env*\n!.env.velho\nversionado.txt\nnovo.txt\nconfig/chaves/*.pem\nsegredos/\n"),
                (".env", "A=1\n"), (".env.velho", "x"), ("app/.env.local", "B=2\n"), ("novo.txt", "n\n"), ("x.log", "x"),
                ("config/chaves/a.pem", "a"), ("config/chaves/a.txt", "a"), ("config/outra/b.pem", "b"),
                ("segredos/fundo/c", "c"), ("segredos/.git/config", "não"),
            ],
        );
        std::fs::write(scene.root.join("versionado.txt"), "mudou\n").unwrap();
        let wt = scene.worktree("a");
        let included = copy_included(&wt).unwrap();
        assert_eq!(included.copied, [".env", "app/.env.local", "config/chaves/a.pem", "segredos/fundo/c"]);
        assert_eq!(included.skipped, []);
        assert_eq!(std::fs::read_to_string(Path::new(&wt.path).join("app/.env.local")).unwrap(), "B=2\n");
        for path in ["novo.txt", "x.log", ".env.velho", "config/chaves/a.txt", "config/outra", "segredos/.git", FILE] {
            assert!(!has(&wt, path), "{path}");
        }
        assert_eq!(std::fs::read_to_string(Path::new(&wt.path).join("versionado.txt")).unwrap(), "v\n");
        assert_eq!(included.notice().unwrap(), "Copiado do projeto para a worktree pelo `.worktreeinclude`: .env, app/.env.local, config/chaves/a.pem, segredos/fundo/c.");
        assert_eq!(paths(review(&wt).unwrap()), [""; 0]);
    }

    #[test]
    fn sem_o_arquivo_nada_muda() {
        let scene = Scene::new(&[(".gitignore", ".env\n")], &[(".env", "A=1\n")]);
        let wt = scene.worktree("a");
        let included = copy_included(&wt).unwrap();
        assert_eq!((included.notice(), has(&wt, ".env")), (None, false));
        assert!(!Repository::open(&wt.path).unwrap().path().join(LIST).exists());
    }

    #[test]
    fn padrao_solto_nao_entra_em_pasta_ignorada() {
        let loose = [("node_modules/p/.env", "x"), ("target/.env", "x"), (".env", "A"), (FILE, ".env\n**/chave\n"), ("target/chave", "x")];
        let scene = Scene::new(&[(".gitignore", "node_modules/\ntarget/\n.env\n")], &loose);
        assert_eq!(copy_included(&scene.worktree("a")).unwrap().copied, [".env"]);
        // Pedida pelo nome, a pasta vai.
        put(&scene.root, FILE, "target/\n");
        assert_eq!(copy_included(&scene.worktree("b")).unwrap().copied, ["target/.env", "target/chave"]);
    }

    #[test]
    fn respeita_os_tetos_e_diz_o_que_ficou_de_fora() {
        let scene = Scene::new(&[(".gitignore", "s/\n"), (FILE, "s/\n")], &[("s/a", "1234"), ("s/b", "123456789"), ("s/c", "1234"), ("s/d", "1"), ("s/e", "1")]);
        let wt = scene.worktree("a");
        let included = copy_within(&wt, 4, 8, 6, 100).unwrap();
        assert_eq!(included.copied, ["s/a", "s/d"]);
        let skipped: Vec<_> = included.skipped.iter().map(|(path, why)| (path.as_str(), why.as_str())).collect();
        assert_eq!(skipped, [("s/e", "passa de 4 arquivos"), ("s/b", "passa de 0 MiB"), ("s/c", "o total passa de 0 MiB")]);
        assert!(!has(&wt, "s/b") && !has(&wt, "s/c") && !has(&wt, "s/e"));

        let included = copy_within(&scene.worktree("b"), 10, 100, 100, 5).unwrap();
        assert!(included.stopped && included.copied.len() < 5, "{included:?}");
        assert!(included.notice().unwrap().contains("parou em"));
    }

    #[test]
    fn nao_sobrescreve_o_que_ja_esta_na_worktree() {
        let scene = Scene::new(&[(FILE, ".env\n"), (".env", "do commit\n")], &[]);
        // Saiu do índice sem um commit: ali o Git já o ignora, e a worktree ainda o recebe do HEAD.
        let repo = Repository::open(&scene.root).unwrap();
        let mut index = repo.index().unwrap();
        index.remove(Path::new(".env"), 0).unwrap();
        index.write().unwrap();
        put(&scene.root, ".gitignore", ".env\n");
        put(&scene.root, ".env", "do projeto\n");
        let wt = scene.worktree("a");
        let included = copy_included(&wt).unwrap();
        assert_eq!((included.copied.len(), &included.skipped[..]), (0, &[(".env".to_owned(), "já existe na worktree".to_owned())][..]));
        assert_eq!(std::fs::read_to_string(Path::new(&wt.path).join(".env")).unwrap(), "do commit\n");
        // E continua sendo um arquivo versionado como os outros.
        put(Path::new(&wt.path), ".env", "do agent\n");
        assert_eq!(paths(review(&wt).unwrap()), [".env"]);
    }

    #[cfg(unix)]
    #[test]
    fn nao_segue_link_na_origem_nem_no_destino_e_mantem_as_permissoes() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let scene = Scene::new(
            &[(".gitignore", ".env*\n/pasta\n/ligada\nroda.sh\nfechada/\n"), ("ajuda/x", "x")],
            &[(FILE, ".env*\npasta/\nligada\nroda.sh\nfechada/\n"), (".env", "A=1\n"), ("roda.sh", "#!/bin/sh\n"), ("pasta/.env", "B=1\n"), ("fechada/k", "k")],
        );
        let outside = scene.wts.with_file_name("fora");
        put(&outside, "segredo", "fora do projeto");
        symlink(outside.join("segredo"), scene.root.join(".env.link")).unwrap();
        symlink(&outside, scene.root.join("ligada")).unwrap();
        let mode = |path: &Path, mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        mode(&scene.root.join(".env"), 0o600);
        mode(&scene.root.join("roda.sh"), 0o750);
        mode(&scene.root.join("fechada"), 0o700);

        let wt = scene.worktree("a");
        // Na worktree, a pasta do destino leva para fora.
        symlink(&outside, Path::new(&wt.path).join("pasta")).unwrap();
        let included = copy_included(&wt).unwrap();
        assert_eq!(included.copied, [".env", "roda.sh", "fechada/k"]);
        let skipped: Vec<_> = included.skipped.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(skipped, [".env.link", "ligada", "pasta/.env"]);
        assert!(!has(&wt, ".env.link") && !outside.join(".env").exists());
        let mode_of = |path: &str| Path::new(&wt.path).join(path).metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!((mode_of(".env"), mode_of("roda.sh"), mode_of("fechada")), (0o600, 0o750, 0o700));

        std::fs::remove_file(scene.root.join(FILE)).unwrap();
        symlink(outside.join("segredo"), scene.root.join(FILE)).unwrap();
        assert!(matches!(copy_included(&scene.worktree("b")), Err(GitError::Invalid(_))));
    }

    #[test]
    fn copiado_nao_aparece_mesmo_com_o_gitignore_mudado() {
        let (scene, mut wt) = Scene::with_env();
        let dir = Path::new(&wt.path).to_owned();
        let before = snapshot_tree(&wt).unwrap();
        wt.turn_base_tree = Some(before.clone());
        std::fs::write(dir.join(".gitignore"), "!.env\n").unwrap();
        put(&dir, "novo.txt", "n\n");
        // Nem com ele no índice.
        let raw = Repository::open(&dir).unwrap();
        let mut index = raw.index().unwrap();
        index.add_path(Path::new(".env")).unwrap();
        index.write().unwrap();
        drop((index, raw));

        let expected = [".gitignore", "novo.txt"];
        assert_eq!(paths(review(&wt).unwrap()), expected);
        assert_eq!(paths(review_since(&wt, &before).unwrap()), expected);
        assert!(!String::from_utf8(patch(&wt).unwrap()).unwrap().contains("SEGREDO"));
        assert_eq!(merge_check(&wt).unwrap().paths, expected);
        let (info, changes) = crate::git::context_status(&dir, 10).unwrap().unwrap();
        assert_eq!((info.untracked, changes.entries.len()), (1, 2), "{:?}", changes.entries);
        let start = Oid::from_str(&wt.base).unwrap();
        let published: Vec<_> = crate::bots::publish::changed_files(&wt, start).unwrap().into_iter().map(|file| file.path).collect();
        assert_eq!(published, expected);

        let stamp = snapshot(&wt.path).unwrap();
        let commit = crate::git::merge_checked(&wt, "trabalho", Some(&stamp)).unwrap();
        let project = Repository::open(&scene.root).unwrap();
        let tree = project.find_commit(commit).unwrap().tree().unwrap();
        assert!(tree.get_path(Path::new(".env")).is_err() && tree.get_path(Path::new("novo.txt")).is_ok());
        assert_eq!(std::fs::read_to_string(scene.root.join(".env")).unwrap(), "SEGREDO=1\n");
    }

    #[test]
    fn commit_do_agent_com_um_copiado_nao_e_mesclado() {
        let (scene, wt) = Scene::with_env();
        let dir = Path::new(&wt.path);
        std::fs::write(dir.join(".gitignore"), "").unwrap();
        let raw = Repository::open(dir).unwrap();
        commit(&raw, "com o .env");
        assert_eq!(paths(review(&wt).unwrap()), [".gitignore"]);
        // Apagado depois, ele continua no histórico que o merge levaria.
        std::fs::remove_file(dir.join(".env")).unwrap();
        commit(&raw, "sem o .env");
        let refused = |result: Result<(), GitError>| {
            let text = result.unwrap_err().to_string();
            assert!(text.contains(".env") && !text.contains("SEGREDO"), "{text}");
        };
        refused(merge(&wt, "trabalho").map(drop));
        refused(merge_check(&wt).map(drop));
        refused(commit_work(&wt, "trabalho"));
        let other = scene.worktree("b");
        refused(carry(&wt, &other, "trabalho"));
        refused(contains_work(&other, &wt).map(drop));

        // Refeitos sem ele, os commits seguem.
        let base = raw.find_object(Oid::from_str(&wt.base).unwrap(), None).unwrap();
        raw.reset(&base, git2::ResetType::Soft, None).unwrap();
        merge(&wt, "trabalho").unwrap();
    }

    /// Um commit com a árvore de `parent` e estas mudanças (`None` apaga), sem mexer em branch nenhuma.
    fn commit_on(repo: &Repository, parent: Oid, changes: &[(&str, Option<&str>)], at: i64) -> Oid {
        let parent = repo.find_commit(parent).unwrap();
        let base = parent.tree().unwrap();
        let mut tree = repo.treebuilder(Some(&base)).unwrap();
        for (path, text) in changes {
            match text {
                Some(text) => drop(tree.insert(path, repo.blob(text.as_bytes()).unwrap(), 0o100644).unwrap()),
                None => tree.remove(path).unwrap(),
            }
        }
        let tree = repo.find_tree(tree.write().unwrap()).unwrap();
        let who = git2::Signature::new("Teste", "teste@example.com", &git2::Time::new(at, 0)).unwrap();
        repo.commit(None, &who, &who, "outro lado", &tree, &[&parent]).unwrap()
    }

    fn start_merge(repo: &Repository, theirs: Oid) {
        repo.merge(&[&repo.find_annotated_commit(theirs).unwrap()], None, None).unwrap();
    }

    #[test]
    fn copiado_no_outro_lado_de_um_merge_sem_commit_nao_e_mesclado() {
        let (_scene, wt) = Scene::with_env();
        let raw = Repository::open(&wt.path).unwrap();
        let now = chrono::Utc::now().timestamp() + 1;
        let leaked = commit_on(&raw, Oid::from_str(&wt.base).unwrap(), &[(".env", Some("SEGREDO=1\n")), ("l.txt", Some("l\n"))], now);
        start_merge(&raw, commit_on(&raw, leaked, &[(".env", None)], now));
        assert!(paths(review(&wt).unwrap()).contains(&"l.txt".to_owned()));
        for refused in [merge_check(&wt).map(drop), merge(&wt, "trabalho").map(drop), commit_work(&wt, "trabalho")] {
            assert!(refused.unwrap_err().to_string().contains(".env"));
        }
    }

    #[test]
    fn copiado_num_commit_nao_aparece_no_diff_do_turno_com_um_merge_em_conflito() {
        let (_scene, wt) = Scene::with_env();
        let before = snapshot_tree(&wt).unwrap();
        let dir = Path::new(&wt.path);
        let raw = Repository::open(dir).unwrap();
        put(dir, ".gitignore", "");
        put(dir, "a.txt", "meu\n");
        commit(&raw, "com o .env");
        start_merge(&raw, commit_on(&raw, Oid::from_str(&wt.base).unwrap(), &[("a.txt", Some("deles\n"))], chrono::Utc::now().timestamp()));
        assert!(raw.index().unwrap().has_conflicts());
        assert_eq!(paths(review_since(&wt, &before).unwrap()), [".gitignore", "a.txt"]);
    }

    #[test]
    fn branch_antiga_que_versionava_o_arquivo_pode_ser_mesclada() {
        let scene = Scene::new(&[(".env", "ANTIGO=1\n"), ("a.txt", "a\n")], &[]);
        let project = Repository::open(&scene.root).unwrap();
        let old = commit_on(&project, project.head().unwrap().target().unwrap(), &[("antigo.txt", Some("x\n"))], 1_000_000_000);
        std::fs::remove_file(scene.root.join(".env")).unwrap();
        put(&scene.root, ".gitignore", ".env\n");
        put(&scene.root, FILE, ".env\n");
        commit(&project, "tira o .env");
        put(&scene.root, ".env", "SEGREDO=1\n");
        let wt = scene.worktree("a");
        assert_eq!(copy_included(&wt).unwrap().copied, [".env"]);
        start_merge(&Repository::open(&wt.path).unwrap(), old);
        assert_eq!(paths(review(&wt).unwrap()), ["antigo.txt"]);
        let tree = project.find_commit(merge(&wt, "trabalho").unwrap()).unwrap().tree().unwrap();
        assert!(tree.get_path(Path::new(".env")).is_err() && tree.get_path(Path::new("antigo.txt")).is_ok());
    }

    #[test]
    fn pasta_no_lugar_de_um_copiado_e_trabalho_do_agent() {
        let (scene, wt) = Scene::with_env();
        let dir = Path::new(&wt.path);
        std::fs::remove_file(dir.join(".env")).unwrap();
        put(dir, ".gitignore", "");
        put(dir, ".env/novo.txt", "n\n");
        assert_eq!(paths(review(&wt).unwrap()), [".env/novo.txt", ".gitignore"]);
        std::fs::remove_file(scene.root.join(".env")).unwrap();
        merge(&wt, "trabalho").unwrap();
        assert_eq!(std::fs::read_to_string(scene.root.join(".env/novo.txt")).unwrap(), "n\n");
    }

    #[test]
    fn worktree_cadastrada_como_projeto_tambem_nao_mostra_o_copiado() {
        let (_scene, wt) = Scene::with_env();
        let dir = Path::new(&wt.path);
        put(dir, ".gitignore", "");
        assert_eq!(paths(crate::git::working_changes(dir).unwrap().unwrap()), [".gitignore"]);
        assert!(!crate::git::file_index(dir).unwrap().0.contains(&".env".to_owned()));
        let (status, _) = crate::git::file_status(dir).unwrap().unwrap();
        assert_eq!(status.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), [".gitignore"]);
    }

    #[test]
    fn worktree_de_subtarefa_recebe_da_do_pai() {
        let (scene, wt) = Scene::with_env();
        std::fs::write(Path::new(&wt.path).join(".gitignore"), "").unwrap();
        std::fs::write(Path::new(&wt.path).join(".env"), "DO_PAI=1\n").unwrap();
        let child = create_worktree(Path::new(&wt.dir), &scene.wts.join("filha"), "filha").unwrap();
        assert_eq!(copy_included(&child).unwrap().copied, [".env"]);
        assert_eq!(std::fs::read_to_string(Path::new(&child.path).join(".env")).unwrap(), "DO_PAI=1\n");
        put(Path::new(&child.path), "b.txt", "b\n");
        merge(&child, "da filha").unwrap();
        assert_eq!(std::fs::read_to_string(Path::new(&wt.path).join(".env")).unwrap(), "DO_PAI=1\n");
    }

    #[test]
    fn nome_com_curinga_e_espaco_tambem_fica_de_fora_do_diff() {
        let (name, near) = ("a[1] b c.env", "a1 b c.env");
        let scene = Scene::new(&[(".gitignore", "*.env\n"), (FILE, "*.env\n")], &[(name, "x")]);
        let wt = scene.worktree("a");
        assert_eq!(copy_included(&wt).unwrap().copied, [name]);
        std::fs::write(Path::new(&wt.path).join(".gitignore"), "").unwrap();
        put(Path::new(&wt.path), near, "do agent");
        assert_eq!(paths(review(&wt).unwrap()), [".gitignore", near]);
    }

    #[test]
    fn lista_ilegivel_e_erro_em_vez_de_vazar() {
        let (_scene, wt) = Scene::with_env();
        std::fs::write(Repository::open(&wt.path).unwrap().path().join(LIST), "{").unwrap();
        assert!(review(&wt).is_err());
    }
}
