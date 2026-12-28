//! Quando cada CLI compacta a conversa (ADR 0075).
//!
//! - **Duas camadas, só:** o valor do agent-vision para a CLI (chave [`KEY`] em `settings`) ou, sem ele, o que a própria CLI
//!   tem configurado. Não há valor por projeto, preset, bot ou conversa: não crie um.
//! - **Herdar é não mexer:** sem valor aqui, a invocação sai igual. A exceção é o Antigravity na sessão viva, em que o hub
//!   ignora a variável da CLI ([`AGY_ENV`]): o daemon a lê e passa o valor pela ponte.
//! - **[`inherited`] é só para mostrar** o que vale na CLI e calcular a porcentagem do contexto. Lê a configuração do usuário,
//!   sem gravar; a do projeto não é lida. Arquivo ilegível é o mesmo que nada configurado.
//! - A CLI reduz sozinha um valor maior que a janela do modelo (conferido no Claude Code, no Oh My Pi e no Antigravity).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{AgentKind, CompactionLimit};

/// Chave na tabela `settings`: o valor de cada CLI, em tokens. CLI ausente herda.
pub const KEY: &str = "compaction";
/// O menor valor aceito. O Claude Code recusa menos que isto, e no Antigravity um limite menor que o contexto inicial faz toda
/// mensagem falhar.
pub const MIN_TOKENS: u64 = 100_000;
pub const MAX_TOKENS: u64 = 10_000_000;

pub const CLAUDE_ENV: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";
pub const AGY_ENV: &str = "AGY_CLI_AUTO_COMPACT_OVERRIDE";

pub type Chosen = BTreeMap<AgentKind, u64>;

/// Um limite achado na configuração da CLI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct InheritedLimit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub tokens: Option<u64>,
    /// Porcentagem da janela do modelo, no lugar de `tokens` (Oh My Pi).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub percent: Option<f64>,
    /// Só para este modelo, como a CLI o escreve; um `*` no fim vale por prefixo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<String>,
    /// A conta do Claude Code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub account: Option<String>,
    /// O arquivo ou a variável de onde veio.
    pub source: String,
}

/// O limite de uma CLI nas Configurações.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CompactionSetting {
    pub agent: AgentKind,
    /// O valor do agent-vision; `null` herda da CLI.
    #[ts(type = "number | null")]
    pub tokens: Option<u64>,
    /// O que a CLI tem configurado. Vazio: o padrão dela.
    pub inherited: Vec<InheritedLimit>,
    #[ts(type = "number")]
    pub min: u64,
    #[ts(type = "number")]
    pub max: u64,
}

impl InheritedLimit {
    fn new(source: &str, tokens: Option<u64>, percent: Option<f64>) -> Option<Self> {
        let tokens = tokens.filter(|t| *t > 0);
        let percent = percent.filter(|p| *p > 0.0 && *p <= 100.0);
        (tokens.is_some() || percent.is_some()).then(|| Self { tokens, percent, model: None, account: None, source: source.to_owned() })
    }

    fn covers(&self, model: &str) -> bool {
        let Some(key) = &self.model else { return true };
        // `[1m]` escolhe a janela, não é parte do nome.
        let model = model.split('[').next().unwrap_or(model);
        match key.strip_suffix('*') {
            Some(prefix) => model.starts_with(prefix),
            None => model == key || model.strip_prefix(key.as_str()).is_some_and(is_date) || key.rsplit_once('/').is_some_and(|(_, id)| id == model),
        }
    }
}

/// O sufixo de data de um modelo (`-20260101`).
fn is_date(rest: &str) -> bool {
    rest.strip_prefix('-').is_some_and(|d| d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit()))
}

/// `800000`, `800K` ou `0.5M`, como o `agy` aceita. A porcentagem fica de fora: o hub não diz a janela antes da conversa.
pub fn parse_tokens(text: &str) -> Option<u64> {
    let text = text.trim();
    let (digits, unit) = match text.char_indices().last()? {
        (at, 'k' | 'K') => (&text[..at], 1e3),
        (at, 'm' | 'M') => (&text[..at], 1e6),
        _ => (text, 1.0),
    };
    let value = digits.parse::<f64>().ok()? * unit;
    (value >= 1.0 && value <= MAX_TOKENS as f64).then_some(value as u64)
}

