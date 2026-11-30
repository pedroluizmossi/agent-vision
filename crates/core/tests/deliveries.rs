//! Entrega do resultado de subtarefas a quem as invocou (ADR 0022), com uma CLI falsa.
//!
//! Cada turno se chama pela primeira palavra do pedido e espera o arquivo `go-<nome>` na pasta de controle; o
//! turno aberto por uma entrega se chama `aviso`. `mudo-<nome>` segura a CLI antes do primeiro evento e
//! `falha-<nome>` a faz sair com erro. `prompts` guarda os pedidos inteiros.

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use av_core::manager::{Limits, Manager, Reader};
use av_core::{AgentKind, Delegation, DeliveryState, EventKind, Store, Task, TaskSpec, TaskStatus};
use uuid::Uuid;

struct Scene {
    dir: tempfile::TempDir,
    mgr: Manager,
}

impl Scene {
    fn new() -> Self {
        Self::with(Limits::default())
    }

    fn with(limits: Limits) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("cwd")).unwrap();
        let scene = Self { mgr: Self::open(&dir, limits), dir };
        scene.go("aviso");
        scene
    }

    fn open(dir: &tempfile::TempDir, limits: Limits) -> Manager {
        Self::write_cli(dir);
        let bins = HashMap::from([(AgentKind::ClaudeCode, dir.path().join("cli"))]);
        Manager::with_limits(Store::open(&dir.path().join("av.db")).unwrap(), bins, limits).unwrap()
    }

    fn write_cli(dir: &tempfile::TempDir) {
        let body = r#"#!/bin/sh
ctl="CTL"
prompt=$(cat)
printf '%s\n====\n' "$prompt" >> "$ctl/prompts"
case "$prompt" in "["*) name=aviso ;; *) name=${prompt%% *} ;; esac
while [ -f "$ctl/mudo-$name" ]; do sleep 0.01; done
echo '{"type":"system","subtype":"init","session_id":"sessao-'$$'","model":"fake"}'
while [ ! -f "$ctl/go-$name" ]; do sleep 0.01; done
[ -f "$ctl/falha-$name" ] && exit 3
echo '{"type":"result","subtype":"success","is_error":false,"result":"feito: '$name'","total_cost_usd":1.0}'
"#;
        // Grava e renomeia: escrever por cima de um executável em uso daria "text file busy".
        let path = dir.path().join("cli");
        let temp = dir.path().join(format!("cli-{}", Uuid::new_v4()));
        std::fs::write(&temp, body.replace("CTL", &dir.path().display().to_string())).unwrap();
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::rename(temp, path).unwrap();
    }

    fn mark(&self, name: &str) {
        std::fs::write(self.dir.path().join(name), "").unwrap();
    }

    fn unmark(&self, name: &str) {
        std::fs::remove_file(self.dir.path().join(name)).unwrap();
    }

    fn go(&self, name: &str) {
        self.mark(&format!("go-{name}"));
    }

    fn prompts(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("prompts")).unwrap_or_default()
    }

    fn spec(&self, prompt: &str) -> TaskSpec {
        serde_json::from_value(serde_json::json!({
            "agent": "claude_code", "prompt": prompt, "cwd": self.dir.path().join("cwd"), "autonomy": "edit",
        }))
        .unwrap()
    }

    async fn submit(&self, prompt: &str) -> Task {
        self.submit_spec(self.spec(prompt)).await
    }

    async fn submit_spec(&self, spec: TaskSpec) -> Task {
        let task = self.mgr.submit(spec).unwrap();
        self.until(task.id, |t| t.status == TaskStatus::Running).await
    }

    fn delegate(&self, parent: Uuid, prompt: &str) -> Uuid {
        self.mgr.delegate(parent, delegation(prompt)).unwrap().id
    }

    async fn until(&self, id: Uuid, ok: impl Fn(&Task) -> bool) -> Task {
        until(&self.mgr, id, ok).await
    }

    /// Espera a tarefa ficar neste estado, depois deste tanto de turnos.
    async fn at(&self, id: Uuid, turns: u32, status: TaskStatus) -> Task {
        self.until(id, |t| t.turns == turns && t.status == status).await
    }

    fn states(&self, parent: Uuid) -> Vec<(Uuid, DeliveryState)> {
        self.mgr.deliveries(parent).unwrap().iter().map(|d| (d.child, d.state)).collect()
    }

    /// As filhas de cada turno de entrega do log, em ordem.
    fn delivered(&self, parent: Uuid) -> Vec<Vec<Uuid>> {
        delivered(&self.mgr, parent)
    }

    async fn quiet(&self) {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }

    fn git(&self) {
        let repo = git2::Repository::init(self.dir.path().join("cwd")).unwrap();
        let sig = git2::Signature::now("t", "t@t").unwrap();
        let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "início", &tree, &[]).unwrap();
    }
}

