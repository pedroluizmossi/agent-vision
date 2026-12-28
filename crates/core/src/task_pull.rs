//! O pull request de uma tarefa isolada (ADR 0038): as partes puras. Quem consulta o provedor e grava a tarefa é
//! `manager/pulls.rs`; quem monta o commit é o plugin dele.
//!
//! # Regras
//!
//! - **O texto descreve a mudança, nunca o pedido**: o pedido traz instruções internas e caminhos da máquina, e o
//!   repositório pode ser público.
//! - **O título é um só, no PR e no commit** ([`pull_title`]): o de quem pediu; senão, o assunto do commit do agent,
//!   quando a worktree tem um só; senão, o título da tarefa ([`title`]), sem Markdown. Nenhum corte cai no meio de
//!   uma palavra ([`clip_words`]).
//! - **A descrição padrão** ([`body`]) é a resposta final do agent, com teto, e a origem. Os caminhos locais saem dela
//!   e do título padrão ([`local_paths::hide`]): os da worktree ficam relativos, os outros somem.
//! - **O nome do branch sai do título da tarefa** ([`branch_name`]): `av/<título em minúsculas>-<id>`, só com o
//!   que cabe num caminho da API. Publicar de novo usa o branch gravado na tarefa, nunca um nome novo.
//! - **Tudo o que sai daqui passa pelo filtro de segredos** (`redaction::redact`) **e tem as menções (`@nome`)
//!   desarmadas**, também o texto de quem pediu: quem o escreveu pode ser um modelo, e o serviço avisaria gente de verdade.
//! - **O aviso ao agent** ([`failures_message`]) só cita os checks que falharam e o endereço de cada um; o log do
//!   CI não é copiado para a conversa.

mod local_paths;

use crate::model::{Task, TaskPull};

const MAX_SLUG_CHARS: usize = 40;
const MAX_TITLE_CHARS: usize = 72;
const MAX_SUMMARY_CHARS: usize = 8_000;
/// O título e a descrição escritos por quem pediu a publicação.
pub const MAX_GIVEN_TITLE_CHARS: usize = 200;
pub const MAX_GIVEN_BODY_CHARS: usize = 20_000;

/// O texto do PR escrito por quem pediu, no modelo do projeto. O que faltar sai da tarefa.
#[derive(Debug, Clone, Default)]
pub struct PullText {
    pub title: Option<String>,
    pub body: Option<String>,
}

/// O título da tarefa, ou a primeira linha com texto do pedido: numa linha, sem Markdown, menções nem caminhos da
/// máquina, até 72 caracteres.
pub fn title(task: &Task) -> String {
    let source = task.title.as_deref().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&task.spec.prompt);
    let source = local_paths::hide(source, task);
    let line = source.lines().map(plain).find(|l| !l.is_empty()).unwrap_or_else(|| "Tarefa do agent-vision".into());
    clip_words(&no_mentions(&line), MAX_TITLE_CHARS)
}

/// Uma linha de Markdown como texto: sem a marca de título, lista ou citação do começo, ênfase, crase nem endereço de link.
fn plain(line: &str) -> String {
    let mut line = line.trim();
    loop {
        let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
        let rest = line.strip_prefix(['#', '>']).or_else(|| ["- ", "* ", "+ "].iter().find_map(|mark| line.strip_prefix(mark)))
            .or_else(|| (digits.len() < line.len()).then(|| digits.strip_prefix(". ")).flatten());
        match rest {
            Some(rest) => line = rest.trim_start(),
            None => break,
        }
    }
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let next = chars.get(i + 1);
        match chars[i] {
            '`' => {}
            // `**` e `__` são ênfase; um `*` ou `_` sozinho só na borda de uma palavra (`nome_de_campo` fica).
            mark @ ('*' | '_') => {
                let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
                let before = i.checked_sub(1).and_then(|at| chars.get(at));
                let inside = word(before) && word(next);
                let alone = before.is_none_or(|c| c.is_whitespace()) && next.is_none_or(|c| c.is_whitespace());
                if inside || alone {
                    out.push(mark);
                }
            }
            '!' if next == Some(&'[') => {}
            '[' => match link(&chars[i..]) {
                Some((text, len)) => {
                    out.push_str(&plain(&text));
                    i += len;
                    continue;
                }
                None => out.push('['),
            },
            c => out.push(c),
        }
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `[texto](endereço)` no começo de `chars`: o texto e quantos caracteres ele ocupa.
fn link(chars: &[char]) -> Option<(String, usize)> {
    let close = chars.iter().position(|c| *c == ']')?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = close + chars[close..].iter().position(|c| *c == ')')?;
    Some((chars[1..close].iter().collect(), end + 1))
}

/// Corta entre palavras, em até `max` caracteres já com o `…` que marca o corte. Só uma palavra que sozinha não cabe é
/// partida.
pub fn clip_words(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    // O corte já caiu entre duas palavras?
    let whole = text[cut.len()..].starts_with(char::is_whitespace);
    let kept = if whole { cut.as_str() } else { cut.rfind(char::is_whitespace).map_or(cut.as_str(), |at| &cut[..at]) };
    format!("{}…", kept.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':' | '-' | '–' | '(')))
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

