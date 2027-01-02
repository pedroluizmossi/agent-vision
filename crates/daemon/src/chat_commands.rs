//! Os comandos da conversa (ADR 0125): a lista para o menu e o que fazer com a mensagem que é um deles.
//!
//! - **A mensagem passa por aqui antes da CLI** ([`intercept`]). O nome que não é de um comando conhecido segue para ela, menos com o
//!   prefixo `av:`, que é nosso: a CLI só diria que não conhece.
//! - **Só o token mestre roda um comando**: nenhum token com escopo, plugin ou agent o dispara por uma mensagem.
//! - Os do app e os da biblioteca são do core (`manager/chat_commands.rs`). Os de um plugin saem do manifesto
//!   (`[[contributes.chat_commands]]`): ou rodam um workflow da biblioteca, ou o plugin os atende (`chat/command`).
//! - **A resposta do plugin é gravada quando a conversa estiver sem turno** ([`keep_answer`]): o usuário pode ter mandado outra mensagem.

use std::time::Duration;

use av_core::chat_commands::{ChatCommand, ChatCommandSource, PREFIX, split_name};
use av_core::manager::CommandWorkflow;
use av_core::{Autonomy, Manager, Task};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::plugins::manifest::ChatCommandContribution;
use crate::routes::{ApiResult, blocking, error};
use crate::scopes::{Caller, forbidden};

/// De quanto em quanto tempo a resposta de um plugin tenta entrar na conversa, e por quanto.
const RETRY: Duration = Duration::from_secs(2);
const MAX_RETRIES: usize = 1800;

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/chat-commands", get(list))
}

/// Um comando oferecido por um plugin ligado.
struct Offered {
    plugin: String,
    /// O maior acesso aprovado para ele.
    ceiling: Autonomy,
    declared: ChatCommandContribution,
    command: ChatCommand,
}

#[derive(Deserialize)]
struct ListQuery {
    /// A conversa em que o menu abre: os plugins presos a outros projetos ficam de fora.
    #[serde(default)]
    task: Option<Uuid>,
}

async fn list(State(s): State<AppState>, Query(q): Query<ListQuery>) -> ApiResult<Json<Vec<ChatCommand>>> {
    let project = match q.task {
        Some(id) => blocking(&s.manager, move |m| project_of(m, id)).await?,
        None => None,
    };
    let mut all = blocking(&s.manager, |m| m.chat_commands()).await?;
    all.extend(offered(&s, project).await?.into_iter().map(|o| o.command));
    Ok(Json(all))
}

fn project_of(m: &Manager, task: Uuid) -> Result<Option<Uuid>, av_core::ManagerError> {
    Ok(m.project_for_dir(m.get_task(task)?.origin())?.map(|p| p.id))
}

/// Os comandos dos plugins ligados que alcançam o projeto.
async fn offered(s: &AppState, project: Option<Uuid>) -> ApiResult<Vec<Offered>> {
    let plugins = s.plugin_hosts.approved().await;
    let library = if plugins.iter().any(|p| p.manifest.contributes.chat_commands.iter().any(|c| c.workflow.is_some())) {
        blocking(&s.manager, |m| m.workflows()).await?
    } else {
        Vec::new()
    };
    let project = project.map(|id| id.to_string());
    let mut out = Vec::new();
    for plugin in plugins {
        if plugin.extensions.restricted() && plugin.extensions.project(project.as_deref()).is_err() {
            continue;
        }
        let manifest = &plugin.manifest;
        for declared in &manifest.contributes.chat_commands {
            let info = declared.workflow.as_ref().map(|name| (name, library.iter().find(|w| w.name == *name)));
            let problem = match &info {
                Some((name, None)) => Some(format!("o workflow {name}, que ele roda, não está na sua biblioteca")),
                Some((name, Some(w))) if !w.errors.is_empty() => Some(format!("o workflow {name}, que ele roda, tem erros")),
                _ => plugin.missing_secret(),
            };
            let command = ChatCommand {
                name: format!("{}:{}", manifest.id, declared.id),
                title: declared.label.clone(),
                description: declared.description.clone(),
                text: declared.text,
                hint: declared.hint.clone(),
                source: ChatCommandSource::Plugin { id: manifest.id.clone(), label: manifest.name.clone() },
                access: info.and_then(|(_, w)| w).map_or(Autonomy::ReadOnly, |w| w.permission.autonomy()),
                problem,
            };
            let ceiling = manifest.permissions.max_autonomy.unwrap_or(Autonomy::ReadOnly);
            out.push(Offered { plugin: manifest.id.clone(), ceiling, declared: declared.clone(), command });
        }
    }
    Ok(out)
}

