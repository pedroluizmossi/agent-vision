//! Os subagentes que a própria CLI abriu na sessão de uma tarefa (`Agent` do Claude Code, `spawn_agent` do Codex, `task`
//! do Oh My Pi, `invoke_subagent` do Antigravity), lidos do histórico que ela grava, **somente leitura**.
//!
//! - **É só para mostrar.** O uso deles já conta na tarefa, e o indexador ([`crate::session_stats`]) continua a pular
//!   essas sessões. Aqui nada é gravado, nem o índice é consultado: um subagente aparece assim que a CLI cria o arquivo,
//!   sem esperar a varredura, e também na tarefa isolada, cuja worktree está fora dos projetos.
//! - **A porta de entrada é a sessão da tarefa**, que o daemon conhece. Um subagente só abre pelo id que saiu desta lista:
//!   nenhum caminho nem id vindo de fora vira arquivo.
//! - O estado sai do fim do arquivo ([`end_of`]). Aberto quer dizer só que o fim não foi gravado; se ele ainda trabalha,
//!   quem sabe é a tarefa ([`crate::Manager::cli_subagents`]).
//! - [`Cache`] guarda o resumo de cada arquivo pelo tamanho e horário: a lista é relida a cada poucos segundos, e só o
//!   que mudou é aberto.

use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::*;
use crate::session_stats::ActiveLine;

/// Até onde a árvore de subagentes é seguida.
const MAX_DEPTH: usize = 8;
/// Quantos subagentes uma tarefa mostra; os mais novos ficam.
const MAX_SUBAGENTS: usize = 200;
/// Quantos resumos o [`Cache`] guarda antes de recomeçar.
const MAX_CACHED: usize = 4000;
/// Quantos rollouts do Codex: um por conversa desde o dia da sessão mais antiga, e cada um ocupa pouco.
const MAX_ROLLOUTS: usize = 200_000;

/// O que se sabe do trabalho de um subagente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum CliSubagentState {
    Running,
    Completed,
    Failed,
    /// Interrompido, ou aberto num turno que já acabou.
    Stopped,
}

/// Um subagente da CLI numa tarefa (`GET /api/tasks/{id}/subagents`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CliSubagent {
    /// Id da sessão dele na CLI: é por ele que a conversa abre.
    pub id: String,
    /// O subagente que o abriu; `None` quando foi o agent da tarefa.
    pub parent: Option<String>,
    /// A chamada de ferramenta que o abriu, quando a CLI diz (Claude Code e Antigravity).
    pub call_id: Option<String>,
    /// O nome com que o agent o chama (Codex, Oh My Pi).
    pub name: Option<String>,
    /// O que ele foi fazer, ou o nome.
    pub title: Option<String>,
    pub agent_type: Option<String>,
    pub model: Option<String>,
    pub state: CliSubagentState,
    pub started_at: Option<DateTime<Utc>>,
    /// O horário do fim da conversa dele. Não é o do arquivo: o Oh My Pi volta a gravar ali quando a sessão principal fecha.
    pub last_event_at: DateTime<Utc>,
    /// A última coisa que ele fez.
    pub last: Option<ActiveLine>,
}

/// Um subagente achado no histórico, com o arquivo da conversa.
#[derive(Debug, Clone)]
pub struct Found {
    pub path: PathBuf,
    pub view: CliSubagent,
}

/// O fim gravado no arquivo de um subagente.
type End = Option<CliSubagentState>;

/// O que sai do conteúdo de um arquivo.
#[derive(Debug, Default, Clone)]
struct Summary {
    started_at: Option<DateTime<Utc>>,
    last_event_at: Option<DateTime<Utc>>,
    last: Option<ActiveLine>,
    model: Option<String>,
    end: End,
}

