//! `av workflow`: os workflows da biblioteca e as execuções deles. Criar e editar é na tela Workflows do app, e é lá que a pessoa
//! responde a uma confirmação.

use std::process::ExitCode;

use av_core::workflows::WorkflowRun;
use clap::Subcommand;

use crate::client::Client;
use crate::{args, color, follow_workflow, print_json, render};

#[derive(Subcommand)]
pub enum WorkflowAction {
    /// Lista os workflows da biblioteca, com as entradas de cada um (`*` nas obrigatórias).
    Ls,
    /// Roda um workflow num projeto.
    Run {
        /// Nome ou título do workflow.
        workflow: String,
        /// As entradas, como `id=valor`.
        #[arg(value_parser = input)]
        inputs: Vec<(String, String)>,
        /// Projeto onde roda: nome, pasta ou prefixo do id. Padrão: o da pasta atual.
        #[arg(short = 'C', long, default_value = ".")]
        project: String,
        /// Acompanha até a execução terminar.
        #[arg(short, long, visible_alias = "follow", short_alias = 'f')]
        wait: bool,
    },
    /// Lista as execuções, das mais recentes para as mais antigas.
    Runs {
        /// Só as deste projeto: nome, pasta, prefixo do id ou `.`.
        #[arg(short = 'C', long)]
        project: Option<String>,
        /// Só as que ainda não acabaram.
        #[arg(long)]
        open: bool,
        /// Quantas mostrar (até 200).
        #[arg(short = 'n', long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=200))]
        limit: u32,
    },
    /// Mostra uma execução: os passos, o que falhou e o que espera você.
    Show {
        /// Id da execução (ou o começo dele).
        run: String,
    },
    /// Cancela uma execução.
    Cancel {
        /// Id da execução (ou o começo dele).
        run: String,
    },
    /// Retoma uma execução que não terminou bem: uma nova, que reaproveita os passos prontos.
    Resume {
        /// Id da execução (ou o começo dele).
        run: String,
        /// Acompanha até a execução terminar.
        #[arg(short, long, visible_alias = "follow", short_alias = 'f')]
        wait: bool,
    },
}

fn input(text: &str) -> Result<(String, String), String> {
    let (id, value) = text.split_once('=').ok_or_else(|| format!("{text}: use id=valor"))?;
    if id.trim().is_empty() { Err(format!("{text}: falta o id (use id=valor)")) } else { Ok((id.trim().to_owned(), value.to_owned())) }
}

/// Quantas execuções recentes a busca por um começo de id alcança.
const SEARCHED: u32 = 200;

async fn find_run(client: &Client, query: &str) -> anyhow::Result<uuid::Uuid> {
    if let Ok(id) = query.parse() {
        return Ok(id);
    }
    let runs = client.workflow_runs(None, false, SEARCHED).await?;
    Ok(args::find_named(&runs, query, |run| (run.label(), run.id), "execução", "av workflow runs")?.id)
}

async fn project(client: &Client, query: &str) -> anyhow::Result<uuid::Uuid> {
    let projects = client.projects().await?;
    let cwd = std::env::current_dir()?.display().to_string();
    Ok(args::find_project(&projects, query, &cwd)?.id)
}

pub async fn run(client: &Client, action: WorkflowAction, json: bool) -> anyhow::Result<ExitCode> {
    match action {
        WorkflowAction::Ls => {
            let library = client.workflows().await?;
            if json {
                print_json(&library)?;
            } else {
                print!("{}", render::workflows_text(&serde_json::from_value::<Vec<_>>(library)?, color()));
            }
        }
        WorkflowAction::Run { workflow, inputs, project: wanted, wait } => {
            client.ensure_daemon().await?;
            let library: Vec<render::LibraryWorkflow> = serde_json::from_value(client.workflows().await?)?;
            let query = workflow.trim().to_lowercase();
            let same = |text: Option<&str>| text.is_some_and(|text| text.to_lowercase() == query);
            let Some(found) = library.iter().find(|w| same(Some(&w.name)) || same(w.title.as_deref())) else {
                anyhow::bail!("nenhum workflow chamado `{workflow}` (veja `av workflow ls`)");
            };
            let started = client.run_workflow(&found.name, project(client, &wanted).await?, inputs.into_iter().collect()).await?;
            return follow_workflow(client, started, wait, json).await;
        }
        WorkflowAction::Runs { project: wanted, open, limit } => {
            let only = match wanted {
                Some(query) => Some(project(client, &query).await?),
                None => None,
            };
            let runs = client.workflow_runs(only, open, limit).await?;
            if json {
                print_json(&runs)?;
            } else {
                print!("{}", render::workflow_runs_text(&runs, &client.projects().await?, chrono::Utc::now(), color()));
            }
        }
        WorkflowAction::Show { run } => {
            let id = find_run(client, &run).await?;
            let detail = client.workflow_detail(id).await?;
            if json {
                print_json(&detail)?;
            } else {
                print!("{}", render::workflow_run_text(&serde_json::from_value(detail)?, color()));
            }
        }
        WorkflowAction::Cancel { run } => {
            let cancelled = client.cancel_workflow(find_run(client, &run).await?).await?;
            show(&cancelled, json)?;
        }
        WorkflowAction::Resume { run, wait } => {
            let resumed = client.resume_workflow(find_run(client, &run).await?).await?;
            return follow_workflow(client, resumed, wait, json).await;
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn show(run: &WorkflowRun, json: bool) -> anyhow::Result<()> {
    if json {
        return print_json(run);
    }
    println!("{}", render::workflow_opened(run, color()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_entrada_e_id_igual_valor_e_o_valor_pode_ter_igual() {
        assert_eq!(input("alvo=a=b").unwrap(), ("alvo".to_owned(), "a=b".to_owned()));
        assert_eq!(input(" alvo =").unwrap(), ("alvo".to_owned(), String::new()));
        assert!(input("alvo").is_err() && input("=x").is_err());
    }
}
