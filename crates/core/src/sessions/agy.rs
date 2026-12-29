//! Sessões locais do Antigravity (`~/.gemini/antigravity-cli`, conferido com a 1.5.30), **somente leitura** e só
//! dentro dos projetos cadastrados, como as das outras CLIs (ADR 0008).
//!
//! - A lista vem do `conversation_summaries.db` (SQLite, aberto só para leitura): id, título ou prévia, as pastas
//!   do workspace (`workspace_uris`, `file://`) e a data. Conversa sem pasta dentro de um projeto fica de fora.
//! - A conversa vem do `brain/<id>/.system_generated/logs/transcript.jsonl`, um passo por linha: `USER_INPUT`
//!   (o pedido entre `<USER_REQUEST>`), `PLANNER_RESPONSE` (resposta, raciocínio, chamadas de ferramenta, modelo e
//!   tokens do passo) e `GENERIC` (a saída de uma ferramenta, na ordem das chamadas). O `conversations/<id>.db`
//!   (protobuf) não é lido.

use super::*;
use std::collections::VecDeque;

use crate::model::TokenUsage;

/// A pasta do Antigravity: `~/.gemini/antigravity-cli`.
pub fn agy_home() -> Option<PathBuf> {
    Some(crate::paths::home()?.join(".gemini").join("antigravity-cli"))
}

/// O transcript da conversa `id`.
pub(super) fn transcript(home: &Path, id: &str) -> PathBuf {
    home.join("brain").join(id).join(".system_generated").join("logs").join("transcript.jsonl")
}

/// Id que pode virar parte de um caminho: sem separador nem `..`.
fn safe_id(id: &str) -> bool {
    !id.is_empty() && !id.contains(['/', '\\']) && !id.starts_with('.')
}

/// Modelo da última resposta e o total de tokens da conversa, somados dos passos do transcript (é o mesmo total
/// que o `result` do stream informa).
pub fn agy_turn(home: &Path, id: &str) -> Option<(Option<String>, Option<TokenUsage>)> {
    if !safe_id(id) {
        return None;
    }
    let mut model = None;
    let mut total: Option<TokenUsage> = None;
    for row in records(&transcript(home, id)).ok()? {
        if row["type"] != "PLANNER_RESPONSE" {
            continue;
        }
        if let Some(m) = row["model"].as_str().map(str::trim).filter(|m| !m.is_empty()) {
            model = Some(m.to_owned());
        }
        if let Some(tokens) = crate::adapters::agy::agy_tokens(&row) {
            let sum = total.get_or_insert_with(Default::default);
            *sum = *sum + tokens;
        }
    }
    Some((model, total))
}

/// O caminho de um `file://` (com `%XX` decodificado); no Windows, `file:///C:/x` vira `C:/x`.
fn file_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let path = String::from_utf8(out).ok()?;
    let drive = path.len() > 2 && path.as_bytes()[0] == b'/' && path.as_bytes()[2] == b':';
    Some(if drive { path[1..].to_owned() } else { path })
}

/// Data do banco (`2026-12-12 16:34:22.905358102+00:00`); a zero (`0001-01-01`) não vale.
fn db_time(text: &str) -> Option<u64> {
    let at = chrono::DateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M:%S%.f%:z").ok()?;
    u64::try_from(at.timestamp_millis()).ok().filter(|ms| *ms > 0)
}

/// Pasta auxiliar que o daemon põe no workspace: `agy-mcp` e a de anexos da tarefa (`attachments/<id>`).
fn is_helper(workspace: &str) -> bool {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let path = Path::new(workspace);
    let attachments = path.parent().and_then(name).is_some_and(|n| n == "attachments");
    name(path).is_some_and(|n| n == "agy-mcp" || attachments && uuid::Uuid::parse_str(&n).is_ok())
}

/// Escolhe o workspace da conversa que melhor representa o projeto: prefere o que casa com o projeto
/// cadastrado mais específico (caminho mais longo) e deixa as pastas auxiliares ([`is_helper`]) por último em caso de empate.
fn pick_workspace<'a>(workspaces: &'a [String], roots: &Roots) -> Option<&'a str> {
    workspaces
        .iter()
        .enumerate()
        .filter_map(|(i, w)| Some((roots.best_root_len(w)?, !is_helper(w), std::cmp::Reverse(i), w.as_str())))
        .max_by_key(|(len, non_helper, ord, _)| (*len, *non_helper, *ord))
        .map(|(_, _, _, w)| w)
}

