//! O histórico como grafo: commits com os pais e as branches que apontam para eles, e os arquivos de um commit.
//!
//! Só dados; quem desenha as trilhas é a tela. As pontas têm um resumo ([`History::tips`]): quem consulta de tempos em tempos manda o
//! último que viu, e sem mudança nada é percorrido.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use chrono::{DateTime, TimeZone, Utc};
use git2::{BranchType, Commit, Delta, DiffFindOptions, ErrorCode, Oid, Repository, Sort};
use serde::Serialize;

use super::{FileStatus, GitError, diff_options};

/// Mais que isso num pedido, e a tela já não é de ler.
pub const MAX_COMMITS: usize = 2000;
/// Arquivos de um commit na resposta.
const MAX_FILES: usize = 2000;
/// Acima disso, procurar renomeados compara arquivos demais.
const RENAMES_UP_TO: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// A branch atual, a remota que ela acompanha e a principal do remoto.
    Current,
    /// Todas as branches, locais e remotas.
    All,
}

#[derive(Debug, Serialize)]
pub struct History {
    /// Resumo das pontas e do pedido. Igual ao que o cliente tem: nada mudou.
    pub tips: String,
    /// Branch atual; `None` com HEAD destacado.
    pub branch: Option<String>,
    /// Commit do HEAD; `None` num repositório sem commits.
    pub head: Option<String>,
    /// Remota que a branch atual acompanha, como `origin/main`.
    pub upstream: Option<String>,
    /// Branch principal do remoto, como `origin/develop`.
    pub base: Option<String>,
    /// `None` quando o cliente já tem este estado.
    pub commits: Option<Vec<GraphCommit>>,
    /// Há commits mais antigos que o limite.
    pub more: bool,
}

