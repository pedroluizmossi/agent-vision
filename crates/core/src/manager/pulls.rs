//! O pull request de uma tarefa isolada (ADR 0038): publicar o trabalho da worktree, acompanhar o CI e levar as
//! falhas de volta ao agent.
//!
//! # Regras
//!
//! - **Publicar é um pedido do usuário ou do assistente** ([`Manager::publish_task`]): nada aqui roda sozinho, e o agent
//!   da tarefa não tem ferramenta para isso. O assistente só publica sem clique o que ele delegou, no nível total e com
//!   a configuração do plugin (`ProviderInfo::auto_pulls`), e nunca refaz o branch. Atualizar o PR depois de mais um turno é o mesmo pedido de novo.
//! - **Sem `git push`** (ADR 0004 e 0038): o commit nasce pela API do provedor do repositório (`providers::pulls`),
//!   com o que a worktree mudou desde o commit de partida, o mesmo do diff (`git::start_point`). Esse commit precisa
//!   estar lá; senão a publicação é recusada com o motivo. O PR vai contra o branch padrão do repositório.
//! - **A tarefa continua em revisão, com a worktree de pé**: o PR é mais uma saída, ao lado de mesclar e
//!   descartar, e a conversa segue aberta para as correções. Com o PR mesclado, quem encerra a worktree
//!   é o usuário (descartar): o daemon não apaga trabalho local por conta de um estado remoto.
//! - **A worktree fica ocupada durante a publicação** (`Inner.merging`, como no merge): nenhum turno abre no meio,
//!   e o que chega nesse tempo é entregue depois, **também quando a publicação falha**. A sessão viva da tarefa
//!   (ADR 0028) continua aberta: a worktree não vai embora (`Manager::hold_worktree`).
//! - **Commit de fora no branch pede confirmação**: se o branch do PR não está mais no commit que o daemon
//!   publicou (o "Update branch" do serviço, um push de outra pessoa), atualizar responde
//!   `ManagerError::PublishWarn`. Com `rebuild`, o branch é refeito a partir do commit de partida da worktree, e
//!   esses commits saem dele. O mesmo vale quando a worktree passou a partir de outro commit depois da última
//!   publicação: um commit em cima do publicado levaria ao PR o que só separa as duas bases.
//! - **O texto que sai daqui descreve a mudança, não o pedido** (`task_pull`): o título vale para o PR e para o commit, e
//!   tudo passa pelo filtro de segredos.
//! - **A consulta do CI só grava com a tarefa parada** ([`Manager::refresh_task_pull`]): um turno em andamento
//!   grava a tarefa no fim e apagaria o que a consulta escreveu; nesse caso ela devolve a tarefa como está, e a
//!   próxima consulta grava.
//! - **Levar as falhas ao agent** ([`Manager::fix_task_pull`]) é uma mensagem comum do usuário na conversa, com os
//!   checks que falharam e o endereço de cada um (`task_pull::failures_message`).

use std::path::Path;

use chrono::Utc;
use uuid::Uuid;

use crate::bots::PublishedState;
use crate::bots::publish::{self, PublishError};
use crate::integrations::IntegrationError;
use crate::model::{BusMessage, Task, TaskPull, TaskWorktree};
use crate::providers::pulls::{self, Publish, PullView, RepoId};
use crate::providers::rules::{link_url, parse_link};
use crate::providers::{Capability, LinkKind, Providers};
use crate::task_pull::{self, PullText};

use super::bot_registry::{clip, conflict, repo_offering};
use super::{Manager, ManagerError, MessageOptions, Result, blocking_op};

const MAX_REASON: usize = 600;

/// Solta a worktree ocupada pela publicação, também se quem pediu desistir no meio.
struct Held {
    mgr: Manager,
    id: Uuid,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.mgr.inner.merging.lock().unwrap().remove(&self.id);
    }
}

fn invalid(message: impl Into<String>) -> ManagerError {
    ManagerError::Invalid(message.into())
}

