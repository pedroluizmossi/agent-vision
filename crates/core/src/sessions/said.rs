//! O que uma CLI gravou no papel do usuário, separado como as mensagens do agent-vision: o texto escrito, as partes e quem pediu.
//!
//! - **As nossas marcas vêm primeiro** ([`crate::message_reader`]): o `human` do Claude Code só vale como usuário quando nenhuma delas prova
//!   outra coisa, porque o daemon também escreve por ali. As marcas da CLI não desmentem o `human` dela: a pessoa pode tê-las colado.
//! - **Nada aqui é confiável.** O arquivo é da CLI, e qualquer um escreve uma marca: ela só muda como a mensagem aparece.
//! - O bloco que não é da pessoa vira [`MessagePart::Context`], com o conteúdo à vista. O que não se reconhece fica no texto.

use super::ConversationKind;
use crate::message_reader::read;
use crate::model::{MessageAuthor, MessageOrigin, MessagePart, NoticeKind};
use crate::turn_notes;

/// Quem a CLI diz que escreveu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    Human,
    Agent,
    Cli,
    Unknown,
}

impl By {
    fn origin(self) -> Option<MessageOrigin> {
        match self {
            Self::Human => Some(MessageOrigin::User),
            Self::Agent => Some(MessageOrigin::Agent),
            Self::Cli => Some(MessageOrigin::System),
            Self::Unknown => None,
        }
    }
}

/// Os blocos que as CLIs juntam à mensagem, com o título de cada um. Um título vazio: o conteúdo diz o que é.
const BLOCKS: [(&str, &str); 8] = [
    ("system-reminder", "Aviso da CLI"),
    ("system-notice", "Aviso da CLI"),
    ("bash-stdout", "Saída do comando"),
    ("bash-stderr", "Erros do comando"),
    ("pasted_content", "Conteúdo colado"),
    ("create-pr-command", "Instruções do app do Claude"),
    ("wake", "Aviso do app do Claude"),
    ("fork-boilerplate", "Instruções do subagente"),
];

/// As listas de anexos que os adapters põem no fim ([`crate::adapters::Turn`]).
const ATTACHED: [&str; 3] =
    ["Arquivos anexados (leia cada um):", "Arquivos binários anexados, que ficam em:", "Imagens anexadas (já estão nesta mensagem; o arquivo fica em):"];

fn context(title: &str, text: &str) -> MessagePart {
    MessagePart::Context { title: title.to_owned(), text: text.trim().to_owned() }
}

/// O conteúdo do bloco `tag` que abre `text` e o que vem depois dele.
fn leading<'a>(text: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    let rest = text.strip_prefix('<')?.strip_prefix(tag)?;
    let (attributes, rest) = rest.split_once('>')?;
    (attributes.is_empty() || attributes.starts_with(char::is_whitespace)).then_some(())?;
    rest.split_once(&format!("</{tag}>"))
}

/// O que vem antes do bloco `tag` que fecha `text`, numa linha só dele, e o conteúdo.
fn trailing<'a>(text: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    let body = text.strip_suffix(&format!("</{tag}>"))?;
    let at = body.rfind(&format!("\n<{tag}"))?;
    let (attributes, inside) = body[at + 2 + tag.len()..].split_once('>')?;
    (attributes.is_empty() || attributes.starts_with(char::is_whitespace)).then(|| (&body[..at], inside))
}

/// O que o daemon e os adapters põem depois da mensagem: os avisos do ambiente e as listas de anexos.
fn split_ours<'a>(mut text: &'a str, parts: &mut Vec<MessagePart>) -> &'a str {
    while let Some((before, title, list)) = ATTACHED.iter().find_map(|title| {
        let (before, list) = text.rsplit_once(&format!("{title}\n"))?;
        let listed = !list.trim().is_empty() && list.trim_end().lines().all(|line| line.starts_with("- "));
        (listed && (before.is_empty() || before.ends_with("\n\n"))).then_some((before, *title, list))
    }) {
        parts.insert(0, context(title.trim_end_matches(':'), list));
        text = before.trim_end();
    }
    if let Some((before, notes)) = text.rsplit_once(turn_notes::HEADING)
        && notes.starts_with("\n- ")
        && (before.is_empty() || before.ends_with("\n\n"))
    {
        parts.insert(0, context("Avisos do agent-vision sobre o ambiente", notes));
        text = before.trim_end();
    }
    text
}

