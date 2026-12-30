//! Imagens que a CLI só cita pelo caminho (o `read_file` do Antigravity): o daemon lê o arquivo na hora, para a
//! conversa mostrá-lo mesmo que ele mude ou suma depois (ADR 0029).
//!
//! **O caminho é texto do agent.** Só vale um arquivo dentro das pastas da tarefa (a do agent, a worktree inteira, a
//! do projeto e a dos anexos dela) ou da conversa dela no Antigravity (`brain/<sessão>`), aberto nível a nível sem
//! seguir link (`nofollow`), nunca em `.git`, até [`MAX_ATTACHMENT_BYTES`]. O resto fica de fora em silêncio: a
//! ferramenta continua no log, sem a imagem. O tipo é conferido pelos bytes em `Manager::keep_tool_images`.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use super::{MAX_ATTACHMENT_BYTES, Manager};
use crate::model::{AgentKind, Task, ToolImage};
use crate::nofollow::{self, Dir};

impl Manager {
    /// Lê para `data` as imagens que vieram só com o caminho. Quem chama grava em seguida (`keep_tool_images`), que
    /// tira as que não deu para ler.
    pub(super) fn read_local_images(&self, task: &Task, images: &mut [ToolImage]) {
        use base64::Engine;
        if images.iter().all(|i| i.source_path.is_none()) {
            return;
        }
        let roots = self.image_roots(task);
        for image in images {
            let Some(path) = image.source_path.take() else { continue };
            match read_inside(&path, &roots) {
                Some(bytes) => image.data = Some(base64::engine::general_purpose::STANDARD.encode(bytes)),
                None => tracing::debug!(task = %task.id, "imagem lida pelo agent fora das pastas da tarefa ou ilegível"),
            }
        }
    }

    /// Uma imagem que o agent entrega pelo caminho à ferramenta de um plugin: relativo à pasta em que ele roda, ou absoluto dentro
    /// das pastas da tarefa. As regras são as das que a conversa mostra. O erro diz ao agent o que corrigir.
    pub fn task_image(&self, task: uuid::Uuid, path: &str, max_bytes: usize) -> std::result::Result<(Vec<u8>, &'static str), String> {
        let task = self.get_task(task).map_err(|e| e.to_string())?;
        let full = if crate::paths::is_absolute(path) { path.to_owned() } else { Path::new(task.run_dir()).join(path).display().to_string() };
        let bytes = read_inside(&full, &self.image_roots(&task))
            .ok_or_else(|| format!("não deu para ler a imagem `{path}`: ela precisa ser um arquivo dentro da pasta da tarefa"))?;
        if bytes.len() > max_bytes {
            return Err(format!("a imagem `{path}` tem {} KB, e o limite é {} KB", bytes.len() / 1024, max_bytes / 1024));
        }
        let mime = crate::images::mime(&bytes, crate::images::Svg::Accept)
            .ok_or_else(|| format!("`{path}` não é PNG, JPEG, GIF, WebP, AVIF nem SVG"))?;
        Ok((bytes, mime))
    }

    /// Um arquivo qualquer que o agent entrega à ferramenta de um plugin oficial, pelas mesmas regras de [`Self::task_image`], menos o tipo.
    pub fn task_file(&self, task: uuid::Uuid, path: &str, max_bytes: usize) -> std::result::Result<Vec<u8>, String> {
        let task = self.get_task(task).map_err(|e| e.to_string())?;
        let full = if crate::paths::is_absolute(path) { path.to_owned() } else { Path::new(task.run_dir()).join(path).display().to_string() };
        let bytes = read_inside(&full, &self.image_roots(&task))
            .ok_or_else(|| format!("não deu para ler `{path}`: ele precisa ser um arquivo dentro da pasta da tarefa, até {} MB", max_bytes / 1024 / 1024))?;
        if bytes.len() > max_bytes {
            return Err(format!("`{path}` tem {} KB, e o limite é {} KB", bytes.len() / 1024, max_bytes / 1024));
        }
        Ok(bytes)
    }

    fn image_roots(&self, task: &Task) -> Vec<PathBuf> {
        let mut roots = vec![PathBuf::from(task.run_dir()), PathBuf::from(&task.spec.cwd)];
        roots.extend(task.worktree.as_ref().map(|w| PathBuf::from(&w.path)));
        roots.extend(crate::paths::canonicalize(self.attachments_dir(task.id)));
        if task.spec.agent == AgentKind::Agy
            && let Some(session) = task.session_id.as_deref()
            && let Some(home) = crate::sessions::agy_home()
        {
            roots.extend(brain_dir(&home, session));
        }
        roots
    }
}

