//! Os pedidos à sessão viva que não são um turno (ADR 0059): ver os servidores MCP, o que ocupa o contexto, perguntar em
//! paralelo, voltar a uma mensagem e ramificar. Aqui só o protocolo de cada CLI, puro: a linha que pede e a leitura da resposta. Quem ordena os
//! passos, segura as travas e grava é `manager/session_ops.rs`.
//!
//! Formatos conferidos com as CLIs de verdade: Claude Code 2.1.357, Codex 0.179.0, Oh My Pi 19.8.6 e Antigravity 1.6.3.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::AgentKind;
use crate::turn_context::{ContextGroup, ContextPart};

/// O estado de um servidor MCP na sessão da CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum McpState {
    Connected,
    Connecting,
    Failed,
    NeedsLogin,
    Disabled,
}

/// Um servidor MCP que a CLI carregou: os do usuário, os da conta e o do agent-vision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct McpServer {
    pub name: String,
    pub state: McpState,
    /// Por que não conectou, nas palavras da CLI, sem segredos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    /// Quantas ferramentas ele oferece, quando a CLI diz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tools: Option<u32>,
}

/// Uma mensagem do usuário, para achá-la na conversa da CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    /// O id com que ela foi mandada (`EventKind::UserMessage.message_id`).
    pub message_id: Option<String>,
    pub text: String,
    /// Quantas mensagens vieram depois dela, para desempatar duas com o mesmo texto.
    pub later: usize,
    /// O id da última mensagem da conversa.
    pub last_id: Option<String>,
}

/// A resposta a um pedido, se esta linha for uma: o id e o que veio.
pub(crate) fn reply(agent: AgentKind, v: &Value) -> Option<(String, Result<Value, String>)> {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let failed = |v: &Value| text(v).or_else(|| text(&v["message"])).unwrap_or_else(|| "a CLI recusou o pedido".into());
    match agent {
        AgentKind::ClaudeCode if v["type"] == "control_response" => {
            let r = &v["response"];
            let outcome = if r["subtype"] == "success" { Ok(r["response"].clone()) } else { Err(failed(&r["error"])) };
            Some((text(&r["request_id"])?, outcome))
        }
        AgentKind::Codex if v.get("method").is_none() => {
            let outcome = match v.get("error") {
                Some(error) => Err(failed(error)),
                None => Ok(v["result"].clone()),
            };
            Some((text(&v["id"])?, outcome))
        }
        AgentKind::Omp if v["type"] == "response" => {
            let outcome = if v["success"] == true { Ok(v["data"].clone()) } else { Err(failed(&v["error"])) };
            Some((text(&v["id"])?, outcome))
        }
        AgentKind::Agy if v["hub"]["type"] == "response" => {
            let hub = &v["hub"];
            let outcome = if hub["error"].is_null() { Ok(hub["data"].clone()) } else { Err(failed(&hub["error"])) };
            Some((text(&hub["id"])?, outcome))
        }
        _ => None,
    }
}

fn claude(id: &str, request: Value) -> String {
    json!({ "type": "control_request", "request_id": id, "request": request }).to_string()
}

