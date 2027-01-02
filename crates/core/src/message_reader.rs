//! O leitor do texto colado: separa o que a pessoa escreveu do que o app e o daemon juntaram, no formato de [`crate::model::message`].
//!
//! - **É o único leitor desse texto.** O conversor do banco ([`crate::store`]) e a leitura das sessões das CLIs usam este mesmo código.
//! - **Nada some.** Um bloco só sai do texto se [`compose`] o refaz igual; o que não casa exatamente fica onde estava. Por isso
//!   `compose(read(x)) == x`, fora espaço nas pontas e entre os blocos. A exceção são os envelopes de outro agent, que cada CLI escreve
//!   de um jeito e aqui viram um só.
//! - **O texto pode ser de qualquer um.** Uma marca falsa só vira um cartão com o conteúdo à vista. Nada daqui executa, e a identidade de
//!   uma referência só serve para o usuário pedir a atualização.
//! - **A identidade só vale quando é certa** ([`identify`]): o prefixo de tarefa e o nome de projeto precisam ser únicos.

use uuid::Uuid;

use crate::model::message::{
    ANSWER_OPEN, COMMANDS_CLOSE, COMMANDS_OPEN, CONVERSATION_OPEN, DATA_INTRO, DATA_INTRO_EN, PluginItem, ReferenceItem, answer_head, commands_block,
    plugins_block, references_block,
};
use crate::model::{CommandResult, ContextRef, MessageOrigin, MessagePart, MessageReference, NoticeKind, PluginPart, ReferenceKind, ScreenKind};
#[cfg(doc)]
use crate::model::compose;

/// Uma mensagem separada.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    /// O que quem mandou escreveu.
    pub text: String,
    pub parts: Vec<MessagePart>,
    /// Quem as marcas provam que pediu.
    pub origin: Option<MessageOrigin>,
}

/// Separa a mensagem inteira, como a CLI a recebeu.
pub fn read(message: &str) -> Read {
    if let Some(notes) = agent_notes(message) {
        return Read { text: String::new(), parts: notes, origin: Some(MessageOrigin::Agent) };
    }
    let (mut text, mut parts) = tail(message);
    // O pedido a um bot leva a conversa depois do que o app já tinha juntado.
    if let Some((asked, conversation)) = split_conversation(text) {
        let (own, before) = tail(asked);
        parts.insert(0, conversation);
        parts.splice(0..0, before);
        text = own;
    }
    if let Some((asked, plan)) = split_plan(text) {
        parts.insert(0, plan);
        text = asked;
    }
    if let Some((answer, asked)) = split_answer(text) {
        parts.insert(0, asked);
        return Read { text: answer.to_owned(), parts, origin: None };
    }
    let notice = notice(text);
    let origin = notice.is_some().then_some(MessageOrigin::System);
    parts.splice(0..0, notice);
    Read { text: text.to_owned(), parts, origin }
}

/// O que se sabe do banco para achar a tarefa e o projeto de uma referência.
pub trait Known {
    /// A única tarefa cujo id começa com estes 8 hexadecimais.
    fn task(&self, prefix: &str) -> Option<Uuid>;
    /// O único projeto com este nome.
    fn project(&self, name: &str) -> Option<Uuid>;
}

/// Dá a identidade às referências que só o texto não basta para identificar.
pub fn identify(parts: &mut [MessagePart], known: &impl Known) {
    for part in parts {
        let MessagePart::Reference(reference) = part else { continue };
        if reference.target.is_some() {
            continue;
        }
        match reference.kind {
            ReferenceKind::Task | ReferenceKind::Chat => {
                let prefix = reference.text.split_once(' ').and_then(|(_, rest)| rest.get(..8));
                reference.target = prefix.and_then(|prefix| known.task(prefix)).map(|id| ContextRef::Task { id });
            }
            // O item de um plugin tem o mesmo jeito (`Rótulo · título`): só o nome de um projeto diz que é um arquivo.
            ReferenceKind::Other => {
                if let Some((name, path)) = reference.label.split_once(" · ")
                    && let Some(project_id) = known.project(name)
                {
                    (reference.target, reference.kind) = (Some(ContextRef::ProjectFile { project_id, path: path.to_owned() }), ReferenceKind::File);
                }
            }
            _ => {}
        }
    }
}