/// O texto como pode sair daqui: sem segredos (`redaction::redact`) e com as menções desarmadas, um espaço de
/// largura zero depois de cada `@`.
fn no_mentions(text: &str) -> String {
    crate::redaction::redact(text).replace('@', "@\u{200b}")
}

/// A descrição padrão: a resposta final do agent e de onde veio. O pedido fica de fora.
pub fn body(task: &Task) -> String {
    let summary = task.summary.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let result = summary.map(|summary| {
        let text = local_paths::hide(&crate::panels::to_text(summary), task);
        format!("## Resultado\n\n{}\n\n---\n", no_mentions(&clip(&text, MAX_SUMMARY_CHARS)))
    });
    format!("{}{}", result.unwrap_or_default(), origin(task))
}

/// De onde o PR veio, no fim da descrição.
fn origin(task: &Task) -> String {
    let model = task.model_used.as_deref().or(task.spec.model.as_deref()).filter(|m| !m.is_empty());
    format!(
        "Aberto pelo agent-vision a partir da tarefa `{}` ({}{}).\n",
        &task.id.simple().to_string()[..8],
        task.spec.agent.label(),
        model.map(|m| format!(", {m}")).unwrap_or_default()
    )
}

/// O título do PR e do commit: o de quem pediu, o assunto do único commit do agent (`commit`) ou o da tarefa.
pub fn pull_title(task: &Task, given: &PullText, commit: Option<&str>) -> String {
    let line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let written = given.title.as_deref().map(line).filter(|t| !t.is_empty());
    let subject = || commit.map(|subject| line(&local_paths::hide(subject, task))).filter(|t| !t.is_empty());
    written.or_else(subject).map_or_else(|| title(task), |t| clip_words(&no_mentions(&t), MAX_GIVEN_TITLE_CHARS))
}

/// A descrição do PR: a pedida, com a origem no fim, ou a da tarefa.
pub fn pull_body(task: &Task, given: &PullText) -> String {
    match given.body.as_deref().map(str::trim).filter(|b| !b.is_empty()) {
        Some(text) => format!("{}\n\n---\n{}", no_mentions(&clip(text, MAX_GIVEN_BODY_CHARS)), origin(task)),
        None => body(task),
    }
}

