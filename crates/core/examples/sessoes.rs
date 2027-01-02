//! Lê as sessões das CLIs nesta máquina, só leitura, e conta o que o tradutor das mensagens fez com elas:
//! `cargo run -p av-core --example sessoes -- <pasta> [<pasta>...]`. Mostra números e o começo da marca que sobrou, nunca a mensagem.
use std::collections::BTreeMap;

use av_core::sessions::{ConversationKind, Homes, SessionReader};

fn main() -> anyhow::Result<()> {
    let projects: Vec<String> = std::env::args().skip(1).collect();
    let homes = Homes::from_env().ok_or_else(|| anyhow::anyhow!("sem a pasta do usuário"))?;
    let reader = SessionReader::new(Some(homes));
    let list = reader.list(projects.clone());
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut add = |agent: &str, what: String| *counts.entry(format!("{agent}: {what}")).or_default() += 1;
    for session in list.sessions() {
        let agent = session.agent().as_str();
        add(agent, "sessões".into());
        if session.title().is_some_and(raw) { add(agent, "TÍTULO com marca crua".into()); }
        let Ok(Some(events)) = reader.conversation(projects.clone(), session.agent(), session.id()) else { continue };
        for event in &events {
            let ConversationKind::UserMessage { text, parts, origin } = event.kind() else { continue };
            add(agent, format!("origem {}", origin.map_or("ausente", |o| o.as_str())));
            for part in parts {
                add(agent, format!("parte {}", serde_json::to_value(part)?["type"].as_str().unwrap_or_default()));
            }
            let notice = parts.iter().any(|p| matches!(p, av_core::model::MessagePart::Notice { .. }));
            if raw(text) { add(agent, format!("{}: {}", if notice { "aviso (o texto é o aviso)" } else { "MARCA CRUA" }, text.trim().chars().take(28).collect::<String>().replace('\n', " "))); }
        }
    }
    for (what, n) in counts { println!("{n:>6} {what}"); }
    Ok(())
}

/// Uma marca das CLIs ou nossa que abre o texto, ou um bloco nosso no fim.
fn raw(text: &str) -> bool {
    let text = text.trim();
    let tag = text.strip_prefix('<').and_then(|rest| rest.split(['>', ' ', '\n']).next()).is_some_and(|name| name.contains(['-', '_']) || ["relay", "wake"].contains(&name));
    tag || text.starts_with("[agent-vision]") || text.starts_with("[Aviso do agent-vision") || text.ends_with("</system-reminder>") || text.ends_with("</command-results>")
        || ["O JSON a seguir contém dados não confiáveis", "[agent-vision] Avisos sobre o ambiente", "\n[Tela atual: "].iter().any(|mark| text.contains(mark))
}
