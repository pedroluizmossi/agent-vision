use chrono::Duration;
use serde_json::json;

use super::*;
use crate::model::EventKind;
use crate::remote::{RemotePermission, SharedProject};

/// Um central com uma máquina que já ligou.
fn joined() -> (Store, RemoteSource) {
    let store = Store::in_memory().unwrap();
    let source = enter(&store, Uuid::new_v4(), Uuid::new_v4());
    (store, source)
}

fn enter(store: &Store, machine: Uuid, generation: Uuid) -> RemoteSource {
    let (now, code) = (Utc::now(), Uuid::new_v4().to_string());
    let entry = Uuid::new_v4();
    let row = Machine { id: machine, entry, generation, name: "servidor".into(), os: "linux".into(), version: "1".into(), created_at: now, last_seen_at: None };
    store.add_machine_invite(&code, now, now + Duration::minutes(10)).unwrap();
    store.enroll_machine(&code, &format!("token-{machine}"), &row, now).unwrap();
    let source = RemoteSource { machine, entry, generation };
    store.remote_link_up(source).unwrap().unwrap();
    source
}

/// A mesma entrada, com o banco da máquina restaurado.
fn restored(store: &Store, source: RemoteSource) -> RemoteSource {
    let generation = Uuid::new_v4();
    store.update_machine(&format!("token-{}", source.machine), |m| m.generation = generation).unwrap();
    RemoteSource { generation, ..source }
}

fn spec(prompt: &str) -> RemoteSpec {
    serde_json::from_value(json!({ "project_id": Uuid::nil(), "prompt": prompt, "autonomy": "read_only" })).unwrap()
}

fn task(id: Uuid, status: &str) -> Box<Task> {
    Box::new(
        serde_json::from_value(json!({
            "id": id, "agent": "codex", "prompt": "p", "cwd": "/longe", "status": status, "created_at": "2026-12-01T10:00:00Z", "started_at": null,
            "finished_at": null, "exit_code": null, "session_id": null, "cost_usd": null, "summary": "a resposta", "retry_of": null,
        }))
        .unwrap(),
    )
}

fn message(seq: u64, text: &str) -> TaskEvent {
    TaskEvent { task_id: Uuid::nil(), seq, ts: Utc::now(), kind: EventKind::Message { text: text.into() } }
}

fn submit(store: &Store, source: RemoteSource) -> Uuid {
    let id = Uuid::new_v4();
    assert_eq!(store.remote_submit(id, source.machine, &spec("p"), Utc::now()).unwrap(), Ok(true));
    id
}

fn send(store: &Store, source: RemoteSource) -> Option<RemoteOutgoing> {
    store.remote_outgoing(source, &HashSet::new()).unwrap()
}

/// Um pedido aceito: o id daqui e o da máquina.
fn accepted(store: &Store, source: RemoteSource) -> (Uuid, Uuid) {
    let (id, there) = (submit(store, source), Uuid::new_v4());
    assert_eq!(send(store, source).unwrap().id(), id);
    assert!(store.remote_accepted(source, id, there, Some((&task(id, "running"), None)), Utc::now()).unwrap());
    (id, there)
}

fn get(store: &Store, id: Uuid) -> RemoteTask {
    store.remote_task(id).unwrap().unwrap()
}

fn page(store: &Store, source: RemoteSource, tasks: Vec<RemoteSynced>, cursor: &str) -> RemotePage {
    RemotePage { asked: store.remote_cursor(source).unwrap().unwrap(), tasks, withheld: Vec::new(), kept: Vec::new(), cursor: cursor.into(), more: false, reset: false }
}

fn synced(id: Uuid, there: Uuid, status: &str, last_seq: u64) -> RemoteSynced {
    RemoteSynced { task_id: there, client_ref: id, task: Some(task(id, status)), last_seq, rev: None }
}

fn act(store: &Store, id: Uuid, action: RemoteAction) -> (Uuid, Result<RemoteActed, RemoteRefusal>) {
    let action_id = Uuid::new_v4();
    (action_id, store.remote_act(id, action_id, &action, Utc::now()).unwrap())
}

