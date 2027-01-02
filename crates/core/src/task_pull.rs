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
//! - **O texto de quem pediu sai como a pessoa o viu**: nada é acrescentado nem cortado na publicação. Quem monta um
//!   texto para revisão ([`draft_body`], [`with_origin`]) já o devolve filtrado.
//! - **O modelo do repositório** ([`template`]) é conteúdo do projeto: lido com teto e sem seguir links, e só no
//!   rascunho que alguém revisa. Sem revisão, um modelo por preencher não sai.
//! - **A descrição padrão** ([`body`]) é a resposta final do agent, com teto, e a origem. Os caminhos locais saem dela
//!   e do título padrão ([`local_paths::hide`]): os da worktree ficam relativos, os outros somem.
//! - **O nome do branch sai do título da tarefa** ([`branch_name`]): `av/<título em minúsculas>-<id>`, só com o
//!   que cabe num caminho da API. Publicar de novo usa o branch gravado na tarefa, nunca um nome novo.
//! - **Tudo o que sai daqui passa pelo filtro de segredos** (`redaction::redact`) **e tem as menções (`@nome`)
//!   desarmadas**, também o texto de quem pediu: quem o escreveu pode ser um modelo, e o serviço avisaria gente de verdade.
//! - **O aviso ao agent** ([`failures_message`]) só cita os checks que falharam e o endereço de cada um; o log do
//!   CI não é copiado para a conversa.

mod local_paths;

use std::ffi::OsStr;
use std::io::Read as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::model::{Task, TaskPull};
use crate::nofollow::{Dir, Kind};

const MAX_SLUG_CHARS: usize = 40;
const MAX_TITLE_CHARS: usize = 72;
const MAX_SUMMARY_CHARS: usize = 8_000;
/// O título e a descrição escritos por quem pediu a publicação.
pub const MAX_GIVEN_TITLE_CHARS: usize = 200;
pub const MAX_GIVEN_BODY_CHARS: usize = 60_000;
const MAX_TEMPLATE_BYTES: u64 = 64 * 1024;
/// Entradas olhadas em cada pasta atrás do modelo.
const MAX_TEMPLATE_ENTRIES: usize = 5_000;

/// O texto do PR escrito por quem pediu. O que faltar sai da tarefa, ao abrir, ou fica como está, ao atualizar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PullText {
    pub title: Option<String>,
    /// Vazia é uma escolha: o PR sai sem descrição.
    pub body: Option<String>,
}

impl PullText {
    pub fn is_empty(&self) -> bool {
        self.title.is_none() && self.body.is_none()
    }

    /// Por que este texto não pode sair. Passar do teto é recusado, e não cortado: quem escreveu não veria o corte.
    pub fn check(&self) -> Result<(), String> {
        let long = |text: &Option<String>, max: usize| text.as_ref().is_some_and(|t| t.chars().count() > max);
        if self.title.as_ref().is_some_and(|t| t.trim().is_empty()) {
            return Err("o título do pull request não pode ficar vazio".into());
        }
        if long(&self.title, MAX_GIVEN_TITLE_CHARS) {
            return Err(format!("o título passa de {MAX_GIVEN_TITLE_CHARS} caracteres"));
        }
        if long(&self.body, MAX_GIVEN_BODY_CHARS) {
            return Err(format!("a descrição passa de {MAX_GIVEN_BODY_CHARS} caracteres"));
        }
        Ok(())
    }
}

/// O título e a descrição para revisar: os que sairiam, antes de abrir, ou os que estão no serviço, depois.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullDraft {
    /// O PR já aberto. `None`: ainda não há um.
    pub number: Option<u32>,
    pub title: String,
    pub body: String,
    /// A descrição veio com o modelo do repositório, que falta preencher.
    pub template: bool,
    /// Com o PR aberto, a descrição que a tarefa daria agora.
    pub suggested: Option<String>,
}

/// O título da tarefa, ou a primeira linha com texto do pedido: numa linha, sem Markdown, menções nem caminhos da
/// máquina, até 72 caracteres.
pub fn title(task: &Task) -> String {
    let prompt = task.spec.shown_prompt();
    let source = task.title.as_deref().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&prompt);
    let source = local_paths::hide(source, task);
    let line = source.lines().map(plain).find(|l| !l.is_empty()).unwrap_or_else(|| "Tarefa do agent-vision".into());
    clip_words(&no_mentions(&line), MAX_TITLE_CHARS)
}