/// Os blocos da CLI no começo e no fim. O comando que a pessoa rodou com `!` volta a ser `! comando`.
fn split_blocks(message: &str, parts: &mut Vec<MessagePart>) -> Option<String> {
    let (mut text, mut typed, mut found) = (message.trim(), None, false);
    let add = |parts: &mut Vec<MessagePart>, title: &str, inside: &str| {
        if !inside.trim().is_empty() {
            parts.push(context(title, inside));
        }
    };
    loop {
        if let Some((command, rest)) = leading(text, "bash-input").filter(|_| typed.is_none()) {
            typed = Some(format!("! {}", command.trim()));
            text = rest.trim_start();
        } else if let Some((title, (inside, rest))) = BLOCKS.iter().find_map(|(tag, title)| Some((title, leading(text, tag)?))) {
            add(parts, title, inside);
            text = rest.trim_start();
        } else if let Some((title, (before, inside))) = BLOCKS.iter().find_map(|(tag, title)| Some((title, trailing(text, tag)?))) {
            add(parts, title, inside);
            text = before.trim_end();
        } else {
            break;
        }
        found = true;
    }
    found.then(|| match typed {
        Some(typed) if text.is_empty() => typed,
        Some(typed) => format!("{typed}\n\n{text}"),
        None => text.to_owned(),
    })
}

/// A mensagem que a própria CLI escreveu no lugar do usuário, ou a de outra sessão que ela repassou.
fn from_cli(text: &str) -> Option<(Vec<MessagePart>, MessageOrigin)> {
    let notice = |kind, subject: &str| Some((vec![MessagePart::Notice { kind, subject: subject.to_owned() }], MessageOrigin::System));
    if let Some((inside, _)) = leading(text, "task-notification") {
        let summary = inside.split_once("<summary>").and_then(|(_, rest)| rest.split_once("</summary>")).map_or("", |(summary, _)| summary.trim());
        return notice(NoticeKind::Task, if summary.is_empty() { "Tarefa em segundo plano" } else { summary });
    }
    if let Some((inside, rest)) = leading(text, "relay")
        && rest.trim().is_empty()
    {
        let from = text.split_once('>').and_then(|(open, _)| open.split_once("from=\"")).and_then(|(_, rest)| rest.split_once('"')).map_or("?", |(from, _)| from);
        return Some((vec![agent_note(from, inside, false, false)], MessageOrigin::Agent));
    }
    if text.starts_with("[Request interrupted by user") && text.ends_with(']') && !text.contains('\n') {
        return notice(NoticeKind::Notice, "O usuário interrompeu o agent");
    }
    None
}

/// Uma mensagem do papel do usuário. `None`: vazia.
pub(super) fn said(message: &str, by: By) -> Option<ConversationKind> {
    if message.trim().is_empty() {
        return None;
    }
    // A CLI diz que foi a pessoa: a marca dela no texto é algo que a pessoa escreveu ou colou.
    if let Some((parts, origin)) = from_cli(message.trim()).filter(|_| by != By::Human) {
        // O texto do envelope está inteiro na parte.
        let text = if origin == MessageOrigin::Agent { String::new() } else { message.trim().to_owned() };
        return Some(ConversationKind::UserMessage { text, parts, origin: Some(origin) });
    }
    let mut asides = Vec::new();
    let ours = split_ours(message, &mut asides);
    let blocks = split_blocks(ours, &mut asides);
    let text = blocks.as_deref().unwrap_or(ours);
    let author = MessageAuthor::told_by(text);
    let mut message = read(author.map_or(text, |(_, text)| text));
    if let Some((name, _)) = author {
        // O arquivo não diz qual conversa a mandou: o nome aparece como o de outro agent qualquer.
        message.parts.insert(0, agent_note(name, &std::mem::take(&mut message.text), false, false));
        message.origin = Some(MessageOrigin::Agent);
    }
    let only_asides = message.text.trim().is_empty() && message.parts.is_empty() && !asides.is_empty();
    message.parts.extend(asides);
    let origin = if only_asides && by != By::Human { Some(MessageOrigin::System) } else { message.origin.or_else(|| by.origin()) };
    Some(ConversationKind::UserMessage { text: message.text, parts: message.parts, origin })
}

