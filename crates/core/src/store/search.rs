//! Busca em texto (FTS) das tarefas e dos eventos.

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

use crate::command_results::{CLOSE, OPEN};
use crate::model::{SearchHit, SearchResult};
use super::{Store, StoreFilter, has_table};

/// Texto pesquisável de cada linha de `events` (só o que uma pessoa leria: mensagens, resultado,
/// erros e ferramentas). `NULL` deixa o evento fora do índice. Da mensagem do usuário sai o resultado dos comandos, como em
/// [`crate::command_results::own_text`]; a que só levou comandos fica de fora.
fn event_text() -> String {
    let text = "json_extract(NEW.data, '$.text')";
    let open = format!("instr(char(10, 10) || {text}, char(10, 10) || '{OPEN}' || char(10))");
    let own = format!(
        "CASE WHEN {open} > 0 AND rtrim({text}, char(10) || ' ') LIKE '%{CLOSE}'
         THEN nullif(substr({text}, 1, max({open} - 3, 0)), '') ELSE {text} END"
    );
    format!("CASE json_extract(NEW.data, '$.type')
    WHEN 'user_message' THEN {own}
    WHEN 'message' THEN json_extract(NEW.data, '$.text')
    WHEN 'result' THEN json_extract(NEW.data, '$.text')
    WHEN 'error' THEN json_extract(NEW.data, '$.message')
    WHEN 'tool_call' THEN json_extract(NEW.data, '$.name') || ' ' || substr(json_extract(NEW.data, '$.input'), 1, 2000)
    END")
}

const TASK_TEXT: &str = "json_extract(NEW.data, '$.prompt') || ' ' || ifnull(json_extract(NEW.data, '$.role'), '')
    || ' ' || ifnull(json_extract(NEW.data, '$.summary'), '') || ' ' || ifnull(json_extract(NEW.data, '$.title'), '')";

/// Índice FTS5 de tarefas (seq 0: prompt, função, resultado e título) e eventos, mantido por triggers.
/// Num banco antigo, a tabela nasce e é preenchida com o que já existe.
pub(super) fn init_search(conn: &Connection) -> anyhow::Result<()> {
    let exists = has_table(conn, "search")?;
    let event_text = event_text();
    // Troque uma vez o gatilho antigo: o que varria o FTS a cada evento novo, ou o que guardava o resultado dos comandos.
    // Vai na mesma transação que instala a conferência pela chave de events.
    let tx = conn.unchecked_transaction()?;
    let migrated: bool = tx.query_row(
        "SELECT count(*) = 2 FROM sqlite_master WHERE type = 'trigger'
         AND (name = 'search_event_replace' OR (name = 'search_event_insert' AND instr(sql, ?1) > 0))",
        [OPEN], |row| row.get(0),
    )?;
    if !migrated {
        tx.execute_batch("DROP TRIGGER IF EXISTS search_event_insert")?;
    }
    // O texto da tarefa muda pouco e ela é gravada a toda hora: apagar a linha antiga varre o FTS inteiro, então só quando o
    // texto muda. O gatilho de um banco de antes desta condição é trocado uma vez.
    let old_text = TASK_TEXT.replace("NEW.", "OLD.");
    let changed = format!("({TASK_TEXT}) IS NOT ({old_text})");
    let conditional: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'trigger' AND name = 'search_task_update' AND instr(sql, ?1) > 0)",
        [&changed], |row| row.get(0),
    )?;
    if !conditional {
        tx.execute_batch("DROP TRIGGER IF EXISTS search_task_update; DROP TRIGGER IF EXISTS search_task_insert;")?;
    }
    tx.execute_batch(&format!(
        "CREATE VIRTUAL TABLE IF NOT EXISTS search USING fts5(
             task_id UNINDEXED, seq UNINDEXED, kind UNINDEXED, text,
             tokenize = 'unicode61 remove_diacritics 2'
         );
         CREATE TRIGGER IF NOT EXISTS search_task_insert AFTER INSERT ON tasks BEGIN
             INSERT INTO search (task_id, seq, kind, text) VALUES (NEW.id, 0, 'task', {TASK_TEXT});
         END;
         CREATE TRIGGER IF NOT EXISTS search_task_update AFTER UPDATE OF data ON tasks WHEN {changed} BEGIN
             DELETE FROM search WHERE task_id = OLD.id AND seq = 0;
             INSERT INTO search (task_id, seq, kind, text) VALUES (NEW.id, 0, 'task', {TASK_TEXT});
         END;
         CREATE TRIGGER IF NOT EXISTS search_task_delete AFTER DELETE ON tasks BEGIN
             DELETE FROM search WHERE task_id = OLD.id;
         END;
         CREATE TRIGGER IF NOT EXISTS search_event_replace BEFORE INSERT ON events
         WHEN EXISTS (SELECT 1 FROM events WHERE task_id = NEW.task_id AND seq = NEW.seq) BEGIN
             DELETE FROM search WHERE task_id = NEW.task_id AND seq = NEW.seq;
         END;
         CREATE TRIGGER IF NOT EXISTS search_event_insert AFTER INSERT ON events
         WHEN ({event_text}) IS NOT NULL BEGIN
             INSERT INTO search (task_id, seq, kind, text)
             VALUES (NEW.task_id, NEW.seq, json_extract(NEW.data, '$.type'), {event_text});
         END;"
    ))?;
    if !exists {
        let old = |sql: &str| sql.replace("NEW.", "");
        tx.execute_batch(&format!(
            "INSERT INTO search (task_id, seq, kind, text) SELECT id, 0, 'task', {} FROM tasks;
             INSERT INTO search (task_id, seq, kind, text)
             SELECT task_id, seq, json_extract(data, '$.type'), {} FROM events WHERE ({}) IS NOT NULL;",
            old(TASK_TEXT),
            old(&event_text),
            old(&event_text),
        ))?;
    } else if !conditional {
        // Um banco de antes de o título entrar no índice: refaz só a linha das tarefas que têm um.
        let titled = "ifnull(json_extract(data, '$.title'), '') <> ''";
        tx.execute_batch(&format!(
            "DELETE FROM search WHERE seq = 0 AND task_id IN (SELECT id FROM tasks WHERE {titled});
             INSERT INTO search (task_id, seq, kind, text) SELECT id, 0, 'task', {} FROM tasks WHERE {titled};",
            TASK_TEXT.replace("NEW.", ""),
        ))?;
    }
    tx.commit()?;
    Ok(())
}

