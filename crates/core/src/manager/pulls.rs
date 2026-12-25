//! O pull request de uma tarefa isolada (ADR 0038): publicar o trabalho da worktree, acompanhar o CI e levar as
//! falhas de volta ao agent.
//!
//! # Regras
//!
//! - **Publicar é sempre um pedido do usuário** ([`Manager::publish_task`]): nada aqui roda sozinho, e o agent
//!   não tem ferramenta para isso. Atualizar o PR depois de mais um turno é o mesmo pedido de novo.
//! - **Sem `git push`** (ADR 0004 e 0038): o commit nasce pela API de dados do Git, pelo `gh` já logado
//!   (`bots::publish`), com o que a worktree mudou desde o commit de partida, o mesmo do diff
//!   (`git::start_point`). Esse commit precisa estar no
//!   GitHub; senão a publicação é recusada com o motivo. O PR vai contra o branch padrão do repositório.
//! - **A tarefa continua em revisão, com a worktree de pé**: o PR é mais uma saída, ao lado de mesclar e
//!   descartar, e a conversa segue aberta para as correções. Com o PR mesclado no GitHub, quem encerra a worktree
//!   é o usuário (descartar): o daemon não apaga trabalho local por conta de um estado remoto.
//! - **A worktree fica ocupada durante a publicação** (`Inner.merging`, como no merge): nenhum turno abre no meio,
//!   e o que chega nesse tempo é entregue depois, **também quando a publicação falha**. A sessão viva da tarefa
//!   (ADR 0028) continua aberta: a worktree não vai embora (`Manager::hold_worktree`).
//! - **Commit de fora no branch pede confirmação**: se o branch do PR não está mais no commit que o daemon
//!   publicou (o "Update branch" do GitHub, um push de outra pessoa), atualizar responde
//!   `ManagerError::PublishWarn`. Com `rebuild`, o branch é refeito a partir do commit de partida da worktree, e
//!   esses commits saem dele. O mesmo vale quando a worktree passou a partir de outro commit depois da última
//!   publicação: um commit em cima do publicado levaria ao PR o que só separa as duas bases.
//! - **O texto que vai ao GitHub passa pelo filtro de segredos** (`redaction::redact`, em `task_pull`).
//! - **A consulta do CI só grava com a tarefa parada** ([`Manager::refresh_task_pull`]): um turno em andamento
//!   grava a tarefa no fim e apagaria o que a consulta escreveu; nesse caso ela devolve a tarefa como está, e a
//!   próxima consulta grava.
//! - **Levar as falhas ao agent** ([`Manager::fix_task_pull`]) é uma mensagem comum do usuário na conversa, com os
//!   checks que falharam e o endereço de cada um (`task_pull::failures_message`).

use std::path::Path;

use chrono::Utc;
use uuid::Uuid;

use crate::bots::publish::{self, Onto, PublishError, PublishRequest};
use crate::bots::{PublishedState, pr};
use crate::integrations::{self, Remote};
use crate::model::{BusMessage, Task, TaskPull, TaskWorktree};
use crate::task_pull;

use super::bot_registry::{clip, conflict};
use super::{Manager, ManagerError, MessageOptions, Result, blocking_op};

/// Limite para as consultas de PRs e checks pelo gh.
const VIEW_BYTES: usize = 2 * 1024 * 1024;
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

/// O repositório do GitHub da worktree (pelo remote do repositório de origem).
fn github_of(wt: &TaskWorktree) -> Result<(String, String)> {
    match integrations::detect(Path::new(&wt.repo)) {
        Ok(Some(Remote::Github { host, owner, repo })) if host.eq_ignore_ascii_case("github.com") => {
            pr::check_repo(&owner, &repo).map_err(|e| invalid(e.to_string()))?;
            Ok((owner, repo))
        }
        Ok(_) => Err(invalid("o repositório da tarefa não tem remote no github.com")),
        Err(e) => Err(invalid(clip(&format!("não deu para ler o remote do repositório: {e:#}"), MAX_REASON))),
    }
}

pub(super) async fn github_json(gh: &Path, args: &[&str]) -> Result<serde_json::Value> {
    let (stdout, truncated) = pr::run_gh_input(gh, args, None, VIEW_BYTES)
        .await
        .map_err(|e| invalid(clip(&format!("não deu para consultar o GitHub: {e:#}"), MAX_REASON)))?;
    if truncated {
        return Err(invalid("a resposta do gh é grande demais"));
    }
    serde_json::from_slice(&stdout).map_err(|e| invalid(format!("resposta do gh fora do formato: {e}")))
}

