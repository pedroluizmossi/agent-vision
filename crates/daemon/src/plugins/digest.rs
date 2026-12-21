//! Resumo SHA-256 do conteúdo da pasta de um plugin (a origem do que roda): gravado na aprovação, mostrado no
//! diálogo de aprovação do app e no `av plugin ls`, e comparado pelo hospedeiro a cada reconciliação.
//!
//! - **O que entra:** toda a pasta, menos a `data/` do topo (o estado do plugin, que muda sozinho). Cada entrada,
//!   em ordem de caminho, entra com o tipo, o caminho relativo e, num arquivo, o bit de execução e o resumo do
//!   conteúdo; num link simbólico, o texto do alvo (o link não é seguido). Mudou um byte, um nome, um modo de
//!   execução ou um link: o resumo muda.
//! - **Não é assinatura.** Diz se o que está na pasta é o que estava quando o usuário aprovou; não diz quem fez.
//!   O registro exige o mesmo resumo para reutilizar privilégios.
//! - **Barato de repetir:** no Unix o resumo de cada arquivo fica guardado pela identidade dele (tamanho, datas de
//!   modificação e de mudança, inode); só o arquivo que mudou é relido. Tetos de entradas e de bytes, como na cópia.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use sha2::{Digest, Sha256};

/// Entradas que o resumo aceita.
const MAX_ENTRIES: usize = 20_000;
/// Bytes que o resumo lê.
const MAX_BYTES: u64 = 1024 * 1024 * 1024;
/// Arquivos guardados no cache (acima disso, ele recomeça).
const MAX_CACHED: usize = 50_000;

/// O que identifica uma versão de um arquivo sem ler o conteúdo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileKey {
    len: u64,
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    changed: (i64, i64),
    #[cfg(unix)]
    inode: (u64, u64),
}

impl FileKey {
    fn of(meta: &std::fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: meta.len(),
            modified: meta.modified().ok(),
            #[cfg(unix)]
            changed: (meta.ctime(), meta.ctime_nsec()),
            #[cfg(unix)]
            inode: (meta.dev(), meta.ino()),
        }
    }
}

/// O resumo de cada arquivo já lido, pela identidade dele.
type Cache = Mutex<HashMap<PathBuf, (FileKey, [u8; 32])>>;

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// O resumo da pasta, como `sha256:<64 hex>`.
pub fn content_digest(dir: &Path) -> Result<String, String> {
    let root = dir.canonicalize().map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut hasher = Sha256::new();
    let mut state = Walk { entries: 0, bytes: 0 };
    walk(&root, Path::new(""), &mut hasher, &mut state)?;
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("sha256:{hex}"))
}

struct Walk {
    entries: usize,
    bytes: u64,
}

fn walk(dir: &Path, rel: &Path, hasher: &mut Sha256, state: &mut Walk) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("não deu para ler {}: {e}", dir.display()))?
        .collect::<Result<_, _>>()
        .map_err(|e| format!("não deu para listar {}: {e}", dir.display()))?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name();
        if rel.as_os_str().is_empty() && name == "data" {
            continue;
        }
        state.entries += 1;
        if state.entries > MAX_ENTRIES {
            return Err(format!("a pasta passa de {MAX_ENTRIES} entradas"));
        }
        let path = rel.join(&name);
        let shown = path.to_str().ok_or("caminho de plugin fora de UTF-8")?;
        // `file_type` e `symlink_metadata` não seguem link.
        let kind = entry.file_type().map_err(|e| format!("{shown}: {e}"))?;
        if kind.is_symlink() {
            let target = std::fs::read_link(entry.path()).map_err(|e| format!("{shown}: {e}"))?;
            record(hasher, b'L', shown, target.as_os_str().as_encoded_bytes());
        } else if kind.is_dir() {
            record(hasher, b'D', shown, b"");
            walk(&entry.path(), &path, hasher, state)?;
        } else if kind.is_file() {
            let meta = entry.metadata().map_err(|e| format!("{shown}: {e}"))?;
            state.bytes += meta.len();
            if state.bytes > MAX_BYTES {
                return Err(format!("a pasta passa de {} MiB", MAX_BYTES / 1024 / 1024));
            }
            let content = file_hash(&entry.path(), &meta)?;
            let mut payload = Vec::with_capacity(33);
            payload.push(executable(&meta) as u8);
            payload.extend_from_slice(&content);
            record(hasher, b'F', shown, &payload);
        } else {
            record(hasher, b'O', shown, b"");
        }
    }
    Ok(())
}

