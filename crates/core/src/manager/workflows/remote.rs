//! Os passos que rodam em outra máquina (ADR 0130), do lado do motor. **O core não conhece a rede**: a ligação com cada máquina pergunta o que
//! há para fazer ([`Manager::code_next`]) e conta como foi ([`Manager::code_done`]), como na fila das tarefas remotas.
//!
//! - **A linha do passo diz tudo** ([`StepRemote`]): a fase, o commit de partida, o último que voltou e a mensagem que espera resposta. Cada fase
//!   é gravada junto com o efeito dela, na mesma transação do banco, e os ids (da tarefa, de cada mensagem, de cada cancelamento) saem do
//!   `client_ref` da linha. Repetir qualquer parte depois de uma queda não pede nada duas vezes.
//! - **A guardadora** ([`META_HOLDER`]) é uma tarefa daqui que nasce parada, em `review` e sem sessão: só é a dona da worktree que recebe o trabalho.
//!   Nunca passa por `submit`, então não gasta vaga nem avisa que acabou, e mensagem ou reenvio a ela são recusados. Se nada chegou a ela e o
//!   passo falhou ou foi cancelado, ela some.
//! - **O estado é lido, não contado** ([`Manager::remote_step_locked`]): olha a cópia da tarefa e decide o que o passo faz agora. Chamar duas vezes dá
//!   no mesmo. Quem chama são os ganchos da fila (`manager/remote_tasks.rs`), a subida do daemon e a varredura, que cobre um aviso perdido.
//! - **Só vale a resposta de um turno novo** (`StepRemote::turns`): depois de uma mensagem do motor, a resposta anterior continua na cópia até a
//!   máquina andar.
//! - **Acabada, a tarefa segue o caminho de uma local** ([`Manager::task_settled_locked`]): formato, correção, revisão, `retry` e saída.
//! - **Um passo revisado não acaba com trabalho velho** ([`Manager::follow_talk_locked`]): se a pessoa pediu mais alguma coisa na conversa de lá, o
//!   turno novo é buscado e conferido antes de a aprovação, da revisão ou da pessoa, valer.
//! - **Cancelar** pede o cancelamento à máquina uma vez e acaba o passo na hora. Até ela confirmar, a linha fica `stopping`, e o erro da execução
//!   diz quais faltam.
//! - Os métodos daqui falam com o banco da fila direto: os do `Manager` chamam o gancho, que pediria de novo a trava da execução.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::folders::{self, Folder, title_of};
use super::*;
use crate::git;
use crate::machines::Machine;
use crate::manager::tasks::client_ref_key;
use crate::model::{FailureKind, TaskWorktree, WaitReason, WorktreeState};
use crate::remote::{CatalogPreset, RemoteAction, RemoteDelivery, RemotePermission, RemoteSpec, RemoteTask, SharedProject};
use crate::store::{RemoteActed, RemoteSource};
use crate::workflows::run::{StepRemote, StepRemotePhase};
use crate::workflows::{AgentStep, ReviewPhase, Step};

/// De que tentativa de que passo é uma troca de código: o fim de uma que já passou é ignorado.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CodeKey {
    pub run: Uuid,
    /// O passo ou o item do laço (`passo[i]`).
    pub step: String,
    pub round: u32,
    pub attempt: u32,
}

/// Uma troca de código com uma máquina. `project` é a pasta do projeto daqui, onde os objetos são lidos e gravados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeJob {
    /// Levar `tip` ao projeto da máquina.
    Send { key: CodeKey, project: PathBuf, remote_project: Uuid, tip: String },
    /// Trazer o trabalho da tarefa `task` (o id da máquina), que partiu de `base`.
    Receive { key: CodeKey, project: PathBuf, task: Uuid, base: String },
}

impl CodeJob {
    pub fn key(&self) -> &CodeKey {
        match self {
            Self::Send { key, .. } | Self::Receive { key, .. } => key,
        }
    }
}

/// Como uma [`CodeJob`] acabou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeOutcome {
    /// O commit pedido existe no projeto da máquina.
    Sent,
    /// Os commits até `tip` existem no projeto daqui.
    Received { tip: String },
    /// Não deu agora, e será repetida.
    Later(String),
    /// Não adianta repetir.
    Refused(String),
}

/// Quem ouve que o motor mexeu em tarefas remotas: o daemon avisa as telas e acorda a fila da máquina. Chamado com a trava da execução na mão:
/// não pode chamar o motor de volta.
pub type RemoteNews = Arc<dyn Fn(&[Uuid]) + Send + Sync>;

/// Chave de `meta` da tarefa que só guarda o trabalho de um passo feito em outra máquina.
pub(super) const META_HOLDER: &str = "workflow-run.remote";
/// O que separa o erro da execução da lista de passos sem confirmação.
const UNCONFIRMED: &str = "; falta a outra máquina confirmar o cancelamento de ";
const NOT_STOPPED: &str = "a máquina ainda não confirmou o cancelamento";
const NOT_KNOWN: &str = "a máquina ainda não reconheceu esta tarefa de novo";
const NOT_SHARED: &str = "o projeto não está liberado na máquina agora";

/// Onde e com quem um passo roda na outra máquina, conferido no último catálogo dela.
struct Target {
    machine: Machine,
    project: SharedProject,
    /// A CLI pedida; vazia, a do preset.
    agent: Option<crate::model::AgentKind>,
    preset: Option<CatalogPreset>,
    model: Option<String>,
    effort: Option<String>,
}

/// O que a cópia da tarefa remota diz que o passo faz agora.
enum Now {
    Nothing,
    /// Espera, com o motivo se houver. `working`: o agent trabalha, e o `timeout` do passo corre.
    Wait { why: Option<String>, working: bool },
    /// Espera a pessoa.
    Person(Option<String>),
    /// O turno acabou bem, e o código vem buscar-se.
    Fetch(u32),
    Settle(Box<Task>),
    /// Uma queda no meio do fim do passo, e a tarefa andou desde então: lê de novo.
    Reread,
    /// A máquina reiniciou no meio do turno.
    Resume,
    TimedOut(Box<Task>),
    /// A mensagem do motor não chegou à tarefa.
    NotSent(String),
    Fail(Outcome),
}

/// Há algo para a máquina receber que abre um turno.
pub(super) fn talk_pending(copy: &RemoteTask) -> bool {
    copy.pending.iter().any(|p| p.error.is_none() && matches!(p.action, RemoteAction::Message { .. } | RemoteAction::Answer { .. }))
}

/// O agent de lá trabalha, ou vai trabalhar, no que lhe pediram.
pub(super) fn talks(copy: &RemoteTask) -> bool {
    talk_pending(copy) || copy.task.as_ref().is_some_and(|task| !task.status.is_settled() || !task.queue.is_empty())
}

/// O id que sai sempre igual do mesmo texto.
fn derived(text: &str) -> Uuid {
    run_id_of(text)
}

/// O id daqui da tarefa remota de uma linha, na rodada e na tentativa dela.
fn remote_id(row: &WorkflowStepRun) -> Uuid {
    derived(&row_client_ref(row.run, row))
}

fn holder_ref(row: &WorkflowStepRun) -> String {
    format!("{}:code", row_client_ref(row.run, row))
}

fn find_machine(machines: Vec<Machine>, text: &str) -> std::result::Result<Machine, String> {
    let wanted = text.to_lowercase();
    let pick = |matches: &dyn Fn(&Machine) -> bool| machines.iter().filter(|m| matches(m)).cloned().collect::<Vec<_>>();
    let by_id = pick(&|m| m.id.to_string() == wanted);
    let by_name = pick(&|m| m.name.to_lowercase() == wanted);
    // Menos do que isso casaria por acaso com um nome escrito errado.
    let by_start = pick(&|m| wanted.len() >= 4 && m.id.to_string().starts_with(&wanted));
    let found = [by_id, by_name, by_start].into_iter().find(|found| !found.is_empty()).unwrap_or_default();
    match <[Machine; 1]>::try_from(found) {
        Ok([machine]) => Ok(machine),
        Err(none) if none.is_empty() => Err(format!("nenhuma máquina deste central se chama `{text}`")),
        Err(many) => Err(format!("`{text}` serve para {} máquinas; use o id de uma: {}", many.len(), many.iter().map(|m| m.id.to_string()).collect::<Vec<_>>().join(", "))),
    }
}

