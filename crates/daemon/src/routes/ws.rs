//! WebSocket do barramento (`/api/ws`): repassa as `BusMessage` do `Manager` ao cliente. O cliente
//! pode dizer de quais tarefas quer os eventos (`watch`), para não receber o log de todas, e se alguém está olhando a
//! janela dele (`presence`), que dá o ritmo das vigias.

use std::collections::{HashMap, HashSet};

use av_core::{BusMessage, Manager};
use axum::extract::State;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::response::Response;
use axum::Router;
use axum::routing::get;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use crate::AppState;
use crate::scopes::Caller;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/ws", get(ws_upgrade))
}

async fn ws_upgrade(State(s): State<AppState>, caller: Caller, ws: WebSocketUpgrade) -> Response {
    ws.protocols([crate::WS_PROTOCOL]).on_upgrade(move |socket| stream_bus(socket, s, caller))
}

/// Aviso de mensagens perdidas: o cliente relê listas e contagens e, das tarefas ativas, busca
/// só os eventos depois do último que tem (`seqs` traz até onde cada uma já foi gravada).
async fn resync_message(manager: &Manager, missed: u64) -> String {
    manager.note_bus_lag(missed);
    let mgr = manager.clone();
    let seqs = super::off_runtime(move || mgr.active_seqs()).await.unwrap_or_default();
    json!({ "kind": "resync", "data": { "seqs": seqs } }).to_string()
}

/// O que o cliente pediu com `{"kind":"watch","tasks":[...]}`: os ids das tarefas cujos eventos ele
/// quer. `None` se a mensagem não é um `watch` válido. Um id que não vale fica de fora sozinho: recusar a lista
/// inteira deixaria o cliente com a anterior, e as conversas novas dele sem nenhum evento.
fn parse_watch(text: &str) -> Option<HashSet<Uuid>> {
    #[derive(serde::Deserialize)]
    struct Watch {
        kind: String,
        tasks: Vec<String>,
    }
    let watch: Watch = serde_json::from_str(text).ok()?;
    (watch.kind == "watch").then(|| watch.tasks.iter().filter_map(|id| id.parse().ok()).collect())
}

/// O que o cliente disse com `{"kind":"presence","looking":...}`. `None` se a mensagem não é uma `presence` válida.
fn parse_presence(text: &str) -> Option<bool> {
    #[derive(serde::Deserialize)]
    struct Presence {
        kind: String,
        looking: bool,
    }
    let presence: Presence = serde_json::from_str(text).ok()?;
    (presence.kind == "presence").then_some(presence.looking)
}

/// Um job só vai a quem tem o escopo dele ([`super::jobs::visible`]); os avisos de sugestões de serviço e dos
/// limites de subtarefas seguem as rotas deles, só do token mestre. Após o primeiro `watch`, os `task_event` ficam
/// restritos às tarefas pedidas. As respostas parciais sempre exigem que a tarefa esteja no `watch`.
fn wanted(caller: &Caller, watching: Option<&HashSet<Uuid>>, msg: &BusMessage) -> bool {
    match (watching, msg) {
        (_, BusMessage::JobChanged(job)) => super::jobs::visible(caller, job),
        (_, BusMessage::ServiceSuggestionsChanged { .. } | BusMessage::ServicesChanged | BusMessage::PluginsChanged | BusMessage::PackagesChanged
            | BusMessage::SubtaskLimitsChanged | BusMessage::RunDefaultsChanged | BusMessage::AppSettingsChanged | BusMessage::PanelsChanged | BusMessage::PreferencesChanged | BusMessage::BotsChanged
            | BusMessage::TaskCommands { .. }) => {
            caller.is_master()
        }
        // As tarefas das outras máquinas têm rotas só do mestre (ADR 0126).
        (_, BusMessage::MachinesChanged | BusMessage::RemoteTaskUpdated(_) | BusMessage::RemoteTaskEvents { .. } | BusMessage::RemoteTaskPartial(_)
            | BusMessage::RemoteTaskDeleted(_)) => caller.is_master(),
        // As mudanças do assistente seguem as rotas delas: só o token mestre (ADR 0039).
        (_, BusMessage::AssistantActions { .. }) => caller.is_master(),
        // Limites das contas e sessões locais das CLIs: só a quem tem `stats:read`, como na REST.
        (_, BusMessage::LimitsUpdated(_) | BusMessage::SessionsChanged(_)) => caller.has_scope("stats:read"),
        // Títulos e endereços dos work items: só a quem lê work items, como `GET /api/work-watch`.
        (_, BusMessage::WorkWatchChanged { .. }) => caller.has_scope("work_items:read"),
        (_, BusMessage::WorkflowsChanged | BusMessage::WorkflowRunChanged { .. }) => caller.has_scope("workflows:read"),
        (Some(tasks), BusMessage::TaskEvent(event)) => tasks.contains(&event.task_id),
        (Some(tasks), BusMessage::TaskPartial(partial)) => tasks.contains(&partial.task_id),
        (None, BusMessage::TaskPartial(_)) => false,
        _ => true,
    }
}

