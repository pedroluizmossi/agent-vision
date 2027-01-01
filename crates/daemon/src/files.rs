use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use av_core::model::WorktreeState;
use axum::Json;
use axum::extract::{Path as RoutePath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use av_core::nofollow::{self, Dir, Kind};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::AppState;
use crate::routes::{error, manager_error};
use crate::scopes::{Caller, forbidden};

/// Até aqui o editor grava. A edição por salvar fica no armazenamento do navegador, que é pequeno.
const MAX_TEXT: usize = 256 * 1024;
/// Até aqui o editor abre, só para ler.
const MAX_VIEW: usize = 5 * 1024 * 1024;
const MAX_ENTRIES: usize = 2000;
/// O arquivo novo antes de tomar o lugar do atual; se o daemon cair no meio, ele sobra na pasta.
const TEMP_PREFIX: &str = ".av-save-";
/// Uma gravação por vez: entre conferir a revisão e trocar o arquivo, só outro programa ainda pode mexer.
static SAVE_LOCK: Mutex<()> = Mutex::new(());

pub(crate) mod search;

#[derive(Deserialize)]
pub(crate) struct FileQuery {
    #[serde(default)]
    path: String,
}

#[derive(Debug, Serialize)]
struct Entry {
    name: String,
    directory: bool,
}

#[derive(Debug, Serialize)]
struct Listing {
    entries: Vec<Entry>,
    truncated: bool,
}

#[derive(Debug, Serialize)]
struct Document {
    text: String,
    /// Identifica esta versão do arquivo; quem grava devolve a que leu.
    revision: String,
    /// Passa do que o editor grava: abre só para ler.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    large: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    text: String,
    /// A versão em que a edição se baseou. Sem ela, o arquivo não pode existir.
    revision: Option<String>,
}

#[derive(Debug, thiserror::Error)]
enum FileError {
    #[error("caminho de arquivo inválido")]
    Path,
    #[error("arquivo indisponível: {0}")]
    Io(io::Error),
    #[error("apenas arquivos de texto UTF-8 podem ser abertos (até 5 MiB) e gravados (até 256 KiB)")]
    Text,
    #[error("imagem inválida ou acima do limite de 10 MiB")]
    Image,
    #[error("o arquivo mudou no disco")]
    Conflict,
    #[error("já existe um arquivo ou pasta com esse nome")]
    Exists,
    #[error("só arquivos e pastas podem ser renomeados ou excluídos, nunca links")]
    Special,
    #[error("não deu para mover para a lixeira: {0}")]
    Trash(String),
    #[error("{0}")]
    Search(String),
}

impl From<io::Error> for FileError {
    /// `InvalidInput` é o [`nofollow`] recusando um nome que é caminho (`\` ou `:` no Windows).
    fn from(value: io::Error) -> Self {
        match value.kind() {
            io::ErrorKind::InvalidInput => Self::Path,
            io::ErrorKind::AlreadyExists => Self::Exists,
            _ => Self::Io(value),
        }
    }
}

/// De onde vêm os arquivos: a pasta de uma tarefa (ou a worktree dela), a dos anexos dela ou a de um projeto.
#[derive(Clone, Copy)]
enum Scope {
    Task,
    Attachments,
    Project,
}

pub(crate) async fn list(
    State(state): State<AppState>,
    RoutePath(id): RoutePath<Uuid>,
    Query(query): Query<FileQuery>,
) -> Response {
    run(state, Scope::Task, id, move |root| list_dir(root, &query.path)).await
}

pub(crate) async fn read(
    State(state): State<AppState>,
    RoutePath(id): RoutePath<Uuid>,
    Query(query): Query<FileQuery>,
) -> Response {
    run(state, Scope::Task, id, move |root| read_path(root, &query.path)).await
}

/// Grava um arquivo de texto da tarefa. Exclusiva do token mestre, como a leitura.
pub(crate) async fn save(
    State(state): State<AppState>, RoutePath(id): RoutePath<Uuid>, Query(query): Query<FileQuery>, Json(body): Json<Save>,
) -> Response {
    run(state, Scope::Task, id, move |root| save_text(root, &query.path, body)).await
}

#[derive(Deserialize)]
pub(crate) struct ImageQuery {
    path: String,
    /// `path` parte da pasta de anexos da tarefa, onde o agent deixa o que quer mostrar, e não da pasta de trabalho.
    #[serde(default)]
    attachments: bool,
}

/// Imagem citada na conversa ou num Markdown da tarefa. Rota de arquivo, exclusiva do token mestre como o editor.
pub(crate) async fn image(
    State(state): State<AppState>,
    RoutePath(id): RoutePath<Uuid>,
    Query(query): Query<ImageQuery>,
) -> Response {
    send_image(state, if query.attachments { Scope::Attachments } else { Scope::Task }, id, query.path).await
}

/// Imagem citada num Markdown do projeto. Exclusiva do token mestre, como a leitura.
pub(crate) async fn project_image(
    State(state): State<AppState>, RoutePath(id): RoutePath<Uuid>, Query(query): Query<FileQuery>,
) -> Response {
    send_image(state, Scope::Project, id, query.path).await
}

async fn send_image(state: AppState, scope: Scope, id: Uuid, path: String) -> Response {
    run_response(state, scope, id, move |root| {
        let (mime, bytes) = read_image(root, &path)?;
        let headers = [
            ("content-type", mime),
            ("x-content-type-options", "nosniff"),
            ("content-security-policy", crate::routes::FILE_CSP),
        ];
        Ok((headers, bytes).into_response())
    }).await
}

fn read_image(root: &Path, path: &str) -> Result<(&'static str, Vec<u8>), FileError> {
    let limit = av_core::manager::MAX_ATTACHMENT_BYTES;
    let (dir, name) = parent(root, path)?;
    let file = open_file(&dir, name)?;
    if file.metadata()?.len() > limit as u64 { return Err(FileError::Image); }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit { return Err(FileError::Image); }
    // A pasta é da tarefa, na máquina: SVG vale (a resposta vai com `FILE_CSP`).
    let mime = av_core::images::mime(&bytes, av_core::images::Svg::Accept).ok_or(FileError::Image)?;
    Ok((mime, bytes))
}

pub(crate) async fn project_list(
    State(state): State<AppState>,
    RoutePath(id): RoutePath<Uuid>,
    Query(query): Query<FileQuery>,
) -> Response {
    run(state, Scope::Project, id, move |root| list_dir(root, &query.path)).await
}

pub(crate) async fn project_read(
    State(state): State<AppState>,
    RoutePath(id): RoutePath<Uuid>,
    Query(query): Query<FileQuery>,
) -> Response {
    run(state, Scope::Project, id, move |root| read_path(root, &query.path)).await
}

/// Grava um arquivo de texto do projeto. Exclusiva do token mestre, como a leitura.
pub(crate) async fn project_save(
    State(state): State<AppState>, RoutePath(id): RoutePath<Uuid>, Query(query): Query<FileQuery>, Json(body): Json<Save>,
) -> Response {
    run(state, Scope::Project, id, move |root| save_text(root, &query.path, body)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewEntry {
    path: String,
    #[serde(default)]
    directory: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Renamed {
    from: String,
    to: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Trashed {
    path: String,
}

/// Cria um arquivo vazio ou uma pasta no projeto. Só o último nome é criado: a pasta de cima precisa existir.
pub(crate) async fn project_create(
    State(state): State<AppState>, RoutePath(id): RoutePath<Uuid>, Json(body): Json<NewEntry>,
) -> Response {
    run(state, Scope::Project, id, move |root| {
        let (dir, name) = parent(root, &body.path)?;
        if body.directory { dir.create_dir(name)? } else { dir.create_file(name)? }
        Ok(serde_json::json!({ "path": body.path }))
    }).await
}

/// Quem pesquisa no texto não muda o lugar do que existe: fora do nome que o git ignora, um `.env` apareceria na pesquisa, e
/// sem o `.gitignore`, todos (ADR 0097).
fn refuse_move(caller: &Caller) -> Option<Response> {
    if caller.is_master() || !caller.has_scope("files:search") {
        return None;
    }
    Some(forbidden("com `files:search`, não dá para renomear, mover nem excluir: isso mostraria à pesquisa o que o git ignora"))
}

/// Renomeia ou move dentro do projeto, sem trocar o que já existe no destino.
pub(crate) async fn project_rename(
    State(state): State<AppState>, caller: Caller, RoutePath(id): RoutePath<Uuid>, Json(body): Json<Renamed>,
) -> Response {
    if let Some(refused) = refuse_move(&caller) {
        return refused;
    }
    run(state, Scope::Project, id, move |root| {
        let (from, name) = movable(root, &body.from)?;
        let (to, target) = parent(root, &body.to)?;
        from.rename(name, &to, target)?;
        Ok(serde_json::json!({ "path": body.to }))
    }).await
}

/// Manda um arquivo ou uma pasta do projeto para a lixeira do sistema. Nada é apagado de vez por aqui.
pub(crate) async fn project_trash(
    State(state): State<AppState>, caller: Caller, RoutePath(id): RoutePath<Uuid>, Json(body): Json<Trashed>,
) -> Response {
    if let Some(refused) = refuse_move(&caller) {
        return refused;
    }
    run(state, Scope::Project, id, move |root| {
        trash_path(root, &body.path, |path| trash::delete(path).map_err(|e| e.to_string()))?;
        Ok(serde_json::json!({ "path": body.path }))
    }).await
}

/// `move_to` recebe o caminho por nome, porque as lixeiras não aceitam descritor: a pasta conferida fica aberta até o fim.
fn trash_path(root: &Path, path: &str, move_to: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), FileError> {
    let (_held, _) = movable(root, path)?;
    move_to(&root.join(path)).map_err(FileError::Trash)
}

/// A pasta e o nome de algo que dá para renomear ou excluir: arquivo ou pasta, nunca link, `.git` ou a raiz.
fn movable<'a>(root: &Path, path: &'a str) -> Result<(Dir, &'a OsStr), FileError> {
    let (dir, name) = parent(root, path)?;
    if dir.kind(name)? == Kind::Other {
        return Err(FileError::Special);
    }
    Ok((dir, name))
}

/// `path` (relativo a `root`) é um arquivo regular que dá para abrir pelas mesmas regras do editor:
/// cada pasta aberta por descritor sem seguir links, nada em `.git`, o arquivo sem ser link.
pub(crate) fn regular_file_inside(root: &Path, path: &str) -> bool {
    parent(root, path).and_then(|(dir, name)| open_file(&dir, name)).is_ok()
}

/// Mesmas restrições de leitura do editor, inclusive tamanho, links e arquivos binários.
pub(crate) fn context_text(root: &Path, path: &str) -> Option<String> {
    let (dir, name) = parent(root, path).ok()?;
    // Com as pastas presas por Dir, recuse aliases curtos que mudariam o projeto verificado.
    #[cfg(windows)]
    {
        let full = root.join(path);
        let folder = full.parent()?;
        let canonical = av_core::paths::canonicalize(folder).ok()?;
        if !av_core::paths::same(folder.to_str()?, canonical.to_str()?) {
            return None;
        }
    }
    read_text(&dir, name, MAX_TEXT).ok().map(|doc| doc.text)
}

fn read_path(root: &Path, path: &str) -> Result<Document, FileError> {
    let (dir, name) = parent(root, path)?;
    read_text(&dir, name, MAX_VIEW)
}

async fn run<T: Serialize + Send + 'static>(
    state: AppState,
    scope: Scope,
    id: Uuid,
    action: impl FnOnce(&Path) -> Result<T, FileError> + Send + 'static,
) -> Response {
    run_response(state, scope, id, move |root| action(root).map(|v| Json(v).into_response())).await
}

async fn run_response(
    state: AppState, scope: Scope, id: Uuid,
    action: impl FnOnce(&Path) -> Result<Response, FileError> + Send + 'static,
) -> Response {
    let root = match scope {
        Scope::Project => match state.manager.project_path(id) {
            Ok(path) => path,
            Err(err) => return manager_error(err),
        },
        // Vale também com a worktree encerrada: a pasta é do daemon.
        Scope::Attachments => match state.manager.get_task(id) {
            Ok(_) => state.manager.attachments_dir(id),
            Err(err) => return manager_error(err),
        },
        Scope::Task => match state.manager.get_task(id) {
            Ok(task) => match task.worktree {
                Some(wt) if wt.state == WorktreeState::Active => PathBuf::from(wt.path),
                Some(_) => return error(StatusCode::GONE, "a worktree da tarefa foi encerrada"),
                None => PathBuf::from(task.spec.cwd),
            },
            Err(err) => return manager_error(err),
        },
    };
    match tokio::task::spawn_blocking(move || action(&root)).await {
        Ok(Ok(value)) => value,
        Ok(Err(err)) => {
            let status = match &err {
                FileError::Path | FileError::Special | FileError::Search(_) => StatusCode::BAD_REQUEST,
                FileError::Exists => StatusCode::CONFLICT,
                FileError::Trash(_) => StatusCode::INTERNAL_SERVER_ERROR,
                FileError::Text | FileError::Image => StatusCode::UNSUPPORTED_MEDIA_TYPE,
                FileError::Conflict => StatusCode::CONFLICT,
                FileError::Io(e) if e.kind() == io::ErrorKind::NotFound => StatusCode::NOT_FOUND,
                FileError::Io(e) if e.kind() == io::ErrorKind::InvalidFilename => StatusCode::BAD_REQUEST,
                FileError::Io(e) if matches!(e.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) => StatusCode::INSUFFICIENT_STORAGE,
                FileError::Io(_) => StatusCode::FORBIDDEN,
            };
            error(status, &err.to_string())
        }
        Err(err) => {
            tracing::error!(%err, "falha ao acessar arquivos");
            error(StatusCode::INTERNAL_SERVER_ERROR, "falha ao acessar arquivos")
        }
    }
}

fn directory(root: &Path, path: &str) -> Result<Dir, FileError> {
    // Abre cada nível sem seguir links (`nofollow`), mesmo se um agent trocar uma pasta.
    if root.components().chain(Path::new(path).components()).any(|c| nofollow::is_git(c.as_os_str())) {
        return Err(FileError::Path);
    }
    let mut dir = Dir::open(root).map_err(|err| match err.kind() {
        io::ErrorKind::InvalidInput => FileError::Path,
        _ => FileError::Io(err),
    })?;
    for component in Path::new(path).components() {
        let Component::Normal(name) = component else {
            return Err(FileError::Path);
        };
        dir = dir.open_dir(name)?;
    }
    Ok(dir)
}

fn parent<'a>(root: &Path, path: &'a str) -> Result<(Dir, &'a OsStr), FileError> {
    let (dir, name) = split(path)?;
    Ok((directory(root, dir)?, name))
}

/// A pasta e o nome de um caminho relativo. Recusa o `.git` e o que não é um nome.
fn split(path: &str) -> Result<(&str, &OsStr), FileError> {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    if path.starts_with('/') || matches!(name, "" | "." | "..") || nofollow::is_git(OsStr::new(name)) {
        return Err(FileError::Path);
    }
    Ok((dir, OsStr::new(name)))
}

fn list_dir(root: &Path, path: &str) -> Result<Listing, FileError> {
    let dir = directory(root, path)?;
    let mut entries = Vec::new();
    for entry in dir.entries()? {
        let (name, kind) = entry?;
        let Some(name) = name.to_str() else {
            continue;
        };
        if nofollow::is_git(OsStr::new(name)) || name.starts_with(TEMP_PREFIX) {
            continue;
        }
        if !matches!(kind, Kind::File | Kind::Dir) {
            continue;
        }
        entries.push(Entry {
            name: name.to_owned(),
            directory: kind == Kind::Dir,
        });
    }
    entries.sort_unstable_by(|a, b| b.directory.cmp(&a.directory).then_with(|| a.name.cmp(&b.name)));
    // O corte vem depois da ordem: o disco não devolve as pastas primeiro.
    let truncated = entries.len() > MAX_ENTRIES;
    entries.truncate(MAX_ENTRIES);
    Ok(Listing { entries, truncated })
}

fn open_file(dir: &Dir, name: &OsStr) -> Result<File, FileError> {
    dir.open_regular(name)?.ok_or(FileError::Text)
}

/// Muda sempre que o arquivo (ou o que está no nome) muda no disco.
#[cfg(unix)]
fn revision(meta: &std::fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    format!(
        "{}:{}:{}:{}:{}:{}:{}",
        meta.dev(),
        meta.ino(),
        meta.size(),
        meta.mtime(),
        meta.mtime_nsec(),
        meta.ctime(),
        meta.ctime_nsec(),
    )
}

/// Muda sempre que o arquivo (ou o que está no nome) muda no disco. Sem inode estável na biblioteca
/// padrão do Windows, a hora de criação ajuda a detectar uma substituição durante a leitura.
#[cfg(windows)]
fn revision(meta: &std::fs::Metadata) -> String {
    use std::os::windows::fs::MetadataExt;
    format!("{}:{}:{}", meta.file_size(), meta.last_write_time(), meta.creation_time())
}

fn read_text(dir: &Dir, name: &OsStr, limit: usize) -> Result<Document, FileError> {
    let (bytes, revision) = read_bytes(dir, name, limit)?;
    if bytes.len() > limit || bytes.contains(&0) {
        return Err(FileError::Text);
    }
    let text = String::from_utf8(bytes).map_err(|_| FileError::Text)?;
    Ok(Document { large: text.len() > MAX_TEXT, text, revision })
}

/// O conteúdo e a revisão dele. Acima de `limit`, devolve um byte a mais que ele, para quem chama perceber.
fn read_bytes(dir: &Dir, name: &OsStr, limit: usize) -> Result<(Vec<u8>, String), FileError> {
    let (bytes, version) = read_once(dir, name, limit)?;
    if current_revision(dir, name)? != version {
        return Err(FileError::Conflict);
    }
    Ok((bytes, version))
}

/// Como [`read_bytes`], sem conferir se o nome ainda leva ao mesmo arquivo.
fn read_once(dir: &Dir, name: &OsStr, limit: usize) -> Result<(Vec<u8>, String), FileError> {
    let mut file = open_file(dir, name)?;
    let meta = file.metadata()?;
    let version = revision(&meta);
    // Um byte a mais que o arquivo: a leitura percebe o fim sem crescer a memória.
    let mut bytes = Vec::with_capacity(meta.len().min(limit as u64) as usize + 1);
    (&mut file).take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if revision(&file.metadata()?) != version {
        return Err(FileError::Conflict);
    }
    Ok((bytes, version))
}

fn current_revision(dir: &Dir, name: &OsStr) -> Result<String, FileError> {
    match open_file(dir, name) {
        Ok(file) => Ok(revision(&file.metadata()?)),
        Err(FileError::Io(e)) if e.kind() == io::ErrorKind::NotFound => Err(FileError::Conflict),
        Err(err) => Err(err),
    }
}

fn save_text(root: &Path, path: &str, body: Save) -> Result<serde_json::Value, FileError> {
    if body.text.len() > MAX_TEXT || body.text.contains('\0') {
        return Err(FileError::Text);
    }
    let (dir, name) = parent(root, path)?;
    let revision = match body.revision {
        Some(revision) => {
            // O que o editor não abre, ele também não grava por cima.
            if read_text(&dir, name, MAX_TEXT)?.revision != revision {
                return Err(FileError::Conflict);
            }
            write_bytes(&dir, name, body.text.as_bytes(), &revision)?
        }
        None => {
            // Uma gravação que falha não deixa um arquivo pela metade no lugar.
            dir.create_file(name)?;
            let empty = current_revision(&dir, name)?;
            let written = write_bytes(&dir, name, body.text.as_bytes(), &empty);
            // No conflito, o que está ali já é de outro programa.
            if !matches!(written, Ok(_) | Err(FileError::Conflict)) {
                let _ = dir.remove_file(name);
            }
            written?
        }
    };
    Ok(serde_json::json!({ "revision": revision }))
}

/// Troca o conteúdo de um arquivo que ainda está na versão `expected` e devolve a nova. O texto vai inteiro para um arquivo
/// ao lado, que toma o lugar do atual de uma vez: quem lê vê o antigo ou o novo, nunca metade.
fn write_bytes(dir: &Dir, name: &OsStr, bytes: &[u8], expected: &str) -> Result<String, FileError> {
    let _one = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    dir.check_writable(name)?;
    let meta = open_file(dir, name)?.metadata()?;
    let temp = format!("{TEMP_PREFIX}{}", Uuid::new_v4());
    let temp = OsStr::new(&temp);
    let mut file = dir.create_new(temp)?;
    let written = (|| {
        file.write_all(bytes)?;
        Dir::copy_permissions(&file, &meta)?;
        file.sync_all()?;
        if current_revision(dir, name)? != expected {
            return Err(FileError::Conflict);
        }
        // No Windows, um arquivo aberto não pode ser trocado de nome.
        drop(file);
        dir.replace(temp, name)?;
        current_revision(dir, name)
    })();
    if written.is_err() {
        let _ = dir.remove_file(temp);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impede_saida_da_raiz_e_acesso_a_metadados_do_git() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("segredo"), "fora").unwrap();
        let linked = av_fake_cli::symlink(outside.path(), &root.path().join("link"));
        std::fs::create_dir(root.path().join(".git")).unwrap();
        std::fs::write(root.path().join("texto"), "dentro").unwrap();
        assert_eq!(read_path(root.path(), "texto").unwrap().text, "dentro");
        let lista = list_dir(root.path(), "").unwrap();
        assert_eq!(lista.entries.len(), 1);
        assert_eq!(lista.entries[0].name, "texto");
        for caminho in ["/etc/passwd", "../fora", "link/segredo", ".git/config"] {
            assert!(parent(root.path(), caminho).is_err());
        }
        if linked && av_fake_cli::symlink(&outside.path().join("segredo"), &root.path().join("arquivo")) {
            let (dir, name) = parent(root.path(), "arquivo").unwrap();
            assert!(read_text(&dir, name, MAX_TEXT).is_err());
        }
        #[cfg(windows)]
        for caminho in ["texto:fluxo", "a\\..\\texto", "C:texto"] {
            assert!(matches!(parent(root.path(), caminho).and_then(|(d, n)| read_text(&d, n, MAX_TEXT)), Err(FileError::Path)), "{caminho}");
        }
    }

    #[test]
    fn pasta_cheia_mostra_as_subpastas_e_corta_os_ultimos_nomes() {
        let root = tempfile::tempdir().unwrap();
        for i in 0..MAX_ENTRIES + 20 {
            std::fs::write(root.path().join(format!("f{i:05}")), "").unwrap();
        }
        for name in ["sub-a", "sub-b"] {
            std::fs::create_dir(root.path().join(name)).unwrap();
        }
        let list = list_dir(root.path(), "").unwrap();
        assert!(list.truncated && list.entries.len() == MAX_ENTRIES);
        let names: Vec<_> = list.entries.iter().map(|e| e.name.clone()).collect();
        assert_eq!(names[..3], ["sub-a", "sub-b", "f00000"]);
        assert_eq!(names.last().unwrap(), &format!("f{:05}", MAX_ENTRIES - 3));
    }

    #[test]
    fn cria_renomeia_e_exclui_so_dentro_da_raiz_e_sem_trocar_o_que_existe() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let at = |p: &str| root.path().join(p);
        std::fs::create_dir(at(".git")).unwrap();
        std::fs::create_dir(at("sub")).unwrap();
        std::fs::write(at("a.txt"), "a").unwrap();
        std::fs::write(at("b.txt"), "b").unwrap();
        let rename = |from: &str, to: &str| -> Result<(), FileError> {
            let (dir, name) = movable(root.path(), from)?;
            let (dest, target) = parent(root.path(), to)?;
            Ok(dir.rename(name, &dest, target)?)
        };
        let (dir, name) = parent(root.path(), "sub/novo.txt").unwrap();
        dir.create_file(name).unwrap();
        assert!(matches!(dir.create_file(name).map_err(FileError::from), Err(FileError::Exists)));
        assert!(matches!(rename("a.txt", "b.txt"), Err(FileError::Exists)));
        assert_eq!(std::fs::read_to_string(at("b.txt")).unwrap(), "b");
        rename("a.txt", "sub/c.txt").unwrap();
        assert_eq!(std::fs::read_to_string(at("sub/c.txt")).unwrap(), "a");
        for bad in ["", "../fora", ".git", ".git/config", "/etc/passwd", "sub/.."] {
            assert!(movable(root.path(), bad).is_err(), "{bad}");
            assert!(rename("b.txt", bad).is_err(), "{bad}");
            assert!(trash_path(root.path(), bad, |_| panic!("{bad}")).is_err());
        }
        if av_fake_cli::symlink(outside.path(), &at("link")) {
            assert!(matches!(trash_path(root.path(), "link", |_| panic!("link")), Err(FileError::Special)));
            assert!(parent(root.path(), "link/novo").is_err());
        }
        let mut sent = None;
        trash_path(root.path(), "sub", |path| { sent = Some(path.to_owned()); Ok(()) }).unwrap();
        assert_eq!(sent.unwrap(), at("sub"));
        assert!(matches!(trash_path(root.path(), "b.txt", |_| Err("cheia".into())), Err(FileError::Trash(_))));
        assert!(at("b.txt").exists());
    }

    #[test]
    fn imagem_da_conversa_confere_assinatura_limite_e_pasta() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("icone.png");
        let png = b"\x89PNG\r\n\x1a\n...";
        std::fs::write(&path, png).unwrap();
        assert_eq!(read_image(root.path(), "icone.png").unwrap(), ("image/png", png.to_vec()));
        assert!(read_image(root.path(), "../icone.png").is_err());
        std::fs::write(&path, "<svg/>").unwrap();
        assert!(matches!(read_image(root.path(), "icone.png"), Err(FileError::Image)));
        // SVG de verdade e AVIF valem, pelo conteúdo; HTML com nome de SVG, não.
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
        std::fs::write(root.path().join("diagrama.svg"), svg).unwrap();
        assert_eq!(read_image(root.path(), "diagrama.svg").unwrap(), ("image/svg+xml", svg.to_vec()));
        std::fs::write(root.path().join("foto.avif"), b"\0\0\0\x14ftypavif\0\0\0\0mif1").unwrap();
        assert_eq!(read_image(root.path(), "foto.avif").unwrap().0, "image/avif");
        std::fs::write(root.path().join("pagina.svg"), "<!DOCTYPE html><html><script>alert(1)</script></html>").unwrap();
        assert!(matches!(read_image(root.path(), "pagina.svg"), Err(FileError::Image)));
        File::create(&path).unwrap().set_len(av_core::manager::MAX_ATTACHMENT_BYTES as u64 + 1).unwrap();
        assert!(matches!(read_image(root.path(), "icone.png"), Err(FileError::Image)));
    }

    #[test]
    fn grava_so_por_cima_da_versao_lida_e_mantem_as_permissoes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("codigo.sh");
        std::fs::write(&path, "primeiro").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let save = |name: &str, text: &str, revision: Option<String>| save_text(root.path(), name, Save { text: text.into(), revision });
        let read = read_path(root.path(), "codigo.sh").unwrap().revision;

        let saved = save("codigo.sh", "segundo", Some(read.clone())).unwrap();
        let now = read_path(root.path(), "codigo.sh").unwrap();
        assert_eq!((now.text.as_str(), &now.revision), ("segundo", &saved["revision"].as_str().unwrap().to_owned()));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o755);

        // A versão lida antes já não vale, nem a de antes de outro programa mexer.
        assert!(matches!(save("codigo.sh", "x", Some(read)), Err(FileError::Conflict)));
        std::fs::write(&path, "outro programa").unwrap();
        assert!(matches!(save("codigo.sh", "x", Some(now.revision)), Err(FileError::Conflict)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "outro programa");

        // Sem revisão, só cria: o que existe não é trocado.
        assert!(matches!(save("codigo.sh", "x", None), Err(FileError::Exists)));
        save("novo.txt", "criado", None).unwrap();
        assert_eq!(read_path(root.path(), "novo.txt").unwrap().text, "criado");
        for bad in ["../fora", ".git/config", "/etc/passwd", ""] {
            assert!(save(bad, "x", None).is_err(), "{bad}");
        }
        assert!(matches!(save("grande", &"a".repeat(MAX_TEXT + 1), None), Err(FileError::Text)));
        // Nenhum temporário ficou para trás.
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn nao_grava_num_link_nem_num_arquivo_so_leitura() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(outside.path(), "fora").unwrap();
        assert!(av_fake_cli::symlink(outside.path(), &root.path().join("link")));
        let revision = Some(revision(&std::fs::metadata(outside.path()).unwrap()));
        assert!(save_text(root.path(), "link", Save { text: "x".into(), revision }).is_err());
        assert_eq!(std::fs::read_to_string(outside.path()).unwrap(), "fora");

        let path = root.path().join("fixo");
        std::fs::write(&path, "a").unwrap();
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o444)).unwrap();
        // O root grava em qualquer arquivo.
        if std::fs::OpenOptions::new().write(true).open(&path).is_err() {
            let revision = Some(read_path(root.path(), "fixo").unwrap().revision);
            assert!(matches!(save_text(root.path(), "fixo", Save { text: "x".into(), revision }), Err(FileError::Io(_))));
        }
    }

    #[test]
    fn o_arquivo_grande_abre_so_para_ler() {
        let root = tempfile::tempdir().unwrap();
        let path = av_core::paths::canonicalize(root.path()).unwrap();
        let write = |name: &str, size: usize| std::fs::write(path.join(name), "a".repeat(size)).unwrap();
        write("normal", MAX_TEXT);
        write("grande", MAX_TEXT + 1);
        write("demais", MAX_VIEW + 1);
        assert!(!read_path(&path, "normal").unwrap().large);
        let doc = read_path(&path, "grande").unwrap();
        assert!(doc.large);
        assert!(matches!(read_path(&path, "demais"), Err(FileError::Text)));
        let body = Save { text: "curto".into(), revision: Some(doc.revision) };
        assert!(matches!(save_text(&path, "grande", body), Err(FileError::Text)), "o que abre só para ler não é gravado");
        assert_eq!(std::fs::metadata(path.join("grande")).unwrap().len(), MAX_TEXT as u64 + 1);
    }
}
