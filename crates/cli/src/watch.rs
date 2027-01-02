//! `av watch`: acompanha as tarefas ao vivo pelo WebSocket do daemon.
//!
//! O WebSocket só traz mudanças, então o estado vem do REST em três horas: na abertura, depois de um `resync` e a
//! cada reconexão. Nas duas últimas a lista nova substitui a antiga, e as linhas e o JSON mostram só o que mudou.
//! Sem daemon na abertura é erro; depois disso, a queda dele vira espera crescente até ele voltar.
//! Na saída padrão só saem tarefas: os avisos de conexão vão para o stderr.

use std::collections::HashMap;
use std::io::{IsTerminal, Write};
use std::pin::Pin;
use std::time::Duration;

use av_core::{BusMessage, Task, TaskEvent, TaskStatus};
use chrono::{DateTime, Utc};
use futures_util::{Stream, StreamExt};
use uuid::Uuid;

use crate::client::{Client, TaskQuery, Unauthorized};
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
/// Tarefas cuja atividade é lida ao mesmo tempo na abertura.
const ACTIVITY_READS: usize = 8;

/// Espera antes de reconectar: dobra a cada tentativa que falha, até o teto.
const RETRY_MIN: Duration = Duration::from_millis(500);
const RETRY_MAX: Duration = Duration::from_secs(10);
/// Quanto uma tentativa espera o daemon aceitar o WebSocket.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

type Bus = Pin<Box<dyn Stream<Item = anyhow::Result<Option<BusMessage>>> + Send>>;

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

struct Watch<W> {
    all: bool,
    limit: usize,
    mode: Mode,
    out: W,
    state: State,
}

#[derive(Default)]
struct State {
    tasks: HashMap<Uuid, Task>,
    /// Ferramenta ou mensagem mais recente de cada tarefa.
    activity: HashMap<Uuid, String>,
    /// Quem terminou até aqui e não está em `tasks` já tinha acabado (ou já teve a linha do fim).
    since: DateTime<Utc>,
}

impl State {
    /// `task` chega com um status novo em relação a este estado.
    fn status_changed(&self, task: &Task) -> bool {
        match self.tasks.get(&task.id) {
            Some(before) => before.status != task.status,
            // Uma edição numa encerrada que não conhecemos não é o fim dela.
            None => !task.status.is_settled() || task.finished_at.is_some_and(|at| at > self.since),
        }
    }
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
    let mut watch = Watch { all, limit, mode, out: std::io::stdout(), state: State::default() };
    // Em volta de tudo: o Ctrl+C sai também no meio de uma leitura ou da espera para reconectar.
    tokio::select! {
        biased;
        _ = tokio::signal::ctrl_c() => Ok(()),
        result = watch.run(client) => result,
    }
}

impl<W: Write> Watch<W> {
    /// Segue até um erro que tentar de novo não resolve (a saída fechou, o token não vale).
    async fn run(&mut self, client: &Client) -> anyhow::Result<()> {
        let (mut bus, state) = self.open(client).await?;
        self.state = state;
        let _guard = (self.mode == Mode::Screen).then(ScreenGuard::enter);
        self.snapshot()?;
        loop {
            let lost = self.listen(client, &mut bus).await?;
            bus = self.reconnect(client, lost).await?;
        }
    }

    /// Assina o barramento e lê o estado, nesta ordem, para não perder mudanças no intervalo.
    async fn open(&self, client: &Client) -> anyhow::Result<(Bus, State)> {
        let since = Utc::now();
        let bus = tokio::time::timeout(CONNECT_TIMEOUT, client.subscribe())
            .await
            .map_err(|_| anyhow::anyhow!("o daemon em {} não respondeu", client.addr()))??;
        Ok((Box::pin(bus), State { since, ..self.fetch(client).await? }))
    }

