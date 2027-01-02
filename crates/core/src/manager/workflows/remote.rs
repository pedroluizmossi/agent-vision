//! Os passos que rodam em outra máquina (ADR 0128), do lado do motor: o que o daemon precisa buscar e levar pela ligação. **O core não conhece a
//! rede**: a ligação com cada máquina pergunta o que há para fazer ([`Manager::code_next`]) e conta como foi ([`Manager::code_done`]), como na fila
//! das tarefas remotas.

use std::collections::HashSet;
use std::path::PathBuf;

use uuid::Uuid;

use crate::manager::{Manager, Result};
use crate::store::RemoteSource;

/// De que tentativa de que passo é uma troca de código: o fim de uma que já passou é ignorado.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CodeKey {
    pub run: Uuid,
    /// O passo ou o item do laço (`passo[i]`).
    pub step: String,
    pub round: u32,
    pub attempt: u32,
}

/// Uma troca de código com uma máquina. `project` é a pasta do projeto daqui, onde os objetos são lidos e gravados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeJob {
    /// Levar `tip` ao projeto da máquina.
    Send { key: CodeKey, project: PathBuf, remote_project: Uuid, tip: String },
    /// Trazer o trabalho da tarefa `task` (o id da máquina), que partiu de `base`.
    Receive { key: CodeKey, project: PathBuf, task: Uuid, base: String },
}

impl CodeJob {
    pub fn key(&self) -> &CodeKey {
        match self {
            Self::Send { key, .. } | Self::Receive { key, .. } => key,
        }
    }
}

/// Como uma [`CodeJob`] acabou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeOutcome {
    /// O commit pedido existe no projeto da máquina.
    Sent,
    /// Os commits até `tip` existem no projeto daqui.
    Received { tip: String },
    /// Não deu agora, e será repetida.
    Later(String),
    /// Não adianta repetir.
    Refused(String),
}

impl Manager {
    /// A próxima troca de código com a máquina `source`, fora as de `skip`. O barramento avisa que pode haver outra com
    /// [`crate::model::BusMessage::WorkflowRunChanged`].
    pub fn code_next(&self, _source: RemoteSource, _skip: &HashSet<CodeKey>) -> Result<Option<CodeJob>> {
        Ok(None)
    }

    /// O fim de uma troca. Grava, e o passo segue.
    pub fn code_done(&self, _source: RemoteSource, _key: &CodeKey, _outcome: CodeOutcome) -> Result<()> {
        Ok(())
    }
}