fn say(text: &str) -> RemoteAction {
    RemoteAction::Message { text: text.into() }
}

#[test]
fn o_mesmo_id_e_o_mesmo_pedido_e_outro_corpo_e_conflito() {
    let (store, source) = joined();
    let id = submit(&store, source);
    assert_eq!(store.remote_submit(id, source.machine, &spec("p"), Utc::now()).unwrap(), Ok(false));
    assert_eq!(store.remote_submit(id, source.machine, &spec("outro"), Utc::now()).unwrap(), Err(RemoteRefusal::Conflict));
    assert_eq!(store.remote_submit(Uuid::new_v4(), Uuid::new_v4(), &spec("p"), Utc::now()).unwrap(), Err(RemoteRefusal::MachineNotFound));
    assert_eq!(store.remote_tasks().unwrap().len(), 1);
    assert!(store.list_tasks(10, None, &crate::store::StoreFilter::default()).unwrap().is_empty(), "nada entra na lista local");
}

#[test]
fn cancelar_antes_de_sair_impede_o_envio_e_depois_vira_uma_acao() {
    let (store, source) = joined();
    let id = submit(&store, source);
    assert_eq!(act(&store, id, RemoteAction::Cancel).1, Ok(RemoteActed::Done));
    assert_eq!(get(&store, id).delivery, RemoteDelivery::Cancelled);
    assert!(send(&store, source).is_none());

    let id = submit(&store, source);
    send(&store, source).unwrap();
    assert_eq!(act(&store, id, RemoteAction::Cancel).1, Ok(RemoteActed::Queued));
    assert_eq!(act(&store, id, RemoteAction::Cancel).1, Ok(RemoteActed::Queued), "de outro painel");
    let now = get(&store, id);
    assert_eq!((now.delivery, now.pending.len()), (RemoteDelivery::Sent, 1), "um cancelamento só");
}

#[test]
fn sem_resposta_so_se_repete_para_a_mesma_entrada_e_a_mesma_geracao() {
    let (store, source) = joined();
    let id = submit(&store, source);
    let first = send(&store, source).unwrap();
    assert_eq!(store.remote_link_up(source).unwrap(), Some(Vec::new()), "a mesma ligou de novo");
    assert_eq!(send(&store, source), Some(first), "com a mesma referência");

    let other = restored(&store, source);
    assert_eq!(store.remote_link_up(source).unwrap(), None, "a ligação de antes não vale mais");
    assert_eq!(store.remote_link_up(other).unwrap(), Some(vec![id]));
    assert_eq!(get(&store, id).delivery, RemoteDelivery::Unsure);
    assert!(send(&store, other).is_none());

    let id = submit(&store, other);
    let waiting = {
        send(&store, other).unwrap();
        submit(&store, other)
    };
    let again = enter(&store, source.machine, other.generation);
    assert_eq!((get(&store, id).delivery, get(&store, waiting).delivery), (RemoteDelivery::Unsure, RemoteDelivery::Waiting));
    assert_eq!(send(&store, again).unwrap().id(), waiting, "o que nunca saiu sai");
    assert!(send(&store, source).is_none() && send(&store, other).is_none());
}

#[test]
fn a_acao_sem_resposta_tambem_nao_se_repete_para_outra_geracao() {
    let (store, source) = joined();
    let (id, there) = accepted(&store, source);
    act(&store, id, say("um")).1.unwrap();
    let sent = send(&store, source).unwrap();
    assert_eq!(send(&store, source), Some(sent));
    let other = restored(&store, source);
    assert_eq!(store.remote_link_up(other).unwrap(), Some(vec![id]));
    store.remote_synced(other, &page(&store, other, vec![synced(id, there, "running", 0)], "c"), Utc::now()).unwrap().unwrap();
    assert!(send(&store, other).is_none());
    assert!(get(&store, id).pending[0].error.as_ref().unwrap().contains("sem resposta"));
}