/// A pasta de uma conversa do Antigravity, onde ele guarda o que gera (capturas, rascunhos).
fn brain_dir(home: &Path, session: &str) -> Option<PathBuf> {
    let safe = !session.is_empty() && session.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    // Só a parte do usuário pode ser link (uma pasta pessoal em outro disco); de `brain` para baixo, não.
    safe.then(|| crate::paths::canonicalize(home).ok()).flatten().map(|home| home.join("brain").join(session))
}

fn read_inside(path: &str, roots: &[PathBuf]) -> Option<Vec<u8>> {
    // Um caminho de rede nem é tocado: abri-lo no Windows manda credenciais ao servidor.
    if path.starts_with("//") || path.starts_with("\\\\") || !crate::paths::is_absolute(path) {
        return None;
    }
    let path = Path::new(path);
    roots.iter().filter(|root| crate::paths::path_within(path, root)).find_map(|root| {
        let inside: Vec<_> = path.components().skip(root.components().count()).collect();
        let (last, dirs) = inside.split_last()?;
        let name = |c: &Component| match c {
            Component::Normal(name) if !nofollow::is_git(name) => Some(name.to_os_string()),
            _ => None,
        };
        let mut dir = Dir::open(root).ok()?;
        for component in dirs {
            dir = dir.open_dir(&name(component)?).ok()?;
        }
        let file = dir.open_regular(&name(last)?).ok()??;
        let limit = MAX_ATTACHMENT_BYTES as u64;
        if file.metadata().ok()?.len() > limit {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(limit + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() <= MAX_ATTACHMENT_BYTES).then_some(bytes)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canonical(dir: &tempfile::TempDir) -> PathBuf {
        crate::paths::canonicalize(dir.path()).unwrap()
    }

    #[test]
    fn so_le_dentro_das_pastas_sem_subir_nem_entrar_no_git() {
        let (task, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (root, other) = (canonical(&task), canonical(&outside));
        std::fs::create_dir_all(root.join("telas")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join("telas/a.png"), b"imagem").unwrap();
        std::fs::write(root.join(".git/b.png"), b"git").unwrap();
        std::fs::write(other.join("c.png"), b"fora").unwrap();
        let roots = [root.clone()];
        let read = |path: PathBuf| read_inside(&path.display().to_string(), &roots);
        assert_eq!(read(root.join("telas").join("a.png")).as_deref(), Some(&b"imagem"[..]));
        assert_eq!(read(root.join(".git").join("b.png")), None);
        assert_eq!(read(other.join("c.png")), None);
        assert_eq!(read(root.join("..").join(other.file_name().unwrap()).join("c.png")), None);
        assert_eq!(read(root.join("sumiu.png")), None);
        assert_eq!(read(root.join("telas")), None, "pasta não é arquivo");
        for network in ["//servidor/pasta/a.png", "\\\\servidor\\pasta\\a.png", "telas/a.png"] {
            assert_eq!(read_inside(network, &roots), None, "{network}");
        }
    }

    #[test]
    fn grande_demais_fica_de_fora() {
        let task = tempfile::tempdir().unwrap();
        let root = canonical(&task);
        let file = std::fs::File::create(root.join("a.png")).unwrap();
        file.set_len(MAX_ATTACHMENT_BYTES as u64 + 1).unwrap();
        assert!(read_inside(&root.join("a.png").display().to_string(), std::slice::from_ref(&root)).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn link_no_caminho_ou_no_arquivo_nao_e_seguido() {
        let (task, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (root, other) = (canonical(&task), canonical(&outside));
        std::fs::write(other.join("c.png"), b"fora").unwrap();
        std::os::unix::fs::symlink(&other, root.join("pasta")).unwrap();
        std::os::unix::fs::symlink(other.join("c.png"), root.join("c.png")).unwrap();
        for path in [root.join("pasta/c.png"), root.join("c.png")] {
            assert_eq!(read_inside(&path.display().to_string(), std::slice::from_ref(&root)), None, "{}", path.display());
        }
    }

    #[test]
    fn a_pasta_da_conversa_e_so_a_da_sessao() {
        let home = tempfile::tempdir().unwrap();
        let root = canonical(&home);
        assert_eq!(brain_dir(&root, "c90ec129-bb11"), Some(root.join("brain").join("c90ec129-bb11")));
        for bad in ["", "..", "a/b", "a\\b"] {
            assert_eq!(brain_dir(&root, bad), None, "{bad}");
        }
    }
}
