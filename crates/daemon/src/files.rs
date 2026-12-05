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

const MAX_TEXT: usize = 256 * 1024;
const MAX_ENTRIES: usize = 2000;
static SAVE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Deserialize)]
pub(crate) struct FileQuery {
    #[serde(default)]
    path: String,
}

#[derive(Deserialize)]
pub(crate) struct SaveBody {
    text: String,
    revision: String,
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
    revision: String,
}

#[derive(Debug, thiserror::Error)]
enum FileError {
    #[error("caminho de arquivo inválido")]
    Path,
    #[error("arquivo indisponível: {0}")]
    Io(io::Error),
    #[error("apenas arquivos de texto UTF-8 de até 256 KiB podem ser abertos")]
    Text,
    #[error("o arquivo mudou no disco")]
    Conflict,
}

impl From<io::Error> for FileError {
    /// `InvalidInput` é o [`nofollow`] recusando um nome que é caminho (`\` ou `:` no Windows).
    fn from(value: io::Error) -> Self {
        if value.kind() == io::ErrorKind::InvalidInput { Self::Path } else { Self::Io(value) }
    }
}

/// De onde vêm os arquivos: a pasta de uma tarefa (ou a worktree dela) ou a de um projeto.
#[derive(Clone, Copy)]
enum Scope {
    Task,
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

pub(crate) async fn save(
    State(state): State<AppState>,
    RoutePath(id): RoutePath<Uuid>,
    Query(query): Query<FileQuery>,
    Json(body): Json<SaveBody>,
) -> Response {
    run(state, Scope::Task, id, move |root| save_text(root, &query.path, body)).await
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

pub(crate) async fn project_save(
    State(state): State<AppState>,
    RoutePath(id): RoutePath<Uuid>,
    Query(query): Query<FileQuery>,
    Json(body): Json<SaveBody>,
) -> Response {
    run(state, Scope::Project, id, move |root| save_text(root, &query.path, body)).await
}

/// `path` (relativo a `root`) é um arquivo regular que dá para abrir pelas mesmas regras do editor:
/// cada pasta aberta por descritor sem seguir links, nada em `.git`, o arquivo sem ser link.
pub(crate) fn regular_file_inside(root: &Path, path: &str) -> bool {
    parent(root, path).and_then(|(dir, name)| open_file(&dir, name)).is_ok()
}

fn read_path(root: &Path, path: &str) -> Result<Document, FileError> {
    let (dir, name) = parent(root, path)?;
    read_text(&dir, name)
}

async fn run<T: Serialize + Send + 'static>(
    state: AppState,
    scope: Scope,
    id: Uuid,
    action: impl FnOnce(&Path) -> Result<T, FileError> + Send + 'static,
) -> Response {
    let root = match scope {
        Scope::Project => match state.manager.project_path(id) {
            Ok(path) => path,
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
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(err)) => {
            let status = match &err {
                FileError::Path => StatusCode::BAD_REQUEST,
                FileError::Text => StatusCode::UNSUPPORTED_MEDIA_TYPE,
                FileError::Conflict => StatusCode::CONFLICT,
                FileError::Io(e) if e.kind() == io::ErrorKind::NotFound => StatusCode::NOT_FOUND,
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
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    if path.starts_with('/') || matches!(name, "" | "." | "..") || nofollow::is_git(OsStr::new(name)) {
        return Err(FileError::Path);
    }
    Ok((directory(root, dir)?, OsStr::new(name)))
}

fn list_dir(root: &Path, path: &str) -> Result<Listing, FileError> {
    let dir = directory(root, path)?;
    let mut entries = Vec::new();
    let mut truncated = false;
    for entry in dir.entries()? {
        let (name, kind) = entry?;
        let Some(name) = name.to_str() else {
            continue;
        };
        if nofollow::is_git(OsStr::new(name)) || name.starts_with(".av-save-") {
            continue;
        }
        if !matches!(kind, Kind::File | Kind::Dir) {
            continue;
        }
        if entries.len() == MAX_ENTRIES {
            truncated = true;
            break;
        }
        entries.push(Entry {
            name: name.to_owned(),
            directory: kind == Kind::Dir,
        });
    }
    entries.sort_unstable_by(|a, b| b.directory.cmp(&a.directory).then_with(|| a.name.cmp(&b.name)));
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
/// padrão do Windows: a criação muda quando o salvamento troca o arquivo pelo temporário.
#[cfg(windows)]
fn revision(meta: &std::fs::Metadata) -> String {
    use std::os::windows::fs::MetadataExt;
    format!("{}:{}:{}", meta.file_size(), meta.last_write_time(), meta.creation_time())
}

fn read_text(dir: &Dir, name: &OsStr) -> Result<Document, FileError> {
    let mut file = open_file(dir, name)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_TEXT as u64 {
        return Err(FileError::Text);
    }
    let version = revision(&meta);
    let mut bytes = Vec::new();
    (&mut file).take(MAX_TEXT as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_TEXT || bytes.contains(&0) {
        return Err(FileError::Text);
    }
    let text = String::from_utf8(bytes).map_err(|_| FileError::Text)?;
    if revision(&file.metadata()?) != version || current_revision(dir, name)? != version {
        return Err(FileError::Conflict);
    }
    Ok(Document { text, revision: version })
}

fn current_revision(dir: &Dir, name: &OsStr) -> Result<String, FileError> {
    match open_file(dir, name) {
        Ok(file) => Ok(revision(&file.metadata()?)),
        Err(FileError::Io(e)) if e.kind() == io::ErrorKind::NotFound => Err(FileError::Conflict),
        Err(err) => Err(err),
    }
}

fn save_text(root: &Path, path: &str, body: SaveBody) -> Result<Document, FileError> {
    if body.text.len() > MAX_TEXT || body.text.contains('\0') {
        return Err(FileError::Text);
    }
    let (dir, name) = parent(root, path)?;
    let _save = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if current_revision(&dir, name)? != body.revision {
        return Err(FileError::Conflict);
    }
    let current = read_text(&dir, name)?;
    if current.revision != body.revision {
        return Err(FileError::Conflict);
    }
    if current.text == body.text {
        return Ok(current);
    }
    dir.check_writable(name)?;
    let meta = open_file(&dir, name)?.metadata()?;
    let temp = format!(".av-save-{}", Uuid::new_v4());
    let temp = OsStr::new(&temp);
    let mut file = dir.create_new(temp)?;
    let result = (|| {
        file.write_all(body.text.as_bytes())?;
        Dir::copy_permissions(&file, &meta)?;
        file.sync_all()?;
        if current_revision(&dir, name)? != body.revision {
            return Err(FileError::Conflict);
        }
        dir.rename(temp, name)?;
        Ok(Document { text: body.text, revision: revision(&file.metadata()?) })
    })();
    if result.is_err() {
        let _ = dir.remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impede_saida_da_raiz_e_acesso_a_metadados_do_git() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("segredo"), "fora").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), root.path().join("link")).unwrap();
        std::fs::create_dir(root.path().join(".git")).unwrap();
        std::fs::write(root.path().join("texto"), "dentro").unwrap();
        let lista = list_dir(root.path(), "").unwrap();
        assert_eq!(lista.entries.len(), 1);
        assert_eq!(lista.entries[0].name, "texto");
        for caminho in ["/etc/passwd", "../fora", "link/segredo", ".git/config"] {
            assert!(parent(root.path(), caminho).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path().join("segredo"), root.path().join("arquivo")).unwrap();
            let (dir, name) = parent(root.path(), "arquivo").unwrap();
            assert!(read_text(&dir, name).is_err());
        }
        #[cfg(windows)]
        for caminho in ["texto:fluxo", "a\\..\\texto", "C:texto"] {
            assert!(matches!(parent(root.path(), caminho).and_then(|(d, n)| read_text(&d, n)), Err(FileError::Path)), "{caminho}");
        }
    }

    #[test]
    fn salva_com_a_revisao_atual_e_preserva_edicao_externa() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("codigo");
        std::fs::write(&path, "primeiro").unwrap();
        let (dir, name) = parent(root.path(), "codigo").unwrap();
        let doc = read_text(&dir, name).unwrap();
        let saved = save_text(root.path(), "codigo", SaveBody { text: "segundo".into(), revision: doc.revision }).unwrap();
        assert_eq!(read_text(&dir, name).unwrap().revision, saved.revision);
        std::fs::write(&path, "outro processo").unwrap();
        let result = save_text(root.path(), "codigo", SaveBody { text: "terceiro".into(), revision: saved.revision });
        assert!(matches!(result, Err(FileError::Conflict)));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "outro processo");
    }
}
