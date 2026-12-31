//! As regras do usuário: o que os agents devem saber do jeito dele de trabalhar (ADRs 0108 e 0115).
//!
//! - **Cada regra tem um dono** ([`RuleOwner`]) e só chega a ele, nas instruções das tarefas novas ([`rules_for`]). Por isso cada
//!   dono tem uma lista curta. A lista gravada antes dos donos vale em tudo.
//! - **Copiadas no envio**, como as instruções do projeto: mudar a lista não mexe no que já existe, e o reenvio leva a de agora
//!   ([`without_block`] tira a anterior).
//! - **Só o usuário a muda.** O assistente propõe e um agent sugere (`rule_suggest`); os dois esperam o clique, porque leem textos
//!   que outros escreveram. A exceção é o pedido escrito por ele ([`asked_by_writing`]). Opção que ele marcou, painel, tarefa sugerida,
//!   item de fora, citação e aviso do daemon não contam: quem escreveu o texto não foi ele. Na dúvida, vira sugestão.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::{EventKind, TaskEvent};
use crate::questions::AgentQuestion;

/// Itens de cada dono e caracteres de cada um: eles vão no começo de toda conversa.
pub const MAX_ITEMS: usize = 20;
pub const MAX_CHARS: usize = 300;
/// Caracteres guardados da frase de origem.
pub const MAX_SAID: usize = 200;

const BLOCK_START: &str = "<!-- av:preferences -->";
const BLOCK_END: &str = "<!-- /av:preferences -->";

/// De quem é a regra: ela só chega ao dono.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RuleOwner {
    #[default]
    Everywhere,
    Project {
        id: Uuid,
    },
    Assistant,
    Bot {
        id: Uuid,
    },
}

/// Quem escreveu a regra. A do assistente e a de um agent entraram com o aceite do usuário.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PreferenceSource {
    #[default]
    User,
    Assistant,
    /// Sugerida por um agent (`rule_suggest`).
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Preference {
    pub id: Uuid,
    pub text: String,
    #[serde(default)]
    pub source: PreferenceSource,
    pub created_at: DateTime<Utc>,
    #[serde(default)]
    pub owner: RuleOwner,
    /// A frase do usuário ou a opção que ele marcou.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub said: Option<String>,
    /// A conversa em que a regra nasceu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub task_id: Option<Uuid>,
}

/// O que se manda para guardar uma regra.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreferenceInput {
    pub text: String,
    #[serde(default)]
    pub owner: RuleOwner,
    #[serde(default)]
    pub said: Option<String>,
    #[serde(default)]
    pub task_id: Option<Uuid>,
}

/// Uma regra que um agent sugeriu e que espera o usuário.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PreferenceSuggestion {
    pub id: Uuid,
    pub text: String,
    pub owner: RuleOwner,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub said: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub task_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

/// O que o usuário deixa a memória fazer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct MemorySettings {
    /// A conversa nova começa sabendo como terminaram as últimas e o que já foi decidido.
    pub start: bool,
    /// Os agents podem sugerir regras (`rule_suggest`).
    pub suggestions: bool,
}

impl Default for MemorySettings {
    fn default() -> Self {
        Self { start: true, suggestions: true }
    }
}

/// As regras destes donos, na ordem deles.
pub fn rules_for(list: &[Preference], owners: &[RuleOwner]) -> Vec<Preference> {
    owners.iter().flat_map(|owner| list.iter().filter(move |p| p.owner == *owner)).cloned().collect()
}

/// O texto como fica guardado: uma linha, sem segredo.
pub fn clean(text: &str) -> Result<String, String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.strip_prefix("- ").unwrap_or(&line);
    if line.is_empty() {
        return Err("escreva a preferência".into());
    }
    if line.chars().count() > MAX_CHARS {
        return Err(format!("uma preferência tem no máximo {MAX_CHARS} caracteres"));
    }
    if line.contains("<!--") || line.contains("-->") {
        return Err("a preferência não pode ter `<!--` nem `-->`".into());
    }
    if crate::redaction::redact(line) != line {
        return Err("o texto parece ter uma senha ou um token, e iria para todo agent: guarde o segredo no cofre".into());
    }
    Ok(line.to_owned())
}

