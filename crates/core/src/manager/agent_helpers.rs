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
    /// Com o contexto da conversa quase cheio, a referência do `@` vai ao agent cortada ([`crate::model::SHORT_REFERENCE`]).
    pub shorten_references: bool,
    /// A partir de quantos por cento da janela do modelo, de 50 a 95.
    pub shorten_references_at: u8,
}

impl Default for AgentHelpers {
    fn default() -> Self {
        Self { turn_notes: true, resume_on_limit: false, suggest_tasks: true, wrap_up: true, shorten_references: false, shorten_references_at: 80 }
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
    pub shorten_references: Option<bool>,
    pub shorten_references_at: Option<u8>,
}

/// Abaixo de metade da janela não há aperto, e perto do fim a CLI já compactou.
const SHORTEN_AT: std::ops::RangeInclusive<u8> = 50..=95;

impl Manager {
    pub fn agent_helpers(&self) -> AgentHelpers {
        self.load_setting(KEY).unwrap_or_default()
    }

    /// Vale na hora, menos nas ferramentas de uma sessão viva já aberta, que ficam com a lista que a CLI leu ao abrir.
    pub fn set_agent_helpers(&self, patch: AgentHelpersPatch) -> Result<AgentHelpers> {
        if patch.shorten_references_at.is_some_and(|at| !SHORTEN_AT.contains(&at)) {
            return Err(super::ManagerError::Invalid(format!("as referências podem ser encurtadas a partir de {} a {}% do contexto", SHORTEN_AT.start(), SHORTEN_AT.end())));
        }
        let _claim = self.inner.claims.lock(Uuid::from_u128(0x61_6765_6e74_5f68_656c_7065_7273));
        let mut helpers = self.agent_helpers();
        for (field, wanted) in [
            (&mut helpers.turn_notes, patch.turn_notes),
            (&mut helpers.resume_on_limit, patch.resume_on_limit),
            (&mut helpers.suggest_tasks, patch.suggest_tasks),
            (&mut helpers.wrap_up, patch.wrap_up),
            (&mut helpers.shorten_references, patch.shorten_references),
        ] {
            *field = wanted.unwrap_or(*field);
        }
        helpers.shorten_references_at = patch.shorten_references_at.unwrap_or(helpers.shorten_references_at);
        self.save_setting(KEY, &helpers)?;
        if !helpers.resume_on_limit {
            self.cancel_limit_resumes();
        }
        Ok(helpers)
    }

    /// As referências vão cortadas a uma conversa com `used` da janela `window` ocupados. Sem um dos dois, não.
    pub(super) fn shortens_references(&self, used: Option<u64>, window: Option<u64>) -> bool {
        let helpers = self.agent_helpers();
        helpers.shorten_references && used.zip(window).is_some_and(|(used, window)| window > 0 && used.saturating_mul(100) > window.saturating_mul(helpers.shorten_references_at.into()))
    }
}
