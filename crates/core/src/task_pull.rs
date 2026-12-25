//! O pull request de uma tarefa isolada (ADR 0038): as partes puras. Quem fala com o `gh` e grava a tarefa é
//! `manager/pulls.rs`; quem monta o commit é o publicador de tarefas (`bots::publish`).
//!
//! # Regras
//!
//! - **O nome do branch sai do título da tarefa** ([`branch_name`]): `av/<título em minúsculas>-<id>`, só com o
//!   que cabe num caminho da API. Publicar de novo usa o branch gravado na tarefa, nunca um nome novo.
//! - **O corpo do PR é texto da tarefa** ([`body`]): o pedido do usuário e a resposta final do agent, com teto. As
//!   menções (`@nome`) são desarmadas: quem escreveu o texto foi um modelo, e o GitHub avisaria gente de verdade.
//! - **Tudo o que vai ao GitHub passa pelo filtro de segredos** (`redaction::redact`): título, mensagem do commit e
//!   corpo. O repositório pode ser público, e o pedido pode citar uma chave.
//! - **Os checks vêm de `gh pr view --json statusCheckRollup`** ([`parse_checks`]): cada item conta como passou,
//!   falhou ou pendente, e os que falharam vão com nome e endereço, até [`MAX_FAILING`]. Formato desconhecido
//!   conta como pendente, nunca como passou.
//! - **O aviso ao agent** ([`failures_message`]) só cita os checks que falharam e o endereço de cada um; o log do
//!   CI não é copiado para a conversa.

use serde_json::Value;

use crate::bots::PublishedState;
use crate::model::{PullCheck, PullChecks, Task, TaskPull};

/// Quantos checks com falha a tarefa guarda.
pub const MAX_FAILING: usize = 20;
const MAX_SLUG_CHARS: usize = 40;
const MAX_TITLE_CHARS: usize = 72;
const MAX_PROMPT_CHARS: usize = 4_000;
const MAX_SUMMARY_CHARS: usize = 8_000;

/// A primeira linha com texto do título da tarefa (ou do pedido), até 72 caracteres, sem menções: ela vai no
/// título do PR e na mensagem do commit.
pub fn title(task: &Task) -> String {
    let source = task.title.as_deref().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&task.spec.prompt);
    let line = source.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty()).unwrap_or("Tarefa do agent-vision");
    no_mentions(&line.chars().take(MAX_TITLE_CHARS).collect::<String>())
}

/// `av/<título>-<8 dígitos do id>`: letras sem acento e números do título, com `-` entre as palavras.
pub fn branch_name(task: &Task) -> String {
    let mut slug = String::new();
    for c in title(task).chars() {
        let c = match c.to_ascii_lowercase() {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' => 'a',
            'é' | 'ê' | 'è' | 'É' | 'Ê' => 'e',
            'í' | 'Í' => 'i',
            'ó' | 'ô' | 'õ' | 'Ó' | 'Ô' | 'Õ' => 'o',
            'ú' | 'ü' | 'Ú' => 'u',
            'ç' | 'Ç' => 'c',
            other => other,
        };
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
        if slug.len() >= MAX_SLUG_CHARS {
            break;
        }
    }
    let slug = slug.trim_matches('-');
    let id = &task.id.simple().to_string()[..8];
    if slug.is_empty() { format!("av/{id}") } else { format!("av/{slug}-{id}") }
}

/// Corta em `max` caracteres e marca o corte.
fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_owned();
    }
    format!("{}…", text.chars().take(max).collect::<String>().trim_end())
}

/// O texto como pode ir ao GitHub: sem segredos (`redaction::redact`) e com as menções desarmadas, um espaço de
/// largura zero depois de cada `@`.
fn no_mentions(text: &str) -> String {
    crate::redaction::redact(text).replace('@', "@\u{200b}")
}

/// O corpo do PR: o pedido, a resposta final do agent e de onde veio.
pub fn body(task: &Task) -> String {
    let mut out = format!("## Pedido\n\n{}\n", no_mentions(&clip(&task.spec.prompt, MAX_PROMPT_CHARS)));
    if let Some(summary) = task.summary.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str(&format!("\n## Resultado\n\n{}\n", no_mentions(&clip(&crate::panels::to_text(summary), MAX_SUMMARY_CHARS))));
    }
    let model = task.model_used.as_deref().or(task.spec.model.as_deref()).filter(|m| !m.is_empty());
    out.push_str(&format!(
        "\n---\nAberto pelo agent-vision a partir da tarefa `{}` ({}{}).\n",
        &task.id.simple().to_string()[..8],
        task.spec.agent.label(),
        model.map(|m| format!(", {m}")).unwrap_or_default()
    ));
    out
}

