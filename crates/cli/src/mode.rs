//! Modos do `av run --mode` e o aviso de pasta ocupada. O modo só preenche campos que o pedido já tem
//! (preset, worktree e revisor), com o mesmo contrato do Delegar do app; o daemon não conhece modos.
//! Nenhum modo muda a autonomia: vale a do pedido, a do preset ou o padrão (`full`).

use std::path::Path;

use anyhow::{Context, bail};
use av_core::{AgentKind, Autonomy, Preset, Task, TaskSpec, presets};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Mode {
    /// Um agent, direto na pasta, sem revisão.
    Direct,
    /// Um agent numa worktree, com a revisão automática do preset Revisor ao concluir.
    Review,
    /// O preset Tech lead divide o trabalho e delega as partes.
    Coordinated,
}

/// O que o modo decide no pedido. Modelo e esforço são os do preset, quando valem para a CLI.
#[derive(Debug, PartialEq)]
pub struct Plan<'a> {
    pub agent: AgentKind,
    pub preset: Option<&'a Preset>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub autonomy: Autonomy,
    pub isolated: bool,
    pub review_with: Option<&'a Preset>,
}

/// Opções que contradizem o modo. Roda antes de subir o daemon.
pub fn check_flags(mode: Mode, role: bool, worktree: bool, also: bool) -> anyhow::Result<()> {
    match mode {
        Mode::Direct if worktree => bail!("--mode direct roda na própria pasta e não combina com --worktree (use --mode review)"),
        Mode::Direct if also => bail!("--mode direct não combina com --also, que roda tudo em worktree (use --mode review)"),
        Mode::Coordinated if role => bail!("--mode coordinated usa a função do preset Tech lead e não combina com --role"),
        Mode::Coordinated if also => bail!("--mode coordinated não combina com --also: quem escolhe os agents é o Tech lead"),
        _ => Ok(()),
    }
}

/// Resolve o modo. `agent` é a CLI; no coordenado também pode ser o nome do preset Tech lead, que roda na
/// CLI configurada nele. Uma CLI diferente da do preset deixa de fora o modelo e o esforço dele.
pub fn plan<'a>(mode: Mode, agent: &str, worktree: bool, all: &'a [Preset]) -> anyhow::Result<Plan<'a>> {
    let builtin = |key: &str, name: &str| {
        all.iter()
            .find(|p| p.builtin.as_deref() == Some(key))
            .with_context(|| format!("este modo usa o preset padrão {name}, que não existe mais (veja `av presets`)"))
    };
    let cli = agent.parse::<AgentKind>().ok();
    if mode != Mode::Coordinated {
        let agent = cli.with_context(|| {
            format!("com este --mode, o agent é a CLI (claude, codex, omp ou agy), e não `{agent}`; para usar um preset, tire o --mode")
        })?;
        let review_with = if mode == Mode::Review { Some(builtin(presets::REVIEWER, "Revisor")?) } else { None };
        return Ok(Plan {
            agent,
            preset: None,
            model: None,
            effort: None,
            autonomy: Autonomy::default(),
            isolated: mode == Mode::Review,
            review_with,
        });
    }
    let lead = builtin(presets::TECH_LEAD, "Tech lead")?;
    if cli.is_none() && lead.name.to_lowercase() != agent.to_lowercase() {
        bail!("com --mode coordinated, o agent é a CLI (claude, codex, omp ou agy) ou `{}`, e não `{agent}`", lead.name);
    }
    let agent = cli.unwrap_or(lead.agent);
    let same = agent == lead.agent;
    Ok(Plan {
        agent,
        preset: Some(lead),
        model: lead.model.clone().filter(|_| same),
        effort: lead.effort.clone().filter(|_| same),
        autonomy: lead.autonomy,
        isolated: worktree || lead.isolated,
        review_with: None,
    })
}