#[derive(Debug, Serialize)]
pub struct GraphCommit {
    pub id: String,
    pub parents: Vec<String>,
    pub summary: String,
    pub author: String,
    pub time: DateTime<Utc>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<GraphRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GraphRef {
    pub name: String,
    /// `branch`, `remote` ou `tag`.
    pub kind: &'static str,
}

#[derive(Debug, Serialize)]
pub struct CommitDetail {
    pub id: String,
    pub parents: Vec<String>,
    /// A mensagem inteira.
    pub message: String,
    pub author: String,
    pub email: String,
    pub time: DateTime<Utc>,
    /// Mudados em relação ao primeiro pai, relativos à pasta do projeto. O que o commit mudou fora dela não vem.
    pub files: Vec<FileStatus>,
    pub truncated: bool,
}

/// O repositório de `path`, sem subir até a pasta pessoal (como [`super::inspect`]).
fn open(path: &Path) -> anyhow::Result<Option<Repository>> {
    match Repository::open_ext(path, git2::RepositoryOpenFlags::empty(), crate::paths::home().as_deref()) {
        Ok(repo) => Ok(Some(repo)),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// O histórico a partir das pontas de `scope`, do mais novo ao mais velho e com todo filho antes dos pais. `None` fora do git.
pub fn history(path: &Path, scope: Scope, limit: usize, known: Option<&str>) -> anyhow::Result<Option<History>> {
    let Some(repo) = open(path)? else { return Ok(None) };
    let limit = limit.clamp(1, MAX_COMMITS);
    let head = match repo.head() {
        Ok(head) => Some(head),
        Err(e) if matches!(e.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => None,
        Err(e) => return Err(e.into()),
    };
    let branch = super::branch_name(&repo);
    let head = head.and_then(|h| h.peel_to_commit().ok()).map(|c| c.id());
    let upstream = branch
        .as_deref()
        .and_then(|name| repo.find_branch(name, BranchType::Local).ok()?.upstream().ok()?.name().ok().map(str::to_owned));

    let mut refs: BTreeMap<Oid, Vec<GraphRef>> = BTreeMap::new();
    let mut remotes = BTreeMap::new();
    let mut tips = Vec::new();
    for reference in repo.references()?.flatten() {
        let Ok(full) = reference.name() else { continue };
        let (kind, name) = if let Some(name) = full.strip_prefix("refs/heads/") {
            ("branch", name)
        } else if let Some(name) = full.strip_prefix("refs/remotes/") {
            ("remote", name)
        } else if let Some(name) = full.strip_prefix("refs/tags/") {
            ("tag", name)
        } else {
            continue;
        };
        // `origin/HEAD` é um apelido, e não outra branch.
        if kind == "remote" && name.ends_with("/HEAD") {
            continue;
        }
        let Ok(commit) = reference.peel_to_commit() else { continue };
        refs.entry(commit.id()).or_default().push(GraphRef { name: name.to_owned(), kind });
        if kind == "remote" {
            remotes.insert(name.to_owned(), commit.id());
        }
        if kind != "tag" && scope == Scope::All {
            tips.push(commit.id());
        }
    }
    let base = main_branch(&repo, upstream.as_deref(), &remotes);
    tips.extend(head);
    tips.extend([&upstream, &base].into_iter().flatten().filter_map(|name| remotes.get(name)).copied());

    let mut hasher = DefaultHasher::new();
    (scope, limit, &branch, head, &upstream, &base).hash(&mut hasher);
    for (id, names) in &refs {
        (id, names.iter().map(|r| (&r.name, r.kind)).collect::<Vec<_>>()).hash(&mut hasher);
    }
    let summary = format!("{:016x}", hasher.finish());
    let mut out = History { tips: summary, branch, head: head.map(|id| id.to_string()), upstream, base, commits: None, more: false };
    if known == Some(out.tips.as_str()) {
        return Ok(Some(out));
    }

    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
    for tip in tips {
        walk.push(tip)?;
    }
    let mut commits = Vec::new();
    for id in walk {
        // Num clone raso, os pais do último commit não estão no disco: o histórico acaba ali.
        let Ok(commit) = id.and_then(|id| repo.find_commit(id)) else { break };
        if commits.len() == limit {
            out.more = true;
            break;
        }
        commits.push(GraphCommit {
            id: commit.id().to_string(),
            parents: commit.parent_ids().map(|id| id.to_string()).collect(),
            summary: commit.summary_bytes().map(lossy).unwrap_or_default(),
            author: lossy(commit.author().name_bytes()),
            time: time(&commit),
            refs: refs.remove(&commit.id()).unwrap_or_default(),
        });
    }
    out.commits = Some(commits);
    Ok(Some(out))
}

/// A branch principal do remoto: a que ele declara (`origin/HEAD`) ou a primeira das de costume.
fn main_branch(repo: &Repository, upstream: Option<&str>, remotes: &BTreeMap<String, Oid>) -> Option<String> {
    let remote = upstream.and_then(|name| name.split_once('/')).map_or("origin", |(remote, _)| remote);
    let declared = repo
        .find_reference(&format!("refs/remotes/{remote}/HEAD"))
        .ok()
        .and_then(|r| r.symbolic_target().ok().flatten().and_then(|t| t.strip_prefix("refs/remotes/")).map(str::to_owned));
    declared
        .into_iter()
        .chain(["main", "master", "develop"].map(|name| format!("{remote}/{name}")))
        .find(|name| remotes.contains_key(name))
}

/// Um texto do git, que pode ter sido gravado em outra codificação (ISO-8859-1 nos repositórios antigos).
fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn time(commit: &Commit<'_>) -> DateTime<Utc> {
    Utc.timestamp_opt(commit.time().seconds(), 0).single().unwrap_or_default()
}

/// Um commit do repositório de `path`: a mensagem e os nomes do que ele mudou, sem o texto. `None` fora do git.
/// `id` é o hash inteiro: vem de fora e não pode virar uma expressão do `revparse`.
pub fn commit_detail(path: &Path, id: &str) -> Result<Option<CommitDetail>, GitError> {
    if id.len() != 40 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(GitError::Invalid("informe o hash inteiro do commit".into()));
    }
    let Some(repo) = open(path)? else { return Ok(None) };
    let commit = match repo.find_commit(Oid::from_str(id)?) {
        Ok(commit) => commit,
        Err(e) if e.code() == ErrorCode::NotFound => return Err(GitError::Invalid("esse commit não está neste repositório".into())),
        Err(e) => return Err(e.into()),
    };
    let prefix = match repo.workdir() {
        Some(root) => {
            let (root, path) = (crate::paths::canonicalize(root)?, crate::paths::canonicalize(path)?);
            path.strip_prefix(root).map(crate::paths::to_slash).unwrap_or_default()
        }
        None => String::new(),
    };
    let prefix = if prefix.is_empty() { prefix } else { format!("{prefix}/") };
    let mut options = diff_options();
    if !prefix.is_empty() {
        options.pathspec(&prefix)?.disable_pathspec_match(true);
    }
    let parent = commit.parent(0).ok().map(|p| p.tree()).transpose()?;
    let mut diff = repo.diff_tree_to_tree(parent.as_ref(), Some(&commit.tree()?), Some(&mut options))?;
    if diff.deltas().len() <= RENAMES_UP_TO {
        diff.find_similar(Some(DiffFindOptions::new().renames(true)))?;
    }
    let total = diff.deltas().len();
    let files = diff
        .deltas()
        .take(MAX_FILES)
        .filter_map(|delta| {
            let status = match delta.status() {
                Delta::Added => "added",
                Delta::Deleted => "deleted",
                Delta::Renamed => "renamed",
                _ => "modified",
            };
            let file = if delta.status() == Delta::Deleted { delta.old_file() } else { delta.new_file() };
            let path = String::from_utf8_lossy(file.path_bytes()?).into_owned();
            Some(FileStatus { path: path.strip_prefix(&prefix)?.to_owned(), status })
        })
        .collect();
    Ok(Some(CommitDetail {
        id: commit.id().to_string(),
        parents: commit.parent_ids().map(|id| id.to_string()).collect(),
        message: lossy(commit.message_bytes()).trim().to_owned(),
        author: lossy(commit.author().name_bytes()),
        email: commit.author().email().unwrap_or_default().to_owned(),
        time: time(&commit),
        files,
        truncated: total > MAX_FILES,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::Signature;

    /// Grava um commit com um arquivo e os pais dados, na branch `name`.
    fn commit(repo: &Repository, name: &str, file: &str, parents: &[Oid], at: i64) -> Oid {
        let who = Signature::new("Teste", "teste@example.com", &git2::Time::new(at, 0)).unwrap();
        let parents: Vec<_> = parents.iter().map(|id| repo.find_commit(*id).unwrap()).collect();
        let mut index = git2::Index::new().unwrap();
        if let Some(parent) = parents.first() {
            index.read_tree(&parent.tree().unwrap()).unwrap();
        }
        let blob = repo.blob(format!("{file} {at}").as_bytes()).unwrap();
        let entry = |path: &str| git2::IndexEntry {
            ctime: git2::IndexTime::new(0, 0), mtime: git2::IndexTime::new(0, 0), dev: 0, ino: 0, mode: 0o100644, uid: 0, gid: 0,
            file_size: 0, id: blob, flags: 0, flags_extended: 0, path: path.into(),
        };
        index.add(&entry(file)).unwrap();
        let tree = repo.find_tree(index.write_tree_to(repo).unwrap()).unwrap();
        let id = repo.commit(None, &who, &who, &format!("{file}\n\ncorpo"), &tree, &parents.iter().collect::<Vec<_>>()).unwrap();
        repo.reference(&format!("refs/{name}"), id, true, "").unwrap();
        id
    }

    fn repo() -> (tempfile::TempDir, Repository) {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        (dir, repo)
    }

    #[test]
    fn historico_traz_pais_e_branches_com_o_filho_antes() {
        let (dir, repo) = repo();
        let first = commit(&repo, "heads/main", "a", &[], 100);
        // O lado do merge tem data mais velha que o pai: a ordem é a do grafo.
        let side = commit(&repo, "heads/lado", "lado", &[first], 50);
        let main = commit(&repo, "heads/main", "b", &[first], 200);
        let merge = commit(&repo, "heads/main", "c", &[main, side], 300);
        let loose = commit(&repo, "heads/solta", "solta", &[first], 400);
        repo.reference("refs/tags/v1", first, true, "").unwrap();

        let got = history(dir.path(), Scope::Current, 100, None).unwrap().unwrap();
        assert_eq!((got.branch.as_deref(), got.head), (Some("main"), Some(merge.to_string())));
        let commits = got.commits.unwrap();
        let ids: Vec<_> = commits.iter().map(|c| c.id.clone()).collect();
        assert_eq!((ids.len(), ids.first(), ids.last()), (4, Some(&merge.to_string()), Some(&first.to_string())));
        assert_eq!(commits[0].parents, [main.to_string(), side.to_string()]);
        assert_eq!(commits[3].refs, [GraphRef { name: "v1".into(), kind: "tag" }]);
        assert!(!got.more);

        let all = history(dir.path(), Scope::All, 2, None).unwrap().unwrap();
        assert!(all.more);
        let all = history(dir.path(), Scope::All, 100, None).unwrap().unwrap();
        assert!(all.commits.unwrap().iter().any(|c| c.id == loose.to_string()));
    }

    #[test]
    fn historico_acompanha_a_principal_do_remoto_e_nao_repete_o_que_nao_mudou() {
        let (dir, repo) = repo();
        let first = commit(&repo, "heads/main", "a", &[], 100);
        let remote = commit(&repo, "remotes/origin/develop", "remoto", &[first], 200);
        let got = history(dir.path(), Scope::Current, 100, None).unwrap().unwrap();
        assert_eq!(got.base.as_deref(), Some("origin/develop"));
        assert_eq!(got.commits.unwrap()[0].id, remote.to_string());

        let again = history(dir.path(), Scope::Current, 100, Some(&got.tips)).unwrap().unwrap();
        assert!(again.commits.is_none());
        commit(&repo, "heads/main", "b", &[first], 300);
        let moved = history(dir.path(), Scope::Current, 100, Some(&got.tips)).unwrap().unwrap();
        assert_eq!(moved.commits.unwrap().len(), 3);
    }

    #[test]
    fn historico_mostra_o_commit_gravado_em_outra_codificacao() {
        let (dir, repo) = repo();
        let first = commit(&repo, "heads/main", "a", &[], 100);
        let tree = repo.find_commit(first).unwrap().tree_id();
        let mut raw = format!("tree {tree}\nparent {first}\n").into_bytes();
        raw.extend(b"author Jo\xe3o <j@x> 200 +0000\ncommitter Jo\xe3o <j@x> 200 +0000\nencoding ISO-8859-1\n\nCorre\xe7\xe3o do login\n");
        let id = repo.odb().unwrap().write(git2::ObjectType::Commit, &raw).unwrap();
        repo.reference("refs/heads/main", id, true, "").unwrap();
        let got = &history(dir.path(), Scope::Current, 100, None).unwrap().unwrap().commits.unwrap()[0];
        assert_eq!((got.summary.as_str(), got.author.as_str()), ("Corre\u{fffd}\u{fffd}o do login", "Jo\u{fffd}o"));
        assert_eq!(commit_detail(dir.path(), &id.to_string()).unwrap().unwrap().author, "Jo\u{fffd}o");
    }

    #[test]
    fn historico_sem_commits_e_fora_do_git() {
        let (dir, _repo) = repo();
        let empty = history(dir.path(), Scope::All, 10, None).unwrap().unwrap();
        assert_eq!((empty.head, empty.commits.unwrap().len()), (None, 0));
        assert!(history(tempfile::tempdir().unwrap().path(), Scope::All, 10, None).unwrap().is_none());
    }

    #[test]
    fn detalhe_do_commit_lista_os_arquivos_da_pasta_do_projeto() {
        let (dir, repo) = repo();
        std::fs::create_dir(dir.path().join("app")).unwrap();
        let first = commit(&repo, "heads/main", "app/a.txt", &[], 100);
        let second = commit(&repo, "heads/main", "app/a.txt", &[first], 200);
        let detail = |path: &Path, id: Oid| commit_detail(path, &id.to_string()).unwrap().unwrap();
        let file = |path: &str, status| FileStatus { path: path.into(), status };
        assert_eq!(detail(dir.path(), first).files, [file("app/a.txt", "added")]);
        let got = detail(&dir.path().join("app"), second);
        assert_eq!((got.files, got.message.as_str()), (vec![file("a.txt", "modified")], "app/a.txt\n\ncorpo"));
        for bad in ["HEAD", "HEAD~1", "0123456789abcdef0123456789abcdef01234567"] {
            assert!(matches!(commit_detail(dir.path(), bad), Err(GitError::Invalid(_))), "{bad}");
        }
    }
}
