//! O limite de compactação de cada CLI: a escolha guardada, o que vale numa tarefa e a lista das Configurações. As regras
//! estão em [`crate::compaction`].

use std::path::PathBuf;

use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::adapters::Tuning;
use crate::compaction::{self, Chosen, CompactionSetting, InheritedLimit, KEY, MAX_TOKENS, MIN_TOKENS};
use crate::model::{AgentKind, TaskSpec};

fn daemon_env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

impl Manager {
    fn compaction_chosen(&self) -> Chosen {
        self.load_setting(KEY).unwrap_or_default()
    }

    /// O limite de cada CLI, com o que ela herda. Lê os arquivos de configuração delas.
    pub fn compaction_settings(&self) -> Vec<CompactionSetting> {
        let chosen = self.compaction_chosen();
        let homes = self.homes();
        AgentKind::ALL
            .into_iter()
            .map(|agent| {
                let inherited = match (&homes, agent) {
                    (Some(homes), AgentKind::ClaudeCode) => homes.claude.iter().flat_map(|home| {
                        let account = crate::sessions::claude_account(home);
                        compaction::inherited(agent, Some(home), daemon_env).into_iter().map(move |l| InheritedLimit { account: Some(account.clone()), ..l })
                    }).collect(),
                    _ => compaction::inherited(agent, self.cli_home(agent).as_deref(), daemon_env),
                };
                CompactionSetting { agent, tokens: chosen.get(&agent).copied(), inherited, min: MIN_TOKENS, max: MAX_TOKENS }
            })
            .collect()
    }

    /// Escolhe o limite de uma CLI (`None`: herda dela). Vale do turno seguinte em diante, também nas conversas abertas: a
    /// invocação muda, e o processo vivo reabre.
    pub fn set_compaction(&self, agent: AgentKind, tokens: Option<u64>) -> Result<Vec<CompactionSetting>> {
        if tokens.is_some_and(|t| !(MIN_TOKENS..=MAX_TOKENS).contains(&t)) {
            return Err(ManagerError::Invalid(format!("o limite de compactação vai de {MIN_TOKENS} a {MAX_TOKENS} tokens")));
        }
        {
            let _claim = self.inner.claims.lock(Uuid::from_u128(0x636f_6d70_6163_7469_6f6e));
            let mut chosen = self.compaction_chosen();
            match tokens {
                Some(tokens) => chosen.insert(agent, tokens),
                None => chosen.remove(&agent),
            };
            self.save_setting(KEY, &chosen)?;
        }
        Ok(self.compaction_settings())
    }

    /// A pasta de configuração da CLI; no Claude Code, a da conta principal.
    fn cli_home(&self, agent: AgentKind) -> Option<PathBuf> {
        let homes = self.homes()?;
        match agent {
            AgentKind::ClaudeCode => homes.claude.into_iter().next(),
            AgentKind::Codex => Some(homes.codex),
            AgentKind::Omp => Some(homes.omp),
            AgentKind::Agy => Some(homes.agy),
        }
    }

    /// O que o daemon ajusta no processo da CLI desta tarefa. Lê banco e disco: chame uma vez, no começo do turno.
    pub(super) fn tuning_for(&self, spec: &TaskSpec) -> Tuning {
        let home = spec.account.as_deref().and_then(|a| self.claude_home_for(a)).or_else(|| self.cli_home(spec.agent));
        let inherited = compaction::inherited(spec.agent, home.as_deref(), daemon_env);
        let chosen = self.compaction_chosen().get(&spec.agent).copied();
        Tuning {
            cache_ttl: self.cache_ttl_for(spec),
            omp_overlay: chosen.filter(|_| spec.agent == AgentKind::Omp).and_then(|tokens| self.omp_overlay(tokens)),
            compact_at: chosen,
            inherited_compaction: inherited,
            reasoning_summary: match spec.agent {
                AgentKind::Codex => crate::adapters::codex_reasoning_summary() && !crate::adapters::codex::chooses_summary(home.as_deref()),
                AgentKind::ClaudeCode => crate::adapters::claude_thinking_summary(),
                AgentKind::Omp | AgentKind::Agy => false,
            },
        }
    }

    /// O arquivo do Oh My Pi com este limite, em `<dados>/omp-config`: o nome é o valor, e várias tarefas usam o mesmo. Sem
    /// poder gravar, a CLI segue com o limite dela.
    fn omp_overlay(&self, tokens: u64) -> Option<PathBuf> {
        let dir = self.inner.attachments_dir.read().unwrap().parent()?.join("omp-config");
        let path = dir.join(format!("compaction-{tokens}.yml"));
        let text = compaction::omp_overlay(tokens);
        if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
            return Some(path);
        }
        // Outra tarefa pode estar lendo: o arquivo aparece inteiro ou não aparece.
        let temp = dir.join(format!("{}.tmp", Uuid::new_v4()));
        let written = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&temp, text)).and_then(|()| std::fs::rename(&temp, &path));
        match written {
            Ok(()) => Some(path),
            Err(e) => {
                tracing::warn!("não deu para gravar o limite de compactação do Oh My Pi: {e}");
                None
            }
        }
    }
}