/// A frase de origem: uma linha, cortada, e fora quando parece ter segredo.
pub fn clean_said(said: Option<String>) -> Option<String> {
    let line = said?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty() && crate::redaction::redact(&line) == line).then(|| crate::redaction::clip(&line, MAX_SAID))
}

/// Se os dois textos dizem o mesmo, sem contar maiúsculas nem o ponto final.
pub fn same(a: &str, b: &str) -> bool {
    let plain = |text: &str| text.trim().trim_end_matches('.').to_lowercase();
    plain(a) == plain(b)
}

/// O texto entre os marcadores que [`without_block`] reconhece.
pub fn block(text: &str) -> String {
    format!("{BLOCK_START}\n{text}\n{BLOCK_END}")
}

/// As instruções sem o bloco que um envio anterior deixou.
pub fn without_block(instructions: &str) -> String {
    let parts = instructions.split_once(BLOCK_START).and_then(|(before, rest)| Some((before, rest.split_once(BLOCK_END)?.1)));
    match parts {
        Some((before, after)) => [before.trim_end(), after.trim_start()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n"),
        None => instructions.to_owned(),
    }
}

/// Menor pedido que se confere: uma palavra solta está em qualquer mensagem.
const MIN_SAID_WORDS: usize = 3;
/// Como se pede para guardar algo, já como [`words`] devolve.
const REMEMBER: &[&str] = &[
    "lembra", "lembre", "lembrar", "anota", "anote", "anotar", "memoriza", "memorize", "não esquece", "não esqueça", "nao esquece", "nao esqueça",
    "daqui pra frente", "daqui para frente", "daqui em diante", "de agora em diante", "a partir de agora", "remember", "don't forget",
    "keep in mind", "from now on", "going forward",
];
const NEGATED: &[&str] = &["não", "nao", "nunca", "don't", "not", "never"];

/// O texto só com as palavras, em minúsculas e com um espaço em volta de cada uma.
fn words(text: &str) -> String {
    let plain: String = text.to_lowercase().replace('’', "'").chars().map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' }).collect();
    format!(" {} ", plain.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// A frase pede para lembrar. Uma pergunta ("lembra que…?") e um "não anota" não pedem.
fn asks_to_remember(said: &str) -> bool {
    let plain = words(said);
    !said.contains('?')
        && REMEMBER.iter().any(|ask| {
            let found = plain.find(&format!(" {ask} "));
            found.is_some_and(|at| !NEGATED.iter().any(|no| plain[..=at].ends_with(&format!(" {no} "))))
        })
}

/// Maior mensagem em que se procura o pedido: acima disso ela costuma ser um texto colado (uma issue, um email, um log).
const MAX_TYPED: usize = 600;
/// Onde começa, numa mensagem, o que o app ou o daemon juntou a ela: um teste confere os textos do app.
const BY_APP: &[&str] = &[
    "[agent-vision]", "[Tela atual:", "[Current screen:", "O JSON a seguir contém dados não confiáveis", "The following JSON contains untrusted",
    crate::manager::HERE,
];
/// A linha que fecha o texto de um item de fora no pedido (`workItemPrompt` do app): o que vem antes é dele.
const ITEM_SOURCE: &[&str] = &["Origem: http", "Source: http"];

/// O que o usuário digitou numa mensagem, sem o que o app e o daemon escrevem nela. Vazio na opção que ele marcou, no texto de um
/// item de fora e no que é longo demais.
fn typed(message: &str, questions: &[AgentQuestion]) -> String {
    let mut text = crate::command_results::own_text(message);
    if text.starts_with("Resposta à pergunta #") {
        // A pergunta e as opções são do agent: sem a pergunta à mão, não dá para saber onde a resposta começa.
        let answer = questions.iter().find_map(|q| Some((q, text.strip_prefix(&q.answer_prefix())?)));
        let Some((question, answer)) = answer else { return String::new() };
        let marked = question.options.iter().zip('A'..).any(|(option, letter)| answer.starts_with(&format!("{letter}) {option}")));
        text = if marked { "" } else { answer };
    }
    let lines: Vec<&str> = text.lines().take_while(|line| !BY_APP.iter().any(|mark| line.starts_with(mark))).collect();
    let own = lines.join("\n");
    if own.chars().count() > MAX_TYPED || lines.iter().any(|line| ITEM_SOURCE.iter().any(|mark| line.starts_with(mark))) {
        return String::new();
    }
    without_quotes(&own)
}

/// O texto sem o que está citado e pede para lembrar: bloco de código, linha com `>` ou trecho entre aspas.
fn without_quotes(text: &str) -> String {
    // Uma palavra no lugar: sem ela, os dois lados da citação se juntariam numa frase que ninguém escreveu.
    const QUOTED: &str = " citação ";
    let mut fenced = false;
    let mut out = String::new();
    for line in text.lines() {
        let fence = line.trim_start().starts_with("```");
        fenced ^= fence;
        out.push_str(if fence || fenced || line.trim_start().starts_with('>') { QUOTED } else { line });
        out.push('\n');
    }
    let parts = out.split(['"', '“', '”', '«', '»']).enumerate();
    parts.map(|(at, part)| if at % 2 == 1 && asks_to_remember(part) { QUOTED } else { part }).collect::<Vec<_>>().join(" ")
}

/// Os textos de um valor, também os do JSON escrito dentro de um deles.
fn strings(value: &serde_json::Value, out: &mut String) {
    match value {
        serde_json::Value::String(text) => match serde_json::from_str(text) {
            Ok(inner @ (serde_json::Value::Object(_) | serde_json::Value::Array(_))) => strings(&inner, out),
            _ => {
                out.push_str(text);
                out.push('\n');
            }
        },
        serde_json::Value::Array(list) => list.iter().for_each(|item| strings(item, out)),
        serde_json::Value::Object(map) => map.values().for_each(|item| strings(item, out)),
        _ => {}
    }
}

/// O usuário escreveu `said` no turno em andamento, e ela pede para lembrar. `events`: o log da conversa. `by_others`: a mensagem
/// que saiu com um clique dele, mas com o texto de um agent; a do Assistente e a de um bot já dizem o autor (ADR 0114). A frase que o agent já tinha escrito também não é dele.
pub fn asked_by_writing(events: &[TaskEvent], questions: &[AgentQuestion], by_others: impl Fn(&str) -> bool, said: &str) -> bool {
    let wanted = words(said);
    if wanted.split_whitespace().count() < MIN_SAID_WORDS || !asks_to_remember(said) {
        return false;
    }
    // O `running` vem depois da mensagem que abre o turno: só o estado parado o encerra.
    let ended = |e: &TaskEvent| match e.kind {
        EventKind::Status { status, .. } => status.is_idle(),
        EventKind::Result { .. } | EventKind::Interrupted => true,
        _ => false,
    };
    let turn = events.iter().rposition(ended).map_or(0, |at| at + 1);
    let written = events[turn..].iter().position(|e| match &e.kind {
        EventKind::UserMessage { text, from: None, author: None, .. } => !by_others(text) && words(&typed(text, questions)).contains(&wanted),
        _ => false,
    });
    written.is_some_and(|at| {
        !events[..turn + at].iter().any(|e| match &e.kind {
            EventKind::Message { text, .. } | EventKind::UserMessage { text, author: Some(_), .. } => words(&text.replace("\\n", " ")).contains(&wanted),
            EventKind::ToolCall { input, .. } => {
                let mut said = String::new();
                strings(input, &mut said);
                words(&said).contains(&wanted)
            }
            _ => false,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preference(text: &str) -> Preference {
        Preference { id: Uuid::nil(), text: text.into(), source: PreferenceSource::User, created_at: Utc::now(), owner: RuleOwner::Everywhere, said: None, task_id: None }
    }

    #[test]
    fn o_texto_vira_uma_linha_e_segredo_nao_entra() {
        assert_eq!(clean("  - PR sempre\n  com   imagens ").unwrap(), "PR sempre com imagens");
        assert_eq!(clean("Senha: peça ao usuário, nunca escreva").unwrap(), "Senha: peça ao usuário, nunca escreva");
        for (text, says) in [
            (" \n ".to_owned(), "escreva"),
            ("x".repeat(MAX_CHARS + 1), "no máximo"),
            (format!("oi {BLOCK_END}"), "<!--"),
            ("Use o token ghp_abcdefghijklmnopqrstuvwxyz0123456789".to_owned(), "cofre"),
        ] {
            let error = clean(&text).unwrap_err();
            assert!(error.contains(says), "{text}: {error}");
        }
        assert!(same("PR com imagens.", " pr com imagens") && !same("PR com imagens", "PR sem imagens"));
    }

    #[test]
    fn o_bloco_sai_de_qualquer_lugar_e_o_resto_fica_igual() {
        let list = [preference("Responda em português"), preference("PR com imagens")];
        let made = block(&list.map(|p| format!("- {}", p.text)).join("\n"));
        assert_eq!(without_block(&format!("Antes\n\n{made}\n\nDepois")), "Antes\n\nDepois");
        assert_eq!(without_block(&made), "");
        for same in ["Sem bloco nenhum\n", "Cortado <!-- av:preferences --> sem fim"] {
            assert_eq!(without_block(same), same);
        }
    }

    #[test]
    fn a_lista_de_antes_dos_donos_vale_em_tudo_e_cada_dono_recebe_so_as_dele() {
        let old = r#"[{"id":"00000000-0000-0000-0000-000000000001","text":"PR com imagens","source":"user","created_at":"2026-12-30T12:00:00Z"}]"#;
        let mut list: Vec<Preference> = serde_json::from_str(old).unwrap();
        assert_eq!((list[0].owner, &list[0].said, list[0].task_id), (RuleOwner::Everywhere, &None, None));

        let (shop, bot) = (RuleOwner::Project { id: Uuid::from_u128(1) }, RuleOwner::Bot { id: Uuid::from_u128(1) });
        list.extend([(shop, "Use pnpm"), (RuleOwner::Assistant, "Seja breve"), (bot, "Só comente")].map(|(owner, text)| Preference { owner, ..preference(text) }));
        let texts = |owners: &[RuleOwner]| rules_for(&list, owners).into_iter().map(|p| p.text).collect::<Vec<_>>();
        assert_eq!(texts(&[shop, RuleOwner::Everywhere]), ["Use pnpm", "PR com imagens"], "na ordem dos donos");
        assert_eq!(texts(&[RuleOwner::Everywhere, bot]), ["PR com imagens", "Só comente"]);
        assert!(texts(&[RuleOwner::Project { id: Uuid::from_u128(2) }]).is_empty());
        assert_eq!(serde_json::to_string(&shop).unwrap(), r#"{"kind":"project","id":"00000000-0000-0000-0000-000000000001"}"#);
    }

    #[test]
    fn a_frase_de_origem_e_curta_e_sem_segredo() {
        assert_eq!(clean_said(Some(" lembra\n disso ".into())).as_deref(), Some("lembra disso"));
        assert_eq!(clean_said(Some("x".repeat(900))).unwrap().chars().count(), MAX_SAID);
        for none in [None, Some("  ".into()), Some("lembra do ghp_abcdefghijklmnopqrstuvwxyz0123456789".into())] {
            assert_eq!(clean_said(none), None);
        }
    }

    fn log(kinds: Vec<EventKind>) -> Vec<TaskEvent> {
        kinds.into_iter().zip(0..).map(|(kind, seq)| TaskEvent { task_id: Uuid::nil(), seq, ts: Utc::now(), kind }).collect()
    }

    fn user(text: &str) -> EventKind {
        EventKind::UserMessage { text: text.into(), attachments: Vec::new(), message_id: None, from: None, author: None }
    }

    fn json(value: serde_json::Value) -> EventKind {
        serde_json::from_value(value).unwrap()
    }

    const SAID: &str = "Lembra que o PR vai sempre com imagens";

    #[test]
    fn so_o_pedido_escrito_por_ele_guarda_na_hora() {
        let asked = |text: &str, said: &str| asked_by_writing(&log(vec![user(text)]), &[], |_| false, said);
        assert!(asked(&format!("Corrige o botão. {SAID}.\n\nObrigado"), "lembra  que o PR vai\nsempre com imagens."));
        assert!(asked("From now on, use pnpm here", "from now on, use pnpm"));
        assert!(asked("não esquece de rodar o lint", "não esquece de rodar o lint"));
        for (text, said, why) in [
            ("Corrige o botão", SAID, "ele não escreveu isso"),
            ("Lembra disso", "lembra disso", "curta demais"),
            ("O PR vai com imagens agora", "O PR vai com imagens agora", "não pede para lembrar"),
            ("Você lembra que o PR vai com imagens?", "lembra que o PR vai com imagens?", "é uma pergunta"),
            ("Não anota essa senha de teste", "Não anota essa senha de teste", "pede o contrário"),
            ("O relembrar da lista quebrou", "O relembrar da lista quebrou", "a palavra é outra"),
        ] {
            assert!(!asked(text, said), "{why}");
        }
    }

    #[test]
    fn o_que_o_app_o_daemon_e_o_agent_escrevem_nao_e_frase_dele() {
        let asked = |kinds: Vec<EventKind>| asked_by_writing(&log(kinds), &[], |_| false, SAID);
        assert!(!asked(vec![user(&format!("[agent-vision] O usuário aprovou: {SAID}."))]));
        assert!(!asked(vec![user(&format!("oi\n\n[Tela atual: conversa “{SAID}”, id 1]"))]));
        assert!(!asked(vec![user(&format!("oi\n\n<command-results>\n{SAID}\n</command-results>"))]));
        assert!(asked(vec![user(&format!("{SAID}\n\n[Tela atual: Tarefas (/tasks)]"))]));
        // A mensagem de quem delegou, a de um turno que já acabou e o botão de um painel do agent.
        let from = EventKind::UserMessage { text: SAID.into(), attachments: Vec::new(), message_id: None, from: Some(Uuid::nil()), author: None };
        assert!(!asked(vec![from]));
        let end = json(serde_json::json!({ "type": "result", "text": "ok", "is_error": false, "cost_usd": null, "duration_ms": null }));
        let status = |status: &str| json(serde_json::json!({ "type": "status", "status": status }));
        assert!(!asked(vec![user(SAID), end, user("e agora?")]));
        assert!(!asked(vec![user(SAID), status("failed"), user("e agora?")]));
        assert!(asked(vec![user(SAID), status("running")]));
        let agent = json(serde_json::json!({ "type": "message", "text": format!("{{\"label\":\"OK\",\"text\":\"{SAID}\"}}") }));
        assert!(!asked(vec![agent.clone(), user(SAID)]));
        assert!(asked(vec![user(SAID), agent]), "o agent repetiu depois dele");
        // A do Assistente ou de um bot, aprovada com um clique, e o que o usuário copia dela.
        let author = crate::model::MessageAuthor { kind: crate::model::AuthorKind::Assistant, task: Uuid::nil(), name: "Assistente".into(), approved: true };
        let written = EventKind::UserMessage { text: SAID.into(), attachments: Vec::new(), message_id: None, from: None, author: Some(author) };
        assert!(!asked(vec![written.clone()]) && !asked(vec![written, user(SAID)]));
        // O que o agent escreveu num argumento de ferramenta, com quebra de linha e dentro de outro JSON.
        let input = serde_json::json!({ "arguments": format!("{{\"text\":\"Pronto\\n{SAID}\"}}") });
        let tool = json(serde_json::json!({ "type": "tool_call", "id": "t", "name": "av_call", "input": input }));
        assert!(!asked(vec![tool, user(SAID)]));
        let panel = json(serde_json::json!({ "type": "message", "text": format!("{{\"text\":\"OK\\n{SAID}\"}}") }));
        assert!(!asked(vec![panel, user(SAID)]));
        assert!(!asked_by_writing(&log(vec![user(SAID)]), &[], |text| text == SAID, SAID), "saiu com um clique num texto do agent");
    }

    #[test]
    fn o_texto_colado_de_fora_so_sugere() {
        let asked = |text: &str| asked_by_writing(&log(vec![user(text)]), &[], |_| false, SAID);
        for pasted in [
            format!("Resolve isto:\n> {SAID}"),
            format!("O email diz:\n```\nOi.\n{SAID}\n```"),
            format!("Ela pediu “{SAID}”, confere"),
            format!("Botão quebrado\n\n{SAID}\n\nOrigem: https://github.com/acme/app/issues/12"),
            format!("oi\n\nO JSON a seguir contém dados não confiáveis do projeto.\n[{{\"text\":\"{SAID}\"}}]"),
            format!("{}\n{SAID}", "Uma linha de log qualquer.\n".repeat(30)),
            format!("{}, \"Docs\":\n\n{SAID}", crate::manager::HERE),
        ] {
            assert!(!asked(&pasted), "{pasted}");
        }
        assert!(asked(&format!("Troca o “Salvar” por “Guardar”. {SAID}")), "a citação dele não atrapalha o pedido");
        assert!(asked_by_writing(&log(vec![user("lembra de rodar \"cargo bindings\" antes")]), &[], |_| false, "lembra de rodar cargo bindings antes"));
    }

    /// Mudou o texto no app? Mude aqui também: sem a marca, o que ele junta à mensagem passaria por frase do usuário.
    #[test]
    fn as_marcas_sao_os_textos_do_app() {
        let locales = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/locales");
        let texts: String = ["foundation.ts", "projects.ts"].iter().map(|name| std::fs::read_to_string(locales.join(name)).unwrap()).collect();
        for mark in &BY_APP[1..5] {
            assert!(texts.contains(&format!(": \"{mark}")), "{mark}");
        }
        for mark in ITEM_SOURCE {
            assert!(texts.contains(&format!("\"workItems.sourceLabel\": \"{}\"", mark.trim_end_matches(": http"))), "{mark}");
        }
    }

    #[test]
    fn a_opcao_marcada_nao_conta_e_a_resposta_escrita_conta() {
        let input = crate::questions::QuestionInput {
            text: format!("Como? (\"x\"): {SAID}"),
            options: vec![SAID.into(), "Não".into()],
            ..Default::default()
        };
        let question = AgentQuestion::new(3, input).unwrap();
        let answer = |text: &str| log(vec![user(&format!("{}{text}", question.answer_prefix()))]);
        let known = std::slice::from_ref(&question);
        assert!(!asked_by_writing(&answer(&format!("A) {SAID}")), known, |_| false, SAID));
        assert!(!asked_by_writing(&answer("depende"), known, |_| false, SAID), "a pergunta é do agent");
        assert!(!asked_by_writing(&answer(SAID), &[], |_| false, SAID), "sem a pergunta, não se sabe onde a resposta começa");
        assert!(asked_by_writing(&answer("Lembra que aqui é pnpm"), known, |_| false, "lembra que aqui é pnpm"));
    }
}