/// As conversas do banco dentro dos projetos, com o transcript de cada uma. Conversa sem transcript fica de fora
/// (não há o que abrir). Banco ilegível conta em `unreadable`.
pub(super) fn sessions(home: &Path, roots: &Roots, unreadable: &mut usize) -> Vec<(Session, PathBuf)> {
    let db = home.join("conversation_summaries.db");
    if roots.0.is_empty() || !db.is_file() {
        return Vec::new();
    }
    match read_db(&db) {
        Ok(rows) => rows
            .into_iter()
            .filter_map(|row| {
                let cwd = pick_workspace(&row.workspaces, roots)?.to_owned();
                let path = transcript(home, &row.id);
                let modified = || path.metadata().and_then(|m| m.modified()).ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64);
                if !path.is_file() {
                    return None;
                }
                let session = Session {
                    updated_at_ms: row.updated_at_ms.or_else(modified).unwrap_or(0),
                    id: row.id,
                    agent: Agent::Agy,
                    title: row.title,
                    cwd: Some(cwd),
                    archived: false,
                    task_id: None,
                    account: None,
                    parent: row.parent,
                    desktop: None,
                };
                Some((session, path))
            })
            .collect(),
        Err(e) => {
            tracing::debug!("conversas do Antigravity em {}: {e}", db.display());
            *unreadable += 1;
            Vec::new()
        }
    }
}

/// Uma subconversa ([`children`]).
pub(super) struct Child {
    pub id: String,
    pub parent: String,
    pub title: Option<String>,
    pub path: PathBuf,
}

/// As subconversas de `root` (`parent_conversation_id`) que já têm transcript, com as delas, até `depth` níveis.
pub(super) fn children(home: &Path, root: &str, depth: usize) -> Vec<Child> {
    let db = home.join("conversation_summaries.db");
    if !safe_id(root) || !db.is_file() {
        return Vec::new();
    }
    let mut rows = read_db(&db).unwrap_or_else(|e| {
        tracing::debug!("subconversas do Antigravity em {}: {e}", db.display());
        Vec::new()
    });
    let mut out = Vec::new();
    let mut parents = vec![root.to_owned()];
    for _ in 0..depth {
        let (found, rest): (Vec<_>, Vec<_>) = rows.into_iter().partition(|row| row.parent.as_ref().is_some_and(|p| parents.contains(p)));
        rows = rest;
        if found.is_empty() {
            break;
        }
        parents = found.iter().map(|row| row.id.clone()).collect();
        out.extend(found.into_iter().filter_map(|row| {
            let path = transcript(home, &row.id);
            path.is_file().then(|| Child { id: row.id, parent: row.parent.unwrap_or_default(), title: row.title, path })
        }));
    }
    out
}

/// As pastas em que há conversas e a data de cada uma, para [`super::session_folders`]: título e prévia não são lidos.
pub(super) fn folders(home: &Path) -> Vec<(String, u64)> {
    let db = home.join("conversation_summaries.db");
    if !db.is_file() {
        return Vec::new();
    }
    let read = || -> rusqlite::Result<Vec<(String, String)>> {
        let conn = open_db(&db)?;
        let mut stmt = conn.prepare("SELECT workspace_uris, last_modified_time FROM conversation_summaries")?;
        let text = |r: &rusqlite::Row, i: usize| r.get::<_, Option<String>>(i).map(Option::unwrap_or_default);
        let rows = stmt.query_map([], |r| Ok((text(r, 0)?, text(r, 1)?)))?;
        rows.collect()
    };
    let rows = read().unwrap_or_else(|e| {
        tracing::debug!("pastas do Antigravity em {}: {e}", db.display());
        Vec::new()
    });
    rows.into_iter()
        .flat_map(|(uris, modified)| {
            let at = db_time(&modified).unwrap_or(0);
            workspaces(&uris).into_iter().map(move |path| (path, at))
        })
        .filter(|(path, _)| !is_helper(path))
        .map(|(path, at)| (crate::paths::native(Path::new(&path)).to_string_lossy().into_owned(), at))
        .collect()
}

/// As pastas locais de um `workspace_uris`.
fn workspaces(uris: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(uris).unwrap_or_default().iter().filter_map(|u| file_path(u)).collect()
}

fn open_db(path: &Path) -> rusqlite::Result<rusqlite::Connection> {
    use rusqlite::OpenFlags;
    let conn = rusqlite::Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.busy_timeout(Duration::from_millis(500))?;
    Ok(conn)
}

struct DbRow {
    id: String,
    title: Option<String>,
    workspaces: Vec<String>,
    updated_at_ms: Option<u64>,
    parent: Option<String>,
}

