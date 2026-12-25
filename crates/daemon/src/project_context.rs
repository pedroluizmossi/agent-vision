//! Contexto citado no pedido (`POST /api/projects/{id}/context`): o `@tarefa` e o `@git` do seletor de
//! contexto (ADR 0035) viram um texto curto que o app põe na mensagem.
//!
//! Regras:
//! - Só o token mestre (a rota não tem linha em `scopes.rs`): o texto vem de outras tarefas e da pasta do
//!   projeto.
//! - Tarefa citada só do mesmo projeto, o mais específico que contém o `cwd` dela, e nunca a tarefa de
//!   destino. Chats valem. Sai título, estado, pedido e resposta final; nada de log, evento, caminho,
//!   sessão, custo, notas, etiquetas ou `meta`.
//! - Git: branch, último commit e caminhos alterados, **sem o conteúdo**, lidos com `av_core::git`
//!   (libgit2, nunca o binário). Com tarefa de destino, a pasta é a dela (`Task::run_dir`): a worktree,
//!   se a tarefa for isolada. Worktree que não está aberta é erro, para não descrever outro checkout.
//! - Tudo é conteúdo não confiável: passa por [`av_core::redaction::redact`], perde caracteres de
//!   controle e fica em [`MAX_ITEM`] caracteres. Pedido inválido falha inteiro, sem itens parciais.

use std::path::{Path, PathBuf};

use av_core::git;
use av_core::{Manager, ManagerError, Project, Task, WorktreeState};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Referências por pedido.
pub(crate) const MAX_REFS: usize = 5;
/// Caracteres de cada item devolvido.
pub(crate) const MAX_ITEM: usize = 3000;
/// Caracteres do pedido original dentro do item da tarefa; o resto fica para a resposta.
const MAX_PROMPT: usize = 1000;
/// Caracteres lidos de um campo antes do filtro de segredos (o item é cortado bem antes).
const MAX_INPUT: usize = 20_000;
/// Caminhos alterados listados no item do git.
const MAX_PATHS: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum ContextRef {
    Task { id: Uuid },
    Git,
    ProjectFile {
        #[serde(rename = "projectId")]
        project_id: Uuid,
        path: String,
    },
}