/// A mensagem do commit: o título e, embaixo, a tarefa de origem.
pub fn commit_message(task: &Task) -> String {
    format!("{}\n\nTarefa {} do agent-vision ({}).", title(task), &task.id.simple().to_string()[..8], task.spec.agent.label())
}

/// O que `gh pr view --json state,statusCheckRollup` diz do PR.
pub fn parse_view(json: &Value) -> Result<(PublishedState, PullChecks), String> {
    let state = match json["state"].as_str().unwrap_or_default() {
        "OPEN" => PublishedState::Open,
        "MERGED" => PublishedState::Merged,
        "CLOSED" => PublishedState::Closed,
        other => return Err(format!("estado de PR desconhecido: {}", other.chars().take(40).collect::<String>())),
    };
    Ok((state, parse_checks(&json["statusCheckRollup"])))
}

/// Conta os itens de `statusCheckRollup` (check runs e status de commit).
pub fn parse_checks(rollup: &Value) -> PullChecks {
    let mut checks = PullChecks::default();
    for item in rollup.as_array().map(Vec::as_slice).unwrap_or_default() {
        let text = |field: &str| item[field].as_str().unwrap_or_default();
        // Check run: `status` e, terminado, `conclusion`. Status de commit: só `state`.
        let outcome = match (text("status"), text("conclusion"), text("state")) {
            ("COMPLETED", "SUCCESS" | "NEUTRAL" | "SKIPPED", _) | ("", "", "SUCCESS") => Some(true),
            ("COMPLETED", _, _) | ("", "", "FAILURE" | "ERROR") => Some(false),
            _ => None,
        };
        match outcome {
            Some(true) => checks.passed += 1,
            None => checks.pending += 1,
            Some(false) => {
                checks.failed += 1;
                if checks.failing.len() < MAX_FAILING {
                    let name = [text("workflowName"), text("name"), text("context")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" / ");
                    let url = [text("detailsUrl"), text("targetUrl")].into_iter().find(|url| url.starts_with("https://")).map(str::to_owned);
                    checks.failing.push(PullCheck { name: clip(if name.is_empty() { "check" } else { &name }, 200), url });
                }
            }
        }
    }
    checks
}

