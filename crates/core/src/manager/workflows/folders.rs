//! A pasta em que a tarefa de um passo roda e o caminho do trabalho isolado entre os passos (as regras puras estão em
//! `crate::workflows::place`).
//!
//! - **A dona de uma worktree é a tarefa do passo que a abriu** (`Task::worktree`), e é nela que a pessoa revisa, mescla
//!   ou descarta tudo o que os passos fizeram ali. A linha de cada passo guarda as donas (`WorkflowStepRun::worktrees`);
//!   quem só continua numa worktree roda com o `cwd` dentro dela, como a subtarefa de um pai isolado, e recebe a
//!   ferramenta `changes` com o diff ([`META_WORKTREE`]).
//! - **Juntar é mesclar numa worktree nova** ([`git::carry`]): o que está solto em cada origem vira um commit, e a branch
//!   da nova recebe todos. Um conflito falha o passo dizendo os arquivos, com as origens de pé. O passo que falhou não
//!   entra na junção.
//! - **A pasta não some debaixo de um passo.** Mesclar, descartar e apagar são recusados enquanto um passo trabalha nela
//!   ([`Manager::check_no_step`]), e o passo que vai entrar numa worktree ocupada (a pessoa continuou a conversa da dona,
//!   ou está mesclando) espera. Por isso a linha grava a worktree antes de conferir se ela está livre. Mesclada entre dois
//!   passos, o seguinte abre outra a partir do projeto, que já tem o trabalho; descartada, ele falha. **Nunca cai na
//!   pasta do projeto no lugar de uma worktree.**
//! - **O pedido que cita a pasta do projeto pelo caminho inteiro** leva um aviso ([`path_note`]): sem ele, o agent grava por fora da
//!   worktree, no projeto da pessoa.
//! - **Refazer** um passo com worktree própria continua nela, com o que a versão anterior deixou. A tentativa nova do
//!   `retry` e a retomada de um passo que falhou começam uma limpa.
//! - **A execução que trabalha na worktree de uma conversa** (`WorkflowRun::base`, ADR 0125) a usa onde usaria a pasta do projeto
//!   ([`Manager::on_base`]). Ela não conta como trabalho isolado de um passo: o seguinte volta a ela, e ela nunca é encerrada no
//!   fim. A worktree nova de um passo nasce com o que está nela.
//! - **No fim sobra uma revisão por trabalho:** a execução que termina sem falhas encerra as worktrees cujo trabalho já
//!   está inteiro na de outro passo ([`Manager::close_absorbed`]) e anota qual ([`META_ABSORBED`]). Com um passo que falhou, nada
//!   é encerrado: a retomada usa todas. Com só um item de laço que falhou, encerra, e a retomada parte da que absorveu.

use std::collections::HashMap;
use std::time::Duration;

use uuid::Uuid;

use super::{Active, META_STEP, invalid, short_id};
use crate::git::{self, GitError};
use crate::manager::{Manager, ManagerError, Result};
use crate::model::{Task, TaskWorktree, WorktreeState};
use crate::store::off_runtime;
use crate::workflows::{Permission, Place, WorkflowStepRun, WorkflowStepStatus, place};

/// Chave de `meta` da tarefa que começa numa worktree que já tem o trabalho de outros passos: o id da tarefa dona ou
/// [`OWN_WORKTREE`]. É o que dá a ela a ferramenta `changes` ([`Manager::reviewed_task`]).
pub(in crate::manager) const META_WORKTREE: &str = "workflow-run.worktree";
pub(super) const OWN_WORKTREE: &str = "own";
/// Chave de `meta` da tarefa cuja worktree foi encerrada porque o trabalho dela já está inteiro na de outra: o id desta.
const META_ABSORBED: &str = "workflow-run.absorbed";
/// De quanto em quanto tempo o passo que espera uma worktree ocupada olha de novo, em segundos.
pub(super) const BUSY_WAIT_SECS: u64 = 2;

/// Onde a tarefa de um passo vai abrir.
#[derive(Debug, PartialEq)]
pub(super) enum Folder {
    /// A pasta do projeto.
    Project,
    /// Na worktree aberta da tarefa `owner`, que antes recebe o trabalho de `carry`.
    Open { owner: Uuid, dir: String, carry: Vec<Uuid> },
    /// Numa worktree nova, que nasce com o trabalho de `carry`.
    New { carry: Vec<Uuid> },
}

