//! Filtro das consultas de tarefas, com os projetos já traduzidos em caminhos.

use chrono::{DateTime, Utc};
use rusqlite::types::Value;

use crate::model::{AgentKind, TaskStatus};
use super::UNSETTLED;

/// [`crate::TaskFilter`] com os projetos já traduzidos em caminhos.
#[derive(Debug, Clone, Default)]
pub struct StoreFilter {
    /// Só tarefas com `cwd` nesta pasta ou abaixo dela.
    pub within: Option<String>,
    pub members: Option<Vec<(String, Vec<String>)>>,
    /// Sem as tarefas destas pastas (projetos aninhados, ou todos para "fora de projetos").
    pub exclude: Vec<String>,
    pub agent: Option<AgentKind>,
    pub status: Option<TaskStatus>,
    pub text: Option<String>,
    pub since: Option<DateTime<Utc>>,
    /// Só tarefas com esta etiqueta (já normalizada).
    pub label: Option<String>,
    /// `Some(false)`: sem os chats do painel; `Some(true)`: só eles.
    pub chat: Option<bool>,
    /// Só os chats desta origem (sem a marca, `panel`).
    pub chat_kind: Option<crate::model::ChatKind>,
    /// `Some(true)`: só as tarefas sem pai; `Some(false)`: só as subtarefas.
    pub roots: Option<bool>,
    /// Só as tarefas cujo trabalho não acabou ([`UNSETTLED`]).
    pub active: bool,
    /// Só as tarefas que saíram destes itens.
    pub source: Option<StoreSource>,
    /// Só tarefas com todos estes pares em `meta`. As chaves já passaram por
    /// [`crate::model::validate_meta_key`]: entram no caminho JSON, e o valor vai como parâmetro.
    pub meta: Vec<(String, String)>,
    /// Só a tarefa enviada com este `client_ref` (a mesma expressão do índice `tasks_client_ref`).
    pub client_ref: Option<String>,
    /// Só as tarefas pedidas por estas origens. A busca não o usa aqui: lá a origem é a de cada achado.
    pub origin: crate::model::OriginFilter,
}

/// [`crate::model::SourceFilter`] com o lugar já traduzido em começos de endereço.
#[derive(Debug, Clone, Default)]
pub struct StoreSource {
    /// Provedor (`github`, `azure_devops`...).
    pub provider: String,
    pub ids: Vec<String>,
    /// Começos de endereço aceitos, em minúsculas; vazio aceita qualquer um.
    pub homes: Vec<String>,
    pub related: bool,
}

/// O intervalo de texto dos caminhos dentro de `root` (sem separador no fim, menos a raiz `C:\` do Windows):
/// do começo `root/` (`root\` no Windows) até o caractere seguinte ao separador, exclusivo.
fn separator_range(root: &str) -> (String, String) {
    let sep = crate::paths::SEPARATOR;
    let start = if root.ends_with(sep) { root.to_owned() } else { format!("{root}{sep}") };
    let mut end = start.clone();
    end.pop();
    end.push(char::from(sep as u8 + 1));
    (start, end)
}

/// A expressão `text` em minúsculas. O `lower` do SQLite só troca letras sem acento. Vale dos dois lados da comparação: uma
/// letra de fora da lista (`Ł`, cirílico) continua igual a si mesma.
fn lower(text: &str) -> String {
    "ÁÀÂÃÄÉÈÊËÍÌÎÏÓÒÔÕÖÚÙÛÜÇÑ".chars().fold(format!("lower({text})"), |sql, upper| format!("replace({sql}, '{upper}', '{}')", upper.to_lowercase()))
}

