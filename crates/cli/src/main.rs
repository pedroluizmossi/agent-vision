//! `av`: CLI do agent-vision. Fala com o daemon pela API; `av daemon` sobe o próprio daemon.

mod client;
mod render;
mod watch;

use std::process::ExitCode;

use anyhow::{Context, bail};
use av_core::{AgentKind, Autonomy, Project, TaskSpec, TaskStatus, TaskTemplate};
use clap::{Parser, Subcommand};

use crate::client::Client;

#[derive(Parser)]
#[command(name = "av", version, about = "Orquestrador de agents de IA (Claude Code, Codex)")]
struct Cli {
    /// Endereço do daemon.
    #[arg(long, global = true, env = "AV_ADDR", default_value = av_daemon::DEFAULT_ADDR)]
    addr: String,

    /// Saída em JSON para scripts (ps, show, tree, diff, logs, merge, discard, watch, usage, templates).
    #[arg(long, global = true)]
    json: bool,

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
    /// Acompanha ao vivo as tarefas ativas (ou as recentes com -a). Sai com Ctrl+C.
    ///
    /// Num terminal, redesenha uma tabela; com a saída redirecionada, imprime uma linha por
    /// mudança de status; com --json, uma tarefa em JSON por linha a cada atualização.
    Watch {
        /// Inclui as tarefas finalizadas (as mais recentes).
        #[arg(short, long)]
        all: bool,
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
    },
    /// Custo, tarefas, falhas e tempo dos últimos dias, agrupados por projeto, agent ou modelo.
    Usage {
        /// Quantos dias, contando hoje.
        #[arg(short, long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..=366))]
        days: u32,
        #[arg(long, value_enum, default_value_t = render::UsageBy::Project)]
        by: render::UsageBy,
    },
    /// Lista os modelos de tarefa salvos (criados no app) ou roda um deles.
    Templates {
        #[command(subcommand)]
        action: Option<TemplatesAction>,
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
    /// Exporta a conversa de uma tarefa em Markdown.
    Export {
        id: String,
        /// Grava num arquivo em vez de imprimir.
        #[arg(short, long)]
        output: Option<std::path::PathBuf>,
        /// Deixa de fora as chamadas de ferramenta e as saídas.
        #[arg(long)]
        no_tools: bool,
        /// Inclui o raciocínio que a CLI expõe.
        #[arg(long)]
        thinking: bool,
    },
    /// Apaga as tarefas encerradas há mais de N dias, com subtarefas, eventos e worktrees.
    Prune {
        /// Idade mínima, em dias, contada do fim da tarefa.
        #[arg(short, long, default_value_t = 30)]
        days: u32,
        /// Inclui as tarefas que ainda aguardam revisão (a worktree é descartada).
        #[arg(long)]
        include_review: bool,
        /// Só conta o que seria apagado.
        #[arg(short = 'n', long)]
        dry_run: bool,
    },
    /// Busca texto nos prompts, resultados e conversas das tarefas.
    Search {
        #[arg(required = true, num_args = 1..)]
        query: Vec<String>,
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: usize,
    },
    /// Mostra a árvore de delegação de uma tarefa (quem delegou o quê), com o custo total.
    Tree { id: String },
    /// Mostra o diff da worktree de uma tarefa isolada contra o commit de onde ela partiu.
    Diff {
        id: String,
        /// Só o resumo por arquivo.
        #[arg(long)]
        stat: bool,
    },
    /// Mescla o trabalho da worktree da tarefa na branch atual do projeto e remove a worktree.
    Merge { id: String },
    /// Joga fora a worktree e a branch de uma tarefa isolada.
    Discard { id: String },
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

#[derive(Subcommand)]
enum TemplatesAction {
    /// Roda um modelo de tarefa como tarefa nova.
    Run {
        /// Nome do modelo ou prefixo do id.
        template: String,
        /// Roda no projeto que contém esta pasta.
        #[arg(short = 'C', long, conflicts_with = "project")]
        cwd: Option<String>,
        /// Roda neste projeto (nome ou prefixo do id). Padrão: o do modelo, ou o da pasta atual.
        #[arg(short, long)]
        project: Option<String>,
        /// Acompanha a saída até a tarefa terminar.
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
                    after: None,
                    start_at: None,
                    repeat_daily: false,
                    auto_retry: 0,
                })
                .await?;
            render::created(&task);
            if follow {
                return follow_task(&client, task.id).await;
            }
        }
        Command::Export { id, output, no_tools, thinking } => {
            let id = client.resolve(&id).await?;
            let markdown = client.export(id, !no_tools, thinking).await?;
            match output {
                Some(path) => {
                    std::fs::write(&path, markdown).with_context(|| format!("não deu para gravar {}", path.display()))?;
                    eprintln!("conversa gravada em {}", path.display());
                }
                None => print!("{markdown}"),
            }
        }
        Command::Prune { days, include_review, dry_run } => {
            let report = client.prune(days, include_review, dry_run).await?;
            if cli.json {
                print_json(&report)?;
            } else {
                println!("{}", render::prune_text(&report, days));
            }
        }
        Command::Search { query, limit } => {
            let results = client.search(&query.join(" "), limit).await?;
            if cli.json {
                print_json(&results)?;
            } else {
                print!("{}", render::search_text(&results, color()));
            }
        }
        Command::Watch { all, limit } => watch::run(&client, all, limit, cli.json).await?,
        Command::Usage { days, by } => {
            let tz_offset = chrono::Local::now().offset().local_minus_utc() / 60;
            let rows = client.usage(days, tz_offset).await?;
            let projects = match by {
                render::UsageBy::Project => client.projects().await?,
                _ => Vec::new(),
            };
            let groups = render::usage_groups(&rows, by, &projects);
            if cli.json {
                let total = render::usage_total(&groups);
                print_json(&serde_json::json!({ "days": days, "by": by, "total": total, "groups": groups }))?;
            } else {
                print!("{}", render::usage_text(&groups, days, by, color()));
            }
        }
        Command::Templates { action: None } => {
            let templates = client.templates().await?;
            if cli.json {
                print_json(&templates)?;
            } else {
                let (projects, presets) = (client.projects().await?, client.presets().await?);
                print!("{}", render::templates_text(&templates, &projects, &presets, color()));
            }
        }
        Command::Templates { action: Some(TemplatesAction::Run { template, cwd, project, follow }) } => {
            client.ensure_daemon().await?;
            let templates = client.templates().await?;
            let template = find_template(&templates, &template)?;
            let projects = client.projects().await?;
            let project_id = match (project, cwd) {
                (Some(name), _) => Some(find_project(&projects, &name)?.id),
                (None, Some(dir)) => Some(project_in(&projects, &dir)?.id),
                // Sem projeto no modelo: tenta o da pasta atual antes de deixar o daemon reclamar.
                (None, None) if template.input.project_id.is_none() => project_in(&projects, ".").ok().map(|p| p.id),
                (None, None) => None,
            };
            let task = client.run_template(template.id, project_id).await?;
            if cli.json {
                if follow {
                    return follow_jsonl(&client, task.id).await;
                }
                print_json(&task)?;
            } else {
                render::created(&task);
                if follow {
                    return follow_task(&client, task.id).await;
                }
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
            if cli.json {
                print_json(&tasks)?;
            } else {
                render::task_table(&tasks, all);
            }
        }
        Command::Models { agent, refresh } => {
            for model in client.models(agent, false, refresh).await? {
                render::model(&model);
            }
        }
        Command::Show { id } => {
            let id = client.resolve(&id).await?;
            let task = client.task(id).await?;
            if cli.json {
                print_json(&task)?;
                return Ok(ExitCode::SUCCESS);
            }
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
            if follow && cli.json {
                return follow_jsonl(&client, id).await;
            }
            if follow {
                return follow_task(&client, id).await;
            }
            let events = client.events(id, None).await?;
            if cli.json {
                print_json(&events)?;
            } else {
                for ev in &events {
                    render::event(ev);
                }
            }
        }
        Command::Tree { id } => {
            let id = client.resolve(&id).await?;
            let tasks = client.tree(id).await?;
            if cli.json {
                print_json(&tasks)?;
            } else {
                print!("{}", render::tree_text(&tasks, id, color()));
            }
        }
        Command::Diff { id, stat } => {
            let id = client.resolve(&id).await?;
            let review = client.review(id).await?;
            if cli.json {
                print_json(&review)?;
            } else if stat {
                print!("{}", render::diff_stat(&review, color()));
            } else {
                print!("{}", render::diff_text(&review, color()));
            }
        }
        Command::Merge { id } => {
            let id = client.resolve(&id).await?;
            let task = client
                .merge_worktree(id)
                .await
                .with_context(|| format!("não deu para mesclar a worktree de {}", render::short(id)))?;
            if cli.json {
                print_json(&task)?;
            } else {
                println!("{}", render::merged(&task));
            }
        }
        Command::Discard { id } => {
            let id = client.resolve(&id).await?;
            let task = client
                .discard_worktree(id)
                .await
                .with_context(|| format!("não deu para descartar a worktree de {}", render::short(id)))?;
            if cli.json {
                print_json(&task)?;
            } else {
                println!("{}", render::discarded(&task));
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
    Ok(exit_for(status))
}

/// Como `follow_task`, mas em JSONL: um evento por linha, até a tarefa terminar.
async fn follow_jsonl(client: &Client, id: uuid::Uuid) -> anyhow::Result<ExitCode> {
    let status = client
        .follow(id, |ev| match serde_json::to_string(ev) {
            Ok(line) => println!("{line}"),
            Err(e) => eprintln!("erro: {e}"),
        })
        .await?;
    Ok(exit_for(status))
}

/// Acha um modelo de tarefa pelo nome (sem diferenciar maiúsculas) ou por um prefixo único do id.
fn find_template<'a>(templates: &'a [TaskTemplate], query: &str) -> anyhow::Result<&'a TaskTemplate> {
    if let Some(t) = templates.iter().find(|t| t.input.name.to_lowercase() == query.to_lowercase()) {
        return Ok(t);
    }
    let prefix = query.to_ascii_lowercase();
    let matches: Vec<&TaskTemplate> = templates.iter().filter(|t| t.id.to_string().starts_with(&prefix)).collect();
    match matches.as_slice() {
        [t] => Ok(t),
        [] => bail!("nenhum modelo de tarefa chamado `{query}` (veja `av templates`)"),
        _ => bail!("prefixo `{query}` é ambíguo ({} modelos)", matches.len()),
    }
}

/// Acha um projeto pelo nome (sem diferenciar maiúsculas) ou por um prefixo único do id.
fn find_project<'a>(projects: &'a [Project], query: &str) -> anyhow::Result<&'a Project> {
    let by_name: Vec<&Project> = projects.iter().filter(|p| p.name.to_lowercase() == query.to_lowercase()).collect();
    match by_name.as_slice() {
        [p] => return Ok(p),
        [] => {}
        _ => bail!("há {} projetos chamados `{query}`; use o id", by_name.len()),
    }
    let prefix = query.to_ascii_lowercase();
    let matches: Vec<&Project> = projects.iter().filter(|p| p.id.to_string().starts_with(&prefix)).collect();
    match matches.as_slice() {
        [p] => Ok(p),
        [] => bail!("nenhum projeto chamado `{query}`"),
        _ => bail!("prefixo `{query}` é ambíguo ({} projetos)", matches.len()),
    }
}