/// Palavras de uma consulta.
const MAX_TERMS: usize = 12;

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty())
}

/// O que a pessoa pôs entre aspas, como o FTS5 lê: as palavras nessa ordem.
fn phrase_term(phrase: &str) -> Option<String> {
    let words: Vec<&str> = words(phrase).take(MAX_TERMS).collect();
    (!words.is_empty()).then(|| format!("\"{}\"", words.join(" ")))
}

/// Transforma o que a pessoa digitou numa consulta FTS5 segura: cada palavra vira um prefixo
/// entre aspas, todas obrigatórias, e o que a pessoa pôs entre aspas, uma frase nessa ordem. `None` se não sobrar palavra.
pub fn fts_query(text: &str) -> Option<String> {
    let mut terms: Vec<String> = Vec::new();
    for part in phrases(text) {
        match part {
            Quoted::Phrase(phrase) => terms.extend(phrase_term(phrase)),
            Quoted::Loose(text) => terms.extend(words(text).take(MAX_TERMS).map(|w| format!("\"{w}\"*"))),
        }
    }
    terms.truncate(MAX_TERMS);
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// Palavras que estão em quase todo texto: numa consulta que aceita qualquer uma, trariam o banco inteiro sem dizer nada.
const COMMON: &[&str] = &[
    "a", "o", "e", "é", "as", "os", "ao", "aos", "à", "às", "um", "uma", "uns", "umas", "de", "do", "da", "dos", "das", "em", "no", "na", "nos",
    "nas", "por", "pelo", "pela", "para", "pra", "com", "sem", "que", "qual", "quais", "quem", "como", "onde", "quando", "se", "ou", "mas", "não",
    "nao", "já", "ja", "foi", "ser", "são", "sao", "está", "esta", "este", "esse", "essa", "isso", "isto", "ele", "ela", "eu", "eles", "elas", "me",
    "meu", "minha", "seu", "sua", "tem", "ter", "mais", "the", "an", "of", "to", "in", "on", "at", "is", "are", "was", "and", "or", "for", "with",
    "that", "this", "it", "what", "which", "how", "where", "when", "who", "did", "does", "do", "we", "you", "my", "be", "by", "from", "not",
];

/// Trechos que a busca por parte das palavras lê, somando as palavras: ordenar custa por trecho.
const MAX_PARTIAL_HITS: i64 = 20_000;

/// A mesma busca aceitando só parte das palavras, para completar a de [`fts_query`]. A frase entre aspas continua obrigatória, e as
/// palavras soltas só ordenam. Sem frase, entram as palavras mais raras até [`MAX_PARTIAL_HITS`]. A que passa disso sozinha fica de
/// fora: quase não pesa na relevância e traria o banco inteiro. `None`: não acharia nada além do que a outra acha.
fn fts_partial(conn: &Connection, text: &str) -> anyhow::Result<Option<String>> {
    let (mut required, mut any, mut loose) = (Vec::new(), Vec::new(), 0);
    for part in phrases(text) {
        match part {
            Quoted::Phrase(phrase) => required.extend(phrase_term(phrase)),
            Quoted::Loose(text) => {
                for word in words(text) {
                    loose += 1;
                    // Um prefixo curto também alcançaria quase tudo.
                    let prefix = if word.chars().count() > 2 { "*" } else { "" };
                    let term = format!("\"{word}\"{prefix}");
                    if !COMMON.contains(&word.to_lowercase().as_str()) && !any.contains(&term) {
                        any.push(term);
                    }
                }
            }
        }
    }
    required.truncate(MAX_TERMS);
    any.truncate(MAX_TERMS);
    if loose == 0 || (required.is_empty() && loose < 2) {
        return Ok(None);
    }
    let mut count = conn.prepare("SELECT count(*) FROM (SELECT 1 FROM search WHERE search MATCH ?1 LIMIT ?2)")?;
    let mut hits = |term: &str| count.query_row((term, MAX_PARTIAL_HITS), |r| r.get::<_, i64>(0));
    let fits = |hits: i64| (1..MAX_PARTIAL_HITS).contains(&hits);
    let phrases = required.join(" AND ");
    if !required.is_empty() && !fits(hits(&phrases)?) {
        return Ok(None);
    }
    let mut counted = Vec::new();
    for term in any {
        counted.push((hits(&term)?, term));
    }
    counted.retain(|(hits, _)| fits(*hits));
    counted.sort_by_key(|(hits, _)| *hits);
    let mut total = 0;
    let kept = counted.into_iter().take_while(|(hits, _)| {
        total += hits;
        total <= MAX_PARTIAL_HITS
    });
    let kept: Vec<String> = kept.map(|(_, term)| term).collect();
    if required.is_empty() {
        return Ok((!kept.is_empty()).then(|| kept.join(" OR ")));
    }
    Ok(Some(kept.iter().fold(format!("{phrases} AND ({}", required[0]), |sql, term| format!("{sql} OR {term}")) + ")"))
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
pub(super) fn search_sql(query: String, scope: &StoreFilter) -> (String, Vec<Value>) {
    // Os melhores trechos de cada tarefa, antes do limite: uma conversa que repete o termo não esconde as outras. O índice é
    // lido só duas vezes: com `best` à esquerda do `CROSS JOIN`, o SQLite refaria a busca para cada trecho escolhido, e uma palavra curta levaria
    // minutos.
    let mut sql = String::from(
        "WITH hits AS MATERIALIZED (
             SELECT s.rowid AS hit, s.task_id, s.rank AS score FROM search s JOIN tasks t ON t.id = s.task_id WHERE search MATCH ?1",
    );
    let mut args = vec![Value::from(query)];
    scope.push_where(&mut sql, &mut args, false);
    sql.push_str(
        "), best AS MATERIALIZED (
             SELECT hit, score FROM (
                 SELECT hit, score, ROW_NUMBER() OVER (PARTITION BY task_id ORDER BY score, hit) AS n FROM hits
             ) WHERE n <= 3 ORDER BY score, hit LIMIT 500
         )
         SELECT s.task_id, s.seq, s.kind, snippet(search, 3, ?, ?, '…', 16), t.data,
             CASE WHEN s.kind = 'user_message' THEN (SELECT json_extract(e.data, '$.author.name') FROM events e WHERE e.task_id = s.task_id AND e.seq = s.seq) END
         FROM search s CROSS JOIN best ON best.hit = s.rowid JOIN tasks t ON t.id = s.task_id
         WHERE search MATCH ?1 ORDER BY best.score, best.hit",
    );
    args.extend([Value::from(MARK_START.to_string()), MARK_END.to_string().into()]);
    (sql, args)
}

impl Store {
    /// Busca de texto em tarefas e eventos. Devolve as tarefas na ordem de relevância, cada uma
    /// com até 3 trechos: primeiro as que têm todas as palavras e, se sobrar lugar, as que têm parte delas.
    pub fn search(&self, text: &str, limit: usize) -> anyhow::Result<Vec<SearchResult>> {
        self.search_in(text, limit, &StoreFilter::default())
    }

    pub(crate) fn search_in(&self, text: &str, limit: usize, scope: &StoreFilter) -> anyhow::Result<Vec<SearchResult>> {
        let Some(query) = fts_query(text) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        self.search_into(query, limit, scope, &mut out)?;
        if out.len() < limit {
            let partial = fts_partial(&self.read(), text)?;
            if let Some(query) = partial {
                self.search_into(query, limit, scope, &mut out)?;
            }
        }
        Ok(out)
    }

    /// Acrescenta a `out`, até `limit`, as tarefas de `query` que ainda não estão ali.
    fn search_into(&self, query: String, limit: usize, scope: &StoreFilter, out: &mut Vec<SearchResult>) -> anyhow::Result<()> {
        let known: std::collections::HashSet<String> = out.iter().map(|r| r.task.id.to_string()).collect();
        let conn = self.read();
        let (sql, args) = search_sql(query, scope);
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
                ))
            },
        )?;
        for row in rows {
            let (task_id, seq, kind, snippet, data, author) = row?;
            if known.contains(&task_id) {
                continue;
            }
            let hit = SearchHit { seq: seq as u64, kind, snippet, author };
            if let Some(result) = out.iter_mut().find(|r| r.task.id.to_string() == task_id) {
                if result.hits.len() < 3 {
                    result.hits.push(hit);
                }
                continue;
            }
            if out.len() >= limit {
                continue;
            }
            out.push(SearchResult { task: serde_json::from_str(&data)?, hits: vec![hit] });
        }
        Ok(())
    }
}