    /// Mostra as mudanças até a conexão cair, e devolve o motivo da queda.
    async fn listen(&mut self, client: &Client, bus: &mut Bus) -> anyhow::Result<anyhow::Error> {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                _ = tick.tick() => self.draw()?,
                msg = bus.next() => match msg {
                    None => return Ok(anyhow::anyhow!("o daemon fechou a conexão")),
                    Some(Err(e)) => return Ok(e),
                    // `resync`: ficamos para trás; recarrega pelo REST.
                    Some(Ok(None)) => match self.fetch(client).await {
                        Ok(state) => self.replace(state)?,
                        Err(e) => return Ok(e),
                    },
                    Some(Ok(Some(msg))) => self.handle(msg)?,
                },
            }
        }
    }

    /// Tenta até o daemon voltar e troca o estado pelo atual.
    async fn reconnect(&mut self, client: &Client, lost: anyhow::Error) -> anyhow::Result<Bus> {
        if self.mode != Mode::Screen {
            eprintln!("aviso: conexão com o daemon caiu ({lost:#}); tentando de novo");
        }
        self.state.activity.clear();
        let mut wait = RETRY_MIN;
        let mut token_reloaded = false;
        loop {
            if self.mode == Mode::Screen {
                write!(self.out, "{}", render::screen(&render::watch_offline(client.addr())))?;
                self.out.flush()?;
            }
            tokio::time::sleep(wait).await;
            match self.open(client).await {
                Ok((bus, state)) => {
                    if self.mode != Mode::Screen {
                        eprintln!("aviso: conexão com o daemon refeita");
                    }
                    self.replace(state)?;
                    return Ok(bus);
                }
                // O token pode ter sido trocado com o daemon parado (`av token rotate`): relê uma vez.
                Err(e) if e.is::<Unauthorized>() => {
                    if token_reloaded {
                        return Err(e);
                    }
                    token_reloaded = true;
                    client.reload_token();
                }
                Err(_) => wait = (wait * 2).min(RETRY_MAX),
            }
        }
    }

    /// Lê as tarefas e, na tela, a atividade mais recente das que ainda rodam.
    async fn fetch(&self, client: &Client) -> anyhow::Result<State> {
        // Sem `--all`, todas as ativas (até 1000), não só as `limit` mostradas: quando uma termina, a
        // próxima já está no mapa.
        let limit = if self.all { self.limit } else { 1000 };
        let since = Utc::now();
        let tasks = client.tasks(limit, &TaskQuery { active: !self.all, ..Default::default() }).await?;
        let mut state = State { since, ..Default::default() };
        if self.mode == Mode::Screen {
            let working = tasks.iter().filter(|task| !task.status.is_idle()).map(|task| async {
                let known = self.state.activity.get(&task.id).cloned();
                Some((task.id, if known.is_some() { known } else { load_activity(client, task.id).await }?))
            });
            state.activity = futures_util::stream::iter(working).buffer_unordered(ACTIVITY_READS).filter_map(std::future::ready).collect().await;
        }
        state.tasks = tasks.into_iter().map(|task| (task.id, task)).collect();
        // A que espera revisão já terminou, mas mesclar ou descartar ainda muda o status dela: sem conhecê-la,
        // as linhas não teriam como separar isso de uma edição.
        if self.mode == Mode::Lines {
            let review = client.tasks(1000, &TaskQuery { status: Some(TaskStatus::Review), ..Default::default() }).await?;
            state.tasks.extend(review.into_iter().map(|task| (task.id, task)));
        }
        // As linhas e o JSON contam o fim de cada tarefa: a que acabou no intervalo não vem na lista das ativas.
        if self.mode != Mode::Screen {
            for (id, task) in &self.state.tasks {
                if (!task.status.is_settled() || (self.mode == Mode::Lines && task.status == TaskStatus::Review))
                    && !state.tasks.contains_key(id)
                    && let Some(task) = client.find_task(*id).await?
                {
                    state.tasks.insert(*id, task);
                }
            }
        }
        Ok(state)
    }

    /// Troca o estado inteiro, para o que terminou ou foi apagado no intervalo não ficar como estava, e mostra
    /// o que mudou.
    fn replace(&mut self, state: State) -> anyhow::Result<()> {
        let old = std::mem::replace(&mut self.state, state);
        let mut tasks: Vec<&Task> = self.state.tasks.values().collect();
        tasks.sort_by_key(|t| (t.created_at, t.id));
        let now = Utc::now();
        for task in tasks {
            let before = old.tasks.get(&task.id);
            match self.mode {
                Mode::Screen => break,
                Mode::Lines if old.status_changed(task) => {
                    writeln!(self.out, "{}", render::watch_status_line(task, now))?;
                }
                Mode::Lines => {}
                Mode::Json => {
                    let line = serde_json::to_string(task)?;
                    if before.map(serde_json::to_string).transpose()?.as_ref() != Some(&line) {
                        writeln!(self.out, "{line}")?;
                    }
                }
            }
        }
        self.forget_old();
        self.draw()
    }

    fn shown(&self) -> Vec<&Task> {
        render::watch_select(self.state.tasks.values(), self.all, self.limit)
    }

    /// Primeira saída: o quadro, ou uma linha/objeto por tarefa mostrada (da mais antiga).
    fn snapshot(&mut self) -> anyhow::Result<()> {
        let now = Utc::now();
        for task in render::watch_select(self.state.tasks.values(), self.all, self.limit).into_iter().rev() {
            match self.mode {
                Mode::Screen => {}
                Mode::Lines => writeln!(self.out, "{}", render::watch_status_line(task, now))?,
                Mode::Json => writeln!(self.out, "{}", serde_json::to_string(task)?)?,
            }
        }
        self.draw()
    }

    fn draw(&mut self) -> anyhow::Result<()> {
        if self.mode != Mode::Screen {
            return Ok(());
        }
        let active: Vec<&Task> = self.state.tasks.values().filter(|t| !t.status.is_settled()).collect();
        let frame = render::watch_frame(&self.shown(), &active, &self.state.activity, self.all, Utc::now(), render::color());
        write!(self.out, "{}", render::screen(&frame))?;
        self.out.flush()?;
        Ok(())
    }

    fn handle(&mut self, msg: BusMessage) -> anyhow::Result<()> {
        match msg {
            // Chats do painel ficam fora, como na primeira carga (a lista do REST não os traz) e no `av ps`.
            BusMessage::TaskUpdated(task) if task.spec.chat => {}
            BusMessage::TaskUpdated(task) => {
                match self.mode {
                    Mode::Json => writeln!(self.out, "{}", serde_json::to_string(&task)?)?,
                    Mode::Lines if self.state.status_changed(&task) => {
                        writeln!(self.out, "{}", render::watch_status_line(&task, Utc::now()))?
                    }
                    _ => {}
                }
                if task.status.is_idle() {
                    self.state.activity.remove(&task.id);
                }
                self.state.tasks.insert(task.id, task);
                self.forget_old();
            }
            BusMessage::TaskEvent(ev) if self.mode == Mode::Screen => {
                // De um chat do painel, ou atrasado de uma tarefa parada, não há linha que o mostre. Um texto que chega aos poucos
                // repete a atividade: redesenhar a cada pedaço só gastaria o terminal.
                let works = self.state.tasks.get(&ev.task_id).is_some_and(|task| !task.status.is_idle());
                let Some(activity) = render::activity(&ev.kind).filter(|_| works) else { return Ok(()) };
                if self.state.activity.get(&ev.task_id) == Some(&activity) {
                    return Ok(());
                }
                self.state.activity.insert(ev.task_id, activity);
            }
            BusMessage::TaskDeleted(id) => {
                self.state.tasks.remove(&id);
                self.state.activity.remove(&id);
            }
            _ => return Ok(()),
        }
        self.draw()
    }

    /// Não deixa o mapa crescer sem fim num `av watch` longo: só as encerradas mais antigas saem. Nas linhas, a que
    /// espera revisão fica, porque o status dela ainda muda.
    fn forget_old(&mut self) {
        let keep = self.limit.max(50) * 2;
        if self.state.tasks.len() <= keep {
            return;
        }
        let kept = |t: &Task| !t.status.is_settled() || (self.mode == Mode::Lines && t.status == TaskStatus::Review);
        let mut done: Vec<(DateTime<Utc>, Uuid)> = self.state.tasks.values().filter(|t| !kept(t)).map(|t| (t.created_at, t.id)).collect();
        done.sort();
        let extra = self.state.tasks.len() - keep;
        for (_, id) in done.into_iter().take(extra) {
            let ended = self.state.tasks.remove(&id).and_then(|task| task.finished_at);
            self.state.since = self.state.since.max(ended.unwrap_or_default());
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
            let mut watch = Watch { all: false, limit: 20, mode, out: Vec::new(), state: State::default() };
            watch.state = watch.fetch(&client).await.unwrap();
            assert_eq!(watch.shown().iter().map(|task| task.id).collect::<Vec<_>>(), [id]);
            assert_eq!(watch.state.activity.get(&id).map(String::as_str), expected);
        }
        let tail = Some(format!("tail={ACTIVITY_TAIL}"));
        assert_eq!(*queries.lock().unwrap(), [tail.clone(), tail, None]);
        server.abort();
    }

    /// Um daemon falso num runtime próprio: largá-lo fecha a porta e as conexões, como na morte do processo.
    struct FakeDaemon {
        addr: std::net::SocketAddr,
        runtime: Option<tokio::runtime::Runtime>,
    }

    impl FakeDaemon {
        /// `active` é a lista das ativas; `others`, as que só saem pelo id. O barramento manda `live` e fica aberto.
        fn start(addr: &str, active: Vec<Task>, others: Vec<Task>, live: Option<Task>) -> Self {
            use axum::extract::{Path, WebSocketUpgrade, ws};
            use axum::http::StatusCode;
            let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
            // O WebSocket só fala depois da lista: a ordem da saída fica certa.
            let listed = Arc::new(tokio::sync::Notify::new());
            let app = Router::new()
                .route("/api/ws", get({
                    let listed = listed.clone();
                    move |upgrade: WebSocketUpgrade| async move {
                        upgrade.on_upgrade(move |mut socket| async move {
                            listed.notified().await;
                            if let Some(task) = live {
                                let text = serde_json::to_string(&BusMessage::TaskUpdated(task)).unwrap();
                                socket.send(ws::Message::Text(text.into())).await.unwrap();
                            }
                            let _ = socket.recv().await;
                        })
                    }
                }))
                .route("/api/tasks", get(move || async move {
                    listed.notify_one();
                    Json(active)
                }))
                .route("/api/tasks/{id}/events", get(|| async { Json(Vec::<TaskEvent>::new()) }))
                .route("/api/tasks/{id}", get(move |Path(id): Path<Uuid>| async move {
                    others.into_iter().find(|t| t.id == id).map(Json).ok_or(StatusCode::NOT_FOUND)
                }));
            let listener = runtime.block_on(tokio::net::TcpListener::bind(addr)).unwrap();
            let addr = listener.local_addr().unwrap();
            runtime.spawn(async move { axum::serve(listener, app).await.unwrap() });
            Self { addr, runtime: Some(runtime) }
        }
    }

    impl Drop for FakeDaemon {
        fn drop(&mut self) {
            if let Some(runtime) = self.runtime.take() {
                runtime.shutdown_timeout(Duration::from_secs(2));
            }
        }
    }

    #[derive(Clone, Default)]
    struct Output(Arc<Mutex<Vec<u8>>>);

    impl Write for Output {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Output {
        fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }

        fn wait_for(&self, what: &str, done: impl Fn(&str) -> bool) -> String {
            let start = std::time::Instant::now();
            loop {
                let text = self.text();
                if done(&text) {
                    return text;
                }
                assert!(start.elapsed() < Duration::from_secs(20), "{what} não apareceu em:\n{text}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    fn named(n: u128, prompt: &str, status: &str) -> Task {
        let mut task = task_fixture(Uuid::from_u128(n << 96), status);
        task.spec.prompt = prompt.into();
        task
    }

    /// Roda o `av watch` de verdade enquanto o daemon cai e volta na mesma porta, e devolve a saída de antes e a
    /// de depois da volta. No intervalo, uma tarefa terminou, outra foi apagada, a terceira segue rodando e
    /// chegou uma nova; depois da volta, o barramento avisa que a que seguia falhou.
    fn watch_through_restart(mode: Mode) -> (String, String) {
        let (ends, gone, stays) = (named(1, "termina", "running"), named(2, "apagada", "running"), named(3, "segue", "running"));
        let first = FakeDaemon::start("127.0.0.1:0", vec![ends, gone, stays.clone()], vec![], None);
        let addr = first.addr.to_string();
        let output = Output::default();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let watcher = std::thread::spawn({
            let (addr, out) = (addr.clone(), output.clone());
            move || {
                let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                let client = Client::with_token(&addr, av_daemon::TEST_TOKEN);
                let mut watch = Watch { all: false, limit: 20, mode, out, state: State::default() };
                runtime.block_on(async {
                    tokio::select! {
                        _ = stopped => None,
                        result = watch.run(&client) => Some(result),
                    }
                })
            }
        });
        output.wait_for("a primeira lista", |t| ["termina", "apagada", "segue"].iter().all(|p| t.contains(p)));
        drop(first);
        if mode == Mode::Screen {
            output.wait_for("o aviso na tela", |t| t.contains("sem conexão com o daemon"));
        }
        let before = output.text();
        let second = FakeDaemon::start(
            &addr,
            vec![stays, named(4, "nova", "running")],
            vec![named(1, "termina", "completed")],
            Some(named(3, "segue", "failed")),
        );
        let after = output.wait_for("a mudança depois da volta", |t| {
            let t = &t[before.len()..];
            // Na tela, a que falhou sai do quadro das ativas.
            if mode == Mode::Screen { t.rsplit("\x1b[H").next().is_some_and(|f| f.contains("nova") && !f.contains("segue")) }
            else { t.lines().any(|l| l.contains("segue")) }
        })[before.len()..].to_owned();
        let _ = stop.send(());
        let ended = watcher.join().unwrap();
        assert!(ended.is_none(), "o watch saiu sozinho: {ended:?}");
        drop(second);
        (before, after)
    }

    #[test]
    fn watch_reconecta_na_tela_sem_deixar_tarefa_antiga() {
        let (before, after) = watch_through_restart(Mode::Screen);
        let offline = before.rsplit("\x1b[H").next().unwrap();
        assert!(offline.contains("sem conexão") && !offline.contains("segue"), "{offline}");
        assert!(after.contains("nova"));
        assert!(!after.contains("termina") && !after.contains("apagada"), "{after}");
    }

    #[test]
    fn watch_reconecta_nas_linhas_e_conta_so_o_que_mudou() {
        let (_, after) = watch_through_restart(Mode::Lines);
        let lines: Vec<&str> = after.lines().collect();
        assert_eq!(lines.len(), 3, "{after}");
        assert!(lines[0].contains("concluída") && lines[0].contains("termina"), "{after}");
        assert!(lines[1].contains("rodando") && lines[1].contains("nova"), "{after}");
        assert!(lines[2].contains("falhou") && lines[2].contains("segue"), "{after}");
    }

    #[test]
    fn watch_reconecta_no_json_so_com_tarefas_na_saida() {
        let (before, after) = watch_through_restart(Mode::Json);
        let read = |text: &str| -> Vec<(String, TaskStatus)> {
            text.lines().map(|l| serde_json::from_str::<Task>(l).unwrap()).map(|t| (t.spec.prompt, t.status)).collect()
        };
        assert_eq!(read(&before).len(), 3);
        assert_eq!(read(&after), [
            ("termina".to_owned(), TaskStatus::Completed),
            ("nova".to_owned(), TaskStatus::Running),
            ("segue".to_owned(), TaskStatus::Failed),
        ]);
    }

    #[test]
    fn nas_linhas_editar_uma_encerrada_fora_do_mapa_nao_anuncia_o_fim() {
        let mut watch = Watch { all: false, limit: 20, mode: Mode::Lines, out: Vec::new(), state: State::default() };
        watch.state.since = Utc::now();
        let ended = |n: u128, prompt: &str, minutes: i64| {
            let mut task = named(n, prompt, "completed");
            task.finished_at = Some(Utc::now() + chrono::Duration::minutes(minutes));
            task
        };
        let mut printed = |task: Task| {
            watch.out.clear();
            watch.handle(BusMessage::TaskUpdated(task)).unwrap();
            String::from_utf8(watch.out.clone()).unwrap()
        };
        assert_eq!(printed(ended(1, "antiga", -60)), "", "já tinha terminado antes do watch");
        assert!(printed(named(1, "antiga", "running")).contains("rodando"), "retomada");
        assert!(printed(ended(1, "antiga", 1)).contains("concluída"), "terminou de novo");
        assert!(printed(ended(2, "fora da lista", 1)).contains("concluída"), "terminou agora, sem estar no mapa");
        assert_eq!(printed(ended(2, "fora da lista", 1)), "", "editada depois do fim");

        // A que saiu do mapa por ser antiga já teve a linha dela.
        for n in 3..=103 {
            printed(ended(n, "outra", 2));
        }
        assert_eq!(printed(ended(1, "antiga", 1)), "", "editada depois de sair do mapa");

        // Na recarga, a antiga que entra na lista das mais recentes também não é novidade.
        watch.out.clear();
        watch.state = State { since: Utc::now(), ..Default::default() };
        let tasks = [ended(1, "antiga", -60), ended(2, "terminou na queda", 1)];
        watch.replace(State { tasks: tasks.into_iter().map(|t| (t.id, t)).collect(), ..Default::default() }).unwrap();
        let text = String::from_utf8(watch.out.clone()).unwrap();
        assert!(text.lines().count() == 1 && text.contains("terminou na queda"), "{text}");
    }

    #[tokio::test]
    async fn nas_linhas_mesclar_uma_que_ja_esperava_revisao_ganha_linha() {
        let (merged, dropped) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let waiting = Arc::new(Mutex::new(vec![task_fixture(merged, "review"), task_fixture(dropped, "review")]));
        let app = Router::new()
            .route("/api/tasks", get({
                let waiting = waiting.clone();
                move |RawQuery(query): RawQuery| {
                    let review = query.is_some_and(|q| q.contains("status=review"));
                    let tasks = if review { waiting.lock().unwrap().clone() } else { Vec::new() };
                    async move { Json(tasks) }
                }
            }))
            .route("/api/tasks/{id}", get(move || async move { Json(task_fixture(dropped, "completed")) }));
        let (client, server) = mock_client(app).await;
        let mut watch = Watch { all: false, limit: 20, mode: Mode::Lines, out: Vec::new(), state: State::default() };
        watch.state = watch.fetch(&client).await.unwrap();
        let printed = |watch: &mut Watch<Vec<u8>>, task: Task| {
            watch.out.clear();
            watch.handle(BusMessage::TaskUpdated(task)).unwrap();
            String::from_utf8(watch.out.clone()).unwrap()
        };
        assert_eq!(printed(&mut watch, task_fixture(merged, "review")), "", "só editada");
        assert!(printed(&mut watch, task_fixture(merged, "completed")).contains("concluída"), "mesclada");

        // Mesclada com a conexão caída: sai na recarga.
        waiting.lock().unwrap().clear();
        watch.out.clear();
        let state = watch.fetch(&client).await.unwrap();
        watch.replace(state).unwrap();
        let text = String::from_utf8(watch.out.clone()).unwrap();
        assert!(text.lines().count() == 1 && text.contains("concluída"), "{text}");
        server.abort();
    }

    #[test]
    fn so_a_atividade_nova_de_uma_tarefa_da_lista_redesenha() {
        let (works, waits, chat) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let mut watch = Watch { all: false, limit: 20, mode: Mode::Screen, out: Vec::new(), state: State::default() };
        for (id, status) in [(works, "running"), (waits, "waiting")] {
            watch.state.tasks.insert(id, task_fixture(id, status));
        }
        let mut drawn = |id: Uuid, text: &str| {
            watch.out.clear();
            watch.handle(BusMessage::TaskEvent(event_fixture(id, 1, EventKind::Message { text: text.into() }))).unwrap();
            (!watch.out.is_empty(), watch.state.activity.len())
        };
        assert_eq!(drawn(works, "lendo"), (true, 1));
        assert_eq!(drawn(works, "lendo"), (false, 1), "o mesmo de novo");
        assert_eq!(drawn(works, "gravando"), (true, 1));
        assert_eq!(drawn(chat, "oi"), (false, 1), "um chat do painel não está na lista");
        assert_eq!(drawn(waits, "tarde"), (false, 1), "quem espera não tem atividade");
    }

    #[tokio::test]
    async fn watch_sem_daemon_na_abertura_continua_sendo_erro() {
        let addr = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
        let client = Client::with_token(&addr, av_daemon::TEST_TOKEN);
        let mut watch = Watch { all: false, limit: 20, mode: Mode::Json, out: Vec::new(), state: State::default() };
        let err = tokio::time::timeout(Duration::from_secs(5), watch.run(&client)).await.unwrap().unwrap_err();
        assert!(err.to_string().contains("av daemon"), "{err}");
    }
}
