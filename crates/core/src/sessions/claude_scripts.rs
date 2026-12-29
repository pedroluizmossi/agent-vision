//! Os scripts do Code Mode do Claude Code, no histórico da sessão. O modelo escreve um script (a ferramenta `REPL`, com
//! uma descrição), e o que o usuário acompanha são as chamadas de dentro dele, que podem passar de cem. O stream da CLI
//! só traz as chamadas: a descrição sai daqui, e a conversa junta as chamadas de um script num passo com esse título.

use std::path::Path;

use serde_json::Value;

use super::{ConversationKind, read_tail};
use crate::adapters::claude_write_patch;

const SCRIPT_TOOL: &str = "REPL";
/// O script é gravado logo antes da primeira chamada: basta o fim do arquivo, que passa de cem megabytes numa conversa
/// longa com imagens.
const TAIL_BYTES: u64 = 2 * 1024 * 1024;
const MAX_TITLE: usize = 160;

fn title_of(call: &Value) -> Option<String> {
    let title = call["input"]["description"].as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then(|| title.chars().take(MAX_TITLE).collect())
}

/// O que faz o script da resposta `message`, lido do fim do histórico em `path`. `None`: sem descrição, ou a CLI ainda
/// não gravou a linha. Uma resposta com mais de um script fica com os títulos de todos.
pub(crate) fn script_title(path: &Path, message: &str) -> Option<String> {
    let has = |line: &[u8], text: &str| line.windows(text.len()).any(|part| part == text.as_bytes());
    let mut titles: Vec<String> = Vec::new();
    for line in read_tail(path, TAIL_BYTES).ok()?.split(|byte| *byte == b'\n') {
        if message.is_empty() || !has(line, message) || !has(line, SCRIPT_TOOL) {
            continue;
        }
        let Ok(row) = serde_json::from_slice::<Value>(line) else { continue };
        if row["type"] != "assistant" || row["message"]["id"] != message {
            continue;
        }
        for part in row["message"]["content"].as_array().into_iter().flatten() {
            if part["type"] == "tool_use" && part["name"] == SCRIPT_TOOL
                && let Some(title) = title_of(part)
                && !titles.contains(&title)
            {
                titles.push(title);
            }
        }
    }
    (!titles.is_empty()).then(|| titles.join(" · "))
}

/// O título de um script, antes das chamadas dele na conversa.
pub(super) fn script_of(part: &Value) -> Option<ConversationKind> {
    if part["type"] != "tool_use" || part["name"] != SCRIPT_TOOL {
        return None;
    }
    Some(ConversationKind::Script { id: part["id"].as_str()?.to_owned(), title: title_of(part)? })
}

/// Marca a chamada com o script dela: a linha de dentro do script aponta para ele em `ranByToolUseId`.
pub(super) fn with_script(kind: ConversationKind, row: &Value) -> ConversationKind {
    let ConversationKind::ToolCall { id, name, input, .. } = kind else { return kind };
    let script = if name == SCRIPT_TOOL {
        Some(id.clone())
    } else {
        row["ranByToolUseId"].as_str().filter(|_| row["isVirtual"] == true).map(str::to_owned)
    };
    ConversationKind::ToolCall { id, name, input, script }
}

pub(super) fn with_patch(kind: ConversationKind, row: &Value) -> ConversationKind {
    match kind {
        ConversationKind::ToolResult { id, output, is_error, .. } => {
            ConversationKind::ToolResult { id, output, is_error, patch: claude_write_patch(&row["toolUseResult"]) }
        }
        kind => kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AgentKind;

    /// Linhas reais (encurtadas) de uma sessão em Code Mode.
    const LOG: &str = r#"{"type":"assistant","sessionId":"s","timestamp":"2026-12-28T23:07:08.000Z","message":{"id":"msg_1","role":"assistant","content":[{"type":"tool_use","id":"toolu_01","name":"REPL","input":{"code":"await write(...)","description":"Merge counts\n and proposal"}}]}}
{"type":"assistant","sessionId":"s","timestamp":"2026-12-28T23:07:08.100Z","isVirtual":true,"ranByToolUseId":"toolu_01","message":{"id":"1aaf","role":"assistant","content":[{"type":"tool_use","id":"toolu_cc_1","name":"Write","input":{"file_path":"/p/AGENTS.md","content":"a\nb"}}]}}
{"type":"user","sessionId":"s","timestamp":"2026-12-28T23:07:08.200Z","isVirtual":true,"toolUseResult":{"type":"update","filePath":"/p/AGENTS.md","structuredPatch":[{"lines":[" a","-x","-y","+b","\\ No newline at end of file"]}]},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_cc_1","content":""}]}}
{"type":"api-request-blob","sessionId":"s","message":{"id":"msg_1","content":[{"type":"tool_use","name":"REPL","input":{"description":"outra"}}]}}
"#;

    #[test]
    fn as_chamadas_de_um_script_levam_o_titulo_dele_e_o_write_leva_o_diff() {
        let events = super::super::chunk_events(AgentKind::ClaudeCode, "s", LOG);
        let scripts: Vec<_> = events.iter().filter_map(|e| match e.kind() {
            ConversationKind::ToolCall { name, script, .. } => Some((name.as_str(), script.as_deref().unwrap())),
            ConversationKind::Script { id, title } => Some((title.as_str(), id.as_str())),
            _ => None,
        }).collect();
        assert_eq!(scripts, [("Merge counts and proposal", "toolu_01"), ("REPL", "toolu_01"), ("Write", "toolu_01")]);
        let patch = events.iter().find_map(|e| match e.kind() {
            ConversationKind::ToolResult { patch, .. } => patch.clone(),
            _ => None,
        }).unwrap();
        assert_eq!((patch.added, patch.removed, patch.diff.as_str()), (1, 2, " a\n-x\n-y\n+b"));
    }

    #[test]
    fn o_titulo_sai_da_resposta_que_escreveu_o_script() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("s.jsonl");
        std::fs::write(&path, LOG).unwrap();
        assert_eq!(script_title(&path, "msg_1").as_deref(), Some("Merge counts and proposal"));
        assert_eq!(script_title(&path, "msg_2"), None);
        assert_eq!(script_title(&path, ""), None);
    }
}
