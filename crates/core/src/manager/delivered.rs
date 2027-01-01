//! Encerrar sozinha a worktree cujo trabalho já entrou por um pull request mesclado (ADR 0121).
//!
//! # Regras
//!
//! - **Isto apaga a pasta e a branch: na dúvida, deixa como está.** Consulta que falhou, commit que não está aqui ou estado que não
//!   deu para ler encerram a conferência, sem mudar nada.
//! - **O que prova a entrega é o commit**: o último da worktree está num pull request mesclado. Estar mesclado não basta (pode haver
//!   trabalho depois), e a branch de destino não serve (com squash, o commit nunca chega a ela).
//! - Um pull request criado pela tarefa e ainda aberto segura. O só citado ou ligado à mão não conta.
//! - O pull request pode ser de outra tarefa (a que delegou): por isso a busca também é pela branch.
//! - **A rede roda sem trava e sem segurar o `Manager`**. Com a worktree ocupada, tudo o que é local é lido de novo e precisa ser igual.
//! - Passo de workflow e entrega de um item de plano ficam de fora: têm o próprio fechamento.
//! - O publicado pela API (`Manager::publish_task`) tem outro commit, com os arquivos que ainda estão soltos na worktree. Ele não prova
//!   a entrega nem diz o que sobrou: o usuário encerra.
//! - **Encerrar também impede de continuar a conversa**, e é comum escrever nela logo depois de mesclar. A primeira conferência só grava que
//!   a worktree está entregue; ela sai depois de [`GRACE`], com outra consulta que dê o mesmo, no mesmo commit e sem turno novo.
//! - [`WorktreeDelivery`] diz isso ou o que ficou fora do pull request mesclado. Some quando um turno abre; consulta que falhou não mexe nela.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use chrono::Utc;
use git2::Oid;
use uuid::Uuid;

use super::{Inner, Manager, ManagerError, Result, blocking_op};
use crate::bots::PublishedState;
use crate::conversation_links::LinkOrigin;
use crate::git::{self, GitError, delivered::Local};
use crate::model::{BusMessage, CloseWhenMerged, MergedPull, Task, TaskStatus, TaskWorktree, WorktreeDelivery, WorktreeState};
use crate::providers::pulls::{self, PullView, RepoId};
use crate::providers::rules::link_url;
use crate::providers::{Capability, LinkKind, Providers, detect};

/// Chave da tabela `settings`: `true` ou `false`. Ausente é ligada.
const KEY: &str = "close_when_merged";
/// Tarefas por passada: cada uma lê a pasta inteira e pode consultar o provedor.
const MAX_TASKS: usize = 20;
/// Por quanto tempo a mesma worktree não é consultada de novo.
const ASK_AGAIN: Duration = Duration::from_secs(30 * 60);

/// Quanto a worktree entregue espera antes de encerrar.
pub(super) const GRACE: chrono::Duration = chrono::Duration::hours(24);

/// O que a worktree e os pull requests conhecidos eram na última consulta.
#[derive(Clone, PartialEq, Eq)]
struct Asked {
    head: Oid,
    files: usize,
    turns: u32,
    own: Vec<(u32, Option<PublishedState>)>,
}

/// A última conferência de uma tarefa.
struct Checked {
    at: Instant,
    asked: Option<(Asked, Instant)>,
}

/// As conferências desta subida. Trava folha.
#[derive(Default)]
pub(super) struct Checks(HashMap<Uuid, Checked>);

/// Um pull request criado pela tarefa.
#[derive(Clone)]
struct Own {
    capability: Capability,
    repo: RepoId,
    number: u32,
    state: Option<PublishedState>,
    /// Saiu pela API, com um commit que não é o da worktree.
    published: bool,
}

/// O que consultar sobre uma worktree.
struct Query {
    wt: TaskWorktree,
    local: Local,
    turns: u32,
    own: Vec<Own>,
    /// Onde procurar pela branch.
    repo: Option<RepoId>,
}

/// Um pull request mesclado que o provedor mostrou.
struct Found {
    pull: MergedPull,
    commit: Oid,
    /// `None`: achado pela branch.
    own: Option<Own>,
}