fn delegation(prompt: &str) -> Delegation {
    Delegation {
        preset: None,
        agent: Some(AgentKind::ClaudeCode),
        prompt: prompt.into(),
        role: None,
        model: None,
        effort: None,
        autonomy: None,
        isolated: Some(false),
        work_item: None,
        review: None,
    }
}

async fn until(mgr: &Manager, id: Uuid, ok: impl Fn(&Task) -> bool) -> Task {
    let done = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let task = mgr.get_task(id).unwrap();
            if ok(&task) {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    done.unwrap_or_else(|_| {
        let task = mgr.get_task(id).unwrap();
        panic!("não chegou: {:?} turno {} {:?} {:?}", task.status, task.turns, task.summary, mgr.deliveries(id))
    })
}

fn delivered(mgr: &Manager, parent: Uuid) -> Vec<Vec<Uuid>> {
    mgr.events(parent, None)
        .unwrap()
        .into_iter()
        .filter_map(|e| match e.kind {
            EventKind::Delivery { items } => Some(items.iter().map(|i| i.child).collect()),
            _ => None,
        })
        .collect()
}

use DeliveryState::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn duas_filhas_terminando_juntas_chegam_uma_vez_cada() {
    for _ in 0..5 {
        let s = Scene::new();
        let parent = s.submit("pai").await;
        let (a, b) = (s.delegate(parent.id, "dupla um"), s.delegate(parent.id, "dupla dois"));
        s.go("pai");
        s.at(parent.id, 1, TaskStatus::Waiting).await;
        s.go("dupla");
        s.until(parent.id, |t| t.status == TaskStatus::Completed).await;
        s.quiet().await;
        assert_eq!(s.states(parent.id), [(a, Delivered), (b, Delivered)]);
        let mut seen: Vec<Uuid> = s.delivered(parent.id).concat();
        seen.sort();
        let mut want = vec![a, b];
        want.sort();
        assert_eq!(seen, want, "nenhuma perdida nem repetida");
        assert_eq!(s.mgr.get_task(parent.id).unwrap().status, TaskStatus::Completed);
    }
}

#[tokio::test]
async fn a_primeira_chega_sem_esperar_a_segunda() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let (a, b) = (s.delegate(parent.id, "a"), s.delegate(parent.id, "b"));
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Waiting).await;
    assert_eq!(s.states(parent.id), [(a, Delivered), (b, Pending)]);
    s.go("b");
    let done = s.at(parent.id, 3, TaskStatus::Completed).await;
    assert_eq!(s.delivered(done.id), [vec![a], vec![b]]);
    // A entrega não é uma mensagem do usuário, e leva o id e a resposta.
    let events = s.mgr.events(parent.id, None).unwrap();
    assert_eq!(events.iter().filter(|e| matches!(e.kind, EventKind::UserMessage { .. })).count(), 1);
    let first = s.mgr.deliveries(parent.id).unwrap()[0].id.simple().to_string();
    let prompts = s.prompts();
    assert!(prompts.contains("não é uma mensagem do usuário") && prompts.contains("feito: a"), "{prompts}");
    assert!(prompts.contains(&first[..8]), "{prompts}");
}