#[derive(Debug, Deserialize)]
pub(crate) struct ContextRequest {
    pub(crate) refs: Vec<ContextRef>,
    /// Tarefa que vai receber o texto, se já existe: precisa ser do projeto, não pode ser citada e dá a
    /// pasta do `git`.
    #[serde(default)]
    pub(crate) task_id: Option<Uuid>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ContextItem {
    pub(crate) text: String,
}

/// Resolve as referências na ordem do pedido.
pub(crate) fn resolve(m: &Manager, project_id: Uuid, req: &ContextRequest) -> Result<Vec<ContextItem>, ManagerError> {
    check_refs(&req.refs)?;
    let project = m.project(project_id)?;
    let in_project = |task: &Task| -> Result<(), ManagerError> {
        match m.project_for_dir(task.origin())? {
            Some(p) if p.id == project.id => Ok(()),
            _ => Err(ManagerError::Invalid(format!("a tarefa {} não é deste projeto", task.id))),
        }
    };
    let target = match req.task_id {
        Some(id) => {
            let task = m.get_task(id)?;
            in_project(&task)?;
            Some(task)
        }
        None => None,
    };
    req.refs
        .iter()
        .map(|r| {
            let text = match *r {
                ContextRef::Task { id } => {
                    if req.task_id == Some(id) {
                        return Err(ManagerError::Invalid("a tarefa não pode citar a si mesma".into()));
                    }
                    let task = m.get_task(id)?;
                    in_project(&task)?;
                    task_text(&task)
                }
                ContextRef::ProjectFile {
                    project_id: source,
                    ref path,
                } => {
                    let denied = || ManagerError::Invalid("arquivo indisponível ou sem espaço em comum".into());
                    if !m.share_workspace(source, project_id)? {
                        return Err(denied());
                    }
                    let other = m.project(source)?;
                    let root = Path::new(&other.path);
                    // O índice usa / em todas as plataformas. Atribua o arquivo ao projeto
                    // pelos mesmos componentes que o editor abrirá sem seguir links.
                    if path.split('/').any(|part| {
                        matches!(part, "" | "." | "..")
                            || (cfg!(windows) && (part.contains(['\\', ':']) || part.ends_with(['.', ' '])))
                    }) {
                        return Err(denied());
                    }
                    let full = root.join(path);
                    if !m.project_for_dir(&full.to_string_lossy())?.is_some_and(|p| p.id == source) {
                        return Err(denied());
                    }
                    let text = crate::files::context_text(root, path).ok_or_else(denied)?;
                    format!("{} · {}\n{}", other.name, path, text)
                }
                ContextRef::Git => git_text(&git_dir(&project, target.as_ref())?)?,
            };
            Ok(ContextItem { text: finish(&text) })
        })
        .collect()
}

fn check_refs(refs: &[ContextRef]) -> Result<(), ManagerError> {
    if refs.is_empty() || refs.len() > MAX_REFS {
        return Err(ManagerError::Invalid(format!("cite de 1 a {MAX_REFS} referências")));
    }
    if refs.iter().enumerate().any(|(i, r)| refs[..i].contains(r)) {
        return Err(ManagerError::Invalid("referência repetida".into()));
    }
    Ok(())
}

/// Título, estado, pedido e resposta final de uma tarefa citada.
fn task_text(task: &Task) -> String {
    let prompt = task.spec.prompt.trim();
    let title = task
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| prompt.lines().next().unwrap_or_default());
    let kind = if task.spec.chat { "Chat" } else { "Tarefa" };
    let id = task.id.to_string();
    let mut out = format!(
        "{kind} {}: {}\nEstado: {}\n\nPedido:\n{}",
        &id[..8],
        one_line(&clip(title, 200)),
        task.status.as_str(),
        clip(prompt, MAX_PROMPT),
    );
    match task.summary.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(summary) => {
            let label = if !task.status.is_settled() {
                "Última resposta"
            } else if task.status.succeeded() {
                "Resposta final"
            } else {
                "Motivo do fim"
            };
            out.push_str(&format!("\n\n{label}:\n{}", clip(&av_core::panels::to_text(summary), MAX_INPUT)));
        }
        None => out.push_str("\n\nSem resposta ainda."),
    }
    out
}

/// Pasta lida pelo `@git`: a da tarefa de destino, se houver, senão a do projeto.
fn git_dir(project: &Project, target: Option<&Task>) -> Result<PathBuf, ManagerError> {
    let Some(task) = target else { return Ok(PathBuf::from(&project.path)) };
    if (task.spec.isolated && task.worktree.is_none()) || task.worktree.as_ref().is_some_and(|w| w.state != WorktreeState::Active) {
        return Err(ManagerError::Invalid("a worktree da tarefa de destino não está mais aberta".into()));
    }
    let dir = PathBuf::from(task.run_dir());
    if !dir.is_dir() {
        return Err(ManagerError::Invalid("a pasta da tarefa de destino não existe mais".into()));
    }
    Ok(dir)
}

/// Branch, último commit, upstream e caminhos alterados da pasta, sem o conteúdo dos arquivos.
fn git_text(dir: &Path) -> Result<String, ManagerError> {
    let (info, changes) = git::context_status(dir, MAX_PATHS)
        .map_err(ManagerError::Internal)?
        .ok_or_else(|| ManagerError::Invalid("a pasta não está num repositório git".into()))?;
    let mut out = String::from("Git (estado local, sem o conteúdo dos arquivos)\n");
    match &info.branch {
        Some(branch) => out.push_str(&format!("Branch: {}\n", one_line(branch))),
        None => out.push_str("Branch: nenhuma (HEAD destacado)\n"),
    }
    match &info.head {
        Some(head) => out.push_str(&format!("Último commit: {} {}\n", head.short_id, one_line(&clip(&head.summary, 200)))),
        None => out.push_str("Último commit: nenhum\n"),
    }
    if let Some(upstream) = &info.upstream {
        out.push_str(&format!("Upstream: {} (à frente {}, atrás {})\n", one_line(upstream), info.ahead, info.behind));
    }
    if info.conflicted > 0 {
        out.push_str(&format!("Em conflito: {}\n", info.conflicted));
    }
    if changes.entries.is_empty() {
        out.push_str("Sem alterações locais.");
        return Ok(out);
    }
    let total = changes.entries.len() + changes.omitted;
    out.push_str(&format!("Arquivos alterados ({total}):\n"));
    for (mark, path) in changes.entries {
        out.push_str(&format!("{mark} {}\n", one_line(&path)));
    }
    if changes.omitted > 0 {
        out.push_str(&format!("... e mais {}\n", changes.omitted));
    }
    Ok(out.trim_end().to_owned())
}

