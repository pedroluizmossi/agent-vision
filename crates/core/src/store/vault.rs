//! Os nomes do cofre (`vault_names`): só o nome e a data em que foi definido, e o histórico de cada nome
//! (`vault_events`: o que aconteceu e quando). **O valor nunca passa por aqui**: ele fica no chaveiro do sistema
//! (`av-daemon`, `vault.rs`), e nenhum tipo ou consulta deste módulo o conhece. A tabela de nomes existe para listar
//! o que o cofre guarda (o chaveiro não lista só os nossos) e para o app mostrar quais nomes faltam.
//!
//! O histórico guarda só a ação (`created`, `changed`, `deleted`) e a hora, no máximo [`MAX_VAULT_EVENTS`] por nome.
//! Ele continua depois de apagar o nome, para quem definir de novo ver o que houve antes.

use chrono::{DateTime, Utc};
use rusqlite::{Connection, params};
use serde::Serialize;

use super::{Store, utc};

/// Quantos registros do histórico cada nome guarda (os mais antigos saem).
pub const MAX_VAULT_EVENTS: usize = 100;

/// Um segredo do cofre, sem o valor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultName {
    pub name: String,
    /// Quando o nome entrou no cofre (trocar o valor não muda).
    pub created_at: DateTime<Utc>,
    /// A última vez que o valor foi trocado; `None` se nunca foi.
    pub changed_at: Option<DateTime<Utc>>,
}

/// O que aconteceu com um nome do cofre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultAction {
    /// O nome recebeu um valor pela primeira vez (ou de novo depois de apagado).
    Created,
    /// O valor foi trocado.
    Changed,
    /// O valor e o nome saíram do cofre.
    Deleted,
}

impl VaultAction {
    fn as_str(self) -> &'static str {
        match self {
            VaultAction::Created => "created",
            VaultAction::Changed => "changed",
            VaultAction::Deleted => "deleted",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "created" => Some(VaultAction::Created),
            "changed" => Some(VaultAction::Changed),
            "deleted" => Some(VaultAction::Deleted),
            _ => None,
        }
    }
}

/// Um registro do histórico de um nome: a ação e quando. Nunca o valor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VaultEvent {
    pub action: VaultAction,
    pub at: DateTime<Utc>,
}

pub(super) fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS vault_names (name TEXT PRIMARY KEY, created_at TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS vault_events (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             name TEXT NOT NULL,
             action TEXT NOT NULL,
             at TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS vault_events_name ON vault_events(name, id);",
    )?;
    Ok(())
}

/// Grava um registro do histórico e tira os mais antigos que passam do teto.
fn record(conn: &Connection, name: &str, action: VaultAction, at: &str) -> anyhow::Result<()> {
    conn.execute("INSERT INTO vault_events (name, action, at) VALUES (?1, ?2, ?3)", params![name, action.as_str(), at])?;
    conn.execute(
        "DELETE FROM vault_events WHERE name = ?1 AND id NOT IN
             (SELECT id FROM vault_events WHERE name = ?1 ORDER BY id DESC LIMIT ?2)",
        params![name, MAX_VAULT_EVENTS as i64],
    )?;
    Ok(())
}