/// De quem é um rollout do Codex: o que o `session_meta` dele diz, que nunca muda.
#[derive(Debug, Clone)]
pub struct CodexChild {
    id: String,
    root: String,
    parent: String,
    path: Option<String>,
    role: Option<String>,
    /// Guardado com o resto da primeira linha, para não abrir o arquivo de novo.
    started_at: Option<DateTime<Utc>>,
}

/// O que já se sabe dos rollouts do Codex, comum a todas as tarefas. A trava só cobre consultar e guardar, nunca a leitura.
pub type Rollouts = std::sync::Arc<Mutex<HashMap<PathBuf, Option<CodexChild>>>>;

#[derive(Debug, Default)]
pub struct Cache {
    files: HashMap<PathBuf, (u64, Option<SystemTime>, Summary)>,
    codex: Rollouts,
    /// O arquivo da sessão de cada tarefa: achar um percorre as pastas da CLI.
    transcripts: HashMap<(Agent, String), PathBuf>,
}

impl Cache {
    pub fn new(codex: Rollouts) -> Self {
        Self { codex, ..Self::default() }
    }
}

/// Um subagente antes de ler o conteúdo do arquivo.
struct Entry {
    id: String,
    path: PathBuf,
    parent: Option<String>,
    call_id: Option<String>,
    name: Option<String>,
    title: Option<String>,
    agent_type: Option<String>,
    started_at: Option<DateTime<Utc>>,
    end: End,
}

/// Os subagentes da sessão `session`, na ordem em que começaram. `claude_home`: a conta da tarefa no Claude Code.
pub fn subagents(homes: &Homes, agent: Agent, session: &str, claude_home: Option<&Path>, cache: &mut Cache) -> Vec<Found> {
    if cache.files.len() > MAX_CACHED {
        cache.files.clear();
    }
    let entries = match agent {
        Agent::Agy => agy_entries(homes, session),
        _ => {
            let Some(transcript) = transcript(homes, agent, session, claude_home, cache) else { return Vec::new() };
            match agent {
                Agent::ClaudeCode => claude_entries(&transcript),
                Agent::Codex => codex_entries(&transcript, session, cache),
                _ => omp_entries(&transcript, session),
            }
        }
    };
    let mut found: Vec<Found> = entries.into_iter().filter_map(|entry| read_entry(agent, entry, cache)).collect();
    found.sort_by(|a, b| (a.view.started_at, &a.view.id).cmp(&(b.view.started_at, &b.view.id)));
    found.drain(..found.len().saturating_sub(MAX_SUBAGENTS));
    found
}

fn transcript(homes: &Homes, agent: Agent, session: &str, claude_home: Option<&Path>, cache: &mut Cache) -> Option<PathBuf> {
    let key = (agent, session.to_owned());
    if let Some(path) = cache.transcripts.get(&key).filter(|p| p.is_file()) {
        return Some(path.clone());
    }
    let path = session_file(homes, agent, session, claude_home)?;
    cache.transcripts.insert(key, path.clone());
    Some(path)
}

/// Os do Claude Code: `<sessão>/subagents/agent-<id>.jsonl`, com o `.meta.json` ao lado. Os netos ficam na mesma pasta, e
/// a chamada que os abriu está na conversa de outro subagente.
fn claude_entries(transcript: &Path) -> Vec<Entry> {
    claude_subagents(transcript, "", None)
        .into_iter()
        .map(|child| {
            let meta: Value = fs::read(child.path.with_extension("meta.json"))
                .ok()
                .and_then(|text| serde_json::from_slice(&text).ok())
                .unwrap_or(Value::Null);
            let text = |key: &str| meta[key].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
            Entry {
                id: child.id,
                path: child.path,
                parent: text("parentAgentId"),
                call_id: text("toolUseId"),
                name: text("name"),
                title: child.title,
                agent_type: text("agentType"),
                started_at: None,
                end: (meta["finished"] == true).then_some(CliSubagentState::Completed),
            }
        })
        .collect()
}

