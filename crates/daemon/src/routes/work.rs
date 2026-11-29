//! Itens planejados e transições do usuário. O token mestre autoriza todas estas rotas.

use av_core::work::{WorkAction, WorkChild, WorkFields, WorkKind};
use axum::{Json, Router, extract::{Path, State}, response::Response, routing::{get, post}};
use serde::Deserialize;
use uuid::Uuid;

use crate::AppState;
use super::{blocking, respond};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/projects/{project_id}/work", get(list).post(create))
        .route("/api/projects/{project_id}/work/policies", get(super::work_sync::policies).put(super::work_sync::update_policies))
        .route("/api/projects/{project_id}/work/{id}", get(detail).put(update))
        .route("/api/projects/{project_id}/work/{id}/transition", post(transition))
        .route("/api/projects/{project_id}/work/{id}/external", get(super::work_sync::get_link)
            .put(super::work_sync::bind).delete(super::work_sync::unlink).post(super::work_sync::sync))
}

async fn list(State(s): State<AppState>, Path(project): Path<Uuid>) -> Response {
    respond(blocking(&s.manager, move |m| m.work_items(project)).await)
}

#[derive(Deserialize)]
struct Create {
    kind: WorkKind,
    #[serde(flatten)]
    fields: WorkFields,
    #[serde(default)]
    children: Vec<WorkChild>,
}

async fn create(State(s): State<AppState>, Path(project): Path<Uuid>, Json(body): Json<Create>) -> Response {
    respond(blocking(&s.manager, move |m| m.create_work_item_with_children(project, body.kind, body.fields, body.children)).await)
}

async fn detail(State(s): State<AppState>, Path((project, id)): Path<(Uuid, Uuid)>) -> Response {
    respond(blocking(&s.manager, move |m| m.work_item(project, id)).await)
}

#[derive(Deserialize)]
struct Update {
    #[serde(flatten)]
    fields: WorkFields,
    #[serde(default)]
    children: Vec<WorkChild>,
}

async fn update(State(s): State<AppState>, Path((project, id)): Path<(Uuid, Uuid)>, Json(body): Json<Update>) -> Response {
    respond(blocking(&s.manager, move |m| m.update_work_item_with_children(project, id, body.fields, body.children)).await)
}

#[derive(Deserialize)]
struct Transition { action: WorkAction, #[serde(default)] integrated: bool }


use av_core::Manager;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use crate::tool_sources::{SourceCatalog, ToolSource, text_result};

pub(crate) struct WorkTools {
    pub manager: Manager,
    pub task: Uuid,
    pub project: Uuid,
    pub assigned: bool,
    pub token: Option<String>,
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name": name, "description": description, "inputSchema": {"type":"object", "properties":properties, "required":required, "additionalProperties":false}})
}

impl ToolSource for WorkTools {
    fn id(&self) -> String { "work".into() }
    fn trusted(&self) -> bool { true }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            let mut tools = vec![
                tool("list_work_items", "Lista itens planejados do projeto, em páginas de até 25.", json!({"offset":{"type":"integer","minimum":0}}), &[]),
                tool("get_work_item", "Detalha um item do projeto e seus critérios de aceite.", json!({"id":{"type":"string","format":"uuid"}}), &["id"]),
            ];
            if self.assigned {
                tools.extend([
                    tool("update_work_item", "Registra progresso, pergunta ou impedimento no seu item. Marque waiting para esperar resposta.", json!({"note":{"type":"string"},"waiting":{"type":"boolean"}}), &["note"]),
                    tool("finish_work_item", "Declara seu item pronto. Dê uma evidência por critério; só o fim bem-sucedido do turno aplica a declaração.", json!({"evidence":{"type":"array","items":{"type":"string"}}}), &["evidence"]),
                ]);
            }
            Ok(SourceCatalog {
                tools,
                instructions: self.assigned.then(|| "O fim do turno não conclui o item planejado. Use finish_work_item só quando os critérios estiverem satisfeitos; se precisar de informação, registre a espera em update_work_item.".into()),
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, name: &'a str, args: &'a Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let Some(token) = self.token.clone() else { return Err("turno sem credencial".into()); };
            let manager = self.manager.clone();
            let (task, project, assigned) = (self.task, self.project, self.assigned);
            let (name, args) = (name.to_owned(), args.clone());
            let result = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
                anyhow::ensure!(manager.task_token_matches(task, &token), "turno não está mais ativo");
                match name.as_str() {
                    "list_work_items" => {
                        let offset = usize::try_from(args["offset"].as_u64().unwrap_or_default())?;
                        let items = manager.work_items(project)?;
                        let total = items.len();
                        let items: Vec<_> = items.into_iter().skip(offset).take(25)
                            .map(|i| json!({"id":i.id,"title":i.fields.title,"kind":i.kind,"status":i.status,"parent_id":i.fields.parent_id}))
                            .collect();
                        let next = offset.saturating_add(items.len());
                        Ok(json!({"items":items,"next_offset":(next < total).then_some(next)}))
                    }
                    "get_work_item" => {
                        let id = serde_json::from_value(args["id"].clone())?;
                        Ok(serde_json::to_value(manager.work_item(project, id)?)?)
                    }
                    "update_work_item" if assigned => {
                        let note = serde_json::from_value(args["note"].clone())?;
                        let waiting = args["waiting"].as_bool().unwrap_or(false);
                        Ok(serde_json::to_value(manager.report_work(task, &token, Some((note, waiting)), None)?)?)
                    }
                    "finish_work_item" if assigned => {
                        let evidence = serde_json::from_value(args["evidence"].clone())?;
                        manager.report_work(task, &token, None, Some(evidence))?;
                        Ok(json!({"recorded":true}))
                    }
                    _ => anyhow::bail!("ferramenta não autorizada"),
                }
            }).await.map_err(|error| error.to_string())?;
            Ok(match result {
                Ok(value) => text_result(value.to_string(), false),
                Err(error) => text_result(error.to_string(), true),
            })
        })
    }
}
async fn transition(State(s): State<AppState>, Path((project, id)): Path<(Uuid, Uuid)>, Json(body): Json<Transition>) -> Response {
    respond(blocking(&s.manager, move |m| m.transition_work_item(project, id, body.action, body.integrated)).await)
}
