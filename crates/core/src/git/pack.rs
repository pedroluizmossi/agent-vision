//! Commits que vão de um repositório a outro num pacote do git (ADR 0130), só com a libgit2.
//!
//! # Regras
//!
//! - **Só entram objetos e uma referência em [`REFS`]**: nenhuma branch, HEAD, índice ou pasta de trabalho muda, e nada é executado.
//! - **Commit é sempre pelo SHA inteiro.** Repositório parcial (shallow ou de filtro) é recusado dos dois lados: nele não dá para saber o que falta.
//! - **O pacote não passa inteiro pela memória**: é escrito e lido aos pedaços num arquivo temporário, que some com quem o guarda.
//! - **O pacote leva só objetos inteiros**, e quem recebe o lê inteiro antes de a libgit2 ver o primeiro byte (`wire.rs`). Os tetos do tamanho
//!   descomprimido saem do limite do pacote, e valem nos dois lados.
//! - **Nada entra no projeto antes de conferido** ([`check`]). O pacote é indexado numa pasta à parte, dentro de `objects` (o nome `tmp_objdir-` é o que o
//!   próprio git usa, e o `git gc` apaga a que uma queda deixar), e ali se confere o tamanho, o SHA-256, cada objeto e tudo o que o commit
//!   alcança (`reach.rs`). O que já é alcançado por uma referência do projeto está inteiro, como supõe o git. Do submódulo vai só a referência que está no
//!   commit, e a falta dele não é pacote incompleto: por isso a conferência é daqui, e não a do indexador da libgit2.
//! - **A pasta à parte só é apagada com o repositório já fechado** ([`Folder`]): o Windows não apaga um arquivo aberto ou mapeado. A que mesmo assim
//!   ficar sai na próxima troca do projeto, depois de [`STALE`].
//! - **A referência existe para o `git gc` não levar os commits** até uma worktree partir deles. O nome tem o dia
//!   (`refs/agent-vision/<dia>/<sha>`): a mesma entrega de novo renova o dia, e cada entrega apaga as de mais de [`KEEP_DAYS`] dias do repositório.
//! - **As mensagens não levam caminho**: elas chegam ao outro computador.

use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use git2::{Config, ErrorClass, ErrorCode, Indexer, Oid, Repository, Sort};
use sha2::{Digest, Sha256};
use tempfile::{NamedTempFile, TempDir};

use super::{GitError, check_branch_in, check_submodules, commit_all, include, is_full_sha, with_writer};
use crate::model::{TaskWorktree, WorktreeState};
use crate::remote::MAX_HAVE;

mod reach;
mod wire;

use wire::{Arrived, Limits};

/// Onde ficam as referências dos commits que vieram de outro computador.
pub const REFS: &str = "refs/agent-vision/";
/// Dias que a referência de uma entrega fica.
const KEEP_DAYS: i64 = 30;
const FOLDER: &str = "tmp_objdir-av-";
/// Uma pasta à parte mais velha que isso não é de nenhuma conferência em andamento.
const STALE: Duration = Duration::from_secs(60 * 60);

fn invalid(message: impl Into<String>) -> GitError {
    GitError::Invalid(message.into())
}

fn oid(sha: &str) -> Result<Oid, GitError> {
    if !is_full_sha(sha) {
        return Err(invalid("o commit precisa do SHA inteiro"));
    }
    Oid::from_str(sha).map_err(|_| invalid("o commit tem um SHA que este repositório não usa"))
}

/// O repositório de `cwd`, se ele serve para trocar commits.
fn open(cwd: &Path) -> Result<Repository, GitError> {
    const PARTIAL: &str = "o repositório do projeto é parcial (clonado com filtro), e faltam objetos nele; baixe-o inteiro para trocar commits";
    let repo = match Repository::discover(cwd) {
        Ok(repo) => repo,
        Err(e) if e.code() == ErrorCode::NotFound => return Err(invalid("a pasta do projeto não está num repositório git")),
        // A libgit2 nem abre um clone com filtro.
        Err(e) if e.message().to_ascii_lowercase().contains("partialclone") => return Err(invalid(PARTIAL)),
        Err(e) => return Err(e.into()),
    };
    if repo.is_shallow() {
        return Err(invalid("o repositório do projeto tem só uma parte do histórico (shallow); rode `git fetch --unshallow` nele para trocar commits"));
    }
    if promised(&repo.config()?)? {
        return Err(invalid(PARTIAL));
    }
    Ok(repo)
}