/// O projeto cadastrado mais específico que contém a pasta.
fn project_in<'a>(projects: &'a [Project], dir: &str) -> anyhow::Result<&'a Project> {
    let path = std::fs::canonicalize(dir).with_context(|| format!("pasta `{dir}` não encontrada"))?;
    render::project_for(&path.to_string_lossy(), projects)
        .with_context(|| format!("{} não está em nenhum projeto cadastrado (adicione pelo app)", path.display()))
}

fn exit_for(status: TaskStatus) -> ExitCode {
    match status {
        TaskStatus::Completed => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

fn print_json(value: &impl serde::Serialize) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

/// Cores só quando a saída vai para um terminal: `av diff > x.patch` sai em texto puro.
fn color() -> bool {
    std::io::IsTerminal::is_terminal(&std::io::stdout())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("av").chain(args.iter().copied()))
    }

    #[test]
    fn diff_aceita_stat_e_json_em_qualquer_posicao() {
        let cli = parse(&["diff", "1f81", "--stat", "--json"]).unwrap();
        assert!(cli.json);
        assert!(matches!(cli.command, Command::Diff { ref id, stat: true } if id == "1f81"));

        let cli = parse(&["--json", "diff", "1f81"]).unwrap();
        assert!(cli.json);
        assert!(matches!(cli.command, Command::Diff { stat: false, .. }));
    }

    #[test]
    fn export_aceita_arquivo_e_filtros() {
        let cli = parse(&["export", "ab", "-o", "x.md", "--no-tools", "--thinking"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Export { ref id, output: Some(_), no_tools: true, thinking: true } if id == "ab"
        ));
    }

    #[test]
    fn prune_tem_padroes_seguros() {
        let cli = parse(&["prune"]).unwrap();
        assert!(matches!(cli.command, Command::Prune { days: 30, include_review: false, dry_run: false }));
        let cli = parse(&["prune", "-d", "7", "-n", "--include-review"]).unwrap();
        assert!(matches!(cli.command, Command::Prune { days: 7, include_review: true, dry_run: true }));
    }

    #[test]
    fn merge_discard_e_tree_exigem_id() {
        assert!(matches!(parse(&["merge", "ab"]).unwrap().command, Command::Merge { ref id } if id == "ab"));
        assert!(matches!(parse(&["discard", "ab"]).unwrap().command, Command::Discard { ref id } if id == "ab"));
        assert!(matches!(parse(&["tree", "ab"]).unwrap().command, Command::Tree { ref id } if id == "ab"));
        for cmd in ["merge", "discard", "tree", "diff"] {
            assert!(parse(&[cmd]).is_err(), "`av {cmd}` sem id deveria falhar");
        }
    }

    #[test]
    fn json_vale_em_ps_show_e_logs() {
        let cli = parse(&["ps", "-a", "--json"]).unwrap();
        assert!(cli.json && matches!(cli.command, Command::Ps { all: true, .. }));
        assert!(parse(&["show", "ab", "--json"]).unwrap().json);
        let cli = parse(&["logs", "ab", "-f", "--json"]).unwrap();
        assert!(cli.json && matches!(cli.command, Command::Logs { follow: true, .. }));
        assert!(!parse(&["logs", "ab"]).unwrap().json);
    }

    #[test]
    fn watch_aceita_todas_limite_e_json() {
        assert!(matches!(parse(&["watch"]).unwrap().command, Command::Watch { all: false, limit: 20 }));
        let cli = parse(&["watch", "-a", "-n", "5", "--json"]).unwrap();
        assert!(cli.json && matches!(cli.command, Command::Watch { all: true, limit: 5 }));
    }

    #[test]
    fn usage_tem_padroes_e_valida_dias_e_agrupamento() {
        let cli = parse(&["usage"]).unwrap();
        assert!(matches!(cli.command, Command::Usage { days: 30, by: render::UsageBy::Project }));
        let cli = parse(&["usage", "-d", "7", "--by", "model", "--json"]).unwrap();
        assert!(cli.json && matches!(cli.command, Command::Usage { days: 7, by: render::UsageBy::Model }));
        let cli = parse(&["usage", "--by", "agent"]).unwrap();
        assert!(matches!(cli.command, Command::Usage { by: render::UsageBy::Agent, .. }));
        assert!(parse(&["usage", "-d", "0"]).is_err());
        assert!(parse(&["usage", "-d", "400"]).is_err());
        assert!(parse(&["usage", "--by", "dia"]).is_err());
    }

    #[test]
    fn templates_lista_ou_roda_com_projeto_ou_pasta() {
        assert!(matches!(parse(&["templates", "--json"]).unwrap().command, Command::Templates { action: None }));
        let cli = parse(&["templates", "run", "revisao", "--project", "web", "-f"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Templates {
                action: Some(TemplatesAction::Run { ref template, cwd: None, project: Some(ref p), follow: true })
            } if template == "revisao" && p == "web"
        ));
        let cli = parse(&["templates", "run", "ab12", "-C", "/w/mono"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Templates { action: Some(TemplatesAction::Run { cwd: Some(_), project: None, follow: false, .. }) }
        ));
        assert!(parse(&["templates", "run", "x", "-C", ".", "--project", "web"]).is_err());
        assert!(parse(&["templates", "run"]).is_err());
    }

    fn template(n: u128, name: &str) -> TaskTemplate {
        serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(n << 96), "name": name, "agent": "codex", "prompt": "p",
            "created_at": "2026-11-24T00:00:00Z", "updated_at": "2026-11-24T00:00:00Z"
        }))
        .unwrap()
    }

    #[test]
    fn modelo_e_achado_por_nome_ou_prefixo_do_id() {
        let list = [template(0xab12, "Revisão"), template(0xab34, "testes")];
        assert_eq!(find_template(&list, "REVISÃO").unwrap().input.name, "Revisão");
        assert_eq!(find_template(&list, "0000ab3").unwrap().input.name, "testes");
        assert!(find_template(&list, "0000ab").unwrap_err().to_string().contains("ambíguo"));
        assert!(find_template(&list, "nada").unwrap_err().to_string().contains("av templates"));
    }

    #[test]
    fn projeto_e_achado_por_nome_ou_prefixo_do_id() {
        let project = |n: u128, name: &str| Project {
            id: uuid::Uuid::from_u128(n << 96),
            name: name.into(),
            path: format!("/w/{name}"),
            created_at: chrono::Utc::now(),
        };
        let list = [project(0xab12, "Web"), project(0xcd34, "api")];
        assert_eq!(find_project(&list, "web").unwrap().name, "Web");
        assert_eq!(find_project(&list, "0000cd").unwrap().name, "api");
        assert!(find_project(&list, "outro").is_err());
    }

    #[test]
    fn definicao_da_cli_e_valida() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
