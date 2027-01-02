//! O conversor das mensagens de antes das partes (`crate::model::message`): separa o que o usuário escreveu do que o app e o daemon
//! colavam no texto, e diz quem pediu.
//!
//! - **Só as tarefas e o log guardavam texto colado.** Agendamentos, sugestões, execuções de workflow, itens planejados e pedidos a bots guardam
//!   o que a pessoa ou o agent escreveu, e citar uma marca ali é conteúdo.
//! - **Roda uma vez**, ao abrir o banco ([`DONE`]), depois da cópia de segurança ([`pending`]) e dentro de uma transação só: falhou, nada muda e o
//!   banco não abre. Ninguém volta de versão, então o resto do código só conhece o formato novo.
//! - **O texto sai pelo leitor de [`crate::message_reader`]**, que só tira o que `compose` refaz igual.
//! - **Mexe no JSON cru**: um campo que esta versão não conhece continua lá. Uma linha ilegível fica como está e é contada no log.
//! - **A origem vai do mais certo ao menos** ([`Origins`]), e sem um sinal fica ausente em vez de errada.
//! - **Apagar do índice da busca varre o FTS inteiro**, então as linhas que mudaram saem juntas, e o gatilho que faria uma varredura por
//!   tarefa fica solto durante a transação.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

use anyhow::Context;
use rusqlite::{Connection, params};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::{has_setting, has_table};
use super::search::{index_events, index_tasks, task_update_trigger};
use crate::message_reader::{Known, identify, read};
use crate::model::MessageOrigin;
use crate::{assistant, manager};

/// A execução de workflow que abriu a tarefa.
const META_RUN: &str = "workflow-run.id";
/// Em `settings`: as mensagens deste banco já estão em partes.
pub(super) const DONE: &str = "message_format";

/// O que foi convertido, para o log.
#[derive(Debug, Default, PartialEq)]
struct Report {
    messages: usize,
    tasks: usize,
    unreadable: usize,
    /// Quantas partes de cada tipo, nas mensagens do log.
    parts: BTreeMap<String, usize>,
    /// Quantas mensagens do log de cada origem.
    origins: BTreeMap<String, usize>,
}

/// O banco tem tarefas e as mensagens delas ainda não foram convertidas: abri-lo muda o texto delas, e a cópia de segurança vem antes.
pub(super) fn pending(conn: &Connection) -> anyhow::Result<bool> {
    if !has_table(conn, "tasks")? || !conn.query_row("SELECT EXISTS (SELECT 1 FROM tasks)", [], |r| r.get::<_, bool>(0))? {
        return Ok(false);
    }
    Ok(!has_table(conn, "settings")? || !has_setting(conn, DONE)?)
}

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    if has_setting(conn, DONE)? {
        return Ok(());
    }
    let started = Instant::now();
    // O que ela põe de lado é pequeno e fica na memória: sem espaço em `/tmp`, a conversão falharia e o app não abriria.
    conn.execute_batch("PRAGMA temp_store = MEMORY")?;
    let report = convert(conn);
    conn.execute_batch("PRAGMA temp_store = DEFAULT")?;
    let report = report.context("não deu para converter as mensagens deste banco para o formato desta versão; elas ficaram como estavam")?;
    if report.messages + report.tasks > 0 {
        tracing::info!(
            "mensagens convertidas em {:?}: {} do log e {} tarefas; partes {:?}; origens {:?}",
            started.elapsed(), report.messages, report.tasks, report.parts, report.origins,
        );
    }
    if report.unreadable > 0 {
        tracing::warn!("{} linha(s) ilegível(is) ficaram como estavam ao converter as mensagens", report.unreadable);
    }
    Ok(())
}