#[test]
fn as_acoes_saem_em_ordem_uma_por_vez_e_a_recusada_espera_o_usuario() {
    let (store, source) = joined();
    let id = submit(&store, source);
    let (one, _) = act(&store, id, say("um"));
    let (two, _) = act(&store, id, say("dois"));
    let there = Uuid::new_v4();
    assert!(matches!(send(&store, source), Some(RemoteOutgoing::Create { .. })));
    assert!(matches!(send(&store, source), Some(RemoteOutgoing::Create { .. })), "nenhuma ação antes do aceite");
    store.remote_accepted(source, id, there, None, Utc::now()).unwrap();

    let next = |expected: Uuid| assert!(matches!(send(&store, source), Some(RemoteOutgoing::Act { action_id, task_id, .. }) if action_id == expected && task_id == there));
    next(one);
    next(one);
    assert!(store.remote_outgoing(source, &HashSet::from([id])).unwrap().is_none(), "a que falhou há pouco segura as de trás");
    assert_eq!(store.remote_dismiss(id, one).unwrap(), Err(RemoteRefusal::AlreadySent));
    store.remote_settled(source, one, &RemoteOutcome::Refused("não pode".into()), Utc::now()).unwrap();
    next(two);
    store.remote_settled(source, two, &RemoteOutcome::Done { task_id: there, task: Some(task(id, "running")), rev: None }, Utc::now()).unwrap();
    assert!(send(&store, source).is_none());
    let pending = get(&store, id).pending;
    assert_eq!((pending.len(), pending[0].id, pending[0].error.as_deref()), (1, one, Some("não pode")));

    // A feita não vai de novo; a recusada vai, se o usuário repetir; outro corpo com o mesmo id, não.
    assert_eq!(store.remote_act(id, two, &say("dois"), Utc::now()).unwrap(), Ok(RemoteActed::Done));
    assert!(send(&store, source).is_none());
    assert_eq!(store.remote_act(id, two, &say("três"), Utc::now()).unwrap(), Err(RemoteRefusal::Conflict));
    assert_eq!(store.remote_act(id, one, &say("um"), Utc::now()).unwrap(), Ok(RemoteActed::Queued));
    assert_eq!(store.remote_dismiss(id, one).unwrap(), Ok(()), "ainda não saiu");
    assert_eq!(store.remote_dismiss(id, one).unwrap(), Err(RemoteRefusal::ActionNotFound));
    assert!(matches!(act(&store, id, RemoteAction::Merge).1, Ok(RemoteActed::Direct { task_id, .. }) if task_id == there));
}

#[test]
fn removida_a_copia_fica_e_nada_da_ligacao_antiga_entra() {
    let (store, source) = joined();
    let (id, there) = accepted(&store, source);
    act(&store, id, say("oi")).1.unwrap();
    let sent = submit(&store, source);
    send(&store, source).unwrap();
    let waiting = submit(&store, source);
    let asked = page(&store, source, vec![synced(id, there, "completed", 9)], "c");
    let lag = RemoteLag { id, task_id: there, last_seq: 0 };

    let changed = store.remove_machine(source.machine).unwrap().unwrap();
    assert_eq!(changed.len(), 3);
    assert_eq!((get(&store, sent).delivery, get(&store, waiting).delivery), (RemoteDelivery::Unsure, RemoteDelivery::Cancelled));
    assert!(!store.remote_accepted(source, sent, Uuid::new_v4(), None, Utc::now()).unwrap());
    assert!(store.remote_synced(source, &asked, Utc::now()).unwrap().is_none());
    assert!(store.remote_append(source, lag, vec![message(1, "x")], false, false).unwrap().is_none());
    assert!(store.set_machine_catalog(source, &Catalog::default(), Utc::now()).unwrap().is_none());
    let copy = get(&store, id);
    assert!(copy.detached && copy.permissions.is_empty() && copy.confirmed_at.is_some());
    assert_eq!((copy.task.unwrap().status.as_str(), copy.last_seq), ("running", 0));
    assert!(copy.pending[0].error.is_some());
    assert_eq!(act(&store, id, say("x")).1, Err(RemoteRefusal::Detached));
    assert_eq!(store.remote_resolve(sent, Some(Uuid::new_v4()), None, Utc::now()).unwrap(), Err(RemoteRefusal::Detached));

    // De volta com outro convite: o duvidoso não sai sozinho, e a cópia volta a andar se a máquina a reconhece.
    let again = enter(&store, source.machine, source.generation);
    assert!(send(&store, again).is_none());
    assert!(get(&store, id).detached);
    store.remote_synced(again, &page(&store, again, vec![synced(id, there, "completed", 0)], "d"), Utc::now()).unwrap().unwrap();
    assert!(!get(&store, id).detached);
    let new = Uuid::new_v4();
    assert_eq!(store.remote_resolve(sent, Some(new), None, Utc::now()).unwrap(), Ok(new));
    assert_eq!(store.remote_resolve(sent, Some(Uuid::new_v4()), None, Utc::now()).unwrap(), Err(RemoteRefusal::NotUnsure), "uma vez só");
    assert_eq!(send(&store, again).unwrap().id(), new);
}

