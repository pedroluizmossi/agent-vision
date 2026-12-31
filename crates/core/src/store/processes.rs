//! As CLIs de tarefa que este daemon abriu (`agent_processes`), para a subida seguinte encerrar as que sobreviverem a uma queda dele
//! (regras em `manager/leftovers.rs`). A linha fica depois de a CLI sair: quem lê confere se o processo ainda é o mesmo, e a subida
//! esvazia a tabela.

use rusqlite::{Connection, params};
use uuid::Uuid;

use super::Store;

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS agent_processes (pid INTEGER PRIMARY KEY, birth TEXT NOT NULL, task TEXT NOT NULL);")?;
    Ok(())
}

impl Store {
    pub(crate) fn process_opened(&self, pid: u32, birth: &str, task: Uuid) -> anyhow::Result<()> {
        // O número de uma que já saiu pode voltar em outra.
        self.conn().execute(
            "INSERT INTO agent_processes (pid, birth, task) VALUES (?1, ?2, ?3)
             ON CONFLICT(pid) DO UPDATE SET birth = excluded.birth, task = excluded.task",
            params![pid, birth, task.to_string()],
        )?;
        Ok(())
    }

    /// O pid e o [`crate::process::birth`] das anotadas.
    pub(crate) fn opened_processes(&self) -> anyhow::Result<Vec<(u32, String)>> {
        let conn = self.conn();
        let mut rows = conn.prepare("SELECT pid, birth FROM agent_processes")?;
        Ok(rows.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn forget_processes(&self) -> anyhow::Result<()> {
        self.conn().execute("DELETE FROM agent_processes", [])?;
        Ok(())
    }
}