fn find_project(projects: &[SharedProject], text: &str, machine: &str) -> std::result::Result<SharedProject, String> {
    let found: Vec<&SharedProject> = projects.iter().filter(|p| p.name == text || p.id.to_string() == text.to_lowercase()).collect();
    match found[..] {
        [project] => Ok(project.clone()),
        [] => {
            let names: Vec<&str> = projects.iter().map(|p| p.name.as_str()).collect();
            let known = if names.is_empty() { "nenhum".to_owned() } else { names.join(", ") };
            Err(format!("a máquina `{machine}` não libera o projeto `{text}` (libera: {known}); diga o de lá em `machine_project`"))
        }
        _ => Err(format!("a máquina `{machine}` libera mais de um projeto `{text}`; use o id em `machine_project`")),
    }
}

/// O começo do trabalho, para quem roda em outra máquina: lá não há a ferramenta `changes` do workflow.
fn remote_note(steps: &[String], redo: bool) -> String {
    if steps.is_empty() && !redo {
        return String::new();
    }
    let mut note = "\n\nVocê está numa cópia isolada do projeto (uma git worktree) cujos commits já têm o trabalho".to_owned();
    if !steps.is_empty() {
        note.push_str(&format!(" destes passos anteriores: {}", steps.join(", ")));
    }
    if redo {
        note.push_str(if steps.is_empty() { " da versão anterior deste passo" } else { ", além do da versão anterior deste passo" });
    }
    note.push_str(". Parta dele; o `git log` mostra o que cada um fez.");
    note
}

/// O aviso de que o caminho citado é o do projeto em outro computador.
fn remote_path_note(project: &str, prompt: &str) -> String {
    if folders::path_note(project, prompt).is_empty() {
        return String::new();
    }
    format!("\n\nO pedido cita `{project}`, a pasta do projeto em outro computador. Onde ele usa aquele caminho, use o mesmo arquivo na pasta em que você começou.")
}

impl Manager {
    /// Liga quem avisa as telas e acorda a fila quando o motor mexe em tarefas remotas (o daemon). O motor guarda a porta: ela não pode
    /// segurar um `Manager`.
    pub fn set_remote_news(&self, news: RemoteNews) {
        *self.inner.workflows.news.write().unwrap() = Some(news);
    }

    fn remote_news(&self, ids: &[Uuid]) {
        let news = self.inner.workflows.news.read().unwrap().clone();
        if let Some(news) = news {
            news(ids);
        }
    }

    // --------------------------------------------------------------- antes de começar

    /// Os passos em outra máquina têm onde rodar, pelo que cada uma contou por último: ela existe, o projeto está liberado com o que o passo
    /// pede, e a CLI, o preset e o modelo são de lá. Estar fora do ar não impede. `reused`: o passo não vai rodar.
    pub(super) fn check_machines(&self, w: &Workflow, project: &Project, inputs: &BTreeMap<String, String>, reused: impl Fn(&str) -> bool) -> Result<()> {
        let mut ctx = Context::new(String::new(), &project.path);
        ctx.inputs = inputs.clone().into_iter().collect();
        for step in &w.steps {
            let Some(agent) = step.agent().filter(|agent| agent.machine().is_some() && !reused(&step.id)) else { continue };
            // O nível que sai de outro passo ou do item só se sabe na hora; aí ele é conferido de novo.
            let level = agent.level.as_ref().and_then(|level| workflows::Template::parse(level).ok()?.render_raw(&ctx).ok()?.parse().ok());
            self.step_target(agent, project, level).map_err(|e| invalid(format!("o passo `{}` não tem onde rodar: {e}", step.id)))?;
        }
        Ok(())
    }

    fn step_target(&self, agent: &AgentStep, project: &Project, level: Option<ModelLevel>) -> std::result::Result<Target, String> {
        let text = agent.machine().unwrap_or_default();
        git::check_worktree(Path::new(&project.path)).map_err(|e| format!("o código vai por commits, e o projeto daqui não serve: {e}"))?;
        let machine = find_machine(self.machines().map_err(|e| e.to_string())?, text)?;
        let name = machine.name.clone();
        let catalog = self.machine_catalog(machine.id).map_err(|e| e.to_string())?;
        let catalog = catalog.ok_or_else(|| format!("a máquina `{name}` ainda não contou o que libera; espere ela ligar uma vez"))?.catalog;
        let wanted = agent.machine_project.as_deref().map(str::trim).filter(|p| !p.is_empty()).unwrap_or(&project.name);
        let shared = find_project(&catalog.projects, wanted, &name)?;
        if !shared.git {
            return Err(format!("o projeto `{}` da máquina `{name}` não tem um repositório git com commits", shared.name));
        }
        let missing: Vec<&str> = [(RemotePermission::Talk, "`talk`"), (RemotePermission::Code, "`code`")]
            .into_iter()
            .filter(|(permission, _)| !shared.permissions.contains(permission))
            .map(|(_, name)| name)
            .collect();
        if !missing.is_empty() {
            return Err(format!("a máquina `{name}` precisa liberar {} no projeto `{}`", missing.join(" e "), shared.name));
        }
        if agent.writes_away() && !shared.full {
            return Err(format!("a máquina `{name}` só libera o projeto `{}` em só leitura, e o passo escreve", shared.name));
        }
        let preset = match agent.preset.as_deref() {
            Some(wanted) => {
                let found = catalog.presets.iter().find(|p| p.name == wanted || p.id.to_string() == wanted);
                Some(found.cloned().ok_or_else(|| format!("a máquina `{name}` não tem o preset `{wanted}`"))?)
            }
            None => None,
        };
        let (kind, model, effort) = match level {
            Some(level) => {
                let target = self.model_levels().map_err(|e| e.to_string())?.resolve(level, None, None, agent.effort.clone())?;
                (Some(target.agent), target.model, target.effort)
            }
            None => (agent.agent, agent.model.clone(), agent.effort.clone()),
        };
        let clean = |text: Option<String>| text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
        let (model, effort) = (clean(model), clean(effort));
        if let Some(wanted) = kind.or(preset.as_ref().map(|p| p.agent)) {
            let Some(there) = catalog.agents.iter().find(|a| a.kind == wanted) else {
                return Err(format!("a máquina `{name}` não tem o {}", wanted.label()));
            };
            if let Some(model) = model.as_ref().filter(|model| !there.models.is_empty() && there.models.iter().all(|m| m.id != **model)) {
                return Err(format!("o {} da máquina `{name}` não tem o modelo `{model}`", wanted.label()));
            }
        }
        Ok(Target { machine, project: shared, agent: kind, preset, model, effort })
    }

    // ----------------------------------------------------------------------- o começo