fn convert(conn: &Connection) -> anyhow::Result<Report> {
    let mut report = Report::default();
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "DROP TRIGGER IF EXISTS search_task_update;
         CREATE TEMP TABLE IF NOT EXISTS reindex (task_id TEXT NOT NULL, seq INTEGER NOT NULL, PRIMARY KEY (task_id, seq)) WITHOUT ROWID;
         DELETE FROM temp.reindex;",
    )?;
    let mut tasks: HashMap<String, Map<String, Value>> = HashMap::new();
    let ids = {
        let mut stmt = tx.prepare("SELECT id, data FROM tasks")?;
        let mut rows = stmt.query([])?;
        let mut ids = Vec::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            ids.extend(Uuid::parse_str(&id));
            match serde_json::from_str(&row.get::<_, String>(1)?) {
                Ok(data) => drop(tasks.insert(id, data)),
                Err(_) => report.unreadable += 1,
            }
        }
        ids
    };
    let known = Names::load(&tx, &ids)?;
    let origins = Origins::load(&tx)?;
    let opened = convert_events(&tx, &tasks, &known, &origins, &mut report)?;
    for (id, mut data) in tasks {
        let (text, changed) = convert_task(&id, &mut data, opened.get(&id).cloned(), &known, &origins);
        if text {
            tx.execute("INSERT OR IGNORE INTO temp.reindex VALUES (?1, 0)", [&id])?;
        }
        if changed {
            tx.execute("UPDATE tasks SET data = ?2 WHERE id = ?1", params![id, serde_json::to_string(&data)?])?;
            report.tasks += 1;
        }
    }
    if tx.query_row("SELECT EXISTS (SELECT 1 FROM temp.reindex)", [], |r| r.get(0))? {
        tx.execute_batch("DELETE FROM search WHERE rowid IN (SELECT s.rowid FROM search s CROSS JOIN temp.reindex r ON r.task_id = s.task_id AND r.seq = s.seq)")?;
        index_tasks(&tx, "id IN (SELECT task_id FROM temp.reindex WHERE seq = 0)")?;
        index_events(&tx, "(task_id, seq) IN (SELECT task_id, seq FROM temp.reindex WHERE seq > 0)")?;
    }
    tx.execute_batch(&format!("{} DROP TABLE temp.reindex;", task_update_trigger()))?;
    tx.execute("INSERT INTO settings (key, data) VALUES (?1, 'true')", [DONE])?;
    tx.commit()?;
    Ok(report)
}

/// Converte as mensagens do log e devolve a origem da primeira de cada tarefa.
fn convert_events(
    tx: &Connection, tasks: &HashMap<String, Map<String, Value>>, known: &Names, origins: &Origins, report: &mut Report,
) -> anyhow::Result<HashMap<String, Opened>> {
    let mut opened: HashMap<String, Opened> = HashMap::new();
    // O `instr` vem antes: ler o JSON dos centenas de milhares de eventos que não são mensagem levaria muito mais.
    let rows: Vec<(String, i64, String)> = tx
        .prepare("SELECT task_id, seq, data FROM events WHERE instr(data, '\"user_message\"') > 0 ORDER BY task_id, seq")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (id, seq, data) in rows {
        let Ok(mut data) = serde_json::from_str::<Map<String, Value>>(&data) else {
            report.unreadable += 1;
            continue;
        };
        if data.get("type").is_none_or(|kind| kind != "user_message") {
            continue;
        }
        let first = !opened.contains_key(&id);
        let empty = Map::new();
        let found = convert_message(&mut data, "text", known, |sure| sure.or_else(|| {
            let task = tasks.get(&id).unwrap_or(&empty);
            if origins.invoked.contains(&(id.clone(), seq)) {
                (Some(MessageOrigin::Agent), None)
            } else if first {
                opening(task)
            } else {
                (origins.later(&id, task), None)
            }
        }));
        let Some(found) = found else { continue };
        *report.origins.entry(data.get("origin").and_then(Value::as_str).unwrap_or("ausente").to_owned()).or_default() += 1;
        for part in data.get("parts").and_then(Value::as_array).into_iter().flatten() {
            *report.parts.entry(part["type"].as_str().unwrap_or_default().to_owned()).or_default() += 1;
        }
        if first {
            opened.insert(id.clone(), found.origin);
        }
        if found.text {
            tx.execute("INSERT OR IGNORE INTO temp.reindex VALUES (?1, ?2)", params![id, seq])?;
        }
        tx.execute("UPDATE events SET data = ?3 WHERE task_id = ?1 AND seq = ?2", params![id, seq, serde_json::to_string(&data)?])?;
        report.messages += 1;
    }
    Ok(opened)
}