#[tokio::test]
async fn filha_que_termina_com_o_pai_rodando_chega_no_fim_do_turno() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 1);
    assert_eq!(s.states(parent.id), [(a, Ready)]);
    s.go("pai");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.delivered(parent.id), [vec![a]]);
}

#[tokio::test]
async fn filha_que_espera_a_neta_ainda_nao_e_entregue() {
    let s = Scene::new();
    s.unmark("go-aviso");
    let parent = s.submit("pai").await;
    let child = s.delegate(parent.id, "filha");
    s.until(child, |t| t.status == TaskStatus::Running).await;
    let grand = s.delegate(child, "neta");
    s.go("pai");
    s.go("filha");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.at(child, 1, TaskStatus::Waiting).await;
    assert_eq!(s.states(parent.id), [(child, Pending)]);
    s.go("neta");
    s.at(child, 2, TaskStatus::Running).await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 1, "a filha ainda trabalha");
    s.go("aviso");
    s.at(child, 2, TaskStatus::Completed).await;
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!((s.delivered(child), s.delivered(parent.id)), (vec![vec![grand]], vec![vec![child]]));
}

#[tokio::test]
async fn queda_antes_de_a_cli_abrir_entrega_de_novo() {
    for resume in [false, true] {
        let limits = Limits { resume_interrupted: resume, ..Limits::default() };
        let mut s = Scene::with(limits);
        s.mark("mudo-aviso");
        let parent = s.submit("pai").await;
        let a = s.delegate(parent.id, "a");
        s.go("pai");
        s.at(parent.id, 1, TaskStatus::Waiting).await;
        s.go("a");
        s.at(parent.id, 2, TaskStatus::Running).await;
        assert_eq!(s.states(parent.id), [(a, Sending)], "só o primeiro evento da CLI confirma");
        s.mgr.shutdown().await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        let Scene { dir, mgr } = s;
        drop(mgr);
        let _ = std::fs::remove_file(dir.path().join("mudo-aviso"));
        // O Runner solta a trava do banco ao terminar.
        let db = dir.path().join("av.db");
        for _ in 0..100 {
            match Store::open(&db) {
                Ok(store) => { drop(store); break }
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        s = Scene { mgr: Scene::open(&dir, limits), dir };
        assert_eq!(s.states(parent.id), [(a, Ready)]);
        assert_eq!(s.mgr.get_task(parent.id).unwrap().status, TaskStatus::Failed);
        // A mensagem que continua uma interrompida começa com "A execução".
        s.go("A");
        assert_eq!(s.mgr.resume_interrupted(), usize::from(resume));
        s.mgr.resume_deliveries();
        if !resume {
            // O pai interrompido retém até o próximo turno que acabar bem.
            assert_eq!(s.states(parent.id), [(a, Held)]);
            s.go("siga");
            s.mgr.send_message(parent.id, "siga".into()).unwrap();
        }
        s.at(parent.id, 4, TaskStatus::Completed).await;
        s.quiet().await;
        assert_eq!(s.states(parent.id), [(a, Delivered)]);
        assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 4);
        // Uma antes da queda (não confirmada) e uma depois.
        assert_eq!(s.delivered(parent.id), [vec![a], vec![a]]);
    }
}

#[tokio::test]
async fn reinicio_com_entrega_pronta_abre_o_turno() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    let cli = s.dir.path().join("cli");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    std::fs::rename(&cli, s.dir.path().join("fora")).unwrap();
    s.go("a");
    s.at(parent.id, 1, TaskStatus::Blocked).await;
    let Scene { dir, mgr } = s;
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(mgr);
    // O daemon caiu entre a filha assentar e o pai ser acordado.
    let db = rusqlite::Connection::open(dir.path().join("av.db")).unwrap();
    db.execute_batch("UPDATE task_deliveries SET state = 'ready', reason = NULL").unwrap();
    drop(db);
    let s = Scene { mgr: Scene::open(&dir, Limits::default()), dir };
    assert_eq!(s.mgr.get_task(parent.id).unwrap().status, TaskStatus::Blocked);
    s.mgr.resume_deliveries();
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.delivered(parent.id), [vec![a]]);
}