fn failed(e: IntegrationError) -> ManagerError {
    match e {
        IntegrationError::Conflict(message) => conflict(message),
        e => invalid(clip(&e.to_string(), MAX_REASON)),
    }
}

/// O PR aberto como a tarefa o guarda. O publicador escreve no repositório de origem: a branch de um fork não serve.
fn open_pull(repo: &RepoId, found: PullView) -> Result<TaskPull> {
    if !found.same_repo {
        return Err(invalid("as duas branches do pull request precisam estar no repositório da tarefa"));
    }
    if found.state != PublishedState::Open {
        return Err(conflict("o pull request já foi encerrado"));
    }
    if !crate::providers::pulls::valid_ref_name(&found.branch) {
        return Err(invalid("a branch do pull request tem um nome que o agent-vision não consegue publicar"));
    }
    let RepoId { provider, host, owner, repo: name } = repo.clone();
    Ok(TaskPull {
        url: link_url(&provider, LinkKind::Pull, &host, &owner, &name, found.number),
        number: found.number,
        provider,
        host,
        owner,
        repo: name,
        branch: found.branch,
        linked: true,
        commit: found.commit,
        base: None,
        state: PublishedState::Open,
        checks: None,
        published_at: Utc::now(),
        checked_at: None,
    })
}

fn repo_of(pull: &TaskPull) -> RepoId {
    RepoId { provider: pull.provider.clone(), host: pull.host.clone(), owner: pull.owner.clone(), repo: pull.repo.clone() }
}

async fn by_number(providers: &Providers, repo: &RepoId, number: u32) -> Result<TaskPull> {
    open_pull(repo, pulls::view(providers, Capability::Pulls, repo, number).await.map_err(failed)?)
}

async fn candidates(providers: &Providers, task: &Task, wt: &TaskWorktree, repo: &RepoId) -> Result<Vec<TaskPull>> {
    let generated = task_pull::branch_name(task);
    let mut branches = vec![wt.branch.as_str()];
    if generated != wt.branch {
        branches.push(&generated);
    }
    let mut found = Vec::new();
    for branch in branches {
        for pull in pulls::find(providers, repo, branch).await.map_err(failed)? {
            found.push(open_pull(repo, pull)?);
        }
    }
    Ok(found)
}

/// O número do PR que o usuário indicou: `12`, `#12`, `dono/repo#12` ou o endereço. Só do repositório da tarefa.
fn asked_number(input: &str, repo: &RepoId) -> Result<u32> {
    let input = input.trim();
    let other = || invalid("o pull request pertence a outro repositório");
    if let Some(link) = parse_link(input).filter(|link| link.kind == LinkKind::Pull) {
        let found = RepoId { provider: link.provider, host: link.host, owner: link.owner, repo: link.repo };
        return if found.same(repo) { Ok(link.number) } else { Err(other()) };
    }
    let (full, number) = input.split_once('#').unwrap_or(("", input));
    let number = number.parse::<u32>().ok().filter(|n| *n > 0);
    let number = number.ok_or_else(|| invalid("endereço de PR inválido: use o link dele ou o número"))?;
    if full.is_empty() || full.eq_ignore_ascii_case(&repo.full()) { Ok(number) } else { Err(other()) }
}

impl Manager {
    async fn link_context(&self, id: Uuid) -> Result<(Task, TaskWorktree, RepoId)> {
        let mgr = self.clone();
        blocking_op(move || {
            let task = mgr.get_task(id)?;
            if !task.status.is_settled() || !task.has_open_worktree() {
                return Err(invalid("a tarefa precisa estar encerrada com a worktree ativa"));
            }
            if task.pull.as_ref().is_some_and(|p| p.state != PublishedState::Closed) {
                return Err(conflict("a tarefa já tem um pull request aberto ou mesclado"));
            }
            let wt = task.worktree.clone().ok_or_else(|| invalid("tarefa sem worktree"))?;
            let repo = repo_offering(&mgr.inner.providers, Path::new(&wt.repo), Capability::Pulls)?;
            Ok((task, wt, repo))
        }).await
    }