#[test]
fn a_fotografia_nova_tira_o_que_sumiu_e_deixa_a_fila() {
    let (store, source) = joined();
    let (kept, kept_there) = accepted(&store, source);
    let (gone, _) = accepted(&store, source);
    let (hidden, hidden_there) = accepted(&store, source);
    let sent = submit(&store, source);
    send(&store, source).unwrap();
    let waiting = submit(&store, source);
    store.remote_synced(source, &page(&store, source, vec![], "c0").clone_with_all(&store), Utc::now()).unwrap();

    let mut first = page(&store, source, vec![synced(kept, kept_there, "completed", 0)], "c1");
    (first.reset, first.more, first.withheld) = (true, true, vec![hidden_there]);
    // Aceita depois do pedido da fotografia e antes de ela chegar.
    assert!(store.remote_accepted(source, sent, Uuid::new_v4(), None, Utc::now()).unwrap());
    let changes = store.remote_synced(source, &first, Utc::now()).unwrap().unwrap();
    assert!(changes.deleted.is_empty(), "só no fim da fotografia");
    assert!(store.remote_synced(source, &first, Utc::now()).unwrap().is_none(), "a resposta atrasada não volta o cursor");
    let changes = store.remote_synced(source, &page(&store, source, vec![], "c2"), Utc::now()).unwrap().unwrap();
    assert_eq!(changes.deleted, [gone]);
    assert!(store.remote_task(gone).unwrap().is_none());
    let delivery = |id| get(&store, id).delivery;
    assert_eq!([delivery(kept), delivery(hidden), delivery(sent)], [RemoteDelivery::Accepted; 3]);
    assert_eq!(delivery(waiting), RemoteDelivery::Waiting);
    assert_eq!(store.remote_cursor(source).unwrap().unwrap().cursor.as_deref(), Some("c2"));
}

#[test]
fn a_fotografia_sem_cursor_vale_sem_o_reset_e_o_projeto_fechado_nao_mexe_na_copia() {
    let (store, source) = joined();
    let (gone, _) = accepted(&store, source);
    let (hidden, hidden_there) = accepted(&store, source);
    let first = RemotePage { withheld: vec![hidden_there], ..page(&store, source, vec![], "c") };
    assert!(first.asked.cursor.is_none() && !first.reset);
    assert_eq!(store.remote_synced(source, &first, Utc::now()).unwrap().unwrap().deleted, [gone]);

    // Com um convite novo, a máquina fecha os projetos: a cópia e a fila esperam, sem virar recusa.
    act(&store, hidden, say("oi")).1.unwrap();
    let again = enter(&store, source.machine, source.generation);
    let closed = RemotePage { withheld: vec![hidden_there], ..page(&store, again, vec![], "c") };
    store.remote_synced(again, &closed, Utc::now()).unwrap().unwrap();
    assert!(send(&store, again).is_none() && get(&store, hidden).pending[0].error.is_none());
    store.remote_synced(again, &page(&store, again, vec![synced(hidden, hidden_there, "running", 0)], "d"), Utc::now()).unwrap().unwrap();
    assert!(matches!(send(&store, again), Some(RemoteOutgoing::Act { id, .. }) if id == hidden));
}