/// O que o usuário escreveu, sem os resultados de comandos do fim. Um pedido reenviado depois de uma falha leva o bloco dele e o dos
/// comandos executados desde então.
pub fn without_commands(message: &str) -> &str {
    let mut text = message;
    while let Some((before, _)) = split_commands(text) {
        text = before;
    }
    text
}

// ------------------------------------------------------------------------------------------------ os blocos do fim

/// Os blocos que fecham a mensagem. Os de comandos podem repetir; de cada um dos outros, só o último sai: o resto é do usuário.
fn tail(message: &str) -> (&str, Vec<MessagePart>) {
    let (mut text, mut parts) = (message, Vec::new());
    let (mut screen, mut references, mut plugins) = (false, false, false);
    loop {
        if let Some((before, results)) = split_commands(text) {
            parts.insert(0, MessagePart::Commands { results });
            text = before;
        } else if let Some((before, part)) = split_screen(text).filter(|_| !screen) {
            parts.insert(0, part);
            (text, screen) = (before, true);
        } else if let Some((before, found)) = split_references(text).filter(|_| !references) {
            parts.splice(0..0, found.into_iter().map(MessagePart::Reference));
            (text, references) = (before, true);
        } else if let Some((before, found)) = split_plugins(text).filter(|_| !plugins) {
            parts.splice(0..0, found.into_iter().map(MessagePart::Plugin));
            (text, plugins) = (before, true);
        } else {
            return (text, parts);
        }
    }
}

/// O que vem antes de `at`, se o bloco que começa ali abre a mensagem ou vem depois de uma linha em branco.
fn before_block(body: &str, at: usize) -> Option<&str> {
    if at == 0 { Some("") } else { body[..at].strip_suffix("\n\n") }
}

fn split_commands(text: &str) -> Option<(&str, Vec<CommandResult>)> {
    let body = text.trim_end();
    if !body.ends_with(COMMANDS_CLOSE) {
        return None;
    }
    let at = body.rfind(&format!("{COMMANDS_OPEN}\n"))?;
    let before = before_block(body, at)?;
    let block = body[at..].strip_suffix(COMMANDS_CLOSE)?;
    // A primeira linha é a marca; a segunda, a introdução.
    let json = block.splitn(3, '\n').nth(2)?;
    let results: Vec<CommandResult> = serde_json::from_str(json).ok()?;
    (!results.is_empty() && commands_block(&results) == body[at..]).then_some((before, results))
}

/// A linha da tela atual (ADR 0104), sozinha e no formato exato.
fn split_screen(text: &str) -> Option<(&str, MessagePart)> {
    let body = text.trim_end();
    let at = body.rfind('\n').map_or(0, |at| at + 1);
    let before = before_block(body, at)?;
    let line = &body[at..];
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    let (english, inner) = match inner.strip_prefix("Tela atual: ") {
        Some(rest) => (false, rest),
        None => (true, inner.strip_prefix("Current screen: ")?),
    };
    let (kind, label, target) = entity(inner, english).or_else(|| page(inner))?;
    Some((before, MessagePart::Screen { kind, label: label.to_owned(), target: target.to_owned(), line: line.to_owned() }))
}

/// Um nome que não traz aspas, colchetes nem quebra de linha.
fn plain_label(label: &str) -> bool {
    !label.contains(['“', '”', '"', '[', ']', '\n'])
}

/// `conversa “nome”, id abc`.
fn entity(inner: &str, english: bool) -> Option<(ScreenKind, &str, &str)> {
    let (task, project) = if english { ("conversation “", "project “") } else { ("conversa “", "projeto “") };
    let (kind, rest) = match inner.strip_prefix(task) {
        Some(rest) => (ScreenKind::Task, rest),
        None => (ScreenKind::Project, inner.strip_prefix(project)?),
    };
    let (label, id) = rest.split_once("”, id ")?;
    let valid = plain_label(label) && !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
    valid.then(|| (kind, label.trim(), id))
}

