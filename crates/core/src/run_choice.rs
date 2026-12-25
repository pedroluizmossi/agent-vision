//! Com que CLI, conta, modelo e esforço uma tarefa roda (ADR 0065). **A regra mora só aqui**: telas, `av`, bots,
//! agendamentos, workflows e o `delegate` dizem o que foi pedido, e o que faltou sai destas camadas, na ordem:
//!
//! 1. o **pedido**;
//! 2. a **tarefa de origem** (só a conta): a subtarefa e a revisão gastam da mesma conta de quem as abriu;
//! 3. o **preset** (só CLI, modelo e esforço);
//! 4. o **projeto** da pasta, já com o que ele herda do espaço (CLI e conta);
//! 5. o **padrão geral** do usuário ([`RunDefaults`]);
//! 6. a **CLI**: a primeira instalada, a conta principal, o modelo e o esforço padrão dela.
//!
//! - **`None` é "não informei"; texto vazio é "quero o padrão da CLI"** (modelo e esforço). O segundo para ali: não
//!   desce para o preset nem para o padrão geral.
//! - **Modelo e esforço são da CLI a que pertencem.** O preset só os dá quando a tarefa roda na CLI dele, e então fecha
//!   os dois: preset sem modelo é o padrão da CLI, e não o do usuário. O esforço do preset foi escolhido para o modelo
//!   dele: com outro modelo no pedido, não vale.
//! - **Só o Claude Code tem conta.** Nas outras CLIs a conta das camadas é ignorada; a do pedido é erro no envio.
//! - O resultado fica gravado na tarefa, com a origem de cada escolha ([`ChosenBy`]): mudar um padrão nunca muda uma
//!   tarefa que já existe, e o reenvio repete o que foi escolhido.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::{AgentKind, Preset, ProjectDefaults};

pub const SETTINGS_KEY: &str = "run_defaults";

/// Os padrões gerais do usuário. Vazio: a primeira CLI instalada, a conta principal e o modelo padrão de cada CLI.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct RunDefaults {
    pub agent: Option<AgentKind>,
    /// Modelo de cada CLI; a que falta usa o padrão dela.
    #[ts(type = "Partial<Record<AgentKind, string>>")]
    pub models: BTreeMap<AgentKind, String>,
    /// Conta do Claude Code (o nome da pasta, `claude-work`).
    pub account: Option<String>,
}

impl RunDefaults {
    pub fn normalized(mut self) -> Result<Self, String> {
        self.models = self.models.into_iter().map(|(agent, id)| (agent, id.trim().to_owned())).filter(|(_, id)| !id.is_empty()).collect();
        // O id vai para o argv da CLI.
        if let Some(id) = self.models.values().find(|id| id.len() > 200 || id.starts_with('-') || id.chars().any(|c| c.is_whitespace() || c.is_control())) {
            return Err(format!("modelo inválido: {id}"));
        }
        self.account = self.account.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty());
        Ok(self)
    }
}

/// `GET /api/run-defaults`. `saved: false`: o usuário ainda não gravou nenhum (o app manda os que tinha guardado).
#[derive(Clone, Debug, Default, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SavedRunDefaults {
    pub saved: bool,
    pub defaults: RunDefaults,
}

/// De que camada saiu uma escolha.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ChoiceSource {
    Request,
    Parent,
    Preset,
    Project,
    Defaults,
    Cli,
}

/// De onde saíram a conta, o modelo e o esforço de uma tarefa. Só o daemon grava.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ChosenBy {
    pub model: ChoiceSource,
    pub effort: ChoiceSource,
    /// `None` na CLI que não tem conta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub account: Option<ChoiceSource>,
}

/// O que foi pedido. `None` é "não informei".
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RunRequest {
    pub agent: Option<AgentKind>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub account: Option<String>,
}

/// Com o que a tarefa roda (`GET /api/run-choice`, que o app mostra antes do envio).
#[derive(Clone, Debug, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct RunChoice {
    pub agent: AgentKind,
    pub agent_from: ChoiceSource,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub account: Option<String>,
    pub chosen_by: ChosenBy,
}

/// O que cada camada tem a dizer.
#[derive(Default)]
pub struct Layers<'a> {
    pub preset: Option<&'a Preset>,
    /// A conta da tarefa de origem.
    pub parent_account: Option<String>,
    pub project: Option<&'a ProjectDefaults>,
    pub defaults: RunDefaults,
    /// A conta principal; `None` quando o daemon não conhece nenhuma.
    pub primary_account: Option<String>,
}