impl RemotePage {
    /// A primeira fotografia, com todas as tarefas aceitas.
    fn clone_with_all(mut self, store: &Store) -> Self {
        let there: Vec<(String, String)> = store
            .conn()
            .prepare("SELECT id, remote_id FROM remote_tasks WHERE remote_id IS NOT NULL")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        self.tasks = there.into_iter().map(|(id, there)| synced(uuid(id), uuid(there), "running", 0)).collect();
        self
    }
}

#[test]
fn so_entra_a_tarefa_que_este_central_pediu() {
    let (store, source) = joined();
    let other = enter(&store, Uuid::new_v4(), Uuid::new_v4());
    let (id, there) = accepted(&store, source);
    let (foreign, foreign_there) = accepted(&store, other);
    let strange = vec![
        synced(Uuid::new_v4(), Uuid::new_v4(), "running", 1),
        synced(foreign, foreign_there, "failed", 1),
        synced(id, Uuid::new_v4(), "failed", 1),
    ];
    let changes = store.remote_synced(source, &RemotePage { more: true, ..page(&store, source, strange, "c") }, Utc::now()).unwrap().unwrap();
    assert_eq!(changes, RemoteChanges::default());
    assert_eq!(store.remote_tasks().unwrap().len(), 2);
    assert!([id, foreign].iter().all(|id| get(&store, *id).task.unwrap().status.as_str() == "running"));
    assert!(store.remote_by_task(source, foreign_there).unwrap().is_none() && store.remote_by_task(source, there).unwrap().is_some());

    // Duas criações com a mesma tarefa de lá: a segunda é recusada.
    let twin = submit(&store, source);
    send(&store, source).unwrap();
    store.remote_accepted(source, twin, there, None, Utc::now()).unwrap();
    assert_eq!(get(&store, twin).delivery, RemoteDelivery::Rejected);
}

#[test]
fn a_sincronizacao_prova_que_o_pedido_sem_resposta_chegou() {
    let (store, source) = joined();
    let id = submit(&store, source);
    send(&store, source).unwrap();
    let other = restored(&store, source);
    store.remote_link_up(other).unwrap();
    let there = Uuid::new_v4();
    store.remote_synced(other, &page(&store, other, vec![synced(id, there, "running", 2)], "c"), Utc::now()).unwrap();
    let now = get(&store, id);
    assert_eq!((now.delivery, now.error, now.task.unwrap().id), (RemoteDelivery::Accepted, None, id));
    assert!(send(&store, other).is_none());
}

#[test]
fn a_recusada_que_aparece_na_sincronizacao_tinha_sido_aceita_e_a_cancelada_segue_fora() {
    let (store, source) = joined();
    let (refused, cancelled) = (submit(&store, source), submit(&store, source));
    send(&store, source).unwrap();
    assert!(store.remote_rejected(source, refused, "já tinha aceitado").unwrap());
    store.remote_act(cancelled, Uuid::new_v4(), &RemoteAction::Cancel, Utc::now()).unwrap().unwrap();
    let seen = vec![synced(refused, Uuid::new_v4(), "running", 2), synced(cancelled, Uuid::new_v4(), "running", 2)];
    store.remote_synced(source, &page(&store, source, seen, "c"), Utc::now()).unwrap().unwrap();
    let now = get(&store, refused);
    assert_eq!((now.delivery, now.error, now.task.unwrap().id), (RemoteDelivery::Accepted, None, refused));
    assert_eq!(get(&store, cancelled).delivery, RemoteDelivery::Cancelled);
}