/// As mensagens de uma linha da CLI, que pode trazer vários textos e imagens. O bloco que veio sozinho acompanha o texto da pessoa;
/// sem texto nenhum, as imagens aparecem como `[imagem]`, senão a mensagem sumiria. Cada texto e imagem vem com o lugar dele na linha, e cada
/// mensagem sai com o dela, em ordem.
pub(super) fn messages<'a>(texts: impl IntoIterator<Item = (usize, &'a str)>, images: &[usize], by: By) -> Vec<(usize, ConversationKind)> {
    let (mut whole, mut asides, mut first_aside) = (Vec::new(), Vec::new(), None);
    for (at, kind) in texts.into_iter().filter_map(|(at, text)| Some((at, said(text, by)?))) {
        match kind {
            ConversationKind::UserMessage { text, parts, .. } if text.trim().is_empty() && parts.iter().all(is_context) => {
                first_aside.get_or_insert(at);
                asides.extend(parts);
            }
            kind => whole.push((at, kind)),
        }
    }
    if whole.is_empty() && let Some(first) = images.first() {
        whole.push((*first, ConversationKind::UserMessage { text: vec!["[imagem]"; images.len()].join(" "), parts: Vec::new(), origin: by.origin() }));
    }
    if asides.is_empty() {
        return whole;
    }
    match whole.first_mut() {
        Some((_, ConversationKind::UserMessage { parts, .. })) => parts.extend(asides),
        _ => {
            let origin = if by == By::Human { by.origin() } else { Some(MessageOrigin::System) };
            whole.push((first_aside.unwrap_or_default(), ConversationKind::UserMessage { text: String::new(), parts: asides, origin }));
        }
    }
    whole
}

fn is_context(part: &MessagePart) -> bool {
    matches!(part, MessagePart::Context { .. })
}

/// O texto de uma mensagem para um título, a busca e as linhas do Ao vivo: o escrito ou, sem ele, o que as partes dizem. `None`: um
/// aviso da CLI, que não é pedido de ninguém.
pub(super) fn shown(text: &str, parts: &[MessagePart]) -> Option<String> {
    if parts.iter().any(|part| matches!(part, MessagePart::Notice { kind: NoticeKind::Task, .. })) {
        return None;
    }
    let text = match text.trim() {
        "" => parts.iter().filter(|part| !is_context(part)).flat_map(MessagePart::names).collect::<Vec<_>>().join(", "),
        text => text.to_owned(),
    };
    Some(text).filter(|text| !text.is_empty() && !text.starts_with('<'))
}

/// A mensagem de outro agent que a CLI grava fora do texto. A cifrada fica vazia.
pub(super) fn agent_message(from: &str, report: bool, body: &str, encrypted: bool) -> ConversationKind {
    ConversationKind::UserMessage { text: String::new(), parts: vec![agent_note(from, body, report, encrypted)], origin: Some(MessageOrigin::Agent) }
}

