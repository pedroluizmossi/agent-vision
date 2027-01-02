//! A orquestração direta (ADR 0076): o envio, a proposta e a aprovação que põe a própria conversa para coordenar.
//!
//! # Regras
//!
//! - **O portão** ([`Manager::awaiting_plan`]): sem um plano aprovado, a conversa não delega (`can_delegate`), não abre
//!   subtarefa por caminho nenhum (`check_tree_room`, por onde passam a delegação, o pedido a um bot e o `@assistente`) nem
//!   dispara a revisão automática. O que o abre é o vínculo com o item, gravado só por [`Manager::approve_direct`]; na
//!   dúvida (a leitura do banco falhou), ele fica fechado.
//! - **A autonomia sai desse mesmo estado**, no envio e a cada turno: só leitura antes, `full` depois. Nem o cliente nem o
//!   preset a escolhem.
//! - **As ferramentas conferem o papel a cada chamada** ([`Manager::direct_call`]), e as do Assistente não aceitam esta
//!   conversa (`assistant_call`).
//! - **A proposta é um pedido em `assistant_actions`**, com a edição, o aceite, a versão e o fim único de
//!   `manager/assistant.rs`. Aprovar não cria tarefa: numa transação só, sob `claims` da conversa e depois do item, grava o
//!   plano e liga o objetivo a ela.

use chrono::Utc;
use serde_json::{Value, json};
use uuid::Uuid;

use super::assistant::{MAX_PROMPT_CHARS, compact, invalid, is_new_plan, required, text};
use super::{Manager, MessageOptions, Result, SubmitOptions};
use crate::assistant::{self, ActionState, AssistantAction};
use crate::direct;
use crate::model::{Autonomy, Task, TaskSpec, WorktreeState};
use crate::work::WorkItem;

/// A pasta é de um repositório com ao menos um commit, de onde uma worktree pode partir.
fn has_commit(dir: &str) -> bool {
    git2::Repository::discover(dir).is_ok_and(|repo| repo.head().and_then(|head| head.peel_to_commit().map(drop)).is_ok())
}

impl Manager {
    /// A tarefa recebe as ferramentas de propor o plano: é uma orquestração direta que ainda não tem um aprovado.
    pub fn uses_direct_tools(&self, task: &Task) -> bool {
        self.awaiting_plan(task)
    }

    /// A orquestração direta ainda não tem um plano aprovado: não delega nem abre subtarefa.
    pub(super) fn awaiting_plan(&self, task: &Task) -> bool {
        direct::is_direct(task) && !matches!(self.work_for_execution(task.id), Ok(Some(_)))
    }

    /// Confere e ajusta o envio de uma orquestração direta; as outras tarefas passam sem mudança. `work`: a execução já
    /// nasce ligada a um item, o que aqui só vale no reenvio de uma que já tinha o plano aprovado.
    pub(super) fn prepare_direct(&self, spec: &mut TaskSpec, options: &SubmitOptions, parent: Option<&Task>, work: bool, retry: bool) -> Result<()> {
        if parent.is_some() || !direct::asks_direct(options.meta.iter()) {
            return Ok(());
        }
        if options.meta.contains_key(assistant::META_ROLE) || options.terminal.is_some() {
            return Err(invalid("uma orquestração direta não é uma conversa do assistente nem uma tarefa do terminal"));
        }
        if work && !retry {
            return Err(invalid("uma orquestração direta começa sem item: ela propõe o plano. Para um item que já existe, execute-o pelo quadro"));
        }
        if spec.review_with.is_some() || spec.review_of.is_some() || spec.repeat_daily {
            return Err(invalid("uma orquestração direta não leva revisão automática nem repetição: a revisão é de cada tarefa do plano"));
        }
        let project = self.project_for(&spec.cwd)?.ok_or_else(|| invalid("escolha um projeto cadastrado para orquestrar"))?;
        self.check_direct_reach(project.id, spec.delegates_to.as_deref())?;
        // Sem um commit não há de onde abrir a worktree, e a orquestração roda na pasta do projeto.
        spec.isolated = spec.isolated && has_commit(&spec.cwd);
        spec.autonomy = if work { Autonomy::Full } else { Autonomy::ReadOnly };
        Ok(())
    }