/// Um pull request mesclado diante do que há na worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Merged {
    pull: MergedPull,
    /// Tem o último commit da worktree. `None`: não deu para saber.
    head: Option<bool>,
    /// Dá para dizer que algo ficou fora dele.
    tells: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Keep,
    Close(MergedPull),
    Left { pull: MergedPull, commits: usize, files: usize },
}

/// A decisão, sem nenhum pull request da tarefa aberto. `moved`: a worktree tem algum commit dela. `commits`: os que nenhum pull
/// request mesclado tem.
fn decide(moved: bool, commits: usize, files: usize, merged: &[Merged]) -> Verdict {
    let holder = merged.iter().find(|m| m.head == Some(true));
    if let Some(holder) = holder.filter(|_| moved && commits == 0 && files == 0) {
        return Verdict::Close(holder.pull.clone());
    }
    // Sem o commit de algum deles aqui, o que parece fora pode estar nele.
    if commits + files == 0 || holder.is_none() && merged.iter().any(|m| m.head.is_none()) {
        return Verdict::Keep;
    }
    let told = holder.filter(|m| m.tells).or_else(|| merged.iter().filter(|m| m.tells).max_by_key(|m| m.pull.number));
    told.map_or(Verdict::Keep, |m| Verdict::Left { pull: m.pull.clone(), commits, files })
}

fn own_pulls(task: &Task) -> Vec<Own> {
    let mut own: Vec<Own> = Vec::new();
    if let Some(pull) = &task.pull {
        let repo = RepoId { provider: pull.provider.clone(), host: pull.host.clone(), owner: pull.owner.clone(), repo: pull.repo.clone() };
        own.push(Own { capability: Capability::Pulls, repo, number: pull.number, state: Some(pull.state), published: !pull.linked });
    }
    for link in task.links.iter().filter(|l| l.kind == LinkKind::Pull && l.origin == LinkOrigin::Created && !l.hidden) {
        let repo = link.repo_id();
        if !own.iter().any(|known| known.number == link.number && known.repo.same(&repo)) {
            own.push(Own { capability: Capability::Links, repo, number: link.number, state: link.state, published: false });
        }
    }
    // Um aberto encerra a consulta: os que ainda podem estar vêm antes.
    own.sort_by_key(|pull| pull.state == Some(PublishedState::Merged));
    own
}

/// A tarefa foi achada entregue neste mesmo ponto, há pelo menos [`GRACE`].
fn is_due(task: &Task, head: Oid) -> bool {
    let delivery = task.worktree.as_ref().and_then(|wt| wt.delivery.as_ref());
    delivery.is_some_and(|d| d.is_delivered() && d.head == head.to_string() && d.turns == task.turns && Utc::now() - d.at >= GRACE)
}

fn failed(e: crate::integrations::IntegrationError) -> ManagerError {
    ManagerError::Invalid(e.to_string())
}

/// Um trecho síncrono com o `Manager`, fora do runtime. `None`: o daemon fechou ou está fechando.
async fn on<T: Send + 'static>(mgr: &Weak<Inner>, f: impl FnOnce(&Manager) -> Result<T> + Send + 'static) -> Result<Option<T>> {
    let Some(mgr) = mgr.upgrade().map(|inner| Manager { inner }).filter(|mgr| !mgr.stopping()) else { return Ok(None) };
    blocking_op(move || f(&mgr)).await.map(Some)
}

fn closing(mgr: &Weak<Inner>) -> bool {
    mgr.upgrade().is_none_or(|inner| Manager { inner }.stopping())
}