fn promised(config: &Config) -> Result<bool, git2::Error> {
    let mut found = false;
    config.entries(Some("^(remote\\..*\\.promisor|extensions\\.partialclone)$"))?.for_each(|entry| {
        found |= !entry.value().is_ok_and(|value| value.eq_ignore_ascii_case("false"));
    })?;
    Ok(found)
}

fn walk_from(repo: &Repository, tip: &str) -> Result<Vec<Oid>, GitError> {
    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::TIME)?;
    walk.push(present(repo, tip)?)?;
    Ok(walk.take(MAX_HAVE).collect::<Result<_, _>>()?)
}

/// O commit, que precisa estar no repositório.
fn present(repo: &Repository, sha: &str) -> Result<Oid, GitError> {
    let id = oid(sha)?;
    repo.find_commit(id).map_err(|_| invalid(format!("o commit {id} não existe neste repositório")))?;
    Ok(id)
}

fn texts(ids: impl IntoIterator<Item = Oid>) -> Vec<String> {
    ids.into_iter().map(|id| id.to_string()).collect()
}

/// Os commits a partir de `tip`, do mais novo para o mais velho, até [`MAX_HAVE`].
pub fn recent(cwd: &Path, tip: &str) -> Result<Vec<String>, GitError> {
    Ok(texts(walk_from(&open(cwd)?, tip)?))
}

/// Uma amostra do histórico inteiro de `tip`, do mais novo para o mais velho e com os commits sem pai, até [`MAX_HAVE`]: para o outro lado que
/// parou antes de [`recent`]. Dois repositórios do mesmo projeto têm ao menos o primeiro commit em comum.
pub fn spread(cwd: &Path, tip: &str) -> Result<Vec<String>, GitError> {
    let repo = open(cwd)?;
    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::TIME)?;
    walk.push(present(&repo, tip)?)?;
    let all = walk.collect::<Result<Vec<_>, _>>()?;
    let mut picked = HashSet::new();
    for id in all.iter().rev() {
        if picked.len() < MAX_HAVE / 2 && repo.find_commit(*id)?.parent_count() == 0 {
            picked.insert(*id);
        }
    }
    picked.extend(all.iter().step_by(all.len().div_ceil(MAX_HAVE / 2).max(1)));
    Ok(texts(all.into_iter().filter(|id| picked.contains(id))))
}

/// O que dizer que já se tem ao pedir um trabalho que partiu de `base`: as entregas dele que já chegaram e o histórico.
pub fn held(cwd: &Path, base: &str) -> Result<Vec<String>, GitError> {
    let repo = open(cwd)?;
    let history = walk_from(&repo, base)?;
    let start = oid(base)?;
    let mut found = Vec::new();
    for reference in repo.references_glob(&format!("{REFS}*"))?.flatten() {
        let Some(id) = reference.target().filter(|id| !history.contains(id) && !found.contains(id)) else { continue };
        if found.len() < MAX_HAVE / 4 && repo.graph_descendant_of(id, start).unwrap_or(false) {
            found.push(id);
        }
    }
    found.extend(history);
    found.truncate(MAX_HAVE);
    Ok(texts(found))
}

/// Dos `commits`, os que existem aqui, na mesma ordem.
pub fn known(cwd: &Path, commits: &[String]) -> Result<Vec<String>, GitError> {
    if commits.len() > MAX_HAVE {
        return Err(invalid(format!("são commits demais num pedido só (o máximo é {MAX_HAVE})")));
    }
    let repo = open(cwd)?;
    let mut found = Vec::new();
    for sha in commits {
        if repo.find_commit(oid(sha)?).is_ok() {
            found.push(sha.clone());
        }
    }
    Ok(found)
}