    /// Começa um passo em outra máquina: a worktree que vai receber o trabalho, o commit de partida e o pedido pronto. Nada sai daqui: quem
    /// leva é a ligação, pela fase gravada.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_remote_locked(
        &self,
        active: &Active,
        run: &WorkflowRun,
        step: &Step,
        mut row: WorkflowStepRun,
        ctx: Context,
        rows: &HashMap<String, WorkflowStepRun>,
        folder: Folder,
    ) -> Result<Ready> {
        let agent = step.agent().expect("só um passo de agent abre tarefa");
        let i = active.workflow.step_index(&step.id).expect("o passo é do workflow");
        // O que chegaria a ele foi pulado ou falhou: nem assim ele escreve na pasta do projeto.
        let folder = if folder == Folder::Project && agent.writes_away() { Folder::New { carry: Vec::new() } } else { folder };
        let asked = (|| -> std::result::Result<(String, Target), String> {
            let mut prompt = workflows::interpolate(&agent.prompt, &ctx).map_err(|e| format!("o prompt não pôde ser montado: {e}"))?;
            if let Some(feedback) = &row.feedback {
                prompt.push_str(&redo_note(feedback, row.previous.as_deref()));
            }
            let steps = if folder == Folder::Project { Vec::new() } else { folders::steps_with_work(active, rows, i) };
            prompt.push_str(&remote_note(&steps, row.round > 0 && matches!(folder, Folder::Open { .. })));
            prompt.push_str(&remote_path_note(&active.project.path, &prompt));
            if let Some(format) = answer_format(step, agent) {
                prompt.push_str("\n\n");
                prompt.push_str(&format);
            }
            let level = match &agent.level {
                Some(level) => {
                    let template = workflows::Template::parse(level).map_err(|e| e.message)?;
                    Some(template.render_raw(&ctx).map_err(|e| e.to_string())?.parse::<ModelLevel>()?)
                }
                None => None,
            };
            Ok((prompt, self.step_target(agent, &active.project, level)?))
        })();
        let (prompt, target) = match asked {
            Ok(asked) => asked,
            Err(e) => return self.done(active, run.id, row, Outcome::Failed(e)),
        };
        if !self.hold_folder(active, &mut row, &folder, true)? {
            return Ok(Ready::Busy);
        }
        row.worktrees.clear();
        let title = step_title(run, step, &row);
        let project = Path::new(&active.project.path);
        let mut notice = None;
        let base = (|| -> Result<String> {
            Ok(match &folder {
                Folder::Project => {
                    if git::dirty(project)? {
                        notice = Some("o projeto tem mudanças sem commit, que não foram para a outra máquina".to_owned());
                    }
                    git::head_of(project)?
                }
                Folder::Open { owner, carry, .. } => {
                    row.worktrees.push(*owner);
                    self.carry_into(carry, *owner)?;
                    let task = self.get_task(*owner)?;
                    let wt = task.worktree.as_ref().ok_or_else(|| invalid("a worktree do passo não existe mais"))?;
                    git::commit_work(wt, &title_of(&task))?;
                    git::head_of(Path::new(&wt.path))?
                }
                Folder::New { carry } => {
                    let kind = target.agent.or(target.preset.as_ref().map(|p| p.agent)).unwrap_or(crate::model::AgentKind::ClaudeCode);
                    let (holder, wt) = self.open_holder(active, run, &row, kind, agent.permission.autonomy(), &prompt, &title, carry)?;
                    row.worktrees.push(holder);
                    git::head_of(Path::new(&wt.path))?
                }
            })
        })();
        let base = match base {
            Ok(base) => base,
            Err(e) => return self.done(active, run.id, row, Outcome::Failed(e.to_string())),
        };
        let spec = RemoteSpec {
            project_id: target.project.id,
            prompt,
            title: Some(title),
            agent: target.agent,
            account: None,
            model: target.model,
            effort: target.effort,
            preset_id: target.preset.map(|p| p.id),
            autonomy: agent.permission.autonomy(),
            isolated: true,
            base_sha: Some(base.clone()),
        };
        row.remote = Some(StepRemote {
            machine: target.machine.id,
            machine_name: target.machine.name,
            project: target.project.id,
            project_name: target.project.name,
            phase: StepRemotePhase::Sending,
            base,
            notice,
            ..StepRemote::default()
        });
        if let Err(e) = crate::manager::remote_tasks::check_spec(&spec) {
            self.release_holder(&mut row);
            return self.done(active, run.id, row, Outcome::Failed(e.to_string()));
        }
        row.status = WorkflowStepStatus::Running;
        off_runtime(|| self.inner.store.begin_remote_step(remote_id(&row), &spec, &row))?;
        self.run_changed(run.id, None);
        self.arm_remote_sweep();
        tracing::info!(run = %run.id, step = %row.step, machine = %row.remote.as_ref().map(|r| r.machine).unwrap_or_default(), "passo começa em outra máquina");
        Ok(Ready::Done(Vec::new()))
    }

    /// A tarefa parada que é dona da worktree do passo, com o trabalho de `carry`. Repetir devolve a mesma.
    #[allow(clippy::too_many_arguments)]
    fn open_holder(
        &self,
        active: &Active,
        run: &WorkflowRun,
        row: &WorkflowStepRun,
        agent: crate::model::AgentKind,
        autonomy: Autonomy,
        prompt: &str,
        title: &str,
        carry: &[Uuid],
    ) -> Result<(Uuid, TaskWorktree)> {
        let client_ref = holder_ref(row);
        let _claim = self.inner.claims.lock(client_ref_key(&client_ref));
        let store = &self.inner.store;
        if let Some(task) = off_runtime(|| store.task_by_client_ref(&client_ref))? {
            let wt = task.worktree.ok_or_else(|| invalid("a worktree do passo não existe mais"))?;
            return Ok((task.id, wt));
        }
        let id = Uuid::new_v4();
        let spec = TaskSpec { isolated: true, ..plain_spec(agent, prompt.to_owned(), active.project.path.clone(), autonomy) };
        let (wt, _) = self.create_worktree(id, &spec)?;
        let meta = BTreeMap::from([
            (META_RUN.to_owned(), run.id.to_string()),
            (META_STEP.to_owned(), row.step.clone()),
            (META_NAME.to_owned(), run.label().to_owned()),
            (META_HOLDER.to_owned(), remote_id(row).to_string()),
        ]);
        let saved = self.carry_work(carry, &wt).and_then(|()| {
            let now = Utc::now();
            let task = Task {
                origin_dir: self.origin_dir(&spec.cwd)?,
                id,
                spec,
                // Nunca roda: nasce como uma que acabou e espera a pessoa mesclar.
                status: TaskStatus::Review,
                created_at: now,
                started_at: None,
                finished_at: Some(now),
                exit_code: None,
                session_id: None,
                cost_usd: None,
                cost_estimated: false,
                api_equivalent_usd: None,
                model_used: None,
                summary: None,
                retry_of: None,
                turns: 0,
                worktree: Some(wt.clone()),
                pull: None,
                parent_id: None,
                root_id: None,
                tokens: None,
                usage_by_model: Vec::new(),
                context: None,
                retry: None,
                meter: None,
                marks: Default::default(),
                agent_folder: None,
                limit_resume: None,
                suggestions: Vec::new(),
                wrap_up: None,
                interrupted: false,
                failure: None,
                asking: false,
                waiting: None,
                pinned: false,
                notes: String::new(),
                labels: Vec::new(),
                meta,
                client_ref: Some(client_ref),
                title: Some(title.to_owned()),
                queue: Vec::new(),
                questions: Vec::new(),
                panel_answers: Vec::new(),
                links: Vec::new(),
                closed_at: None,
                commented_at: None,
                dismissed_plan: None,
                asked_by_user: false,
                terminal: None,
            };
            off_runtime(|| store.save_task(&task))?;
            Ok(task)
        });
        match saved {
            Ok(task) => {
                self.publish(BusMessage::TaskUpdated(task));
                Ok((id, wt))
            }
            Err(e) => {
                if let Err(err) = git::remove_worktree(&wt) {
                    tracing::warn!(worktree = %wt.path, "falha ao remover a worktree do passo que não abriu: {err:#}");
                }
                Err(e)
            }
        }
    }

    /// Recusa conversar com a guardadora, ou reenviá-la.
    pub(in crate::manager) fn check_not_holder(&self, task: &Task) -> Result<()> {
        if !task.meta.contains_key(META_HOLDER) {
            return Ok(());
        }
        let row = (|| {
            let run = task.meta.get(META_RUN)?.parse().ok()?;
            self.rows(run).ok()?.remove(task.meta.get(META_STEP)?)
        })();
        let there = row.and_then(|row: WorkflowStepRun| row.remote).map_or_else(String::new, |remote| {
            let id = remote.task.map(|id| format!(", na tarefa remota {id}")).unwrap_or_default();
            format!(" `{}`{id}", remote.machine_name)
        });
        Err(invalid(format!("esta tarefa só guarda o trabalho de um passo de workflow que roda em outra máquina: converse com ele na máquina{there}")))
    }

    /// Nada voltou para a worktree da guardadora desta tentativa: as duas somem. A que tem qualquer coisa fica para a pessoa.
    fn release_holder(&self, row: &mut WorkflowStepRun) {
        let Some(remote) = row.remote.as_ref().filter(|r| r.tip.is_none()) else { return };
        if row.review.as_ref().is_some_and(|r| r.task.is_some()) {
            return;
        }
        let found = off_runtime(|| self.inner.store.task_by_client_ref(&holder_ref(row))).ok().flatten();
        let Some(task) = found.filter(|task| row.worktrees.contains(&task.id) && !self.engaged(task.id)) else { return };
        let Some(wt) = task.worktree.as_ref().filter(|wt| wt.state == WorktreeState::Active) else { return };
        if !git::still_at(wt, &remote.base).unwrap_or(false) {
            return;
        }
        let _claim = self.inner.claims.lock(task.id);
        let gone = git::remove_worktree(wt).map_err(anyhow::Error::from).and_then(|()| off_runtime(|| self.inner.store.delete_task(task.id)));
        match gone {
            Ok(_) => {
                row.worktrees.retain(|owner| *owner != task.id);
                self.publish(BusMessage::TaskDeleted(task.id));
            }
            Err(e) => tracing::warn!(task = %task.id, "a worktree vazia do passo não saiu: {e:#}"),
        }
    }

    // ------------------------------------------------------------------ a troca de código

    /// A máquina da ligação ainda é esta.
    fn code_source(&self, source: RemoteSource) -> Result<bool> {
        Ok(self.machine(source.machine)?.is_some_and(|m| m.entry == source.entry && m.generation == source.generation))
    }

    /// A próxima troca de código com a máquina `source`, fora as de `skip`. O barramento avisa que pode haver outra com
    /// [`crate::model::BusMessage::WorkflowRunChanged`].
    pub fn code_next(&self, source: RemoteSource, skip: &HashSet<CodeKey>) -> Result<Option<CodeJob>> {
        if !self.code_source(source)? {
            return Ok(None);
        }
        let store = &self.inner.store;
        for row in off_runtime(|| store.code_rows(source.machine))? {
            let key = CodeKey { run: row.run, step: row.step.clone(), round: row.round, attempt: row.attempt };
            let Some(remote) = row.remote.filter(|_| !skip.contains(&key)) else { continue };
            let Some(run) = off_runtime(|| store.workflow_run(row.run))? else { continue };
            let Ok(project) = self.project(run.project) else { continue };
            let project = PathBuf::from(project.path);
            if remote.phase == StepRemotePhase::Sending {
                return Ok(Some(CodeJob::Send { key, project, remote_project: remote.project, tip: remote.base }));
            }
            let Some(id) = remote.task else { continue };
            let Ok((from, task)) = off_runtime(|| store.remote_target(id))? else { continue };
            // Retida, a máquina recusaria: o passo espera o projeto voltar a ser liberado.
            if from != source || off_runtime(|| store.remote_task(id))?.is_none_or(|copy| copy.withheld) {
                continue;
            }
            return Ok(Some(CodeJob::Receive { key, project, task, base: remote.base }));
        }
        Ok(None)
    }

    /// O fim de uma troca. Grava, e o passo segue. O de uma tentativa, rodada, fase ou máquina que já passou é ignorado.
    pub fn code_done(&self, source: RemoteSource, key: &CodeKey, outcome: CodeOutcome) -> Result<()> {
        let live = {
            let _claim = self.inner.claims.lock(key.run);
            self.code_done_locked(source, key, outcome)?
        };
        self.cancel_step_tasks(&live);
        Ok(())
    }

    fn code_done_locked(&self, source: RemoteSource, key: &CodeKey, outcome: CodeOutcome) -> Result<Vec<Uuid>> {
        let Ok(detail) = self.workflow_run(key.run) else { return Ok(Vec::new()) };
        let fetches = |row: &WorkflowStepRun| {
            (row.round, row.attempt) == (key.round, key.attempt) && row.remote.as_ref().is_some_and(|r| r.machine == source.machine && r.later.as_ref().is_some_and(|l| l.tip.is_none()))
        };
        if let Some(row) = self.rows(key.run)?.remove(&key.step).filter(fetches) {
            if !self.code_source(source)? || !self.later_done_locked(row, outcome)? || detail.run.status.is_finished() {
                return Ok(Vec::new());
            }
            // Um passo pode estar esperando este trabalho.
            return match self.active(&detail.run) {
                Ok(active) => self.advance_locked(&active, key.run),
                Err(reason) => self.finish_run_locked(key.run, WorkflowRunStatus::Failed, &reason),
            };
        }
        if detail.run.status.is_finished() || !self.code_source(source)? {
            return Ok(Vec::new());
        }
        let Some(mut row) = self.rows(key.run)?.remove(&key.step) else { return Ok(Vec::new()) };
        if row.status != WorkflowStepStatus::Running || (row.round, row.attempt) != (key.round, key.attempt) {
            return Ok(Vec::new());
        }
        let Some(remote) = row.remote.clone().filter(|r| r.machine == source.machine) else { return Ok(Vec::new()) };
        let active = match self.active(&detail.run) {
            Ok(active) => active,
            Err(reason) => return self.finish_run_locked(key.run, WorkflowRunStatus::Failed, &reason),
        };
        let name = &remote.machine_name;
        match (remote.phase, outcome) {
            (StepRemotePhase::Sending | StepRemotePhase::Receiving, CodeOutcome::Later(why)) => {
                // A mesma espera não é novidade: gravá-la de novo acordaria a ligação à toa.
                if remote.waiting.as_ref() != Some(&why) {
                    row.remote = Some(StepRemote { waiting: Some(why), ..remote });
                    self.save_step(&row)?;
                }
                Ok(Vec::new())
            }
            (StepRemotePhase::Sending, CodeOutcome::Refused(why)) => {
                let why = format!("o código não foi para a máquina `{name}`: {why}");
                self.remote_failed_locked(&active, key.run, row, Outcome::Failed(why), true)
            }
            (StepRemotePhase::Receiving, CodeOutcome::Refused(why)) => {
                let why = format!("o trabalho feito na máquina `{name}` não voltou: {why}");
                self.remote_failed_locked(&active, key.run, row, Outcome::Failed(why), true)
            }
            (StepRemotePhase::Sending, CodeOutcome::Sent) => {
                let id = remote_id(&row);
                let Some(spec) = off_runtime(|| self.inner.store.remote_step_spec(id))? else {
                    let why = Outcome::Failed("o pedido do passo se perdeu antes de sair".into());
                    return self.remote_failed_locked(&active, key.run, row, why, true);
                };
                row.remote = Some(StepRemote { phase: StepRemotePhase::Running, task: Some(id), waiting: None, ..remote });
                if let Err(refusal) = off_runtime(|| self.inner.store.submit_remote_step(id, &spec, &row, Utc::now()))? {
                    return self.remote_failed_locked(&active, key.run, row, Outcome::Failed(refusal.to_string()), true);
                }
                self.run_changed(key.run, None);
                self.remote_news(&[id]);
                Ok(Vec::new())
            }
            (StepRemotePhase::Receiving, CodeOutcome::Received { tip }) => {
                let mut remote = remote.clone();
                let landed = self.land(&row, &mut remote, &tip);
                row.remote = Some(remote.clone());
                if let Err(e) = landed {
                    let why = Outcome::Failed(format!("o trabalho feito na máquina `{name}` não entrou na worktree daqui: {e}"));
                    return self.remote_failed_locked(&active, key.run, row, why, true);
                }
                let copy = remote.task.map(|id| off_runtime(|| self.inner.store.remote_task(id))).transpose()?.flatten();
                let same = copy.and_then(|c| c.task).filter(|task| task.turns == remote.turns && task.status.is_settled());
                let turns = remote.turns;
                let remote = row.remote.insert(StepRemote { tip: Some(tip), waiting: None, ..remote });
                match same {
                    Some(task) => self.remote_settled_locked(&active, key.run, row, &task, true),
                    // Ela voltou a andar enquanto o código vinha: o passo lê o turno novo.
                    None => {
                        (remote.phase, remote.turns) = (StepRemotePhase::Running, turns.saturating_sub(1));
                        self.save_step(&row)?;
                        self.remote_step_locked(&active, key.run, row, true)
                    }
                }
            }
            _ => Ok(Vec::new()),
        }
    }

    /// Leva a worktree do passo até o que voltou.
    fn land(&self, row: &WorkflowStepRun, remote: &mut StepRemote, tip: &str) -> Result<()> {
        if !git::is_full_sha(tip) {
            return Err(invalid("a resposta não traz um commit"));
        }
        let owner = *row.worktrees.last().ok_or_else(|| invalid("o passo não tem uma worktree para receber"))?;
        let _claim = self.inner.claims.lock(owner);
        let task = self.get_task(owner)?;
        let wt = task.worktree.as_ref().filter(|wt| wt.state == WorktreeState::Active).ok_or_else(|| invalid("ela já foi encerrada"))?;
        self.set_review_aside(wt, remote)?;
        git::advance(wt, &remote.base, remote.tip.as_deref(), tip)?;
        self.holder_moved(owner, tip)
    }

    // -------------------------------------------------------------------- o andamento

    /// O que o passo faz agora, pela cópia da tarefa dele. Só lê.
    fn remote_now(&self, active: &Active, row: &WorkflowStepRun, remote: &StepRemote) -> Result<Now> {
        let store = &self.inner.store;
        let wait = |why: Option<String>| Now::Wait { why, working: false };
        if remote.phase != StepRemotePhase::Done && self.machine(remote.machine)?.is_none() {
            return Ok(Now::Fail(Outcome::Failed(format!("a máquina `{}` foi removida deste central", remote.machine_name))));
        }
        let Some(id) = remote.task else { return Ok(Now::Nothing) };
        let copy = off_runtime(|| store.remote_task(id))?;
        if remote.phase == StepRemotePhase::Done {
            let reviewing = row.review.as_ref().is_some_and(|r| r.phase == ReviewPhase::Reviewing && r.task.is_some());
            let task = copy.and_then(|copy| copy.task);
            // Uma queda entre guardar o fim do turno e o que ele decide (a correção, quem revisa, o fim do passo).
            if row.ask.is_none() && !reviewing {
                return Ok(match task {
                    Some(task) if task.turns == remote.turns && task.status.is_settled() => Now::Settle(Box::new(task)),
                    Some(_) => Now::Reread,
                    None => Now::Fail(Outcome::Because(WorkflowCause::TaskDeleted)),
                });
            }
            let Some(task) = task else { return Ok(Now::Nothing) };
            // A pessoa continuou a conversa com a pergunta aberta: ela decide com o trabalho de agora.
            let again = row.ask.is_some() && task.turns > remote.turns && task.status.succeeded() && !task.asking && task.queue.is_empty();
            return Ok(match again {
                true if self.brings_code(active, row) => Now::Fetch(task.turns),
                true => Now::Settle(Box::new(task)),
                false => Now::Nothing,
            });
        }
        let Some(copy) = copy else { return Ok(Now::Fail(Outcome::Because(WorkflowCause::TaskDeleted))) };
        match copy.delivery {
            RemoteDelivery::Waiting | RemoteDelivery::Sent => return Ok(wait(copy.error)),
            RemoteDelivery::Rejected => {
                let why = copy.error.unwrap_or_default();
                return Ok(Now::Fail(Outcome::Failed(format!("a máquina `{}` recusou o pedido: {why}", remote.machine_name))));
            }
            RemoteDelivery::Cancelled => return Ok(Now::Fail(Outcome::Cancelled(WorkflowCause::TaskCancelled { task: short_id(id) }))),
            RemoteDelivery::Unsure => return Ok(Now::Person(copy.error)),
            RemoteDelivery::Accepted => {}
        }
        if copy.detached {
            return Ok(wait(Some(NOT_KNOWN.into())));
        }
        if copy.withheld {
            return Ok(wait(Some(NOT_SHARED.into())));
        }
        if remote.phase == StepRemotePhase::Receiving {
            // Passou o que impedia: gravar a linha é o que acorda a ligação para buscar o trabalho. O motivo de uma troca que não deu fica.
            let passed = [NOT_KNOWN, NOT_SHARED].contains(&remote.waiting.as_deref().unwrap_or_default());
            return Ok(if passed { wait(None) } else { Now::Nothing });
        }
        if let Some(message) = remote.message {
            match copy.pending.iter().find(|p| p.id == message) {
                Some(pending) => match &pending.error {
                    Some(why) => return Ok(Now::NotSent(why.clone())),
                    None => return Ok(wait(None)),
                },
                None if off_runtime(|| store.remote_action_done(message))? == Some(true) => {}
                None => return Ok(Now::NotSent("a mensagem foi retirada da fila".into())),
            }
        }
        // A resposta de antes da mensagem continua na cópia até a máquina andar. Sem mensagem nenhuma a caminho, a que a linha esperava
        // ([`Manager::follow_talk_locked`]) foi dispensada ou recusada, e o que a máquina tem é o que já se leu.
        let resting = remote.message.is_none() && remote.turns > 0 && !talk_pending(&copy);
        let seen = |task: &Task| task.turns > remote.turns || (resting && task.turns == remote.turns && task.status.is_settled());
        let Some(task) = copy.task.filter(seen) else { return Ok(wait(None)) };
        let open_question = task.questions.iter().any(|q| q.is_open());
        if !task.status.is_settled() {
            if task.waiting == Some(WaitReason::Permission) || (open_question && task.status != TaskStatus::Running) {
                return Ok(Now::Person(None));
            }
            let limit = self.step_agent(active, row).and_then(|agent| agent.timeout_secs);
            // Só conta o tempo que a máquina confirmou: com a ligação caída, o turno pode já ter acabado lá.
            let late = |since: DateTime<Utc>| limit.is_some_and(|secs| copy.confirmed_at.is_some_and(|at| at > since + chrono::Duration::seconds(secs.min(MAX_TASK_TIMEOUT) as i64)));
            return Ok(match remote.since {
                Some(since) if late(since) => Now::TimedOut(Box::new(task)),
                _ => Now::Wait { why: None, working: task.status == TaskStatus::Running },
            });
        }
        if interrupted_by_restart(&task) {
            return Ok(Now::Resume);
        }
        if !task.status.succeeded() {
            return Ok(Now::Settle(Box::new(task)));
        }
        if !task.queue.is_empty() {
            return Ok(wait(Some("a tarefa ainda tem mensagens na fila da máquina".into())));
        }
        if task.asking || open_question {
            return Ok(Now::Person(None));
        }
        Ok(if self.brings_code(active, row) { Now::Fetch(task.turns) } else { Now::Settle(Box::new(task)) })
    }

    /// A conversa de lá andou depois do turno que o passo leu, ou ainda vai andar: o que está aqui já não é o trabalho de quem fez. O passo volta
    /// a esperar a máquina, traz o turno novo e o confere como o primeiro, sem gastar uma correção. `None`: nada mudou, e o passo pode acabar.
    ///
    /// Chame antes de concluir um passo revisado, ou de pedir uma correção a ele, com `row` como ela ficaria.
    pub(super) fn follow_talk_locked(&self, active: &Active, run: Uuid, row: &WorkflowStepRun) -> Result<Option<Vec<Uuid>>> {
        let Some(remote) = &row.remote else { return Ok(None) };
        if remote.phase == StepRemotePhase::Done {
            let Some(id) = remote.task.filter(|_| !remote.stopping) else { return Ok(None) };
            let Some(copy) = off_runtime(|| self.inner.store.remote_task(id))? else { return Ok(None) };
            // Da máquina removida nada mais vem.
            if self.machine(remote.machine)?.is_none() {
                return Ok(None);
            }
            let news = copy.task.as_ref().filter(|task| task.turns > remote.turns);
            // Com a pergunta aberta, o turno que já falhou está à vista de quem decide.
            let worth = news.is_some_and(|task| row.ask.is_none() || task.status.succeeded());
            if !worth && !talks(&copy) {
                return Ok(None);
            }
        }
        let mut row = row.clone();
        if row.ask.take().is_some() {
            // Se o turno novo falhar, a decisão volta à pessoa.
            row.review.get_or_insert_default().phase = ReviewPhase::Fixing;
        }
        if let Some(remote) = row.remote.as_mut().filter(|remote| remote.phase == StepRemotePhase::Done) {
            (remote.phase, remote.message, remote.waiting, remote.since) = (StepRemotePhase::Running, None, None, None);
        }
        self.save_step(&row)?;
        self.arm_remote_sweep();
        tracing::info!(run = %run, step = %row.step, "a conversa na outra máquina andou: o passo busca o trabalho novo antes de acabar");
        Ok(Some(self.remote_step_locked(active, run, row, false)?))
    }

    fn step_agent<'a>(&self, active: &'a Active, row: &WorkflowStepRun) -> Option<&'a AgentStep> {
        active.workflow.step(split_key(&row.step).0)?.agent()
    }

    /// O trabalho do passo volta em commits.
    fn brings_code(&self, active: &Active, row: &WorkflowStepRun) -> bool {
        self.step_agent(active, row).is_some_and(AgentStep::writes_away)
    }

    /// Olha a tarefa remota de um passo aberto e faz o que couber, com a trava da execução na mão. Com `advance`, solta os próximos.
    pub(super) fn remote_step_locked(&self, active: &Active, run: Uuid, mut row: WorkflowStepRun, advance: bool) -> Result<Vec<Uuid>> {
        let Some(remote) = row.remote.clone().filter(|_| row.status == WorkflowStepStatus::Running) else { return Ok(Vec::new()) };
        match self.remote_now(active, &row, &remote)? {
            Now::Nothing => Ok(Vec::new()),
            Now::Wait { why, working } => {
                let since = if working { Some(remote.since.unwrap_or_else(Utc::now)) } else { None };
                self.remote_waits(active, run, row, StepRemote { waiting: why, since, ..remote }, false)
            }
            Now::Person(why) => self.remote_waits(active, run, row, StepRemote { waiting: why, since: None, ..remote }, true),
            Now::Fetch(turns) => {
                let remote = StepRemote { phase: StepRemotePhase::Receiving, turns, message: None, waiting: None, since: None, ..remote };
                self.remote_waits(active, run, row, remote, false)
            }
            Now::Reread => {
                row.remote = Some(StepRemote { phase: StepRemotePhase::Running, turns: remote.turns.saturating_sub(1), ..remote });
                self.save_step(&row)?;
                self.remote_step_locked(active, run, row, advance)
            }
            Now::Resume => {
                let turns = remote.turns;
                match self.say_remote(&mut row, super::super::RESUME_MESSAGE) {
                    Ok(()) => Ok(Vec::new()),
                    Err(e) => {
                        row.remote = Some(StepRemote { turns, ..remote });
                        let why = Outcome::Failed(format!("a máquina reiniciou no meio do passo, e ele não continuou: {e}"));
                        self.remote_failed_locked(active, run, row, why, advance)
                    }
                }
            }
            Now::Settle(task) => self.remote_settled_locked(active, run, row, &task, advance),
            Now::TimedOut(mut task) => {
                self.stop_remote(&mut row);
                task.status = TaskStatus::Failed;
                task.failure = Some(FailureKind::Timeout);
                task.summary = Some("passou do `timeout` do passo".into());
                self.remote_settled_locked(active, run, row, &task, advance)
            }
            Now::NotSent(why) => {
                row.remote = Some(StepRemote { message: None, ..remote });
                let fixing = row.review.as_ref().is_some_and(|r| r.phase == ReviewPhase::Fixing);
                let step = active.workflow.step(split_key(&row.step).0).filter(|_| fixing);
                let Some(step) = step else {
                    let before = row.error.take().unwrap_or_default();
                    let why = Outcome::Failed(format!("{before}; a mensagem não chegou à outra máquina: {why}"));
                    return self.remote_failed_locked(active, run, row, why, advance);
                };
                if let Some(remote) = &mut row.remote {
                    remote.phase = StepRemotePhase::Done;
                }
                let live = self.fix_not_sent_locked(active, run, step, row, why)?;
                self.after_remote(active, run, live, advance)
            }
            Now::Fail(outcome) => self.remote_failed_locked(active, run, row, outcome, advance),
        }
    }

    /// Grava por que o passo espera, e para ou religa o prazo da execução. Nada muda: nada é gravado.
    fn remote_waits(&self, active: &Active, run: Uuid, row: WorkflowStepRun, remote: StepRemote, person: bool) -> Result<Vec<Uuid>> {
        let question = person.then_some(remote.task).flatten();
        let now = WorkflowStepRun { question, remote: Some(remote), ..row.clone() };
        if now == row {
            return Ok(Vec::new());
        }
        if person {
            self.hold_deadline(run, &now)?;
            return Ok(Vec::new());
        }
        self.save_step(&now)?;
        let since = |row: &WorkflowStepRun| row.remote.as_ref().and_then(|r| r.since);
        if since(&now) != since(&row) {
            self.arm_step_timeout(active, &now);
        }
        if row.question.is_some() {
            self.question_answered(active, run)?;
        }
        Ok(Vec::new())
    }

    /// O turno acabou, e o código dele já está aqui: daqui em diante é como o fim de uma tarefa local.
    fn remote_settled_locked(&self, active: &Active, run: Uuid, mut row: WorkflowStepRun, task: &Task, advance: bool) -> Result<Vec<Uuid>> {
        if let Some(remote) = &mut row.remote {
            (remote.phase, remote.turns, remote.message, remote.since) = (StepRemotePhase::Done, task.turns, None, None);
            if !remote.stopping {
                remote.waiting = None;
            }
        }
        row.question = None;
        if !task.status.succeeded() && row.review.is_none() {
            self.release_holder(&mut row);
        }
        // A pergunta respondida religa o prazo mesmo que o passo acabe agora: a linha gravada ainda a tem.
        self.save_step(&row)?;
        self.task_settled_locked(active, run, row, task, advance)
    }

    /// O passo não tem como continuar na outra máquina.
    fn remote_failed_locked(&self, active: &Active, run: Uuid, mut row: WorkflowStepRun, outcome: Outcome, advance: bool) -> Result<Vec<Uuid>> {
        // A pessoa já decide sobre o trabalho que está aqui: o que não veio foi só o que ela pediu depois, na conversa.
        if let (Some(_), Some(why), Some(remote)) = (&row.ask, outcome.failure(), &mut row.remote) {
            (remote.phase, remote.message, remote.waiting) = (StepRemotePhase::Done, None, Some(why));
            self.save_step(&row)?;
            return Ok(Vec::new());
        }
        let step = active.workflow.step(split_key(&row.step).0);
        let fixing = row.review.as_ref().is_some_and(|r| r.phase == ReviewPhase::Fixing);
        let live = match (step, outcome.failure()) {
            (Some(step), Some(why)) if fixing => {
                row.question = None;
                if let Some(remote) = &mut row.remote {
                    (remote.phase, remote.message, remote.waiting) = (StepRemotePhase::Done, None, None);
                }
                self.save_step(&row)?;
                self.fix_failed_locked(active, run, step, row, &why)?
            }
            _ => {
                self.release_holder(&mut row);
                self.record_locked(active, run, row, outcome)?
            }
        };
        self.after_remote(active, run, live, advance)
    }

    fn after_remote(&self, active: &Active, run: Uuid, live: Vec<Uuid>, advance: bool) -> Result<Vec<Uuid>> {
        if self.workflow_run(run)?.run.status.is_finished() {
            return Ok(live);
        }
        self.question_answered(active, run)?;
        if !advance || !live.is_empty() {
            return Ok(live);
        }
        self.advance_locked(active, run)
    }

    /// Quem fez o trabalho do passo, como a revisão o lê: com o pedido que recebeu e a pasta daqui em que o trabalho está.
    pub(super) fn worker_of(&self, active: &Active, row: &WorkflowStepRun) -> Option<Task> {
        let Some(remote) = &row.remote else { return self.get_task(row.task?).ok() };
        let task = off_runtime(|| self.inner.store.remote_task(remote.task?).ok().flatten())?.task?;
        Some(self.seen_from_here(active, row, &task))
    }

    /// A cópia da tarefa remota com a pasta daqui no lugar da de lá.
    pub(super) fn seen_from_here(&self, active: &Active, row: &WorkflowStepRun, task: &Task) -> Task {
        let here = row.worktrees.last().and_then(|owner| self.get_task(*owner).ok()).map(|owner| owner.run_dir().to_owned());
        let mut task = task.clone();
        task.spec.cwd = here.unwrap_or_else(|| active.project.path.clone());
        task.worktree = None;
        task
    }

    /// Manda `text` a quem faz o passo, aqui ou na outra máquina. Na outra, a linha é gravada junto, à espera do turno seguinte.
    pub(super) fn tell_worker(&self, row: &mut WorkflowStepRun, text: String) -> Result<()> {
        if row.remote.is_some() {
            return self.say_remote(row, &text);
        }
        let worker = row.task.ok_or_else(|| invalid("o passo não tem mais a conversa de quem fez"))?;
        self.send_message(worker, text).map(drop)
    }

    fn say_remote(&self, row: &mut WorkflowStepRun, text: &str) -> Result<()> {
        crate::manager::remote_tasks::check_text(text, "a mensagem")?;
        let mut next = row.clone();
        let remote = next.remote.as_mut().ok_or_else(|| invalid("o passo não roda em outra máquina"))?;
        let id = remote.task.ok_or_else(|| invalid("a tarefa ainda não foi pedida à outra máquina"))?;
        let copy = off_runtime(|| self.inner.store.remote_task(id))?.ok_or_else(|| invalid("a tarefa da outra máquina foi apagada"))?;
        remote.messages += 1;
        // Os turnos que a cópia já tem são de antes deste pedido.
        remote.turns = remote.turns.max(copy.task.map_or(0, |task| task.turns));
        (remote.phase, remote.waiting, remote.since) = (StepRemotePhase::Running, None, None);
        let messages = remote.messages;
        let action = derived(&format!("{}:m{messages}", row_client_ref(row.run, row)));
        next.remote.as_mut().expect("conferido acima").message = Some(action);
        next.question = None;
        off_runtime(|| self.inner.store.remote_say(id, action, text, &next, Utc::now()))?.map_err(|refusal| ManagerError::Conflict(refusal.to_string()))?;
        *row = next;
        self.run_changed(row.run, None);
        self.remote_news(&[id]);
        Ok(())
    }

    // ------------------------------------------------------------------- o cancelamento

    /// Pede à máquina que pare a tarefa do passo, uma vez por turno, e diz na linha se ela já confirmou. Repetir só confere.
    fn stop_remote(&self, row: &mut WorkflowStepRun) {
        let client_ref = row_client_ref(row.run, row);
        let Some(remote) = &mut row.remote else { return };
        let store = &self.inner.store;
        (remote.stopping, remote.waiting) = (false, None);
        let Some(id) = remote.task else { return };
        if let Some(message) = remote.message.take() {
            // Se já saiu, o cancelamento vai depois dela.
            let _ = off_runtime(|| store.remote_dismiss(id, message));
        }
        let why = (|| -> Result<Option<String>> {
            let Some(copy) = off_runtime(|| store.remote_task(id))? else { return Ok(None) };
            let asked = copy.pending.iter().find(|p| p.action == RemoteAction::Cancel);
            match copy.delivery {
                RemoteDelivery::Rejected | RemoteDelivery::Cancelled => return Ok(None),
                RemoteDelivery::Unsure => return Ok(Some("o envio ficou sem resposta: decida na tarefa se ele vale".into())),
                RemoteDelivery::Accepted => {
                    let quiet = copy.pending.iter().all(|p| p.error.is_some());
                    if quiet && copy.task.as_ref().is_some_and(|task| task.status.is_settled()) {
                        return Ok(None);
                    }
                }
                RemoteDelivery::Waiting | RemoteDelivery::Sent => {}
            }
            if let Some(asked) = asked {
                return Ok(Some(asked.error.clone().unwrap_or_else(|| NOT_STOPPED.into())));
            }
            // Um cancelamento já feito não vale para o que foi pedido depois dele, pelo motor ou pela pessoa.
            let turns = copy.task.as_ref().map_or(0, |task| task.turns);
            let action = derived(&format!("{client_ref}:cancel:{}:{turns}", remote.messages));
            Ok(match off_runtime(|| store.remote_act(id, action, &RemoteAction::Cancel, Utc::now()))? {
                // O pedido nem tinha saído.
                Ok(RemoteActed::Done) if copy.delivery == RemoteDelivery::Waiting => {
                    self.remote_news(&[id]);
                    None
                }
                Ok(acted) => {
                    if acted == RemoteActed::Queued {
                        self.remote_news(&[id]);
                    }
                    Some(NOT_STOPPED.into())
                }
                Err(refusal) => Some(refusal.to_string()),
            })
        })();
        let why = why.unwrap_or_else(|e| Some(e.to_string()));
        remote.stopping = why.is_some();
        remote.waiting = why;
    }

    /// O passo em outra máquina para aqui e agora, com a execução ou com o laço dele. Devolve as tarefas daqui que ainda rodam (a de quem revisa).
    pub(super) fn cancel_remote_locked(&self, row: &WorkflowStepRun) -> Result<Vec<Uuid>> {
        let mut row = row.clone();
        let live = self.open_tasks(&row);
        self.stop_remote(&mut row);
        self.release_holder(&mut row);
        row.status = WorkflowStepStatus::Cancelled;
        row.finished_at = Some(Utc::now());
        (row.ask, row.question) = (None, None);
        self.save_step(&row)?;
        if row.remote.as_ref().is_some_and(|r| r.stopping) {
            self.arm_remote_sweep();
        }
        Ok(live)
    }

    /// Põe no erro da execução acabada os passos que a outra máquina ainda não confirmou, ou os tira. Devolve a execução, se mudou.
    pub(super) fn note_unconfirmed(&self, run: Uuid) -> Result<Option<WorkflowRun>> {
        let mut rows = off_runtime(|| self.inner.store.workflow_steps(run))?;
        rows.retain(|row| row.remote.as_ref().is_some_and(|remote| remote.stopping));
        let names: Vec<String> = rows.iter().map(|row| format!("`{}`", row.label.as_ref().unwrap_or(&row.step))).collect();
        let current = self.workflow_run(run)?.run;
        let before = current.error.clone().unwrap_or_default();
        let base = before.split(UNCONFIRMED).next().unwrap_or_default();
        let error = if names.is_empty() { base.to_owned() } else { format!("{base}{UNCONFIRMED}{}", names.join(", ")) };
        if error == before || !current.status.is_finished() {
            return Ok(None);
        }
        // Com a lista junto, só o texto diz tudo; sem ela, volta o motivo que a tela traduz.
        let cause = [WorkflowCause::CancelledByPerson, WorkflowCause::Deadline].into_iter().find(|cause| cause.text() == error);
        let updated = off_runtime(|| {
            self.inner.store.update_workflow_run(run, |r| {
                r.error = Some(error).filter(|error| !error.is_empty());
                r.cause = cause;
            })
        })?;
        Ok(updated.map(|(run, ())| run))
    }

    // ----------------------------------------------------------------------- os ganchos

    /// Algo mudou na cópia destas tarefas remotas, ou elas sumiram. Sem trava na mão.
    pub(in crate::manager) fn remote_changed(&self, ids: &[Uuid]) {
        let mut runs = Vec::new();
        for id in ids {
            // A execução que a pediu e a última que reaproveitou o passo.
            let found = off_runtime(|| {
                let asked = self.inner.store.step_of_remote(*id)?.map(|(run, _)| run);
                let last = if asked.is_some() { self.inner.store.rows_of_remote(*id)?.first().map(|row| row.run) } else { None };
                anyhow::Ok(asked.into_iter().chain(last))
            });
            match found {
                Ok(found) => found.for_each(|run| if !runs.contains(&run) { runs.push(run) }),
                Err(e) => tracing::warn!(task = %id, "não deu para achar o passo da tarefa remota: {e:#}"),
            }
        }
        for run in runs {
            self.check_remote_run(run);
        }
    }

    /// Olha os passos em outra máquina de todas as execuções que ainda esperam uma. Devolve quantas continuam esperando.
    pub fn sweep_remote_steps(&self) -> usize {
        let waiting = || {
            off_runtime(|| self.inner.store.runs_with_remote()).unwrap_or_else(|e| {
                tracing::warn!("não deu para ler os passos em outras máquinas: {e:#}");
                Vec::new()
            })
        };
        for run in waiting() {
            self.check_remote_run(run);
        }
        waiting().len()
    }

    /// De quanto em quanto tempo a varredura passa. Só os testes mudam.
    #[doc(hidden)]
    pub fn set_remote_sweep(&self, every: Duration) {
        *self.inner.workflows.sweep_every.lock().unwrap() = every;
    }

    pub(super) fn check_remote_run(&self, run: Uuid) {
        let live = {
            let _claim = self.inner.claims.lock(run);
            self.check_remote_locked(run).unwrap_or_else(|e| {
                tracing::warn!(run = %run, "não deu para olhar os passos em outra máquina: {e}");
                Vec::new()
            })
        };
        self.cancel_step_tasks(&live);
    }

    fn check_remote_locked(&self, run: Uuid) -> Result<Vec<Uuid>> {
        let mut live = Vec::new();
        let mut moved = false;
        let keys: Vec<String> = off_runtime(|| self.inner.store.workflow_steps(run))?.into_iter().filter(|r| r.remote.is_some()).map(|r| r.step).collect();
        for key in keys {
            let Some(row) = self.rows(run)?.remove(&key) else { continue };
            let current = self.workflow_run(run)?.run;
            if row.status == WorkflowStepStatus::Running {
                if current.status.is_finished() {
                    // Uma queda entre acabar a execução e parar o passo.
                    live.extend(self.cancel_remote_locked(&row)?);
                    continue;
                }
                match self.active(&current) {
                    Ok(active) => live.extend(self.remote_step_locked(&active, run, row, true)?),
                    Err(reason) => live.extend(self.finish_run_locked(run, WorkflowRunStatus::Failed, &reason)?),
                }
                continue;
            }
            if row.status == WorkflowStepStatus::Succeeded {
                moved |= self.check_later_locked(row)?;
                continue;
            }
            let stopping = row.remote.as_ref().is_some_and(|r| r.stopping);
            if stopping || self.runs_alone(&row)? {
                let mut now = row.clone();
                self.stop_remote(&mut now);
                if now != row {
                    self.save_step(&now)?;
                }
            }
        }
        let current = self.workflow_run(run)?.run;
        if moved && !current.status.is_finished() && let Ok(active) = self.active(&current) {
            live.extend(self.advance_locked(&active, run)?);
        }
        if let Some(finished) = self.note_unconfirmed(run)? {
            self.run_changed(finished.id, None);
        }
        Ok(live)
    }

    /// O passo já acabou mal, e a máquina mostra que o primeiro turno dele roda assim mesmo: o pedido dado por recusado ou perdido tinha
    /// chegado. Depois de um turno lido, a conversa que continua é da pessoa.
    fn runs_alone(&self, row: &WorkflowStepRun) -> Result<bool> {
        let bad = matches!(row.status, WorkflowStepStatus::Failed | WorkflowStepStatus::Cancelled);
        let Some(id) = row.remote.as_ref().filter(|r| bad && r.turns == 0).and_then(|r| r.task) else { return Ok(false) };
        let copy = off_runtime(|| self.inner.store.remote_task(id))?.filter(|copy| copy.delivery == RemoteDelivery::Accepted && !copy.detached);
        Ok(copy.and_then(|copy| copy.task).is_some_and(|task| task.turns <= 1 && !task.status.is_settled()))
    }

    /// No prazo do passo, pergunta à máquina se ele ainda roda. Só ela sabe ([`Manager::remote_now`]), e sem a pergunta a resposta viria na consulta de
    /// rotina, dezenas de segundos depois. Com ela fora do ar, vale a varredura.
    pub(super) fn arm_step_timeout(&self, active: &Active, row: &WorkflowStepRun) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        let Some((remote, id, since)) = row.remote.as_ref().and_then(|r| Some((r, r.task?, r.since?))) else { return };
        let Some(limit) = self.step_agent(active, row).and_then(|agent| agent.timeout_secs) else { return };
        let (run, machine) = (row.run, remote.machine);
        // Um pouco depois: a confirmação precisa passar do prazo.
        let at = since + chrono::Duration::seconds(limit.min(MAX_TASK_TIMEOUT) as i64) + chrono::Duration::milliseconds(50);
        let wait = (at - Utc::now()).to_std().unwrap_or_default();
        let mgr = std::sync::Arc::downgrade(&self.inner);
        handle.spawn(async move {
            tokio::time::sleep(wait).await;
            let Some(inner) = mgr.upgrade() else { return };
            let mgr = Manager { inner };
            mgr.inner.workflows.overdue.lock().unwrap().insert(run, machine);
            let _ = tokio::task::spawn_blocking(move || mgr.remote_news(&[id])).await;
        });
    }

    /// A máquina contou como estão as tarefas dela: os passos que esperavam isso no prazo são conferidos já. Sem trava na mão.
    pub(in crate::manager) fn check_overdue(&self, machine: Uuid) {
        let runs: Vec<Uuid> = self.inner.workflows.overdue.lock().unwrap().extract_if(|_, at| *at == machine).map(|(run, _)| run).collect();
        for run in runs {
            self.check_remote_run(run);
        }
    }

    /// O relógio da varredura: um só, enquanto houver passo em outra máquina. Fraco, como o do `retry`.
    pub(super) fn arm_remote_sweep(&self) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        if self.inner.workflows.sweeping.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let mgr = std::sync::Arc::downgrade(&self.inner);
        let every = *self.inner.workflows.sweep_every.lock().unwrap();
        handle.spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                let Some(inner) = mgr.upgrade() else { return };
                let mgr = Manager { inner };
                let done = tokio::task::spawn_blocking(move || {
                    if mgr.sweep_remote_steps() > 0 {
                        return false;
                    }
                    mgr.inner.workflows.sweeping.store(false, std::sync::atomic::Ordering::SeqCst);
                    // Um passo que começou no meio viu o relógio armado.
                    if off_runtime(|| mgr.inner.store.runs_with_remote()).is_ok_and(|runs| !runs.is_empty()) {
                        mgr.arm_remote_sweep();
                    }
                    true
                });
                if done.await.unwrap_or(true) {
                    return;
                }
            }
        });
    }

    /// A linha aberta que segue a tarefa remota `id`, com a trava da execução já na mão de quem chama.
    pub(in crate::manager) fn row_following(&self, run: Uuid, step: &str, id: Uuid) -> Result<Option<WorkflowStepRun>> {
        if self.workflow_run(run)?.run.status.is_finished() {
            return Ok(None);
        }
        let follows = |row: &WorkflowStepRun| row.status == WorkflowStepStatus::Running && row.remote.as_ref().is_some_and(|r| r.task == Some(id));
        Ok(self.rows(run)?.remove(step).filter(follows))
    }

    /// A pessoa escreveu na conversa remota de um passo com revisão: quem revisa precisa saber. Com a trava da execução na mão.
    pub(in crate::manager) fn remember_asked(&self, mut row: WorkflowStepRun, text: &str) -> Result<()> {
        let Ok(active) = self.active(&self.workflow_run(row.run)?.run) else { return Ok(()) };
        if self.step_agent(&active, &row).and_then(|agent| agent.review.as_ref()).is_some_and(workflows::ReviewSpec::has_agent) {
            row.review.get_or_insert_default().asked.push(text.trim().to_owned());
            self.save_step(&row)?;
        }
        Ok(())
    }

    /// O trabalho que voltou de outra máquina continua na worktree em que entrou: a retomada só reaproveita o que está aqui.
    pub(super) fn brought_remains(&self, row: &WorkflowStepRun) -> bool {
        let Some(tip) = row.remote.as_ref().and_then(|r| r.tip.as_deref()) else { return true };
        row.worktrees.iter().any(|owner| {
            let wt = off_runtime(|| self.inner.store.get_task(*owner)).ok().flatten().and_then(|task| task.worktree);
            wt.is_some_and(|wt| match wt.state {
                WorktreeState::Active => git::contains_commit(&wt.path, tip).unwrap_or(false),
                _ => git::has_commit(Path::new(&wt.repo), tip),
            })
        })
    }
}