/// Os mesclados, ou `None` se a tarefa tem um aberto ou o daemon está fechando.
async fn consult(mgr: &Weak<Inner>, providers: &Providers, query: &Query) -> Result<Option<Vec<Found>>> {
    let mut found: Vec<Found> = Vec::new();
    let keep = |repo: &RepoId, view: PullView, own: Option<Own>| -> Result<Found> {
        let url = link_url(&repo.provider, LinkKind::Pull, &repo.host, &repo.owner, &repo.repo, view.number);
        Ok(Found { pull: MergedPull { number: view.number, url }, commit: Oid::from_str(&view.commit).map_err(anyhow::Error::from)?, own })
    };
    for own in &query.own {
        if closing(mgr) {
            return Ok(None);
        }
        let view = pulls::view(providers, own.capability, &own.repo, own.number).await.map_err(failed)?;
        match view.state {
            PublishedState::Open => return Ok(None),
            PublishedState::Merged => found.push(keep(&own.repo, view, Some(own.clone()))?),
            PublishedState::Closed => {}
        }
    }
    let Some(repo) = query.repo.as_ref().filter(|_| !found.iter().any(|f| f.commit == query.local.head)) else { return Ok(Some(found)) };
    for branch in &query.local.branches {
        if closing(mgr) {
            return Ok(None);
        }
        for view in pulls::find(providers, repo, branch, true).await.map_err(failed)? {
            let known = query.own.iter().any(|own| own.number == view.number && own.repo.same(repo));
            if !known && !found.iter().any(|f| f.own.is_none() && f.pull.number == view.number) {
                found.push(keep(repo, view, None)?);
            }
        }
    }
    Ok(Some(found))
}

fn judge(query: &Query, found: &[Found]) -> std::result::Result<Verdict, GitError> {
    let Query { wt, local, .. } = query;
    let commits: Vec<Oid> = found.iter().map(|f| f.commit).collect();
    let mut merged = Vec::new();
    for item in found {
        let cover = git::delivered::cover(wt, local, item.commit)?;
        // Um antigo com o mesmo nome de branch não diz nada deste trabalho.
        let tells = item.own.as_ref().map_or(cover.is_some_and(|c| c.shares), |own| !own.published);
        merged.push(Merged { pull: item.pull.clone(), head: cover.map(|c| c.head), tells });
    }
    Ok(decide(local.head != local.start, git::delivered::outside(wt, local, &commits)?, local.files, &merged))
}

/// Confere uma tarefa. `true`: a worktree foi encerrada.
async fn check(mgr: &Weak<Inner>, providers: &Providers, id: Uuid) -> Result<bool> {
    let Some(Some(query)) = on(mgr, move |mgr| mgr.delivery_query(id)).await? else { return Ok(false) };
    let found = consult(mgr, providers, &query).await?;
    let done = on(mgr, move |mgr| {
        let verdict = match &found {
            Some(found) => judge(&query, found)?,
            None => Verdict::Keep,
        };
        mgr.settle_delivery(id, query, verdict)
    });
    Ok(done.await?.unwrap_or(false))
}

async fn sweep(mgr: &Weak<Inner>, providers: &Providers) -> Result<usize> {
    let mut closed = 0;
    for id in on(mgr, Manager::delivery_candidates).await?.unwrap_or_default() {
        match check(mgr, providers, id).await {
            Ok(done) => closed += usize::from(done),
            Err(e) => tracing::debug!(task = %id, "a worktree ficou como estava: {e}"),
        }
    }
    Ok(closed)
}

impl Manager {
    pub fn close_when_merged(&self) -> Result<CloseWhenMerged> {
        Ok(CloseWhenMerged { enabled: self.load_setting::<Option<bool>>(KEY)?.unwrap_or(true) })
    }

    /// Desligar também tira o que as conferências gravaram: ninguém mais o atualizaria.
    pub fn set_close_when_merged(&self, enabled: bool) -> Result<CloseWhenMerged> {
        self.save_setting(KEY, &enabled)?;
        if !enabled {
            self.forget_deliveries()?;
        }
        self.close_when_merged()
    }

    fn forget_deliveries(&self) -> Result<()> {
        for task in self.inner.store.tasks_with_open_worktree()? {
            self.save_delivery(task.id, task.turns, None)?;
        }
        self.inner.delivered.lock().unwrap().0.clear();
        Ok(())
    }

    /// Liga quem sabe se um serviço ou um terminal roda numa pasta: o daemon. Sem ele, toda pasta conta como em uso.
    pub fn set_folder_watch(&self, in_use: impl Fn(&str) -> bool + Send + Sync + 'static) {
        let _ = self.inner.folder_in_use.set(Box::new(in_use));
    }

