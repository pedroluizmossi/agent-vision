//! O painel com erro volta ao agent (ADR 0066), com uma CLI falsa que responde um texto por turno.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use av_core::{AgentKind, EventKind, Manager, Store, Task, TaskSpec};
use serde_json::{Value, json};
use uuid::Uuid;

struct Scene {
    mgr: Manager,
    dir: PathBuf,
}

/// Um painel de uma linha de texto; com `lost`, o filho não existe.
fn panel(lost: bool) -> String {
    let line = |path: &str, value: Value| json!({ "op": "add", "path": path, "value": value }).to_string();
    let children = if lost { json!(["t", "sumiu"]) } else { json!(["t"]) };
    let lines = [
        line("/root", json!("r")),
        line("/elements/r", json!({ "type": "Stack", "props": {}, "children": children })),
        line("/elements/t", json!({ "type": "Text", "props": { "text": "oi" }, "children": [] })),
    ];
    format!("Pronto:\n\n```spec\n{}\n```", lines.join("\n"))
}

impl Scene {
    /// `answers`: a resposta de cada turno; a última se repete. A CLI espera o arquivo `go` para responder.
    fn new(answers: &[String]) -> Self {
        let dir = std::env::temp_dir().join(format!("av-paineis-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        for (i, text) in answers.iter().enumerate() {
            let init = json!({ "type": "system", "subtype": "init", "session_id": "s", "model": "m" });
            let says = json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": text }] }, "session_id": "s" });
            let end = json!({ "type": "result", "subtype": "success", "is_error": false, "result": text, "session_id": "s", "total_cost_usd": 0.0 });
            std::fs::write(dir.join(format!("r{}", i + 1)), format!("{init}\n{says}\n{end}\n")).unwrap();
        }
        let body = format!(
            "cd '{}'\ncat >> prompts\nn=$(cat n 2>/dev/null || echo 0)\nn=$((n+1))\necho $n > n\nwhile [ ! -f go ]; do sleep 0.05; done\n[ -f r$n ] || n={}\ncat r$n",
            av_fake_cli::sh_path(&dir),
            answers.len()
        );
        let bin = av_fake_cli::sh(&dir.join("claude"), &body);
        let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin)])).unwrap();
        Self { mgr, dir }
    }

    fn submit(&self) -> Task {
        let spec: TaskSpec = serde_json::from_value(json!({ "agent": "claude_code", "prompt": "mostre", "cwd": self.dir })).unwrap();
        self.mgr.submit(spec).unwrap()
    }

    /// O turno `turn` acaba com um erro da API.
    fn fails_at(&self, turn: u32) {
        let init = json!({ "type": "system", "subtype": "init", "session_id": "s", "model": "m" });
        let end = json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "result": "API Error: 529 overloaded", "session_id": "s", "total_cost_usd": 0.0 });
        std::fs::write(self.dir.join(format!("r{turn}")), format!("{init}\n{end}\n")).unwrap();
    }

    fn go(&self) {
        std::fs::write(self.dir.join("go"), "").unwrap();
    }

    /// Espera o fim do turno `turns` e confere que nenhum outro abre.
    async fn stops_at(&self, id: Uuid, turns: u32) -> Vec<EventKind> {
        let done = |t: &Task| t.turns == turns && t.status.is_settled();
        tokio::time::timeout(Duration::from_secs(20), async {
            while !done(&self.mgr.get_task(id).unwrap()) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{:?}", self.mgr.get_task(id)));
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(done(&self.mgr.get_task(id).unwrap()), "abriu outro turno");
        self.mgr.events(id, None).unwrap().into_iter().map(|e| e.kind).collect()
    }

    fn prompts(&self) -> String {
        std::fs::read_to_string(self.dir.join("prompts")).unwrap()
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn refused(events: &[EventKind]) -> Vec<(u32, u32, usize)> {
    let read = |e: &EventKind| match e {
        EventKind::PanelRefused { problems, attempt, max, .. } => Some((*attempt, *max, problems.len())),
        _ => None,
    };
    events.iter().filter_map(read).collect()
}

fn from_user(events: &[EventKind]) -> usize {
    events.iter().filter(|e| matches!(e, EventKind::UserMessage { .. })).count()
}

#[tokio::test]
async fn o_agent_fica_sabendo_do_erro_e_corrige() {
    let s = Scene::new(&[panel(true), panel(false)]);
    s.go();
    let events = s.stops_at(s.submit().id, 2).await;
    assert_eq!(refused(&events), [(1, 2, 1)]);
    let marked = events.iter().find_map(|e| if let EventKind::PanelRefused { panels, .. } = e { Some(panels.clone()) } else { None });
    assert_eq!(marked.unwrap(), [av_core::panels::id(&av_core::panels::blocks(&panel(true))[0])], "o app sabe qual painel recolher");
    assert_eq!(from_user(&events), 1, "a correção não aparece como mensagem do usuário");
    let prompts = s.prompts();
    assert!(prompts.contains("não é uma mensagem do usuário") && prompts.contains("o filho `sumiu` não existe"), "{prompts}");
}

#[tokio::test]
async fn as_correcoes_tem_fim_e_o_usuario_fica_sabendo() {
    let s = Scene::new(&[panel(true)]);
    s.go();
    let task = s.submit();
    let events = s.stops_at(task.id, 3).await;
    assert_eq!(refused(&events), [(1, 2, 1), (2, 2, 1)]);
    let notices: Vec<_> = events.iter().filter_map(|e| if let EventKind::Notice { text } = e { Some(text) } else { None }).collect();
    assert!(notices.len() == 1 && notices[0].contains("`sumiu`"), "{notices:?}");
    // Uma mensagem nova recomeça a conta.
    s.mgr.send_message(task.id, "de novo".into()).unwrap();
    assert_eq!(refused(&s.stops_at(task.id, 6).await).len(), 4);
}

#[tokio::test]
async fn painel_certo_nao_abre_turno() {
    let s = Scene::new(&[panel(false)]);
    s.go();
    assert!(refused(&s.stops_at(s.submit().id, 1).await).is_empty());
}

#[tokio::test]
async fn a_mensagem_do_usuario_na_fila_passa_na_frente() {
    let s = Scene::new(&[panel(true), panel(false)]);
    let task = s.submit();
    tokio::time::timeout(Duration::from_secs(20), async {
        while !s.dir.join("n").exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    s.mgr.queue_message(task.id, "esquece o painel".into(), vec![]).unwrap();
    s.go();
    let events = s.stops_at(task.id, 2).await;
    assert!(refused(&events).is_empty());
    assert_eq!(from_user(&events), 2);
}

#[tokio::test]
async fn a_correcao_nao_reabre_a_tarefa_concluida() {
    let s = Scene::new(&[panel(true), panel(false)]);
    let task = s.submit();
    s.mgr.set_closed(task.id, true).unwrap();
    s.go();
    assert!(refused(&s.stops_at(task.id, 1).await).is_empty());
    assert!(s.mgr.get_task(task.id).unwrap().closed_at.is_some());
}

#[tokio::test]
async fn a_correcao_que_falha_nao_desfaz_a_tarefa_pronta() {
    let s = Scene::new(&[panel(true), panel(false)]);
    s.fails_at(2);
    s.go();
    let task = s.submit();
    let events = s.stops_at(task.id, 2).await;
    let task = s.mgr.get_task(task.id).unwrap();
    assert_eq!((task.status, task.failure), (av_core::TaskStatus::Completed, None));
    assert_eq!(task.summary.as_deref(), Some(panel(true).as_str()));
    assert!(events.iter().any(|e| matches!(e, EventKind::Notice { text } if text.contains("não terminou"))));
}

#[tokio::test]
async fn a_correcao_mantem_o_resultado_e_troca_o_painel() {
    let found = |lost| panel(lost).replace("Pronto:", "Achei 3 bugs no login:");
    let s = Scene::new(&[found(true), panel(false)]);
    s.go();
    let task = s.submit();
    s.stops_at(task.id, 2).await;
    assert_eq!(s.mgr.get_task(task.id).unwrap().summary, Some(found(false)));
}