fn codex(id: &str, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

/// Um pedido à ponte do Antigravity (`av agy-hub`).
fn hub(id: &str, kind: &str, mut rest: Value) -> String {
    rest["type"] = json!(kind);
    rest["id"] = json!(id);
    rest.to_string()
}

// ---------------------------------------------------------------------------------------- servidores MCP

/// `None`: a CLI não diz se um servidor conectou (o Oh My Pi só diz quais estão ligados).
pub(crate) fn mcp_line(agent: AgentKind, id: &str, thread: Option<&str>) -> Option<String> {
    match agent {
        AgentKind::ClaudeCode => Some(claude(id, json!({ "subtype": "mcp_status" }))),
        AgentKind::Codex => Some(codex(id, "mcpServerStatus/list", json!({ "threadId": thread?, "detail": "toolsAndAuthOnly" }))),
        AgentKind::Agy => Some(hub(id, "mcp", json!({}))),
        AgentKind::Omp => None,
    }
}

pub(crate) fn mcp_servers(agent: AgentKind, v: &Value) -> Vec<McpServer> {
    let list = match agent {
        AgentKind::ClaudeCode => &v["mcpServers"],
        AgentKind::Codex => &v["data"],
        AgentKind::Agy => &v["states"],
        AgentKind::Omp => &Value::Null,
    };
    let count = |v: &Value| v.as_array().map(Vec::len).or_else(|| v.as_object().map(serde_json::Map::len)).and_then(|n| u32::try_from(n).ok());
    let read = |s: &Value| {
        let (name, status, error) = match agent {
            AgentKind::Codex => (&s["name"], &s["runtimeStatus"], &s["toolsError"]),
            AgentKind::Agy => (&s["spec"]["serverName"], &s["status"], &s["error"]),
            _ => (&s["name"], &s["status"], &s["error"]),
        };
        let error = error.as_str().map(str::trim).filter(|e| !e.is_empty());
        let state = match status.as_str().unwrap_or_default() {
            "connected" | "MCP_SERVER_STATUS_READY" => McpState::Connected,
            "needs-auth" | "needsAuth" | "needs_auth" => McpState::NeedsLogin,
            "disabled" | "MCP_SERVER_STATUS_DISABLED_BY_ADMIN" => McpState::Disabled,
            "failed" | "error" | "MCP_SERVER_STATUS_ERROR" => McpState::Failed,
            _ if error.is_some() => McpState::Failed,
            _ => McpState::Connecting,
        };
        Some(McpServer {
            name: name.as_str()?.to_owned(),
            // O motivo pode trazer um endereço ou um cabeçalho com segredo.
            error: error.filter(|_| state != McpState::Connected).map(|e| crate::redaction::redact(e).chars().take(400).collect()),
            tools: count(&s["tools"]).filter(|_| state == McpState::Connected),
            state,
        })
    };
    let mut servers: Vec<McpServer> = list.as_array().into_iter().flatten().filter_map(read).collect();
    // O que pede atenção vem primeiro.
    let rank = |s: &McpServer| match s.state {
        McpState::Failed => 0,
        McpState::NeedsLogin => 1,
        McpState::Connecting => 2,
        McpState::Connected => 3,
        McpState::Disabled => 4,
    };
    servers.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    servers
}

// ---------------------------------------------------------------------------------------- composição do contexto

/// O pedido do que ocupa o contexto, que nenhuma CLI responde chamando o modelo. `None`: a CLI não tem um (o Codex só conta
/// os totais).
///
/// No Claude Code, `summary` faz a conta na máquina (42 ms com 276 mil tokens de conversa na 2.1.358); `full` leva até 0,7 s
/// e muda pouco os números.
pub(crate) fn context_line(agent: AgentKind, id: &str) -> Option<String> {
    match agent {
        AgentKind::ClaudeCode => Some(claude(id, json!({ "subtype": "get_context_usage", "detail": "summary" }))),
        AgentKind::Omp => Some(json!({ "id": id, "type": "get_context_breakdown" }).to_string()),
        AgentKind::Agy => Some(hub(id, "context", json!({}))),
        AgentKind::Codex => None,
    }
}

/// Os grupos que ocupam o contexto, sem os vazios. `None` se a resposta não traz nenhum.
pub(crate) fn context_groups(agent: AgentKind, v: &Value) -> Option<Vec<ContextGroup>> {
    // O protobuf manda número de 64 bits como texto.
    let number = |v: &Value| v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0);
    let items = |list: &Value, name: &str, tokens: &str| -> Vec<(String, u64)> {
        list.as_array().into_iter().flatten().filter_map(|i| Some((i[name].as_str()?.to_owned(), number(&i[tokens])))).collect()
    };
    let read = |g: &Value| {
        let (id, name, tokens) = match agent {
            AgentKind::ClaudeCode => (&g["id"], &g["name"], &g["tokens"]),
            AgentKind::Omp => (&g["id"], &g["label"], &g["tokens"]),
            AgentKind::Agy => (&g["type"], &g["name"], &g["numTokens"]),
            AgentKind::Codex => return None,
        };
        let id = id.as_str().or(name.as_str())?;
        let list = match (agent, ContextPart::of(id)) {
            (AgentKind::Agy, _) => items(&g["children"], "name", "numTokens"),
            (AgentKind::ClaudeCode, ContextPart::Skills) => items(&v["skills"]["skillFrontmatter"], "name", "tokens"),
            (AgentKind::ClaudeCode, ContextPart::Memory) => items(&v["memoryFiles"], "path", "tokens"),
            (AgentKind::ClaudeCode, ContextPart::Subagents) => items(&v["agents"], "agentType", "tokens"),
            (AgentKind::ClaudeCode, ContextPart::Mcp) if id == "mcp_instructions" => items(&v["mcpInstructions"], "serverName", "tokens"),
            (AgentKind::ClaudeCode, ContextPart::Mcp) => {
                // A que a CLI só carrega sob demanda não ocupa o contexto.
                let loaded: Vec<Value> = v["mcpTools"].as_array().into_iter().flatten().filter(|t| t["isLoaded"] != false).cloned().collect();
                items(&json!(loaded), "name", "tokens")
            }
            _ => Vec::new(),
        };
        Some(ContextGroup::new(id, name.as_str().unwrap_or(id), number(tokens), list))
    };
    let list = match agent {
        AgentKind::Agy => &v["groups"],
        _ => &v["categories"],
    };
    // No Claude Code a lista também traz o espaço livre, a reserva para compactar e o que só se carrega sob demanda.
    let used = |g: &&Value| agent != AgentKind::ClaudeCode || g["kind"] == "used";
    let groups: Vec<ContextGroup> = list.as_array().into_iter().flatten().filter(used).filter_map(read).filter(|g| g.tokens > 0).collect();
    (!groups.is_empty()).then_some(groups)
}

