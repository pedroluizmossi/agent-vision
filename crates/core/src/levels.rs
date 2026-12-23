//! Níveis de modelo (ADR 0051): **leve**, **médio** e **forte**, e em que CLI, modelo e esforço cada um roda. Quem
//! delega diz o nível que o trabalho pede; o usuário diz, num lugar só, quem o atende.
//!
//! - **Por que existir:** escrever um texto não precisa do modelo que acha a causa de um erro. Sem o nível, o agent que
//!   divide o trabalho não sabe qual é o modelo barato desta máquina, e delega tudo no padrão da CLI.
//! - **O padrão funciona sem configurar nada**: as três famílias do Claude Code, por apelido, que a CLI resolve. Sem ele
//!   na máquina, a CLI instalada com o modelo padrão dela.
//! - **O explícito vence.** `model` e `effort` escritos na delegação ficam; a `agent` escrita junto com um nível de
//!   outra CLI é erro, porque o modelo do nível não existe nela.
//! - **Preset e nível não se misturam**: o preset já diz a CLI e o modelo, e o nível os trocaria sem ninguém ver. O
//!   `delegate` recusa os dois juntos (`orchestration.rs`).
//! - O nível vira CLI e modelo na hora de abrir a tarefa, que guarda os dois: mudar a configuração não muda o que já rodou.

use serde::{Deserialize, Serialize};

use crate::model::{AgentKind, valid_effort};

pub const SETTINGS_KEY: &str = "model_levels";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ModelLevel {
    Light,
    Standard,
    Strong,
}

impl ModelLevel {
    pub const ALL: [Self; 3] = [Self::Light, Self::Standard, Self::Strong];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Standard => "standard",
            Self::Strong => "strong",
        }
    }

    /// Para que serve, no texto que os agents leem.
    pub fn use_for(self) -> &'static str {
        match self {
            Self::Light => "trabalho mecânico e fácil de conferir: escrever ou formatar Markdown, resumir, extrair dados, renomear, traduzir, \
                            mudança pequena já descrita em detalhe",
            Self::Standard => "implementar um plano pronto, escrever testes, revisar uma mudança comum, pesquisar no código",
            Self::Strong => "decidir: achar a causa de um erro, planejar, dividir o trabalho, escolher entre opções, revisar o que é arriscado",
        }
    }
}

impl std::str::FromStr for ModelLevel {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|level| level.as_str() == text.trim())
            .ok_or_else(|| format!("nível inválido `{text}`: use light, standard ou strong"))
    }
}

/// Quem atende um nível.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct LevelTarget {
    pub agent: AgentKind,
    /// `None`: o modelo padrão da CLI.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct ModelLevels {
    pub light: LevelTarget,
    pub standard: LevelTarget,
    pub strong: LevelTarget,
}

impl Default for ModelLevels {
    fn default() -> Self {
        let claude = |model: &str| LevelTarget { agent: AgentKind::ClaudeCode, model: Some(model.into()), effort: None };
        Self { light: claude("haiku"), standard: claude("sonnet"), strong: claude("opus") }
    }
}

impl ModelLevels {
    /// O padrão numa máquina em que a CLI é `agent`: só o Claude Code tem apelidos que valem para qualquer conta.
    pub fn for_agent(agent: AgentKind) -> Self {
        if agent == AgentKind::ClaudeCode {
            return Self::default();
        }
        let target = LevelTarget { agent, model: None, effort: None };
        Self { light: target.clone(), standard: target.clone(), strong: target }
    }

    pub fn get(&self, level: ModelLevel) -> &LevelTarget {
        match level {
            ModelLevel::Light => &self.light,
            ModelLevel::Standard => &self.standard,
            ModelLevel::Strong => &self.strong,
        }
    }

    pub fn normalized(mut self) -> Result<Self, String> {
        for target in [&mut self.light, &mut self.standard, &mut self.strong] {
            let clean = |text: Option<String>| text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
            target.model = clean(target.model.take());
            target.effort = clean(target.effort.take());
            // Os dois vão para o argv da CLI.
            if let Some(model) = &target.model
                && (model.len() > 200 || model.starts_with('-') || model.chars().any(|c| c.is_whitespace() || c.is_control()))
            {
                return Err(format!("modelo inválido: {model}"));
            }
            if let Some(effort) = target.effort.as_ref().filter(|e| !valid_effort(e)) {
                return Err(format!("esforço inválido: {effort}"));
            }
        }
        Ok(self)
    }

    /// Quem atende `level`, com o que veio escrito junto por cima.
    pub fn resolve(&self, level: ModelLevel, agent: Option<AgentKind>, model: Option<String>, effort: Option<String>) -> Result<LevelTarget, String> {
        let target = self.get(level);
        if let Some(agent) = agent.filter(|agent| *agent != target.agent) {
            return Err(format!(
                "o nível `{}` roda em {}, e o pedido diz {}: tire a CLI ou o nível",
                level.as_str(),
                target.agent.label(),
                agent.label()
            ));
        }
        let clean = |text: Option<String>| text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
        let (model, effort) = (clean(model), clean(effort));
        // O esforço do nível foi escolhido para o modelo dele.
        let effort = effort.or_else(|| target.effort.clone().filter(|_| model.is_none()));
        Ok(LevelTarget { agent: target.agent, model: model.or_else(|| target.model.clone()), effort })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_explicito_vence_e_cli_de_outro_nivel_e_erro() {
        let levels = ModelLevels {
            light: LevelTarget { agent: AgentKind::Omp, model: Some("barato/x".into()), effort: Some("low".into()) },
            ..ModelLevels::default()
        };
        let light = levels.resolve(ModelLevel::Light, None, None, None).unwrap();
        assert_eq!(light, levels.light);
        let other = levels.resolve(ModelLevel::Light, Some(AgentKind::Omp), Some("y".into()), None).unwrap();
        assert_eq!((other.model.as_deref(), other.effort), (Some("y"), None));
        assert!(levels.resolve(ModelLevel::Light, Some(AgentKind::ClaudeCode), None, None).unwrap_err().contains("`light`"));
        assert!("leve".parse::<ModelLevel>().is_err() && "strong".parse() == Ok(ModelLevel::Strong));
        // Modelo ou esforço só com espaços não sobrescrevem nem apagam o do nível.
        let blank = levels.resolve(ModelLevel::Light, None, Some("  ".into()), Some(" ".into())).unwrap();
        assert_eq!(blank, levels.light);
    }

    #[test]
    fn configuracao_limpa_e_recusa_o_que_viraria_opcao() {
        let with = |model: &str| ModelLevels {
            light: LevelTarget { agent: AgentKind::Omp, model: Some(model.into()), effort: Some(" ".into()) },
            ..ModelLevels::default()
        };
        assert_eq!(with(" ").normalized().unwrap().light, LevelTarget { agent: AgentKind::Omp, model: None, effort: None });
        assert!(with("--x").normalized().is_err() && with("a b").normalized().is_err());
        // Configuração de antes de um nível existir completa com o padrão.
        let partial: ModelLevels = serde_json::from_str(r#"{"light":{"agent":"omp"}}"#).unwrap();
        assert_eq!((partial.light.agent, &partial.strong), (AgentKind::Omp, &ModelLevels::default().strong));
    }
}