impl Folder {
    /// As donas das worktrees que o passo usa ao abrir.
    fn uses(&self) -> Vec<Uuid> {
        match self {
            Folder::Project => Vec::new(),
            Folder::Open { owner, carry, .. } => std::iter::once(*owner).chain(carry.iter().copied()).collect(),
            Folder::New { carry } => carry.clone(),
        }
    }
}

/// A worktree da conversa em que a execução trabalha.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::manager) struct Base {
    owner: Uuid,
    pub(in crate::manager) worktree: TaskWorktree,
}

impl Active {
    pub(super) fn worktree(&self) -> Option<&TaskWorktree> {
        self.base.as_ref().map(|base| &base.worktree)
    }

    /// A pasta em que a execução trabalha: a worktree da conversa ou a do projeto.
    pub(super) fn dir(&self) -> &str {
        self.base.as_ref().map_or(&self.project.path, |base| &base.worktree.dir)
    }

    fn is_base(&self, owner: &Uuid) -> bool {
        self.base.as_ref().is_some_and(|base| base.owner == *owner)
    }
}

/// As donas das worktrees em que o passo `j` deixou trabalho, sem a da conversa: para os passos, ela é a pasta do projeto.
fn left(active: &Active, rows: &HashMap<String, WorkflowStepRun>, j: usize) -> Vec<Uuid> {
    let row = rows.get(&active.workflow.steps[j].id);
    row.map(|row| row.worktrees.iter().filter(|owner| !active.is_base(owner)).copied().collect()).unwrap_or_default()
}

/// O trabalho isolado que chega a cada passo, pelo que os outros deixaram de fato nesta execução. Só um passo de agent é
/// dono de uma worktree: a linha de um comando também guarda a que ele usa, mas ele só passa por ela.
fn arrived(active: &Active, rows: &HashMap<String, WorkflowStepRun>) -> Vec<Vec<usize>> {
    let isolates = |j: usize, from: &[usize]| {
        active.workflow.steps[j].agent().is_some() && left(active, rows, j).iter().any(|owner| !from.iter().any(|k| left(active, rows, *k).contains(owner)))
    };
    place::incoming(active.workflow.steps.len(), &active.graph, isolates, |j| !left(active, rows, j).is_empty() && place::writes_beside(&active.workflow, j))
}

/// As donas das worktrees dos passos `from`, sem repetir; com `done`, só as de quem terminou bem.
fn owners(active: &Active, rows: &HashMap<String, WorkflowStepRun>, from: &[usize], done: bool) -> Vec<Uuid> {
    let mut out = Vec::new();
    for &j in from {
        let ok = rows.get(&active.workflow.steps[j].id).is_some_and(|row| row.status == WorkflowStepStatus::Succeeded);
        for owner in left(active, rows, j).iter().filter(|_| ok || !done) {
            if !out.contains(owner) {
                out.push(*owner);
            }
        }
    }
    out
}

/// O passo que uma tarefa executa, como a mensagem o chama.
fn step_of(task: &Task) -> String {
    task.meta.get(META_STEP).map_or_else(|| format!("da tarefa {}", short_id(task.id)), |step| format!("do passo `{step}`"))
}

/// O aviso a quem trabalha numa cópia isolada quando o pedido cita a pasta do projeto pelo caminho inteiro: seguido ao pé da letra, o
/// agent gravaria no projeto, por fora da worktree. Quem escreve o caminho costuma ser o passo que planejou, que roda no projeto.
pub(super) fn path_note(project: &str, prompt: &str) -> String {
    let project = project.trim_end_matches(['/', '\\']);
    // Dentro de um JSON, a barra invertida do Windows vem dobrada.
    if project.is_empty() || !(prompt.contains(project) || prompt.contains(&project.replace('\\', "\\\\"))) {
        return String::new();
    }
    format!(
        "\n\nO pedido cita `{project}`, a pasta original do projeto. Você está numa cópia isolada dela, a pasta em que começou: trabalhe só na \
         cópia. Onde o pedido usa aquele caminho, use o mesmo arquivo na sua pasta. Não entre na original nem grave nela."
    )
}

