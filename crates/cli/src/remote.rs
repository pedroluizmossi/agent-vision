//! `av remote`: mandar tarefas a outra máquina e acompanhá-las pela cópia que fica aqui (ADR 0126). Ligar as máquinas é do `av machine`.
//! **Com a máquina fora do ar**, o pedido, a mensagem e o cancelamento ficam gravados e saem quando ela voltar; o que depende do que se está
//! vendo (diff, mesclar, descartar, publicar) falha na hora.

use std::collections::HashSet;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, bail};
use av_core::remote::{MachineCatalog, RemoteAction, RemoteDelivery, RemotePermission, RemoteSpec, RemoteTask};
use av_core::questions::AgentQuestion;
use av_core::{AgentKind, Autonomy, BusMessage, EventKind, TaskEvent, TaskStatus};
use chrono::Utc;
use clap::Subcommand;
use futures_util::StreamExt;
use uuid::Uuid;

use crate::client::Client;
use crate::{args, print_json, render};

/// Depois do fim, quanto se espera o resto da conversa chegar.
const TAIL: Duration = Duration::from_secs(5);
/// Releitura sem aviso nenhum do daemon.
const RECHECK: Duration = Duration::from_secs(15);

#[derive(Subcommand)]
pub enum RemoteCommand {
    /// Mostra o que uma máquina libera: projetos, permissões, CLIs, contas, modelos e presets. Com ela fora do ar, o último que ela disse.
    Catalog {
        /// Nome da máquina, id ou o começo dele.
        machine: String,
    },
    /// Manda uma tarefa a outra máquina. Com ela fora do ar, o pedido espera e sai sozinho quando ela voltar.
    Run {
        /// Nome da máquina, id ou o começo dele.
        machine: String,
        /// Projeto liberado nela (nome, id ou o começo dele; veja `av remote catalog`).
        project: String,
        /// Instruções para o agent.
        #[arg(required = true, num_args = 1..)]
        prompt: Vec<String>,
        /// read-only (só lê) ou full (edita e roda comandos com o acesso da conta do daemon de lá; o projeto precisa liberar).
        #[arg(short, long)]
        autonomy: Autonomy,
        /// claude, codex, omp ou agy. Padrão: o da máquina.
        #[arg(long)]
        agent: Option<AgentKind>,
        /// Preset da máquina (nome, id ou o começo dele).
        #[arg(long)]
        preset: Option<String>,
        /// Conta da CLI na máquina. Padrão: a dela.
        #[arg(long, value_name = "CONTA")]
        account: Option<String>,
        /// Modelo da CLI. Padrão: o da máquina.
        #[arg(short, long)]
        model: Option<String>,
        /// Esforço de raciocínio (low, medium, high...).
        #[arg(short, long)]
        effort: Option<String>,
        /// Roda numa worktree e branch próprias, sem tocar na pasta do projeto de lá.
        #[arg(short, long)]
        worktree: bool,
        /// O commit de partida da worktree, com o SHA inteiro. Padrão: o atual da máquina.
        #[arg(long, value_name = "SHA", requires = "worktree")]
        base: Option<String>,
        /// Nome da tarefa.
        #[arg(long)]
        title: Option<String>,
        /// Acompanha a saída até a tarefa terminar.
        #[arg(short, long)]
        follow: bool,
    },
    /// Lista as tarefas mandadas a outras máquinas, das mais novas para as mais antigas.
    Ls {
        /// Só as desta máquina (o nome dela, ou o começo do id).
        machine: Option<String>,
        /// Quantas mostrar.
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
    },
    /// Mostra uma tarefa: a entrega, o andamento, a resposta e o que espera a máquina.
    Show {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Mostra a conversa copiada, também com a máquina fora do ar.
    Logs {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Acompanha os eventos novos até a tarefa terminar, inclusive se a máquina cair e voltar.
        #[arg(short, long)]
        follow: bool,
        /// Só os últimos N eventos (de 1 a 1000); com --follow, os últimos N e depois os novos.
        #[arg(short = 'n', long, value_name = "N", value_parser = args::parse_tail)]
        tail: Option<usize>,
    },
    /// Manda uma mensagem à tarefa. Espera a máquina, se ela estiver fora do ar.
    Send {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Texto da mensagem.
        #[arg(required = true, num_args = 1..)]
        message: Vec<String>,
        /// Acompanha a saída até a tarefa terminar.
        #[arg(short, long)]
        follow: bool,
    },
    /// Responde a uma pergunta que o agent deixou. Sem resposta, mostra as que estão abertas.
    Answer {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// A letra ou o texto de uma opção, ou uma resposta escrita.
        answer: Vec<String>,
        /// O número da pergunta, se houver mais de uma aberta.
        #[arg(short, long)]
        question: Option<u32>,
    },
    /// Cancela a tarefa. A que ainda não saiu daqui nunca sai.
    Cancel {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Mostra o que a tarefa mudou na worktree. Pede a máquina ligada.
    Diff {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Só a lista de arquivos, com as linhas de cada um.
        #[arg(long)]
        stat: bool,
    },
    /// Mescla a worktree da tarefa no projeto de lá. Pede a máquina ligada.
    Merge {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Descarta a worktree da tarefa. Pede a máquina ligada.
    Discard {
        /// Id da tarefa (ou o começo dele).
        id: String,
    },
    /// Publica o pull request da tarefa, com o login que está na máquina. Pede a máquina ligada.
    Publish {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Refaz a branch do pull request com o que há agora.
        #[arg(long)]
        rebuild: bool,
    },
    /// Decide um envio que ficou sem resposta de uma máquina que já não é a mesma (estado "sem resposta").
    Resolve {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Manda de novo, como outra tarefa. Se a primeira chegou, são duas.
        #[arg(long, conflicts_with = "close", required_unless_present = "close")]
        resend: bool,
        /// Encerra sem mandar de novo.
        #[arg(long)]
        close: bool,
    },
    /// Tira da fila uma ação que a máquina recusou, ou que ainda não saiu.
    Dismiss {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Id da ação (ou o começo dele), como em `av remote show`.
        action: String,
    },
    /// Apaga a tarefa na máquina e a cópia daqui. Com a máquina fora do ar, espera por ela.
    Rm {
        /// Id da tarefa (ou o começo dele).
        id: String,
        /// Apaga só a cópia, já, sem pedir nada à máquina.
        #[arg(long)]
        force: bool,
    },
}

/// Texto que veio de outro computador, sem o que mexe no terminal.
fn plain(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// O projeto deixou de ser liberado, e a máquina não conta mais nada da tarefa.
fn withheld_text(task: &RemoteTask) -> Option<String> {
    let since = task.confirmed_at.map_or_else(|| "antes disso".into(), |at| render::relative(at, Utc::now()));
    task.withheld.then(|| format!("projeto não liberado; o que está aqui é de {since}"))
}

fn delivery_text(task: &RemoteTask) -> String {
    match task.delivery {
        RemoteDelivery::Waiting if task.online => "saindo".into(),
        RemoteDelivery::Waiting => "aguardando a máquina".into(),
        RemoteDelivery::Sent => "enviada, à espera da resposta".into(),
        RemoteDelivery::Rejected => "recusada".into(),
        RemoteDelivery::Unsure => "sem resposta".into(),
        RemoteDelivery::Cancelled => "cancelada antes de começar".into(),
        RemoteDelivery::Accepted => {
            let status = task.task.as_ref().map_or_else(|| "aceita".into(), |t| render::status_text(t.status).to_owned());
            // Fora de contato, ou com o projeto fechado, o estado é o último conhecido.
            if let Some(why) = withheld_text(task) {
                return format!("{status} ({why})");
            }
            match task.task.as_ref().is_some_and(|t| t.status.is_settled()) || task.online {
                true => status,
                false => format!("{status} (sem contato)"),
            }
        }
    }
}

fn title(task: &RemoteTask) -> String {
    let named = task.task.as_ref().and_then(|t| t.title.as_deref()).or(task.spec.title.as_deref());
    plain(named.unwrap_or_else(|| task.spec.prompt.trim().lines().next().unwrap_or_default()))
}

/// As perguntas do agent que esperam resposta. A tarefa cancelada não espera nenhuma.
fn open_questions(task: &RemoteTask) -> Vec<&AgentQuestion> {
    task.task.iter().filter(|t| t.status != TaskStatus::Cancelled).flat_map(|t| &t.questions).filter(|q| q.is_open()).collect()
}

fn list_text(tasks: &[RemoteTask]) -> String {
    if tasks.is_empty() {
        return "nenhuma tarefa em outra máquina (mande uma com `av remote run`)\n".into();
    }
    let line = |t: &RemoteTask| {
        let title: String = title(t).chars().take(60).collect();
        let place = if t.project_name.is_empty() { t.machine_name.clone() } else { format!("{}/{}", t.machine_name, t.project_name) };
        // `asking`: o turno também pode ter acabado numa pergunta escrita na resposta.
        let asks = !open_questions(t).is_empty() || t.task.as_ref().is_some_and(|t| t.asking);
        format!("{}  {}{}  {place}  {title}\n", render::short(t.id), delivery_text(t), if asks { " (pergunta aberta)" } else { "" })
    };
    tasks.iter().map(line).collect()
}

fn action_text(action: &RemoteAction) -> String {
    match action {
        RemoteAction::Message { text } => format!("mensagem: {}", plain(text)),
        RemoteAction::Answer { number, .. } => format!("resposta à pergunta #{number}"),
        RemoteAction::Permission { .. } => "resposta a um pedido do agent".into(),
        RemoteAction::Cancel => "cancelar".into(),
        RemoteAction::Merge => "mesclar".into(),
        RemoteAction::Discard => "descartar".into(),
        RemoteAction::Publish { .. } => "publicar".into(),
        RemoteAction::Delete => "apagar".into(),
    }
}

/// As mensagens que a máquina já aceitou e que esperam o turno de lá acabar: fora da conversa ainda, e fora do que está pendente aqui. Só as
/// que `seen` não tem, que entram nele.
fn queued_lines(t: &RemoteTask, seen: &mut HashSet<Uuid>) -> Vec<String> {
    let queue = t.task.iter().flat_map(|task| &task.queue).filter(|item| seen.insert(item.id));
    queue.map(|item| format!("na fila de {}: {}", plain(&t.machine_name), plain(&item.text))).collect()
}

fn show_text(t: &RemoteTask) -> String {
    let mut out = format!("{} {}\n", render::short(t.id), title(t));
    let mut row = |name: &str, text: &str| out.push_str(&format!("{name:<12}{text}\n"));
    row("máquina", &format!("{}{}", t.machine_name, if t.detached { " (removida: só para ler)" } else if t.online { "" } else { " (fora de contato)" }));
    row("projeto", if t.project_name.is_empty() { "?" } else { &t.project_name });
    row("estado", &delivery_text(t));
    if let Some(error) = &t.error {
        row("motivo", &plain(error));
    }
    if let Some(at) = t.confirmed_at {
        row("confirmado", &render::relative(at, Utc::now()));
    }
    if t.trimmed {
        row("conversa", "o começo saiu daqui pelo limite de espaço");
    }
    for p in &t.pending {
        let state = p.error.as_ref().map_or_else(|| "espera a máquina".to_owned(), |error| format!("recusada: {}", plain(error)));
        row("pendente", &format!("{} {} ({state})", render::short(p.id), action_text(&p.action)));
    }
    for line in queued_lines(t, &mut HashSet::new()) {
        out.push_str(&line);
        out.push('\n');
    }
    let mut row = |name: &str, text: &str| out.push_str(&format!("{name:<12}{text}\n"));
    if t.delivery == RemoteDelivery::Unsure {
        row("decida", &format!("`av remote resolve {0} --resend` ou `av remote resolve {0} --close`", render::short(t.id)));
    }
    if let Some(summary) = t.task.as_ref().and_then(|t| t.summary.as_deref()) {
        out.push_str(&format!("\n{}\n", summary.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect::<String>()));
    }
    let open = open_questions(t);
    if !open.is_empty() {
        let which = if open.len() > 1 { " --question <número>" } else { "" };
        out.push_str(&format!("\nperguntas abertas:\n{}", render::questions_text(&open)));
        out.push_str(&format!("responda com `av remote answer {}{which} <resposta>`\n", render::short(t.id)));
    }
    out
}

fn permission_text(permission: RemotePermission) -> &'static str {
    match permission {
        RemotePermission::Talk => "conversar",
        RemotePermission::Review => "ver o diff",
        RemotePermission::Worktree => "mesclar e descartar",
        RemotePermission::Publish => "publicar",
        RemotePermission::Code => "trocar commits",
    }
}

fn catalog_text(c: &MachineCatalog) -> String {
    let mut out = String::new();
    if !c.online {
        out.push_str(&format!("fora de contato; isto é de {}\n", render::relative(c.fetched_at, Utc::now())));
    }
    if c.catalog.projects.is_empty() {
        out.push_str("nenhum projeto liberado (na máquina, libere um com `av machine share`)\n");
    }
    for p in &c.catalog.projects {
        let mut allows: Vec<&str> = p.permissions.iter().map(|p| permission_text(*p)).collect();
        allows.push(if p.full { "full" } else { "só leitura" });
        out.push_str(&format!("projeto  {} {}  {}\n", render::short(p.id), plain(&p.name), allows.join(", ")));
    }
    for a in &c.catalog.agents {
        let models: Vec<&str> = a.models.iter().map(|m| m.id.as_str()).collect();
        let accounts: Vec<&str> = a.accounts.iter().map(|a| a.id.as_str()).collect();
        let accounts = if accounts.is_empty() { String::new() } else { format!("  contas: {}", accounts.join(", ")) };
        out.push_str(&format!("cli      {}  modelos: {}{accounts}\n", a.label, if models.is_empty() { "?".into() } else { models.join(", ") }));
    }
    for p in &c.catalog.presets {
        out.push_str(&format!("preset   {} {} ({})\n", render::short(p.id), plain(&p.name), p.agent.label()));
    }
    out
}

async fn find(client: &Client, query: &str) -> anyhow::Result<RemoteTask> {
    if let Ok(id) = query.parse() {
        return client.remote_task(id).await;
    }
    let query = query.trim().to_lowercase();
    let mut found: Vec<RemoteTask> = client.remote_tasks().await?.into_iter().filter(|t| !query.is_empty() && args::id_prefix(t.id, &query)).collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => bail!("nenhuma tarefa de outra máquina começa com `{query}` (veja `av remote ls`)"),
        _ => bail!("`{query}` casa com mais de uma tarefa; use mais letras do id"),
    }
}

/// Acabou, e nada daqui ainda vai mexer nela. `None`: continua.
fn finished(task: &RemoteTask) -> Option<ExitCode> {
    match task.delivery {
        RemoteDelivery::Waiting | RemoteDelivery::Sent => None,
        RemoteDelivery::Accepted => {
            let status = task.task.as_ref().map(|t| t.status).filter(|status| status.is_settled());
            // Uma ação na fila abre outro turno, ou apaga a tarefa.
            status.filter(|_| task.detached || task.pending.iter().all(|p| p.error.is_some())).map(|s| if s.succeeded() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
        }
        RemoteDelivery::Rejected | RemoteDelivery::Unsure | RemoteDelivery::Cancelled => Some(ExitCode::FAILURE),
    }
}

/// O que já foi mostrado.
struct Follow<F> {
    last_seq: u64,
    /// O último estado que apareceu na conversa.
    status: Option<TaskStatus>,
    on_event: F,
}

impl<F: FnMut(&TaskEvent)> Follow<F> {
    fn emit(&mut self, event: &TaskEvent) {
        if event.seq > self.last_seq {
            self.last_seq = event.seq;
            if let EventKind::Status { status, .. } = event.kind {
                self.status = Some(status);
            }
            (self.on_event)(event);
        }
    }

    async fn read(&mut self, client: &Client, id: Uuid) -> anyhow::Result<()> {
        for event in client.remote_events(id, self.last_seq).await? {
            self.emit(&event);
        }
        Ok(())
    }
}

async fn follow(client: &Client, id: Uuid, tail: Option<usize>, on_event: impl FnMut(&TaskEvent)) -> anyhow::Result<ExitCode> {
    // Antes da leitura, para o que mudar no intervalo chegar por aqui.
    let mut bus = Box::pin(client.subscribe().await?);
    let mut log = Follow { last_seq: 0, status: None, on_event };
    for event in args::last(client.remote_events(id, 0).await?, tail.unwrap_or(usize::MAX)) {
        log.emit(&event);
    }
    let mut told = String::new();
    let mut queued = HashSet::new();
    let mut ended: Option<tokio::time::Instant> = None;
    let mut task = client.remote_task(id).await?;
    loop {
        let now = match task.delivery {
            RemoteDelivery::Accepted if (task.online && !task.withheld) || finished(&task).is_some() => String::new(),
            _ => delivery_text(&task),
        };
        // "Há tantos minutos" muda sozinho, e não é novidade.
        let key = if task.withheld { "projeto fechado".to_owned() } else { now.clone() };
        if key != told {
            if !now.is_empty() {
                eprintln!("{}: {now}", task.machine_name);
            }
            told = key;
        }
        queued_lines(&task, &mut queued).iter().for_each(|line| eprintln!("{line}"));
        if let Some(code) = finished(&task) {
            log.read(client, id).await?;
            let whole = log.status == task.task.as_ref().map(|t| t.status);
            let since = *ended.get_or_insert_with(tokio::time::Instant::now);
            if whole || task.delivery != RemoteDelivery::Accepted || !task.online || since.elapsed() >= TAIL {
                if let Some(error) = &task.error {
                    eprintln!("{}", plain(error));
                }
                return Ok(code);
            }
        } else {
            ended = None;
        }
        let wait = if ended.is_some() { Duration::from_millis(500) } else { RECHECK };
        loop {
            match tokio::time::timeout(wait, bus.next()).await {
                Ok(Some(Ok(Some(BusMessage::RemoteTaskEvents { id: from, events })))) if from == id => {
                    if events.first().is_some_and(|event| event.seq <= log.last_seq + 1) {
                        events.iter().for_each(|event| log.emit(event));
                        continue;
                    }
                }
                Ok(Some(Ok(Some(BusMessage::RemoteTaskUpdated(changed))))) if changed.id == id => {
                    task = *changed;
                    break;
                }
                Ok(Some(Ok(Some(BusMessage::RemoteTaskDeleted(gone))))) if gone == id => bail!("a tarefa foi apagada"),
                Ok(Some(Ok(Some(BusMessage::MachinesChanged) | None))) | Err(_) => {}
                Ok(Some(Ok(Some(_)))) => continue,
                Ok(Some(Err(_)) | None) => bail!("a conexão com o daemon caiu; acompanhe de novo com `av remote logs {} -f`", render::short(id)),
            }
            log.read(client, id).await?;
            task = client.remote_task(id).await?;
            break;
        }
    }
}

fn print_event(json: bool) -> impl FnMut(&TaskEvent) {
    move |event| match (json, serde_json::to_string(event)) {
        (false, _) => render::event(event),
        (true, Ok(line)) => println!("{line}"),
        (true, Err(e)) => eprintln!("erro: {e}"),
    }
}

/// O que dizer depois de uma ação.
fn told(task: &RemoteTask, json: bool, done: &str) -> anyhow::Result<()> {
    if json {
        return print_json(task);
    }
    match task.pending.is_empty() || task.online {
        true => println!("{done}"),
        false => println!("{} está fora de contato; isto sai quando ela voltar", task.machine_name),
    }
    Ok(())
}

pub async fn run(client: &Client, command: RemoteCommand, json: bool) -> anyhow::Result<ExitCode> {
    client.ensure_daemon().await?;
    match command {
        RemoteCommand::Catalog { machine } => {
            let catalog = client.machine_catalog(crate::machine::find(client, &machine).await?.0).await?;
            if json {
                print_json(&catalog)?;
            } else {
                print!("{}", catalog_text(&catalog));
            }
        }
        RemoteCommand::Run { machine, project, prompt, autonomy, agent, preset, account, model, effort, worktree, base, title, follow: wait } => {
            let (machine, name) = crate::machine::find(client, &machine).await?;
            let catalog = client.machine_catalog(machine).await?.catalog;
            let list = format!("av remote catalog {name}");
            let project_id = args::find_named(&catalog.projects, &project, |p| (p.name.as_str(), p.id), "projeto liberado", &list)?.id;
            let preset_id = preset
                .map(|preset| args::find_named(&catalog.presets, &preset, |p| (p.name.as_str(), p.id), "preset", &list).map(|p| p.id))
                .transpose()?;
            let spec = RemoteSpec {
                project_id,
                prompt: prompt.join(" "),
                title,
                agent,
                account,
                model,
                effort,
                preset_id,
                autonomy,
                isolated: worktree,
                base_sha: base,
            };
            let task = client.remote_submit(machine, &spec).await?;
            if wait {
                if !json {
                    eprintln!("{}", render::short(task.id));
                }
                return follow(client, task.id, None, print_event(json)).await;
            }
            if json {
                print_json(&task)?;
            } else {
                print!("{}", list_text(std::slice::from_ref(&task)));
            }
        }
        RemoteCommand::Ls { machine, limit } => {
            let mut tasks = client.remote_tasks().await?;
            if let Some(query) = machine.map(|query| query.trim().to_lowercase()) {
                // Pelas tarefas, e não pelas máquinas: as de uma já removida continuam aqui.
                tasks.retain(|t| t.machine_name.to_lowercase() == query || args::id_prefix(t.machine_id, &query));
            }
            tasks.truncate(limit);
            if json {
                print_json(&tasks)?;
            } else {
                print!("{}", list_text(&tasks));
            }
        }
        RemoteCommand::Show { id } => {
            let task = find(client, &id).await?;
            if json {
                print_json(&task)?;
            } else {
                print!("{}", show_text(&task));
            }
        }
        RemoteCommand::Logs { id, follow: wait, tail } => {
            let task = find(client, &id).await?;
            if wait {
                return follow(client, task.id, tail, print_event(json)).await;
            }
            let events = args::last(client.remote_events(task.id, 0).await?, tail.unwrap_or(usize::MAX));
            if json {
                print_json(&events)?;
            } else {
                events.iter().for_each(render::event);
                // Lida de novo: a que esperava pode ter entrado na conversa que acabou de sair.
                queued_lines(&client.remote_task(task.id).await?, &mut HashSet::new()).iter().for_each(|line| eprintln!("{line}"));
            }
        }
        RemoteCommand::Send { id, message, follow: wait } => {
            let before = find(client, &id).await?;
            let task = client.remote_act(before.id, &RemoteAction::Message { text: message.join(" ") }).await?;
            if wait {
                return follow(client, task.id, Some(0), print_event(json)).await;
            }
            told(&task, json, "mensagem gravada; a máquina a recebe em seguida")?;
        }
        RemoteCommand::Answer { id, answer, question } => {
            let task = find(client, &id).await?;
            let open: Vec<_> = task.task.iter().flat_map(|t| &t.questions).filter(|q| q.is_open()).collect();
            let said = answer.join(" ");
            if said.trim().is_empty() {
                if json {
                    print_json(&open)?;
                } else {
                    render::questions(&open);
                }
                return Ok(ExitCode::SUCCESS);
            }
            let asked = match (question, open.as_slice()) {
                (Some(number), open) => open.iter().find(|q| q.number == number).with_context(|| format!("a pergunta #{number} não está aberta"))?,
                (None, [one]) => one,
                (None, []) => bail!("a tarefa não tem pergunta aberta; se ela terminou com uma, responda com `av remote send`"),
                (None, _) => bail!("há mais de uma pergunta aberta: diga qual com --question (veja `av remote answer {id}`)"),
            };
            let given = asked.answer_from(&said);
            let action = RemoteAction::Answer { number: asked.number, option: given.option, text: given.text };
            told(&client.remote_act(task.id, &action).await?, json, "resposta gravada; a máquina a recebe em seguida")?;
        }
        RemoteCommand::Cancel { id } => {
            let task = client.remote_act(find(client, &id).await?.id, &RemoteAction::Cancel).await?;
            told(&task, json, if task.delivery == RemoteDelivery::Cancelled { "cancelada antes de sair" } else { "cancelamento pedido" })?;
        }
        RemoteCommand::Diff { id, stat } => {
            let review = client.remote_review(find(client, &id).await?.id).await?;
            if json {
                print_json(&review)?;
            } else if stat {
                print!("{}", render::diff_stat(&review.review, render::color()));
            } else {
                print!("{}", render::diff_text(&review.review, render::color()));
            }
            if review.truncated {
                eprintln!("aviso: o diff é grande, e uma parte ficou de fora");
            }
        }
        RemoteCommand::Merge { id } => {
            let task = client.remote_act(find(client, &id).await?.id, &RemoteAction::Merge).await?;
            told(&task, json, "worktree mesclada na máquina")?;
        }
        RemoteCommand::Discard { id } => {
            let task = client.remote_act(find(client, &id).await?.id, &RemoteAction::Discard).await?;
            told(&task, json, "worktree descartada na máquina")?;
        }
        RemoteCommand::Publish { id, rebuild } => {
            let task = client.remote_act(find(client, &id).await?.id, &RemoteAction::Publish { rebuild, title: None, body: None }).await?;
            let url = task.task.as_ref().and_then(|t| t.pull.as_ref()).map(|pull| plain(&pull.url));
            told(&task, json, &url.map_or_else(|| "publicada".to_owned(), |url| format!("publicada: {url}")))?;
        }
        RemoteCommand::Resolve { id, resend, close: _ } => {
            let task = client.remote_resolve(find(client, &id).await?.id, resend).await?;
            if json {
                print_json(&task)?;
            } else {
                print!("{}", list_text(std::slice::from_ref(&task)));
            }
        }
        RemoteCommand::Dismiss { id, action } => {
            let task = find(client, &id).await?;
            let prefix = action.trim().to_lowercase();
            let found: Vec<Uuid> = task.pending.iter().map(|p| p.id).filter(|id| !prefix.is_empty() && args::id_prefix(*id, &prefix)).collect();
            let [action] = found[..] else { bail!("nenhuma ação pendente, ou mais de uma, começa com `{action}` (veja `av remote show {id}`)") };
            let task = client.remote_dismiss(task.id, action).await?;
            if json {
                print_json(&task)?;
            } else {
                println!("ação dispensada");
            }
        }
        RemoteCommand::Rm { id, force } => {
            let task = find(client, &id).await?;
            client.remote_delete(task.id, force).await?;
            // Com a máquina fora do ar, a cópia fica até ela confirmar.
            let left = client.remote_tasks().await?.iter().any(|t| t.id == task.id);
            if json {
                print_json(&serde_json::json!({ "id": task.id, "deleted": !left }))?;
            } else if left {
                println!("{} ainda não confirmou; a tarefa sai daqui quando ela apagar", task.machine_name);
            } else {
                println!("tarefa {} apagada", render::short(task.id));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::extract::{Query, WebSocketUpgrade, ws};
    use axum::routing::{delete, get, post};
    use axum::{Json, Router};
    use serde_json::{Value, json};

    use super::*;
    use crate::client::tests::{event_fixture, mock_client, task_fixture};

    fn remote(id: Uuid, delivery: &str, status: Option<&str>) -> Value {
        json!({
            "id": id, "machine_id": Uuid::nil(), "machine_name": "servidor", "project_name": "site",
            "spec": { "project_id": Uuid::nil(), "prompt": "conserte\u{1b}[31m o menu\ncom calma", "autonomy": "read_only" },
            "delivery": delivery, "task": status.map(|status| task_fixture(id, status)), "permissions": [], "pending": [], "last_seq": 0,
            "created_at": "2026-12-01T10:00:00Z", "online": true,
        })
    }

    fn parsed(value: Value) -> RemoteTask {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_lista_diz_onde_a_entrega_esta_e_nao_repete_controle_do_terminal() {
        let id = Uuid::new_v4();
        let text = list_text(&[parsed(remote(id, "waiting", None)), parsed(remote(id, "accepted", Some("running")))]);
        assert!(text.contains("saindo  servidor/site  conserte [31m o menu\n") && !text.contains('\u{1b}'), "{text:?}");
        let mut off = remote(id, "accepted", Some("running"));
        off["online"] = json!(false);
        assert!(delivery_text(&parsed(off.clone())).contains("sem contato"));
        off["delivery"] = json!("waiting");
        assert_eq!(delivery_text(&parsed(off.clone())), "aguardando a máquina");
        off["delivery"] = json!("unsure");
        off["error"] = json!("o motivo");
        off["pending"] = json!([{ "id": id, "action": { "type": "message", "text": "oi" }, "created_at": "2026-12-01T10:00:00Z", "error": "não pode" }]);
        let text = show_text(&parsed(off));
        assert!(["o motivo", "mensagem: oi (recusada: não pode)", "--resend"].iter().all(|part| text.contains(part)), "{text}");
        assert!(list_text(&[]).contains("av remote run"));

        let mut closed = remote(id, "accepted", Some("running"));
        closed["withheld"] = json!(true);
        closed["confirmed_at"] = json!(Utc::now() - chrono::Duration::hours(2));
        let closed = parsed(closed);
        for text in [show_text(&closed), list_text(std::slice::from_ref(&closed))] {
            assert!(text.contains("projeto não liberado; o que está aqui é de há 2"), "{text}");
        }
    }

    #[test]
    fn a_pergunta_aberta_aparece_na_lista_e_com_as_opcoes_na_tarefa() {
        let id = Uuid::new_v4();
        let question = |number: u32, state: &str| json!({ "number": number, "text": format!("Qual {number}?"), "options": ["8080", "9090"], "recommended": "B", "state": state, "created_at": "2026-12-01T10:00:00Z" });
        let mut task = remote(id, "accepted", Some("completed"));
        task["task"]["questions"] = json!([question(1, "answered"), question(2, "open")]);
        let texts = |task: &Value| (list_text(&[parsed(task.clone())]), show_text(&parsed(task.clone())));
        let (list, show) = texts(&task);
        assert!(list.contains("concluída (pergunta aberta)  servidor/site"), "{list}");
        assert!(show.contains(" Qual 2?\n   A) 8080\n   B) 9090 (recomendada)\n") && !show.contains("Qual 1?"), "{show}");
        assert!(show.contains(&format!("`av remote answer {} <resposta>`", render::short(id))), "{show}");
        task["task"]["questions"] = json!([question(1, "open"), question(2, "open")]);
        assert!(texts(&task).1.contains("--question <número>"), "com mais de uma, o comando pede o número");

        for (status, state) in [("completed", "answered"), ("cancelled", "open")] {
            let mut closed = remote(id, "accepted", Some(status));
            closed["task"]["questions"] = json!([question(1, state)]);
            let (list, show) = texts(&closed);
            assert!(!list.contains("pergunta aberta") && !show.contains("perguntas abertas"), "{list}{show}");
        }
        // A pergunta escrita no fim da resposta já aparece em `show`, com ela.
        let mut asking = remote(id, "accepted", Some("completed"));
        asking["task"]["asking"] = json!(true);
        assert!(texts(&asking).0.contains("(pergunta aberta)"));
    }

    #[test]
    fn a_mensagem_na_fila_da_maquina_aparece_uma_vez() {
        let id = Uuid::new_v4();
        let mut task = remote(id, "accepted", Some("running"));
        let item = |n: u128, text: &str| json!({ "id": Uuid::from_u128(n), "text": text, "created_at": "2026-12-01T10:00:00Z" });
        task["task"]["queue"] = json!([item(1, "depois\nrevise"), item(2, "e publique")]);
        let text = show_text(&parsed(task.clone()));
        assert!(text.contains("\nna fila de servidor: depois revise\nna fila de servidor: e publique\n"), "{text}");

        let mut seen = HashSet::new();
        assert_eq!(queued_lines(&parsed(task.clone()), &mut seen).len(), 2);
        task["task"]["queue"] = json!([item(2, "e publique"), item(3, "mais uma")]);
        assert_eq!(queued_lines(&parsed(task.clone()), &mut seen), ["na fila de servidor: mais uma"], "ao acompanhar, só a nova");
        assert!(!show_text(&parsed(remote(id, "accepted", None))).contains("na fila"));
    }

    #[test]
    fn o_acompanhamento_acaba_com_o_trabalho_e_nao_com_a_queda() {
        let id = Uuid::new_v4();
        let mut task = remote(id, "accepted", Some("completed"));
        assert!(finished(&parsed(task.clone())).is_some());
        task["pending"] = json!([{ "id": id, "action": { "type": "message", "text": "oi" }, "created_at": "2026-12-01T10:00:00Z" }]);
        assert!(finished(&parsed(task)).is_none(), "a mensagem na fila abre outro turno");
        let mut off = remote(id, "accepted", Some("running"));
        off["online"] = json!(false);
        assert!(finished(&parsed(off)).is_none());
        assert!(finished(&parsed(remote(id, "waiting", None))).is_none() && finished(&parsed(remote(id, "rejected", None))).is_some());
    }

    #[tokio::test]
    async fn logs_acompanha_sem_repetir_e_busca_a_lacuna() {
        let id = Uuid::new_v4();
        let said = move |seq: u64| event_fixture(id, seq, EventKind::Message { text: format!("linha {seq}") });
        let end = event_fixture(id, 5, EventKind::Status { status: TaskStatus::Completed, cancelled_by: None });
        let done = Arc::new(Mutex::new(false));
        let (flag, last) = (done.clone(), end.clone());
        let app = Router::new()
            .route("/api/remote-tasks/{id}", get(move || async move { Json(remote(id, "accepted", Some(if *done.lock().unwrap() { "completed" } else { "running" }))) }))
            .route(
                "/api/remote-tasks/{id}/events",
                get({
                    let flag = flag.clone();
                    move |Query(query): Query<std::collections::HashMap<String, u64>>| async move {
                        let all = if *flag.lock().unwrap() { vec![said(1), said(2), said(3), said(4), last.clone()] } else { vec![said(1)] };
                        Json(all.into_iter().filter(|e| e.seq > query["after"]).collect::<Vec<_>>())
                    }
                }),
            )
            .route(
                "/api/ws",
                get(move |upgrade: WebSocketUpgrade| async move {
                    upgrade.protocols(["av.v1"]).on_upgrade(move |mut socket: ws::WebSocket| async move {
                        let mut send = async |message: BusMessage| socket.send(ws::Message::Text(serde_json::to_string(&message).unwrap().into())).await.unwrap();
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        send(BusMessage::RemoteTaskEvents { id, events: vec![said(1), said(2)] }).await;
                        *flag.lock().unwrap() = true;
                        // O 3 se perdeu.
                        send(BusMessage::RemoteTaskEvents { id, events: vec![said(4)] }).await;
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    })
                }),
            );
        let (client, server) = mock_client(app).await;
        let mut seen = Vec::new();
        let code = tokio::time::timeout(Duration::from_secs(10), follow(&client, id, None, |event| seen.push(event.seq))).await.unwrap().unwrap();
        assert_eq!((seen, format!("{code:?}")), (vec![1, 2, 3, 4, 5], format!("{:?}", ExitCode::SUCCESS)));
        server.abort();
    }

    #[tokio::test]
    async fn o_envio_acha_a_maquina_e_o_projeto_pelo_nome() {
        let (machine, project) = (Uuid::new_v4(), Uuid::new_v4());
        let sent = Arc::new(Mutex::new(Value::Null));
        let got = sent.clone();
        let app = Router::new()
            // Sem isto a CLI abriria um daemon de verdade.
            .route("/api/health", get(|| async { Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })) }))
            .route(
                "/api/machines",
                get(move || async move {
                    Json(json!({
                        "identity": null, "name": "casa", "central": null,
                        "listener": { "configured": null, "addr": null, "fingerprint": null, "error": null, "warning": null },
                        "machines": [{ "id": machine, "generation": machine, "name": "Servidor", "os": "linux", "version": "1", "created_at": "2026-12-01T10:00:00Z",
                            "last_seen_at": null, "connected": false, "connected_since": null }],
                    }))
                }),
            )
            .route(
                "/api/machines/{id}/catalog",
                get(move || async move {
                    let shared = json!({ "id": project, "name": "site", "git": true, "permissions": ["talk"], "full": false });
                    Json(json!({ "machine_id": machine, "catalog": { "projects": [shared], "agents": [], "presets": [] }, "fetched_at": "2026-12-01T10:00:00Z", "online": false }))
                }),
            )
            .route(
                "/api/remote-tasks",
                post(move |Json(body): Json<Value>| async move {
                    let id = serde_json::from_value(body["id"].clone()).unwrap();
                    *got.lock().unwrap() = body;
                    Json(remote(id, "waiting", None))
                })
                .get(move || async move { Json(json!([remote(machine, "waiting", None)])) }),
            )
            .route("/api/remote-tasks/{id}", delete(|| async { axum::http::StatusCode::NO_CONTENT }));
        let (client, server) = mock_client(app).await;
        let command = |project: &str| RemoteCommand::Run {
            machine: "servidor".into(),
            project: project.into(),
            prompt: vec!["conserte".into(), "o menu".into()],
            autonomy: Autonomy::ReadOnly,
            agent: None,
            preset: None,
            account: None,
            model: None,
            effort: None,
            worktree: true,
            base: None,
            title: None,
            follow: false,
        };
        let _ = run(&client, command("SITE"), true).await.unwrap();
        let body = sent.lock().unwrap().clone();
        assert_eq!((&body["machine_id"], &body["spec"]["project_id"]), (&json!(machine), &json!(project)));
        assert_eq!((body["spec"]["prompt"].as_str(), body["spec"]["isolated"].as_bool()), (Some("conserte o menu"), Some(true)));
        let error = run(&client, command("outro"), true).await.unwrap_err().to_string();
        assert!(error.contains("av remote catalog Servidor"), "{error}");
        let _ = run(&client, RemoteCommand::Rm { id: machine.simple().to_string()[..8].into(), force: false }, false).await.unwrap();
        server.abort();
    }
}
