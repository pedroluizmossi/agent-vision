//! Busca em texto (FTS) das tarefas e dos eventos.

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

use crate::model::{OriginFilter, SearchHit, SearchResult};
use super::{Store, StoreFilter, has_table};

/// Texto pesquisável de cada linha de `events` (só o que uma pessoa leria: mensagens, resultado,
/// erros e ferramentas). `NULL` deixa o evento fora do índice. Da mensagem do usuário, só o que foi escrito.
const EVENT_TEXT: &str = "CASE json_extract(NEW.data, '$.type')
    WHEN 'user_message' THEN nullif(json_extract(NEW.data, '$.text'), '')
    WHEN 'message' THEN json_extract(NEW.data, '$.text')
    WHEN 'result' THEN json_extract(NEW.data, '$.text')
    WHEN 'error' THEN json_extract(NEW.data, '$.message')
    WHEN 'tool_call' THEN json_extract(NEW.data, '$.name') || ' ' || substr(json_extract(NEW.data, '$.input'), 1, 2000)
    END";

/// O nome e o endereço do que a mensagem ou o pedido citou, das partes dele. `NULL` sem nenhuma. Fica numa linha própria, com outro
/// `kind`: é assim que o achado diz que veio do citado ([`SearchHit::cited`]).
pub(super) const CITED: &str = "(SELECT group_concat(concat_ws(' ',
        coalesce(nullif(json_extract(part.value, '$.label'), ''), json_extract(part.value, '$.title')), json_extract(part.value, '$.url')), ' ')
    FROM json_each(NEW.data, '$.parts') part WHERE json_extract(part.value, '$.type') IN ('reference', 'plugin'))";
const CITED_TASK: &str = "cited_task";
const CITED_MESSAGE: &str = "cited_message";

const TASK_TEXT: &str = "json_extract(NEW.data, '$.prompt') || ' ' || ifnull(json_extract(NEW.data, '$.role'), '')
    || ' ' || ifnull(json_extract(NEW.data, '$.summary'), '') || ' ' || ifnull(json_extract(NEW.data, '$.title'), '')";

/// Índice FTS5 de tarefas (seq 0: prompt, função, resultado e título) e eventos, mantido por triggers.
/// Num banco antigo, a tabela nasce e é preenchida com o que já existe.
pub(super) fn init_search(conn: &Connection) -> anyhow::Result<()> {
    let exists = has_table(conn, "search")?;
    // Troque uma vez o gatilho antigo: o que varria o FTS a cada evento novo, ou o de antes das partes.
    // Vai na mesma transação que instala a conferência pela chave de events.
    let tx = conn.unchecked_transaction()?;
    let migrated: bool = tx.query_row(
        "SELECT count(*) = 2 FROM sqlite_master WHERE type = 'trigger'
         AND (name = 'search_event_replace' OR (name = 'search_event_insert' AND instr(sql, ?1) > 0))",
        [CITED_MESSAGE], |row| row.get(0),
    )?;
    if !migrated {
        tx.execute_batch("DROP TRIGGER IF EXISTS search_event_insert")?;
    }
    // O texto da tarefa muda pouco e ela é gravada a toda hora: apagar a linha antiga varre o FTS inteiro, então só quando o
    // texto muda. O gatilho de um banco de antes desta condição é trocado uma vez.
    let changed = task_text_changed();
    let conditional: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'trigger' AND name = 'search_task_update' AND instr(sql, ?1) > 0)",
        [&changed], |row| row.get(0),
    )?;
    let cites: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'trigger' AND name = 'search_task_insert' AND instr(sql, ?1) > 0)",
        [CITED_TASK], |row| row.get(0),
    )?;
    if !conditional || !cites {
        tx.execute_batch("DROP TRIGGER IF EXISTS search_task_update; DROP TRIGGER IF EXISTS search_task_insert;")?;
    }
    tx.execute_batch(&format!(
        "CREATE VIRTUAL TABLE IF NOT EXISTS search USING fts5(
             task_id UNINDEXED, seq UNINDEXED, kind UNINDEXED, text,
             tokenize = 'unicode61 remove_diacritics 2'
         );
         CREATE TRIGGER IF NOT EXISTS search_task_insert AFTER INSERT ON tasks BEGIN
             INSERT INTO search (task_id, seq, kind, text) VALUES (NEW.id, 0, 'task', {TASK_TEXT});
             INSERT INTO search (task_id, seq, kind, text) SELECT NEW.id, 0, '{CITED_TASK}', {CITED} WHERE {CITED} IS NOT NULL;
         END;
         {task_update}
         CREATE TRIGGER IF NOT EXISTS search_task_delete AFTER DELETE ON tasks BEGIN
             DELETE FROM search WHERE task_id = OLD.id;
         END;
         CREATE TRIGGER IF NOT EXISTS search_event_replace BEFORE INSERT ON events
         WHEN EXISTS (SELECT 1 FROM events WHERE task_id = NEW.task_id AND seq = NEW.seq) BEGIN
             DELETE FROM search WHERE task_id = NEW.task_id AND seq = NEW.seq;
         END;
         CREATE TRIGGER IF NOT EXISTS search_event_insert AFTER INSERT ON events
         WHEN ({EVENT_TEXT}) IS NOT NULL OR json_extract(NEW.data, '$.parts') IS NOT NULL BEGIN
             INSERT INTO search (task_id, seq, kind, text)
             SELECT NEW.task_id, NEW.seq, json_extract(NEW.data, '$.type'), {EVENT_TEXT} WHERE ({EVENT_TEXT}) IS NOT NULL;
             INSERT INTO search (task_id, seq, kind, text) SELECT NEW.task_id, NEW.seq, '{CITED_MESSAGE}', {CITED} WHERE {CITED} IS NOT NULL;
         END;",
        task_update = task_update_trigger(),
    ))?;
    if !exists {
        index_tasks(&tx, "1")?;
        index_events(&tx, "1")?;
    } else if !conditional {
        // Um banco de antes de o título entrar no índice: refaz só a linha das tarefas que têm um.
        let titled = "ifnull(json_extract(data, '$.title'), '') <> ''";
        tx.execute_batch(&format!("DELETE FROM search WHERE seq = 0 AND task_id IN (SELECT id FROM tasks WHERE {titled});"))?;
        index_tasks(&tx, titled)?;
    }
    tx.commit()?;
    Ok(())
}