/// O publicador escreve no repositório de origem. Um fork com branch de mesmo nome não serve.
fn open_pull(value: &serde_json::Value, owner: &str, repo: &str) -> Result<TaskPull> {
    let full = format!("{owner}/{repo}");
    for side in ["head", "base"] {
        if !value[side]["repo"]["full_name"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(&full)) {
            return Err(invalid("as duas branches do pull request precisam estar no repositório da tarefa"));
        }
    }
    if value["state"] != "open" {
        return Err(conflict("o pull request já foi encerrado no GitHub"));
    }
    let number = value["number"].as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0)
        .ok_or_else(|| invalid("número de pull request inválido"))?;
    let branch = value["head"]["ref"].as_str().filter(|s| pr::valid_ref_name(s))
        .ok_or_else(|| invalid("branch do pull request inválida"))?;
    let commit = value["head"]["sha"].as_str().filter(|s| pr::valid_sha(s, 40))
        .ok_or_else(|| invalid("commit do pull request inválido"))?;
    Ok(TaskPull {
        url: format!("https://github.com/{full}/pull/{number}"),
        number,
        owner: owner.into(),
        repo: repo.into(),
        branch: branch.into(),
        linked: true,
        commit: commit.into(),
        base: None,
        state: PublishedState::Open,
        checks: None,
        published_at: Utc::now(),
        checked_at: None,
    })
}

async fn by_number(gh: &Path, owner: &str, repo: &str, number: u32) -> Result<TaskPull> {
    let json = github_json(gh, &["api", &format!("repos/{owner}/{repo}/pulls/{number}")]).await?;
    let pull = open_pull(&json, owner, repo)?;
    if pull.number != number {
        return Err(invalid("o GitHub devolveu outro pull request"));
    }
    Ok(pull)
}

async fn candidates(gh: &Path, task: &Task, wt: &TaskWorktree, owner: &str, repo: &str) -> Result<Vec<TaskPull>> {
    let generated = task_pull::branch_name(task);
    let mut branches = vec![wt.branch.as_str()];
    if generated != wt.branch {
        branches.push(&generated);
    }
    let mut found = Vec::new();
    for branch in branches {
        let json = github_json(gh, &[
            "api", &format!("repos/{owner}/{repo}/pulls"), "--method", "GET",
            "-f", "state=open", "-f", &format!("head={owner}:{branch}"),
        ]).await?;
        for value in json.as_array().ok_or_else(|| invalid("lista de pull requests inválida"))? {
            let pull = open_pull(value, owner, repo)?;
            if pull.branch == branch {
                found.push(pull);
            }
        }
    }
    Ok(found)
}