/// A mensagem que leva as falhas do CI ao agent. `None`: nenhum check falhou.
pub fn failures_message(pull: &TaskPull) -> Option<String> {
    let checks = pull.checks.as_ref().filter(|c| c.failed > 0)?;
    let mut out = format!(
        "O CI do pull request #{} ({}) falhou em {} check(s):\n\n",
        pull.number, pull.url, checks.failed
    );
    for check in &checks.failing {
        match &check.url {
            Some(url) => out.push_str(&format!("- {}: {url}\n", check.name)),
            None => out.push_str(&format!("- {}\n", check.name)),
        }
    }
    out.push_str(
        "\nVeja o que falhou (por exemplo com `gh run view --log-failed`, ou rodando o mesmo comando aqui), corrija na \
         worktree e diga o que mudou. Não faça push: o usuário atualiza o pull request pelo agent-vision.",
    );
    Some(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn task(title: Option<&str>, prompt: &str) -> Task {
        let mut task: Task = serde_json::from_value(json!({
            "id": "6f9619ff-8b86-d011-b42d-00c04fc964ff", "agent": "claude_code", "prompt": prompt, "cwd": "/p",
            "status": "review", "created_at": "2026-12-14T10:00:00Z", "started_at": null, "finished_at": null,
            "exit_code": 0, "session_id": null, "cost_usd": null, "summary": "Feito. cc @fulano", "retry_of": null,
        }))
        .unwrap();
        task.title = title.map(str::to_owned);
        task
    }

    #[test]
    fn branch_legivel_pelo_titulo_e_estavel_pelo_id() {
        let t = task(Some("Serviços rodam na worktree: porta própria!"), "x");
        assert_eq!(branch_name(&t), "av/servicos-rodam-na-worktree-porta-propria-6f9619ff");
        assert_eq!(branch_name(&task(None, "\n# Objetivo\n\nMelhorar")), "av/objetivo-6f9619ff");
        assert_eq!(branch_name(&task(None, "日本語")), "av/6f9619ff");
        let long = branch_name(&task(Some(&"palavra ".repeat(30)), "x"));
        assert!(long.len() <= "av/".len() + MAX_SLUG_CHARS + 9 && !long.contains("--") && crate::bots::pr::valid_ref_name(&long), "{long}");
    }

    #[test]
    fn corpo_cita_pedido_e_resultado_sem_mencoes() {
        let t = task(None, "Corrija o bug do @time\nsegunda linha");
        let body = body(&t);
        assert!(body.contains("## Pedido") && body.contains("## Resultado") && body.contains("tarefa `6f9619ff`"), "{body}");
        assert!(!body.contains("@time") && !body.contains("@fulano") && body.contains("@\u{200b}fulano"), "{body}");
        assert_eq!(title(&t), "Corrija o bug do @\u{200b}time");
        // O pedido pode citar uma chave: ela não vai ao GitHub.
        let secret = task(None, "Use a chave\npassword=hunter2hunter2 para rodar\nAuthorization: Bearer abcdefghijklmnopqrstuvwxyz012345");
        let body = super::body(&secret);
        assert!(!body.contains("hunter2hunter2") && !body.contains("abcdefghijklmnopqrstuvwxyz012345"), "{body}");
        assert!(commit_message(&t).starts_with("Corrija o bug do @\u{200b}time\n\nTarefa 6f9619ff"));
    }

    #[test]
    fn checks_contados_e_os_que_falharam_com_endereco() {
        let view = json!({ "state": "OPEN", "statusCheckRollup": [
            { "__typename": "CheckRun", "name": "test", "workflowName": "CI", "status": "COMPLETED", "conclusion": "FAILURE", "detailsUrl": "https://github.com/o/r/actions/runs/1/job/2" },
            { "__typename": "CheckRun", "name": "clippy", "workflowName": "CI", "status": "COMPLETED", "conclusion": "SUCCESS" },
            { "__typename": "CheckRun", "name": "docs", "status": "COMPLETED", "conclusion": "SKIPPED" },
            { "__typename": "CheckRun", "name": "app", "status": "IN_PROGRESS", "conclusion": "" },
            { "__typename": "CheckRun", "name": "lento", "status": "COMPLETED", "conclusion": "TIMED_OUT", "detailsUrl": "javascript:alert(1)" },
            { "__typename": "StatusContext", "context": "deploy/preview", "state": "ERROR", "targetUrl": "https://exemplo.dev/x" },
            { "__typename": "StatusContext", "context": "cla", "state": "SUCCESS" },
            { "__typename": "StatusContext", "context": "novo", "state": "EXPECTED" },
            { "formato": "que ninguém conhece" },
        ] });
        let (state, checks) = parse_view(&view).unwrap();
        assert_eq!(state, PublishedState::Open);
        assert_eq!((checks.passed, checks.failed, checks.pending), (3, 3, 3));
        assert_eq!(checks.failing[0], PullCheck { name: "CI / test".into(), url: Some("https://github.com/o/r/actions/runs/1/job/2".into()) });
        assert_eq!(checks.failing[1], PullCheck { name: "lento".into(), url: None });
        assert_eq!(checks.failing[2].name, "deploy/preview");
        assert!(parse_view(&json!({ "state": "DRAFT" })).is_err());
        assert_eq!(parse_view(&json!({ "state": "MERGED" })).unwrap(), (PublishedState::Merged, PullChecks::default()));
    }

    #[test]
    fn aviso_ao_agent_so_quando_ha_falha() {
        let mut pull = TaskPull {
            url: "https://github.com/o/r/pull/7".into(),
            number: 7,
            owner: "o".into(),
            repo: "r".into(),
            branch: "av/x".into(),
            linked: false,
            commit: "a".repeat(40),
            base: None,
            state: PublishedState::Open,
            checks: None,
            published_at: chrono::Utc::now(),
            checked_at: None,
        };
        assert_eq!(failures_message(&pull), None);
        pull.checks = Some(PullChecks { passed: 2, failed: 0, pending: 1, failing: vec![] });
        assert_eq!(failures_message(&pull), None);
        pull.checks = Some(PullChecks { passed: 0, failed: 1, pending: 0, failing: vec![PullCheck { name: "CI / test".into(), url: Some("https://x/1".into()) }] });
        let message = failures_message(&pull).unwrap();
        assert!(message.contains("#7") && message.contains("- CI / test: https://x/1") && message.contains("Não faça push"), "{message}");
    }
}
