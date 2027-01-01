//! Navegador de pastas do host para o diálogo **Adicionar projeto** no navegador (sem o seletor nativo
//! do Tauri, que só existe no app de desktop) e a busca de projetos dentro de uma pasta, para cadastrar
//! vários de uma vez.
//!
//! # Regras
//!
//! - Só nomes de subpastas e dos `.code-workspace` (para importar um espaço do VS Code): nenhum arquivo é lido, aberto ou resumido. Pastas ocultas (com `.`) ficam de fora.
//! - Quem chama é o token mestre (a rota não tem linha em `scopes.rs`): a listagem mostra o disco que o
//!   usuário enxerga, então não vale para token com escopo nem para plugin.
//! - Não cadastra nada: o cadastro continua em [`Manager::add_project`].
//! - A busca ([`Manager::discover_projects`]) não segue links, não entra em repositório já achado nem em pasta
//!   de dependências ou de build, e para em [`MAX_DEPTH`], [`MAX_VISITED`] e [`MAX_FOUND`].

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{Manager, ManagerError, Result};
use crate::paths::expand_home;
use crate::service_profiles::is_generated_dir;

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
    /// Os espaços de trabalho do VS Code na pasta, para importar.
    pub workspaces: Vec<DirEntry>,
}

/// Níveis de pasta abaixo da escolhida em que a busca entra.
const MAX_DEPTH: usize = 8;
/// Pastas que a busca abre antes de desistir: escolher a raiz do disco não pode travar o daemon.
const MAX_VISITED: usize = 20_000;
/// Projetos que a busca devolve.
const MAX_FOUND: usize = 500;

/// Arquivos que marcam a raiz de um projeto fora do git.
const MANIFESTS: [&str; 9] = [
    "package.json",
    "Cargo.toml",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "pyproject.toml",
    "requirements.txt",
    "go.mod",
    "composer.json",
];

/// Um projeto achado: `git` diz se é um repositório ou só uma pasta com manifesto.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FoundProject {
    pub name: String,
    pub path: String,
    pub git: bool,
}

/// Os projetos dentro de `path` (sem ela mesma), por caminho. `truncated`: a busca parou num limite.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProjectDiscovery {
    pub path: String,
    pub projects: Vec<FoundProject>,
    pub truncated: bool,
}

impl Manager {
    /// Projetos dentro de `path`, em qualquer nível. Vazio quando a própria pasta é o projeto.
    pub fn discover_projects(&self, path: &str) -> Result<ProjectDiscovery> {
        discover(path)
    }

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
    let (mut dirs, mut workspaces) = (Vec::new(), Vec::new());
    for entry in entries.filter_map(|entry| entry.ok()) {
        let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
        if name.starts_with('.') {
            continue;
        }
        let item = DirEntry { name, path: path.display().to_string() };
        // `is_dir` segue links simbólicos: um link para pasta aparece como pasta.
        if path.is_dir() {
            dirs.push(item);
        } else if super::code_workspace::is_workspace_file(&path) {
            workspaces.push(item);
        }
    }
    dirs.sort_by_key(|d| d.name.to_lowercase());
    workspaces.sort_by_key(|d| d.name.to_lowercase());
    Ok(DirListing {
        path: dir.display().to_string(),
        parent: dir.parent().map(|p| p.display().to_string()),
        dirs,
        workspaces,
    })
}

fn discover(path: &str) -> Result<ProjectDiscovery> {
    let start = expand_home(path);
    if path.is_empty() || !start.is_dir() {
        return Err(ManagerError::Invalid(format!("diretório não existe: {}", start.display())));
    }
    let root = crate::paths::canonicalize(&start).map_err(anyhow::Error::from)?;
    let mut scan = Scan { visited: 0, found: 0, truncated: false };
    let mut projects = scan.visit(&root, 0);
    let root_path = root.display().to_string();
    projects.retain(|p| p.path != root_path);
    projects.sort_by_key(|p| p.path.to_lowercase());
    Ok(ProjectDiscovery { path: root_path, projects, truncated: scan.truncated })
}

struct Scan {
    visited: usize,
    found: usize,
    truncated: bool,
}