    /// Uma passada: encerra as worktrees entregues há um dia e anota as que acabaram de ser e o que sobrou nas outras. Devolve quantas encerrou.
    pub async fn close_delivered(&self) -> Result<usize> {
        sweep(&Arc::downgrade(&self.inner), &self.inner.providers.clone()).await
    }

    /// As passadas, até o daemon fechar.
    pub async fn run_delivered(self, first: Duration, every: Duration) {
        let (mgr, providers) = (Arc::downgrade(&self.inner), self.inner.providers.clone());
        drop(self);
        tokio::time::sleep(first).await;
        while !closing(&mgr) {
            match sweep(&mgr, &providers).await {
                Ok(0) => {}
                Ok(n) => tracing::info!("{n} worktree(s) encerrada(s): o trabalho entrou por um pull request mesclado"),
                Err(e) => tracing::warn!("não deu para conferir as worktrees entregues: {e}"),
            }
            tokio::time::sleep(every).await;
        }
    }

    /// O trabalho da worktree pode ser encerrado por aqui?
    pub(super) fn delivers(&self, task: &Task) -> Result<bool> {
        Ok(matches!(task.status, TaskStatus::Review | TaskStatus::Completed)
            && task.has_open_worktree()
            && !task.meta.contains_key(super::workflows::META_RUN)
            && self.inner.store.read_work(|conn| crate::store::work::execution_item_id(conn, task.id))?.is_none())
    }

    /// As tarefas desta passada, as conferidas há mais tempo primeiro.
    fn delivery_candidates(&self) -> Result<Vec<Uuid>> {
        if !self.close_when_merged()?.enabled {
            // A que estava ocupada quando a opção foi desligada.
            self.forget_deliveries()?;
            return Ok(Vec::new());
        }
        let mut due = Vec::new();
        for task in self.inner.store.tasks_with_open_worktree()? {
            if self.delivers(&task)? {
                due.push(task.id);
            }
        }
        let mut checks = self.inner.delivered.lock().unwrap();
        checks.0.retain(|id, _| due.contains(id));
        due.sort_by_key(|id| checks.0.get(id).map(|c| c.at));
        due.truncate(MAX_TASKS);
        for id in &due {
            checks.0.entry(*id).or_insert(Checked { at: Instant::now(), asked: None }).at = Instant::now();
        }
        Ok(due)
    }

    /// O filtro local, antes da rede. `None`: nada a consultar agora.
    fn delivery_query(&self, id: Uuid) -> Result<Option<Query>> {
        let task = self.get_task(id)?;
        if !self.delivers(&task)? || self.engaged(id) || !self.parked(&task)? {
            return Ok(None);
        }
        let wt = self.worktree_of(&task)?;
        let Some(local) = git::delivered::read(&wt)? else {
            self.save_delivery(id, task.turns, None)?;
            return Ok(None);
        };
        let own = own_pulls(&task);
        // Sem commit e sem pull request, não há o que procurar.
        if own.is_empty() && local.head == local.start {
            self.save_delivery(id, task.turns, None)?;
            return Ok(None);
        }
        let asked = Asked { head: local.head, files: local.files, turns: task.turns, own: own.iter().map(|p| (p.number, p.state)).collect() };
        let known = self.inner.delivered.lock().unwrap().0.get(&id).and_then(|c| c.asked.clone());
        // Vencido o prazo, só falta a consulta que encerra.
        if !is_due(&task, local.head) && known.is_some_and(|(before, at)| before == asked && at.elapsed() < ASK_AGAIN) {
            return Ok(None);
        }
        let remote = detect(Path::new(&wt.repo))?;
        let offers = |repo: &RepoId| self.inner.providers.get(&repo.provider).is_some_and(|info| info.offers(Capability::Pulls));
        let repo = remote.as_ref().map(RepoId::from).filter(offers);
        Ok(Some(Query { wt, local, turns: task.turns, own, repo }))
    }