/// Uma entrada no resumo: tipo, caminho e dados, com o tamanho de cada parte (nada de ambiguidade entre nomes).
pub(super) fn record(hasher: &mut Sha256, kind: u8, path: &str, data: &[u8]) {
    hasher.update([kind]);
    hasher.update((path.len() as u64).to_le_bytes());
    hasher.update(path.as_bytes());
    hasher.update((data.len() as u64).to_le_bytes());
    hasher.update(data);
}

#[cfg(unix)]
fn executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn executable(_meta: &std::fs::Metadata) -> bool {
    false
}

/// O resumo do conteúdo de um arquivo, do cache quando ele não mudou.
fn file_hash(path: &Path, meta: &std::fs::Metadata) -> Result<[u8; 32], String> {
    let key = FileKey::of(meta);
    // No Windows, tamanho e data podem coincidir após uma regravação.
    if cfg!(unix) && let Some((cached, hash)) = cache().lock().unwrap_or_else(|e| e.into_inner()).get(path)
        && *cached == key
    {
        return Ok(*hash);
    }
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let hash: [u8; 32] = hasher.finalize().into();
    if !cfg!(unix) { return Ok(hash); }
    let mut cache = cache().lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= MAX_CACHED {
        cache.clear();
    }
    cache.insert(path.to_owned(), (key, hash));
    Ok(hash)
}

/// O começo do resumo, para a tela (`sha256:0123456789ab`).
pub fn short(digest: &str) -> String {
    digest.chars().take("sha256:".len() + 12).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("p");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("plugin.toml"), "id = \"p\"\n").unwrap();
        std::fs::write(dir.join("bin/plugin"), "#!/bin/sh\n").unwrap();
        (tmp, dir)
    }

    #[test]
    fn resumo_muda_com_o_conteudo_e_ignora_data() {
        let (_tmp, dir) = plugin();
        let first = content_digest(&dir).unwrap();
        assert!(first.starts_with("sha256:") && first.len() == 7 + 64, "{first}");
        assert_eq!(content_digest(&dir).unwrap(), first, "estável");
        std::fs::write(dir.join("data/estado"), "muda sozinho").unwrap();
        assert_eq!(content_digest(&dir).unwrap(), first, "data não conta");

        std::fs::write(dir.join("bin/plugin"), "#!/bin/sh\necho outro\n").unwrap();
        let second = content_digest(&dir).unwrap();
        assert_ne!(second, first);
        // Mesmo tamanho, outro byte (o cache não engana: a data de mudança também conta).
        std::fs::write(dir.join("bin/plugin"), "#!/bin/sh\necho outrO\n").unwrap();
        // A data do sistema de arquivos anda em tiques de milissegundos: a regravação logo em seguida pode cair no
        // mesmo, e o teste fixa uma data adiante, como teria uma edição de verdade.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options().write(true).open(dir.join("bin/plugin")).unwrap().set_modified(later).unwrap();
        assert_ne!(content_digest(&dir).unwrap(), second);

        // Nome novo, mesmo conteúdo.
        let before = content_digest(&dir).unwrap();
        std::fs::rename(dir.join("bin/plugin"), dir.join("bin/plugim")).unwrap();
        assert_ne!(content_digest(&dir).unwrap(), before);
        assert_eq!(short(&before).len(), 7 + 12);
    }

    #[cfg(unix)]
    #[test]
    fn modo_de_execucao_e_link_contam_sem_seguir() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, dir) = plugin();
        let before = content_digest(&dir).unwrap();
        std::fs::set_permissions(dir.join("bin/plugin"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let executable = content_digest(&dir).unwrap();
        assert_ne!(executable, before);
        let fora = tempfile::tempdir().unwrap();
        std::fs::write(fora.path().join("alvo"), "a").unwrap();
        std::os::unix::fs::symlink(fora.path().join("alvo"), dir.join("link")).unwrap();
        let linked = content_digest(&dir).unwrap();
        assert_ne!(linked, executable);
        // O alvo do link mudar não muda o resumo (o link não é seguido).
        std::fs::write(fora.path().join("alvo"), "b").unwrap();
        assert_eq!(content_digest(&dir).unwrap(), linked);
    }
}