fn read_db(path: &Path) -> rusqlite::Result<Vec<DbRow>> {
    let conn = open_db(path)?;
    let mut stmt = conn.prepare(
        "SELECT conversation_id, title, preview, workspace_uris, last_modified_time, last_user_input_time, \
         parent_conversation_id FROM conversation_summaries",
    )?;
    let rows = stmt.query_map([], |r| {
        let text = |i: usize| r.get::<_, Option<String>>(i).map(Option::unwrap_or_default);
        Ok((text(0)?, text(1)?, text(2)?, text(3)?, text(4)?, text(5)?, text(6)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, title, preview_text, uris, modified, input, parent) = row?;
        if !safe_id(&id) {
            continue;
        }
        out.push(DbRow {
            title: super::preview(&title).or_else(|| super::preview(&preview_text)),
            workspaces: workspaces(&uris),
            updated_at_ms: db_time(&modified).or_else(|| db_time(&input)),
            parent: Some(parent).filter(|p| safe_id(p)),
            id,
        });
    }
    Ok(out)
}

/// O texto que o usuário escreveu, de dentro do `<USER_REQUEST>`; sem a marca, o conteúdo inteiro.
fn user_request(content: &str) -> &str {
    content
        .split_once("<USER_REQUEST>")
        .and_then(|(_, rest)| rest.split_once("</USER_REQUEST>"))
        .map_or(content, |(inside, _)| inside)
        .trim()
}

/// A saída de uma ferramenta sem o cabeçalho de horários (`Created At:`/`Completed At:`) que a CLI põe na frente.
fn tool_output(content: &str) -> String {
    content
        .lines()
        .skip_while(|l| l.starts_with("Created At:") || l.starts_with("Completed At:"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Os argumentos de uma chamada: cada valor vem como texto JSON (`"\"ls\""`) e volta ao valor.
fn arguments(args: &Value) -> Value {
    match args.as_object() {
        Some(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), v.as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| v.clone())))
                .collect(),
        ),
        None => args.clone(),
    }
}

/// Uma linha do transcript na conversa. `pending` guarda os ids das chamadas que ainda esperam a saída, na ordem.
pub(super) fn push(row: &Value, pending: &mut VecDeque<String>, out: &mut Vec<ConversationKind>) {
    match row["type"].as_str() {
        Some("USER_INPUT") => {
            if let Some(kind) = row["content"].as_str().and_then(|c| message_text(user_request(c), true)) {
                out.push(kind);
            }
        }
        Some("PLANNER_RESPONSE") => {
            if let Some(text) = row["thinking"].as_str().filter(|t| !t.trim().is_empty()) {
                out.push(ConversationKind::Thinking { text: text.trim().to_owned() });
            }
            if let Some(kind) = row["content"].as_str().and_then(|c| message_text(c, false)) {
                out.push(kind);
            }
            let step = row["step_index"].as_u64().unwrap_or(0);
            for (i, call) in row["tool_calls"].as_array().into_iter().flatten().enumerate() {
                let Some(name) = call["name"].as_str() else { continue };
                let id = format!("{step}-{i}");
                pending.push_back(id.clone());
                out.push(ConversationKind::ToolCall { id, name: name.to_owned(), input: arguments(&call["args"]), script: None });
            }
        }
        Some("GENERIC") => {
            let Some(id) = pending.pop_front() else { return };
            let is_error = row["status"] == "ERROR";
            let output = match row["error"].as_str() {
                Some(error) if is_error => error.to_owned(),
                _ => tool_output(row["content"].as_str().unwrap_or_default()),
            };
            out.push(ConversationKind::ToolResult { id, output, is_error, patch: None });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caminho_do_workspace_e_data_do_banco() {
        assert_eq!(file_path("file:///home/eu/meu%20projeto").as_deref(), Some("/home/eu/meu projeto"));
        assert_eq!(file_path("file:///C:/Users/eu/x").as_deref(), Some("C:/Users/eu/x"));
        assert_eq!(file_path("https://x"), None);
        assert_eq!(db_time("2026-12-12 16:34:22.905358102+00:00"), Some(1_797_093_262_905));
        assert_eq!(db_time("0001-01-01 00:00:00+00:00"), None);
    }

    #[test]
    fn transcript_vira_conversa_com_ferramentas_na_ordem() {
        let text = include_str!("../adapters/fixtures/agy_transcript.jsonl");
        let mut pending = VecDeque::new();
        let mut out = Vec::new();
        for line in text.lines() {
            push(&serde_json::from_str(line).unwrap(), &mut pending, &mut out);
        }
        let summary: Vec<String> = out.iter().map(|k| match k {
            ConversationKind::UserMessage { text } => format!("user: {text}"),
            ConversationKind::Message { text } => format!("agent: {}", text.lines().next().unwrap_or_default()),
            ConversationKind::Thinking { .. } => "thinking".into(),
            ConversationKind::Script { id, title } => format!("script {id} {title}"),
            ConversationKind::ToolCall { id, name, input, .. } => format!("call {id} {name} {input}"),
            ConversationKind::ToolResult { id, output, is_error, .. } => format!("result {id} {is_error} {}", output.lines().next().unwrap_or_default()),
        }).collect();
        assert_eq!(summary[..6], [
            "user: diga oi".to_owned(),
            "agent: Oi! Como posso ajudar?".into(),
            "user: Leia o arquivo nota.txt e depois rode o comando ls. Responda curto.".into(),
            "call 4-0 read_file {\"Path\":\"/projeto/nota.txt\"}".into(),
            "result 4-0 false Showing lines 1-1 of 1".into(),
            "call 6-0 run_command {\"CommandLine\":\"ls\",\"WaitMsBeforeAsync\":5000,\"toolSummary\":\"List directory contents\"}".into(),
        ]);
        assert!(summary.iter().any(|s| s.starts_with("result 13-0 true permission check failed for write_file")), "{summary:#?}");
        assert!(pending.is_empty());
    }

    #[test]
    fn modelo_e_tokens_da_conversa_saem_do_transcript() {
        let home = tempfile::tempdir().unwrap();
        let path = transcript(home.path(), "c1");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, include_str!("../adapters/fixtures/agy_transcript.jsonl")).unwrap();
        let (model, tokens) = agy_turn(home.path(), "c1").unwrap();
        assert_eq!(model.as_deref(), Some("gemini-4-neon-high"));
        // O mesmo total que o `result` do terceiro turno informa (`fixtures/agy1.jsonl`).
        assert_eq!(tokens, Some(TokenUsage { input: 23_671 + 50_061, output: 952, cached: 50_061, cache_write: 0 }));
        assert!(agy_turn(home.path(), "../c1").is_none());
    }

    #[test]
    fn lista_so_as_conversas_dentro_dos_projetos_sem_gravar_no_banco() {
        let home = tempfile::tempdir().unwrap();
        let db = home.path().join("conversation_summaries.db");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (conversation_id text, title text NOT NULL DEFAULT '', preview text NOT NULL DEFAULT '', \
             last_modified_time datetime NOT NULL, workspace_uris text NOT NULL, status text NOT NULL DEFAULT '', \
             parent_conversation_id text NOT NULL DEFAULT '', last_user_input_time datetime NOT NULL, PRIMARY KEY (conversation_id));
             INSERT INTO conversation_summaries VALUES ('dentro', '', 'diga oi', '2026-12-12 16:34:22.9+00:00', '[\"file:///projeto/sub\"]', 'CASCADE_RUN_STATUS_IDLE', '', '2026-12-12 16:34:20+00:00');
             INSERT INTO conversation_summaries VALUES ('fora', '', 'outro', '2026-12-12 16:34:22+00:00', '[\"file:///outro\"]', '', '', '2026-12-12 16:34:20+00:00');
             INSERT INTO conversation_summaries VALUES ('sem-transcript', '', 'x', '2026-12-12 16:34:22+00:00', '[\"file:///projeto\"]', '', '', '2026-12-12 16:34:20+00:00');",
        ).unwrap();
        drop(conn);
        for id in ["dentro", "fora"] {
            let path = transcript(home.path(), id);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "{}\n").unwrap();
        }
        let before = fs::read(&db).unwrap();
        let mut unreadable = 0;
        let found = sessions(home.path(), &Roots::new(vec!["/projeto".into()]), &mut unreadable);
        assert_eq!(unreadable, 0);
        let [(session, path)] = found.as_slice() else { panic!("uma sessão") };
        assert_eq!((session.id.as_str(), session.title.as_deref(), session.cwd.as_deref()), ("dentro", Some("diga oi"), Some("/projeto/sub")));
        assert_eq!(session.updated_at_ms, 1_797_093_262_900);
        assert!(path.ends_with("brain/dentro/.system_generated/logs/transcript.jsonl"));
        assert_eq!(fs::read(&db).unwrap(), before);
    }

    #[test]
    fn workspace_escolhe_o_projeto_mais_especifico_e_evita_agy_mcp() {
        let nested = Roots::new(vec!["/home/eu".into(), "/home/eu/proj".into()]);
        let workspaces = vec![
            "/home/eu/.local/share/agent-vision/attachments/6f1c2b1e-6f0a-4e55-9d3a-0d3c5c1c7a11".into(),
            "/home/eu/.local/share/agent-vision/agy-mcp".into(),
            "/home/eu/proj".into(),
        ];
        assert_eq!(pick_workspace(&workspaces, &nested), Some("/home/eu/proj"));

        // Mesmo sem o subprojeto cadastrado, `agy-mcp` perde para outra pasta do mesmo projeto pai.
        let parent_only = Roots::new(vec!["/home/eu".into()]);
        assert_eq!(pick_workspace(&workspaces, &parent_only), Some("/home/eu/proj"));

        // No empate entre workspaces normais, mantém a primeira ocorrência.
        let same = vec!["/home/eu/a".into(), "/home/eu/b".into()];
        assert_eq!(pick_workspace(&same, &parent_only), Some("/home/eu/a"));
    }
}