#[tokio::test]
async fn entrega_retida_bloqueia_o_pai_e_sai_quando_o_usuario_pede() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    let b = s.delegate(parent.id, "b");
    let cli = s.dir.path().join("cli");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.until(b, |t| t.status == TaskStatus::Running).await;
    std::fs::rename(&cli, s.dir.path().join("fora")).unwrap();
    s.go("a");
    s.at(parent.id, 1, TaskStatus::Blocked).await;
    let held = &s.mgr.deliveries(parent.id).unwrap()[0];
    assert_eq!((held.child, held.state), (a, Held));
    assert!(held.reason.as_deref().is_some_and(|r| !r.is_empty()), "{held:?}");
    // Ainda sem a CLI: retida de novo, sem perder o registro.
    s.mgr.retry_deliveries(parent.id).unwrap();
    assert_eq!(s.states(parent.id), [(a, Held), (b, Pending)]);
    assert_eq!(s.mgr.get_task(parent.id).unwrap().status, TaskStatus::Blocked);
    Scene::write_cli(&s.dir);
    s.mgr.retry_deliveries(parent.id).unwrap();
    s.at(parent.id, 2, TaskStatus::Waiting).await;
    s.go("b");
    s.at(parent.id, 3, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(a, Delivered), (b, Delivered)]);
}

#[tokio::test]
async fn teto_de_custo_do_pai_retem_a_entrega() {
    let s = Scene::new();
    let parent = s.submit_spec(TaskSpec { max_cost_usd: Some(0.5), ..s.spec("pai") }).await;
    s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.go("a");
    s.at(parent.id, 1, TaskStatus::Blocked).await;
    let held = &s.mgr.deliveries(parent.id).unwrap()[0];
    assert!(held.state == Held && held.reason.as_deref().unwrap().contains("teto de custo"), "{held:?}");
}

#[tokio::test]
async fn pai_que_falhou_recebe_no_proximo_turno_bom() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.mark("falha-pai");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Failed).await;
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.states(parent.id), [(a, Held)]);
    assert_eq!(s.mgr.get_task(parent.id).unwrap().status, TaskStatus::Failed);
    s.go("siga");
    s.mgr.send_message(parent.id, "siga".into()).unwrap();
    s.at(parent.id, 3, TaskStatus::Completed).await;
    assert_eq!(s.delivered(parent.id), [vec![a]]);
}

#[tokio::test]
async fn cancelar_o_pai_descarta_as_entregas_e_ele_nao_acorda() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.until(a, |t| t.status == TaskStatus::Running).await;
    s.mgr.cancel(parent.id).unwrap();
    s.until(a, |t| t.status == TaskStatus::Cancelled).await;
    s.quiet().await;
    s.at(parent.id, 1, TaskStatus::Cancelled).await;
    assert_eq!(s.states(parent.id), [(a, Dropped)]);
}

#[tokio::test]
async fn filha_cancelada_pelo_usuario_chega_dizendo_para_nao_recriar() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.until(a, |t| t.status == TaskStatus::Running).await;
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.mgr.cancel(a).unwrap();
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert!(s.prompts().contains("cancelada pelo usuário, não recrie"), "{}", s.prompts());
}

#[tokio::test]
async fn filha_cancelada_pelo_proprio_pai_nao_o_acorda() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.until(a, |t| t.status == TaskStatus::Running).await;
    av_core::orchestration::call(&s.mgr, parent.id, "cancel", &serde_json::json!({ "id": a })).await.unwrap();
    s.until(a, |t| t.status == TaskStatus::Cancelled).await;
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(a, Dropped)]);
}