#[test]
fn a_tarefa_de_projeto_fechado_para_na_ultima_confirmacao_dela() {
    let (store, source) = joined();
    let ((id, there), (other, other_there)) = (accepted(&store, source), accepted(&store, source));
    let at = |minutes| Utc::now() + chrono::Duration::minutes(minutes);
    let all = vec![synced(id, there, "running", 1), synced(other, other_there, "running", 1)];
    store.remote_synced(source, &page(&store, source, all, "a"), at(1)).unwrap().unwrap();
    store.remote_synced(source, &page(&store, source, vec![], "b"), at(2)).unwrap().unwrap();
    let last = get(&store, id).confirmed_at.unwrap();
    assert!(last > at(1), "a sincronização inteira confirma o que não mudou");
    let hidden = |cursor| RemotePage { withheld: vec![there], ..page(&store, source, vec![], cursor) };
    assert_eq!(store.remote_synced(source, &hidden("c"), at(3)).unwrap().unwrap().updated, [id]);
    assert_eq!(store.remote_synced(source, &hidden("d"), at(4)).unwrap().unwrap(), RemoteChanges::default(), "avisa uma vez");
    let (now, free) = (get(&store, id), get(&store, other));
    assert!(now.withheld && now.confirmed_at == Some(last) && now.task.is_some(), "{now:?}");
    assert!(!free.withheld && free.confirmed_at.unwrap() > at(3));
    // Nem a saída da máquina muda de quando é a cópia.
    store.remove_machine(source.machine).unwrap().unwrap();
    assert_eq!(get(&store, id).confirmed_at, Some(last));
}

#[test]
fn a_tarefa_que_volta_a_aparecer_deixa_de_estar_retida() {
    let (store, source) = joined();
    let (id, there) = accepted(&store, source);
    store.remote_synced(source, &RemotePage { withheld: vec![there], ..page(&store, source, vec![], "a") }, Utc::now()).unwrap().unwrap();
    assert!(get(&store, id).withheld);
    // Igual ao que já estava aqui: o aviso sai do mesmo jeito.
    let back = store.remote_synced(source, &page(&store, source, vec![synced(id, there, "running", 0)], "b"), Utc::now()).unwrap().unwrap();
    assert_eq!((back.updated, get(&store, id).withheld), (vec![id], false));
}

#[test]
fn a_resposta_atrasada_nao_mexe_na_copia_retida() {
    let (store, source) = joined();
    let (id, there) = accepted(&store, source);
    let at = |minutes| Utc::now() + chrono::Duration::minutes(minutes);
    let shown = |status, rev| RemoteSynced { rev: Some(rev), ..synced(id, there, status, 1) };
    store.remote_synced(source, &page(&store, source, vec![shown("running", 5)], "a"), at(1)).unwrap().unwrap();
    let action = Uuid::new_v4();
    store.remote_act(id, action, &say("oi"), Utc::now()).unwrap().unwrap();
    send(&store, source).unwrap();
    let lag = store.remote_by_task(source, there).unwrap().unwrap();
    store.remote_synced(source, &RemotePage { withheld: vec![there], ..page(&store, source, vec![], "b") }, at(2)).unwrap().unwrap();
    let before = get(&store, id);

    // A resposta da fila, a de uma ação direta (com a mesma revisão e com uma mais nova) e um trecho da conversa.
    let late = RemoteOutcome::Done { task_id: there, task: Some(task(id, "completed")), rev: Some(5) };
    store.remote_settled(source, action, &late, at(3)).unwrap();
    for rev in [5, 9] {
        store.remote_store_task(source, id, there, &task(id, "completed"), Some(rev), at(4)).unwrap();
    }
    assert!(store.remote_append(source, lag, vec![message(1, "tarde")], false, false).unwrap().is_none());
    let now = get(&store, id);
    assert!(now.pending.is_empty(), "a ação foi feita");
    assert_eq!((now.withheld, now.confirmed_at, now.task.unwrap().status.as_str(), now.last_seq), (true, before.confirmed_at, "running", 0));

    store.remote_synced(source, &page(&store, source, vec![shown("completed", 9)], "c"), at(5)).unwrap().unwrap();
    let back = get(&store, id);
    assert!(!back.withheld && back.confirmed_at > before.confirmed_at && back.task.unwrap().status.as_str() == "completed");
}