/// Até `max` caracteres, com `…` no lugar do que ficou de fora.
fn clip(text: &str, max: usize) -> String {
    if text.chars().nth(max).is_none() {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Nome ou caminho numa linha só: um `\n` num nome de arquivo não inventa linha no texto.
fn one_line(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { '?' } else { c }).collect()
}

/// Filtro de segredos, sem caracteres de controle (menos quebra de linha e tab) e no tamanho do item.
fn finish(text: &str) -> String {
    let redacted = av_core::redaction::redact(&clip(text, MAX_INPUT));
    let clean: String = redacted.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    clip(clean.trim(), MAX_ITEM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limites_e_repeticao_das_referencias() {
        let task = ContextRef::Task { id: Uuid::new_v4() };
        assert!(check_refs(&[]).is_err());
        assert!(check_refs(&vec![ContextRef::Git; 6]).is_err());
        assert!(check_refs(&[task.clone(), ContextRef::Git, task.clone()]).is_err());
        assert!(check_refs(&[ContextRef::Git, ContextRef::Git]).is_err());
        assert!(check_refs(&[task, ContextRef::Git]).is_ok());
    }

    #[test]
    fn item_sai_sem_segredo_sem_controle_e_no_limite() {
        let text = format!("token=ghp_{}\x1b[31m vermelho\n{}", "a".repeat(36), "x".repeat(MAX_INPUT * 2));
        let out = finish(&text);
        assert!(!out.contains("ghp_"), "{out}");
        assert!(!out.contains('\x1b'));
        assert_eq!(out.chars().count(), MAX_ITEM);
        assert!(out.ends_with('…'));
        assert_eq!(one_line("a\nb\rc"), "a?b?c");
    }
}

#[cfg(test)]
mod workspace_tests {
    use super::*;

    #[tokio::test]
    async fn workspace_exige_vinculo_direto_e_arquivo_do_projeto_escolhido() {
        let m = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let project = |name: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("README.md"), "contrato").unwrap();
            m.add_project(path.to_str().unwrap(), None).unwrap().id
        };
        let front = project("front");
        let api = project("api");
        let other = project("outro");
        project("api/interno");
        project("api/pasta/privado");
        let add = |name: &str, id| m.save_workspace(None, av_core::Workspace {
            name: name.into(), projects: vec![front, id], ..Default::default()
        }).unwrap().id;
        let a = add("A", api);
        let b = add("B", other);
        let read = |target, path: &str| resolve(&m, target, &ContextRequest {
            refs: vec![ContextRef::ProjectFile { project_id: api, path: path.into() }], task_id: None
        });
        assert!(read(front, "README.md").unwrap()[0].text.contains("contrato"));
        assert!(read(other, "README.md").is_err());
        assert!(read(front, "interno/README.md").is_err());
        for path in ["pasta/privado/README.md", "pasta//privado/README.md", "pasta/./privado/README.md"] {
            assert!(read(front, path).is_err(), "{path}");
        }
        assert!(read(front, "../front/README.md").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("README.md", dir.path().join("api/link")).unwrap();
            assert!(read(front, "link").is_err());
        }
        let backup = add("Outro espaço direto", api);
        m.delete_workspace(a).unwrap();
        assert!(read(front, "README.md").is_ok());
        m.delete_workspace(backup).unwrap();
        assert!(read(front, "README.md").is_err());
        assert_eq!(m.workspaces().unwrap()[0].id, b);
    }
}
