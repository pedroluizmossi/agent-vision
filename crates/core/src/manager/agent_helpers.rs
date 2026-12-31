//! As ajudas ao agent que o usuário liga e desliga nas Configurações (ADRs 0105 e 0106). Uma chave só em `settings`: ajuda
//! nova é um campo a mais, com o padrão dela, e o que já estava salvo continua valendo.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Manager, Result};

const KEY: &str = "agent_helpers";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct AgentHelpers {
    /// Avisa o agent do que mudou em volta da conversa ([`crate::turn_notes`]).
    pub turn_notes: bool,
    /// Continua sozinho a conversa que parou no limite do plano, quando ele renova. Gasta do plano sem um pedido na hora.
    pub resume_on_limit: bool,
    /// O agent pode sugerir uma tarefa fora do pedido (`suggest_task`).
    pub suggest_tasks: bool,
    /// O agent fecha um trabalho de várias etapas com o resumo e os próximos passos (`wrap_up`).
    pub wrap_up: bool,
}

impl Default for AgentHelpers {
    fn default() -> Self {
        Self { turn_notes: true, resume_on_limit: false, suggest_tasks: true, wrap_up: true }
    }
}

/// O que mudar; o que não vem fica como está.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentHelpersPatch {
    pub turn_notes: Option<bool>,
    pub resume_on_limit: Option<bool>,
    pub suggest_tasks: Option<bool>,
    pub wrap_up: Option<bool>,
}

impl Manager {
    pub fn agent_helpers(&self) -> AgentHelpers {
        self.load_setting(KEY).unwrap_or_default()
    }

    /// Vale na hora, menos nas ferramentas de uma sessão viva já aberta, que ficam com a lista que a CLI leu ao abrir.
    pub fn set_agent_helpers(&self, patch: AgentHelpersPatch) -> Result<AgentHelpers> {
        let _claim = self.inner.claims.lock(Uuid::from_u128(0x61_6765_6e74_5f68_656c_7065_7273));
        let mut helpers = self.agent_helpers();
        for (field, wanted) in [
            (&mut helpers.turn_notes, patch.turn_notes),
            (&mut helpers.resume_on_limit, patch.resume_on_limit),
            (&mut helpers.suggest_tasks, patch.suggest_tasks),
            (&mut helpers.wrap_up, patch.wrap_up),
        ] {
            *field = wanted.unwrap_or(*field);
        }
        self.save_setting(KEY, &helpers)?;
        if !helpers.resume_on_limit {
            self.cancel_limit_resumes();
        }
        Ok(helpers)
    }
}
