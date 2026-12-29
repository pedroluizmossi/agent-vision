//! Itens planejados e transições do usuário. O token mestre autoriza todas estas rotas.

use av_core::orchestration_profiles::OrchestrationProfileInput;
use av_core::work::{PromptLang, WorkAction, WorkChild, WorkFields, WorkKind};
use axum::{Json, Router, extract::{Path, Query, State}, response::Response, routing::{delete, get, post}};
use serde::Deserialize;
use uuid::Uuid;

use crate::AppState;
use super::{blocking, respond};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/work", get(overview))
        // Sem escopo externo: controla planos e perfis de orquestração (ADR 0046).
        .route("/api/plans/{id}", get(plan).post(command))
        .route("/api/orchestration/profiles", get(profiles).post(save_profile))
        .route("/api/orchestration/profiles/{id}", delete(delete_profile))
        .route("/api/projects/{project_id}/work", get(list).post(create))
        .route("/api/projects/{project_id}/work/policies", get(super::work_sync::policies).put(super::work_sync::update_policies))
        .route("/api/projects/{project_id}/work/import", post(super::work_sync::import))
        .route("/api/projects/{project_id}/work/continuous", get(continuous).put(set_continuous))
        .route("/api/projects/{project_id}/work/{id}", get(detail).put(update))
        .route("/api/projects/{project_id}/work/{id}/prompt", get(prompt))
        .route("/api/projects/{project_id}/work/{id}/transition", post(transition))
        .route("/api/projects/{project_id}/work/{id}/external", get(super::work_sync::get_link)
            .put(super::work_sync::bind).delete(super::work_sync::unlink).post(super::work_sync::sync))
}