    /// Consulta sem gravar. A escolha do vínculo é do usuário, inclusive quando há vários destinos.
    pub async fn find_task_pulls(&self, id: Uuid) -> Result<Vec<TaskPull>> {
        let (task, wt, repo) = self.link_context(id).await?;
        candidates(&self.inner.providers, &task, &wt, &repo).await
    }

    /// Vincula sem publicar. Revalida o PR no provedor e o estado local depois da consulta.
    pub async fn link_task_pull(&self, id: Uuid, input: &str) -> Result<Task> {
        let (snapshot, _, repo) = self.link_context(id).await?;
        let number = asked_number(input, &repo)?;
        let pull = by_number(&self.inner.providers, &repo, number).await?;
        let mgr = self.clone();
        blocking_op(move || {
            let _claim = mgr.inner.claims.lock(id);
            let mut task = mgr.get_task(id)?;
            if !task.status.is_settled() || mgr.engaged(id) {
                return Err(ManagerError::Busy(id));
            }
            if task.worktree != snapshot.worktree || task.pull != snapshot.pull {
                return Err(conflict("a worktree ou o vínculo mudou durante a consulta"));
            }
            task.pull = Some(pull);
            task.note_pull();
            mgr.inner.store.save_task_state(&mut task)?;
            mgr.publish(BusMessage::TaskUpdated(task.clone()));
            Ok(task)
        }).await
    }

    /// Abre o pull request com o trabalho da worktree da tarefa ou, se ele já existe, leva para ele o que mudou
    /// desde a última publicação. `rebuild`: refaz o branch quando ele tem commits que não saíram daqui (sem isso,
    /// `PublishWarn`).
    pub async fn publish_task(&self, id: Uuid, rebuild: bool) -> Result<Task> {
        self.publish_task_with(id, rebuild, PullText::default()).await
    }

    /// Como [`Self::publish_task`], com o título e a descrição escritos por quem pediu. No PR, só valem
    /// ao abrir; o título vai também no commit, nos dois casos.
    pub async fn publish_task_with(&self, id: Uuid, rebuild: bool, given: PullText) -> Result<Task> {
        let (claimed, result) = self.publish_held(id, rebuild, given).await;
        if claimed {
            // O que chegou enquanto a worktree estava ocupada, tenha a publicação dado certo ou não.
            let mgr = self.clone();
            let delivered = blocking_op(move || {
                mgr.deliver(id);
                mgr.deliver_queued(id);
                Ok(())
            })
            .await;
            if let Err(e) = delivered {
                tracing::warn!(%id, "entrega depois da publicação do pull request: {e}");
            }
        }
        result
    }

    /// A publicação, com a worktree ocupada do começo ao fim. O `bool` diz se ela chegou a ser ocupada.
    async fn publish_held(&self, id: Uuid, rebuild: bool, given: PullText) -> (bool, Result<Task>) {
        let mgr = self.clone();
        let claimed = blocking_op(move || {
            let (task, wt, busy) = mgr.hold_worktree(id)?;
            // A worktree segue ocupada até a publicação estar gravada: quem a solta é o `Held`.
            std::mem::forget(busy);
            Ok((task, wt, Held { mgr: mgr.clone(), id }))
        })
        .await;
        match claimed {
            Ok((task, wt, held)) => (true, self.publish_claimed(task, wt, held, rebuild, given).await),
            Err(e) => (false, Err(e)),
        }
    }