// ---------------------------------------------------------------------------------------- pergunta paralela

/// O texto que vai na cópia da conversa, nas CLIs sem um pedido próprio de pergunta paralela.
pub(crate) fn side_prompt(question: &str) -> String {
    format!(
        "Pergunta à parte do usuário, enquanto o trabalho principal segue noutra conversa. Responda só com o que você já sabe \
         desta conversa e lendo arquivos se precisar. Não mude nada nem continue o trabalho.\n\n{question}"
    )
}

/// O pedido único da CLI que responde sozinho: o do Claude Code e o da ponte do Antigravity.
pub(crate) fn side_line(agent: AgentKind, id: &str, question: &str) -> Option<String> {
    match agent {
        AgentKind::ClaudeCode => Some(claude(id, json!({ "subtype": "side_question", "question": question }))),
        AgentKind::Agy => Some(hub(id, "side", json!({ "text": side_prompt(question) }))),
        AgentKind::Codex | AgentKind::Omp => None,
    }
}

pub(crate) fn side_answer(v: &Value) -> Option<String> {
    v["response"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned)
}

/// Uma cópia da thread do Codex só para a pergunta: não vai para o disco e só lê.
pub(crate) fn codex_side_fork(id: &str, thread: &str) -> String {
    codex(id, "thread/fork", json!({
        "threadId": thread, "ephemeral": true, "excludeTurns": true, "sandbox": "read-only", "approvalPolicy": "never",
    }))
}

pub(crate) fn codex_side_turn(id: &str, thread: &str, question: &str) -> String {
    codex(id, "turn/start", json!({ "threadId": thread, "input": [{ "type": "text", "text": side_prompt(question) }] }))
}

/// O que um aviso da cópia diz da resposta: o texto até aqui, ou o fim do turno dela.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CodexSide {
    Text(String),
    Done(Result<(), String>),
}

pub(crate) fn codex_side_event(v: &Value) -> Option<CodexSide> {
    let p = &v["params"];
    match v["method"].as_str()? {
        "item/completed" if p["item"]["type"] == "agentMessage" => p["item"]["text"].as_str().map(|t| CodexSide::Text(t.to_owned())),
        "turn/completed" if p["turn"]["status"] == "completed" => Some(CodexSide::Done(Ok(()))),
        "turn/completed" => Some(CodexSide::Done(Err(p["turn"]["error"]["message"].as_str().unwrap_or("o Codex não terminou a resposta").to_owned()))),
        _ => None,
    }
}

