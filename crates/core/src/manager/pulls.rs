//! O pull request de uma tarefa isolada (ADR 0038): publicar o trabalho da worktree, acompanhar o CI e levar as
//! falhas de volta ao agent.
//!
//! # Regras
//!
//! - **Publicar é sempre um pedido do usuário** ([`Manager::publish_task`]): nada aqui roda sozinho, e o agent
//!   não tem ferramenta para isso. Atualizar o PR depois de mais um turno é o mesmo pedido de novo.
//! - **Sem `git push`** (ADR 0004 e 0033): o commit nasce pela API de dados do Git, pelo `gh` já logado
//!   (`docbot::publish`), com o que a worktree mudou desde o commit de partida. Esse commit precisa estar no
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
//!   esses commits saem dele.
//! - **O texto que vai ao GitHub passa pelo filtro de segredos** (`journal::redact`, em `task_pull`).
//! - **A consulta do CI só grava com a tarefa parada** ([`Manager::refresh_task_pull`]): um turno em andamento
//!   grava a tarefa no fim e apagaria o que a consulta escreveu; nesse caso ela devolve a tarefa como está, e a
//!   próxima consulta grava.
//! - **Levar as falhas ao agent** ([`Manager::fix_task_pull`]) é uma mensagem comum do usuário na conversa, com os
//!   checks que falharam e o endereço de cada um (`task_pull::failures_message`).

use std::path::Path;

use chrono::Utc;
use uuid::Uuid;

use crate::docbot::publish::{self, Onto, PublishError, PublishRequest};
use crate::docbot::{PublishedState, pr};
use crate::integrations::{self, Remote};
use crate::model::{BusMessage, Task, TaskPull, TaskWorktree};
use crate::task_pull;

use super::docbot::{clip, conflict};
use super::{Manager, ManagerError, MessageOptions, Result, blocking_op};

/// Tamanho da resposta de `gh pr view` com os checks.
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
        Ok(Some(Remote::Github { host, owner, repo })) if host.eq_ignore_ascii_case("github.com") => Ok((owner, repo)),
        Ok(_) => Err(invalid("o repositório da tarefa não tem remote no github.com")),
        Err(e) => Err(invalid(clip(&format!("não deu para ler o remote do repositório: {e:#}"), MAX_REASON))),
    }
}

impl Manager {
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
        let (task, wt, files, held) = blocking_op(move || {
            if task.pull.as_ref().is_some_and(|pull| pull.state != PublishedState::Open) {
                return Err(conflict("o pull request desta tarefa já foi encerrado no GitHub"));
            }
            let files = publish::changed_files(&wt).map_err(|e| match e {
                PublishError::Stale(message) => conflict(message),
                PublishError::Other(e) => invalid(clip(&format!("não deu para ler as mudanças da worktree: {e:#}"), MAX_REASON)),
            })?;
            if files.is_empty() {
                return Err(invalid("a tarefa não mudou nenhum arquivo"));
            }
            Ok((task, wt, files, held))
        })
        .await?;

        let (owner, repo) = github_of(&wt)?;
        let previous = task.pull.clone();
        let branch = previous.as_ref().map_or_else(|| task_pull::branch_name(&task), |pull| pull.branch.clone());
        let gh = self.docbot_gh();
        // O branch ainda está no commit que o daemon publicou? Se não der para ler (branch apagado, sem rede), a
        // publicação segue e responde por si.
        let moved = match &previous {
            Some(pull) => pr::remote_head(&gh, &owner, &repo, &branch).await.ok().filter(|head| !head.eq_ignore_ascii_case(&pull.commit)),
            None => None,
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
        // Refeito, o branch volta a partir do commit de partida da worktree, como na primeira publicação.
        let rebuild = moved.is_some();
        let parent = previous.as_ref().filter(|_| !rebuild).map_or(wt.base.as_str(), |pull| pull.commit.as_str());
        let published = publish::publish(&gh, &PublishRequest {
            owner: &owner,
            repo: &repo,
            branch: &branch,
            title: &task_pull::title(&task),
            message: &task_pull::commit_message(&task),
            body: &task_pull::body(&task),
            files: &files,
            expected_head: previous.as_ref().filter(|_| !rebuild).map(|pull| pull.commit.as_str()),
            onto: Some(Onto { tree_of: &wt.base, parent, rebuild }),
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
                task.pull = Some(TaskPull {
                    url: published.url,
                    number: published.number,
                    owner,
                    repo,
                    branch: published.branch,
                    commit,
                    state: PublishedState::Open,
                    // Commit novo: os checks dele ainda vão rodar.
                    checks: None,
                    published_at: previous.map_or(now, |pull| pull.published_at),
                    checked_at: None,
                });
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
        let gh = self.docbot_gh();
        let repo = format!("{}/{}", pull.owner, pull.repo);
        let number = pull.number.to_string();
        let args = ["pr", "view", number.as_str(), "--repo", repo.as_str(), "--json", "state,statusCheckRollup"];
        let (stdout, truncated) = pr::run_gh_input(&gh, &args, None, VIEW_BYTES)
            .await
            .map_err(|e| invalid(clip(&format!("não deu para consultar o pull request: {e:#}"), MAX_REASON)))?;
        if truncated {
            return Err(invalid("a resposta do gh sobre o pull request é grande demais"));
        }
        let view: serde_json::Value = serde_json::from_slice(&stdout).map_err(|e| invalid(format!("resposta do gh fora do formato: {e}")))?;
        let (state, checks) = task_pull::parse_view(&view).map_err(invalid)?;

        let mgr = self.clone();
        blocking_op(move || {
            let _claim = mgr.inner.claims.lock(id);
            let mut task = mgr.get_task(id)?;
            // Com um turno em andamento, quem grava a tarefa no fim é o `Runner`: a próxima consulta grava.
            if !task.status.is_idle() || mgr.engaged(id) {
                return Ok(task);
            }
            let Some(current) = task.pull.as_mut().filter(|current| current.commit == pull.commit) else {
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