fn first<T>(options: impl IntoIterator<Item = (Option<T>, ChoiceSource)>) -> Option<(T, ChoiceSource)> {
    options.into_iter().find_map(|(value, from)| Some((value?, from)))
}

impl Layers<'_> {
    /// A CLI da tarefa. `installed`: a primeira instalada.
    pub fn agent(&self, asked: Option<AgentKind>, installed: AgentKind) -> (AgentKind, ChoiceSource) {
        first([
            (asked, ChoiceSource::Request),
            (self.preset.map(|p| p.agent), ChoiceSource::Preset),
            (self.project.and_then(|p| p.agent), ChoiceSource::Project),
            (self.defaults.agent, ChoiceSource::Defaults),
        ])
        .unwrap_or((installed, ChoiceSource::Cli))
    }

    pub fn resolve(&self, request: RunRequest, installed: AgentKind) -> RunChoice {
        let clean = |text: Option<String>| text.map(|t| t.trim().to_owned());
        let filled = |text: String| Some(text).filter(|t| !t.is_empty());
        let (agent, agent_from) = self.agent(request.agent, installed);
        let preset = self.preset.filter(|p| p.agent == agent);
        let (asked_model, asked_effort) = (clean(request.model), clean(request.effort));
        let preset_model = preset.and_then(|p| p.model.clone());
        let own_model = asked_model.as_ref().is_none_or(|m| filled(m.clone()) == preset_model);

        let (model, model_from) = match (asked_model, preset) {
            (Some(model), _) => (filled(model), ChoiceSource::Request),
            (None, Some(_)) => (preset_model, ChoiceSource::Preset),
            (None, None) => match self.defaults.models.get(&agent) {
                Some(model) => (Some(model.clone()), ChoiceSource::Defaults),
                None => (None, ChoiceSource::Cli),
            },
        };
        let (effort, effort_from) = match (asked_effort, preset) {
            (Some(effort), _) => (filled(effort), ChoiceSource::Request),
            (None, Some(p)) if own_model => (p.effort.clone(), ChoiceSource::Preset),
            _ => (None, ChoiceSource::Cli),
        };
        let asked_account = clean(request.account).and_then(filled).map(|a| (a, ChoiceSource::Request));
        // A conta pedida segue até o envio, que a recusa na CLI que não tem conta.
        let account = asked_account.or_else(|| {
            (agent == AgentKind::ClaudeCode).then(|| {
                first([
                    (self.parent_account.clone(), ChoiceSource::Parent),
                    (self.project.and_then(|p| p.account.clone()), ChoiceSource::Project),
                    (self.defaults.account.clone(), ChoiceSource::Defaults),
                    (self.primary_account.clone(), ChoiceSource::Cli),
                ])
            })?
        });
        let (account, account_from) = account.unzip();
        RunChoice { agent, agent_from, model, effort, account, chosen_by: ChosenBy { model: model_from, effort: effort_from, account: account_from } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Preset as AgentPreset;
    use ChoiceSource::{Cli, Defaults, Parent, Preset, Project, Request};

    fn preset(agent: AgentKind, model: Option<&str>, effort: Option<&str>) -> AgentPreset {
        serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::new_v4(), "name": "p", "agent": agent, "model": model, "effort": effort,
            "created_at": "2026-12-25T00:00:00Z", "updated_at": "2026-12-25T00:00:00Z",
        }))
        .unwrap()
    }

    fn defaults() -> RunDefaults {
        RunDefaults {
            agent: Some(AgentKind::Codex),
            models: [(AgentKind::ClaudeCode, "opus".to_owned()), (AgentKind::Codex, "gpt".to_owned())].into(),
            account: Some("claude-geral".into()),
        }
    }

    fn ask(agent: Option<AgentKind>, model: Option<&str>, effort: Option<&str>) -> RunRequest {
        RunRequest { agent, model: model.map(Into::into), effort: effort.map(Into::into), account: None }
    }

    #[test]
    fn a_cli_sai_do_pedido_do_preset_do_projeto_do_padrao_e_da_maquina_nesta_ordem() {
        let p = preset(AgentKind::Omp, None, None);
        let project = ProjectDefaults { agent: Some(AgentKind::Agy), ..Default::default() };
        let mut layers = Layers { preset: Some(&p), project: Some(&project), defaults: defaults(), ..Default::default() };
        let agent = |l: &Layers, asked| l.agent(asked, AgentKind::ClaudeCode);
        assert_eq!(agent(&layers, Some(AgentKind::ClaudeCode)), (AgentKind::ClaudeCode, Request));
        assert_eq!(agent(&layers, None), (AgentKind::Omp, Preset));
        layers.preset = None;
        assert_eq!(agent(&layers, None), (AgentKind::Agy, Project));
        layers.project = None;
        assert_eq!(agent(&layers, None), (AgentKind::Codex, Defaults));
        layers.defaults = RunDefaults::default();
        assert_eq!(agent(&layers, None), (AgentKind::ClaudeCode, Cli));
    }

    #[test]
    fn modelo_vazio_e_o_padrao_da_cli_e_ausente_desce_as_camadas() {
        let layers = Layers { defaults: defaults(), ..Default::default() };
        let claude = Some(AgentKind::ClaudeCode);
        let model = |request| {
            let choice = layers.resolve(request, AgentKind::ClaudeCode);
            (choice.model, choice.chosen_by.model)
        };
        assert_eq!(model(ask(claude, None, None)), (Some("opus".into()), Defaults));
        assert_eq!(model(ask(claude, Some(" "), None)), (None, Request));
        assert_eq!(model(ask(claude, Some("haiku"), None)), (Some("haiku".into()), Request));
        // O modelo padrão de uma CLI nunca vai para outra.
        assert_eq!(model(ask(Some(AgentKind::Omp), None, None)), (None, Cli));
    }

    #[test]
    fn o_preset_fecha_modelo_e_esforco_so_na_cli_dele() {
        let p = preset(AgentKind::ClaudeCode, Some("sonnet"), Some("high"));
        let layers = Layers { preset: Some(&p), defaults: defaults(), ..Default::default() };
        let run = |request| {
            let c = layers.resolve(request, AgentKind::ClaudeCode);
            (c.model, c.effort)
        };
        let own = (Some("sonnet".to_owned()), Some("high".to_owned()));
        assert_eq!(run(ask(None, None, None)), own);
        assert_eq!(run(ask(None, Some("sonnet"), None)), own);
        // O esforço era do modelo do preset.
        assert_eq!(run(ask(None, Some("haiku"), None)), (Some("haiku".into()), None));
        assert_eq!(run(ask(None, Some(""), None)), (None, None));
        assert_eq!(run(ask(Some(AgentKind::Codex), None, None)), (Some("gpt".into()), None));
        // Preset sem modelo escolheu o padrão da CLI, e não o do usuário.
        let bare = preset(AgentKind::ClaudeCode, None, None);
        let layers = Layers { preset: Some(&bare), defaults: defaults(), ..Default::default() };
        let choice = layers.resolve(RunRequest::default(), AgentKind::Codex);
        assert_eq!((choice.model, choice.chosen_by.model), (None, Preset));
    }

    #[test]
    fn a_conta_segue_a_origem_depois_o_projeto_e_so_existe_no_claude_code() {
        let project = ProjectDefaults { account: Some("claude-projeto".into()), ..Default::default() };
        let mut layers = Layers {
            parent_account: Some("claude-pai".into()),
            project: Some(&project),
            defaults: defaults(),
            primary_account: Some("claude".into()),
            ..Default::default()
        };
        let account = |l: &Layers, agent, asked: Option<&str>| {
            let c = l.resolve(RunRequest { agent: Some(agent), account: asked.map(Into::into), ..Default::default() }, agent);
            c.account.zip(c.chosen_by.account)
        };
        let some = |name: &str, from| Some((name.to_owned(), from));
        assert_eq!(account(&layers, AgentKind::ClaudeCode, Some("x")), some("x", Request));
        assert_eq!(account(&layers, AgentKind::ClaudeCode, Some(" ")), some("claude-pai", Parent));
        assert_eq!(account(&layers, AgentKind::Codex, None), None);
        layers.parent_account = None;
        assert_eq!(account(&layers, AgentKind::ClaudeCode, None), some("claude-projeto", Project));
        layers.project = None;
        assert_eq!(account(&layers, AgentKind::ClaudeCode, None), some("claude-geral", Defaults));
        layers.defaults.account = None;
        assert_eq!(account(&layers, AgentKind::ClaudeCode, None), some("claude", Cli));
        layers.primary_account = None;
        assert_eq!(account(&layers, AgentKind::ClaudeCode, None), None);
    }

    #[test]
    fn padroes_limpos_e_sem_modelo_que_viraria_opcao() {
        let with = |id: &str| RunDefaults { models: [(AgentKind::Omp, id.to_owned())].into(), account: Some(" ".into()), ..Default::default() };
        assert_eq!(with("  ").normalized().unwrap(), RunDefaults::default());
        assert_eq!(with(" a/b ").normalized().unwrap().models[&AgentKind::Omp], "a/b");
        assert!(with("--x").normalized().is_err() && with("a b").normalized().is_err());
    }
}
