//! Contexto citado no pedido (`POST /api/projects/{id}/context`): o `@tarefa` e o `@git` do seletor de
//! contexto (ADR 0035) viram uma [`MessageReference`] pronta para a mensagem, com um texto curto. Com a ADR 0128, também uma issue, um pull request e o item de um plugin.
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
//! - O que vem de um provedor ([`fetch`]) é lido antes, fora da thread que lê o banco e a pasta, pelo login do usuário no serviço.
//! - O nome, o endereço e a fonte saem do próprio texto ([`read_reference`]), a mesma leitura das mensagens antigas. Só o item de plugin traz os dele.
//! - Tudo é conteúdo não confiável: passa por [`av_core::redaction::redact`], perde caracteres de
//!   controle e fica em [`MAX_ITEM`] caracteres ([`MAX_FETCHED`] no que vem de um provedor). Pedido inválido falha inteiro, sem itens parciais.

use std::path::{Path, PathBuf};

use av_core::git;
use av_core::integrations::WorkItem;
use av_core::message_reader::read_reference;
use av_core::model::{ContextRef, MAX_REFERENCE_LABEL, MessageReference, ReferenceKind};
use av_core::providers::pulls::PullView;
use av_core::{Manager, ManagerError, Project, Task, WorktreeState};
use av_core::providers::context::PluginContext;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::AppState;
use crate::routes::{ApiError, ApiResult, blocking};

/// Referências por pedido.
pub(crate) const MAX_REFS: usize = 5;
/// Caracteres de cada item devolvido.
pub(crate) const MAX_ITEM: usize = 3000;
/// Os de uma issue, um pull request ou o item de um plugin: a descrição é o que se quer.
pub(crate) const MAX_FETCHED: usize = 8000;
/// Da descrição e de cada comentário, para os comentários caberem.
const MAX_BODY: usize = 5000;
const MAX_COMMENT: usize = 800;
/// Os comentários mais novos que entram.
const MAX_COMMENTS: usize = 5;
/// Caracteres do pedido original dentro do item da tarefa; o resto fica para a resposta.
const MAX_PROMPT: usize = 1000;
/// Caracteres lidos de um campo antes do filtro de segredos (o item é cortado bem antes).
const MAX_INPUT: usize = 20_000;
/// Caminhos alterados listados no item do git.
const MAX_PATHS: usize = 60;

#[derive(Debug, Deserialize)]
pub(crate) struct ContextRequest {
    pub(crate) refs: Vec<ContextRef>,
    /// Tarefa que vai receber o texto, se já existe: precisa ser do projeto, não pode ser citada e dá a
    /// pasta do `git`.
    #[serde(default)]
    pub(crate) task_id: Option<Uuid>,
    /// O idioma da introdução que o agent lê: `en`; sem ele, português.
    #[serde(default)]
    pub(crate) lang: Option<String>,
}

/// O que [`fetch`] leu de um serviço.
pub(crate) enum Fetched {
    Text(String),
    Plugin(PluginContext),
}

/// As referências que moram num serviço, na posição delas no pedido.
pub(crate) async fn fetch(s: &AppState, project_id: Uuid, req: &ContextRequest) -> ApiResult<Vec<Option<Fetched>>> {
    check_refs(&req.refs)?;
    let m = &s.manager;
    let read = req.refs.iter().map(|r| async move {
        Ok::<_, ApiError>(match r {
            ContextRef::WorkItem { provider, id } => {
                let project = blocking(m, move |m| m.project(project_id)).await?;
                let item = s.integrations.get(project, provider.clone(), id).await?;
                let source = m.providers().get(provider).map_or_else(|| provider.to_string(), |info| info.label);
                Some(Fetched::Text(item_text(&source, &item)))
            }
            ContextRef::Pull { number } => {
                let (pull, body) = m.project_pull_words(project_id, *number).await?;
                Some(Fetched::Text(pull_text(&pull, body.as_deref())))
            }
            ContextRef::PluginItem { provider, id } => Some(Fetched::Plugin(m.context_item(project_id, provider, id).await?)),
            ContextRef::Task { .. } | ContextRef::Git | ContextRef::ProjectFile { .. } => None,
        })
    });
    futures_util::future::try_join_all(read).await
}

