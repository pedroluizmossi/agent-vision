//! Os padrões de execução e a escolha de cada tarefa. A regra está em [`crate::run_choice`]; aqui só se juntam as
//! camadas. Quem monta um `TaskSpec` deixa `None` no que ninguém pediu: `prepare_spec` resolve no envio.

use std::path::PathBuf;

use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::model::{AgentKind, BusMessage, Preset, Project, Task, TaskSpec};
use crate::run_choice::{ChoiceSource, ChosenBy, Layers, RunChoice, RunDefaults, RunRequest, SETTINGS_KEY, SavedRunDefaults};

impl Manager {
    pub fn run_defaults(&self) -> Result<SavedRunDefaults> {
        Ok(SavedRunDefaults { saved: self.inner.store.setting(SETTINGS_KEY)?.is_some(), defaults: self.load_setting(SETTINGS_KEY)? })
    }

    /// Grava os padrões gerais. `only_if_unset`: os que o app guardava antes de eles morarem aqui, que nunca passam por
    /// cima do que já foi gravado (dois apps podem mandar os seus); a conta que não existe mais fica de fora.
    pub fn set_run_defaults(&self, defaults: RunDefaults, only_if_unset: bool) -> Result<SavedRunDefaults> {
        let mut defaults = defaults.normalized().map_err(ManagerError::Invalid)?;
        let _claim = self.inner.claims.lock(Uuid::from_u128(0x7275_6e5f_6465_6661_756c_7473));
        let current = self.run_defaults()?;
        if only_if_unset {
            if current.saved {
                return Ok(current);
            }
            defaults.account = defaults.account.filter(|a| self.claude_home_for(a).is_some());
        } else if defaults.account != current.defaults.account {
            self.check_account(defaults.account.as_deref())?;
        }
        self.save_setting(SETTINGS_KEY, &defaults)?;
        self.publish(BusMessage::RunDefaultsChanged);
        Ok(SavedRunDefaults { saved: true, defaults })
    }

    /// Recusa uma conta que o daemon não conhece.
    pub(super) fn check_account(&self, account: Option<&str>) -> Result<()> {
        match account.filter(|a| self.claude_home_for(a).is_none()) {
            Some(account) => Err(unknown_account(account)),
            None => Ok(()),
        }
    }

    /// A pasta da conta de uma tarefa que já existe; `None` sem conta. A conta que saiu da lista é erro: sem ele, a CLI
    /// abriria na principal e gastaria do plano errado.
    pub fn account_home(&self, spec: &TaskSpec) -> Result<Option<PathBuf>> {
        let Some(account) = spec.account.as_deref() else { return Ok(None) };
        self.claude_home_for(account).map(Some).ok_or_else(|| unknown_account(account))
    }

    fn layers<'a>(&self, preset: Option<&'a Preset>, project: Option<&'a Project>, parent: Option<&Task>) -> Result<Layers<'a>> {
        let mut defaults = self.run_defaults()?.defaults;
        // O padrão geral não é de um projeto nem de um pedido: a CLI que saiu da máquina dá lugar à que está.
        defaults.agent = defaults.agent.filter(|agent| self.resolve_binary(*agent).is_some());
        Ok(Layers {
            preset,
            parent_account: parent.map(|p| self.account_above(p)).transpose()?.flatten(),
            project: project.map(|p| &p.defaults),
            defaults,
            primary_account: self.default_account(AgentKind::ClaudeCode),
        })
    }

    /// A conta da tarefa do Claude Code mais próxima, de `task` para cima: uma subtarefa de outra CLI no meio não a perde.
    fn account_above(&self, task: &Task) -> Result<Option<String>> {
        let mut next = Some(task.clone());
        // O teto é contra um ciclo num banco estragado.
        for _ in 0..64 {
            let Some(task) = next else { break };
            if task.spec.agent == AgentKind::ClaudeCode {
                // Tarefa de antes da conta gravada: rodava na principal.
                return Ok(task.spec.account.or_else(|| self.default_account(AgentKind::ClaudeCode)));
            }
            next = match task.parent_id {
                Some(id) => self.inner.store.get_task(id)?,
                None => None,
            };
        }
        Ok(None)
    }

    /// A CLI de uma tarefa que ninguém disse qual é (bots, agendamentos, trabalho contínuo).
    pub(super) fn pick_agent(&self, preset: Option<&Preset>, project: &Project) -> Result<AgentKind> {
        Ok(self.layers(preset, Some(project), None)?.agent(None, self.installed_agent()).0)
    }

    /// Com o que uma tarefa enviada agora rodaria, sem criar nada. `dir` é a pasta dela.
    pub fn run_choice(&self, dir: Option<&str>, preset: Option<Uuid>, request: RunRequest) -> Result<RunChoice> {
        let presets = self.presets()?;
        let preset = preset.map(|id| presets.iter().find(|p| p.id == id).ok_or(ManagerError::PresetNotFound(id))).transpose()?;
        let project = dir.map(|dir| self.project_for_dir(dir)).transpose()?.flatten();
        Ok(self.layers(preset, project.as_ref(), None)?.resolve(request, self.installed_agent()))
    }

    /// Preenche conta, modelo e esforço de um envio. `settled`: a spec já passou por aqui (reenvio, repetição, ramo,
    /// sessão retomada), e modelo vazio é o que ela escolheu.
    pub(super) fn settle_choice(&self, spec: &mut TaskSpec, preset: Option<&Preset>, project: Option<&Project>, parent: Option<&Task>, settled: bool) -> Result<()> {
        if settled {
            // O que veio de fora junto (sessão retomada) pode trazer texto vazio: é o padrão da CLI.
            for text in [&mut spec.model, &mut spec.effort, &mut spec.account] {
                *text = text.take().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
            }
            if spec.agent == AgentKind::ClaudeCode && spec.account.is_none() {
                spec.account = self.default_account(spec.agent);
                spec.chosen_by = spec.chosen_by.map(|by| ChosenBy { account: spec.account.as_ref().map(|_| ChoiceSource::Cli), ..by });
            }
        } else {
            let request = RunRequest { agent: Some(spec.agent), model: spec.model.take(), effort: spec.effort.take(), account: spec.account.take() };
            let choice = self.layers(preset, project, parent)?.resolve(request, spec.agent);
            (spec.model, spec.effort, spec.account) = (choice.model, choice.effort, choice.account);
            spec.chosen_by = Some(choice.chosen_by);
        }
        if spec.account.is_some() && spec.agent != AgentKind::ClaudeCode {
            return Err(ManagerError::Invalid("só o Claude Code tem conta".into()));
        }
        self.check_account(spec.account.as_deref())
    }
}

fn unknown_account(account: &str) -> ManagerError {
    ManagerError::Invalid(format!(
        "a conta do Claude Code `{account}` não está na lista de contas; ponha a pasta dela de volta em Configurações → Contas ou escolha outra conta"
    ))
}