    async fn publish_claimed(&self, task: Task, wt: TaskWorktree, held: Held, rebuild: bool, given: PullText) -> Result<Task> {
        let id = task.id;
        let (task, wt, start, files, subject, held) = blocking_op(move || {
            if task.pull.as_ref().is_some_and(|pull| pull.state != PublishedState::Open) {
                return Err(conflict("o pull request desta tarefa já foi encerrado"));
            }
            // A publicação monta a árvore inteira a partir da base da tarefa. Preservar
            // só a ascendência do PR não preservaria os arquivos que faltam na worktree.
            if let Some(pull) = &task.pull
                && pull.linked && !crate::git::contains_commit(&wt.path, &pull.commit).unwrap_or(false)
            {
                return Err(conflict("integre o commit do pull request vinculado na worktree antes de publicar"));
            }
            let start = crate::git::start_point(&wt)?;
            let files = publish::changed_files(&wt, start).map_err(|e| match e {
                PublishError::Stale(message) => conflict(message),
                PublishError::Other(e) => invalid(clip(&format!("não deu para ler as mudanças da worktree: {e:#}"), MAX_REASON)),
            })?;
            if files.is_empty() {
                return Err(invalid("a tarefa não mudou nenhum arquivo"));
            }
            // Só um texto melhor para o título: sem ele, vale o da tarefa.
            let subject = crate::git::only_commit_subject(&wt.path, start).unwrap_or_default();
            Ok((task, wt, start.to_string(), files, subject, held))
        })
        .await?;

        let origin = std::path::PathBuf::from(&wt.repo);
        let mgr = self.clone();
        let repo = blocking_op(move || repo_offering(&mgr.inner.providers, &origin, Capability::Pulls)).await?;
        let full = repo.full();
        let previous = task.pull.clone();
        let branch = previous.as_ref().map_or_else(|| task_pull::branch_name(&task), |pull| pull.branch.clone());
        let providers = &self.inner.providers;
        // Também cobre a publicação pelo menu e a corrida entre abrir o painel e clicar.
        let moved = if let Some(pull) = &previous {
            if !repo_of(pull).same(&repo) {
                return Err(conflict("o remote da tarefa mudou desde o vínculo"));
            }
            let current = by_number(providers, &repo, pull.number).await?;
            if current.branch != branch {
                return Err(conflict("a branch do pull request mudou no serviço"));
            }
            (current.commit != pull.commit).then_some(current.commit)
        } else {
            if let Some(pull) = candidates(providers, &task, &wt, &repo).await?.first() {
                return Err(conflict(format!("já existe o pull request #{}. Vincule-o no painel da tarefa", pull.number)));
            }
            None
        };
        if let Some(head) = &moved
            && !rebuild
        {
            return Err(ManagerError::PublishWarn(format!(
                "o branch {branch} de {full} tem commits que não saíram daqui (@{}). Refazer o branch publica o \
                 trabalho da worktree de novo e tira esses commits do pull request.",
                head.get(..7).unwrap_or(head)
            )));
        }
        // O PR só vinculado não tem base guardada: o commit dele está no histórico da worktree, conferido acima.
        let rebased = previous.as_ref().is_some_and(|pull| !pull.linked && pull.base.as_ref().unwrap_or(&wt.base) != &start);
        if rebased && !rebuild {
            return Err(ManagerError::PublishWarn(format!(
                "a worktree passou a partir de outro commit (@{}) desde a última publicação. Refazer o branch {branch} de \
                 {full} publica o trabalho a partir dele e tira do pull request os commits publicados antes.",
                start.get(..7).unwrap_or(&start)
            )));
        }
        // Refeito, o branch volta a partir do commit de partida da worktree, como na primeira publicação.
        let rebuild = moved.is_some() || rebased;
        let parent = previous.as_ref().filter(|_| !rebuild).map_or(start.as_str(), |pull| pull.commit.as_str());
        let title = task_pull::pull_title(&task, &given, subject.as_deref());
        let published = pulls::publish(providers, &repo, Publish {
            number: previous.as_ref().map(|p| p.number),
            branch: &branch,
            title: &title,
            message: &task_pull::commit_message(&task, &title),
            body: &task_pull::pull_body(&task, &given),
            files,
            start: &start,
            parent,
            expected: moved.as_deref().or_else(|| previous.as_ref().map(|pull| pull.commit.as_str())),
            rebuild,
        })
        .await
        .map_err(|e| match e {
            IntegrationError::Conflict(message) => conflict(message),
            e => invalid(clip(&format!("não deu para publicar em {full}: {e}"), MAX_REASON)),
        })?;

        let mgr = self.clone();
        blocking_op(move || {
            let saved = {
                let _claim = mgr.inner.claims.lock(id);
                let mut task = mgr.get_task(id)?;
                let now = Utc::now();
                task.note_pull();
                task.pull = Some(TaskPull {
                    url: published.url,
                    number: published.number,
                    linked: false,
                    provider: repo.provider,
                    host: repo.host,
                    owner: repo.owner,
                    repo: repo.repo,
                    branch,
                    commit: published.commit,
                    base: Some(start),
                    state: PublishedState::Open,
                    // Commit novo: os checks dele ainda vão rodar.
                    checks: None,
                    published_at: previous.map_or(now, |pull| pull.published_at),
                    checked_at: None,
                });
                task.note_pull();
                mgr.inner.store.save_task_state(&mut task)?;
                mgr.publish(BusMessage::TaskUpdated(task.clone()));
                task
            };
            drop(held);
            Ok(saved)
        })
        .await
    }

