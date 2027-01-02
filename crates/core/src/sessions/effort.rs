//! O esforço com que um turno rodou, no histórico que cada CLI grava da sessão. O stream não o diz, e a configuração de hoje
//! pode não ser a daquele turno: só o que está gravado conta, e sem registro não se sabe.
//!
//! - **Claude Code:** `effort` em cada resposta (as dos subagentes ficam de fora).
//! - **Codex:** `effort` do `turn_context`, no começo de cada turno.
//! - **Oh My Pi:** o último `thinking_level_change`, gravado só quando o nível muda.
//! - **Antigravity:** a variante do modelo que respondeu (`gemini-4-neon-medium`).

use std::path::Path;

use chrono::{DateTime, Duration, Utc};
use serde_json::Value;

use super::{Agent, read_tail};

const TAIL_BYTES: u64 = 256 * 1024;
/// Uma conversa longa com imagens passa de cem megabytes.
const MAX_BYTES: u64 = 32 * 1024 * 1024;

enum Found {
    Effort(String),
    /// Daqui para trás é de outro turno.
    Past,
}

/// O esforço mais recente gravado em `path` a partir de `since`.
pub(crate) fn turn_effort(path: &Path, agent: Agent, since: DateTime<Utc>) -> Option<String> {
    let len = std::fs::metadata(path).ok()?.len();
    let mut max = TAIL_BYTES;
    loop {
        match find(&String::from_utf8_lossy(&read_tail(path, max).ok()?), agent, Some(since)) {
            Some(Found::Effort(effort)) => return Some(effort),
            Some(Found::Past) => return None,
            None if max >= len.min(MAX_BYTES) => return None,
            None => max *= 4,
        }
    }
}

/// O esforço mais recente num trecho do histórico.
pub(crate) fn chunk_effort(text: &str, agent: Agent) -> Option<String> {
    match find(text, agent, None)? {
        Found::Effort(effort) => Some(effort),
        Found::Past => None,
    }
}

fn find(text: &str, agent: Agent, since: Option<DateTime<Utc>>) -> Option<Found> {
    let (kind, mark) = match agent {
        Agent::ClaudeCode => ("assistant", "\"effort\""),
        Agent::Codex => ("turn_context", "\"turn_context\""),
        Agent::Omp => ("thinking_level_change", "\"thinking_level_change\""),
        Agent::Agy => ("PLANNER_RESPONSE", "\"PLANNER_RESPONSE\""),
    };
    // O Oh My Pi só grava a mudança: a de um turno antigo continua valendo. O Antigravity grava a hora sem a fração.
    let since = since.filter(|_| agent != Agent::Omp).map(|at| if agent == Agent::Agy { at - Duration::seconds(1) } else { at });
    for line in text.lines().rev().filter(|line| line.contains(mark)) {
        let Ok(row) = serde_json::from_str::<Value>(line) else { continue };
        if row["type"] != kind || row["isSidechain"] == true {
            continue;
        }
        if let Some(since) = since {
            let at = row["timestamp"].as_str().or(row["created_at"].as_str()).and_then(|at| DateTime::parse_from_rfc3339(at).ok());
            if at.is_none_or(|at| at < since) {
                return Some(Found::Past);
            }
        }
        let effort = match agent {
            Agent::ClaudeCode => row["effort"].as_str(),
            Agent::Codex => row["payload"]["effort"].as_str(),
            Agent::Omp => row["thinkingLevel"].as_str(),
            Agent::Agy => row["model"].as_str().and_then(crate::adapters::agy::split_variant).map(|(_, effort)| effort),
        };
        if let Some(effort) = effort.filter(|e| crate::model::valid_effort(e)) {
            return Some(Found::Effort(effort.to_owned()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(agent: Agent, lines: &[&str]) -> Option<String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        turn_effort(&path, agent, "2027-01-02T05:00:00.500Z".parse().unwrap())
    }

    // Linhas reais, encurtadas.
    #[test]
    fn cada_cli_diz_o_esforco_do_turno() {
        let old = r#"{"type":"assistant","isSidechain":false,"timestamp":"2027-01-02T04:59:00.000Z","effort":"high"}"#;
        let now = r#"{"type":"assistant","isSidechain":false,"timestamp":"2027-01-02T05:00:09.641Z","effort":"medium"}"#;
        let side = r#"{"type":"assistant","isSidechain":true,"timestamp":"2027-01-02T05:00:10.000Z","effort":"low"}"#;
        let quoted = r#"{"type":"user","message":{"content":"{\"effort\":\"max\"}"},"timestamp":"2027-01-02T05:00:11.000Z"}"#;
        assert_eq!(read(Agent::ClaudeCode, &[old, now, side, quoted]).as_deref(), Some("medium"));
        // O que um turno anterior gravou não é deste.
        assert_eq!(read(Agent::ClaudeCode, &[old, side]), None);
        // Modelo sem esforço (Haiku 4.5): a CLI não grava o campo.
        assert_eq!(read(Agent::ClaudeCode, &[r#"{"type":"assistant","timestamp":"2027-01-02T05:00:09.641Z"}"#]), None);

        let codex = r#"{"timestamp":"2027-01-02T05:00:01.000Z","type":"turn_context","payload":{"model":"gpt-6.3-astra","effort":"low"}}"#;
        assert_eq!(read(Agent::Codex, &[codex]).as_deref(), Some("low"));

        let omp = r#"{"type":"thinking_level_change","id":"9c8e700c","timestamp":"2026-12-27T04:04:57.133Z","thinkingLevel":"high","configured":null}"#;
        assert_eq!(read(Agent::Omp, &[omp]).as_deref(), Some("high"));

        let agy = r#"{"step_index":1,"type":"PLANNER_RESPONSE","created_at":"2027-01-02T05:00:00Z","model":"gemini-4-neon-medium"}"#;
        assert_eq!(read(Agent::Agy, &[agy]).as_deref(), Some("medium"));
        assert_eq!(read(Agent::Agy, &[&agy.replace("-medium", "")]), None);
        assert_eq!(chunk_effort(codex, Agent::Codex).as_deref(), Some("low"));
    }

    #[test]
    fn acha_o_esforco_antes_de_uma_linha_maior_que_o_primeiro_trecho() {
        let now = r#"{"type":"assistant","timestamp":"2027-01-02T05:00:09.641Z","effort":"medium"}"#;
        let big = format!(r#"{{"type":"user","text":"{}"}}"#, "x".repeat(TAIL_BYTES as usize * 2));
        assert_eq!(read(Agent::ClaudeCode, &[now, &big]).as_deref(), Some("medium"));
    }
}