/// Um arquivo que chega aos pedaços. Some do disco com este valor.
#[derive(Debug)]
pub struct Partial {
    file: NamedTempFile,
    received: u64,
}

impl Partial {
    pub fn new_in(dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        Ok(Self { file: tempfile::Builder::new().prefix(TEMPORARY).tempfile_in(dir)?, received: 0 })
    }

    pub fn received(&self) -> u64 {
        self.received
    }

    /// Depois de um erro, o que há no arquivo não é mais conhecido: quem chama o descarta.
    pub fn append(&mut self, data: &[u8]) -> std::io::Result<()> {
        self.file.as_file_mut().write_all(data)?;
        self.received += data.len() as u64;
        Ok(())
    }
}

const TEMPORARY: &str = "codigo-";

/// Apaga os temporários que uma queda deixou em `dir`. Só na subida, antes de qualquer troca.
pub fn clear(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(TEMPORARY)
            && let Err(e) = std::fs::remove_file(entry.path())
        {
            tracing::warn!("um temporário da troca de commits não foi apagado: {e}");
        }
    }
}

/// Um pacote pronto para sair, num arquivo que some com ele.
#[derive(Debug)]
pub struct Pack {
    file: NamedTempFile,
    pub tip: String,
    pub size: u64,
    pub sha256: String,
}

impl Pack {
    /// Até `max` bytes a partir de `offset`.
    pub fn slice(&self, offset: u64, max: usize) -> std::io::Result<Vec<u8>> {
        let mut file = self.file.reopen()?;
        file.seek(SeekFrom::Start(offset))?;
        let mut data = Vec::new();
        file.take(max as u64).read_to_end(&mut data)?;
        Ok(data)
    }
}

fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn megabytes(bytes: u64) -> u64 {
    bytes / (1024 * 1024)
}

/// Monta em `dir` o pacote que leva `tip` a quem tem os commits `theirs`. Os que não existem aqui são ignorados. `limit` é em bytes.
pub fn build(cwd: &Path, dir: &Path, tip: &str, theirs: &[String], limit: u64) -> Result<Pack, GitError> {
    let limits = Limits::of(limit);
    let repo = open(cwd)?;
    let id = present(&repo, tip)?;
    let mut shared = Vec::new();
    for sha in theirs {
        let id = oid(sha)?;
        if repo.find_commit(id).is_ok() {
            shared.push(id);
        }
    }
    let objects = reach::gather(&repo, id, &shared, &limits)?;
    let mut partial = Partial::new_in(dir)?;
    let hash = wire::write(&repo, &objects, &mut partial, &limits)?;
    partial.file.as_file_mut().flush()?;
    Ok(Pack { tip: id.to_string(), size: partial.received, sha256: hex(hash), file: partial.file })
}

/// O que se espera de um pacote que chegou.
#[derive(Debug, Clone, Copy)]
pub struct Expected<'a> {
    pub tip: &'a str,
    pub size: u64,
    pub sha256: &'a str,
    /// O commit de que `tip` precisa partir.
    pub base: Option<&'a str>,
    /// O limite do pacote, em bytes: dele saem os tetos do que há dentro.
    pub limit: u64,
}

/// Um pacote conferido, ainda fora do projeto. Largá-lo apaga o que chegou.
pub struct Checked {
    common: PathBuf,
    tip: Oid,
    /// A pasta à parte e o nome do pacote nela. `None`: o commit já estava no projeto.
    pack: Option<(Folder, String)>,
}

/// A pasta à parte de uma conferência. Precisa sair depois de tudo o que abriu um arquivo dela.
struct Folder(Option<TempDir>);

impl Folder {
    fn new_in(objects: &Path) -> Result<Self, GitError> {
        sweep(objects, STALE);
        let folder = Self(Some(tempfile::Builder::new().prefix(FOLDER).tempdir_in(objects)?));
        std::fs::create_dir(folder.packs())?;
        Ok(folder)
    }

    fn path(&self) -> &Path {
        self.0.as_ref().expect("só sai no fim").path()
    }