/// A mensagem do commit: o título do PR ([`pull_title`]) e, embaixo, a tarefa de origem.
pub fn commit_message(task: &Task, title: &str) -> String {
    format!("{title}\n\nTarefa {} do agent-vision ({}).", &task.id.simple().to_string()[..8], task.spec.agent.label())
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
        "\nVeja o que falhou (pela CLI do serviço, ou rodando o mesmo comando aqui), corrija na \
         worktree e diga o que mudou. Não faça push: o usuário atualiza o pull request pelo agent-vision.",
    );
    Some(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::bots::PublishedState;
    use crate::model::{PullCheck, PullChecks};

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
        assert!(long.len() <= "av/".len() + MAX_SLUG_CHARS + 9 && !long.contains("--") && crate::providers::pulls::valid_ref_name(&long), "{long}");
    }

    #[test]
    fn descricao_padrao_traz_o_resultado_e_nunca_o_pedido() {
        let mut t = task(None, "Corrija o bug do @time\nsegredo interno em /home/ana/projeto");
        t.summary = Some("Corrigi `/p/src/login.rs`, cc @fulano.\npassword=hunter2hunter2\nLog em /home/ana/notas/log.txt".into());
        let text = body(&t);
        assert!(text.starts_with("## Resultado\n\nCorrigi `src/login.rs`") && text.contains("tarefa `6f9619ff`"), "{text}");
        for leaked in ["Pedido", "Corrija", "interno", "/home/ana", "@fulano", "hunter2hunter2"] {
            assert!(!text.contains(leaked), "{leaked}: {text}");
        }
        assert!(text.contains("@\u{200b}fulano"), "{text}");
        // Sem resposta do agent, só a origem.
        t.summary = None;
        assert!(body(&t).starts_with("Aberto pelo agent-vision"), "{}", body(&t));
    }

    #[test]
    fn titulo_da_tarefa_sai_sem_markdown_e_inteiro_nas_palavras() {
        let long = "Faça o botão **Executar no terminal** do app aparecer também em blocos de código sem linguagem";
        let cut = title(&task(None, long));
        assert_eq!(cut, "Faça o botão Executar no terminal do app aparecer também em blocos de…");
        for (source, expected) in [
            ("## 1. Corrija o `login`", "Corrija o login"),
            ("- [ajuste a API](https://x/y) de _teste_ em nome_de_campo", "ajuste a API de teste em nome_de_campo"),
            ("2 * 3 e a[0]", "2 * 3 e a[0]"),
            ("Corrija o bug do @time", "Corrija o bug do @\u{200b}time"),
            ("Arrume /home/ana/x/y.rs agora", "Arrume [caminho local removido] agora"),
            ("**", "Tarefa do agent-vision"),
        ] {
            assert_eq!(title(&task(Some(source), "x")), expected, "{source}");
        }
    }

    #[test]
    fn corte_nunca_cai_no_meio_de_uma_palavra() {
        let text = "uma frase, com vírgula e acentuação";
        for max in 6..text.chars().count() {
            let cut = clip_words(text, max);
            assert!(cut.chars().count() <= max, "{max}: {cut}");
            let kept = cut.strip_suffix('…').unwrap();
            assert!(text.strip_prefix(kept).unwrap().starts_with([' ', ',']), "{max}: {cut}");
        }
        assert_eq!(clip_words(text, 100), text);
        assert_eq!(clip_words("palavrona", 5), "pala…", "só a palavra que sozinha não cabe");
    }

    #[test]
    fn titulo_do_pr_e_o_do_commit() {
        let t = task(None, "Corrija o login");
        let given = PullText { title: Some("fix: corrige\no login de @ana".into()), body: None };
        let subject = Some("feat(app): `av run` lê @arroba");
        for (given, commit, expected) in [
            (&given, subject, "fix: corrige o login de @\u{200b}ana"),
            (&PullText::default(), subject, "feat(app): `av run` lê @\u{200b}arroba"),
            (&PullText::default(), None, "Corrija o login"),
            (&PullText { title: Some(" ".into()), body: None }, Some(" "), "Corrija o login"),
        ] {
            let title = pull_title(&t, given, commit);
            assert_eq!(title, expected);
            assert_eq!(commit_message(&t, &title), format!("{expected}\n\nTarefa 6f9619ff do agent-vision (Claude Code)."));
        }
        let long = PullText { title: Some("palavra ".repeat(60)), body: None };
        let title = pull_title(&t, &long, None);
        assert!(title.ends_with("palavra…") && title.chars().count() <= MAX_GIVEN_TITLE_CHARS, "{title}");
    }

    #[test]
    fn descricao_de_quem_pediu_vale_sem_segredos_nem_mencoes() {
        let t = task(None, "Corrija o login");
        let given = PullText { title: None, body: Some("## Resumo\n\npassword=hunter2hunter2 @time".into()) };
        let text = pull_body(&t, &given);
        assert!(text.starts_with("## Resumo") && text.contains("tarefa `6f9619ff`") && !text.contains("## Resultado"), "{text}");
        assert!(!text.contains("hunter2hunter2") && !text.contains("@time"), "{text}");
        assert_eq!(pull_body(&t, &PullText { title: None, body: Some(String::new()) }), body(&t));
    }

    #[test]
    fn aviso_ao_agent_so_quando_ha_falha() {
        let mut pull = TaskPull {
            url: "https://github.com/o/r/pull/7".into(),
            number: 7,
            provider: crate::providers::legacy::provider(),
            host: crate::providers::legacy::host(),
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