/// Os passos anteriores a `i` que terminaram bem e deixaram trabalho isolado, como o prompt os chama.
pub(super) fn steps_with_work(active: &Active, rows: &HashMap<String, WorkflowStepRun>, i: usize) -> Vec<String> {
    let worked = |(j, step): &(usize, &crate::workflows::Step)| {
        active.graph.depends_on(i, *j)
            && !left(active, rows, *j).is_empty()
            && rows.get(&step.id).is_some_and(|row| row.status == WorkflowStepStatus::Succeeded)
    };
    active.workflow.steps.iter().enumerate().filter(worked).map(|(_, step)| format!("`{}`", step.id)).collect()
}

/// O fim do prompt de quem começa numa worktree com o trabalho de outros passos (ou da versão anterior dele).
pub(super) fn folder_note(active: &Active, rows: &HashMap<String, WorkflowStepRun>, i: usize, folder: &Folder, redo: bool) -> String {
    if folder.uses().is_empty() {
        return String::new();
    }
    let steps = steps_with_work(active, rows, i);
    let mut note = "\n\nVocê está numa cópia isolada do projeto (uma git worktree) que já tem mudanças".to_owned();
    if !steps.is_empty() {
        note.push_str(&format!(" destes passos anteriores: {}", steps.join(", ")));
    }
    if redo && matches!(folder, Folder::Open { .. }) {
        note.push_str(if steps.is_empty() { " da versão anterior deste passo" } else { ", além das da versão anterior deste passo" });
    }
    note.push_str(
        ". Parta delas. Para vê-las, use a ferramenta `changes` do agent-vision: parte já pode estar em commits, e o \
         `git diff` sozinho não mostra tudo.",
    );
    note
}

impl Manager {
    /// Onde o passo `i` abre, com a linha `row` dele. `Err`: o trabalho de que ele parte não existe mais.
    pub(super) fn step_folder(
        &self,
        active: &Active,
        rows: &HashMap<String, WorkflowStepRun>,
        i: usize,
        row: &WorkflowStepRun,
    ) -> std::result::Result<Folder, String> {
        if active.places[i] == Place::Project {
            return Ok(Folder::Project);
        }
        let from = &arrived(active, rows)[i];
        let all = owners(active, rows, from, false);
        let carry = owners(active, rows, from, true);
        // A worktree que o próprio passo abriu na rodada anterior; se ela não existe mais, começa outra.
        if let Some(owner) = row.worktrees.iter().copied().find(|owner| !all.contains(owner) && !active.is_base(owner))
            && let Ok(Some(wt)) = self.worktree_left(owner)
            && wt.state == WorktreeState::Active
        {
            return Ok(Folder::Open { owner, dir: wt.dir, carry });
        }
        if active.places[i] == Place::Follow {
            if all.is_empty() {
                return Ok(Folder::Project);
            }
            if let [owner] = all[..] {
                // Mesclada, o projeto já tem o trabalho: segue numa worktree nova.
                let wt = self.worktree_left(owner)?.ok_or("o trabalho isolado de que este passo parte não existe mais")?;
                if wt.state == WorktreeState::Active {
                    return Ok(Folder::Open { owner, dir: wt.dir, carry: Vec::new() });
                }
            }
        }
        for owner in &carry {
            self.worktree_left(*owner)?;
        }
        Ok(Folder::New { carry })
    }

    /// A worktree da conversa `owner`, para a execução trabalhar nela. `Err`: ela foi encerrada.
    pub(in crate::manager) fn run_base(&self, owner: Option<Uuid>) -> std::result::Result<Option<Base>, String> {
        let Some(owner) = owner else { return Ok(None) };
        match self.worktree_left(owner)? {
            Some(wt) if wt.state == WorktreeState::Active => Ok(Some(Base { owner, worktree: wt })),
            _ => Err("a worktree da conversa que pediu a execução foi encerrada".into()),
        }
    }

    /// Troca a pasta do projeto pela worktree da conversa, numa execução que trabalha nela.
    pub(super) fn on_base(&self, active: &Active, folder: Folder) -> std::result::Result<Folder, String> {
        let owner = active.base.as_ref().map(|base| base.owner);
        // Ela pode ter sido mesclada entre dois passos: nunca cai na pasta do projeto no lugar dela.
        let Some(Base { owner, worktree }) = self.run_base(owner)? else { return Ok(folder) };
        Ok(match folder {
            Folder::Project => Folder::Open { owner, dir: worktree.dir, carry: Vec::new() },
            Folder::New { mut carry } => {
                if !carry.contains(&owner) {
                    carry.insert(0, owner);
                }
                Folder::New { carry }
            }
            open => open,
        })
    }