impl Scan {
    /// Os projetos em `dir`, contando ela mesma. Um repositório fecha a busca ali. Uma pasta com manifesto só é
    /// o projeto quando não há repositório abaixo: um `package.json` perdido não esconde os repositórios.
    fn visit(&mut self, dir: &Path, depth: usize) -> Vec<FoundProject> {
        if self.visited >= MAX_VISITED || self.found >= MAX_FOUND {
            self.truncated = true;
            return Vec::new();
        }
        self.visited += 1;
        // Num repositório é uma pasta; numa worktree ou submódulo, um arquivo.
        if dir.join(".git").symlink_metadata().is_ok() {
            self.found += 1;
            return vec![found(dir, true)];
        }
        // Pasta sem permissão de leitura: fica de fora sem derrubar a busca.
        let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
        let mut manifest = false;
        let mut dirs = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            // `file_type` não segue links: um link para cima faria a busca dar voltas.
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => {
                    if !name.starts_with('.') && !is_generated_dir(&name) {
                        dirs.push(entry.path());
                    }
                }
                Ok(kind) if kind.is_file() => manifest |= MANIFESTS.contains(&name.as_ref()),
                _ => {}
            }
        }
        dirs.sort();
        let mut inside = Vec::new();
        if depth < MAX_DEPTH {
            for child in &dirs {
                inside.extend(self.visit(child, depth + 1));
            }
        } else if !dirs.is_empty() {
            self.truncated = true;
        }
        if manifest && !inside.iter().any(|p| p.git) {
            self.found = self.found - inside.len() + 1;
            return vec![found(dir, false)];
        }
        inside
    }
}

fn found(dir: &Path, git: bool) -> FoundProject {
    let path = dir.display().to_string();
    let name = dir.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
    FoundProject { name, path, git }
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
        std::fs::write(root.path().join("loja.code-workspace"), "{}").unwrap();

        let listing = list_dirs(Some(root.path().to_str().unwrap())).unwrap();

        let names: Vec<&str> = listing.dirs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["alfa", "Zeta"]);
        assert_eq!(listing.workspaces.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["loja.code-workspace"]);
        assert_eq!(listing.path, crate::paths::canonicalize(root.path()).unwrap().display().to_string());
        assert!(listing.parent.is_some());
    }

    #[test]
    fn caminho_que_nao_existe_e_recusado() {
        let err = list_dirs(Some("/nao/existe/av")).unwrap_err();
        assert!(matches!(err, ManagerError::Invalid(_)), "{err:?}");
    }

    fn tree(root: &Path, dirs: &[&str], files: &[&str]) {
        for dir in dirs {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        for file in files {
            std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            std::fs::write(root.join(file), "").unwrap();
        }
    }

    /// Nome e `git` de cada projeto achado, na ordem da resposta.
    fn names(root: &Path) -> Vec<(String, bool)> {
        discover(root.to_str().unwrap()).unwrap().projects.into_iter().map(|p| (p.name, p.git)).collect()
    }

    #[test]
    fn acha_projetos_em_varias_camadas_sem_entrar_neles() {
        let root = tempfile::tempdir().unwrap();
        tree(
            root.path(),
            &[
                "azure/pedidos/backend/api/.git",
                "azure/pedidos/backend/api/modulo/.git",
                "azure/pedidos/frontend/web/.git",
                "azure/vazia",
                "node_modules/dep/.git",
                ".oculta/repo/.git",
            ],
            &["scripts/pyproject.toml", "scripts/sub/package.json", "worktree/.git"],
        );
        assert_eq!(
            names(root.path()),
            [("api".into(), true), ("web".into(), true), ("scripts".into(), false), ("worktree".into(), true)]
        );
    }

    #[test]
    fn pula_as_pastas_geradas_e_entra_em_bin() {
        let root = tempfile::tempdir().unwrap();
        tree(root.path(), &["bin/ferramenta/.git", "obj/modelo/.git", "venv/dep/.git", "out/dep/.git", "target/dep/.git"], &[]);
        assert_eq!(names(root.path()), [("ferramenta".into(), true), ("modelo".into(), true)]);
    }

    #[test]
    fn manifesto_solto_nao_esconde_os_repositorios_de_baixo() {
        let root = tempfile::tempdir().unwrap();
        tree(root.path(), &["grupo/a/.git", "grupo/b/.git"], &["grupo/package.json", "package.json"]);
        assert_eq!(names(root.path()), [("a".into(), true), ("b".into(), true)]);
    }

    #[test]
    fn a_propria_pasta_do_projeto_nao_traz_outros() {
        let root = tempfile::tempdir().unwrap();
        tree(root.path(), &["repo/.git", "repo/pacote/.git"], &["app/package.json", "app/web/package.json"]);
        assert!(names(&root.path().join("repo")).is_empty());
        assert!(names(&root.path().join("app")).is_empty());
        assert!(matches!(discover("/nao/existe/av"), Err(ManagerError::Invalid(_))));
        assert!(matches!(discover(""), Err(ManagerError::Invalid(_))));
    }

    #[cfg(unix)]
    #[test]
    fn a_busca_nao_segue_links() {
        let root = tempfile::tempdir().unwrap();
        tree(root.path(), &["a/repo/.git"], &[]);
        std::os::unix::fs::symlink(root.path(), root.path().join("a/volta")).unwrap();
        assert_eq!(names(root.path()), [("repo".into(), true)]);
    }
}