    /// O que a coordenação precisa para existir: um nível de subtarefa, alguém para quem delegar e um projeto que não
    /// esteja travado em só leitura.
    fn check_direct_reach(&self, project: Uuid, delegates_to: Option<&[Uuid]>) -> Result<()> {
        if self.limits().max_depth < 1 {
            return Err(invalid("os limites não permitem subtarefas. Aumente os níveis em Configurações → Sistema"));
        }
        if delegates_to.is_some_and(<[Uuid]>::is_empty) {
            return Err(invalid("este agent não delega a ninguém: escolha outro para orquestrar"));
        }
        if self.terminal_ceiling_chosen(project)? == Some(Autonomy::ReadOnly) {
            return Err(invalid("o teto de autonomia do projeto é só leitura, e o plano não teria como executar"));
        }
        Ok(())
    }

    /// A autonomia deste turno, se a tarefa é uma orquestração direta.
    pub(super) fn direct_turn_autonomy(&self, task: &Task) -> Option<Autonomy> {
        direct::is_direct(task).then(|| if self.awaiting_plan(task) { Autonomy::ReadOnly } else { Autonomy::Full })
    }

    fn direct_conversation(&self, id: Uuid) -> Result<Task> {
        let task = self.get_task(id)?;
        if !direct::is_direct(&task) {
            return Err(invalid("esta tarefa não é uma orquestração direta"));
        }
        Ok(task)
    }

    /// Uma ferramenta da orquestração direta, chamada pela conversa `task`. Devolve o texto que vai para a CLI.
    pub async fn direct_call(&self, task: Uuid, tool: &str, arguments: &Value) -> Result<String> {
        let (mgr, tool, arguments) = (self.clone(), tool.to_owned(), arguments.clone());
        super::blocking_op(move || {
            mgr.direct_conversation(task)?;
            match tool.as_str() {
                direct::PROPOSE => mgr.propose_plan(task, &arguments),
                "plan_proposal" => mgr.plan_proposals(task),
                "plan_revise" => mgr.revise_proposal(task, &arguments),
                other => Err(invalid(format!("ferramenta desconhecida: {other}"))),
            }
        })
        .await
    }

    /// Registra a proposta, que fica esperando o usuário.
    fn propose_plan(&self, task: Uuid, arguments: &Value) -> Result<String> {
        let _claim = self.inner.claims.lock(task);
        let conversation = self.direct_conversation(task)?;
        if !self.awaiting_plan(&conversation) {
            return Err(invalid("esta conversa já tem um plano aprovado: coordene-o. Outro objetivo é outra orquestração"));
        }
        let now = Utc::now();
        if self.inner.store.assistant_actions(task)?.iter().any(|a| a.state == ActionState::Pending && !a.overdue(now) && is_new_plan(a)) {
            return Err(invalid("já há um plano esperando a aprovação: para mudar itens dele, use plan_revise"));
        }
        let prepared = self.prepare_direct_plan(&conversation, arguments)?;
        let action = AssistantAction {
            id: Uuid::new_v4(),
            task_id: task,
            tool: direct::PROPOSE.into(),
            summary: assistant::summarize(direct::PROPOSE, &prepared),
            arguments: prepared,
            state: ActionState::Pending,
            guarded: true,
            reason: Some("nada executa antes da sua aprovação".into()),
            result: None,
            decided_by: None,
            created_at: now,
            decided_at: None,
            expires_at: None,
        };
        self.inner.store.add_assistant_action(&action)?;
        self.assistant_notify(task);
        Ok("pendente: a proposta espera a aprovação do usuário nesta conversa. Diga em poucas linhas o que propôs e encerre o turno; \
            não repita a chamada."
            .into())
    }