/// Resposta a um `watch`: até onde vai o log das tarefas que entraram agora na lista, para o cliente
/// buscar o que foi gravado enquanto ele ainda não as acompanhava.
async fn watching_message(manager: &Manager, added: Vec<Uuid>) -> String {
    let mgr = manager.clone();
    let seqs: HashMap<Uuid, u64> =
        super::off_runtime(move || mgr.last_seqs(&added)).await.unwrap_or_default();
    json!({ "kind": "watching", "data": { "seqs": seqs } }).to_string()
}

/// O token com que a conexão abriu ainda existe. Na dúvida (o banco falhou), não vale.
async fn still_valid(manager: &Manager, caller: &Caller) -> bool {
    let Caller::External { id, .. } = caller else { return true };
    let (manager, id) = (manager.clone(), *id);
    let found = super::off_runtime(move || manager.api_tokens().map(|all| all.iter().any(|token| token.id == id))).await;
    matches!(found, Ok(Ok(true)))
}

/// Repassa o barramento ao cliente. Sem pedido nenhum vai tudo; depois de um `watch`, só os eventos
/// das tarefas pedidas ([`wanted`]). Se o cliente ficar para trás, avisa com `{"kind":"resync"}`
/// (ver [`resync_message`]).
/// Com um token com escopo, a conexão fecha quando ele é revogado. Quando o daemon sai porque alguém pediu, ela se despede com o código
/// 1001: é como o app distingue isso de uma queda, que ele conserta abrindo o daemon de novo.
async fn stream_bus(mut socket: WebSocket, state: AppState, caller: Caller) {
    let manager = state.manager.clone();
    let mut rx = manager.subscribe();
    let mut revocations = state.api_token_uses.revocations();
    let mut stage = state.stage.subscribe();
    // O token foi conferido antes de esta escuta começar: pode ter sido revogado nesse meio tempo.
    if !still_valid(&manager, &caller).await {
        return;
    }
    let mut watching: Option<HashSet<Uuid>> = None;
    // Só o app do dono: um token de fora não muda o ritmo das consultas.
    let mut viewer = caller.is_master().then(|| state.presence.viewer());
    loop {
        tokio::select! {
            // Antes do barramento: revogado, nem o que já estava na fila sai.
            biased;
            revoked = revocations.recv() => {
                let gone = match revoked {
                    Ok(id) => matches!(&caller, Caller::External { id: own, .. } if *own == id),
                    Err(RecvError::Lagged(_)) => !still_valid(&manager, &caller).await,
                    Err(RecvError::Closed) => true,
                };
                if gone {
                    break;
                }
            }
            msg = rx.recv() => {
                let text = match msg {
                    Ok(m) if !wanted(&caller, watching.as_ref(), &m) => continue,
                    Ok(m) => serde_json::to_string::<BusMessage>(&m).unwrap_or_default(),
                    Err(RecvError::Lagged(missed)) => resync_message(&manager, missed).await,
                    Err(RecvError::Closed) => break,
                };
                if socket.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(Message::Text(text))) => {
                    if let (Some(looking), Some(viewer)) = (parse_presence(&text), viewer.as_mut()) {
                        viewer.set(looking);
                    }
                    let Some(tasks) = parse_watch(&text) else { continue };
                    let added: Vec<Uuid> = match &watching {
                        Some(old) => tasks.difference(old).copied().collect(),
                        None => tasks.iter().copied().collect(),
                    };
                    // A lista vale a partir daqui; a resposta sai depois, então o que for gravado
                    // entre as duas coisas chega pelo barramento ou está no `seq` informado.
                    watching = Some(tasks);
                    if !added.is_empty()
                        && socket.send(Message::Text(watching_message(&manager, added).await.into())).await.is_err()
                    {
                        break;
                    }
                }
                _ => {} // pings são respondidos pelo axum; o resto é ignorado.
            },
            // Por último: o que já estava na fila sai antes. O bloco não deixa o valor emprestado do canal atravessar o envio.
            _ = async { let _ = stage.wait_for(|stage| *stage == crate::Stage::Leaving).await; } => {
                let bye = CloseFrame { code: close_code::AWAY, reason: "".into() };
                let _ = socket.send(Message::Close(Some(bye))).await;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watch_filtra_so_os_eventos_das_tarefas_que_o_cliente_nao_pediu() {
        let (mine, other) = (Uuid::new_v4(), Uuid::new_v4());
        let event = |task_id| {
            BusMessage::TaskEvent(av_core::TaskEvent {
                task_id,
                seq: 1,
                ts: chrono::Utc::now(),
                kind: av_core::EventKind::Message { text: "oi".into() },
            })
        };
        // Sem `watch` (a CLI, clientes antigos) vai tudo.
        assert!(wanted(&Caller::Master, None, &event(other)));
        let watching = parse_watch(&format!(r#"{{"kind":"watch","tasks":["{mine}"]}}"#)).unwrap();
        assert!(wanted(&Caller::Master, Some(&watching), &event(mine)));
        assert!(!wanted(&Caller::Master, Some(&watching), &event(other)));
        // O resto do barramento não é filtrado.
        assert!(wanted(&Caller::Master, Some(&watching), &BusMessage::TaskDeleted(other)));
        assert!(wanted(&Caller::Master, Some(&watching), &BusMessage::ProjectsChanged));
        // Resposta parcial: só a quem acompanha a tarefa; sem `watch`, nenhuma.
        let partial = |task_id| BusMessage::TaskPartial(av_core::TaskPartial { task_id, seq: 1, thinking: false, text: "Ol".into() });
        assert!(wanted(&Caller::Master, Some(&watching), &partial(mine)));
        assert!(!wanted(&Caller::Master, Some(&watching), &partial(other)));
        assert!(!wanted(&Caller::Master, None, &partial(mine)));
        // Lista vazia é válida (nenhum evento); o que não é `watch` é ignorado.
        assert!(parse_watch(r#"{"kind":"watch","tasks":[]}"#).unwrap().is_empty());
        assert!(parse_watch(r#"{"kind":"outra","tasks":[]}"#).is_none());
        assert!(parse_watch(r#"{"kind":"watch","tasks":"nao-e-lista"}"#).is_none());
        // Um id que não vale sai sozinho: os outros da lista continuam acompanhados.
        let mixed = parse_watch(&format!(r#"{{"kind":"watch","tasks":["","nao-e-id","{mine}"]}}"#));
        assert_eq!(mixed, Some(HashSet::from([mine])));
        assert!(parse_watch("ping").is_none());
        let said = [r#"{"kind":"presence","looking":true}"#, r#"{"kind":"presence"}"#, r#"{"kind":"watch","tasks":[],"looking":true}"#].map(parse_presence);
        assert_eq!(said, [Some(true), None, None]);
    }

    #[test]
    fn aviso_de_sugestoes_de_servico_so_vai_ao_token_mestre() {
        let event = BusMessage::ServiceSuggestionsChanged { project_id: Uuid::new_v4() };
        let reader = Caller::External { id: Uuid::new_v4(), name: "leitor".into(), scopes: vec!["events:read".into()] };
        assert!(wanted(&Caller::Master, None, &event));
        assert!(!wanted(&reader, None, &event));
    }

    #[test]
    fn avisos_dos_work_items_e_dos_workflows_so_vao_a_quem_os_le() {
        let event = BusMessage::WorkWatchChanged { changes: Vec::new() };
        let reader = |scope: &str| Caller::External { id: Uuid::new_v4(), name: "x".into(), scopes: vec![scope.into()] };
        assert!(wanted(&Caller::Master, None, &event));
        assert!(wanted(&reader("work_items:read"), None, &event));
        assert!(!wanted(&reader("events:read"), None, &event));
        for event in [BusMessage::WorkflowsChanged, BusMessage::WorkflowRunChanged { run: Uuid::new_v4(), notice: None }] {
            assert!(wanted(&Caller::Master, None, &event));
            assert!(wanted(&reader("workflows:read"), None, &event));
            assert!(!wanted(&reader("events:read"), None, &event));
        }
        // Limites e sessões exigem `stats:read`; serviços e plugins são só do mestre.
        let limits = BusMessage::LimitsUpdated(av_core::AgentLimits {
            agent: av_core::AgentKind::ClaudeCode,
            account: None,
            plan: None,
            limits: Vec::new(),
            updated_at: chrono::Utc::now(),
        });
        for event in [limits, BusMessage::SessionsChanged(Vec::new())] {
            assert!(wanted(&Caller::Master, None, &event));
            assert!(wanted(&reader("stats:read"), None, &event));
            assert!(!wanted(&reader("events:read"), None, &event));
        }
        for event in [BusMessage::PluginsChanged, BusMessage::PackagesChanged, BusMessage::ServicesChanged, BusMessage::SubtaskLimitsChanged, BusMessage::RunDefaultsChanged, BusMessage::AppSettingsChanged, BusMessage::PanelsChanged, BusMessage::PreferencesChanged, BusMessage::BotsChanged, BusMessage::TaskCommands { task_id: Uuid::new_v4() }] {
            assert!(wanted(&Caller::Master, None, &event));
            assert!(!wanted(&reader("events:read"), None, &event));
            assert!(!wanted(&reader("stats:read"), None, &event));
        }
    }

    #[test]
    fn job_so_vai_a_quem_tem_o_escopo_dele() {
        let job = |scope: Option<&str>| {
            let mut job: av_core::jobs::Job = serde_json::from_value(serde_json::json!({
                "id": Uuid::new_v4(), "kind": "teste", "target": "", "status": "running",
                "started_at": chrono::Utc::now(), "cancellable": false,
            }))
            .unwrap();
            job.scope = scope.map(str::to_owned);
            BusMessage::JobChanged(job)
        };
        let leitor = Caller::External { id: Uuid::new_v4(), name: "x".into(), scopes: vec!["stats:read".into()] };
        assert!(wanted(&Caller::Master, None, &job(None)));
        assert!(!wanted(&leitor, None, &job(None)));
        assert!(wanted(&leitor, None, &job(Some("stats:read"))));
        assert!(!wanted(&leitor, None, &job(Some("tasks:read"))));
    }
}
