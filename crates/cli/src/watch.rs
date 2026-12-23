//! `av watch`: acompanha as tarefas ao vivo pelo WebSocket do daemon.

use std::collections::HashMap;
use std::io::{IsTerminal, Write};
use std::time::Duration;

use anyhow::bail;
use av_core::{BusMessage, Task, TaskEvent, TaskStatus};
use chrono::Utc;
use futures_util::StreamExt;
use uuid::Uuid;

use crate::client::Client;
use crate::render;

/// Como a saída é entregue: tabela redesenhada (terminal), uma linha por mudança de status
/// (logs) ou JSONL com a tarefa a cada atualização (`--json`).
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Screen,
    Lines,
    Json,
}

const ACTIVITY_TAIL: usize = 200;

fn latest_activity(events: &[TaskEvent]) -> Option<String> {
    events.iter().rev().find_map(|event| render::activity(&event.kind))
}

async fn load_activity(client: &Client, id: Uuid) -> Option<String> {
    if let Ok(tail) = client.tail_events(id, ACTIVITY_TAIL).await {
        let activity = latest_activity(&tail);
        if activity.is_some() || tail.len() < ACTIVITY_TAIL {
            return activity;
        }
    }
    // A atividade pode ser anterior à cauda.
    latest_activity(&client.events(id, None).await.ok()?)
}

struct Watch {
    all: bool,
    limit: usize,
    mode: Mode,
    tasks: HashMap<Uuid, Task>,
    /// Ferramenta ou mensagem mais recente de cada tarefa.
    activity: HashMap<Uuid, String>,
}

/// Devolve o terminal ao normal mesmo se o `av watch` sair por erro.
struct ScreenGuard;

impl ScreenGuard {
    fn enter() -> Self {
        // Tela alternativa, cursor escondido e sem quebra de linha (linhas longas são cortadas).
        print!("\x1b[?1049h\x1b[?25l\x1b[?7l");
        let _ = std::io::stdout().flush();
        ScreenGuard
    }
}

impl Drop for ScreenGuard {
    fn drop(&mut self) {
        print!("\x1b[?7h\x1b[?25h\x1b[?1049l");
        let _ = std::io::stdout().flush();
    }
}

pub async fn run(client: &Client, all: bool, limit: usize, json: bool) -> anyhow::Result<()> {
    let mode = match (json, std::io::stdout().is_terminal()) {
        (true, _) => Mode::Json,
        (false, true) => Mode::Screen,
        (false, false) => Mode::Lines,
    };
    // Assina antes de carregar o estado para não perder mudanças no intervalo.
    let mut bus = Box::pin(client.subscribe().await?);
    let mut watch = Watch { all, limit, mode, tasks: HashMap::new(), activity: HashMap::new() };
    watch.load(client).await?;

    let _guard = (mode == Mode::Screen).then(ScreenGuard::enter);
    watch.snapshot()?;
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = tick.tick() => watch.draw(),
            msg = bus.next() => match msg {
                None => bail!("o daemon fechou a conexão"),
                Some(Err(e)) => return Err(e.context("conexão com o daemon caiu")),
                // `resync`: ficamos para trás; recarrega pelo REST.
                Some(Ok(None)) => {
                    // Recomeça do zero: o que terminou ou foi apagado no intervalo não vem na lista nova e
                    // ficaria na tela como estava (rodando) para sempre.
                    watch.tasks.clear();
                    watch.load(client).await?;
                    let Watch { tasks, activity, .. } = &mut watch;
                    activity.retain(|id, _| tasks.contains_key(id));
                    watch.draw();
                }
                Some(Ok(Some(bus))) => watch.handle(bus)?,
            },
        }
    }
    Ok(())
}

impl Watch {
    /// Carrega as tarefas e, das que ainda rodam, a atividade mais recente.
    async fn load(&mut self, client: &Client) -> anyhow::Result<()> {
        // Sem `--all`, todas as ativas (até 1000), não só as `limit` mostradas: quando uma termina, a
        // próxima já está no mapa.
        let tasks = if self.all { client.tasks(self.limit, false, None).await? } else { client.tasks(1000, true, None).await? };
        for task in tasks {
            if self.mode == Mode::Screen
                && !task.status.is_idle()
                && !self.activity.contains_key(&task.id)
                && let Some(activity) = load_activity(client, task.id).await
            {
                self.activity.insert(task.id, activity);
            }
            self.tasks.insert(task.id, task);
        }
        Ok(())
    }

    fn shown(&self) -> Vec<&Task> {
        render::watch_select(self.tasks.values(), self.all, self.limit)
    }

