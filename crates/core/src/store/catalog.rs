//! Cadastros do usuário: projetos, presets, modelos de tarefa, serviços, conexões e tokens da API.

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use crate::connections::{Connection as McpConnection, ConnectionToolUsage, ToolCallRecord};
use crate::model::{Preset, Project, ServiceConfig, TaskTemplate};
use super::{Store, json_row, json_rows, workspaces};

/// Token com escopo da API, para um sistema externo (tabela `api_tokens`). O banco guarda só o hash
/// do valor, que aparece uma vez, na criação; quem calcula o hash e sabe o que cada escopo alcança é o
/// daemon.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ApiToken {
    pub id: Uuid,
    pub name: String,
    pub scopes: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

const API_TOKEN_COLUMNS: &str = "id, name, scopes, created_at, last_used_at";

fn api_token_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<anyhow::Result<ApiToken>> {
    let (id, name, scopes, created_at, last_used_at): (String, String, String, String, Option<String>) =
        (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
    Ok((|| {
        Ok(ApiToken {
            id: id.parse()?,
            name,
            scopes: serde_json::from_str(&scopes)?,
            created_at: DateTime::parse_from_rfc3339(&created_at)?.to_utc(),
            last_used_at: last_used_at.map(|t| DateTime::parse_from_rfc3339(&t).map(|t| t.to_utc())).transpose()?,
        })
    })())
}

impl Store {
    /// Grava um token com escopo (só o `hash`). `false` se já há `max` tokens: a contagem e a
    /// inserção acontecem na mesma transação.
    pub fn insert_api_token(&self, token: &ApiToken, hash: &str, max: usize) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM api_tokens", [], |r| r.get(0))?;
        if count as usize >= max {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO api_tokens (id, name, hash, scopes, created_at, last_used_at) VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![
                token.id.to_string(),
                token.name,
                hash,
                serde_json::to_string(&token.scopes)?,
                token.created_at.to_rfc3339()
            ],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Os tokens com escopo, mais antigos primeiro (sem o hash).
    pub fn list_api_tokens(&self) -> anyhow::Result<Vec<ApiToken>> {
        let conn = self.read();
        let mut stmt = conn.prepare(&format!("SELECT {API_TOKEN_COLUMNS} FROM api_tokens ORDER BY created_at, id"))?;
        let rows = stmt.query_map([], api_token_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row??);
        }
        Ok(out)
    }

    /// O token cujo hash é `hash`, se existir.
    pub fn api_token_by_hash(&self, hash: &str) -> anyhow::Result<Option<ApiToken>> {
        let conn = self.read();
        let row = conn
            .query_row(&format!("SELECT {API_TOKEN_COLUMNS} FROM api_tokens WHERE hash = ?1"), [hash], api_token_row)
            .optional()?;
        row.transpose()
    }

    /// Revoga (apaga) o token. `false` se ele não existia.
    pub fn delete_api_token(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM api_tokens WHERE id = ?1", [id.to_string()])? > 0)
    }

    /// Marca o último uso do token.
    pub fn touch_api_token(&self, id: Uuid, at: DateTime<Utc>) -> anyhow::Result<()> {
        self.conn()
            .execute("UPDATE api_tokens SET last_used_at = ?2 WHERE id = ?1", params![id.to_string(), at.to_rfc3339()])?;
        Ok(())
    }

    /// Retorna `false` se já havia um projeto com o mesmo caminho.
    pub fn insert_project(&self, project: &Project) -> anyhow::Result<bool> {
        let inserted = self.conn().execute(
            "INSERT INTO projects (id, path, data) VALUES (?1, ?2, ?3) ON CONFLICT(path) DO NOTHING",
            params![project.id.to_string(), project.path, serde_json::to_string(project)?],
        )?;
        Ok(inserted > 0)
    }

    pub fn update_project(&self, project: &Project) -> anyhow::Result<()> {
        self.conn().execute(
            "UPDATE projects SET data = ?2 WHERE id = ?1",
            params![project.id.to_string(), serde_json::to_string(project)?],
        )?;
        Ok(())
    }

    pub fn list_connections(&self) -> anyhow::Result<Vec<McpConnection>> {
        let conn = self.read();
        let mut stmt = conn.prepare("SELECT data FROM connections ORDER BY name")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            match serde_json::from_str(&row?) {
                Ok(connection) => out.push(connection),
                Err(e) => tracing::warn!("conexão ilegível no banco ignorada: {e}"),
            }
        }
        Ok(out)
    }

    /// Grava a conexão; com `previous` diferente do nome novo, apaga a antiga na mesma transação.
    pub fn save_connection(&self, connection: &McpConnection, previous: Option<&str>) -> anyhow::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        if let Some(previous) = previous.filter(|p| *p != connection.name) {
            tx.execute("DELETE FROM connections WHERE name = ?1", [previous])?;
        }
        tx.execute(
            "INSERT INTO connections (name, data) VALUES (?1, ?2) ON CONFLICT(name) DO UPDATE SET data = excluded.data",
            params![connection.name, serde_json::to_string(connection)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_connection(&self, name: &str) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM connections WHERE name = ?1", [name])? > 0)
    }

    /// Guarda uma chamada de ferramenta e, de vez em quando, apaga as mais antigas que `keep_days`.
    pub fn record_tool_call(&self, call: &ToolCallRecord, keep_days: i64) -> anyhow::Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO tool_calls (at, origin, task_id, source, tool, ms, ok) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                Utc::now().to_rfc3339(),
                call.origin,
                call.task_id.map(|id| id.to_string()),
                call.source,
                call.tool,
                call.ms as i64,
                call.ok,
            ],
        )?;
        if conn.last_insert_rowid() % 500 == 0 {
            let before = (Utc::now() - chrono::Duration::days(keep_days)).to_rfc3339();
            conn.execute("DELETE FROM tool_calls WHERE at < ?1", [before])?;
        }
        Ok(())
    }

    /// Uso por fonte e ferramenta desde `since`, da mais chamada para a menos.
    pub fn connection_tool_usage(&self, since: DateTime<Utc>) -> anyhow::Result<Vec<ConnectionToolUsage>> {
        let conn = self.read();
        let mut stmt = conn.prepare(
            "SELECT source, tool, COUNT(*), SUM(ok = 0), CAST(AVG(ms) AS INTEGER), MAX(at), SUM(origin = 'terminal')
             FROM tool_calls WHERE at >= ?1 GROUP BY source, tool ORDER BY COUNT(*) DESC, source, tool",
        )?;
        let rows = stmt.query_map([since.to_rfc3339()], |r| {
            Ok(ConnectionToolUsage {
                source: r.get(0)?,
                tool: r.get(1)?,
                calls: r.get::<_, i64>(2)? as u64,
                errors: r.get::<_, i64>(3)? as u64,
                avg_ms: r.get::<_, i64>(4)? as u64,
                last_at: r.get::<_, String>(5)?.parse().unwrap_or_else(|_| Utc::now()),
                terminal_calls: r.get::<_, i64>(6)? as u64,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn list_projects(&self) -> anyhow::Result<Vec<Project>> {
        json_rows(&self.read(), "SELECT data FROM projects ORDER BY path", [])
    }

    /// Apaga o projeto e os serviços dele. Retorna `false` se o projeto não existia.
    pub fn delete_project(&self, id: Uuid) -> anyhow::Result<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM services WHERE project_id = ?1", [id.to_string()])?;
        workspaces::unlink_project(&tx, id)?;
        let removed = tx.execute("DELETE FROM projects WHERE id = ?1", [id.to_string()])?;
        tx.commit()?;
        Ok(removed > 0)
    }

    /// Serviços de um projeto (ou de todos, com `None`), por nome.
    pub fn list_services(&self, project_id: Option<Uuid>) -> anyhow::Result<Vec<ServiceConfig>> {
        json_rows(
            &self.read(),
            "SELECT data FROM services WHERE ?1 IS NULL OR project_id = ?1 ORDER BY name COLLATE NOCASE",
            [project_id.map(|id| id.to_string())],
        )
    }

    pub fn get_service(&self, id: Uuid) -> anyhow::Result<Option<ServiceConfig>> {
        json_row(&self.read(), "SELECT data FROM services WHERE id = ?1", [id.to_string()])
    }

    /// Grava o serviço. Retorna `false` se outro serviço do projeto já usa o nome.
    pub fn save_service(&self, service: &ServiceConfig) -> anyhow::Result<bool> {
        inserted_unless_taken(self.conn().execute(
            "INSERT INTO services (id, project_id, name, data) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET project_id = excluded.project_id, name = excluded.name, data = excluded.data",
            params![
                service.id.to_string(),
                service.project_id.to_string(),
                service.input.name,
                serde_json::to_string(service)?
            ],
        ))
    }

    pub fn delete_service(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM services WHERE id = ?1", [id.to_string()])? > 0)
    }

    pub fn list_presets(&self) -> anyhow::Result<Vec<Preset>> {
        json_rows(&self.read(), "SELECT data FROM presets ORDER BY name COLLATE NOCASE", [])
    }

    /// Grava o preset. Retorna `false` se outro preset já usa o nome.
    pub fn save_preset(&self, preset: &Preset) -> anyhow::Result<bool> {
        inserted_unless_taken(self.conn().execute(
            "INSERT INTO presets (id, name, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, data = excluded.data",
            params![preset.id.to_string(), preset.name, serde_json::to_string(preset)?],
        ))
    }

    pub fn delete_preset(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM presets WHERE id = ?1", [id.to_string()])? > 0)
    }

    pub fn list_templates(&self) -> anyhow::Result<Vec<TaskTemplate>> {
        json_rows(&self.read(), "SELECT data FROM templates ORDER BY name COLLATE NOCASE", [])
    }

    /// Grava o modelo. Retorna `false` se outro modelo já usa o nome.
    pub fn save_template(&self, template: &TaskTemplate) -> anyhow::Result<bool> {
        inserted_unless_taken(self.conn().execute(
            "INSERT INTO templates (id, name, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, data = excluded.data",
            params![template.id.to_string(), template.input.name, serde_json::to_string(template)?],
        ))
    }

    pub fn delete_template(&self, id: Uuid) -> anyhow::Result<bool> {
        Ok(self.conn().execute("DELETE FROM templates WHERE id = ?1", [id.to_string()])? > 0)
    }
}

/// `true` se gravou; `false` se uma restrição (nome repetido) recusou a linha.
fn inserted_unless_taken(result: rusqlite::Result<usize>) -> anyhow::Result<bool> {
    match result {
        Ok(_) => Ok(true),
        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => Ok(false),
        Err(e) => Err(e.into()),
    }
}