/// A tarefa ativa que escreve na mesma pasta (ou numa dentro da outra), sem worktree, quando o pedido vai
/// fazer o mesmo agora. Agendada que ainda não chegou na hora não conta, nem a tarefa que o pedido espera.
pub fn busy_folder<'a>(spec: &TaskSpec, tasks: &'a [Task], now: chrono::DateTime<chrono::Utc>) -> Option<&'a Task> {
    if spec.isolated || spec.autonomy == Autonomy::ReadOnly || spec.start_at.is_some() {
        return None;
    }
    let real = |path: &str| Path::new(path).canonicalize().unwrap_or_else(|_| path.into());
    let cwd = real(&spec.cwd);
    tasks.iter().find(|t| {
        let dir = real(&t.spec.cwd);
        !t.status.is_settled()
            // A subtarefa isolada na fila ainda não tem a worktree, que só nasce quando ela abre.
            && !t.spec.isolated
            && t.worktree.is_none()
            && t.spec.autonomy != Autonomy::ReadOnly
            && spec.after != Some(t.id)
            && (t.started_at.is_some() || t.spec.start_at.is_none_or(|at| at <= now))
            && (dir.starts_with(&cwd) || cwd.starts_with(&dir))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn preset(name: &str, builtin: &str, agent: &str, autonomy: &str) -> Preset {
        serde_json::from_value(json!({
            "id": uuid::Uuid::new_v4(), "name": name, "agent": agent, "autonomy": autonomy, "model": "opus", "effort": "high",
            "builtin": builtin, "created_at": "2026-11-24T00:00:00Z", "updated_at": "2026-11-24T00:00:00Z",
        }))
        .unwrap()
    }

    fn all() -> Vec<Preset> {
        // Renomeados: quem diz qual é o preset é a marca, não o nome.
        vec![preset("Chefe", "tech_lead", "claude_code", "full"), preset("Crítico", "reviewer", "claude_code", "read_only")]
    }

    #[test]
    fn direto_e_com_revisao_usam_a_cli_sem_preset() {
        let presets = all();
        let direct = plan(Mode::Direct, "codex", false, &presets).unwrap();
        assert_eq!((direct.agent, direct.preset, direct.isolated, direct.review_with), (AgentKind::Codex, None, false, None));
        let review = plan(Mode::Review, "claude", false, &presets).unwrap();
        assert_eq!((review.preset, review.isolated, review.autonomy), (None, true, Autonomy::Full));
        assert_eq!(review.review_with, Some(&presets[1]));
        for mode in [Mode::Direct, Mode::Review] {
            assert!(plan(mode, "Crítico", false, &presets).unwrap_err().to_string().contains("tire o --mode"));
        }
        assert!(plan(Mode::Direct, "claude", false, &[]).is_ok());
        assert!(plan(Mode::Review, "claude", false, &[]).unwrap_err().to_string().contains("Revisor"));
    }

    #[test]
    fn coordenado_usa_o_tech_lead_sem_autonomia_total() {
        let presets = all();
        let lead = plan(Mode::Coordinated, "chefe", false, &presets).unwrap();
        assert_eq!((lead.agent, lead.preset, lead.review_with), (AgentKind::ClaudeCode, Some(&presets[0]), None));
        assert_eq!((lead.model.as_deref(), lead.effort.as_deref()), (Some("opus"), Some("high")));
        assert_eq!((lead.autonomy, lead.isolated), (Autonomy::Full, false));
        assert!(plan(Mode::Coordinated, "chefe", true, &presets).unwrap().isolated);
        // Outra CLI: o modelo do preset não serve para ela.
        let codex = plan(Mode::Coordinated, "codex", false, &presets).unwrap();
        assert_eq!((codex.agent, codex.model, codex.effort), (AgentKind::Codex, None, None));
        assert!(plan(Mode::Coordinated, "Crítico", false, &presets).is_err());
        assert!(plan(Mode::Coordinated, "claude", false, &[]).unwrap_err().to_string().contains("Tech lead"));
    }

    #[test]
    fn opcoes_contraditorias_sao_recusadas() {
        assert!(check_flags(Mode::Direct, true, false, false).is_ok());
        assert!(check_flags(Mode::Direct, false, true, false).is_err());
        assert!(check_flags(Mode::Direct, false, false, true).is_err());
        assert!(check_flags(Mode::Review, true, true, true).is_ok());
        assert!(check_flags(Mode::Coordinated, false, true, false).is_ok());
        assert!(check_flags(Mode::Coordinated, true, false, false).is_err());
        assert!(check_flags(Mode::Coordinated, false, false, true).is_err());
    }

    #[test]
    fn pasta_ocupada_so_por_tarefa_ativa_que_escreve_sem_worktree() {
        let now = chrono::Utc::now();
        let task = |extra: serde_json::Value| -> Task {
            let mut base = json!({
                "id": uuid::Uuid::new_v4(), "agent": "claude_code", "prompt": "x", "cwd": "/nao/existe/app", "autonomy": "full",
                "status": "running", "created_at": now, "started_at": now, "finished_at": null, "exit_code": null,
                "session_id": null, "cost_usd": null, "summary": null, "retry_of": null, "turns": 1,
            });
            base.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            serde_json::from_value(base).unwrap()
        };
        let busy = task(json!({}));
        let spec = busy.spec.clone();
        assert!(busy_folder(&spec, std::slice::from_ref(&busy), now).is_some());
        for other in [
            json!({ "status": "completed" }),
            json!({ "autonomy": "read_only" }),
            json!({ "cwd": "/nao/existe/app2" }),
            json!({ "status": "queued", "started_at": null, "isolated": true }),
            json!({ "status": "queued", "started_at": null, "start_at": now + chrono::Duration::hours(1) }),
            json!({ "worktree": { "repo": "/nao/existe/app", "path": "/w", "dir": "/w", "branch": "av/x", "base": "abc", "name": "av-x", "state": "active" } }),
        ] {
            assert!(busy_folder(&spec, &[task(other.clone())], now).is_none(), "{other}");
        }
        assert!(busy_folder(&spec, &[task(json!({ "cwd": "/nao/existe/app/sub" }))], now).is_some());
        for free in [
            TaskSpec { isolated: true, ..spec.clone() },
            TaskSpec { autonomy: Autonomy::ReadOnly, ..spec.clone() },
            TaskSpec { start_at: Some(now), ..spec.clone() },
            TaskSpec { after: Some(busy.id), ..spec.clone() },
        ] {
            assert!(busy_folder(&free, std::slice::from_ref(&busy), now).is_none());
        }
    }
}