#[tokio::test]
async fn filha_apagada_chega_com_o_motivo() {
    let s = Scene::new();
    let cli = s.dir.path().join("cli");
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    std::fs::rename(&cli, s.dir.path().join("fora")).unwrap();
    s.go("a");
    s.at(parent.id, 1, TaskStatus::Blocked).await;
    s.mgr.delete_task(a).unwrap();
    Scene::write_cli(&s.dir);
    s.mgr.retry_deliveries(parent.id).unwrap();
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert!(s.prompts().contains("apagada"), "{}", s.prompts());
    // Apagar o pai apaga as linhas dele.
    s.mgr.delete_task(parent.id).unwrap();
    let db = rusqlite::Connection::open(s.dir.path().join("av.db")).unwrap();
    assert_eq!(db.query_row("SELECT COUNT(*) FROM task_deliveries", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[tokio::test]
async fn send_cria_outra_entrega_e_mensagem_do_usuario_continua_a_mesma() {
    use av_core::orchestration::call;
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("a");
    let read = call(&s.mgr, parent.id, "wait", &serde_json::json!({})).await.unwrap();
    assert!(read.contains(&a.to_string()), "{read}");
    assert_eq!(s.states(parent.id), [(a, Read)]);
    call(&s.mgr, parent.id, "send", &serde_json::json!({ "id": a, "message": "ajuste" })).await.unwrap();
    assert_eq!(s.states(parent.id), [(a, Read), (a, Pending)]);
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.go("ajuste");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(a, Read), (a, Delivered)]);

    // O usuário fala com a filha com a entrega em aberto: a mesma entrega sai quando ela assentar de novo.
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Completed).await;
    s.mgr.send_message(a, "usuario".into()).unwrap();
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    assert_eq!(s.states(parent.id), [(a, Pending)]);
    s.go("usuario");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(a, Delivered)]);
    // Sem entrega em aberto, a conversa do usuário com a filha não acorda o pai.
    s.mgr.send_message(a, "usuario".into()).unwrap();
    s.at(a, 3, TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 2);
    // Nem o reenvio dele.
    let again = s.mgr.retry(a).unwrap();
    s.until(again.id, |t| t.status == TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.states(parent.id).len(), 1);
}

#[tokio::test]
async fn wait_volta_na_primeira_e_nao_repete_o_que_ja_mostrou() {
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let (a, b) = (s.delegate(parent.id, "a"), s.delegate(parent.id, "b"));
    let reader = Reader::Task(parent.id);
    let wait = |secs: f64| {
        let (mgr, reader) = (s.mgr.clone(), reader.clone());
        async move {
            let (done, pending) = mgr.wait_first(&reader, &[a, b], Duration::from_secs_f64(secs)).await.unwrap();
            let ids = |list: Vec<Task>| list.iter().map(|t| t.id).collect::<Vec<_>>();
            (ids(done), ids(pending))
        }
    };
    assert_eq!(wait(0.05).await, (vec![], vec![a, b]));
    s.go("a");
    assert_eq!(wait(5.0).await, (vec![a], vec![b]));
    // Já vista: espera a outra em vez de devolver a mesma na hora.
    assert_eq!(wait(0.2).await, (vec![], vec![b]));
    s.go("b");
    assert_eq!(wait(5.0).await, (vec![b], vec![]));
    assert_eq!(wait(5.0).await, (vec![], vec![]));
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 1, "o que foi lido não acorda o pai");

    // `result` também conta como leitura.
    let parent = s.submit("outro").await;
    let c = s.delegate(parent.id, "c");
    s.go("c");
    s.until(c, |t| t.status == TaskStatus::Completed).await;
    av_core::orchestration::call(&s.mgr, parent.id, "result", &serde_json::json!({ "id": c })).await.unwrap();
    s.go("outro");
    s.at(parent.id, 1, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(c, Read)]);
}