/// Resolve as referências na ordem do pedido. `fetched`: o que [`fetch`] leu.
pub(crate) fn resolve(m: &Manager, project_id: Uuid, req: &ContextRequest, fetched: &[Option<Fetched>]) -> Result<Vec<MessageReference>, ManagerError> {
    check_refs(&req.refs)?;
    let english = match req.lang.as_deref() {
        None | Some("") => false,
        Some("en") => true,
        Some(other) => return Err(ManagerError::Invalid(format!("idioma inválido: {other}"))),
    };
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
        .enumerate()
        .map(|(at, r)| {
            match fetched.get(at) {
                Some(Some(Fetched::Text(text))) => return Ok(reference(r, &finish(text, MAX_FETCHED), english)),
                Some(Some(Fetched::Plugin(item))) => {
                    let clean = |text: &str| one_line(&finish(text, MAX_REFERENCE_LABEL));
                    let mut made = reference(r, &finish(&item.text, MAX_FETCHED), english);
                    made.label = clean(item.title.as_deref().unwrap_or(&item.source));
                    made.source = Some(clean(&item.source));
                    made.url.clone_from(&item.url);
                    made.fields = item.fields.iter().map(|field| av_core::model::PartField { label: clean(&field.label), value: clean(&field.value) }).collect();
                    return Ok(made);
                }
                _ => {}
            }
            let text = match *r {
                ContextRef::WorkItem { .. } | ContextRef::Pull { .. } | ContextRef::PluginItem { .. } => {
                    return Err(ManagerError::Invalid("a referência não foi lida".into()));
                }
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
            Ok(reference(r, &finish(&text, MAX_ITEM), english))
        })
        .collect()
}

/// A referência pronta para a mensagem. `text` já passou por [`finish`].
fn reference(target: &ContextRef, text: &str, english: bool) -> MessageReference {
    let read = read_reference(text, english);
    let kind = match target {
        ContextRef::WorkItem { .. } => ReferenceKind::Item,
        ContextRef::Pull { .. } => ReferenceKind::Pull,
        ContextRef::Git => ReferenceKind::Git,
        ContextRef::ProjectFile { .. } => ReferenceKind::File,
        ContextRef::PluginItem { .. } => ReferenceKind::Plugin,
        // Tarefa ou chat: o texto diz.
        ContextRef::Task { .. } => read.kind,
    };
    MessageReference { target: Some(target.clone()), kind, label: clip(&read.label, MAX_REFERENCE_LABEL), ..read }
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

/// Uma issue ou um work item: o cabeçalho, a descrição e os últimos comentários.
fn item_text(source: &str, item: &WorkItem) -> String {
    let kind = item.kind.as_deref().unwrap_or("Item");
    let mut out = format!("{} {} de {}: {}", one_line(kind), one_line(&item.id), one_line(source), one_line(&clip(&item.title, 300)));
    let lists = [("Etiquetas", item.labels.join(", ")), ("Responsáveis", item.assignees.join(", "))];
    let lines = [("Estado", item.state.clone().unwrap_or_default())].into_iter().chain(lists).chain([("Endereço", item.url.clone())]);
    for (name, value) in lines.filter(|(_, value)| !value.is_empty()) {
        out.push_str(&format!("\n{name}: {}", one_line(&clip(&value, 300))));
    }
    if let Some(body) = item.body.as_deref().map(str::trim).filter(|body| !body.is_empty()) {
        out.push_str(&format!("\n\nDescrição:\n{}", clip(body, MAX_BODY)));
    }
    let comments = &item.comments[item.comments.len().saturating_sub(MAX_COMMENTS)..];
    if !comments.is_empty() {
        out.push_str("\n\nÚltimos comentários:");
        for comment in comments {
            out.push_str(&format!("\n- {}: {}", one_line(comment.author.as_deref().unwrap_or("?")), clip(comment.body.trim(), MAX_COMMENT)));
        }
    }
    out
}

/// O nome de um valor como a API o escreve (`changes_requested`).
fn name_of(value: impl Serialize) -> String {
    serde_json::to_value(value).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

/// Um pull request: o estado, o CI, o que falta para mesclar e a descrição.
fn pull_text(pull: &PullView, body: Option<&str>) -> String {
    let mut out = format!("Pull request {}: {}\nEstado: {}", pull.number, one_line(&clip(pull.title.as_deref().unwrap_or("sem título"), 300)), name_of(pull.state));
    out.push_str(&format!("\nBranch: {}\nÚltimo commit: {}", one_line(&pull.branch), one_line(&pull.commit)));
    if let Some(standing) = &pull.standing {
        if standing.draft {
            out.push_str("\nRascunho: sim");
        }
        if let Some(merge) = standing.merge {
            out.push_str(&format!("\nMerge: {}", name_of(merge)));
        }
        if let Some(review) = standing.review {
            out.push_str(&format!("\nRevisão: {}", name_of(review)));
        }
    }
    if let Some(size) = &pull.size {
        out.push_str(&format!("\nTamanho: +{} -{} em {} arquivos", size.additions, size.deletions, size.files));
    }
    match (&pull.checks, &pull.checks_error) {
        (Some(checks), _) => {
            out.push_str(&format!("\nCI: {} passaram, {} falharam, {} rodando", checks.passed, checks.failed, checks.pending));
            for check in &checks.failing {
                out.push_str(&format!("\n- falhou: {}{}", one_line(&check.name), check.url.as_ref().map(|url| format!(" ({})", one_line(url))).unwrap_or_default()));
            }
        }
        (None, Some(why)) => out.push_str(&format!("\nCI: não deu para ler ({})", one_line(&clip(why, 200)))),
        (None, None) => {}
    }
    if let Some(body) = body {
        out.push_str(&format!("\n\nDescrição:\n{}", clip(body.trim(), MAX_BODY)));
    }
    out
}

/// Título, estado, pedido e resposta final de uma tarefa citada.
fn task_text(task: &Task) -> String {
    // O título é o que a pessoa vê; o pedido vai a outro agent, inteiro.
    let (shown, prompt) = (task.spec.shown_prompt(), task.spec.full_prompt());
    let prompt = prompt.trim();
    let title = task
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| shown.trim().lines().next().unwrap_or_default());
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
fn finish(text: &str, max: usize) -> String {
    let redacted = av_core::redaction::redact(&clip(text, MAX_INPUT));
    let clean: String = redacted.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    clip(clean.trim(), max)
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
        let out = finish(&text, MAX_ITEM);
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

    #[test]
    fn a_issue_e_o_pull_request_saem_com_o_que_importa() {
        let item: WorkItem = serde_json::from_value(serde_json::json!({
            "provider": "github", "id": "12", "title": "Login aceita\nsenha vazia", "kind": null, "state": "open", "url": "https://github.com/a/b/issues/12",
            "labels": ["bug"], "assignees": [], "updated_at": null, "body": "Passos: entrar sem senha.",
            "comments": (0..8).map(|i| serde_json::json!({ "author": "ana", "created_at": null, "body": format!("comentário {i}") })).collect::<Vec<_>>(),
        })).unwrap();
        let text = item_text("GitHub", &item);
        assert!(text.starts_with("Item 12 de GitHub: Login aceita?senha vazia\nEstado: open\nEtiquetas: bug\nEndereço: https://"), "{text}");
        assert!(text.contains("Descrição:\nPassos") && text.contains("comentário 7") && !text.contains("comentário 2"), "{text}");

        let pull = PullView {
            number: 7, title: Some("Arruma".into()), state: Default::default(), branch: "fix/login".into(), commit: "abc".into(), same_repo: true, created_at: None,
            checks: Some(serde_json::from_value(serde_json::json!({ "passed": 3, "failed": 1, "pending": 0, "failing": [{ "name": "testes" }] })).unwrap()),
            checks_error: None, standing: None, size: None, closes: Vec::new(),
        };
        let text = pull_text(&pull, Some("Recusa a senha vazia."));
        assert!(text.contains("Estado: open") && text.contains("CI: 3 passaram, 1 falharam, 0 rodando\n- falhou: testes") && text.ends_with("Recusa a senha vazia."), "{text}");
        // O que veio do serviço tem um teto maior do que o das outras referências.
        let m = Manager::new(av_core::Store::in_memory().unwrap()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let project = m.add_project(dir.path().to_str().unwrap(), None).unwrap().id;
        let req = ContextRequest { refs: vec![ContextRef::Pull { number: 7 }], task_id: None, lang: Some("en".into()) };
        let items = resolve(&m, project, &req, &[Some(Fetched::Text(format!("{text}{}", "x".repeat(MAX_FETCHED * 2))))]).unwrap();
        assert_eq!(items[0].text.chars().count(), MAX_FETCHED);
        assert_eq!((items[0].kind, items[0].label.as_str(), items[0].lang.as_deref()), (ReferenceKind::Pull, "#7 Arruma", Some("en")));
        assert_eq!(items[0].target, Some(ContextRef::Pull { number: 7 }));
        // O nome, a fonte e o endereço do item saem do texto; os do plugin, da resposta dele.
        let item_ref = ContextRef::WorkItem { provider: "github".parse().unwrap(), id: "12".into() };
        let made = reference(&item_ref, &item_text("GitHub", &item), false);
        assert_eq!((made.kind, made.label.as_str(), made.source.as_deref()), (ReferenceKind::Item, "#12 Login aceita?senha vazia", Some("GitHub")));
        assert_eq!(made.url.as_deref(), Some("https://github.com/a/b/issues/12"));
        let page = PluginContext {
            source: "Wiki".into(), title: Some("Página".into()), text: "Wiki · Página\n\ncorpo".into(), url: Some("https://wiki.exemplo/1".into()),
            fields: vec![av_core::model::PartField { label: "Espaço".into(), value: "Time".into() }],
        };
        let req = ContextRequest { refs: vec![ContextRef::PluginItem { provider: "wiki".parse().unwrap(), id: "1".into() }], task_id: None, lang: None };
        let made = resolve(&m, project, &req, &[Some(Fetched::Plugin(page))]).unwrap().remove(0);
        assert_eq!((made.kind, made.label.as_str(), made.fields.len(), made.url.is_some()), (ReferenceKind::Plugin, "Página", 1, true));
        assert!(resolve(&m, project, &req, &[]).is_err());
        assert!(resolve(&m, project, &ContextRequest { refs: vec![ContextRef::Git], task_id: None, lang: Some("xx".into()) }, &[]).is_err());
    }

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
            refs: vec![ContextRef::ProjectFile { project_id: api, path: path.into() }], task_id: None, lang: None
        }, &[]);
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