/// `Ao vivo (/live)`.
fn page(inner: &str) -> Option<(ScreenKind, &str, &str)> {
    let (label, path) = inner.strip_suffix(')')?.rsplit_once(" (")?;
    let valid = !label.is_empty() && plain_label(label) && path.starts_with('/') && !path.contains(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']'));
    valid.then_some((ScreenKind::Screen, label, path))
}

/// O bloco de dados que fecha o texto: o que vem antes, a introdução e o JSON, sozinho na última linha.
fn data_block(text: &str) -> Option<(&str, &str, &str)> {
    let body = text.trim_end();
    let json = body.rfind('\n')? + 1;
    if !body[json..].starts_with("[{") {
        return None;
    }
    let head = &body[..json - 1];
    let intro = [DATA_INTRO, DATA_INTRO_EN].into_iter().find(|intro| head.ends_with(intro))?;
    let at = head.len() - intro.len();
    Some((before_block(head, at)?, &body[at..json - 1], &body[json..]))
}

fn split_references(text: &str) -> Option<(&str, Vec<MessageReference>)> {
    let (before, intro, json) = data_block(text)?;
    let items: Vec<ReferenceItem> = serde_json::from_str(json).ok()?;
    let english = intro == DATA_INTRO_EN;
    if references_block(english, items.iter().map(|item| item.text.as_ref())) != format!("{intro}\n{json}") {
        return None;
    }
    Some((before, items.iter().map(|item| read_reference(&item.text, english)).collect()))
}

fn split_plugins(text: &str) -> Option<(&str, Vec<PluginPart>)> {
    let (before, intro, json) = data_block(text)?;
    let items: Vec<PluginItem> = serde_json::from_str(json).ok()?;
    let parts: Vec<PluginPart> = items.into_iter().map(|item| PluginPart {
        // O agent não lê o nome do plugin: fica o id.
        name: item.plugin.clone().into_owned(), plugin: item.plugin.into_owned(), title: item.title.into_owned(), text: item.text.into_owned(),
        url: item.url.map(Into::into), fields: item.fields.into_owned(),
    }).collect();
    (plugins_block(parts.iter()) == format!("{intro}\n{json}")).then_some((before, parts))
}

// ------------------------------------------------------------------------------------------------------ referências

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// O texto de uma referência, como o daemon o escreve (`project_context.rs`). Num formato desconhecido, a primeira linha é o nome.
pub fn read_reference(text: &str, english: bool) -> MessageReference {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let made = |kind, label: String, target| MessageReference {
        target, kind, label, text: text.to_owned(), url: None, source: None, fields: Vec::new(), lang: english.then(|| "en".to_owned()),
    };
    if let Some((number, title)) = first.strip_prefix("Pull request ").and_then(|rest| rest.split_once(": "))
        && digits(number) && !title.is_empty()
    {
        return made(ReferenceKind::Pull, format!("#{number} {title}"), number.parse().ok().map(|number| ContextRef::Pull { number }));
    }
    for (start, kind) in [("Chat ", ReferenceKind::Chat), ("Tarefa ", ReferenceKind::Task)] {
        if let Some((id, title)) = first.strip_prefix(start).and_then(|rest| rest.split_once(": "))
            && id.len() == 8 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) && !title.is_empty()
        {
            return made(kind, title.to_owned(), None);
        }
    }
    if first.starts_with("Git (") {
        return made(ReferenceKind::Git, String::new(), Some(ContextRef::Git));
    }
    let head = rest.split("\n\n").next().unwrap_or_default();
    let url = head.lines().filter_map(|line| line.strip_prefix("Endereço: ")).find(|url| url.len() > "https://".len() && url.starts_with("https://") && !url.contains(char::is_whitespace));
    if let (Some((id, source, title)), Some(url)) = (item_line(first), url) {
        let mark = if digits(id) { "#" } else { "" };
        return MessageReference { url: Some(url.to_owned()), source: Some(source.to_owned()), ..made(ReferenceKind::Item, format!("{mark}{id} {title}"), None) };
    }
    made(ReferenceKind::Other, first.to_owned(), None)
}