impl Manager {
    async fn link_context(&self, id: Uuid) -> Result<(Task, TaskWorktree, String, String)> {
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
            let (owner, repo) = github_of(&wt)?;
            Ok((task, wt, owner, repo))
        }).await
    }

    /// Consulta sem gravar. A escolha do vínculo é do usuário, inclusive quando há vários destinos.
    pub async fn find_task_pulls(&self, id: Uuid) -> Result<Vec<TaskPull>> {
        let (task, wt, owner, repo) = self.link_context(id).await?;
        candidates(&self.bot_gh(), &task, &wt, &owner, &repo).await
    }

    /// Vincula sem publicar. Revalida o PR no GitHub e o estado local depois da consulta.
    pub async fn link_task_pull(&self, id: Uuid, input: &str) -> Result<Task> {
        let (snapshot, _, owner, repo) = self.link_context(id).await?;
        let input = input.trim();
        let number = match input.strip_prefix('#').unwrap_or(input).parse::<u32>() {
            Ok(n) if n > 0 => n,
            _ => {
                let reference = pr::parse_url(input).map_err(invalid)?;
                if !reference.owner.eq_ignore_ascii_case(&owner) || !reference.repo.eq_ignore_ascii_case(&repo) {
                    return Err(invalid("o pull request pertence a outro repositório"));
                }
                reference.number
            }
        };
        let pull = by_number(&self.bot_gh(), &owner, &repo, number).await?;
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
        let (claimed, result) = self.publish_held(id, rebuild).await;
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
    async fn publish_held(&self, id: Uuid, rebuild: bool) -> (bool, Result<Task>) {
        let mgr = self.clone();
        let claimed = blocking_op(move || {
            let (task, wt, busy) = mgr.hold_worktree(id)?;
            // A worktree segue ocupada até a publicação estar gravada: quem a solta é o `Held`.
            std::mem::forget(busy);
            Ok((task, wt, Held { mgr: mgr.clone(), id }))
        })
        .await;
        match claimed {
            Ok((task, wt, held)) => (true, self.publish_claimed(task, wt, held, rebuild).await),
            Err(e) => (false, Err(e)),
        }
    }

    async fn publish_claimed(&self, task: Task, wt: TaskWorktree, held: Held, rebuild: bool) -> Result<Task> {
        let id = task.id;
        let (task, wt, start, files, held) = blocking_op(move || {
            if task.pull.as_ref().is_some_and(|pull| pull.state != PublishedState::Open) {
                return Err(conflict("o pull request desta tarefa já foi encerrado no GitHub"));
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
            Ok((task, wt, start.to_string(), files, held))
        })
        .await?;

        let (owner, repo) = github_of(&wt)?;
        let previous = task.pull.clone();
        let branch = previous.as_ref().map_or_else(|| task_pull::branch_name(&task), |pull| pull.branch.clone());
        let gh = self.bot_gh();
        // Também cobre a publicação pelo menu e a corrida entre abrir o painel e clicar.
        let moved = if let Some(pull) = &previous {
            if !pull.owner.eq_ignore_ascii_case(&owner) || !pull.repo.eq_ignore_ascii_case(&repo) {
                return Err(conflict("o remote da tarefa mudou desde o vínculo"));
            }
            let current = by_number(&gh, &owner, &repo, pull.number).await?;
            if current.branch != branch {
                return Err(conflict("a branch do pull request mudou no GitHub"));
            }
            (current.commit != pull.commit).then_some(current.commit)
        } else {
            if let Some(pull) = candidates(&gh, &task, &wt, &owner, &repo).await?.first() {
                return Err(conflict(format!("já existe o pull request #{}. Vincule-o no painel da tarefa", pull.number)));
            }
            None
        };
        if let Some(head) = &moved
            && !rebuild
        {
            return Err(ManagerError::PublishWarn(format!(
                "o branch {branch} de {owner}/{repo} tem commits que não saíram daqui (@{}). Refazer o branch publica o \
                 trabalho da worktree de novo e tira esses commits do pull request.",
                pr::clip_chars(head, 7)
            )));
        }
        // O PR só vinculado não tem base guardada: o commit dele está no histórico da worktree, conferido acima.
        let rebased = previous.as_ref().is_some_and(|pull| !pull.linked && pull.base.as_ref().unwrap_or(&wt.base) != &start);
        if rebased && !rebuild {
            return Err(ManagerError::PublishWarn(format!(
                "a worktree passou a partir de outro commit (@{}) desde a última publicação. Refazer o branch {branch} de \
                 {owner}/{repo} publica o trabalho a partir dele e tira do pull request os commits publicados antes.",
                pr::clip_chars(&start, 7)
            )));
        }
        // Refeito, o branch volta a partir do commit de partida da worktree, como na primeira publicação.
        let rebuild = moved.is_some() || rebased;
        let parent = previous.as_ref().filter(|_| !rebuild).map_or(start.as_str(), |pull| pull.commit.as_str());
        let published = publish::publish_to(&gh, previous.as_ref().map(|p| p.number), &PublishRequest {
            owner: &owner,
            repo: &repo,
            branch: &branch,
            title: &task_pull::title(&task),
            message: &task_pull::commit_message(&task),
            body: &task_pull::body(&task),
            files: &files,
            expected_head: moved.as_deref().or_else(|| previous.as_ref().map(|pull| pull.commit.as_str())),
            onto: Onto { tree_of: &start, parent, rebuild },
        })
        .await
        .map_err(|e| match e {
            PublishError::Stale(message) => conflict(message),
            PublishError::Other(e) => invalid(clip(&format!("não deu para publicar em {owner}/{repo}: {e:#}"), MAX_REASON)),
        })?;
        let commit = published.commit.clone().ok_or_else(|| invalid("a publicação não devolveu o commit"))?;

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
                    owner,
                    repo,
                    branch: published.branch,
                    commit,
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

    /// Consulta o estado e os checks do pull request da tarefa no GitHub e grava o que mudou.
    pub async fn refresh_task_pull(&self, id: Uuid) -> Result<Task> {
        let mgr = self.clone();
        let task = blocking_op(move || mgr.get_task(id)).await?;
        let pull = task.pull.clone().ok_or_else(|| invalid("a tarefa não tem pull request"))?;
        let gh = self.bot_gh();
        let repo = format!("{}/{}", pull.owner, pull.repo);
        let number = pull.number.to_string();
        let args = ["pr", "view", number.as_str(), "--repo", repo.as_str(), "--json", "state,statusCheckRollup"];
        let view = github_json(&gh, &args).await?;
        let (state, checks) = task_pull::parse_view(&view).map_err(invalid)?;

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
            let changed = current.state != state || current.checks.as_ref() != Some(&checks);
            current.state = state;
            current.checks = Some(checks);
            current.checked_at = Some(Utc::now());
            if changed {
                mgr.inner.store.save_task_state(&mut task)?;
                mgr.publish(BusMessage::TaskUpdated(task.clone()));
            }
            Ok(task)
        })
        .await
    }

    /// Consulta o CI e manda ao agent, na conversa da tarefa, os checks que falharam.
    pub async fn fix_task_pull(&self, id: Uuid) -> Result<Task> {
        let task = self.refresh_task_pull(id).await?;
        let pull = task.pull.as_ref().ok_or_else(|| invalid("a tarefa não tem pull request"))?;
        if pull.state != PublishedState::Open {
            return Err(conflict("o pull request desta tarefa já foi encerrado no GitHub"));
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