/// O que a CLI tem configurado fora do agent-vision. `home`: a pasta de configuração dela (a da conta, no Claude Code). `env`: o
/// ambiente do daemon, que a CLI herda.
pub fn inherited(agent: AgentKind, home: Option<&Path>, env: impl Fn(&str) -> Option<String>) -> Vec<InheritedLimit> {
    let read = |name: &str| {
        let path = home?.join(name);
        Some((std::fs::read_to_string(&path).ok()?, path.display().to_string()))
    };
    match agent {
        AgentKind::ClaudeCode => {
            // A variável vence o arquivo, também o valor por modelo.
            if let Some(limit) = env(CLAUDE_ENV).and_then(|v| InheritedLimit::new(CLAUDE_ENV, parse_tokens(&v), None)) {
                return vec![limit];
            }
            read("settings.json").and_then(|(text, path)| Some(claude(&serde_json::from_str(&text).ok()?, &path))).unwrap_or_default()
        }
        AgentKind::Codex => read("config.toml")
            .and_then(|(text, path)| {
                let limit = text.parse::<toml::Table>().ok()?.get("model_auto_compact_token_limit")?.as_integer()?;
                InheritedLimit::new(&path, u64::try_from(limit).ok(), None)
            })
            .into_iter()
            .collect(),
        AgentKind::Omp => read("config.yml").and_then(|(text, path)| Some(omp(&serde_saphyr::from_str(&text).ok()?, &path))).unwrap_or_default(),
        AgentKind::Agy => env(AGY_ENV)
            .and_then(|v| InheritedLimit::new(AGY_ENV, parse_tokens(&v).map(|t| t.max(MIN_TOKENS)), None))
            .into_iter()
            .collect(),
    }
}

fn claude(settings: &Value, source: &str) -> Vec<InheritedLimit> {
    let by_model = settings["modelSettings"].as_object().into_iter().flatten().filter_map(|(model, s)| {
        let limit = InheritedLimit::new(source, s["autoCompactWindow"].as_u64(), None)?;
        Some(InheritedLimit { model: Some(model.clone()), ..limit })
    });
    by_model.chain(InheritedLimit::new(source, settings["autoCompactWindow"].as_u64(), None)).collect()
}

fn omp(config: &Value, source: &str) -> Vec<InheritedLimit> {
    let compaction = &config["compaction"];
    if compaction["enabled"] == false {
        return Vec::new();
    }
    let entry = |v: &Value| match v {
        Value::String(text) => match text.strip_suffix('%') {
            Some(percent) => InheritedLimit::new(source, None, percent.trim().parse().ok()),
            // `f400000`: um ponto fixo.
            None => InheritedLimit::new(source, parse_tokens(text.strip_prefix(['f', 'F']).unwrap_or(text)), None),
        },
        v => InheritedLimit::new(source, v.as_u64(), None),
    };
    let models = compaction["modelThresholds"].as_object().filter(|_| compaction["modelThresholdsEnabled"] != false);
    let by_model = models.into_iter().flatten().filter_map(|(model, v)| Some(InheritedLimit { model: Some(model.clone()), ..entry(v)? }));
    // Com os dois, a CLI usa os tokens.
    let general = InheritedLimit::new(source, compaction["thresholdTokens"].as_u64(), None)
        .or_else(|| InheritedLimit::new(source, None, compaction["thresholdPercent"].as_f64()));
    by_model.chain(general).collect()
}

/// O limite que vale para uma conversa: o do agent-vision ou o da CLI, com o do modelo antes do geral. `None`: o padrão da CLI,
/// que ela não conta.
pub fn in_use(chosen: Option<u64>, inherited: &[InheritedLimit], model: Option<&str>, window: Option<u64>) -> Option<CompactionLimit> {
    let fit = |tokens: u64| window.map_or(tokens, |w| tokens.min(w));
    if let Some(tokens) = chosen {
        return Some(CompactionLimit { tokens: fit(tokens), inherited: false });
    }
    let of_model = model.and_then(|m| {
        let own = inherited.iter().filter(|l| l.model.is_some() && l.covers(m));
        // O nome inteiro vence o prefixo, e o prefixo maior, o menor.
        own.max_by_key(|l| l.model.as_ref().map(|k| (!k.ends_with('*'), k.len())))
    });
    let limit = of_model.or_else(|| inherited.iter().find(|l| l.model.is_none()))?;
    let tokens = limit.tokens.or_else(|| Some((window? as f64 * limit.percent? / 100.0) as u64))?;
    Some(CompactionLimit { tokens: fit(tokens), inherited: true })
}