/// O pedido, a fila e a origem de uma tarefa. Diz se o texto do pedido mudou e se algo mudou.
fn convert_task(id: &str, data: &mut Map<String, Value>, opened: Option<Opened>, known: &Names, origins: &Origins) -> (bool, bool) {
    let before = data.clone();
    let task = before.clone();
    let text = convert_message(data, "prompt", known, |sure| opened.clone().unwrap_or_else(|| sure.or_else(|| opening(&task)))).is_some_and(|found| found.text);
    if let Some(queue) = data.get_mut("queue").and_then(Value::as_array_mut) {
        for message in queue.iter_mut().filter_map(Value::as_object_mut) {
            convert_message(message, "text", known, |sure| sure.or_else(|| (origins.later(id, &task), None)));
        }
    }
    (text, *data != before)
}

/// A origem e, quando é um plugin, o id dele.
type Opened = (Option<MessageOrigin>, Option<String>);

/// O que a própria mensagem prova da origem.
struct Sure(Option<MessageOrigin>);

impl Sure {
    fn or_else(self, other: impl FnOnce() -> Opened) -> Opened {
        if self.0.is_some() { (self.0, None) } else { other() }
    }
}

struct Converted {
    /// O texto deixou de ser o que era.
    text: bool,
    origin: Opened,
}

/// Separa o texto de `key` e grava `parts`, `origin` e `plugin`. `None`: a mensagem já está no formato novo, ou não tem texto.
fn convert_message(data: &mut Map<String, Value>, key: &str, known: &Names, origin: impl FnOnce(Sure) -> Opened) -> Option<Converted> {
    if data.contains_key("parts") || data.contains_key("origin") {
        return None;
    }
    let old = data.get(key)?.as_str()?;
    let mut message = read(old);
    identify(&mut message.parts, known);
    let text = message.text != old;
    let signed = ["author", "from"].iter().any(|key| data.get(*key).is_some_and(|who| !who.is_null()));
    let (origin, plugin) = origin(Sure(if signed { Some(MessageOrigin::Agent) } else { message.origin }));
    data.insert(key.to_owned(), message.text.into());
    if !message.parts.is_empty() {
        data.insert("parts".to_owned(), serde_json::to_value(&message.parts).ok()?);
    }
    if let Some(origin) = origin {
        data.insert("origin".to_owned(), serde_json::to_value(origin).ok()?);
    }
    if let Some(plugin) = &plugin {
        // O `origin` da tarefa divide o JSON com os campos dela: lá o nome é outro.
        data.insert(if key == "prompt" { "origin_plugin" } else { "plugin" }.to_owned(), plugin.clone().into());
    }
    Some(Converted { text, origin: (origin, plugin) })
}

/// Quem abriu a tarefa, pelo que o envio gravou nela.
fn opening(task: &Map<String, Value>) -> Opened {
    let empty = Map::new();
    let meta = task.get("meta").and_then(Value::as_object).unwrap_or(&empty);
    let set = |key: &str| task.get(key).filter(|value| !value.is_null());
    let bot = meta.contains_key("bot.id");
    let origin = if meta.contains_key(META_RUN) {
        Some(MessageOrigin::Workflow)
    } else if meta.keys().any(|key| key.starts_with("schedule.")) || (bot && meta.get("bot.source").is_some_and(|source| source != "manual")) {
        Some(MessageOrigin::Automation)
    } else if let Some(plugin) = meta.iter().find_map(|(key, value)| key.strip_suffix(".by").filter(|_| value == "plugin")) {
        return (Some(MessageOrigin::Plugin), Some(plugin.to_owned()));
    } else if meta.contains_key(assistant::META_FROM) || meta.contains_key(manager::hub::BOT_TERMINAL_META) {
        Some(MessageOrigin::Agent)
    } else if let Some(parent) = set("parent_id") {
        if set("review_of") == Some(parent) {
            Some(MessageOrigin::System)
        } else if bot || meta.keys().any(|key| key.starts_with("assistant.")) {
            // O usuário ou um agent: o que foi gravado não diz qual.
            None
        } else {
            Some(MessageOrigin::Agent)
        }
    } else {
        Some(MessageOrigin::User)
    };
    (origin, None)
}