async fn plan(State(s):State<AppState>,Path(id):Path<Uuid>)->Response{
    respond(blocking(&s.manager,move |m|m.plan_state(id)).await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanCommand { version:String, action:String, #[serde(default)] value:Value }

async fn command(State(s):State<AppState>,Path(id):Path<Uuid>,Json(body):Json<PlanCommand>)->Response{
    respond(blocking(&s.manager,move |m|m.plan_command(id,&body.version,&body.action,body.value)).await)
}

async fn profiles(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.orchestration_profiles()).await)
}

async fn save_profile(State(s): State<AppState>, Json(body): Json<OrchestrationProfileInput>) -> Response {
    respond(blocking(&s.manager, move |m| m.save_orchestration_profile(body)).await)
}

async fn delete_profile(State(s): State<AppState>, Path(id): Path<String>) -> Response {
    respond(blocking(&s.manager, move |m| m.delete_orchestration_profile(&id)).await)
}

async fn overview(State(s): State<AppState>) -> Response {
    respond(blocking(&s.manager, |m| m.work_overview()).await)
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
struct PromptQuery { #[serde(default)] lang: PromptLang }

async fn prompt(State(s): State<AppState>, Path((project, id)): Path<(Uuid, Uuid)>, Query(q): Query<PromptQuery>) -> Response {
    respond(blocking(&s.manager, move |m| Ok(serde_json::json!({ "prompt": m.work_prompt(project, id, q.lang)? }))).await)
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
    /// A feature ou o épico que a tarefa coordena, quando ela pode delegar.
    pub coordinates: Option<Uuid>,
}

/// Orientação da execução coordenadora (ADR 0018).
fn coordinator_instructions(item: Uuid) -> String {
    format!("Você coordena o item planejado {item} (feature ou épico): não implemente você mesmo. \
Veja as tarefas descendentes com list_work_items e get_work_item. Para cada tarefa aberta cujas dependências \
já foram aceitas, chame delegate com work_item = id da tarefa e um prompt completo (título, descrição e \
critérios): a subtarefa responde pelo item e declara a entrega com finish_work_item. Delegue em paralelo o \
que não depende entre si, espere com wait ou encerre o turno (o resultado de cada uma abre outro), traga o trabalho das isoladas com merge e, a cada \
aceite, delegue as tarefas que ficaram liberadas. Para pedir um ajuste numa tarefa já entregue (em revisão ou \
aceita sem revisão exigida), use send na subtarefa que respondeu por ela: a tarefa volta a andar, e se a worktree \
já foi mesclada o agent-vision abre uma nova tentativa do mesmo item. Não junte o ajuste a outra tarefa. \
Depois de integrar, se só faltar o aceite no quadro, encerre o turno informando quais itens \
aguardam aceite. Não abra uma pergunta para repetir o aceite. Para um plano isolado ou com integração obrigatória, \
use isolated=true nas executoras. Para uma tarefa de revisão final sem mudanças, use work_item, \
autonomy=read_only e isolated=true depois dos merges. Ela declara evidências sem merge próprio. Antes de integrar uma tarefa com review_required, delegue revisão \
somente leitura com delegate(review), confira result e devolva achados com send. Integre cada entrega \
aprovada por merge na worktree da coordenação. Com todas aceitas, chame verify_plan. Se falhar, \
identifique a causa, envie a correção por send, integre de novo e repita verify_plan. Sem suíte autorizada \
ou com conflito, relate o bloqueio. Só depois do sucesso use finish_work_item com evidências por critério. \
Relate alterações, testes, reprodução, riscos e custo. O aceite final é do usuário.")
}

/// Orientação do turno de diagnóstico (`diagnose_first`). A trava é do `Manager`: sem o diagnóstico
/// registrado, `finish_work_item` é recusado.
const DIAGNOSE_FIRST: &str = "Este item pede o diagnóstico antes do conserto. Neste turno não altere, crie nem apague \
arquivos do projeto: investigue o código, o histórico e, se der, reproduza o problema. Depois registre com \
diagnose_work_item, em texto curto: a causa mais provável e a evidência dela (arquivo e linha, saída de comando), \
como reproduzir, o conserto que você propõe e o que não conseguiu confirmar. Se não achou a causa, diga isso em vez \
de supor. Registrado o diagnóstico, encerre o turno: o usuário lê e libera o conserto. Se faltar informação para \
diagnosticar, pergunte com update_work_item (waiting). finish_work_item só vale depois da liberação.";

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name": name, "description": description, "inputSchema": {"type":"object", "properties":properties, "required":required, "additionalProperties":false}})
}

impl ToolSource for WorkTools {
    fn id(&self) -> String { "work".into() }
    fn trusted(&self) -> bool { true }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            // Item com diagnóstico pendente: a execução investiga e espera a liberação antes de consertar.
            let diagnose = self.assigned && self.coordinates.is_none() && {
                let (manager, task) = (self.manager.clone(), self.task);
                tokio::task::spawn_blocking(move || manager.work_diagnosis_pending(task)).await
                    .map_err(|error| error.to_string())?.map_err(|error| error.to_string())?
            };
            let mut tools = vec![
                tool("list_work_items", "Lista itens planejados do projeto, em páginas de até 25.", json!({"offset":{"type":"integer","minimum":0}}), &[]),
                tool("get_work_item", "Detalha um item do projeto e seus critérios de aceite.", json!({"id":{"type":"string","format":"uuid"}}), &["id"]),
            ];
            if self.assigned {
                tools.extend([
                    tool("update_work_item", "Registra progresso, pergunta ou impedimento no seu item. Marque waiting para esperar resposta.", json!({"note":{"type":"string"},"waiting":{"type":"boolean"}}), &["note"]),
                    tool("finish_work_item", "Declara seu item pronto. Dê uma evidência por critério; só o fim bem-sucedido do turno aplica a declaração. Se o projeto tem suíte de verificação, ela roda antes: falhando, a chamada devolve a saída e nada é declarado; corrija e chame de novo.", json!({"evidence":{"type":"array","items":{"type":"string"}}}), &["evidence"]),
                ]);
            }
            if diagnose {
                tools.push(tool("diagnose_work_item", "Registra o diagnóstico do seu item e o deixa à espera do usuário, que libera o conserto. Use antes de alterar qualquer arquivo.", json!({"diagnosis":{"type":"string"}}), &["diagnosis"]));
            }
            if self.assigned && self.coordinates.is_some() {
                tools.push(tool("verify_plan","Executa a suíte autorizada no conjunto integrado. Confira ok antes de declarar a entrega.",json!({}),&[]));
            }
            Ok(SourceCatalog {
                tools,
                instructions: match (self.coordinates, self.assigned) {
                    (Some(item), _) => Some(coordinator_instructions(item)),
                    (None, true) if diagnose => Some(DIAGNOSE_FIRST.into()),
                    (None, true) => Some("O fim do turno não conclui o item planejado. Use finish_work_item só quando os critérios estiverem satisfeitos; se precisar de informação, registre a espera em update_work_item.".into()),
                    (None, false) => None,
                },
                ..Default::default()
            })
        })
    }

    fn call<'a>(&'a self, name: &'a str, args: &'a Value) -> BoxFuture<'a, Result<Value, crate::tool_calls::CallError>> {
        Box::pin(async move {
            let Some(token) = self.token.clone() else { return Err("turno sem credencial".into()); };
            let manager = self.manager.clone();
            let (task, project, assigned) = (self.task, self.project, self.assigned);
            if name == "verify_plan" && assigned && self.coordinates.is_some() {
                return Ok(match manager.verify_plan(task, &token).await {
                    Ok(value) => text_result(value.to_string(), false),
                    Err(error) => text_result(error.to_string(), true),
                });
            }
            // A suíte do projeto roda antes da declaração: falhou, o agent recebe a saída e corrige.
            if name == "finish_work_item" && assigned {
                match manager.verify_delivery(task, &token).await {
                    Ok(Some(report)) if report["ok"] != true => return Ok(text_result(report.to_string(), true)),
                    Ok(_) => {}
                    Err(error) => return Ok(text_result(error.to_string(), true)),
                }
            }
            let (name, args) = (name.to_owned(), args.clone());
            let result = tokio::task::spawn_blocking(av_core::cuts::carry(move || -> anyhow::Result<Value> {
                anyhow::ensure!(manager.task_token_matches(task, &token), "turno não está mais ativo");
                match name.as_str() {
                    "list_work_items" => {
                        let offset = usize::try_from(args["offset"].as_u64().unwrap_or_default())?;
                        let items = manager.work_items(project)?;
                        let total = items.len();
                        let items: Vec<_> = items.into_iter().skip(offset).take(25)
                            .map(|i| json!({"id":i.id,"title":i.fields.title,"kind":i.kind,"status":i.status,"parent_id":i.fields.parent_id,
                                "dependencies":i.fields.dependencies,"execution_id":i.execution_id}))
                            .collect();
                        let next = offset.saturating_add(items.len());
                        Ok(json!({"items":items,"next_offset":(next < total).then_some(next)}))
                    }
                    "get_work_item" => {
                        let id = serde_json::from_value(args["id"].clone())?;
                        let mut item = manager.work_item(project, id)?;
                        let mut truncated = Vec::new();
                        if item.fields.description.chars().count() > 8_000 {
                            item.fields.description = av_core::assistant::clip(&item.fields.description, 8_000);
                            truncated.push("description");
                        }
                        if let Some(note) = &item.note && note.chars().count() > 1_000 {
                            item.note = Some(av_core::assistant::clip(note, 1_000));
                            truncated.push("note");
                        }
                        if let Some(diagnosis) = &item.diagnosis && diagnosis.chars().count() > 4_000 {
                            item.diagnosis = Some(av_core::assistant::clip(diagnosis, 4_000));
                            truncated.push("diagnosis");
                        }
                        if item.evidence.iter().any(|e| e.chars().count() > 1_000) {
                            item.evidence = item.evidence.iter().map(|e| av_core::assistant::clip(e, 1_000)).collect();
                            truncated.push("evidence");
                        }
                        let mut value = serde_json::to_value(item)?;
                        if !truncated.is_empty() {
                            av_core::cuts::note();
                        }
                        if !truncated.is_empty() && let Some(obj) = value.as_object_mut() {
                            obj.insert("truncated".into(), json!(truncated));
                        }
                        Ok(value)
                    }
                    "update_work_item" if assigned => {
                        let note = serde_json::from_value(args["note"].clone())?;
                        let waiting = args["waiting"].as_bool().unwrap_or(false);
                        Ok(serde_json::to_value(manager.report_work(task, &token, Some((note, waiting)), None)?)?)
                    }
                    "diagnose_work_item" if assigned => {
                        let diagnosis = serde_json::from_value(args["diagnosis"].clone())?;
                        manager.report_diagnosis(task, &token, diagnosis)?;
                        Ok(json!({"recorded":true,"next":"encerre o turno e espere a liberação do usuário"}))
                    }
                    "finish_work_item" if assigned => {
                        let evidence = serde_json::from_value(args["evidence"].clone())?;
                        manager.report_work(task, &token, None, Some(evidence))?;
                        Ok(json!({"recorded":true}))
                    }
                    _ => anyhow::bail!("ferramenta não autorizada"),
                }
            })).await.map_err(|error| error.to_string())?;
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

/// Trabalho contínuo do projeto (ADR 0045): a política, as decisões de agora e o que já foi aberto. Sem linha
/// nos escopos: ligar isto faz o daemon abrir execuções sozinho, então é só do token mestre.
async fn continuous(State(s): State<AppState>, Path(project): Path<Uuid>) -> Response {
    let clock = s.system.schedules;
    let local = chrono::Local::now().naive_local();
    respond(blocking(&s.manager, move |m| m.continuous_state(project, local)).await.map(|mut state| {
        state.clock = clock;
        state
    }))
}

async fn set_continuous(State(s): State<AppState>, Path(project): Path<Uuid>, Json(policy): Json<av_core::continuous::ContinuousPolicy>) -> Response {
    let clock = s.system.schedules;
    let local = chrono::Local::now().naive_local();
    respond(blocking(&s.manager, move |m| m.set_continuous_policy(project, policy, local)).await.map(|mut state| {
        state.clock = clock;
        state
    }))
}
