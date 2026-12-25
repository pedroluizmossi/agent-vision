//! "Configurar com IA" do diálogo de serviço: `POST /api/projects/{id}/services/assist` abre um job
//! (decisão 0017) que pergunta a uma CLI de agent como rodar o projeto e devolve um rascunho de serviço em
//! `result` (`av_core::service_assist::ServiceDraft`). O pedido e a conferência da resposta são do core.
//!
//! - **Nada é salvo nem executado.** O job só devolve o rascunho; o app preenche o formulário, e o usuário
//!   revisa e salva como qualquer serviço.
//! - **Não é tarefa:** não entra no quadro nem no histórico. A CLI abre só leitura, sem orquestração, na pasta
//!   do projeto, pelo [`crate::agent_cli`]; cancelar encerra a CLI.
//! - Só o token mestre (sem linha em `scopes.rs`): lê o projeto inteiro e cada pedido custa.
//! - O pedido ensina a escrever o comando na sintaxe do shell do daemon (`av_core::shell`): `$SHELL -lc` no
//!   Unix, PowerShell compatível com o 5.1 ou cmd no Windows.

use std::path::PathBuf;
use std::time::Duration;

use av_core::jobs::JobSpec;
use av_core::model::{AgentKind, ServiceInput};
use av_core::service_assist::{self, Context};
use av_core::service_profiles::SuggestContext;
use av_core::ManagerError;
use axum::Json;
use axum::extract::{Path, State};
use axum::response::Response;
use axum::routing::post;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::routes::{blocking, manager_error};

const JOB: &str = "services.assist";
/// Ler um projeto grande leva alguns minutos.
const TIMEOUT: Duration = Duration::from_secs(600);
const MAX_CHOICE: usize = 200;

pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new().route("/api/projects/{id}/services/assist", post(start))
}

#[derive(Deserialize)]
struct AssistBody {
    agent: AgentKind,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    effort: Option<String>,
    /// Conta do Claude Code; ausente, a do projeto ou a dos padrões.
    #[serde(default)]
    account: Option<String>,
    /// O que o formulário já tem.
    #[serde(default)]
    current: Option<ServiceInput>,
    /// Idioma das notas (`pt-BR`, `en`).
    #[serde(default)]
    language: Option<String>,
}

/// Modelo e esforço vão para o argv da CLI: só o formato de um id, sem começar por `-`. Texto vazio é o padrão da CLI, e
/// ausente segue os padrões do usuário (`av_core::run_choice`).
fn choice(value: Option<String>, what: &str) -> Result<Option<String>, ManagerError> {
    let Some(value) = value.map(|v| v.trim().to_owned()) else { return Ok(None) };
    let valid = value.len() <= MAX_CHOICE
        && !value.starts_with('-')
        && value.chars().all(|c| c.is_ascii_alphanumeric() || "._:/-@[]".contains(c));
    if valid { Ok(Some(value)) } else { Err(ManagerError::Invalid(format!("{what} inválido"))) }
}

async fn start(State(s): State<AppState>, Path(id): Path<Uuid>, Json(body): Json<AssistBody>) -> Response {
    let project = match blocking(&s.manager, move |m| m.project(id)).await {
        Ok(project) => project,
        Err(e) => return manager_error(e),
    };
    let (model, effort) = match (choice(body.model, "modelo"), choice(body.effort, "esforço")) {
        (Ok(model), Ok(effort)) => (model, effort),
        (Err(e), _) | (_, Err(e)) => return manager_error(e),
    };
    if s.manager.resolve_binary(body.agent).is_none() {
        return manager_error(ManagerError::Invalid(format!("`{}` não foi encontrado no PATH do daemon", body.agent.binary())));
    }
    let language = body.language.unwrap_or_default();
    let current = body.current;
    let (agent, account) = (body.agent, body.account);
    let resolved = {
        let (dir, request) = (project.path.clone(), av_core::RunRequest { agent: Some(agent), model, effort, account });
        match blocking(&s.manager, move |m| {
            let resolved = m.run_choice(Some(&dir), None, request)?;
            if resolved.account.is_some() && agent != AgentKind::ClaudeCode {
                return Err(ManagerError::Invalid("só o Claude Code tem conta".into()));
            }
            m.check_account(resolved.account.as_deref())?;
            Ok(resolved)
        })
        .await
        {
            Ok(resolved) => resolved,
            Err(e) => return manager_error(e),
        }
    };
    let manager = s.manager.clone();
    let spec = JobSpec::new(JOB, id.to_string()).cancellable().subject(project.name.clone());
    crate::routes::jobs::accepted(s.manager.start_job(spec, move |job| async move {
        job.progress(1, 2, Some("read".into()));
        let (suggestions, jdks, current_jdk) = blocking(&manager, move |m| {
            let suggestions = m.service_suggestions(id)?;
            let ctx = SuggestContext::from_env();
            let (jdks, current) = (ctx.jdks().to_vec(), ctx.current_jdk().cloned());
            Ok((suggestions, jdks, current))
        })
        .await?;
        job.check_cancelled()?;
        let prompt = service_assist::prompt(&Context {
            project: &project.name,
            suggestions: &suggestions,
            jdks: &jdks,
            current_jdk: current_jdk.as_ref(),
            current: current.as_ref(),
            language: &language,
            shell: av_core::shell::Shell::current().kind,
        });
        job.progress(2, 2, Some("model".into()));
        let cwd = PathBuf::from(&project.path);
        let ask = crate::agent_cli::Ask {
            agent,
            model: resolved.model.as_deref(),
            effort: resolved.effort.as_deref(),
            account: resolved.account.as_deref(),
            cwd: &cwd,
            prompt: &prompt,
            timeout: TIMEOUT,
            what: "a IA do serviço",
        };
        let reply = crate::agent_cli::ask(&manager, ask, || job.is_cancelled()).await.map_err(ManagerError::Internal)?;
        job.cost(reply.cost_usd);
        let draft = service_assist::parse_reply(&reply.text).map_err(ManagerError::Invalid)?;
        Ok(Some(json!(draft)))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modelo_e_esforco_so_no_formato_de_um_id() {
        assert_eq!(choice(None, "modelo").unwrap(), None);
        assert_eq!(choice(Some("  ".into()), "modelo").unwrap().as_deref(), Some(""));
        assert_eq!(choice(Some("claude-opus-5-5[1m]".into()), "modelo").unwrap().as_deref(), Some("claude-opus-5-5[1m]"));
        assert_eq!(choice(Some("openai/gpt-5.5".into()), "modelo").unwrap().as_deref(), Some("openai/gpt-5.5"));
        assert!(choice(Some("--dangerously-skip-permissions".into()), "modelo").is_err());
        assert!(choice(Some("a b".into()), "modelo").is_err());
        assert!(choice(Some("x".repeat(MAX_CHOICE + 1)), "modelo").is_err());
    }
}