    fn packs(&self) -> PathBuf {
        self.path().join("pack")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let Some(folder) = self.0.take() else { return };
        #[cfg(all(test, target_os = "linux"))]
        tests::closed(folder.path());
        writable(folder.path());
        if let Err(e) = folder.close() {
            tracing::warn!("a pasta de conferência de um pacote não foi apagada, e sai na próxima troca: {e}");
        }
    }
}

/// O Windows não apaga um arquivo só de leitura.
fn writable(folder: &Path) {
    #[cfg(windows)]
    for file in std::fs::read_dir(folder.join("pack")).into_iter().flatten().flatten() {
        if let Ok(permissions) = file.metadata().map(|meta| meta.permissions())
            && permissions.readonly()
        {
            let mut permissions = permissions;
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            let _ = std::fs::set_permissions(file.path(), permissions);
        }
    }
    #[cfg(not(windows))]
    let _ = folder;
}

/// Apaga as pastas à parte que sobraram em `objects`, paradas há mais de `age`.
fn sweep(objects: &Path, age: Duration) {
    for entry in std::fs::read_dir(objects).into_iter().flatten().flatten() {
        let old = || entry.metadata().and_then(|meta| meta.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|past| past >= age));
        if entry.file_name().to_string_lossy().starts_with(FOLDER) && old() {
            writable(&entry.path());
            if let Err(e) = std::fs::remove_dir_all(entry.path()) {
                tracing::warn!("uma pasta de conferência antiga não foi apagada: {e}");
            }
        }
    }
}

/// Confere o que chegou contra o projeto de `cwd`, sem mudar nada nele. `None` em `partial`: quem manda diz que `tip` já está aqui.
pub fn check(cwd: &Path, partial: Option<&Partial>, expected: Expected<'_>) -> Result<Checked, GitError> {
    let limits = Limits::of(expected.limit);
    let tip = oid(expected.tip)?;
    let common = open(cwd)?.commondir().to_path_buf();
    let (pack, arrived) = match partial {
        Some(partial) => {
            let arrived = received(partial, expected, &limits)?;
            // Sem nenhum objeto, quem mandou diz que não falta nada.
            (if arrived.objects.is_empty() { None } else { Some(index(&common, partial)?) }, arrived)
        }
        None => (None, Arrived::default()),
    };
    // O repositório vive só ali dentro: na recusa, ele fecha antes de a pasta sair.
    check_in(cwd, pack.as_ref().map(|(folder, _)| folder), tip, &arrived, expected.base, &limits)?;
    // Mandar de novo o que já está no projeto não ocupa mais disco.
    let pack = if pack.is_some() && reach::here(&open(cwd)?, tip, &limits)? { None } else { pack };
    Ok(Checked { common, tip, pack })
}

fn check_in(cwd: &Path, folder: Option<&Folder>, tip: Oid, arrived: &Arrived, base: Option<&str>, limits: &Limits) -> Result<(), GitError> {
    let repo = open(cwd)?;
    if let Some(folder) = folder {
        let folder = folder.path().to_str().ok_or_else(|| invalid("a pasta do projeto tem um nome fora do UTF-8, e não dá para conferir o pacote nela"))?;
        repo.odb()?.add_disk_alternate(folder)?;
    }
    let base = base.map(|base| present(&repo, base)).transpose()?;
    reach::check(&repo, tip, arrived, base, limits)
}

const CORRUPT: &str = "o pacote chegou corrompido";

/// O arquivo é o que foi anunciado e está no formato daqui.
fn received(partial: &Partial, expected: Expected<'_>, limits: &Limits) -> Result<Arrived, GitError> {
    if partial.received != expected.size {
        return Err(invalid("o pacote não chegou inteiro"));
    }
    let (mut file, mut hash, mut buffer, mut size) = (partial.file.reopen()?, Sha256::new(), vec![0; 64 * 1024], 0);
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        hash.update(&buffer[..n]);
    }
    if size != expected.size || !hex(hash).eq_ignore_ascii_case(expected.sha256) {
        return Err(invalid(format!("{CORRUPT}: o conteúdo não é o que foi anunciado")));
    }
    wire::inspect(partial.file.reopen()?, size, limits)
}