    /// A proposta como o cartão a mostra e a aprovação a confere.
    fn prepare_direct_plan(&self, conversation: &Task, arguments: &Value) -> Result<Value> {
        let project = self.project_for(&conversation.spec.cwd)?.ok_or_else(|| invalid("o projeto desta conversa saiu do cadastro"))?;
        let notes = text(arguments, "notes").unwrap_or_default();
        if notes.chars().count() > MAX_PROMPT_CHARS {
            return Err(invalid(format!("`notes` passa de {MAX_PROMPT_CHARS} caracteres")));
        }
        self.check_direct_reach(project.id, conversation.spec.delegates_to.as_deref())?;
        let plan = self.draft_plan(project.id, required(arguments, "plan")?)?;
        let (refs, referenced) = self.plan_references(project.id, &plan)?;
        let preset = match conversation.spec.preset_id {
            Some(id) => self.presets()?.into_iter().find(|p| p.id == id),
            None => None,
        };
        let profile = self.chosen_profile(conversation)?;
        Ok(json!({
            "project": project.id, "project_name": project.name, "cwd": project.path,
            "work_id": plan[0].id, "work_title": plan[0].fields.title,
            "plan": plan, "new_plan": true, "refs": refs, "referenced": referenced,
            "max_active": self.plan_limits(profile.as_ref()).max_active,
            "supervision": self.supervision_preview(profile.as_ref())?,
            "prompt": notes,
            "agent": conversation.spec.agent.as_str(),
            "agent_label": preset.map_or_else(|| conversation.spec.agent.label().to_owned(), |p| p.name),
            // Com o que ela passa a rodar depois do clique, não com o de agora.
            "autonomy": Autonomy::Full,
            "isolated": conversation.worktree.is_some(),
        }))
    }

    /// O usuário aprovou: grava o plano e põe a conversa para coordená-lo. Não cria tarefa.
    pub(super) fn approve_direct(&self, task: Uuid, arguments: &Value) -> Result<String> {
        let _claim = self.inner.claims.lock(task);
        let conversation = self.direct_conversation(task)?;
        if conversation.closed_at.is_some() {
            return Err(invalid("a conversa foi encerrada"));
        }
        if conversation.worktree.as_ref().is_some_and(|w| w.state != WorktreeState::Active) {
            return Err(invalid("a worktree desta conversa já foi encerrada: abra outra orquestração"));
        }
        let project = self.project_for(&conversation.spec.cwd)?.ok_or_else(|| invalid("o projeto desta conversa saiu do cadastro"))?;
        if arguments["project"] != json!(project.id) {
            return Err(invalid("a proposta é de outro projeto"));
        }
        if project.paused {
            return Err(invalid("o projeto está pausado"));
        }
        self.check_direct_reach(project.id, conversation.spec.delegates_to.as_deref())?;
        let profile = self.chosen_profile(&conversation)?;
        self.check_plan_preview(arguments, &project, profile.as_ref())?;
        let plan: Vec<WorkItem> = serde_json::from_value(arguments["plan"].clone()).map_err(|_| invalid("plano inválido"))?;
        let refs: Vec<(Uuid, i64)> = serde_json::from_value(arguments["refs"].clone()).map_err(|_| invalid("referências inválidas"))?;
        let work = self.approve_plan_for(project.id, &plan, &refs, task, profile.as_ref())?;
        Ok(compact(&json!({ "id": task, "work_id": work, "project": project.name, "coordinates": "esta conversa" })))
    }

    /// O perfil escolhido no envio; o que foi apagado desde então deixa o plano sem nenhum.
    fn chosen_profile(&self, conversation: &Task) -> Result<Option<crate::orchestration_profiles::OrchestrationProfile>> {
        conversation.meta.get(direct::META_PROFILE).map_or(Ok(None), |id| self.orchestration_profile(id))
    }

    /// Abre a coordenação na conversa, já com o plano gravado: a mensagem sai agora ou, com um turno aberto, no fim dele.
    pub(super) fn start_direct(&self, action: &AssistantAction) {
        let send = || -> Result<()> {
            let id = |field: &str| action.arguments[field].as_str().and_then(|id| id.parse::<Uuid>().ok()).ok_or_else(|| invalid("pedido sem item"));
            let prompt = self.work_prompt(id("project")?, id("work_id")?, Default::default())?;
            let message = direct::approved_message(&action.arguments, &prompt);
            let options = MessageOptions::by_system(&message);
            self.queue_message_opts(action.task_id, message, options)?;
            Ok(())
        };
        if let Err(e) = send() {
            // O plano está aprovado e a conversa segue aberta: qualquer mensagem do usuário a põe para coordenar.
            tracing::warn!(task = %action.task_id, "o plano foi aprovado, mas a conversa não recebeu o aviso: {e}");
        }
    }
}