    /// A pasta com o trabalho de `from` junto. Só uma worktree nova recebe: numa pasta compartilhada ele já está lá.
    pub(super) fn with_work_of(&self, folder: Folder, from: &[Uuid]) -> std::result::Result<Folder, String> {
        let Folder::New { mut carry } = folder else { return Ok(folder) };
        for owner in from {
            self.worktree_left(*owner)?;
            if !carry.contains(owner) {
                carry.push(*owner);
            }
        }
        Ok(Folder::New { carry })
    }

    /// A worktree em que a tarefa `owner` deixou trabalho, aberta ou já mesclada. `Err`: foi descartada ou apagada.
    fn worktree_left(&self, owner: Uuid) -> std::result::Result<Option<TaskWorktree>, String> {
        let task = match off_runtime(|| self.inner.store.get_task(owner)) {
            Ok(Some(task)) => task,
            Ok(None) => return Err(format!("a tarefa {} foi apagada, e o trabalho isolado dela foi junto", short_id(owner))),
            Err(e) => return Err(e.to_string()),
        };
        match &task.worktree {
            Some(wt) if wt.state == WorktreeState::Discarded => {
                Err(format!("o trabalho isolado {} foi descartado, e este passo parte dele", step_of(&task)))
            }
            wt => Ok(wt.clone()),
        }
    }

    fn note_absorbed(&self, source: Uuid, into: Uuid) {
        tracing::info!(task = %source, into = %into, "worktree encerrada: o trabalho dela está na de outro passo");
        let noted = off_runtime(|| {
            self.inner.store.update_task(source, |task| {
                task.meta.insert(META_ABSORBED.to_owned(), into.to_string());
                true
            })
        });
        if let Err(e) = noted {
            tracing::warn!(task = %source, "não deu para anotar onde o trabalho ficou: {e:#}");
        }
    }

    /// A linha com as worktrees em que o trabalho dela está agora: a que outro passo absorveu no fim vira a dele.
    pub(super) fn with_live_work(&self, row: &WorkflowStepRun) -> WorkflowStepRun {
        let mut worktrees: Vec<Uuid> = Vec::new();
        for owner in &row.worktrees {
            let mut at = *owner;
            // Uma execução retomada mais de uma vez faz uma corrente; o limite só guarda contra um dado estragado.
            for _ in 0..64 {
                let task = off_runtime(|| self.inner.store.get_task(at)).ok().flatten();
                let Some(into) = task.and_then(|t| t.meta.get(META_ABSORBED)?.parse().ok()) else { break };
                at = into;
            }
            if !worktrees.contains(&at) {
                worktrees.push(at);
            }
        }
        WorkflowStepRun { worktrees, ..row.clone() }
    }

    /// Se o trabalho que o passo deixou ainda existe (a retomada só reaproveita o que dá para continuar).
    pub(super) fn work_remains(&self, row: &WorkflowStepRun) -> bool {
        row.worktrees.iter().all(|owner| matches!(self.worktree_left(*owner), Ok(Some(_)))) && self.brought_remains(row)
    }

    /// Marca na linha as worktrees que o passo vai usar e diz se estão livres. A marca vem antes da conferência: quem
    /// mescla ocupa a worktree e só depois procura as linhas ([`Manager::check_no_step`]), então um dos dois vê o outro.
    ///
    /// `away`: o passo roda em outra máquina. Ele não divide uma worktree aberta com outro se um dos dois escreve: a partida dele é um commit
    /// do que está nela, e a volta troca os arquivos de uma vez. Pelo mesmo motivo, não leva o trabalho de uma em que outro passo escreve.
    ///
    /// Ocupada, a linha guarda por quê (`WorkflowStepRun::waiting`).
    pub(super) fn hold_folder(&self, active: &Active, row: &mut WorkflowStepRun, folder: &Folder, away: bool) -> Result<bool> {
        let why = self.folder_busy(active, row, folder, away)?;
        if row.waiting != why {
            row.waiting = why;
            if row.waiting.is_some() {
                self.save_step(&WorkflowStepRun { worktrees: folder.uses(), started_at: None, ..row.clone() })?;
            }
        }
        Ok(row.waiting.is_none())
    }

