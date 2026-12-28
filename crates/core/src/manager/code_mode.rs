//! O Code Mode (experimental) do Claude Code: a opção do usuário e o modo de cada turno.
//!
//! - Sessão nova segue a opção; a retomada ou bifurcada segue o modo gravado nela, seja qual for a opção.
//! - A CLI só entra no modo por `--settings` ([`crate::adapters::code_mode_settings`]), e um `"0"` no `settings.json` do
//!   usuário (ou no ambiente) o veta mesmo assim (conferido com a 2.1.358). O daemon não mexe no arquivo: só conta qual é.

use std::path::Path;

use super::{Manager, Result};
use crate::adapters::CODE_MODE_ENV;
use crate::model::{AgentKind, CodeModeSetting, TaskSpec};

/// Chave da tabela `settings`: `true` ou `false`. Ausente é desligado.
const KEY: &str = "claude_code_mode";

impl Manager {
    /// A opção e o que a impede de valer. Lê o `settings.json` de cada conta do Claude Code.
    pub fn code_mode(&self) -> Result<CodeModeSetting> {
        let homes = self.homes().map(|homes| homes.claude).unwrap_or_default();
        let blocked_by = homes.iter().map(|home| home.join("settings.json")).filter(|path| vetoes(path)).map(|path| path.display().to_string()).collect();
        Ok(CodeModeSetting { enabled: self.load_setting(KEY)?, blocked_by })
    }

    /// Vale para as sessões abertas daqui em diante: as que existem continuam no modo delas.
    pub fn set_code_mode(&self, enabled: bool) -> Result<CodeModeSetting> {
        self.save_setting(KEY, &enabled)?;
        self.code_mode()
    }

    /// Uma sessão nova desta CLI nasce em Code Mode.
    pub fn new_session_code_mode(&self, agent: AgentKind) -> bool {
        agent == AgentKind::ClaudeCode
            && self.load_setting(KEY).unwrap_or_else(|e| {
                tracing::warn!("não deu para ler a opção do Code Mode; a sessão abre sem ele: {e}");
                false
            })
    }

    /// O modo do turno que retoma `resume` ou, sem ela, abre uma sessão nova. Lê banco e disco: fora do runtime.
    pub(super) fn turn_code_mode(&self, spec: &TaskSpec, resume: Option<&str>) -> bool {
        let Some(session) = resume else { return self.new_session_code_mode(spec.agent) };
        let home = spec.account.as_deref().and_then(|a| self.claude_home_for(a));
        self.session_code_mode(spec.agent, session, home.as_deref())
    }
}

/// O `settings.json` desliga o modo.
fn vetoes(path: &Path) -> bool {
    let settings: Option<serde_json::Value> = std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok());
    settings.is_some_and(|s| matches!(s["env"][CODE_MODE_ENV].as_str(), Some("0" | "false" | "no" | "off")))
}