#[tokio::test]
async fn wait_do_terminal_lembra_o_que_ja_mostrou_mesmo_depois_de_reiniciar() {
    use av_core::orchestration::call_from_terminal;
    let s = Scene::new();
    let cwd = s.dir.path().join("cwd").canonicalize().unwrap().display().to_string();
    s.mgr.add_project(&cwd, None).unwrap();
    let caller = s.mgr.terminal_caller("sessao-um", "kiro-cli", &cwd).unwrap().unwrap();
    let mut ids = Vec::new();
    for name in ["a", "b"] {
        let args = serde_json::json!({ "agent": "claude", "prompt": name, "isolated": false });
        let text = call_from_terminal(&s.mgr, &caller, "delegate", &args).await.unwrap();
        let out: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(out["note"].is_null(), "o terminal não é acordado");
        ids.push(out["id"].as_str().unwrap().to_owned());
    }
    let wait = |mgr: Manager, secs: f64| {
        let caller = caller.clone();
        async move {
            let text = call_from_terminal(&mgr, &caller, "wait", &serde_json::json!({ "timeout_seconds": secs })).await.unwrap();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            let tasks: Vec<String> = v["tasks"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_owned()).collect();
            (v["done"].as_bool().unwrap(), tasks)
        }
    };
    s.go("a");
    assert_eq!(wait(s.mgr.clone(), 5.0).await, (false, vec![ids[0].clone()]));
    s.go("b");
    assert_eq!(wait(s.mgr.clone(), 5.0).await, (true, vec![ids[1].clone()]));
    assert_eq!(wait(s.mgr.clone(), 1.0).await, (true, vec![]));
    assert!(s.mgr.deliveries(ids[0].parse().unwrap()).unwrap().is_empty(), "terminal não tem entrega");
    let Scene { dir, mgr } = s;
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(mgr);
    let again = Scene::open(&dir, Limits::default());
    assert_eq!(wait(again, 1.0).await, (true, vec![]));
}

#[tokio::test]
async fn projeto_pausado_segura_a_entrega_ate_retomar() {
    let s = Scene::new();
    let cwd = s.dir.path().join("cwd").canonicalize().unwrap().display().to_string();
    let project = s.mgr.add_project(&cwd, None).unwrap();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.mgr.set_project_paused(project.id, true).unwrap();
    s.go("a");
    s.until(a, |t| t.status == TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.states(parent.id), [(a, Ready)]);
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.mgr.set_project_paused(project.id, false).unwrap();
    s.at(parent.id, 2, TaskStatus::Completed).await;
}

#[tokio::test]
async fn pai_sem_vaga_acorda_mesmo_assim() {
    let s = Scene::with(Limits { max_running: Some(1), ..Limits::default() });
    let parent = s.submit("pai").await;
    s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    let other = s.submit("ocupa").await;
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.mgr.get_task(other.id).unwrap().status, TaskStatus::Running);
    s.go("ocupa");
    s.until(other.id, |t| t.status == TaskStatus::Completed).await;
}

#[tokio::test]
async fn revisao_automatica_e_after_esperam_assentar_e_a_revisao_nao_e_entregue() {
    let s = Scene::new();
    s.git();
    let input = serde_json::from_value(serde_json::json!({ "name": "Revisor da entrega", "agent": "claude_code", "autonomy": "read_only" }));
    let reviewer = s.mgr.create_preset(input.unwrap()).unwrap();
    let parent = s.submit_spec(TaskSpec { isolated: true, review_with: Some(reviewer.id), ..s.spec("pai") }).await;
    let next = s.mgr.submit(TaskSpec { after: Some(parent.id), ..s.spec("depois") }).unwrap();
    s.go("depois");
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.quiet().await;
    assert_eq!(s.mgr.children(parent.id).unwrap().len(), 1, "a revisão espera o trabalho acabar");
    assert_eq!(s.mgr.get_task(next.id).unwrap().status, TaskStatus::Queued);
    s.go("a");
    s.go("Revise");
    s.at(parent.id, 2, TaskStatus::Review).await;
    s.until(next.id, |t| t.status == TaskStatus::Completed).await;
    let review = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(t) = s.mgr.children(parent.id).unwrap().into_iter().find(|t| t.id != a) { return t }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("a revisão começa quando assenta");
    s.until(review.id, |t| t.status == TaskStatus::Completed).await;
    s.quiet().await;
    // A revisão não vira entrega: nem turno novo no pai, nem outra revisão por causa dela.
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 2);
    assert_eq!(s.mgr.children(parent.id).unwrap().len(), 2);
    assert_eq!(s.states(parent.id), [(a, Delivered)]);
}