/// `Tipo 12 de Fonte: título`: o id, a fonte e o título.
fn item_line(line: &str) -> Option<(&str, &str, &str)> {
    line.match_indices(" de ").find_map(|(at, of)| {
        let (kind, id) = line[..at].rsplit_once(' ')?;
        let (source, title) = line[at + of.len()..].split_once(':')?;
        let title = title.strip_prefix(' ')?;
        (!kind.is_empty() && !id.is_empty() && !source.is_empty() && !title.is_empty()).then_some((id, source, title))
    })
}

// ---------------------------------------------------------------------------------- planejamento, conversa e pergunta

/// O começo das regras do planejamento, nos dois idiomas (`orch.template` do app).
const PLAN_OPENINGS: [&str; 2] = ["Propose an isolated plan for my approval.", "Proponha um plano isolado para minha aprovação."];

/// O nome do perfil que abre `text` (`profileInstruction` do app).
fn profile(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("Perfil de orquestração escolhido: \"")?;
    let line = rest.lines().next()?;
    line.match_indices("\" (id: ").find_map(|(at, mark)| {
        let (id, after) = line[at + mark.len()..].split_once(')')?;
        (at > 0 && !id.is_empty() && after.starts_with('.')).then(|| &line[..at])
    })
}

/// Só um parágrafo que começa exatamente assim: citar a frase no meio de um pedido não o corta.
fn split_plan(text: &str) -> Option<(&str, MessagePart)> {
    let starts = std::iter::once(0).chain(text.match_indices("\n\n").map(|(at, gap)| at + gap.len()));
    for at in starts {
        let rest = &text[at..];
        let profile = profile(rest).filter(|_| PLAN_OPENINGS.iter().any(|line| rest.contains(&format!("\n\n{line}"))));
        if profile.is_some() || PLAN_OPENINGS.iter().any(|line| rest.starts_with(line)) {
            return Some((text[..at].trim_end(), MessagePart::Plan { profile: profile.map(str::to_owned), text: rest.trim().to_owned() }));
        }
    }
    None
}

fn split_conversation(text: &str) -> Option<(&str, MessagePart)> {
    let at = text.find(&format!("\n\n{CONVERSATION_OPEN}"))?;
    let conversation = text[at + 2 + CONVERSATION_OPEN.len()..].trim();
    (!conversation.is_empty()).then(|| (&text[..at], MessagePart::Conversation { text: conversation.to_owned() }))
}

/// Aspas e parênteses fechados: sinal de que a pergunta acaba ali, e não no meio de um trecho entre aspas dela.
fn balanced(text: &str) -> bool {
    let mut open = 0;
    for c in text.chars() {
        match c {
            '(' => open += 1,
            ')' if open == 0 => return false,
            ')' => open -= 1,
            _ => {}
        }
    }
    open == 0 && text.matches('"').count().is_multiple_of(2)
}

/// A resposta e a pergunta. A pergunta também pode ter `"): `: vale o primeiro fim que a deixa com aspas e parênteses fechados.
fn split_answer(text: &str) -> Option<(&str, MessagePart)> {
    let (number, rest) = text.strip_prefix(ANSWER_OPEN)?.split_once(" (\"")?;
    let number: u32 = number.parse().ok().filter(|_| digits(number))?;
    let ends: Vec<usize> = rest.match_indices("\"): ").map(|(at, _)| at).collect();
    let end = *ends.iter().find(|at| balanced(&rest[..**at])).or(ends.first())?;
    let (question, answer) = (&rest[..end], &rest[end + 4..]);
    let exact = text.len() == answer_head(number, question).len() + answer.len();
    (!answer.is_empty() && exact).then(|| (answer, MessagePart::Answer { number, question: question.to_owned() }))
}

// --------------------------------------------------------------------------------------------------- avisos do daemon

/// O começo de todo aviso do daemon no lugar do usuário.
const MARK: &str = "[agent-vision] ";
const COORDINATION_MARK: &str = "[Aviso do agent-vision, não é uma mensagem do usuário]";
/// As retomadas: a mensagem inteira, também a do botão do app em inglês.
const RESUMED_EN: &str = "The previous run was interrupted (the orchestrator restarted). Continue from where you stopped.";