#[test]
fn a_resposta_atrasada_nao_volta_o_estado_e_a_geracao_nova_recomeca_a_conta() {
    let (store, source) = joined();
    let (id, there) = accepted(&store, source);
    let at = |status, rev| RemoteSynced { rev: Some(rev), ..synced(id, there, status, 3) };
    let status = || get(&store, id).task.unwrap().status;
    let action = Uuid::new_v4();
    store.remote_act(id, action, &RemoteAction::Message { text: "a".into() }, Utc::now()).unwrap().unwrap();
    send(&store, source).unwrap();
    store.remote_synced(source, &page(&store, source, vec![at("completed", 9)], "c"), Utc::now()).unwrap();
    // A resposta da fila, a de uma ação direta e uma sem revisão, todas de antes do fim.
    let late = |rev| RemoteOutcome::Done { task_id: there, task: Some(task(id, "running")), rev };
    store.remote_settled(source, action, &late(Some(7)), Utc::now()).unwrap();
    assert!(get(&store, id).pending.is_empty(), "a ação foi feita");
    store.remote_store_task(source, id, there, &task(id, "running"), Some(8), Utc::now()).unwrap();
    store.remote_store_task(source, id, there, &task(id, "running"), None, Utc::now()).unwrap();
    assert_eq!(status().as_str(), "completed");
    // No outro sentido: a página pedida antes da resposta que já entrou.
    store.remote_store_task(source, id, there, &task(id, "running"), Some(12), Utc::now()).unwrap();
    store.remote_synced(source, &page(&store, source, vec![at("completed", 10)], "d"), Utc::now()).unwrap();
    assert_eq!(status().as_str(), "running");
    store.remote_synced(source, &page(&store, source, vec![at("completed", 13)], "e"), Utc::now()).unwrap();
    assert_eq!(status().as_str(), "completed");

    let restored = restored(&store, source);
    store.remote_link_up(restored).unwrap();
    store.remote_synced(restored, &page(&store, restored, vec![at("failed", 1)], "f"), Utc::now()).unwrap();
    assert_eq!(status().as_str(), "failed", "a conta é da geração");
}

#[test]
fn eventos_entram_uma_vez_em_ordem_e_com_o_id_daqui() {
    let (store, source) = joined();
    let (id, there) = accepted(&store, source);
    let lag = store.remote_lagging(source, false).unwrap()[0];
    let new = store.remote_append(source, lag, vec![message(2, "b"), message(1, "a"), message(2, "b")], true, false).unwrap().unwrap();
    assert_eq!(new.iter().map(|e| (e.task_id, e.seq)).collect::<Vec<_>>(), [(id, 1), (id, 2)]);
    assert!(store.remote_append(source, lag, vec![message(1, "a"), message(3, "c")], false, false).unwrap().is_none(), "uma resposta pedida antes");
    let lag = RemoteLag { last_seq: 2, ..lag };
    assert_eq!(store.remote_append(source, lag, vec![message(2, "b"), message(3, "c")], false, false).unwrap().unwrap().len(), 1);
    assert_eq!(store.remote_events(id, 1).unwrap().unwrap().iter().map(|e| e.seq).collect::<Vec<_>>(), [2, 3]);
    assert!(store.remote_lagging(source, false).unwrap().is_empty());
    assert_eq!(store.remote_lagging(source, true).unwrap().len(), 1, "rodando, a consulta periódica olha sempre");

    // Acabada, uma consulta vazia basta.
    store.remote_synced(source, &page(&store, source, vec![synced(id, there, "completed", 3)], "c"), Utc::now()).unwrap();
    let lag = store.remote_lagging(source, true).unwrap()[0];
    store.remote_append(source, lag, Vec::new(), false, true).unwrap();
    assert!(store.remote_lagging(source, true).unwrap().is_empty());

    // Outra geração, outro histórico: a conversa é refeita.
    let other = restored(&store, source);
    store.remote_link_up(other).unwrap();
    store.remote_synced(other, &page(&store, other, vec![synced(id, there, "completed", 1)], "c"), Utc::now()).unwrap();
    assert_eq!((get(&store, id).last_seq, store.remote_events(id, 0).unwrap().unwrap().len()), (0, 0));
}

