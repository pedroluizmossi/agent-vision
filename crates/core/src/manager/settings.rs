//! Configurações gravadas na tabela `settings`: favoritos, regras de etiqueta e integrações.

use crate::limits::{self, ResourceLimits, ResourceLimitsStatus};
use crate::model::TaskSpec;

use super::{Manager, ManagerError, Result};

/// Chave da configuração das integrações na tabela `settings`.
const INTEGRATIONS_KEY: &str = "integrations";

/// Chave da tabela `settings` com os prompts favoritos.
const FAVORITES_KEY: &str = "favorite_prompts";
const LABEL_RULES_KEY: &str = "label_rules";
const RESOURCE_LIMITS_KEY: &str = "resource_limits";
/// Modelos bloqueados por CLI ([`crate::model::BlockedModels`]).
const BLOCKED_MODELS_KEY: &str = "blocked_models";
/// Ids bloqueados por CLI e tamanho de cada id.
const MAX_BLOCKED_MODELS: usize = 200;
const MAX_MODEL_ID: usize = 200;
const MAX_LABEL_RULES: usize = 50;

impl Manager {
    /// Configuração genérica guardada em JSON na tabela `settings`; o padrão se nunca foi salva.
    pub fn load_setting<T: serde::de::DeserializeOwned + Default>(&self, key: &str) -> Result<T> {
        Ok(match self.inner.store.setting(key)? {
            Some(data) => serde_json::from_str(&data).unwrap_or_default(),
            None => T::default(),
        })
    }

    /// Os modelos que tarefa nova não pode pedir, por CLI.
    pub fn blocked_models(&self) -> Result<crate::model::BlockedModels> {
        self.load_setting(BLOCKED_MODELS_KEY)
    }

    /// Troca a lista de modelos bloqueados: ids sem espaços nas pontas nem repetidos, CLI sem nenhum sai.
    pub fn set_blocked_models(&self, blocked: crate::model::BlockedModels) -> Result<crate::model::BlockedModels> {
        let mut clean = crate::model::BlockedModels::default();
        for (agent, ids) in blocked.models {
            let mut list: Vec<String> = Vec::new();
            for id in ids {
                let id = id.trim().to_owned();
                if id.is_empty() || id.chars().count() > MAX_MODEL_ID || id.chars().any(char::is_control) {
                    return Err(ManagerError::Invalid(format!("id de modelo inválido para {}", agent.label())));
                }
                if !list.contains(&id) {
                    list.push(id);
                }
            }
            if list.len() > MAX_BLOCKED_MODELS {
                return Err(ManagerError::Invalid(format!("no máximo {MAX_BLOCKED_MODELS} modelos bloqueados por agent")));
            }
            if !list.is_empty() {
                clean.models.insert(agent, list);
            }
        }
        self.save_setting(BLOCKED_MODELS_KEY, &clean)?;
        Ok(clean)
    }

    /// Recusa um modelo bloqueado. `None` (o padrão da CLI) sempre passa: quem escolhe é a CLI.
    pub(crate) fn check_model(&self, agent: crate::model::AgentKind, model: Option<&str>) -> Result<()> {
        let Some(model) = model.map(str::trim).filter(|m| !m.is_empty()) else { return Ok(()) };
        if self.blocked_models()?.blocks(agent, model) {
            return Err(ManagerError::ModelBlocked(format!(
                "o modelo {model} está bloqueado para o {} (Configurações → Tarefas)",
                agent.label()
            )));
        }
        Ok(())
    }

    /// Prompts favoritos do usuário (Delegar), na ordem em que foram guardados.
    pub fn favorite_prompts(&self) -> Result<Vec<String>> {
        self.load_setting(FAVORITES_KEY)
    }

    /// Troca a lista de favoritos: sem vazios nem repetidos (ignorando espaços), até 50.
    pub fn set_favorite_prompts(&self, prompts: Vec<String>) -> Result<Vec<String>> {
        let mut seen = std::collections::HashSet::new();
        let mut list = Vec::new();
        for prompt in prompts {
            let prompt = prompt.trim().to_owned();
            if prompt.chars().count() > 20_000 {
                return Err(ManagerError::Invalid("um favorito passa de 20 000 caracteres".into()));
            }
            let key = prompt.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
            if !prompt.is_empty() && seen.insert(key) {
                list.push(prompt);
            }
        }
        if list.len() > 50 {
            return Err(ManagerError::Invalid("no máximo 50 prompts favoritos".into()));
        }
        self.save_setting(FAVORITES_KEY, &list)?;
        Ok(list)
    }

    /// Regras de etiqueta automática, na ordem em que foram salvas.
    pub fn label_rules(&self) -> Result<Vec<crate::model::LabelRule>> {
        self.load_setting(LABEL_RULES_KEY)
    }