/// A retomada que o daemon ou o botão do app manda no lugar do usuário: a mensagem inteira e exata.
fn resumed(text: &str) -> Option<&'static str> {
    match text {
        crate::manager::RESUME_MESSAGE => Some("A execução anterior foi interrompida"),
        RESUMED_EN => Some("The previous run was interrupted"),
        crate::manager::LIMIT_MESSAGE => Some("O limite de uso do plano renovou"),
        _ => None,
    }
}

/// O aviso de retomada, se `text` é uma.
pub(crate) fn resumed_notice(text: &str) -> Option<MessagePart> {
    resumed(text).map(|subject| MessagePart::Notice { kind: NoticeKind::Resumed, subject: subject.to_owned() })
}

/// Como mostrar o aviso que o daemon escreveu no lugar do usuário. Uma frase nova dele cai no aviso comum, e não como do usuário.
pub(crate) fn notice(text: &str) -> Option<MessagePart> {
    let made = |kind, subject: &str| Some(MessagePart::Notice { kind, subject: subject.to_owned() });
    if let Some(resumed) = resumed_notice(text) {
        return Some(resumed);
    }
    if let Some(rest) = text.strip_prefix(COORDINATION_MARK) {
        let rest = rest.trim_start();
        return if rest.is_empty() { None } else { made(NoticeKind::Notice, first_sentence(rest)) };
    }
    let rest = text.strip_prefix(MARK)?;
    let line = rest.split('\n').next().filter(|line| !line.is_empty())?;
    let bare = |line: &'_ str| line.strip_suffix('.').filter(|bare| !bare.is_empty()).unwrap_or(line).len();
    for (start, kind) in [
        ("O usuário aprovou: ", NoticeKind::Approved),
        ("O usuário aprovou, mas a execução falhou: ", NoticeKind::ApprovedFailed),
        ("O pedido venceu sem resposta do usuário: ", NoticeKind::Expired),
        ("O pedido deixou de valer: ", NoticeKind::Expired),
    ] {
        if let Some(subject) = line.strip_prefix(start).filter(|subject| !subject.is_empty()) {
            return made(kind, &subject[..bare(subject)]);
        }
    }
    if let Some(subject) = line.strip_prefix("O usuário recusou: ") {
        let subject = subject.strip_suffix(" Não tente de novo sem ele pedir.").unwrap_or(subject);
        if let Some(subject) = subject.strip_suffix('.').filter(|subject| !subject.is_empty()) {
            return made(NoticeKind::Denied, subject);
        }
    }
    if let Some((number, subject)) = line.strip_prefix("O usuário ignorou a pergunta #").and_then(|rest| rest.split_once(": "))
        && digits(number) && !subject.is_empty()
    {
        return made(NoticeKind::Ignored, subject);
    }
    if line.starts_with("O usuário aprovou o plano desta conversa.") {
        return made(NoticeKind::Approved, "o plano desta conversa");
    }
    made(NoticeKind::Notice, first_sentence(rest))
}

/// A primeira frase, sem o ponto: até um ponto seguido de espaço, a quebra de linha ou o fim.
pub(crate) fn first_sentence(text: &str) -> &str {
    let end = text.char_indices().skip(1).find_map(|(at, c)| match c {
        '\n' => Some(at),
        '.' if text[at + 1..].chars().next().is_none_or(char::is_whitespace) => Some(at),
        _ => None,
    });
    &text[..end.unwrap_or(text.len())]
}

// ----------------------------------------------------------------------------------------- mensagens de outros agents

/// As marcas com que as CLIs e o daemon gravam a mensagem de outro agent, e o atributo com o nome dele: agent teams
/// (`teammate-message`) e sessões do Claude Code, o IRC do Oh My Pi e o envelope do daemon para o Codex.
const ENVELOPES: [(&str, &str); 4] =
    [("agent-message", "from"), ("teammate-message", "teammate_id"), ("cross-session-message", "from-name"), ("irc", "agent")];

struct Envelope<'a> {
    start: usize,
    end: usize,
    attributes: &'a str,
    body: &'a str,
}