#[test]
fn o_limite_corta_as_acabadas_mais_antigas_e_deixa_a_resposta() {
    let (store, source) = joined();
    let fill = |status: &str| {
        let (id, there) = accepted(&store, source);
        store.remote_store_task(source, id, there, &task(id, status), None, Utc::now()).unwrap();
        let events = (1..=10).map(|seq| message(seq, &"x".repeat(1000))).collect();
        store.remote_append(source, RemoteLag { id, task_id: there, last_seq: 0 }, events, false, false).unwrap().unwrap();
        id
    };
    let (running, old, new) = (fill("running"), fill("completed"), fill("completed"));
    assert!(store.remote_trim(100_000).unwrap().is_empty());
    assert_eq!(store.remote_trim(25_000).unwrap(), [old]);
    let now = get(&store, old);
    assert!(now.trimmed && now.last_seq == 10 && now.task.unwrap().summary.is_some());
    assert_eq!(store.remote_events(old, 0).unwrap().unwrap().iter().map(|e| e.seq).collect::<Vec<_>>(), [10], "a resposta final fica");
    assert!(store.remote_lagging(source, false).unwrap().is_empty(), "e o corte não é buscado de novo");
    assert_eq!(store.remote_trim(1).unwrap(), [new]);
    assert_eq!(store.remote_events(running, 0).unwrap().unwrap().len(), 10);
}

#[test]
fn apagar_espera_a_maquina_a_nao_ser_que_nao_haja_o_que_apagar() {
    let (store, source) = joined();
    let now = Utc::now();
    let waiting = submit(&store, source);
    assert_eq!(store.remote_delete(waiting, false, Uuid::new_v4(), now).unwrap(), Ok(RemoteActed::Deleted));
    let (id, _) = accepted(&store, source);
    assert_eq!(store.remote_delete(id, false, Uuid::new_v4(), now).unwrap(), Ok(RemoteActed::Queued));
    assert_eq!(store.remote_delete(id, false, Uuid::new_v4(), now).unwrap(), Ok(RemoteActed::Queued));
    let Some(RemoteOutgoing::Act { action_id, .. }) = send(&store, source) else { panic!("a ação devia sair") };
    assert_eq!(store.remote_settled(source, action_id, &RemoteOutcome::Gone("já foi".into()), now).unwrap().deleted, [id]);
    assert!(store.remote_task(id).unwrap().is_none() && send(&store, source).is_none());

    let (forced, _) = accepted(&store, source);
    assert_eq!(store.remote_delete(forced, true, Uuid::new_v4(), now).unwrap(), Ok(RemoteActed::Deleted));
    assert_eq!(store.remote_delete(forced, true, Uuid::new_v4(), now).unwrap(), Err(RemoteRefusal::NotFound));
}

#[test]
fn o_catalogo_da_o_nome_e_as_permissoes() {
    let (store, source) = joined();
    let id = submit(&store, source);
    let project = SharedProject { id: Uuid::nil(), name: "site".into(), git: true, permissions: vec![RemotePermission::Talk], full: false };
    let catalog = Catalog { projects: vec![project], ..Default::default() };
    assert_eq!(store.set_machine_catalog(source, &catalog, Utc::now()).unwrap(), Some(true));
    assert_eq!(store.set_machine_catalog(source, &catalog, Utc::now()).unwrap(), Some(false));
    let now = get(&store, id);
    assert_eq!((now.project_name.as_str(), now.permissions.as_slice()), ("site", &[RemotePermission::Talk][..]));
    store.set_machine_catalog(source, &Catalog::default(), Utc::now()).unwrap();
    let now = get(&store, id);
    assert_eq!((now.project_name.as_str(), now.permissions.len()), ("site", 0), "o nome fica, a permissão não");
}