    /// Primeira saída: o quadro, ou uma linha/objeto por tarefa mostrada (da mais antiga).
    fn snapshot(&self) -> anyhow::Result<()> {
        let now = Utc::now();
        for task in self.shown().into_iter().rev() {
            match self.mode {
                Mode::Screen => {}
                Mode::Lines => println!("{}", render::watch_status_line(task, now)),
                Mode::Json => println!("{}", serde_json::to_string(task)?),
            }
        }
        self.draw();
        Ok(())
    }

    fn draw(&self) {
        if self.mode != Mode::Screen {
            return;
        }
        let frame = render::watch_frame(&self.shown(), &self.activity, self.all, Utc::now(), true);
        print!("{}", render::screen(&frame));
        let _ = std::io::stdout().flush();
    }

    fn handle(&mut self, msg: BusMessage) -> anyhow::Result<()> {
        match msg {
            // Chats do painel ficam fora, como na primeira carga (a lista do REST não os traz) e no `av ps`.
            BusMessage::TaskUpdated(task) if task.spec.chat => {}
            BusMessage::TaskUpdated(task) => {
                let before: Option<TaskStatus> = self.tasks.get(&task.id).map(|t| t.status);
                match self.mode {
                    Mode::Json => println!("{}", serde_json::to_string(&task)?),
                    Mode::Lines if before != Some(task.status) => {
                        println!("{}", render::watch_status_line(&task, Utc::now()))
                    }
                    _ => {}
                }
                if task.status.is_idle() {
                    self.activity.remove(&task.id);
                }
                self.tasks.insert(task.id, task);
                self.forget_old();
            }
            BusMessage::TaskEvent(ev) if self.mode == Mode::Screen => {
                if let Some(a) = render::activity(&ev.kind) {
                    self.activity.insert(ev.task_id, a);
                }
            }
            BusMessage::TaskDeleted(id) => {
                self.tasks.remove(&id);
                self.activity.remove(&id);
            }
            _ => return Ok(()),
        }
        self.draw();
        Ok(())
    }

    /// Não deixa o mapa crescer sem fim num `av watch` longo: só as encerradas mais antigas saem.
    fn forget_old(&mut self) {
        let keep = self.limit.max(50) * 2;
        if self.tasks.len() <= keep {
            return;
        }
        let mut done: Vec<(chrono::DateTime<Utc>, Uuid)> =
            self.tasks.values().filter(|t| t.status.is_settled()).map(|t| (t.created_at, t.id)).collect();
        done.sort();
        let extra = self.tasks.len() - keep;
        for (_, id) in done.into_iter().take(extra) {
            self.tasks.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::tests::{event_fixture, mock_client, task_fixture};
    use av_core::EventKind;
    use axum::{Json, Router, extract::RawQuery, routing::get};
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn watch_so_busca_atividade_na_tela_e_recua_quando_a_cauda_esta_cheia() {
        let id = Uuid::new_v4();
        let queries = Arc::new(Mutex::new(Vec::new()));
        let app = Router::new()
            .route("/api/tasks", get(move || async move { Json(vec![task_fixture(id, "running")]) }))
            .route("/api/tasks/{id}/events", get({
                let queries = queries.clone();
                move |RawQuery(query): RawQuery| {
                    let queries = queries.clone();
                    async move {
                        let mut queries = queries.lock().unwrap();
                        queries.push(query.clone());
                        let kind = |text: &str| EventKind::Message { text: text.into() };
                        let events = match (query.is_some(), queries.len()) {
                            (true, 1) => vec![event_fixture(id, 1, kind("atividade recente"))],
                            (true, _) => (2..=ACTIVITY_TAIL as u64 + 1)
                                .map(|seq| event_fixture(id, seq, EventKind::Status { status: TaskStatus::Running, cancelled_by: None }))
                                .collect(),
                            (false, _) => vec![event_fixture(id, 1, kind("atividade antiga"))],
                        };
                        Json(events)
                    }
                }
            }));
        let (client, server) = mock_client(app).await;
        for (mode, expected) in [
            (Mode::Json, None),
            (Mode::Lines, None),
            (Mode::Screen, Some("atividade recente")),
            (Mode::Screen, Some("atividade antiga")),
        ] {
            let mut watch = Watch { all: false, limit: 20, mode, tasks: HashMap::new(), activity: HashMap::new() };
            watch.load(&client).await.unwrap();
            assert_eq!(watch.shown().iter().map(|task| task.id).collect::<Vec<_>>(), [id]);
            assert_eq!(watch.activity.get(&id).map(String::as_str), expected);
        }
        let tail = Some(format!("tail={ACTIVITY_TAIL}"));
        assert_eq!(*queries.lock().unwrap(), [tail.clone(), tail, None]);
        server.abort();
    }
}