    fn settle_delivery(&self, id: Uuid, query: Query, verdict: Verdict) -> Result<bool> {
        let Query { wt, local, turns, own, .. } = query;
        let asked = Asked { head: local.head, files: local.files, turns, own: own.iter().map(|p| (p.number, p.state)).collect() };
        if let Some(checked) = self.inner.delivered.lock().unwrap().0.get_mut(&id) {
            checked.asked = Some((asked, Instant::now()));
        }
        let found = |pull, commits, files| Some(WorktreeDelivery { pull, commits, files, head: local.head.to_string(), turns, at: Utc::now() });
        let delivery = match verdict {
            Verdict::Keep => None,
            Verdict::Left { pull, commits, files } => found(pull, commits, files),
            Verdict::Close(pull) => {
                // Ocupar a worktree fecha a sessão viva: só com tudo ainda no lugar.
                let task = self.get_task(id)?;
                self.still_delivered(&task, &wt, &local)?;
                if !is_due(&task, local.head) {
                    self.save_delivery(id, turns, found(pull, 0, 0))?;
                    return Ok(false);
                }
                self.close_with(id, Some(pull), |task, mut wt| {
                    if !is_due(task, local.head) {
                        return Err(GitError::Conflict("a tarefa voltou a trabalhar".into()));
                    }
                    self.still_delivered(task, &wt, &local).map_err(|e| GitError::Conflict(e.to_string()))?;
                    wt.commit = Some(local.head.to_string());
                    wt.start = Some(local.start.to_string());
                    wt.start_unknown = false;
                    wt.state = WorktreeState::Merged;
                    Ok(super::projects::cleaned(wt))
                })?;
                return Ok(true);
            }
        };
        self.save_delivery(id, turns, delivery)?;
        Ok(false)
    }

    /// O que foi conferido antes da rede continua igual.
    fn still_delivered(&self, task: &Task, wt: &TaskWorktree, seen: &Local) -> Result<()> {
        let same = self.close_when_merged()?.enabled && self.delivers(task)? && self.parked(task)?
            && git::delivered::read(wt)?.as_ref() == Some(seen);
        if same { Ok(()) } else { Err(ManagerError::Conflict("a worktree mudou durante a consulta".into())) }
    }

    /// A mesma situação de antes guarda o momento em que começou.
    fn save_delivery(&self, id: Uuid, turns: u32, mut delivery: Option<WorktreeDelivery>) -> Result<()> {
        let _claim = self.inner.claims.lock(id);
        let mut task = self.get_task(id)?;
        if !task.status.is_settled() || self.engaged(id) || task.turns != turns {
            return Ok(());
        }
        let Some(wt) = task.worktree.as_mut().filter(|w| w.state == WorktreeState::Active) else { return Ok(()) };
        if let (Some(new), Some(old)) = (&mut delivery, &wt.delivery)
            && new.same(old)
        {
            new.at = old.at;
        }
        if wt.delivery == delivery {
            return Ok(());
        }
        wt.delivery = delivery;
        self.inner.store.save_task_state(&mut task)?;
        self.publish(BusMessage::TaskUpdated(task));
        Ok(())
    }

    /// Ninguém trabalha na worktree da tarefa nem vai voltar a ela sozinho. Não olha o turno aberto nem a worktree ocupada
    /// ([`Manager::engaged`]): quem a ocupou também pergunta.
    pub(super) fn parked(&self, task: &Task) -> Result<bool> {
        let Some(wt) = &task.worktree else { return Ok(false) };
        if !task.status.is_settled() || task.asking || task.limit_resume.is_some() || !task.queue.is_empty() || task.questions.iter().any(|q| q.is_open()) {
            return Ok(false);
        }
        let store = &self.inner.store;
        if store.has_open_review_of(task.id)?
            || store.workflow_step_using(task.id)?.is_some()
            || !store.open_watches(task.id)?.is_empty()
            || !store.ready_deliveries(task.id, 1)?.is_empty()
            || self.descendants(task)?.iter().any(|t| !t.status.is_settled())
        {
            return Ok(false);
        }
        for status in [TaskStatus::Queued, TaskStatus::Running, TaskStatus::Waiting, TaskStatus::Blocked] {
            if store.tasks_with_status(status)?.iter().any(|t| t.id != task.id && crate::paths::is_within(t.run_dir(), &wt.path)) {
                return Ok(false);
            }
        }
        Ok(self.inner.folder_in_use.get().is_some_and(|in_use| !in_use(&wt.path)))
    }
}

#[cfg(test)]
mod tests;