fn envelopes<'a>(text: &'a str, tag: &str) -> Vec<Envelope<'a>> {
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let (mut found, mut from) = (Vec::new(), 0);
    while let Some(start) = text[from..].find(&open).map(|at| from + at) {
        let rest = &text[start + open.len()..];
        from = start + open.len();
        let Some(end) = rest.find('>') else { break };
        if !(end == 0 || rest.starts_with(char::is_whitespace)) {
            continue;
        }
        let inside = &rest[end + 1..];
        let Some(size) = inside.find(&close) else { break };
        let stop = start + open.len() + end + 1 + size + close.len();
        found.push(Envelope { start, end: stop, attributes: &rest[..end], body: inside[..size].trim() });
        from = stop;
    }
    found
}

/// Os avisos que as CLIs põem em volta das mensagens de agents.
fn wrapper(line: &str) -> bool {
    let inner = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']'));
    inner.is_some_and(|inner| !inner.contains(']'))
        || matches!(line, "Another Claude session sent a message" | "Another Claude session sent a message:" | "This came from another Claude session" | "This came from another Claude session.")
}

/// Há texto fora dos envelopes e dos avisos em volta deles: um pedido que só cita as marcas.
fn has_own_text(text: &str) -> bool {
    let mut rest = text.to_owned();
    for (tag, _) in ENVELOPES {
        let spans: Vec<_> = envelopes(&rest, tag).iter().map(|e| e.start..e.end).collect();
        spans.into_iter().rev().for_each(|span| rest.replace_range(span, "\n"));
    }
    rest.lines().map(str::trim).any(|line| !line.is_empty() && !wrapper(line))
}

fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let mark = format!("{name}=\"");
    attributes.match_indices(&mark).find_map(|(at, _)| {
        let spaced = attributes[..at].ends_with(char::is_whitespace);
        attributes[at + mark.len()..].split_once('"').map(|(value, _)| value).filter(|value| spaced && !value.is_empty())
    })
}

/// O caminho do Codex (`/root/eco`) vira o último pedaço (`eco`).
fn agent_name(name: &str) -> &str {
    if name.len() > 1 && name.starts_with('/') { name.rsplit('/').next().unwrap_or(name) } else { name }
}

/// O aviso de que um teammate ficou ocioso: o nome e o resumo do que ele fez.
fn idle(body: &str) -> Option<(Option<String>, String)> {
    let note: serde_json::Value = serde_json::from_str(body).ok().filter(|_| body.starts_with('{'))?;
    let said = |key: &str| note[key].as_str().map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned);
    (note["type"] == "idle_notification").then(|| (said("from"), said("result").or_else(|| said("summary")).unwrap_or_default()))
}

/// As mensagens de agents no texto, na ordem. `None`: o texto é do próprio usuário.
fn agent_notes(text: &str) -> Option<Vec<MessagePart>> {
    let note = |from: &str, body: &str, report, encrypted, idle| MessagePart::AgentNote { from: from.to_owned(), body: body.to_owned(), report, encrypted, idle };
    if text.starts_with("The coordinator sent a message") {
        let body = text.split_once('\n')?.1.trim();
        return (!body.is_empty()).then(|| vec![note("coordinator", body, false, false, false)]);
    }
    if !text.contains('<') || has_own_text(text) {
        return None;
    }
    let mut found = Vec::new();
    for (tag, name) in ENVELOPES {
        for envelope in envelopes(text, tag) {
            let from = agent_name(attribute(envelope.attributes, name).or_else(|| attribute(envelope.attributes, "from")).unwrap_or("?"));
            let encrypted = attribute(envelope.attributes, "encrypted") == Some("true");
            if let Some((who, summary)) = idle(envelope.body) {
                found.push((envelope.start, note(who.as_deref().unwrap_or(from), &summary, false, false, true)));
            } else if !envelope.body.is_empty() || encrypted {
                found.push((envelope.start, note(from, envelope.body, attribute(envelope.attributes, "kind") == Some("report"), encrypted, false)));
            }
        }
    }
    found.sort_by_key(|(at, _)| *at);
    (!found.is_empty()).then(|| found.into_iter().map(|(_, note)| note).collect())
}

#[cfg(test)]
mod tests;