fn omp_entries(transcript: &Path, session: &str) -> Vec<Entry> {
    crate::comms::omp::children(transcript, session, None)
        .into_iter()
        .map(|child| Entry {
            parent: child.parent.filter(|p| p != session),
            id: child.id,
            path: child.path,
            call_id: None,
            name: child.title.clone(),
            title: child.title,
            agent_type: None,
            started_at: None,
            end: None,
        })
        .collect()
}

/// Os do Codex: rollouts soltos nas pastas dos dias, do dia da sessão em diante, que dizem de quem são na primeira linha.
fn codex_entries(transcript: &Path, session: &str, cache: &mut Cache) -> Vec<Entry> {
    // `sessions/AAAA/MM/DD/rollout-….jsonl`: a data está no caminho, e a ordem dele é a do calendário.
    let Some(day) = transcript.parent() else { return Vec::new() };
    let Some(root) = day.ancestors().nth(3) else { return Vec::new() };
    let folders = |path: &Path| -> Vec<PathBuf> {
        directories(path, &mut 0).into_iter().filter(|(_, kind)| kind.is_dir()).map(|(path, _)| path).collect()
    };
    let days: Vec<PathBuf> = folders(root)
        .into_iter()
        .filter(|year| day.starts_with(year) || year.as_path() > day)
        .flat_map(|year| folders(&year))
        .filter(|month| day.starts_with(month) || month.as_path() > day)
        .flat_map(|month| folders(&month))
        .filter(|d| d.as_path() >= day)
        .collect();
    let mut family: Vec<(PathBuf, CodexChild)> = Vec::new();
    for day in days {
        for (path, kind) in directories(&day, &mut 0) {
            if !kind.is_file() || path.extension().is_none_or(|ext| ext != "jsonl") {
                continue;
            }
            let known = cache.codex.lock().unwrap().get(&path).cloned();
            let child = match known {
                Some(known) => known,
                None => {
                    // Sem a primeira linha inteira ainda não dá para saber: tenta de novo na próxima leitura.
                    let Some(meta) = records(&path).ok().and_then(|mut rows| rows.next()) else { continue };
                    let child = codex_child(&meta);
                    let mut rollouts = cache.codex.lock().unwrap();
                    if rollouts.len() >= MAX_ROLLOUTS {
                        rollouts.clear();
                    }
                    rollouts.insert(path.clone(), child.clone());
                    child
                }
            };
            family.extend(child.filter(|c| c.id != session).map(|c| (path, c)));
        }
    }
    // A raiz gravada pode ser a de cima da nossa (uma sessão ramificada): vale também quem descende de um dos nossos.
    let mut ours: HashSet<String> = HashSet::from([session.to_owned()]);
    for _ in 0..MAX_DEPTH {
        let before = ours.len();
        ours.extend(family.iter().filter(|(_, c)| c.root == session || ours.contains(&c.parent)).map(|(_, c)| c.id.clone()).collect::<Vec<_>>());
        if ours.len() == before {
            break;
        }
    }
    family
        .into_iter()
        .filter(|(_, c)| ours.contains(&c.id))
        .map(|(path, c)| {
            let name = c.path.as_deref().and_then(|p| p.rsplit('/').next()).filter(|n| !n.is_empty()).map(str::to_owned);
            Entry {
                id: c.id,
                path,
                parent: Some(c.parent).filter(|p| p != session),
                call_id: None,
                title: name.clone(),
                name,
                agent_type: c.role,
                started_at: c.started_at,
                end: None,
            }
        })
        .collect()
}

fn codex_child(row: &Value) -> Option<CodexChild> {
    let meta = &row["payload"];
    let spawn = &meta["source"]["subagent"]["thread_spawn"];
    let text = |value: &Value| value.as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
    Some(CodexChild {
        id: text(&meta["id"])?,
        root: crate::comms::codex::owner(meta)?,
        parent: text(&spawn["parent_thread_id"])?,
        path: text(&spawn["agent_path"]).or_else(|| text(&meta["agent_path"])),
        role: text(&spawn["agent_role"]),
        started_at: row["timestamp"].as_str().and_then(|t| t.parse().ok()),
    })
}

