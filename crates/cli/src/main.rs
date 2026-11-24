//! `av`: CLI do agent-vision. Fala com o daemon pela API; `av daemon` sobe o próprio daemon.

mod client;
mod render;

use std::process::ExitCode;

use anyhow::Context;
use av_core::{AgentKind, Autonomy, TaskSpec, TaskStatus};
use clap::{Parser, Subcommand};

use crate::client::Client;

#[derive(Parser)]
#[command(name = "av", version, about = "Orquestrador de agents de IA (Claude Code, Codex)")]
struct Cli {
    /// Endereço do daemon.
    #[arg(long, global = true, env = "AV_ADDR", default_value = av_daemon::DEFAULT_ADDR)]
    addr: String,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Sobe o daemon em primeiro plano.
    Daemon,
    /// Lista as CLIs de agents suportadas e se estão instaladas.
    Agents,
    /// Delega uma tarefa a um agent.
    Run {
        /// claude, codex, omp ou o nome de um preset (veja `av presets`).
        agent: String,
        /// Instruções para o agent.
        #[arg(required = true, num_args = 1..)]
        prompt: Vec<String>,
        /// Diretório de trabalho.
        #[arg(short = 'C', long, default_value = ".")]
        cwd: String,
        /// Função atribuída ao agent (ex.: revisor, implementador).
        #[arg(short, long)]
        role: Option<String>,
        #[arg(short, long)]
        model: Option<String>,
        /// Esforço de raciocínio (low, medium, high...; veja `av models`).
        #[arg(short, long)]
        effort: Option<String>,
        /// read-only, edit ou full. Padrão: a do preset, ou edit.
        #[arg(short, long)]
        autonomy: Option<Autonomy>,
        /// Roda numa worktree e branch próprias (`av/<id>`), sem tocar na pasta do projeto.
        #[arg(short, long)]
        worktree: bool,
        /// Acompanha a saída até a tarefa terminar.
        #[arg(short, long)]
        follow: bool,
    },
    /// Lista os presets (agents pré-configurados) que dá para usar em `av run`.
    Presets,
    /// Lista tarefas.
    Ps {
        /// Inclui tarefas finalizadas.
        #[arg(short, long)]
        all: bool,
        #[arg(short = 'n', long, default_value_t = 30)]
        limit: usize,
    },
    /// Lista os modelos que a CLI de um agent aceita em `--model`.
    Models {
        /// claude, codex ou omp.
        agent: AgentKind,
        /// Consulta a CLI de novo em vez de usar o catálogo guardado pelo daemon.
        #[arg(short, long)]
        refresh: bool,
    },
    /// Mostra detalhes de uma tarefa.
    Show { id: String },
    /// Mostra os eventos de uma tarefa.
    Logs {
        id: String,
        #[arg(short, long)]
        follow: bool,
    },
    /// Cancela uma tarefa em execução.
    Kill { id: String },
    /// Apaga uma tarefa parada e todo o histórico dela.
    Rm { id: String },
    /// Continua a conversa de uma tarefa parada (retoma a sessão do agent).
    Send {
        id: String,
        #[arg(required = true, num_args = 1..)]
        message: Vec<String>,
        #[arg(short, long)]
        follow: bool,
    },
    /// Reenvia uma tarefa com a mesma especificação.
    Retry {
        id: String,
        #[arg(short, long)]
        follow: bool,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(code) => code,
        Err(e) => {
            eprintln!("erro: {e:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    let client = Client::new(&cli.addr);
    match cli.command {
        Command::Daemon => {
            tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env()
                        .unwrap_or_else(|_| "info".into()),
                )
                .init();
            let mut config = av_daemon::Config::from_env()?;
            config.addr = cli.addr.parse().context("endereço inválido")?;
            av_daemon::serve(config, async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await?;
        }
        Command::Agents => {
            for a in client.agents().await? {
                render::agent(&a);
            }
        }
        Command::Run {
            agent,
            prompt,
            cwd,
            role,
            model,
            effort,
            autonomy,
            worktree,
            follow,
        } => {
            client.ensure_daemon().await?;
            let cwd = std::path::absolute(&cwd)?.display().to_string();
            // Um agent pelo nome, ou um preset; as opções da linha de comando ganham do preset.
            let preset = match agent.parse::<AgentKind>() {
                Ok(_) => None,
                Err(_) => Some(
                    client
                        .presets()
                        .await?
                        .into_iter()
                        .find(|p| p.name.eq_ignore_ascii_case(&agent))
                        .with_context(|| format!("`{agent}` não é um agent (claude, codex, omp) nem um preset"))?,
                ),
            };
            let task = client
                .submit(&TaskSpec {
                    agent: match &preset {
                        Some(p) => p.agent,
                        None => agent.parse().map_err(anyhow::Error::msg)?,
                    },
                    prompt: prompt.join(" "),
                    cwd,
                    role,
                    model: model.or_else(|| preset.as_ref().and_then(|p| p.model.clone())),
                    effort: effort.or_else(|| preset.as_ref().and_then(|p| p.effort.clone())),
                    autonomy: autonomy.or(preset.as_ref().map(|p| p.autonomy)).unwrap_or_default(),
                    isolated: worktree || preset.as_ref().is_some_and(|p| p.isolated),
                    source: None,
                    preset_id: preset.as_ref().map(|p| p.id),
                    instructions: None,
                    delegates_to: None,
                    max_cost_usd: None,
                })
                .await?;
            render::created(&task);
            if follow {
                return follow_task(&client, task.id).await;
            }
        }
        Command::Presets => {
            for preset in client.presets().await? {
                render::preset(&preset);
            }
        }
        Command::Ps { all, limit } => {
            let tasks: Vec<_> = client
                .tasks(if all { limit } else { 1000 })
                .await?
                .into_iter()
                .filter(|t| all || !t.status.is_terminal())
                .take(limit)
                .collect();
            render::task_table(&tasks, all);
        }
        Command::Models { agent, refresh } => {
            for model in client.models(agent, false, refresh).await? {
                render::model(&model);
            }
        }
        Command::Show { id } => {
            let id = client.resolve(&id).await?;
            let task = client.task(id).await?;
            // Só o catálogo em cache: abrir a CLI para achar um nome deixaria o `show` lento.
            let name = match &task.spec.model {
                Some(model) => client
                    .models(task.spec.agent, true, false)
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .find(|m| &m.id == model)
                    .map(|m| m.name),
                None => None,
            };
            render::task_detail(&task, name.as_deref());
        }
        Command::Logs { id, follow } => {
            let id = client.resolve(&id).await?;
            if follow {
                return follow_task(&client, id).await;
            }
            for ev in client.events(id, None).await? {
                render::event(&ev);
            }
        }
        Command::Kill { id } => {
            let id = client.resolve(&id).await?;
            client.cancel(id).await?;
            println!("cancelamento solicitado para {}", render::short(id));
        }
        Command::Rm { id } => {
            let id = client.resolve(&id).await?;
            client.delete(id).await?;
            println!("tarefa {} apagada", render::short(id));
        }
        Command::Send {
            id,
            message,
            follow,
        } => {
            let id = client.resolve(&id).await?;
            let task = client.send_message(id, &message.join(" ")).await?;
            println!("mensagem enviada ({}º turno)", task.turns);
            if follow {
                return follow_task(&client, id).await;
            }
        }
        Command::Retry { id, follow } => {
            let id = client.resolve(&id).await?;
            let task = client.retry(id).await?;
            render::created(&task);
            if follow {
                return follow_task(&client, task.id).await;
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Imprime o histórico e segue ao vivo até o status final. Sai com erro se a tarefa falhar.
async fn follow_task(client: &Client, id: uuid::Uuid) -> anyhow::Result<ExitCode> {
    let status = client.follow(id, render::event).await?;
    Ok(match status {
        TaskStatus::Completed => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    })
}
