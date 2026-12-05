//! Navegador de pastas do host para o diálogo **Adicionar projeto** no navegador (sem o seletor nativo
//! do Tauri, que só existe no app de desktop).
//!
//! # Regras
//!
//! - Só nomes de subpastas: nenhum arquivo é lido, aberto ou resumido. Pastas ocultas (com `.`) ficam de fora.
//! - Quem chama é o token mestre (a rota não tem linha em `scopes.rs`): a listagem mostra o disco que o
//!   usuário enxerga, então não vale para token com escopo nem para plugin.
//! - Não cadastra nada: o cadastro continua em [`Manager::add_project`].

use std::path::PathBuf;

use serde::Serialize;

use super::{Manager, ManagerError, Result};
use crate::paths::expand_home;

/// Uma subpasta: `name` é o nome e `path` o caminho absoluto, para navegar até ela.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub path: String,
}

/// A pasta listada (caminho absoluto, com links resolvidos) e as subpastas dela, por nome.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DirListing {
    pub path: String,
    /// Pasta de cima; `None` na raiz.
    pub parent: Option<String>,
    pub dirs: Vec<DirEntry>,
}

impl Manager {
    /// Subpastas de `path`. Vazio (ou `None`) lista o diretório pessoal; `~` é expandido.
    pub fn browse_dirs(&self, path: Option<&str>) -> Result<DirListing> {
        list_dirs(path)
    }
}

fn list_dirs(path: Option<&str>) -> Result<DirListing> {
    let start = match path.filter(|p| !p.is_empty()) {
        Some(p) => expand_home(p),
        None => crate::paths::home().unwrap_or_else(|| PathBuf::from("/")),
    };
    if !start.is_dir() {
        return Err(ManagerError::Invalid(format!("diretório não existe: {}", start.display())));
    }
    let dir = crate::paths::canonicalize(&start).map_err(anyhow::Error::from)?;
    let entries = std::fs::read_dir(&dir)
        .map_err(|e| ManagerError::Invalid(format!("não foi possível abrir {}: {e}", dir.display())))?;
    let mut dirs: Vec<DirEntry> = entries
        .filter_map(|entry| entry.ok())
        // `is_dir` segue links simbólicos: um link para pasta aparece como pasta.
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (!name.starts_with('.')).then(|| DirEntry { name, path: entry.path().display().to_string() })
        })
        .collect();
    dirs.sort_by_key(|d| d.name.to_lowercase());
    Ok(DirListing {
        path: dir.display().to_string(),
        parent: dir.parent().map(|p| p.display().to_string()),
        dirs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lista_so_as_subpastas_ordenadas_e_sem_ocultas() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("Zeta")).unwrap();
        std::fs::create_dir(root.path().join("alfa")).unwrap();
        std::fs::create_dir(root.path().join(".oculta")).unwrap();
        std::fs::write(root.path().join("arquivo.txt"), "x").unwrap();

        let listing = list_dirs(Some(root.path().to_str().unwrap())).unwrap();

        let names: Vec<&str> = listing.dirs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["alfa", "Zeta"]);
        assert_eq!(listing.path, crate::paths::canonicalize(root.path()).unwrap().display().to_string());
        assert!(listing.parent.is_some());
    }

    #[test]
    fn caminho_que_nao_existe_e_recusado() {
        let err = list_dirs(Some("/nao/existe/av")).unwrap_err();
        assert!(matches!(err, ManagerError::Invalid(_)), "{err:?}");
    }
}