/// Uma linha de Markdown como texto: sem a marca de título, lista ou citação do começo, ênfase, crase nem endereço de link.
fn plain(line: &str) -> String {
    let mut line = line.trim();
    loop {
        let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
        // Sem espaço depois, o `#` não é título: `#42` cita uma issue.
        let heading = Some(line.trim_start_matches('#')).filter(|rest| rest.len() < line.len() && (rest.is_empty() || rest.starts_with(char::is_whitespace)));
        let rest = heading.or_else(|| line.strip_prefix('>')).or_else(|| ["- ", "* ", "+ "].iter().find_map(|mark| line.strip_prefix(mark)))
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
        let c = crate::sessions::fold(c);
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
    // Um texto que já passou por aqui não ganha outro espaço.
    crate::redaction::redact(text).replace("@\u{200b}", "@").replace('@', "@\u{200b}")
}

/// A descrição padrão: a resposta final do agent e de onde veio. O pedido fica de fora.
pub fn body(task: &Task) -> String {
    result(task).map_or_else(|| origin(task), |result| with_origin(task, &format!("## Resultado\n\n{result}")))
}

/// A resposta final do agent, como pode sair daqui.
fn result(task: &Task) -> Option<String> {
    let summary = task.summary.as_deref().map(str::trim).filter(|s| !s.is_empty())?;
    Some(no_mentions(&close_fence(clip(&local_paths::hide(&crate::panels::to_text(summary), task), MAX_SUMMARY_CHARS))))
}

/// Fecha o bloco de código que o corte deixou aberto: o que vem depois da resposta (a origem, o modelo) ficaria dentro dele.
fn close_fence(mut text: String) -> String {
    let mut open: Option<&str> = None;
    for line in text.lines().map(str::trim) {
        let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = mark.map_or("", |mark| &line[..line.len() - line.trim_start_matches(mark).len()]);
        match open {
            None if run.len() >= 3 && !line[run.len()..].contains('`') => open = Some(run),
            // Fecha com o mesmo sinal, pelo menos tão comprido e sem mais nada na linha.
            Some(fence) if run.starts_with(fence) && run == line => open = None,
            _ => {}
        }
    }
    if let Some(fence) = open.map(str::to_owned) {
        text.push('\n');
        text.push_str(&fence);
    }
    text
}

/// Uma descrição pronta para revisar, com a origem no fim.
pub fn with_origin(task: &Task, text: &str) -> String {
    format!("{}\n\n---\n{}", no_mentions(text.trim()), origin(task))
}

/// A descrição para revisar antes de abrir: o modelo do repositório com a resposta do agent na primeira seção, ou a padrão.
pub fn draft_body(task: &Task, template: Option<&str>) -> String {
    let Some(template) = template.map(str::trim).filter(|t| !t.is_empty()) else { return body(task) };
    let Some(result) = result(task) else { return with_origin(task, template) };
    let mut comment = false;
    let mut end = 0;
    for line in template.split_inclusive('\n') {
        end += line.len();
        if !comment && line.trim_start().starts_with('#') {
            return with_origin(task, &format!("{}\n\n{result}\n\n{}", template[..end].trim_end(), template[end..].trim_start()));
        }
        // O último marcador da linha diz se o comentário segue aberto.
        comment = match (line.rfind("<!--"), line.rfind("-->")) {
            (Some(open), close) => close.is_none_or(|close| close < open),
            (None, Some(_)) => false,
            (None, None) => comment,
        };
    }
    with_origin(task, &format!("{result}\n\n{template}"))
}

/// O modelo de pull request do repositório em `root`, no primeiro dos lugares (`ProviderInfo::pulls.templates`) que tiver um.
pub fn template(root: &Path, places: &[String]) -> Option<String> {
    let root = Dir::open(&crate::paths::canonicalize(root).ok()?).ok()?;
    places.iter().find_map(|place| {
        let (folders, name) = place.rsplit_once('/').unwrap_or(("", place));
        let mut dir = root.try_clone().ok()?;
        for folder in folders.split('/').filter(|f| !f.is_empty()) {
            dir = dir.open_dir(OsStr::new(folder)).ok()?;
        }
        let found = dir.entries().ok()?.take(MAX_TEMPLATE_ENTRIES).flatten()
            .find(|(entry, kind)| *kind == Kind::File && entry.to_str().is_some_and(|entry| entry.eq_ignore_ascii_case(name)))?;
        let file = dir.open_regular(&found.0).ok()??;
        let mut text = String::new();
        // Um byte a mais do que o teto: o modelo cortado perderia seções sem ninguém notar.
        let read = file.take(MAX_TEMPLATE_BYTES + 1).read_to_string(&mut text).ok()?;
        (read as u64 <= MAX_TEMPLATE_BYTES && !text.trim().is_empty()).then(|| text.replace("\r\n", "\n"))
    })
}

/// O resumo de um título e uma descrição, para saber se alguém os mudou no serviço. O fim de linha e os espaços da ponta
/// não contam: o serviço os troca sozinho.
pub fn fingerprint(title: &str, body: &str) -> String {
    use sha2::{Digest, Sha256};
    let text = format!("{}\n{}", title.trim(), body.replace("\r\n", "\n").trim());
    Sha256::digest(text.as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// O que muda de `current` para o texto pedido, já como sai daqui: `None` no que fica igual.
pub fn changes(given: &PullText, current: &crate::providers::pulls::PullWords) -> PullText {
    // O texto de lá pode ter uma menção que alguém escreveu: repeti-lo não é uma mudança.
    let title = given.title.as_deref().filter(|t| t.trim() != current.title.trim()).map(given_title);
    let body = given.body.as_deref().filter(|b| b.trim() != current.body.trim()).map(|b| no_mentions(b.trim()));
    PullText { title: title.filter(|t| !t.is_empty() && *t != current.title), body: body.filter(|b| *b != current.body) }
}

/// O título escrito por quem pediu, numa linha.
fn given_title(text: &str) -> String {
    clip_words(&no_mentions(&text.split_whitespace().collect::<Vec<_>>().join(" ")), MAX_GIVEN_TITLE_CHARS)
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
    let written = given.title.as_deref().map(given_title).filter(|t| !t.is_empty());
    let subject = || commit.map(|subject| given_title(&local_paths::hide(subject, task))).filter(|t| !t.is_empty());
    written.or_else(subject).unwrap_or_else(|| title(task))
}

/// A descrição do PR: a pedida, como ela veio, ou a da tarefa.
pub fn pull_body(task: &Task, given: &PullText) -> String {
    given.body.as_deref().map_or_else(|| body(task), |text| no_mentions(text.trim()))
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
        assert_eq!(branch_name(&task(Some("AÑO NOVO, ÜBER MENÜ"), "x")), "av/ano-novo-uber-menu-6f9619ff");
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
        // O corte no meio de um bloco de código não leva a origem para dentro dele.
        t.summary = Some(format!("Log:\n\n```text\n{}\n```\nfim", "linha\n".repeat(MAX_SUMMARY_CHARS)));
        let cut = body(&t);
        assert!(cut.contains("…\n```\n\n---\n"), "{}", &cut[cut.len() - 200..]);
        t.summary = Some("```sh\nls\n```".into());
        assert_eq!(body(&t).matches("```").count(), 2);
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
            ("#42 quebra ao salvar", "#42 quebra ao salvar"),
            ("- #42 quebra ao salvar", "#42 quebra ao salvar"),
            ("# Objetivo", "Objetivo"),
            ("### #42 quebra", "#42 quebra"),
            ("##\n>citação", "citação"),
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
        assert!(text.starts_with("## Resumo") && !text.contains("agent-vision"), "nada além do que a pessoa viu: {text}");
        assert!(!text.contains("hunter2hunter2") && !text.contains("@time"), "{text}");
        // O que foi revisado sai igual: filtrar de novo não muda o texto.
        let reviewed = with_origin(&t, &text);
        assert_eq!(pull_body(&t, &PullText { title: None, body: Some(reviewed.clone()) }), reviewed.trim());
        assert_eq!(pull_body(&t, &PullText { title: None, body: Some(String::new()) }), "");
        for (given, ok) in [
            (PullText::default(), true),
            (PullText { title: Some(" ".into()), body: None }, false),
            (PullText { title: Some("x".repeat(MAX_GIVEN_TITLE_CHARS + 1)), body: None }, false),
            (PullText { title: None, body: Some("x".repeat(MAX_GIVEN_BODY_CHARS + 1)) }, false),
            (PullText { title: Some("x".into()), body: Some(String::new()) }, true),
        ] {
            assert_eq!(given.check().is_ok(), ok);
        }
    }

    #[test]
    fn rascunho_poe_o_resultado_na_primeira_secao_do_modelo() {
        let mut t = task(None, "Pedido interno");
        t.summary = Some("Corrigi.".into());
        let model = "<!--\n# dica\n-->\n\n## Resumo\n\n<!-- Conte. @time -->\n\n## Validação\n";
        let text = draft_body(&t, Some(model));
        assert!(text.starts_with("<!--\n# dica\n-->\n\n## Resumo\n\nCorrigi.\n\n<!-- Conte. @\u{200b}time -->\n\n## Validação\n\n---\nAberto"), "{text}");
        assert!(draft_body(&t, Some("Sem títulos")).starts_with("Corrigi.\n\nSem títulos\n\n---"));
        assert_eq!(draft_body(&t, Some(" \n")), body(&t));
        assert_eq!(draft_body(&t, None), body(&t));
    }

    #[test]
    fn modelo_do_repositorio_com_teto_e_sem_seguir_links() {
        let root = std::env::temp_dir().join(format!("av-modelo-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join(".github")).unwrap();
        let places = [".github/pull_request_template.md".to_owned(), "docs/x.md".into(), "pull_request_template.md".into()];
        assert_eq!(template(&root, &places), None);
        std::fs::write(root.join("Pull_Request_Template.md"), "da raiz").unwrap();
        assert_eq!(template(&root, &places).as_deref(), Some("da raiz"));
        std::fs::write(root.join(".github/PULL_REQUEST_TEMPLATE.md"), "## Resumo\r\n").unwrap();
        assert_eq!(template(&root, &places).as_deref(), Some("## Resumo\n"), "a ordem dos lugares vale");
        std::fs::write(root.join(".github/PULL_REQUEST_TEMPLATE.md"), "x".repeat(MAX_TEMPLATE_BYTES as usize + 1)).unwrap();
        assert_eq!(template(&root, &places).as_deref(), Some("da raiz"), "grande demais não entra cortado");
        #[cfg(unix)]
        {
            std::fs::write(root.join("segredo"), "chave").unwrap();
            std::fs::remove_file(root.join(".github/PULL_REQUEST_TEMPLATE.md")).unwrap();
            std::fs::remove_file(root.join("Pull_Request_Template.md")).unwrap();
            std::os::unix::fs::symlink("../segredo", root.join(".github/pull_request_template.md")).unwrap();
            std::os::unix::fs::symlink(".github", root.join("docs")).unwrap();
            assert_eq!(template(&root, &places), None);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn so_vai_ao_servico_o_que_mudou() {
        let current = crate::providers::pulls::PullWords { title: "Título".into(), body: "corpo de @ana".into() };
        let given = |title: Option<&str>, body: Option<&str>| PullText { title: title.map(str::to_owned), body: body.map(str::to_owned) };
        assert!(changes(&given(None, None), &current).is_empty());
        assert!(changes(&given(Some(" Título "), None), &current).is_empty());
        assert!(changes(&given(None, Some("corpo de @ana\n")), &current).is_empty(), "a menção de quem escreveu lá fica");
        assert_eq!(changes(&given(Some("Outro"), Some("")), &current), given(Some("Outro"), Some("")));
        assert_eq!(fingerprint("a ", "b\r\nc\n"), fingerprint("a", "b\nc"));
        assert_ne!(fingerprint("a", "b"), fingerprint("a", "c"));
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
            text: None,
            commit: "a".repeat(40),
            base: None,
            state: PublishedState::Open,
            checks: None,
            standing: None,
            size: None,
            title: None,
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