#[tokio::test]
async fn declaracao_do_item_vale_depois_do_turno_de_entrega_mas_nao_da_mensagem_do_usuario() {
    use av_core::work::{WorkFields, WorkKind, WorkStatus};
    for by_user in [false, true] {
        let s = Scene::new();
        let cwd = s.dir.path().join("cwd").canonicalize().unwrap().display().to_string();
        let project = s.mgr.add_project(&cwd, None).unwrap();
        let fields = WorkFields { title: "Entrega".into(), criteria: vec!["passou".into()], ..Default::default() };
        let item = s.mgr.create_work_item(project.id, WorkKind::Task, fields).unwrap();
        let options = av_core::SubmitOptions { work_id: Some(item.id), ..Default::default() };
        let (task, _) = s.mgr.submit_with(s.spec("pai"), options).unwrap();
        s.until(task.id, |t| t.status == TaskStatus::Running).await;
        let a = s.delegate(task.id, "a");
        let token = s.mgr.issue_task_token_for_tests(task.id);
        s.mgr.report_work(task.id, &token, None, Some(vec!["passou".into()])).unwrap();
        s.go("pai");
        s.at(task.id, 1, TaskStatus::Waiting).await;
        assert_eq!(s.mgr.work_item(project.id, item.id).unwrap().status, WorkStatus::InProgress);
        if by_user {
            s.go("usuario");
            s.mgr.send_message(task.id, "usuario".into()).unwrap();
            s.at(task.id, 2, TaskStatus::Waiting).await;
        }
        s.go("a");
        s.at(task.id, if by_user { 3 } else { 2 }, TaskStatus::Completed).await;
        let status = s.mgr.work_item(project.id, item.id).unwrap().status;
        assert_eq!(status, if by_user { WorkStatus::InProgress } else { WorkStatus::Accepted });
        assert_eq!(s.states(task.id), [(a, Delivered)]);
    }
}

#[tokio::test]
async fn cli_muda_confirma_no_fim_e_nao_abre_turno_atras_de_turno() {
    // A CLI sai bem sem escrever um evento sequer: confirma no fim, e não abre turno atrás de turno.
    let s = Scene::new();
    let parent = s.submit("pai").await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    s.until(a, |t| t.status == TaskStatus::Running).await;
    let cli = s.dir.path().join("cli");
    let temp = s.dir.path().join("cli-muda");
    std::fs::write(&temp, "#!/bin/sh\ncat >/dev/null\n").unwrap();
    std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::rename(temp, cli).unwrap();
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    s.quiet().await;
    assert_eq!(s.mgr.get_task(parent.id).unwrap().turns, 2);
    assert_eq!(s.states(parent.id), [(a, Delivered)]);
}

#[tokio::test]
async fn turno_de_entrega_nao_refaz_a_espera_pela_tarefa_anterior() {
    let s = Scene::new();
    s.go("antes");
    let before = s.mgr.submit(s.spec("antes")).unwrap();
    s.until(before.id, |t| t.status == TaskStatus::Completed).await;
    let parent = s.submit_spec(TaskSpec { after: Some(before.id), ..s.spec("pai") }).await;
    let a = s.delegate(parent.id, "a");
    s.go("pai");
    s.at(parent.id, 1, TaskStatus::Waiting).await;
    // Apagada: numa mensagem do usuário, a espera refeita cancelaria o turno.
    s.mgr.delete_task(before.id).unwrap();
    s.go("a");
    s.at(parent.id, 2, TaskStatus::Completed).await;
    assert_eq!(s.states(parent.id), [(a, Delivered)]);
}