    /// Marca a linha e diz o que impede o passo de usar a pasta agora.
    fn folder_busy(&self, active: &Active, row: &WorkflowStepRun, folder: &Folder, away: bool) -> Result<Option<String>> {
        let uses = folder.uses();
        if uses.is_empty() {
            return Ok(None);
        }
        // Só a marca: o passo ainda não começou.
        self.save_step(&WorkflowStepRun { worktrees: uses.clone(), started_at: None, ..row.clone() })?;
        let writes = |r: &WorkflowStepRun| {
            active.workflow.step(super::split_key(&r.step).0).and_then(|s| s.permission()).is_some_and(|p| p > Permission::ReadOnly)
        };
        // Quem vai abrir uma worktree própria só marca as de que parte: não trabalha nelas.
        let opening = |r: &WorkflowStepRun| {
            let own = active.workflow.step_index(super::split_key(&r.step).0).is_some_and(|k| active.places[k] == Place::Own);
            own && r.task.is_none() && r.remote.is_none()
        };
        let rows = self.rows(row.run)?;
        let mut others: Vec<&WorkflowStepRun> =
            rows.values().filter(|r| r.step != row.step && r.status == WorkflowStepStatus::Running && !opening(r)).collect();
        others.sort_by(|a, b| a.step.cmp(&b.step));
        let (open, carry) = match folder {
            Folder::Project => (None, &[][..]),
            Folder::Open { owner, carry, .. } => (Some(owner), &carry[..]),
            Folder::New { carry } => (None, &carry[..]),
        };
        let name = |r: &WorkflowStepRun| r.label.clone().unwrap_or_else(|| r.step.clone());
        if let Some(owner) = open
            && let Some(r) = others.iter().find(|r| r.worktrees.contains(owner) && (away || r.remote.is_some()) && (writes(r) || writes(row)))
        {
            return Ok(Some(format!("o passo `{}` está usando a mesma worktree, e um dos dois roda em outra máquina", name(r))));
        }
        if away && let Some(r) = others.iter().find(|r| writes(r) && r.worktrees.iter().any(|owner| carry.contains(owner))) {
            return Ok(Some(format!("o passo `{}` está escrevendo na worktree de que este parte", name(r))));
        }
        let done = rows.values().filter(|r| r.status == WorkflowStepStatus::Succeeded && r.remote.is_some());
        for r in done.filter(|r| r.worktrees.iter().any(|owner| uses.contains(owner))) {
            if let Some(why) = self.later_reason(r)? {
                return Ok(Some(why));
            }
        }
        for owner in &uses {
            let task = off_runtime(|| self.inner.store.get_task(*owner)).ok().flatten();
            if task.as_ref().is_some_and(|task| !task.status.is_idle()) || self.engaged(*owner) {
                let whose = task.as_ref().map_or_else(|| format!("da tarefa {}", short_id(*owner)), step_of);
                return Ok(Some(format!("a worktree {whose} está ocupada: a conversa dela continua, ou ela está sendo mesclada")));
            }
        }
        Ok(None)
    }