fn task_text_changed() -> String {
    format!("({TASK_TEXT}) IS NOT ({})", TASK_TEXT.replace("NEW.", "OLD."))
}

/// O gatilho que refaz as linhas de uma tarefa. Quem muda muitas de uma vez o solta antes: ele varre o FTS a cada uma.
pub(super) fn task_update_trigger() -> String {
    format!(
        "CREATE TRIGGER IF NOT EXISTS search_task_update AFTER UPDATE OF data ON tasks
         WHEN {} OR json_extract(NEW.data, '$.parts') IS NOT json_extract(OLD.data, '$.parts') BEGIN
             DELETE FROM search WHERE task_id = OLD.id AND seq = 0;
             INSERT INTO search (task_id, seq, kind, text) VALUES (NEW.id, 0, 'task', {TASK_TEXT});
             INSERT INTO search (task_id, seq, kind, text) SELECT NEW.id, 0, '{CITED_TASK}', {CITED} WHERE {CITED} IS NOT NULL;
         END;",
        task_text_changed(),
    )
}

/// Põe no índice as tarefas que casam com `filter`. Quem chama já tirou as linhas antigas delas.
pub(super) fn index_tasks(conn: &Connection, filter: &str) -> rusqlite::Result<()> {
    let (text, cited) = (TASK_TEXT.replace("NEW.", "tasks."), CITED.replace("NEW.", "tasks."));
    conn.execute_batch(&format!(
        "INSERT INTO search (task_id, seq, kind, text) SELECT id, 0, 'task', {text} FROM tasks WHERE {filter};
         INSERT INTO search (task_id, seq, kind, text) SELECT id, 0, '{CITED_TASK}', {cited} FROM tasks WHERE ({filter}) AND {cited} IS NOT NULL;"
    ))
}

/// O mesmo para os eventos.
pub(super) fn index_events(conn: &Connection, filter: &str) -> rusqlite::Result<()> {
    let (text, cited) = (EVENT_TEXT.replace("NEW.", "events."), CITED.replace("NEW.", "events."));
    conn.execute_batch(&format!(
        "INSERT INTO search (task_id, seq, kind, text)
         SELECT task_id, seq, json_extract(data, '$.type'), {text} FROM events WHERE ({filter}) AND ({text}) IS NOT NULL;
         INSERT INTO search (task_id, seq, kind, text)
         SELECT task_id, seq, '{CITED_MESSAGE}', {cited} FROM events
         WHERE ({filter}) AND json_extract(data, '$.parts') IS NOT NULL AND {cited} IS NOT NULL;"
    ))
}

/// Transforma o que a pessoa digitou numa consulta FTS5 segura: cada palavra vira um prefixo
/// entre aspas, todas obrigatórias, e o que a pessoa pôs entre aspas, uma frase nessa ordem. `None` se não sobrar palavra.
pub fn fts_query(text: &str) -> Option<String> {
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).take(12).map(str::to_owned).collect()
    };
    let mut terms: Vec<String> = Vec::new();
    for part in phrases(text) {
        match part {
            Quoted::Phrase(phrase) => terms.extend(Some(words(phrase)).filter(|w| !w.is_empty()).map(|w| format!("\"{}\"", w.join(" ")))),
            Quoted::Loose(text) => terms.extend(words(text).into_iter().map(|w| format!("\"{w}\"*"))),
        }
    }
    terms.truncate(12);
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// Um pedaço do que a pessoa digitou na busca.
pub(crate) enum Quoted<'a> {
    Loose(&'a str),
    /// Entre aspas, que fecham.
    Phrase(&'a str),
}

/// Separa as frases entre aspas do resto; a aspa sem par é texto comum.
pub(crate) fn phrases(text: &str) -> Vec<Quoted<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((before, (phrase, after))) = rest.split_once('"').and_then(|(before, tail)| Some((before, tail.split_once('"')?))) {
        out.push(Quoted::Loose(before));
        out.push(Quoted::Phrase(phrase));
        rest = after;
    }
    out.push(Quoted::Loose(rest));
    out
}