/// O id da thread de uma resposta que a traz (`thread/fork`).
pub(crate) fn codex_thread(v: &Value) -> Option<String> {
    v["thread"]["id"].as_str().map(str::to_owned)
}

/// A thread de que fala um aviso do Codex. Um pedido (com `id`) fica de fora: quem acompanha a thread só lê, e ninguém o
/// responderia.
pub(crate) fn codex_thread_of(v: &Value) -> Option<&str> {
    v["params"]["threadId"].as_str().filter(|_| v.get("id").is_none())
}

// ---------------------------------------------------------------------------------------- voltar

/// O que a CLI precisa contar antes de voltar, para achar a mensagem. `None`: ela é achada pelo id que o daemon mandou.
pub(crate) fn locate_line(agent: AgentKind, id: &str, thread: Option<&str>) -> Option<String> {
    match agent {
        AgentKind::Codex => Some(codex(id, "thread/turns/list", json!({ "threadId": thread?, "limit": 200 }))),
        AgentKind::Omp => Some(omp_entries_line(id)),
        AgentKind::Agy => Some(hub(id, "messages", json!({}))),
        AgentKind::ClaudeCode => None,
    }
}

pub(crate) fn omp_entries_line(id: &str) -> String {
    json!({ "id": id, "type": "get_entries" }).to_string()
}

/// A última entrada da conversa do Oh My Pi.
pub(crate) fn omp_leaf(listed: &Value) -> Option<Value> {
    Some(listed["leafId"].clone()).filter(Value::is_string)
}

/// As mensagens do usuário na conversa atual do Oh My Pi, cada uma com a entrada anterior a ela (`before`). As entradas
/// formam uma árvore: vale só o caminho até a folha.
fn omp_messages(listed: &Value) -> Value {
    let entries: std::collections::HashMap<&str, &Value> =
        listed["entries"].as_array().into_iter().flatten().filter_map(|e| Some((e["id"].as_str()?, e))).collect();
    let mut found = Vec::new();
    let mut at = listed["leafId"].as_str();
    // O teto é contra um laço nos `parentId`.
    for _ in 0..=entries.len() {
        let Some(entry) = at.and_then(|id| entries.get(id)) else { break };
        if entry["type"] == "message" && entry["message"]["role"] == "user" {
            let content = &entry["message"]["content"];
            let text = content.as_str().map(str::to_owned).unwrap_or_else(|| {
                content.as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("")
            });
            found.push(json!({ "text": text, "before": entry["parentId"] }));
        }
        at = entry["parentId"].as_str();
    }
    found.reverse();
    Value::Array(found)
}

/// A mensagem na conversa da CLI: o `uuid` no Claude Code, o turno no Codex, a entrada anterior no Oh My Pi e o passo no
/// Antigravity.
pub(crate) fn locate(agent: AgentKind, listed: &Value, target: &Target) -> Option<Value> {
    match agent {
        AgentKind::ClaudeCode => target.message_id.clone().map(Value::String),
        AgentKind::Codex => {
            let wanted = target.message_id.as_deref()?;
            let turn = listed["data"].as_array()?.iter().find(|t| t["items"].as_array().into_iter().flatten().any(|i| i["clientId"] == wanted))?;
            // Uma mensagem do meio do turno não abre um: voltar ali tiraria também a que o abriu.
            let opens = turn["items"].as_array()?.iter().find(|i| i["type"] == "userMessage")?["clientId"] == wanted;
            opens.then(|| turn["id"].clone())
        }
        AgentKind::Omp => by_text(&omp_messages(listed), target, "before"),
        AgentKind::Agy => by_text(&listed["messages"], target, "step"),
    }
}