impl Store {
    /// Registra o nome e anota no histórico: `created` na primeira vez, `changed` quando ele já existia (a pessoa
    /// trocou o valor). A data de criação é a da primeira vez.
    pub fn vault_add(&self, name: &str) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let now = Utc::now().to_rfc3339();
        let inserted = tx.execute(
            "INSERT INTO vault_names (name, created_at) VALUES (?1, ?2) ON CONFLICT(name) DO NOTHING",
            params![name, now],
        )? > 0;
        record(&tx, name, if inserted { VaultAction::Created } else { VaultAction::Changed }, &now)?;
        tx.commit()?;
        Ok(())
    }

    /// Tira o nome e anota `deleted` no histórico. Devolve se ele estava registrado (só então há o que anotar).
    pub fn vault_remove(&self, name: &str) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let removed = tx.execute("DELETE FROM vault_names WHERE name = ?1", [name])? > 0;
        if removed {
            record(&tx, name, VaultAction::Deleted, &Utc::now().to_rfc3339())?;
        }
        tx.commit()?;
        Ok(removed)
    }

    /// Os nomes registrados, em ordem alfabética, com a última troca de valor.
    pub fn vault_names(&self) -> anyhow::Result<Vec<VaultName>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT n.name, n.created_at,
                    (SELECT e.at FROM vault_events e WHERE e.name = n.name AND e.action = 'changed'
                         AND e.id > COALESCE((SELECT MAX(c.id) FROM vault_events c WHERE c.name = n.name AND c.action = 'created'), 0)
                     ORDER BY e.id DESC LIMIT 1)
             FROM vault_names n ORDER BY n.name",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
        rows.map(|row| {
            let (name, created_at, changed_at) = row?;
            Ok(VaultName { name, created_at: utc(Some(created_at)).unwrap_or_default(), changed_at: utc(changed_at) })
        })
        .collect()
    }

    /// O histórico de um nome, do mais novo ao mais antigo.
    pub fn vault_history(&self, name: &str) -> anyhow::Result<Vec<VaultEvent>> {
        let conn = self.read();
        let mut stmt = conn.prepare("SELECT action, at FROM vault_events WHERE name = ?1 ORDER BY id DESC")?;
        let rows = stmt.query_map([name], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (action, at) = row?;
            // Uma ação que esta versão não conhece fica de fora em vez de derrubar a lista.
            if let (Some(action), Some(at)) = (VaultAction::parse(&action), utc(Some(at))) {
                out.push(VaultEvent { action, at });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomes_sem_repetir_e_na_ordem() {
        let store = Store::in_memory().unwrap();
        assert!(store.vault_names().unwrap().is_empty());
        store.vault_add("jira").unwrap();
        store.vault_add("a/b/c").unwrap();
        let first = store.vault_names().unwrap();
        assert_eq!(first.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["a/b/c", "jira"]);
        assert!(first.iter().all(|n| n.changed_at.is_none()), "nenhum valor foi trocado ainda");
        // Definir de novo (trocar o valor) não duplica nem muda a data de criação, mas marca a troca.
        store.vault_add("jira").unwrap();
        let second = store.vault_names().unwrap();
        assert_eq!(second.len(), 2);
        assert_eq!(second[1].created_at, first[1].created_at);
        assert!(second[1].changed_at.is_some());
        assert!(store.vault_remove("jira").unwrap());
        assert!(!store.vault_remove("jira").unwrap());
        assert_eq!(store.vault_names().unwrap().len(), 1);
    }

    #[test]
    fn historico_guarda_so_a_acao_e_a_hora() {
        let store = Store::in_memory().unwrap();
        store.vault_add("jira").unwrap();
        store.vault_add("jira").unwrap();
        store.vault_remove("jira").unwrap();
        // Apagar um nome que não existe não anota nada.
        store.vault_remove("jira").unwrap();
        store.vault_add("jira").unwrap();
        let actions: Vec<_> = store.vault_history("jira").unwrap().into_iter().map(|e| e.action).collect();
        assert_eq!(actions, [VaultAction::Created, VaultAction::Deleted, VaultAction::Changed, VaultAction::Created]);
        // Criado de novo depois de apagado: a troca antiga não conta como última troca.
        assert_eq!(store.vault_names().unwrap()[0].changed_at, None);
        assert!(store.vault_history("outro").unwrap().is_empty());
    }

    #[test]
    fn historico_tem_teto_por_nome() {
        let store = Store::in_memory().unwrap();
        store.vault_add("a").unwrap();
        for _ in 0..MAX_VAULT_EVENTS + 5 {
            store.vault_add("jira").unwrap();
        }
        assert_eq!(store.vault_history("jira").unwrap().len(), MAX_VAULT_EVENTS);
        assert_eq!(store.vault_history("a").unwrap().len(), 1, "o teto é por nome");
    }

    #[test]
    fn banco_antigo_sem_a_tabela_continua_abrindo() {
        let conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        init(&conn).unwrap();
        let columns = |table: &str| -> Vec<String> {
            conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}') ORDER BY cid"))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        assert_eq!(columns("vault_names"), ["name", "created_at"], "só o nome e a data: nunca uma coluna de valor");
        assert_eq!(columns("vault_events"), ["id", "name", "action", "at"], "só a ação e a hora: nunca o valor");
    }
}