/// Marcadores do trecho encontrado em [`SearchHit::snippet`]: o app destaca o que fica entre eles.
pub const MARK_START: char = '\u{2}';
pub const MARK_END: char = '\u{3}';

/// A consulta de [`Store::search_in`] e os argumentos dela.
/// Com `origin`, ficam só os pedidos e as mensagens daquelas origens: a resposta do agent não é de nenhuma.
pub(super) fn search_sql(query: String, scope: &StoreFilter, origin: &OriginFilter) -> (String, Vec<Value>) {
    // De quem é o achado `s` da tarefa `t`. `NULL` quando não se sabe ou o trecho não é de um pedido.
    let asked = format!(
        "CASE WHEN s.kind IN ('task', '{CITED_TASK}') THEN json_extract(t.data, '$.origin')
              WHEN s.kind IN ('user_message', '{CITED_MESSAGE}') THEN (SELECT json_extract(e.data, '$.origin') FROM events e WHERE e.task_id = s.task_id AND e.seq = s.seq) END"
    );
    // Os melhores trechos de cada tarefa, antes do limite: uma conversa que repete o termo não esconde as outras. O índice é
    // lido só duas vezes: com `best` à esquerda do `CROSS JOIN`, o SQLite refaria a busca para cada trecho escolhido, e uma palavra curta levaria
    // minutos.
    let mut sql = String::from(
        "WITH hits AS MATERIALIZED (
             SELECT s.rowid AS hit, s.task_id, s.rank AS score FROM search s JOIN tasks t ON t.id = s.task_id WHERE search MATCH ?1",
    );
    let mut args = vec![Value::from(query)];
    scope.push_where(&mut sql, &mut args, false);
    if let Some(names) = origin.names() {
        sql.push_str(&format!(
            " AND s.kind IN ('task', '{CITED_TASK}', 'user_message', '{CITED_MESSAGE}') AND ifnull({asked}, 'unknown') IN (SELECT value FROM json_each(?))"
        ));
        args.push(names.into());
    }
    sql.push_str(&format!(
        "), best AS MATERIALIZED (
             SELECT hit, score FROM (
                 SELECT hit, score, ROW_NUMBER() OVER (PARTITION BY task_id ORDER BY score, hit) AS n FROM hits
             ) WHERE n <= 3 ORDER BY score, hit LIMIT 500
         )
         SELECT s.task_id, s.seq, s.kind, snippet(search, 3, ?, ?, '…', 16), t.data,
             CASE WHEN s.kind IN ('user_message', 'cited_message') THEN (SELECT json_extract(e.data, '$.author.name') FROM events e WHERE e.task_id = s.task_id AND e.seq = s.seq) END,
             {asked}
         FROM search s CROSS JOIN best ON best.hit = s.rowid JOIN tasks t ON t.id = s.task_id
         WHERE search MATCH ?1 ORDER BY best.score, best.hit",
    ));
    args.extend([Value::from(MARK_START.to_string()), MARK_END.to_string().into()]);
    (sql, args)
}

impl Store {
    /// Busca de texto em tarefas e eventos. Devolve as tarefas na ordem de relevância, cada uma
    /// com até 3 trechos.
    pub fn search(&self, text: &str, limit: usize) -> anyhow::Result<Vec<SearchResult>> {
        self.search_in(text, limit, &StoreFilter::default(), &OriginFilter::default())
    }

    pub(crate) fn search_in(&self, text: &str, limit: usize, scope: &StoreFilter, origin: &OriginFilter) -> anyhow::Result<Vec<SearchResult>> {
        let Some(query) = fts_query(text) else {
            return Ok(Vec::new());
        };
        let conn = self.read();
        let (sql, args) = search_sql(query, scope, origin);
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(
            params_from_iter(args),
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                ))
            },
        )?;
        let mut out: Vec<SearchResult> = Vec::new();
        for row in rows {
            let (task_id, seq, kind, snippet, data, author, origin) = row?;
            let origin = origin.and_then(|name| serde_json::from_value(name.into()).ok());
            let (kind, cited) = match kind.as_str() {
                CITED_TASK => ("task".to_owned(), true),
                CITED_MESSAGE => ("user_message".to_owned(), true),
                _ => (kind, false),
            };
            let hit = SearchHit { seq: seq as u64, kind, snippet, origin, author, cited };
            if let Some(result) = out.iter_mut().find(|r| r.task.id.to_string() == task_id) {
                // A mensagem achada pelos dois lados aparece uma vez, pelo que foi escrito.
                if let Some(same) = result.hits.iter_mut().find(|h| h.seq == hit.seq) {
                    if same.cited {
                        *same = hit;
                    }
                } else if result.hits.len() < 3 {
                    result.hits.push(hit);
                }
                continue;
            }
            if out.len() >= limit {
                continue;
            }
            out.push(SearchResult { task: serde_json::from_str(&data)?, hits: vec![hit] });
        }
        Ok(out)
    }
}