    /// Consulta o estado e os checks do pull request da tarefa e grava o que mudou.
    pub async fn refresh_task_pull(&self, id: Uuid) -> Result<Task> {
        let mgr = self.clone();
        let task = blocking_op(move || mgr.get_task(id)).await?;
        let pull = task.pull.clone().ok_or_else(|| invalid("a tarefa não tem pull request"))?;
        let found = pulls::view(&self.inner.providers, Capability::Pulls, &repo_of(&pull), pull.number).await.map_err(failed)?;
        let (state, hidden) = (found.state, found.checks_error);
        // Sem poder ler os checks, o estado do PR ainda é gravado, os últimos checks ficam e o motivo é dito.
        let checks = if hidden.is_some() { None } else { Some(found.checks.unwrap_or_default()) };

        let mgr = self.clone();
        blocking_op(move || {
            let _claim = mgr.inner.claims.lock(id);
            let mut task = mgr.get_task(id)?;
            // Com um turno em andamento, quem grava a tarefa no fim é o `Runner`: a próxima consulta grava.
            if !task.status.is_idle() || mgr.engaged(id) {
                return Ok(task);
            }
            let Some(current) = task.pull.as_mut().filter(|current| current.number == pull.number && current.commit == pull.commit) else {
                return Ok(task);
            };
            let changed = current.state != state || checks.as_ref().is_some_and(|checks| current.checks.as_ref() != Some(checks));
            current.state = state;
            if checks.is_some() {
                current.checks = checks;
            }
            current.checked_at = Some(Utc::now());
            if changed {
                mgr.inner.store.save_task_state(&mut task)?;
                mgr.publish(BusMessage::TaskUpdated(task.clone()));
            }
            match hidden {
                Some(why) => Err(invalid(format!("não deu para ler os checks: {why}"))),
                None => Ok(task),
            }
        })
        .await
    }

    /// Consulta o CI e manda ao agent, na conversa da tarefa, os checks que falharam.
    pub async fn fix_task_pull(&self, id: Uuid) -> Result<Task> {
        let task = self.refresh_task_pull(id).await?;
        let pull = task.pull.as_ref().ok_or_else(|| invalid("a tarefa não tem pull request"))?;
        if pull.state != PublishedState::Open {
            return Err(conflict("o pull request desta tarefa já foi encerrado"));
        }
        let message = task_pull::failures_message(pull).ok_or_else(|| invalid("nenhum check do pull request falhou"))?;
        let mgr = self.clone();
        blocking_op(move || mgr.send_message_with(id, message, MessageOptions::default())).await
    }

    /// As tarefas com pull request aberto e a worktree de pé: as que a vigia do daemon consulta.
    pub fn tasks_with_open_pull(&self) -> Result<Vec<Uuid>> {
        Ok(self
            .inner
            .store
            .tasks_with_open_worktree()?
            .into_iter()
            .filter(|task| task.pull.as_ref().is_some_and(|pull| pull.state == PublishedState::Open))
            .map(|task| task.id)
            .collect())
    }
}