    /// Olha de novo, daqui a pouco, a execução com um passo pronto que espera uma worktree ocupada. Um relógio por
    /// execução; fraco, como o do `retry`.
    pub(super) fn arm_advance(&self, run: Uuid) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        if !self.inner.workflows.waiting.lock().unwrap().insert(run) {
            return;
        }
        let mgr = std::sync::Arc::downgrade(&self.inner);
        handle.spawn(async move {
            tokio::time::sleep(Duration::from_secs(BUSY_WAIT_SECS)).await;
            let Some(inner) = mgr.upgrade() else { return };
            let mgr = Manager { inner };
            mgr.inner.workflows.waiting.lock().unwrap().remove(&run);
            let _ = tokio::task::spawn_blocking(move || mgr.advance(run)).await;
        });
    }

    /// A pasta de um passo `command`: a worktree do passo citado em `worktree:` ou a que chega a ele, como num passo de agent,
    /// e a dona da worktree aberta (para marcá-la em uso e esperar se estiver ocupada). Sem nenhuma, ou com ela já mesclada,
    /// a do projeto.
    pub(super) fn command_folder(
        &self,
        active: &Active,
        rows: &HashMap<String, WorkflowStepRun>,
        i: usize,
        named: Option<&str>,
    ) -> std::result::Result<(String, Option<Uuid>), String> {
        let owner = match named {
            Some(id) => {
                let owner = rows
                    .get(id)
                    .and_then(|row| row.worktrees.first())
                    .copied()
                    .ok_or_else(|| format!("o passo `{id}` não deixou uma worktree para este comando rodar"))?;
                Some(owner)
            }
            None => owners(active, rows, &arrived(active, rows)[i], false).first().copied(),
        };
        let open = match owner {
            Some(owner) => self.worktree_left(owner)?.filter(|wt| wt.state == WorktreeState::Active).map(|wt| (wt.dir, owner)),
            None => None,
        };
        Ok(match open {
            Some((dir, owner)) => (dir, Some(owner)),
            None => (active.dir().to_owned(), None),
        })
    }

    /// Leva o trabalho isolado das tarefas `from` para a worktree `into`, na ordem.
    pub(in crate::manager) fn carry_work(&self, from: &[Uuid], into: &TaskWorktree) -> Result<()> {
        for id in from {
            let task = self.get_task(*id)?;
            let step = step_of(&task);
            let wt = task.worktree.as_ref().ok_or_else(|| invalid(format!("o trabalho isolado {step} não existe mais")))?;
            git::carry(wt, into, &title_of(&task)).map_err(|e| match e {
                GitError::Conflict(why) => ManagerError::Conflict(format!(
                    "não deu para juntar o trabalho {step} com o dos outros: {why}. Continue a conversa dele para acertar e retome a \
                     execução"
                )),
                other => other.into(),
            })?;
        }
        Ok(())
    }

    /// Leva o trabalho de `from` para a worktree aberta de `owner`, com o que está solto nela num commit antes.
    pub(super) fn carry_into(&self, from: &[Uuid], owner: Uuid) -> Result<()> {
        if from.is_empty() {
            return Ok(());
        }
        let task = self.get_task(owner)?;
        let into = task.worktree.as_ref().ok_or_else(|| invalid("a worktree do passo não existe mais"))?;
        git::commit_work(into, &title_of(&task))?;
        self.carry_work(from, into)
    }

    /// Recusa mexer na worktree da tarefa enquanto um passo de workflow trabalha nela, ou vai trabalhar em seguida.
    pub(in crate::manager) fn check_no_step(&self, owner: Uuid) -> Result<()> {
        match off_runtime(|| self.inner.store.workflow_step_using(owner))? {
            None => Ok(()),
            Some((workflow, step)) => Err(ManagerError::Conflict(format!(
                "o passo `{step}` do workflow {workflow} ainda usa esta worktree; espere ele terminar ou cancele a execução"
            ))),
        }
    }

    /// Fim sem falhas: encerra, à parte, cada worktree cujo trabalho já está inteiro na de um passo que partiu dela (veja
    /// o `//!`). A que recebeu algo depois da junção não está inteira em nenhuma, e fica para a pessoa revisar.
    pub(super) fn close_absorbed(&self, active: &Active, rows: &HashMap<String, WorkflowStepRun>) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else { return };
        let mut pairs = Vec::new();
        for (j, from) in arrived(active, rows).iter().enumerate() {
            let sources = owners(active, rows, from, true);
            for into in left(active, rows, j).iter().filter(|into| !sources.contains(into)) {
                pairs.extend(sources.iter().map(|source| (*source, *into)));
            }
        }
        if pairs.is_empty() {
            return;
        }
        let mgr = std::sync::Arc::downgrade(&self.inner);
        handle.spawn(async move {
            for (source, into) in pairs {
                let Some(inner) = mgr.upgrade() else { return };
                let mgr = Manager { inner };
                match mgr.absorb_worktree(source, into).await {
                    Ok(_) => mgr.note_absorbed(source, into),
                    Err(e) => tracing::debug!(task = %source, into = %into, "a worktree do passo continua aberta: {e}"),
                }
            }
        });
    }
}

/// Como os commits do trabalho de um passo o chamam: o nome da tarefa (`workflow: passo`).
pub(super) fn title_of(task: &Task) -> String {
    let text = task.title.as_deref().unwrap_or(&task.spec.prompt);
    text.lines().next().unwrap_or_default().trim().chars().take(72).collect()
}