/// A mensagem `text` da conversa `id`, se ela é um comando do agent-vision: roda e devolve a conversa. `None`: é da CLI.
/// `chosen`: o acesso que o usuário escolheu para esta mensagem. `carries`: ela leva anexos ou partes.
pub(crate) async fn intercept(s: &AppState, caller: &Caller, id: Uuid, text: &str, carries: bool, chosen: Option<Autonomy>) -> ApiResult<Option<Task>> {
    let Some((name, rest)) = av_core::adapters::split_command(text) else { return Ok(None) };
    let Some((prefix, _)) = split_name(name) else { return Ok(None) };
    let (name, rest) = (name.to_owned(), rest.to_owned());
    let found = if prefix == PREFIX {
        None
    } else {
        let project = blocking(&s.manager, move |m| project_of(m, id)).await?;
        match offered(s, project).await?.into_iter().find(|o| o.command.name == name) {
            Some(found) => Some(found),
            None => return Ok(None),
        }
    };
    if !caller.is_master() {
        return Err(forbidden("só o usuário roda um comando do agent-vision").into());
    }
    if carries {
        return Err(error(StatusCode::BAD_REQUEST, "um comando do agent-vision não leva anexos nem referências").into());
    }
    let Some(Offered { plugin, ceiling, declared, command }) = found else {
        return Ok(Some(blocking(&s.manager, move |m| m.run_chat_command(id, &name, &rest, chosen)).await?));
    };
    let bad = |why: String| error(StatusCode::BAD_REQUEST, &why);
    if let Some(problem) = command.problem {
        return Err(bad(format!("`/{name}` não roda: {problem}")).into());
    }
    command.text.check(&name, &rest).map_err(bad)?;
    if let Some(workflow) = declared.workflow {
        let call = CommandWorkflow { name: workflow, source: None, input: declared.input, conversation: declared.conversation, ceiling };
        return Ok(Some(blocking(&s.manager, move |m| m.run_command_workflow(id, &name, &rest, call, chosen)).await?));
    }
    // Numa task própria: o plugin já pode ter agido quando o cliente desiste, e a resposta precisa chegar à conversa.
    let state = s.clone();
    let run = av_core::origin::carry(async move { answer(&state, id, plugin, declared, command, rest, chosen).await });
    let task = tokio::spawn(run).await.map_err(|e| error(StatusCode::INTERNAL_SERVER_ERROR, &format!("o comando foi interrompido: {e}")))??;
    Ok(Some(task))
}

/// Pede ao plugin que atenda o comando e guarda a resposta na conversa.
async fn answer(s: &AppState, id: Uuid, plugin: String, declared: ChatCommandContribution, command: ChatCommand, text: String, chosen: Option<Autonomy>) -> ApiResult<Task> {
    let (project, autonomy) = blocking(&s.manager, move |m| {
        let task = m.commanded(id)?;
        Ok((project_of(m, id)?, m.command_access(&task, chosen)))
    })
    .await?;
    let params = json!({ "id": declared.id, "text": text, "task_id": id, "project_id": project, "autonomy": autonomy });
    let reply = s.plugin_hosts.chat_command(&plugin, &declared.id, params).await;
    keep_answer(s.manager.clone(), id, command, text, reply).await;
    Ok(blocking(&s.manager, move |m| m.get_task(id)).await?)
}

/// Grava a resposta agora ou, com um turno aberto, quando ele acabar.
async fn keep_answer(manager: Manager, id: Uuid, command: ChatCommand, text: String, reply: Result<String, String>) {
    let attempt = move |m: Manager| {
        let (command, text, reply) = (command.clone(), text.clone(), reply.clone());
        tokio::task::spawn_blocking(move || {
            let answer = reply.as_ref().map(String::as_str).map_err(String::as_str);
            m.command_answered(id, &command.name, &command.title, &text, answer).unwrap_or_else(|e| {
                tracing::warn!(task = %id, "a resposta de `/{}` não foi gravada: {e}", command.name);
                true
            })
        })
    };
    if attempt(manager.clone()).await.unwrap_or(true) {
        return;
    }
    tokio::spawn(async move {
        for _ in 0..MAX_RETRIES {
            tokio::time::sleep(RETRY).await;
            if attempt(manager.clone()).await.unwrap_or(true) {
                return;
            }
        }
        tracing::warn!(task = %id, "a resposta do comando foi descartada: a conversa não ficou sem turno");
    });
}