/// Passa o pacote, já lido por [`received`], pelo indexador, numa pasta à parte.
fn index(common: &Path, partial: &Partial) -> Result<(Folder, String), GitError> {
    let folder = Folder::new_in(&common.join("objects"))?;
    // Sem o banco do projeto: nenhum objeto depende de outro para ser lido.
    let mut indexer = Indexer::new(None, &folder.packs(), 0o644, false)?;
    std::io::copy(&mut partial.file.reopen()?, &mut indexer).map_err(|e| e.downcast().map_or_else(GitError::from, unreadable))?;
    let name = indexer.commit().map_err(unreadable)?;
    Ok((folder, name))
}

/// O indexador recusou o pacote, ou o disco falhou.
fn unreadable(e: git2::Error) -> GitError {
    if e.class() == ErrorClass::Os { e.into() } else { invalid(format!("{CORRUPT}: o git não conseguiu lê-lo")) }
}

fn missing(id: Oid) -> GitError {
    invalid(format!("o pacote chegou incompleto: falta o objeto {id}"))
}

impl Checked {
    /// Leva os objetos para o projeto e grava a referência de `tip`.
    pub fn store(self) -> Result<(), GitError> {
        if let Some((folder, name)) = &self.pack {
            let (from, to) = (folder.packs(), self.common.join("objects").join("pack"));
            std::fs::create_dir_all(&to)?;
            // O índice por último: é ele que faz o git enxergar o pacote.
            for file in [format!("pack-{name}.pack"), format!("pack-{name}.idx")] {
                // O nome sai do conteúdo: o que já está lá é o mesmo.
                if to.join(&file).exists() {
                    continue;
                }
                // No disco antes da referência: uma queda de energia não pode deixá-la apontando para nada.
                std::fs::OpenOptions::new().write(true).open(from.join(&file))?.sync_all()?;
                std::fs::rename(from.join(&file), to.join(&file))?;
            }
        }
        let repo = Repository::open(&self.common)?;
        repo.find_commit(self.tip)?;
        pin(&repo, self.tip, chrono::Utc::now().timestamp() / 86_400)
    }
}

/// Grava a referência de `tip` no dia `today` e apaga as vencidas.
fn pin(repo: &Repository, tip: Oid, today: i64) -> Result<(), GitError> {
    let name = format!("{REFS}{today}/{tip}");
    repo.reference(&name, tip, true, "agent-vision: commit de outro computador")?;
    for mut reference in repo.references_glob(&format!("{REFS}*"))?.flatten() {
        let Some((day, sha)) = reference.name().ok().and_then(|name| name.strip_prefix(REFS)?.split_once('/')) else { continue };
        let Ok(day) = day.parse::<i64>() else { continue };
        if day < today && (sha == tip.to_string() || day < today - KEEP_DAYS) {
            // Outra entrega pode tê-la apagado agora.
            let _ = reference.delete();
        }
    }
    Ok(())
}

/// O último commit do trabalho de uma tarefa parada, para mandá-lo a outro computador: o que está solto na worktree vira um commit antes. Da
/// mesclada, vale o que foi mesclado.
pub(crate) fn deliver(wt: &TaskWorktree, message: &str) -> Result<String, GitError> {
    match (wt.state, &wt.commit) {
        (WorktreeState::Active, _) => with_writer(Path::new(&wt.path), || {
            let repo = include::open(&wt.path)?;
            include::check_commits(&repo, wt)?;
            check_branch_in(&repo, wt, Oid::from_str(&wt.base)?)?;
            // Do submódulo só viaja o ponteiro.
            check_submodules(&repo, &wt.base, &Repository::open(&wt.repo)?)?;
            Ok(commit_all(&repo, message, None)?.to_string())
        }),
        (WorktreeState::Merged, Some(commit)) => Ok(commit.clone()),
        _ => Err(invalid("as mudanças desta tarefa foram descartadas na máquina")),
    }
}

#[cfg(test)]
mod tests;
