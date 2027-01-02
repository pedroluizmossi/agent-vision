//! Abre uma cópia do banco com esta versão e conta o que o conversor das mensagens deixou nela:
//! `cargo run -p av-core --example converter -- <cópia.db> [<cópia de antes.db>]`. Nunca passe o banco em uso. Com a segunda cópia, que
//! só é lida, confere também se cada mensagem recomposta é a de antes.
use std::time::Instant;

use anyhow::{Context, Result};
use av_core::model::{MessagePart, compose};
use av_core::Store;
use rusqlite::{Connection, OpenFlags};

/// Cada mensagem do log e cada pedido: a chave, o texto e as partes.
fn said(conn: &Connection) -> Result<Vec<(String, String, Vec<MessagePart>)>> {
    let mut stmt = conn.prepare(
        "SELECT task_id || ':' || seq, json_extract(data, '$.text'), ifnull(json_extract(data, '$.parts'), '[]') FROM events
         WHERE instr(data, '\"user_message\"') > 0 AND json_extract(data, '$.type') = 'user_message'
         UNION ALL SELECT id, json_extract(data, '$.prompt'), ifnull(json_extract(data, '$.parts'), '[]') FROM tasks ORDER BY 1",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?)))?;
    rows.map(|row| { let (key, text, parts) = row?; Ok((key, text, serde_json::from_str(&parts)?)) }).collect()
}

fn main() -> Result<()> {
    let path = std::env::args().nth(1).context("diga o caminho da cópia do banco")?;
    let path = std::path::Path::new(&path);
    let start = Instant::now();
    drop(Store::open(path)?);
    println!("aberto em {:?}", start.elapsed());
    let start = Instant::now();
    drop(Store::open(path)?);
    println!("aberto de novo em {:?}", start.elapsed());
    let conn = Connection::open(path)?;
    let messages = "FROM events e WHERE instr(e.data, '\"user_message\"') > 0 AND json_extract(e.data, '$.type') = 'user_message'";
    let counts = [
        ("partes", format!("SELECT json_extract(p.value, '$.type'), count(*) FROM (SELECT e.data {messages}) e, json_each(e.data, '$.parts') p GROUP BY 1 ORDER BY 2 DESC")),
        ("origens das mensagens", format!("SELECT ifnull(json_extract(e.data, '$.origin'), 'ausente'), count(*) {messages} GROUP BY 1 ORDER BY 2 DESC")),
        ("origens das tarefas", "SELECT ifnull(json_extract(data, '$.origin'), 'ausente'), count(*) FROM tasks GROUP BY 1 ORDER BY 2 DESC".to_owned()),
    ];
    for (name, sql) in counts {
        println!("{name}:");
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            println!("  {}: {}", row.get::<_, String>(0)?, row.get::<_, i64>(1)?);
        }
    }
    if let Some(before) = std::env::args().nth(2) {
        let before = said(&Connection::open_with_flags(before, OpenFlags::SQLITE_OPEN_READ_ONLY)?)?;
        let after = said(&conn)?;
        anyhow::ensure!(before.len() == after.len(), "{} mensagens antes, {} depois", before.len(), after.len());
        let (mut same, mut spaces) = (0, 0);
        for ((key, old, _), (_, text, parts)) in before.iter().zip(&after) {
            let whole = compose(text, parts);
            if whole == *old {
                same += 1;
            } else if whole.split_whitespace().eq(old.split_whitespace()) {
                spaces += 1;
            } else {
                println!("diferente: {key}");
            }
        }
        println!("recompostas: {same} idênticas, {spaces} só com espaços diferentes, de {}", before.len());
    }
    Ok(())
}