/// A mensagem pelo texto. Com o mesmo texto mais de uma vez, a que tem o mesmo tanto de mensagens depois dela.
fn by_text(list: &Value, target: &Target, key: &str) -> Option<Value> {
    let list = list.as_array()?;
    // A CLI guarda o texto com o que o daemon pôs em volta (os anexos no fim).
    // Os espaços não contam: a mensagem de antes das partes foi com os que havia entre o texto e os blocos.
    let flat = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let wanted = target.text.trim();
    let wanted_flat = flat(wanted);
    let sent = |t: &str| {
        let t = t.trim();
        let t = t.strip_prefix(super::omp::NOT_COMMAND).filter(|_| wanted.starts_with('/')).unwrap_or(t);
        let same = |t: &str| {
            let t = flat(t);
            t == wanted_flat || (!wanted_flat.is_empty() && t.starts_with(&wanted_flat))
        };
        same(t) || same(crate::model::MessageAuthor::untold(t))
    };
    let found: Vec<usize> = (0..list.len()).filter(|i| list[*i]["text"].as_str().is_some_and(sent)).collect();
    let at = match found.as_slice() {
        [] => return None,
        [one] => *one,
        many => *many.iter().find(|i| list.len() - 1 - **i == target.later)?,
    };
    // A primeira mensagem abre a conversa: antes dela não há para onde voltar.
    (at > 0).then(|| list[at][key].clone())
}

/// O que voltar mudaria nos arquivos. `None`: a CLI não volta arquivos.
pub(crate) fn rewind_preview_line(agent: AgentKind, id: &str, at: &Value) -> Option<String> {
    match agent {
        AgentKind::ClaudeCode => Some(claude(id, json!({ "subtype": "rewind_files", "user_message_id": at, "dry_run": true }))),
        AgentKind::Agy => Some(hub(id, "revert_preview", json!({ "step": at }))),
        AgentKind::Codex | AgentKind::Omp => None,
    }
}

/// Os arquivos que voltariam. `Err`: a CLI não tem como voltá-los nesta mensagem.
pub(crate) fn rewind_files(v: &Value) -> Result<Vec<String>, String> {
    if v["canRewind"] == false {
        return Err(v["error"].as_str().unwrap_or("a CLI não guardou os arquivos desta mensagem").to_owned());
    }
    Ok(v["filesChanged"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(str::to_owned)).collect())
}

/// Volta os arquivos num pedido à parte. `None`: vão junto da conversa ([`rewind_line`]), ou a CLI não os volta.
pub(crate) fn rewind_files_line(agent: AgentKind, id: &str, at: &Value) -> Option<String> {
    (agent == AgentKind::ClaudeCode).then(|| claude(id, json!({ "subtype": "rewind_files", "user_message_id": at })))
}

/// Tira da conversa a mensagem `at` e tudo o que veio depois.
pub(crate) fn rewind_line(agent: AgentKind, id: &str, thread: Option<&str>, at: &Value, target: &Target, files: bool) -> Option<String> {
    Some(match agent {
        AgentKind::ClaudeCode => {
            let mut request = json!({ "subtype": "rewind_conversation", "target_message_uuid": at });
            if let Some(last) = &target.last_id {
                request["last_seen_user_message_uuid"] = json!(last);
            }
            claude(id, request)
        }
        AgentKind::Codex => codex(id, "thread/revert", json!({ "threadId": thread?, "beforeTurnId": at })),
        // O `navigate_tree` volta só no processo aberto: reaberta, a sessão traz tudo de novo (conferido com o 19.8.6). O
        // `fork` grava uma sessão nova até a entrada anterior à mensagem, e a tarefa passa para ela.
        AgentKind::Omp => omp_fork_line(id, at),
        AgentKind::Agy => hub(id, "revert", json!({ "step": at, "files": files })),
    })
}