/// O que as entregas de subtarefas dizem de quem escreveu.
struct Origins {
    /// As mensagens que uma entrega abriu: a tarefa e o `seq`.
    invoked: HashSet<(String, i64)>,
    /// As tarefas com entregas registradas.
    delivered: HashSet<String>,
}

impl Origins {
    /// A mesma regra de `comms::invoked_turn`: a entrega abriu a primeira mensagem depois dela, se nada começou ou parou a tarefa antes.
    fn load(tx: &Connection) -> rusqlite::Result<Self> {
        let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut stmt = tx.prepare("SELECT child, created_at FROM task_deliveries")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            children.entry(row.get(0)?).or_default().push(row.get(1)?);
        }
        let mut invoked = HashSet::new();
        let mut stmt = tx.prepare(
            "SELECT seq, json_extract(data, '$.ts'), json_extract(data, '$.type') = 'user_message' FROM events
             WHERE task_id = ?1 AND json_valid(data)
               AND (json_extract(data, '$.type') IN ('user_message', 'status') OR (json_extract(data, '$.type') = 'terminal' AND json_extract(data, '$.open') = 1))
             ORDER BY seq",
        )?;
        for (child, deliveries) in &children {
            let events: Vec<(i64, Option<String>, bool)> = stmt.query_map([child], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
            let events: Vec<_> = events.into_iter().filter_map(|(seq, ts, message)| Some((seq, instant(&ts?)?, message))).collect();
            for created in deliveries.iter().filter_map(|at| instant(at)) {
                if let Some((seq, _, true)) = events.iter().find(|(_, ts, _)| *ts >= created) {
                    invoked.insert((child.clone(), *seq));
                }
            }
        }
        Ok(Self { invoked, delivered: children.into_keys().collect() })
    }

    /// Quem escreveu uma mensagem que não abriu a tarefa nem foi pedida por uma entrega.
    fn later(&self, id: &str, task: &Map<String, Value>) -> Option<MessageOrigin> {
        let child = task.get("parent_id").is_some_and(|parent| !parent.is_null());
        (!child || self.delivered.contains(id)).then_some(MessageOrigin::User)
    }
}

fn instant(text: &str) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(text).ok()
}

/// As tarefas e os projetos do banco, para dar identidade às referências. `None`: mais de um com o mesmo começo ou nome.
#[derive(Default)]
struct Names {
    tasks: HashMap<String, Option<Uuid>>,
    projects: HashMap<String, Option<Uuid>>,
}

impl Names {
    fn load(tx: &Connection, tasks: &[Uuid]) -> rusqlite::Result<Self> {
        let mut names = Self::default();
        let add = |map: &mut HashMap<String, Option<Uuid>>, name: String, id: Uuid| {
            map.entry(name).and_modify(|found| *found = None).or_insert(Some(id));
        };
        for id in tasks {
            add(&mut names.tasks, id.simple().to_string()[..8].to_owned(), *id);
        }
        let mut stmt = tx.prepare("SELECT id, json_extract(data, '$.name') FROM projects WHERE json_valid(data)")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            if let (Ok(id), Some(name)) = (Uuid::parse_str(&row.get::<_, String>(0)?), row.get::<_, Option<String>>(1)?) {
                add(&mut names.projects, name, id);
            }
        }
        Ok(names)
    }
}

impl Known for Names {
    fn task(&self, prefix: &str) -> Option<Uuid> {
        self.tasks.get(prefix).copied().flatten()
    }

    fn project(&self, name: &str) -> Option<Uuid> {
        self.projects.get(name).copied().flatten()
    }
}

#[cfg(test)]
mod tests;