fn agy_entries(homes: &Homes, session: &str) -> Vec<Entry> {
    agy::children(&homes.agy, session, MAX_DEPTH)
        .into_iter()
        .map(|child| Entry {
            parent: Some(child.parent).filter(|p| p != session),
            id: child.id,
            path: child.path,
            call_id: None,
            name: None,
            title: child.title,
            agent_type: None,
            started_at: None,
            end: None,
        })
        .collect()
}

fn read_entry(agent: Agent, entry: Entry, cache: &mut Cache) -> Option<Found> {
    let meta = fs::metadata(&entry.path).ok()?;
    let (size, modified) = (meta.len(), meta.modified().ok());
    let summary = match cache.files.get(&entry.path) {
        Some((s, m, summary)) if *s == size && *m == modified => summary.clone(),
        _ => {
            let summary = summarize(&entry.path, agent, &entry.id);
            cache.files.insert(entry.path.clone(), (size, modified, summary.clone()));
            summary
        }
    };
    // O `finished` do Claude Code diz que acabou, não que deu certo.
    let end = if summary.end == Some(CliSubagentState::Failed) { summary.end } else { entry.end.or(summary.end) };
    let started_at = entry.started_at.or(summary.started_at);
    let view = CliSubagent {
        id: entry.id,
        parent: entry.parent,
        call_id: entry.call_id,
        name: entry.name,
        title: entry.title,
        agent_type: entry.agent_type,
        model: summary.model,
        state: end.unwrap_or(CliSubagentState::Running),
        started_at,
        last_event_at: summary.last_event_at.or(modified.map(DateTime::<Utc>::from)).or(started_at).unwrap_or_default(),
        last: summary.last,
    };
    Some(Found { path: entry.path, view })
}

fn summarize(path: &Path, agent: Agent, id: &str) -> Summary {
    let tail = read_tail(path, ACTIVE_TAIL_BYTES).unwrap_or_default();
    let rows: Vec<Value> = tail.split(|b| *b == b'\n').filter_map(|line| serde_json::from_slice(line).ok()).collect();
    let mut parser = ConversationParser::new(agent, id, is_child_file(agent, path));
    rows.iter().for_each(|row| parser.push(row));
    let events = parser.finish();
    Summary {
        started_at: head_timestamp(path),
        last_event_at: events.iter().rev().find_map(|e| Some(DateTime::parse_from_rfc3339(e.ts.as_deref()?).ok()?.with_timezone(&Utc))),
        last: events.into_iter().rev().find_map(active_line),
        model: rows.iter().rev().find_map(|row| model_of(agent, row)),
        end: rows.iter().rev().find_map(|row| end_of(agent, row)).flatten(),
    }
}

fn model_of(agent: Agent, row: &Value) -> Option<String> {
    let model = match agent {
        Agent::ClaudeCode | Agent::Omp => &row["message"]["model"],
        Agent::Codex => &row["payload"]["model"],
        Agent::Agy => &row["model"],
    };
    // `<synthetic>` é o Claude Code falando por conta própria.
    model.as_str().filter(|m| !m.is_empty() && !m.starts_with('<')).map(str::to_owned)
}