    /// Troca as regras de etiqueta automática: até 50, etiqueta normalizada e pelo menos uma
    /// condição. Textos e pastas vazios contam como ausentes.
    pub fn set_label_rules(&self, rules: Vec<crate::model::LabelRule>) -> Result<Vec<crate::model::LabelRule>> {
        if rules.len() > MAX_LABEL_RULES {
            return Err(ManagerError::Invalid(format!("no máximo {MAX_LABEL_RULES} regras de etiqueta")));
        }
        let mut list = Vec::with_capacity(rules.len());
        for rule in rules {
            let label = crate::model::normalize_label(&rule.label)
                .map_err(ManagerError::Invalid)?
                .ok_or_else(|| ManagerError::Invalid("toda regra precisa de uma etiqueta".into()))?;
            let prompt_contains = rule.prompt_contains.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
            if prompt_contains.as_ref().is_some_and(|t| t.chars().count() > 200) {
                return Err(ManagerError::Invalid("o texto de uma regra passa de 200 caracteres".into()));
            }
            let project = rule
                .project
                .map(|p| crate::paths::trim_end(p.trim()).to_owned())
                .filter(|p| !p.is_empty());
            if prompt_contains.is_none() && project.is_none() && rule.agent.is_none() {
                return Err(ManagerError::Invalid(format!(
                    "a regra da etiqueta \"{label}\" precisa de pelo menos uma condição"
                )));
            }
            list.push(crate::model::LabelRule { label, prompt_contains, project, agent: rule.agent });
        }
        self.save_setting(LABEL_RULES_KEY, &list)?;
        Ok(list)
    }

    /// Etiquetas das regras que casam com a tarefa, juntadas às que ela já tem (sem repetir,
    /// até o máximo por tarefa).
    pub(super) fn apply_label_rules(&self, spec: &TaskSpec, mut labels: Vec<String>) -> Vec<String> {
        let rules = match self.label_rules() {
            Ok(rules) => rules,
            Err(e) => {
                tracing::warn!("não deu para ler as regras de etiqueta: {e}");
                return labels;
            }
        };
        let prompt = fold_text(&spec.prompt);
        for rule in rules {
            let matches = rule.agent.is_none_or(|a| a == spec.agent)
                && rule.project.as_deref().is_none_or(|root| crate::paths::is_within(&spec.cwd, root))
                && rule.prompt_contains.as_deref().is_none_or(|t| prompt.contains(&fold_text(t)));
            if matches && !labels.contains(&rule.label) && labels.len() < crate::model::MAX_LABELS {
                labels.push(rule.label);
            }
        }
        labels
    }

    pub fn save_setting<T: serde::Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let data = serde_json::to_string(value).map_err(anyhow::Error::from)?;
        Ok(self.inner.store.set_setting(key, &data)?)
    }

    /// O limite de CPU e memória do que o daemon abre (`crate::limits`).
    pub fn resource_limits(&self) -> Result<ResourceLimitsStatus> {
        Ok(ResourceLimitsStatus {
            settings: self.load_setting(RESOURCE_LIMITS_KEY)?,
            supported: limits::supported(),
            active: limits::active(),
        })
    }

    /// Só salva depois que o sistema aceitou: a tela não mostra como ligado um limite que não vale.
    pub fn set_resource_limits(&self, settings: ResourceLimits) -> Result<ResourceLimitsStatus> {
        settings.check().and_then(|()| limits::apply(&settings)).map_err(ManagerError::Invalid)?;
        self.save_setting(RESOURCE_LIMITS_KEY, &settings)?;
        self.resource_limits()
    }

    /// Liga o limite salvo, na subida do daemon.
    pub fn apply_resource_limits(&self) -> Result<()> {
        let settings: ResourceLimits = self.load_setting(RESOURCE_LIMITS_KEY)?;
        if settings.enabled { limits::apply(&settings).map_err(ManagerError::Invalid) } else { Ok(()) }
    }

    /// Em que CLI e modelo cada nível roda (ADR 0051). Sem nada salvo e sem o Claude Code na máquina, os três rodam na
    /// CLI que está instalada, com o modelo padrão dela.
    pub fn model_levels(&self) -> Result<crate::levels::ModelLevels> {
        if self.inner.store.setting(crate::levels::SETTINGS_KEY)?.is_none() {
            return Ok(crate::levels::ModelLevels::for_agent(self.installed_agent()));
        }
        self.load_setting(crate::levels::SETTINGS_KEY)
    }

    pub fn save_model_levels(&self, levels: crate::levels::ModelLevels) -> Result<crate::levels::ModelLevels> {
        let levels = levels.normalized().map_err(ManagerError::Invalid)?;
        let data = serde_json::to_string(&levels).map_err(anyhow::Error::from)?;
        self.inner.store.set_setting(crate::levels::SETTINGS_KEY, &data)?;
        Ok(levels)
    }

    /// Configuração das integrações; a padrão se nunca foi salva.
    pub fn integration_settings(&self) -> Result<crate::integrations::IntegrationSettings> {
        Ok(match self.inner.store.setting(INTEGRATIONS_KEY)? {
            Some(data) => serde_json::from_str(&data).map_err(anyhow::Error::from)?,
            None => Default::default(),
        })
    }

    /// Valida e grava a configuração das integrações.
    pub fn save_integration_settings(
        &self,
        settings: crate::integrations::IntegrationSettings,
    ) -> Result<crate::integrations::IntegrationSettings> {
        let settings = settings.normalized().map_err(|e| ManagerError::Invalid(e.to_string()))?;
        let data = serde_json::to_string(&settings).map_err(anyhow::Error::from)?;
        self.inner.store.set_setting(INTEGRATIONS_KEY, &data)?;
        Ok(settings)
    }
}

/// Minúscula e sem acento, como a busca, para comparar o texto das regras de etiqueta.
fn fold_text(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
            'ì'..='ï' | 'ĩ' | 'ī' | 'ı' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
            'ś' | 'ş' | 'š' => 's',
            'ù'..='ü' | 'ũ' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            c => c,
        })
        .collect()
}
