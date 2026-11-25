//! Extrator do Oh My Pi (`~/.omp/agent/sessions/<projeto>/<ts>_<id>.jsonl` e os filhos em
//! `<pasta-da-sessão>/<nome>.jsonl`).
//!
//! Ponto de extensão: ainda não extrai nada (os stubs abaixo são chamados por `comms::extract`,
//! `comms::sidecar`, `sessions::indexable_sessions` e `comms::session_view`).

use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{CommsEvent, CommsSource, CommsView, StoredEvent};
use crate::sessions::IndexableSession;

/// Estado entre trechos do mesmo arquivo (vai serializado no `ParseState`).
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {}

/// Lê uma linha do transcript e acrescenta em `out` o que ela diz sobre comunicação.
pub fn line(_row: &Value, _at: Option<DateTime<Utc>>, _state: &mut State, _out: &mut Vec<CommsEvent>) {}

/// Arquivos ao lado do transcript de uma sessão filha.
pub fn sidecar(_transcript: &Path, _parent: &str) -> Vec<CommsEvent> {
    Vec::new()
}

/// Sessões filhas que o indexador deve ler junto da sessão `parent` (arquivo `transcript`), com
/// `IndexableSession::parent` preenchido. Só leitura nas pastas da CLI.
pub fn children(_transcript: &Path, _parent: &str, _cwd: Option<&str>) -> Vec<IndexableSession> {
    Vec::new()
}

/// Resolução própria da CLI, depois da comum: completa `view` (endereços por nome, conteúdo
/// cifrado, ligações inferidas) com os eventos `own` da sessão `id`.
pub fn resolve(_source: &impl CommsSource, _id: &str, _own: &[StoredEvent], _view: &mut CommsView) -> anyhow::Result<()> {
    Ok(())
}