/// A CLI voltou mesmo, ou por que não.
pub(crate) fn rewound(agent: AgentKind, v: &Value) -> Result<(), String> {
    match agent {
        AgentKind::ClaudeCode if v["rewound"] != true => Err(v["error"].as_str().unwrap_or("o Claude Code não voltou a conversa").to_owned()),
        AgentKind::Omp if v["cancelled"] == true => Err("o Oh My Pi cancelou a volta".into()),
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------------------------------- ramificar

/// Copia a conversa até a entrada `at`, inclusive, para uma sessão nova, e o processo passa para ela.
pub(crate) fn omp_fork_line(id: &str, at: &Value) -> String {
    json!({ "id": id, "type": "fork", "entryId": at }).to_string()
}

pub(crate) fn omp_state_line(id: &str) -> String {
    super::omp::live_get_state(id)
}

/// Copia a conversa inteira para uma sessão nova. `None`: a cópia sai na abertura da CLI (`Turn.fork`, no Claude Code) ou em
/// dois passos ([`omp_fork_line`]).
pub(crate) fn fork_line(agent: AgentKind, id: &str, thread: Option<&str>) -> Option<String> {
    match agent {
        AgentKind::Codex => Some(codex(id, "thread/fork", json!({ "threadId": thread?, "excludeTurns": true }))),
        AgentKind::Agy => Some(hub(id, "fork", json!({}))),
        AgentKind::ClaudeCode | AgentKind::Omp => None,
    }
}

pub(crate) fn forked(agent: AgentKind, v: &Value) -> Option<String> {
    match agent {
        AgentKind::Codex => codex_thread(v),
        AgentKind::Agy => v["session"].as_str().map(str::to_owned),
        AgentKind::Omp => v["sessionId"].as_str().map(str::to_owned),
        AgentKind::ClaudeCode => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: Option<&str>, text: &str, later: usize) -> Target {
        Target { message_id: id.map(Into::into), text: text.into(), later, last_id: None }
    }

    #[test]
    fn servidores_mcp_das_tres_clis_viram_a_mesma_lista_com_o_que_falhou_na_frente() {
        let claude = json!({ "mcpServers": [
            { "name": "ok", "status": "connected", "tools": [{}, {}] },
            { "name": "login", "status": "needs-auth" },
            { "name": "caiu", "status": "failed", "error": "connection timed out" },
        ] });
        let codex = json!({ "data": [
            { "name": "ok", "runtimeStatus": "connected", "tools": { "a": {}, "b": {} }, "toolsError": null },
            { "name": "login", "runtimeStatus": "needsAuth", "tools": {} },
            { "name": "caiu", "runtimeStatus": "failed", "tools": {}, "toolsError": "connection timed out" },
        ] });
        let agy = json!({ "states": [
            { "spec": { "serverName": "ok" }, "status": "MCP_SERVER_STATUS_READY", "tools": [{}, {}] },
            { "spec": { "serverName": "caiu" }, "status": "MCP_SERVER_STATUS_ERROR", "error": "connection timed out" },
        ] });
        for (agent, answer) in [(AgentKind::ClaudeCode, claude), (AgentKind::Codex, codex), (AgentKind::Agy, agy)] {
            let servers = mcp_servers(agent, &answer);
            assert_eq!((servers[0].name.as_str(), servers[0].state, servers[0].error.as_deref()), ("caiu", McpState::Failed, Some("connection timed out")), "{agent:?}");
            let last = servers.last().unwrap();
            assert_eq!((last.name.as_str(), last.state, last.tools), ("ok", McpState::Connected, Some(2)), "{agent:?}");
        }
    }

    #[test]
    fn composicao_real_de_cada_cli_vira_os_mesmos_grupos() {
        let read = |agent: AgentKind, line: &str| {
            let (_, answer) = reply(agent, &serde_json::from_str(line).unwrap()).unwrap();
            context_groups(agent, &answer.unwrap()).unwrap()
        };
        let short = |groups: &[ContextGroup]| groups.iter().map(|g| (g.kind, g.name.clone(), g.tokens, g.items.len())).collect::<Vec<_>>();
        use ContextPart::*;
        let row = |kind, name: &str, tokens, items| (kind, name.to_owned(), tokens, items);

        // Claude Code 2.1.358: o espaço livre, a reserva e as ferramentas sob demanda ficam de fora, e a soma é o total dela.
        let claude = read(AgentKind::ClaudeCode, include_str!("fixtures/claude_context.jsonl"));
        assert_eq!(short(&claude), [row(SystemPrompt, "System prompt", 3622, 0), row(Tools, "System tools", 11959, 0),
            row(Mcp, "MCP server instructions", 1737, 1), row(Skills, "Skills", 5943, 3), row(Messages, "Messages", 552, 0)]);
        assert_eq!(claude.iter().map(|g| g.tokens).sum::<u64>(), 23_813);

        // Oh My Pi 19.9.1.
        let omp = read(AgentKind::Omp, include_str!("fixtures/omp_context.jsonl"));
        assert_eq!(short(&omp), [row(SystemPrompt, "System Prompt", 5781, 0), row(Skills, "Skills", 2961, 0), row(Tools, "Built-in Tools", 5829, 0),
            row(Messages, "User / Developer Messages", 435, 0), row(Messages, "Assistant Messages", 1, 0), row(Messages, "Assistant Thinking", 32, 0),
            row(Messages, "Tool Calls", 8, 0), row(Messages, "Tool Output", 2, 0)]);

        // Antigravity 1.6.7, pela ponte.
        let agy = read(AgentKind::Agy, include_str!("fixtures/agy_context.jsonl"));
        assert_eq!(short(&agy), [row(SystemPrompt, "System Prompt", 4329, 10), row(Mcp, "Mcp Tools", 2396, 1), row(Subagents, "Subagents", 1737, 1),
            row(Skills, "Skills", 7218, 1), row(Plugins, "Plugins", 1632, 1), row(Tools, "Tools", 12855, 21), row(Messages, "Chat Messages", 1388, 6)]);
        assert_eq!((agy[5].items[0].name.as_str(), agy[5].items[0].tokens), ("read_file", 2800), "os maiores primeiro");

        assert_eq!(ContextPart::of("TOKEN_TYPE_RULES"), Memory);
        assert_eq!(ContextPart::of("instruction-files"), Memory);
        assert_eq!(ContextPart::of("TOKEN_TYPE_FLOWS"), Other);
        // A ponte sem nenhuma chamada ao modelo ainda, e a CLI que não tem o pedido.
        assert_eq!(context_groups(AgentKind::Agy, &json!({})), None);
        assert_eq!(context_line(AgentKind::Codex, "q"), None);
    }

    #[test]
    fn resposta_so_conta_na_linha_de_resposta_de_cada_cli() {
        let lines = [
            (AgentKind::ClaudeCode, json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "q", "response": { "a": 1 } } })),
            (AgentKind::Codex, json!({ "id": "q", "result": { "a": 1 } })),
            (AgentKind::Omp, json!({ "type": "response", "id": "q", "success": true, "data": { "a": 1 } })),
            (AgentKind::Agy, json!({ "event": "hub", "hub": { "type": "response", "id": "q", "data": { "a": 1 } } })),
        ];
        for (agent, line) in lines {
            assert_eq!(reply(agent, &line), Some(("q".into(), Ok(json!({ "a": 1 })))), "{agent:?}");
        }
        assert_eq!(reply(AgentKind::Codex, &json!({ "id": "q", "error": { "message": "não" } })), Some(("q".into(), Err("não".into()))));
        // Um pedido do Codex ao host também tem `id`.
        assert_eq!(reply(AgentKind::Codex, &json!({ "id": "q", "method": "item/tool/requestUserInput" })), None);
        assert_eq!(codex_thread_of(&json!({ "id": 0, "method": "item/tool/requestUserInput", "params": { "threadId": "t" } })), None);
        assert_eq!(codex_thread_of(&json!({ "method": "turn/started", "params": { "threadId": "t" } })), Some("t"));
    }

    #[test]
    fn mensagem_repetida_e_achada_pela_posicao_e_a_primeira_nao_volta() {
        let user = |id: &str, parent: &str, text: &str| json!({ "type": "message", "id": id, "parentId": parent, "message": { "role": "user", "content": [{ "type": "text", "text": text }] } });
        // `x` ficou noutro ramo da árvore.
        let list = json!({ "leafId": "d", "entries": [
            user("a", "raiz", "oi"), user("x", "a", "segue"), user("b", "a", "segue"), user("c", "b", "outra\n\nAnexos: x"), user("d", "c", "segue"),
        ] });
        let at = |text: &str, later| locate(AgentKind::Omp, &list, &target(None, text, later));
        assert_eq!(at("segue", 0), Some(json!("c")));
        assert_eq!(at("segue", 2), Some(json!("a")));
        assert_eq!(at("segue", 1), None, "sem certeza de qual é, não volta");
        assert_eq!(at("outra", 9), Some(json!("b")));
        assert_eq!(at("oi", 3), None);
        assert_eq!(at("nunca", 0), None);
    }

    #[test]
    fn mensagem_convertida_com_partes_e_achada_pelo_texto_que_foi_a_cli() {
        let intro = crate::model::compose("", &serde_json::from_value::<Vec<crate::model::MessagePart>>(json!([{ "type": "reference", "kind": "git", "label": "", "text": "Git (local)" }])).unwrap());
        // Como a versão de antes mandou: com espaços sobrando antes do bloco, e os anexos no fim.
        let old = format!("veja isto  \n\n{intro}\n\n[Tela atual: Início (/)]");
        let read = crate::message_reader::read(&old);
        assert!(read.text.trim() == "veja isto" && read.parts.len() == 2, "{read:?}");
        let wanted = crate::model::compose(&read.text, &read.parts);
        let sent = format!("{old}\n\nArquivos anexados (leia cada um):\n- /tmp/a");
        let omp = json!({ "leafId": "b", "entries": [
            { "type": "message", "id": "a", "parentId": "raiz", "message": { "role": "user", "content": "oi" } },
            { "type": "message", "id": "b", "parentId": "a", "message": { "role": "user", "content": [{ "type": "text", "text": sent }] } },
        ] });
        assert_eq!(locate(AgentKind::Omp, &omp, &target(None, &wanted, 0)), Some(json!("a")));
        let agy = json!({ "messages": [{ "text": "oi", "step": 1 }, { "text": sent, "step": 5 }] });
        assert_eq!(locate(AgentKind::Agy, &agy, &target(None, &wanted, 0)), Some(json!(5)));
    }

    #[test]
    fn mensagem_que_comeca_com_barra_e_achada_no_oh_my_pi() {
        let turn = |prompt: &str| {
            let spec: crate::model::TaskSpec = serde_json::from_value(json!({ "agent": "omp", "prompt": prompt, "cwd": "/tmp" })).unwrap();
            let line: Value = serde_json::from_str(&crate::adapters::omp::live_steer(&crate::adapters::Turn::first(&spec), "m")).unwrap();
            line["message"].clone()
        };
        let user = |id: &str, parent: &str, text: Value| json!({ "type": "message", "id": id, "parentId": parent, "message": { "role": "user", "content": text } });
        let list = json!({ "leafId": "b", "entries": [user("a", "raiz", turn("oi")), user("b", "a", turn("/src/a.rs está quebrado"))] });
        assert_eq!(locate(AgentKind::Omp, &list, &target(None, "/src/a.rs está quebrado", 0)), Some(json!("a")));
        // A do assistente foi à CLI com o aviso de quem a escreveu, e no log só há o texto.
        let author = crate::model::MessageAuthor { kind: crate::model::AuthorKind::Assistant, task: uuid::Uuid::nil(), name: "Assis\n`tente`".into(), approved: true };
        let told = author.told("Mescle o site\n\ne avise");
        assert!(told.starts_with("[agent-vision] Mensagem de `Assis  tente`, o assistente") && told.ends_with("Mescle o site\n\ne avise"), "{told}");
        let list = json!({ "messages": [{ "text": "oi", "step": 1 }, { "text": told, "step": 5 }] });
        assert_eq!(locate(AgentKind::Agy, &list, &target(None, "Mescle o site\n\ne avise", 0)), Some(json!(5)));
    }

    #[test]
    fn no_codex_a_mensagem_do_meio_do_turno_nao_e_um_ponto_de_volta() {
        let list = json!({ "data": [
            { "id": "t2", "items": [{ "type": "userMessage", "clientId": "m2" }, { "type": "userMessage", "clientId": "m3" }] },
            { "id": "t1", "items": [{ "type": "userMessage", "clientId": "m1" }] },
        ] });
        let at = |id: &str| locate(AgentKind::Codex, &list, &target(Some(id), "", 0));
        assert_eq!(at("m2"), Some(json!("t2")));
        assert_eq!(at("m3"), None);
        assert_eq!(at("m9"), None);
    }
}