/// O que uma linha diz do fim, lendo o arquivo de trás para a frente. `None`: nada, olhe a anterior. `Some(None)`: ele
/// ainda tinha o que fazer.
fn end_of(agent: Agent, row: &Value) -> Option<End> {
    use CliSubagentState::*;
    match agent {
        Agent::ClaudeCode => match row["type"].as_str()? {
            // Antes do `stop_reason`: a linha de um erro da API vem com `stop_sequence`.
            "assistant" if row["isApiErrorMessage"] == true => Some(Some(Failed)),
            "assistant" => Some(match row["message"]["stop_reason"].as_str() {
                Some("end_turn" | "stop_sequence") => Some(Completed),
                _ => None,
            }),
            // O agent de um workflow com esquema acaba entregando a saída por ferramenta, sem um `end_turn` depois.
            "user" if row["message"]["content"].as_array().into_iter().flatten().any(|part| part["content"] == "Structured output provided successfully") => {
                Some(Some(Completed))
            }
            "user" => Some(None),
            _ => None,
        },
        Agent::Codex => match row["payload"]["type"].as_str()? {
            "task_complete" => Some(Some(Completed)),
            "turn_aborted" => Some(Some(Stopped)),
            "task_started" | "function_call" | "function_call_output" => Some(None),
            "message" if row["payload"]["phase"] == "final_answer" => Some(Some(Completed)),
            _ => None,
        },
        Agent::Omp => {
            if row["type"] != "message" {
                return None;
            }
            let message = &row["message"];
            Some(match (message["role"].as_str()?, message["stopReason"].as_str()) {
                ("assistant", Some("stop" | "length")) => Some(Completed),
                ("assistant", Some("error")) => Some(Failed),
                ("assistant", Some("aborted")) => Some(Stopped),
                _ => None,
            })
        }
        Agent::Agy => match row["type"].as_str()? {
            "PLANNER_RESPONSE" => {
                let calls = row["tool_calls"].as_array().is_some_and(|c| !c.is_empty());
                let said = row["content"].as_str().is_some_and(|c| !c.trim().is_empty());
                Some((!calls && said && row["status"] == "DONE").then_some(Completed))
            }
            "USER_INPUT" | "GENERIC" => Some(None),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn homes(root: &Path) -> Homes {
        Homes { claude: vec![root.join("claude")], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") }
    }

    fn write(path: &Path, lines: &[&str]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, lines.join("\n") + "\n").unwrap();
    }

    fn list(root: &Path, agent: Agent, session: &str, cache: &mut Cache) -> Vec<CliSubagent> {
        subagents(&homes(root), agent, session, None, cache).into_iter().map(|f| f.view).collect()
    }

    #[test]
    fn claude_liga_cada_subagente_a_chamada_e_le_o_estado_do_fim() {
        let root = tempfile::tempdir().unwrap();
        // A pasta da worktree, fora de qualquer projeto cadastrado.
        let dir = root.path().join("claude/projects/-dados-worktrees-av-1");
        write(&dir.join("s1.jsonl"), &[r#"{"type":"user","sessionId":"s1"}"#]);
        let sub = dir.join("s1/subagents");
        write(&sub.join("agent-a1.meta.json"), &[r#"{"agentType":"Explore","description":"Mapear rotas","toolUseId":"toolu_1","finished":true}"#]);
        write(&sub.join("agent-a1.jsonl"), &[
            r#"{"type":"user","isSidechain":true,"agentId":"a1","timestamp":"2026-12-25T10:00:00Z","message":{"role":"user","content":"mapeie"}}"#,
            r#"{"type":"assistant","isSidechain":true,"agentId":"a1","timestamp":"2026-12-25T10:00:05Z","message":{"id":"m","model":"claude-haiku-5-5","role":"assistant","stop_reason":"tool_use","content":[{"type":"tool_use","id":"t","name":"Handback","input":{}}]}}"#,
            r#"{"type":"user","isSidechain":true,"agentId":"a1","timestamp":"2026-12-25T10:00:06Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"ok"}]}}"#,
        ]);
        write(&sub.join("agent-b2.meta.json"), &[r#"{"agentType":"general-purpose","description":"Contar","toolUseId":"toolu_2","parentAgentId":"a1","spawnDepth":2}"#]);
        let b2 = sub.join("agent-b2.jsonl");
        write(&b2, &[
            r#"{"type":"user","isSidechain":true,"agentId":"b2","timestamp":"2026-12-25T10:00:01Z","message":{"role":"user","content":"conte"}}"#,
            r#"{"type":"assistant","isSidechain":true,"agentId":"b2","timestamp":"2026-12-25T10:00:07Z","message":{"id":"n","model":"m","role":"assistant","stop_reason":"tool_use","content":[{"type":"tool_use","id":"u","name":"Bash","input":{"command":"ls -la"}}]}}"#,
        ]);

        let mut cache = Cache::default();
        let found = list(root.path(), Agent::ClaudeCode, "s1", &mut cache);
        let [a, b] = found.as_slice() else { panic!("dois subagentes: {found:?}") };
        assert_eq!((a.id.as_str(), a.call_id.as_deref(), a.title.as_deref(), a.agent_type.as_deref()), ("a1", Some("toolu_1"), Some("Mapear rotas"), Some("Explore")));
        assert_eq!((a.state, a.model.as_deref()), (CliSubagentState::Completed, Some("claude-haiku-5-5")));
        assert_eq!((b.call_id.as_deref(), b.state), (Some("toolu_2"), CliSubagentState::Running));
        assert_eq!((a.parent.as_deref(), b.parent.as_deref()), (None, Some("a1")));
        assert_eq!(b.last.as_ref().unwrap().text, "Bash ls -la");

        // O que ele escreve depois aparece na leitura seguinte, mesmo com o resumo guardado.
        let mut file = fs::OpenOptions::new().append(true).open(&b2).unwrap();
        io::Write::write_all(&mut file, b"{\"type\":\"assistant\",\"timestamp\":\"2026-12-25T10:00:09Z\",\"message\":{\"id\":\"o\",\"stop_reason\":\"end_turn\",\"content\":[{\"type\":\"text\",\"text\":\"3 arquivos\"}]}}\n").unwrap();
        let found = list(root.path(), Agent::ClaudeCode, "s1", &mut cache);
        assert_eq!((found[1].state, found[1].last.as_ref().unwrap().text.as_str()), (CliSubagentState::Completed, "3 arquivos"));
        assert!(list(root.path(), Agent::ClaudeCode, "../s1", &mut cache).is_empty());

        // Um erro da API vem com `stop_sequence`, e o `finished` não o esconde.
        write(&sub.join("agent-a1.jsonl"), &[
            r#"{"type":"assistant","isApiErrorMessage":true,"timestamp":"2026-12-25T10:00:09Z","message":{"id":"e","model":"<synthetic>","stop_reason":"stop_sequence","content":[{"type":"text","text":"API Error"}]}}"#,
        ]);
        let failed = list(root.path(), Agent::ClaudeCode, "s1", &mut cache).into_iter().find(|s| s.id == "a1").unwrap();
        assert_eq!((failed.state, failed.model), (CliSubagentState::Failed, None));
    }

    #[test]
    fn omp_acha_pelo_nome_e_os_netos_pelo_pai() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("omp/sessions/-proj");
        write(&dir.join("2026-12-25T21-35-27-030Z_p1.jsonl"), &[r#"{"type":"session","id":"p1","cwd":"/proj"}"#]);
        let sub = dir.join("2026-12-25T21-35-27-030Z_p1");
        write(&sub.join("changes.jsonl"), &["{}"]);
        write(&sub.join("contar.jsonl"), &[
            r#"{"type":"title","v":1,"title":""}"#,
            r#"{"type":"session","version":3,"id":"f1","timestamp":"2026-12-25T21:35:34.497Z","cwd":"/proj","forkTrigger":"task"}"#,
            r#"{"type":"message","id":"1","timestamp":"2026-12-25T21:35:42.094Z","message":{"role":"assistant","model":"m","stopReason":"stop","content":[{"type":"text","text":"3 palavras"}]}}"#,
            r#"{"type":"custom","customType":"session_exit","timestamp":"2026-12-25T21:35:46.596Z"}"#,
        ]);
        write(&sub.join("contar/contar.neto.jsonl"), &[
            r#"{"type":"session","id":"n1","timestamp":"2026-12-25T21:35:40Z","cwd":"/proj"}"#,
            r#"{"type":"message","timestamp":"2026-12-25T21:35:41Z","message":{"role":"assistant","stopReason":"toolUse","content":[{"type":"toolCall","id":"c","name":"read","arguments":{"path":"nota.txt"}}]}}"#,
        ]);
        let found = list(root.path(), Agent::Omp, "p1", &mut Cache::default());
        let [child, grandchild] = found.as_slice() else { panic!("filho e neto: {found:?}") };
        assert_eq!((child.id.as_str(), child.name.as_deref(), child.parent.as_deref(), child.state), ("f1", Some("contar"), None, CliSubagentState::Completed));
        assert_eq!((grandchild.id.as_str(), grandchild.parent.as_deref(), grandchild.state), ("n1", Some("f1"), CliSubagentState::Running));
        assert_eq!(grandchild.last.as_ref().unwrap().text, "read nota.txt");
        // O aviso de saída, gravado depois, não estica o tempo de trabalho.
        assert_eq!(child.last_event_at, "2026-12-25T21:35:42.094Z".parse::<DateTime<Utc>>().unwrap());
    }

    #[test]
    fn codex_acha_os_rollouts_da_familia_tambem_no_dia_seguinte() {
        let root = tempfile::tempdir().unwrap();
        let days = root.path().join("codex/sessions/2026");
        let child = |id: &str, parent: &str, path: &str| {
            // As instruções fazem a primeira linha passar do trecho lido para achar o horário.
            let long = "x".repeat(20_000);
            format!(r#"{{"timestamp":"2026-12-31T23:59:00Z","type":"session_meta","payload":{{"base_instructions":"{long}","id":"{id}","session_id":"raiz","cwd":"/p","source":{{"subagent":{{"thread_spawn":{{"parent_thread_id":"{parent}","agent_path":"{path}","agent_role":"explorer"}}}}}}}}}}"#)
        };
        write(&days.join("12/31/rollout-2026-12-31T23-58-00-raiz.jsonl"), &[r#"{"type":"session_meta","payload":{"id":"raiz","cwd":"/p"}}"#]);
        write(&days.join("12/31/rollout-2026-12-31T23-59-00-eco.jsonl"), &[
            &child("eco", "raiz", "/root/eco"),
            r#"{"timestamp":"2026-12-31T23:59:05Z","type":"event_msg","payload":{"type":"task_complete"}}"#,
        ]);
        write(&root.path().join("codex/sessions/2027/01/01/rollout-2027-01-01T00-00-10-neto.jsonl"), &[&child("neto", "eco", "/root/eco/neto")]);
        // De outra conversa, e uma sessão comum.
        write(&days.join("12/31/rollout-2026-12-31T23-59-30-alheio.jsonl"), &[
            r#"{"type":"session_meta","payload":{"id":"alheio","session_id":"outra","source":{"subagent":{"thread_spawn":{"parent_thread_id":"outra"}}}}}"#,
        ]);
        let mut cache = Cache::default();
        let mut found = list(root.path(), Agent::Codex, "raiz", &mut cache);
        found.sort_by(|a, b| a.id.cmp(&b.id));
        let [eco, neto] = found.as_slice() else { panic!("só os da família: {found:?}") };
        assert_eq!((eco.name.as_deref(), eco.agent_type.as_deref(), eco.parent.as_deref(), eco.state), (Some("eco"), Some("explorer"), None, CliSubagentState::Completed));
        assert_eq!(eco.started_at, Some("2026-12-31T23:59:00Z".parse().unwrap()));
        assert_eq!((neto.name.as_deref(), neto.parent.as_deref(), neto.state), (Some("neto"), Some("eco"), CliSubagentState::Running));
    }

    #[test]
    fn antigravity_acha_as_subconversas_no_banco() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("agy");
        fs::create_dir_all(&home).unwrap();
        let conn = rusqlite::Connection::open(home.join("conversation_summaries.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (conversation_id text, title text, preview text, last_modified_time text, \
             workspace_uris text, parent_conversation_id text, last_user_input_time text);
             INSERT INTO conversation_summaries VALUES ('pai', '', 'oi', '', '[]', '', '');
             INSERT INTO conversation_summaries VALUES ('filho', 'Contar', '', '', '[]', 'pai', '');
             INSERT INTO conversation_summaries VALUES ('sem-arquivo', '', '', '', '[]', 'pai', '');
             INSERT INTO conversation_summaries VALUES ('outro', '', '', '', '[]', 'x', '');",
        ).unwrap();
        for id in ["filho", "outro"] {
            write(&home.join("brain").join(id).join(".system_generated/logs/transcript.jsonl"), &[
                r#"{"step_index":2,"type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-25T16:05:32Z","model":"gemini-4-neon","content":"","tool_calls":[{"name":"run_command","args":{"CommandLine":"\"ls\""}}]}"#,
                r#"{"step_index":4,"type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-25T16:05:40Z","model":"gemini-4-neon","content":"São 3."}"#,
            ]);
        }
        let found = list(root.path(), Agent::Agy, "pai", &mut Cache::default());
        let [child] = found.as_slice() else { panic!("um só: {found:?}") };
        assert_eq!((child.id.as_str(), child.title.as_deref(), child.state, child.model.as_deref()), ("filho", Some("Contar"), CliSubagentState::Completed, Some("gemini-4-neon")));
    }

    /// O `Workflow` do Claude Code grava cada agent dele um nível abaixo, em `subagents/workflows/wf_<execução>/`.
    #[test]
    fn claude_mostra_os_agents_de_um_workflow_com_a_conversa() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("claude/projects/-proj");
        write(&dir.join("s1.jsonl"), &[r#"{"type":"user","sessionId":"s1"}"#]);
        let run = dir.join("s1/subagents/workflows/wf_0a1b2c3d");
        write(&run.join("journal.jsonl"), &[r#"{"type":"started"}"#]);
        write(&run.join("agent-w1.meta.json"), &[r#"{"agentType":"workflow-subagent"}"#]);
        write(&run.join("agent-w1.jsonl"), &[
            r#"{"type":"user","sessionId":"s1","isSidechain":true,"agentId":"w1","timestamp":"2026-12-25T10:00:00Z","message":{"role":"user","content":"revise o módulo"}}"#,
            r#"{"type":"assistant","sessionId":"s1","isSidechain":true,"agentId":"w1","timestamp":"2026-12-25T10:00:05Z","message":{"id":"m","model":"claude-haiku-5-5","role":"assistant","stop_reason":"tool_use","content":[{"type":"tool_use","id":"t","name":"StructuredOutput","input":{"ok":true}}]}}"#,
            r#"{"type":"user","sessionId":"s1","isSidechain":true,"agentId":"w1","timestamp":"2026-12-25T10:00:06Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":"Structured output provided successfully"}]}}"#,
        ]);
        let found = subagents(&homes(root.path()), Agent::ClaudeCode, "s1", None, &mut Cache::default());
        let [one] = found.as_slice() else { panic!("o agent do workflow: {found:?}") };
        assert_eq!((one.view.id.as_str(), one.view.agent_type.as_deref(), one.view.model.as_deref()), ("w1", Some("workflow-subagent"), Some("claude-haiku-5-5")));
        assert_eq!(one.view.state, CliSubagentState::Completed);
        let talk = indexed_conversation(&one.path, Agent::ClaudeCode, "w1").unwrap();
        assert!(talk.len() >= 2, "a conversa dele abre: {}", talk.len());
    }
}