impl StoreFilter {
    /// Acrescenta as condições como `AND ...`. `columns` inclui `status`.
    pub(super) fn push_where(&self, sql: &mut String, args: &mut Vec<Value>, columns: bool) {
        // `cwd` igual à pasta ou dentro dela, sem LIKE (caminhos podem ter `%` e `_`). O intervalo
        // [`pasta/`, `pasta0`) é tudo que começa com `pasta/` ('0' vem logo depois de '/'; no Windows,
        // [`pasta\`, `pasta]`)), e deixa o SQLite usar o índice `tasks_cwd_origin`. É texto exato: no Windows
        // vale porque o daemon grava o `cwd` e a pasta do projeto pelo mesmo caminho canônico.
        let mut path_clause = |sql: &mut String, path: &str| {
            let path = crate::paths::trim_end(path);
            if path.is_empty() {
                sql.push('1');
                return;
            }
            sql.push_str(
                "(COALESCE(json_extract(data, '$.origin_dir'), json_extract(data, '$.cwd')) = ? OR (COALESCE(json_extract(data, '$.origin_dir'), json_extract(data, '$.cwd')) >= ? AND COALESCE(json_extract(data, '$.origin_dir'), json_extract(data, '$.cwd')) < ?))",
            );
            let (start, end) = separator_range(path);
            args.push(path.to_owned().into());
            args.push(start.into());
            args.push(end.into());
        };
        if let Some(members) = &self.members {
            sql.push_str(" AND (");
            if members.is_empty() {
                sql.push('0');
            }
            for (index, (path, nested)) in members.iter().enumerate() {
                if index > 0 {
                    sql.push_str(" OR ");
                }
                sql.push('(');
                path_clause(sql, path);
                for child in nested {
                    sql.push_str(" AND NOT ");
                    path_clause(sql, child);
                }
                sql.push(')');
            }
            sql.push(')');
        }
        if let Some(path) = &self.within {
            sql.push_str(" AND ");
            path_clause(sql, path);
        }
        for path in &self.exclude {
            sql.push_str(" AND NOT ");
            path_clause(sql, path);
        }
        if let Some(agent) = self.agent {
            sql.push_str(" AND json_extract(data, '$.agent') = ?");
            args.push(agent.as_str().to_owned().into());
        }
        if let Some(text) = self.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            let cited = super::search::CITED.replace("NEW.data", "data");
            let shown = format!(
                "json_extract(data, '$.prompt') || ' ' || ifnull(json_extract(data, '$.role'), '') || ' ' || ifnull(json_extract(data, '$.title'), '')
                 || ' ' || ifnull({cited}, '')"
            );
            sql.push_str(&format!(" AND instr({}, {}) > 0", lower(&shown), lower("?")));
            args.push(text.to_owned().into());
        }
        if let Some(label) = &self.label {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM json_each(ifnull(json_extract(data, '$.labels'), '[]')) WHERE value = ?)",
            );
            args.push(label.clone().into());
        }
        if let Some(chat) = self.chat {
            sql.push_str(" AND ifnull(json_extract(data, '$.chat'), 0) = ?");
            args.push(i64::from(chat).into());
        }
        if let Some(kind) = self.chat_kind {
            sql.push_str(" AND ifnull(json_extract(data, '$.chat_kind'), 'panel') = ?");
            args.push(kind.as_str().to_owned().into());
        }
        // A mesma expressão do índice `tasks_parent`.
        match self.roots {
            Some(true) => sql.push_str(" AND json_extract(data, '$.parent_id') IS NULL"),
            Some(false) => sql.push_str(" AND json_extract(data, '$.parent_id') IS NOT NULL"),
            None => {}
        }
        // A mesma expressão do índice `tasks_source`.
        if let Some(StoreSource { provider, ids, homes, related }) = &self.source {
            let marks = vec!["?"; ids.len()].join(", ");
            let mut item = |id: &str, kind: &str, url: &str| {
                args.extend(ids.iter().map(|id| Value::from(id.clone())));
                args.push(provider.clone().into());
                let home = homes.iter().map(|home| {
                    args.push(home.clone().into());
                    args.push(home.clone().into());
                    format!("substr(lower({url}), 1, length(?)) = ?")
                });
                let home: Vec<String> = home.collect();
                let home = if home.is_empty() { String::new() } else { format!(" AND ({})", home.join(" OR ")) };
                format!("({id} IN ({marks}) AND {kind} = ?{home})")
            };
            let source = item(
                "json_extract(data, '$.source.id')",
                "json_extract(data, '$.source.provider')",
                "json_extract(data, '$.source.url')",
            );
            if *related {
                let cited = item(
                    "json_extract(r.value, '$.id')", "json_extract(r.value, '$.provider')", "json_extract(r.value, '$.url')",
                );
                // A contagem é a expressão do índice `tasks_related`: só as tarefas com referências são abertas.
                sql.push_str(&format!(
                    " AND ({source} OR (json_array_length(data, '$.related') > 0 \
                     AND EXISTS (SELECT 1 FROM json_each(data, '$.related') r WHERE {cited})))"
                ));
            } else {
                sql.push_str(&format!(" AND {source}"));
            }
        }
        for (key, value) in &self.meta {
            // A chave entra no caminho JSON: só passa a que segue a regra (`[a-z0-9._-]`, sem aspas);
            // o valor vai como parâmetro.
            if crate::model::validate_meta_key(key).is_err() {
                sql.push_str(" AND 0");
                continue;
            }
            sql.push_str(&format!(" AND json_extract(data, '$.meta.\"{key}\"') = ?"));
            args.push(value.clone().into());
        }
        if let Some(client_ref) = &self.client_ref {
            sql.push_str(" AND json_extract(data, '$.client_ref') = ?");
            args.push(client_ref.clone().into());
        }
        if let Some(names) = self.origin.names() {
            sql.push_str(" AND ifnull(json_extract(data, '$.origin'), 'unknown') IN (SELECT value FROM json_each(?))");
            args.push(names.into());
        }
        if let Some(since) = self.since {
            sql.push_str(&format!(
                " AND (status IN {UNSETTLED} OR status = 'review'
                       OR julianday(json_extract(data, '$.finished_at')) >= julianday(?)
                       OR julianday(json_extract(data, '$.worktree.merged_at')) >= julianday(?))"
            ));
            args.push(since.to_rfc3339().into());
            args.push(since.to_rfc3339().into());
        }
        if !columns {
            return;
        }
        if let Some(status) = self.status {
            sql.push_str(" AND status = ?");
            args.push(status.as_str().to_owned().into());
        }
        if self.active {
            sql.push_str(&format!(" AND status IN {UNSETTLED}"));
        }
    }
}
