//! Token mestre da API do daemon.
//!
//! Fica no arquivo `token`, ao lado do banco, com modo 0600: quem consegue ler o arquivo é o próprio
//! usuário (e o que roda como ele, como os agents). O daemon o lê ao subir; a CLI `av` e o app o leem
//! para falar com o daemon. Banco em memória (caminho vazio ou `:memory:`, nos testes) fica com um
//! token só em memória.
//!
//! O arquivo nasce de forma atômica: o token vai para um arquivo temporário 0600, que ganha o nome
//! final por `hard_link` (falha se o arquivo já existe). Dois processos subindo juntos ficam com o
//! mesmo token, e ninguém lê um arquivo pela metade.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Context;

/// Nome do arquivo, na pasta do banco.
pub const FILE_NAME: &str = "token";

/// Variável com o token para os clientes (CLI); ganha do arquivo.
pub const TOKEN_ENV: &str = "AV_TOKEN";

/// Onde fica o token do banco `db`. `None` para banco em memória.
pub fn path_for(db: &Path) -> Option<PathBuf> {
    sibling(db, FILE_NAME)
}

/// O arquivo `name` na pasta do banco. `None` para banco em memória.
pub(crate) fn sibling(db: &Path, name: &str) -> Option<PathBuf> {
    if db.as_os_str().is_empty() || db == Path::new(":memory:") {
        return None;
    }
    Some(db.with_file_name(name))
}

/// Lê o token do banco `db`, criando o arquivo se ainda não existe. Corrige o modo para 0600 se
/// alguém o afrouxou.
pub fn load_or_create(db: &Path) -> anyhow::Result<String> {
    let Some(path) = path_for(db) else {
        return Ok(av_core::secret::random_token());
    };
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("falha ao criar {}", dir.display()))?;
    }
    if let Some(token) = read_file(&path)? {
        return Ok(token);
    }
    let token = av_core::secret::random_token();
    let tmp = write_temp(&path, &token)?;
    let linked = std::fs::hard_link(&tmp, &path);
    let _ = std::fs::remove_file(&tmp);
    match linked {
        Ok(()) => Ok(token),
        // Outro processo criou antes: vale o dele.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            read_file(&path)?.with_context(|| format!("{} está vazio", path.display()))
        }
        Err(e) => Err(e).with_context(|| format!("falha ao criar {}", path.display())),
    }
}

/// Lê o token sem criar nada. `None` se o arquivo não existe (o daemon ainda não subiu com esse banco).
pub fn read(db: &Path) -> anyhow::Result<Option<String>> {
    match path_for(db) {
        Some(path) => read_file(&path),
        None => Ok(None),
    }
}

/// Troca o token por um novo. O daemon só lê o arquivo ao subir: o token novo vale a partir da
/// próxima subida.
pub fn rotate(db: &Path) -> anyhow::Result<String> {
    let path = path_for(db).context("banco em memória não tem arquivo de token")?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let token = av_core::secret::random_token();
    let tmp = write_temp(&path, &token)?;
    std::fs::rename(&tmp, &path).with_context(|| format!("falha ao gravar {}", path.display()))?;
    Ok(token)
}

/// Token que um cliente usa: `AV_TOKEN` ou o arquivo ao lado do banco (`AV_DB` ou o padrão).
pub fn client_token() -> anyhow::Result<Option<String>> {
    if let Some(token) = std::env::var(TOKEN_ENV).ok().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()) {
        return Ok(Some(token));
    }
    read(&client_db_path())
}

/// O banco que o daemon local usaria: `AV_DB` ou o caminho padrão.
pub fn client_db_path() -> PathBuf {
    std::env::var_os("AV_DB").map(PathBuf::from).unwrap_or_else(crate::default_db_path)
}

pub(crate) fn read_file(path: &Path) -> anyhow::Result<Option<String>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("falha ao ler {}", path.display())),
    };
    restrict(path)?;
    let token = text.trim();
    anyhow::ensure!(!token.is_empty(), "{} está vazio; apague o arquivo para gerar outro", path.display());
    Ok(Some(token.to_owned()))
}

/// Grava o valor num arquivo temporário 0600 ao lado do definitivo.
pub(crate) fn write_temp(path: &Path, token: &str) -> anyhow::Result<PathBuf> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or(FILE_NAME);
    let tmp = path.with_file_name(format!(".{name}-{}", uuid::Uuid::new_v4().simple()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp).with_context(|| format!("falha ao criar {}", tmp.display()))?;
    file.write_all(token.as_bytes())?;
    file.sync_all()?;
    Ok(tmp)
}

#[cfg(unix)]
fn restrict(path: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode() & 0o777;
    if mode != 0o600 {
        tracing::warn!("{} tinha modo {mode:o}; voltou para 600", path.display());
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn restrict(_: &Path) -> anyhow::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banco_em_memoria_nao_grava_arquivo() {
        assert_eq!(path_for(Path::new("")), None);
        assert_eq!(path_for(Path::new(":memory:")), None);
        let a = load_or_create(Path::new("")).unwrap();
        assert_eq!(a.len(), 64);
        assert_ne!(a, load_or_create(Path::new("")).unwrap());
    }

    #[test]
    fn cria_uma_vez_le_depois_e_troca() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("dados").join("agent-vision.db");
        assert_eq!(read(&db).unwrap(), None);
        let token = load_or_create(&db).unwrap();
        assert_eq!(load_or_create(&db).unwrap(), token);
        assert_eq!(read(&db).unwrap(), Some(token.clone()));
        let novo = rotate(&db).unwrap();
        assert_ne!(novo, token);
        assert_eq!(load_or_create(&db).unwrap(), novo);
        // Nenhum temporário sobra na pasta.
        let names: Vec<_> = std::fs::read_dir(db.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, [std::ffi::OsString::from(FILE_NAME)]);
    }

    // Só no Unix: permissões 0600 (no Windows o arquivo fica no perfil do usuário, com a ACL dele).
    #[cfg(unix)]
    #[test]
    fn arquivo_com_modo_0600_e_modo_corrigido() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("agent-vision.db");
        load_or_create(&db).unwrap();
        let path = path_for(&db).unwrap();
        let mode = || std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(), 0o600);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        load_or_create(&db).unwrap();
        assert_eq!(mode(), 0o600);
        rotate(&db).unwrap();
        assert_eq!(mode(), 0o600);
    }

    #[test]
    fn arquivo_vazio_e_erro() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("agent-vision.db");
        std::fs::write(path_for(&db).unwrap(), "  \n").unwrap();
        assert!(load_or_create(&db).is_err());
    }
}