/// O arquivo que o Oh My Pi lê por `--config`. Desliga os limites por modelo do usuário, que venceriam este.
pub fn omp_overlay(tokens: u64) -> String {
    format!("compaction:\n  enabled: true\n  thresholdTokens: {tokens}\n  modelThresholdsEnabled: false\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(agent: AgentKind, file: &str, text: &str) -> Vec<InheritedLimit> {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(file), text).unwrap();
        inherited(agent, Some(dir.path()), |_| None)
    }

    fn tokens(limits: &[InheritedLimit], model: &str) -> Option<u64> {
        in_use(None, limits, Some(model), Some(1_000_000)).map(|l| l.tokens)
    }

    #[test]
    fn claude_herda_por_modelo_e_a_variavel_vence() {
        let text = r#"{"autoCompactWindow":300000,"modelSettings":{"claude-opus-5-5":{"autoCompactWindow":600000},"claude-x":{"effortLevel":"low"}}}"#;
        let limits = found(AgentKind::ClaudeCode, "settings.json", text);
        assert_eq!(limits.len(), 2);
        assert_eq!(tokens(&limits, "claude-opus-5-5"), Some(600_000));
        assert_eq!(tokens(&limits, "claude-opus-5-5[1m]"), Some(600_000));
        assert_eq!(tokens(&limits, "claude-opus-5-5-20260901"), Some(600_000));
        // Outro modelo com o mesmo começo não herda o valor dele.
        assert_eq!(tokens(&limits, "claude-opus-5-55"), Some(300_000));

        let env = inherited(AgentKind::ClaudeCode, None, |name| (name == CLAUDE_ENV).then(|| "200000".into()));
        assert_eq!((env.len(), env[0].source.as_str(), tokens(&env, "claude-opus-5-5")), (1, CLAUDE_ENV, Some(200_000)));
    }

    #[test]
    fn codex_e_antigravity() {
        let limits = found(AgentKind::Codex, "config.toml", "model = \"x\"\nmodel_auto_compact_token_limit = 180000\n");
        assert_eq!(tokens(&limits, "x"), Some(180_000));
        assert!(found(AgentKind::Codex, "config.toml", "model = \"x\"\n").is_empty());
        let agy = |value: &str| inherited(AgentKind::Agy, None, |_| Some(value.into())).first().and_then(|l| l.tokens);
        assert_eq!([agy("800K"), agy("0.5M"), agy("700000")], [Some(800_000), Some(500_000), Some(700_000)]);
        // Abaixo do mínimo a conversa nem começaria; a porcentagem não dá para passar ao hub.
        assert_eq!([agy("20000"), agy("80%"), agy("")], [Some(MIN_TOKENS), None, None]);
    }

    #[test]
    fn omp_por_modelo_prefixo_porcentagem_e_desligado() {
        let limits = found(
            AgentKind::Omp,
            "config.yml",
            "compaction:\n  thresholdTokens: -1\n  thresholdPercent: 70\n  modelThresholds:\n    openai/gpt-x: f400000\n    openai/*: 80%\n    zai/glm: 90000\n",
        );
        assert_eq!(tokens(&limits, "gpt-x"), Some(400_000));
        assert_eq!(tokens(&limits, "openai/outro"), Some(800_000));
        assert_eq!(tokens(&limits, "zai/glm"), Some(90_000));
        assert_eq!(tokens(&limits, "qualquer"), Some(700_000));
        // Sem a janela, a porcentagem não vira tokens.
        assert_eq!(in_use(None, &limits, Some("qualquer"), None), None);
        assert!(found(AgentKind::Omp, "config.yml", "compaction:\n  enabled: false\n  thresholdTokens: 200000\n").is_empty());
        assert!(found(AgentKind::Omp, "config.yml", "compaction: [").is_empty());
    }

    #[test]
    fn o_do_agent_vision_vence_e_nunca_passa_da_janela() {
        let limits = found(AgentKind::ClaudeCode, "settings.json", r#"{"autoCompactWindow":300000}"#);
        assert_eq!(in_use(Some(500_000), &limits, None, Some(1_000_000)), Some(CompactionLimit { tokens: 500_000, inherited: false }));
        assert_eq!(in_use(Some(500_000), &limits, None, Some(272_000)), Some(CompactionLimit { tokens: 272_000, inherited: false }));
        assert_eq!(in_use(None, &limits, None, None), Some(CompactionLimit { tokens: 300_000, inherited: true }));
        assert_eq!(in_use(None, &[], Some("x"), Some(1)), None);
    }

    #[test]
    fn overlay_do_omp_e_lido_como_o_proprio_config() {
        let limits = found(AgentKind::Omp, "config.yml", &omp_overlay(250_000));
        assert_eq!(limits.iter().map(|l| l.tokens).collect::<Vec<_>>(), [Some(250_000)]);
    }
}