fn agent_note(from: &str, body: &str, report: bool, encrypted: bool) -> MessagePart {
    MessagePart::AgentNote { from: crate::message_reader::agent_name(from).to_owned(), body: body.trim().to_owned(), report, encrypted, idle: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str, by: By) -> (String, Vec<MessagePart>, Option<MessageOrigin>) {
        match said(text, by) {
            Some(ConversationKind::UserMessage { text, parts, origin }) => (text, parts, origin),
            _ => panic!("sem mensagem: {text}"),
        }
    }

    #[test]
    fn humano_so_vale_quando_nenhuma_marca_nossa_diz_outra_coisa() {
        assert_eq!(of("arrume", By::Human), ("arrume".into(), vec![], Some(MessageOrigin::User)));
        assert_eq!(of("arrume", By::Unknown).2, None);
        let (text, parts, origin) = of(crate::manager::RESUME_MESSAGE, By::Human);
        assert!(text == crate::manager::RESUME_MESSAGE && origin == Some(MessageOrigin::System) && matches!(parts[..], [MessagePart::Notice { .. }]));
        let author = MessageAuthor { name: "Revisor".into(), kind: crate::model::AuthorKind::Bot, task: uuid::Uuid::nil(), approved: true };
        // A mensagem de um bot ou do assistente é deles, e não um aviso do agent-vision.
        for by in [By::Human, By::Unknown] {
            assert_eq!(of(&author.told("olhe o PR"), by), (String::new(), vec![agent_note("Revisor", "olhe o PR", false, false)], Some(MessageOrigin::Agent)));
        }
    }

    #[test]
    fn avisos_e_anexos_do_fim_saem_do_texto() {
        let notes = turn_notes::text(&[turn_notes::TurnNote::BranchChanged { from: "a".into(), to: "b".into() }]);
        let (text, parts, origin) = of(&format!("arrume{notes}\n\nArquivos anexados (leia cada um):\n- /tmp/a.txt"), By::Human);
        assert_eq!((text.as_str(), origin), ("arrume", Some(MessageOrigin::User)));
        assert!(matches!(&parts[..], [MessagePart::Context { title, text }, MessagePart::Context { text: files, .. }]
            if title.contains("ambiente") && text.contains("era `a`") && files == "- /tmp/a.txt"), "{parts:?}");
        // Citar o título no meio do pedido não corta nada.
        let quoted = "o que é\n\nArquivos anexados (leia cada um):\n- x\n\nna tela?";
        assert_eq!(of(quoted, By::Human).0, quoted);
    }

    #[test]
    fn blocos_da_cli_viram_contexto_e_o_comando_digitado_volta() {
        let (text, parts, origin) = of("<bash-input> ls</bash-input><bash-stdout>a.rs</bash-stdout><bash-stderr></bash-stderr>", By::Human);
        assert_eq!((text.as_str(), origin), ("! ls", Some(MessageOrigin::User)));
        assert_eq!(parts, [context("Saída do comando", "a.rs")]);
        let (text, parts, _) = of("<system-reminder>\nx\n</system-reminder>\n\nfaça\n\n<system-reminder>y</system-reminder>", By::Human);
        assert_eq!((text.as_str(), parts.len()), ("faça", 2));
        assert_eq!(of("<system-reminder>x</system-reminder>", By::Unknown).2, Some(MessageOrigin::System));
        assert_eq!(of("<system-reminder>x</system-reminder>", By::Human).2, Some(MessageOrigin::User));
        let inline = "por que aparece <system-reminder>x</system-reminder> na tela?";
        assert_eq!(of(inline, By::Human), (inline.into(), vec![], Some(MessageOrigin::User)));
    }

    #[test]
    fn avisos_da_cli_e_de_outras_sessoes() {
        let (_, parts, origin) = of("<task-notification>\n<status>completed</status>\n<summary>Testes: ok</summary>\n</task-notification>", By::Cli);
        assert_eq!(parts, [MessagePart::Notice { kind: NoticeKind::Task, subject: "Testes: ok".into() }]);
        assert_eq!(origin, Some(MessageOrigin::System));
        let (text, parts, origin) = of("<relay from=\"coordinator\" session=\"s\">\nolhe\n</relay>", By::Cli);
        assert_eq!((text.as_str(), origin), ("", Some(MessageOrigin::Agent)));
        assert_eq!(parts, [agent_note("coordinator", "olhe", false, false)]);
    }

    #[test]
    fn a_marca_da_cli_que_a_pessoa_colou_continua_dela() {
        for pasted in ["<task-notification>\n<summary>Testes</summary>\n</task-notification>", "[Request interrupted by user]"] {
            assert_eq!(of(pasted, By::Human), (pasted.into(), vec![], Some(MessageOrigin::User)));
            assert_eq!(of(pasted, By::Unknown).2, Some(MessageOrigin::System));
        }
    }

    #[test]
    fn a_linha_com_varios_textos_junta_o_bloco_a_mensagem() {
        let found = messages([(0, "<system-reminder>x</system-reminder>"), (2, "faça"), (3, "  ")], &[1], By::Human);
        assert!(matches!(&found[..], [(2, ConversationKind::UserMessage { text, parts, origin: Some(MessageOrigin::User) })] if text == "faça" && parts.len() == 1));
        let found = messages([(0, "<system-reminder>x</system-reminder>")], &[1, 2], By::Human);
        assert!(matches!(&found[..], [(1, ConversationKind::UserMessage { text, parts, .. })] if text == "[imagem] [imagem]" && parts.len() == 1));
    }
}
