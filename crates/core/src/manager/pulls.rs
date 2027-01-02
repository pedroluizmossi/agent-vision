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
//!   descartar, e a conversa segue aberta para as correções. Com o PR mesclado, a worktree é encerrada sozinha só se
//!   todo o trabalho dela está comprovadamente nele (`manager/delivered.rs`, ADR 0121); senão, quem a encerra é o usuário.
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
//! - **O texto de um PR aberto só muda a pedido, e nunca por cima do que alguém editou no serviço.** Atualizar sem texto
//!   não toca nele. Com texto, quem revisou diz o que viu ([`Manager::edit_task_pull`]); quem não viu (o assistente, a
//!   rota de publicar) só troca o que saiu daqui e ninguém mexeu (`TaskPull.text`). O provedor compara de novo na hora.
//! - **A consulta do CI só grava com a tarefa parada** ([`Manager::refresh_task_pull`]): um turno em andamento
//!   grava a tarefa no fim e apagaria o que a consulta escreveu; nesse caso ela devolve a tarefa como está, e a
//!   próxima consulta grava.
//! - **Levar as falhas ao agent** ([`Manager::fix_task_pull`]) é uma mensagem comum do usuário na conversa, com os
//!   checks que falharam e o endereço de cada um (`task_pull::failures_message`).

use std::path::Path;

use chrono::{Duration, Utc};
use uuid::Uuid;

use crate::bots::PublishedState;
use crate::bots::publish::{self, PublishError};
use crate::integrations::IntegrationError;
use crate::model::{BusMessage, Task, TaskPull, TaskWorktree};
use crate::providers::pulls::{self, Publish, PullView, PullWords, RepoId};
use crate::providers::rules::{link_url, parse_link};
use crate::providers::{Capability, LinkKind, Providers};
use crate::store::off_runtime;
use crate::task_pull::{self, PullDraft, PullText};

use super::bot_registry::{clip, conflict, repo_offering};
use super::conversation_links::{CHECKS_START, PullRound, runs};
use super::remote_inbox::Allowed;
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
        text: None,
        commit: found.commit,
        base: None,
        state: PublishedState::Open,
        checks: None,
        standing: None,
        size: None,
        title: found.title,
        published_at: Utc::now(),
        checked_at: None,
    })
}

fn repo_of(pull: &TaskPull) -> RepoId {
    RepoId { provider: pull.provider.clone(), host: pull.host.clone(), owner: pull.owner.clone(), repo: pull.repo.clone() }
}

/// O provedor precisa saber ler e trocar o texto: sem isso, o pedido para antes de publicar qualquer coisa.
fn editable(providers: &Providers, repo: &RepoId) -> Result<()> {
    match providers.get(&repo.provider) {
        Some(info) if info.pulls.edit_text => Ok(()),
        info => Err(invalid(format!(
            "{} não deixa trocar o título e a descrição de um pull request já aberto pelo agent-vision: edite no serviço",
            info.map_or_else(|| repo.provider.to_string(), |info| info.label)
        ))),
    }
}

/// O texto que está no PR ainda é o que saiu daqui por último?
fn untouched(pull: &TaskPull, current: &PullWords) -> Result<()> {
    if pull.text.as_deref() == Some(task_pull::fingerprint(&current.title, &current.body).as_str()) {
        return Ok(());
    }
    Err(conflict(format!(
        "o título ou a descrição do pull request #{} foi escrito ou editado no serviço, e nada foi publicado. Revise o texto \
         em \"Editar título e descrição\", na tarefa, ou atualize sem mandar título nem descrição",
        pull.number
    )))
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
        for pull in pulls::find(providers, repo, branch, false).await.map_err(failed)? {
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

    /// Como [`Self::publish_task`], com o título e a descrição escritos por quem pediu. O título vai também no commit. Num PR
    /// já aberto, o texto só é trocado se ninguém o editou no serviço.
    pub async fn publish_task_with(&self, id: Uuid, rebuild: bool, given: PullText) -> Result<Task> {
        self.publish_task_if(id, rebuild, given, &super::remote_inbox::always()).await
    }

    /// [`Manager::publish_task_with`], se `allowed` ainda deixar logo antes de cada escrita no provedor.
    pub(super) async fn publish_task_if(&self, id: Uuid, rebuild: bool, given: PullText, allowed: &Allowed) -> Result<Task> {
        given.check().map_err(invalid)?;
        let (claimed, result) = self.publish_held(id, rebuild, given, allowed).await;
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
    async fn publish_held(&self, id: Uuid, rebuild: bool, given: PullText, allowed: &Allowed) -> (bool, Result<Task>) {
        let mgr = self.clone();
        let claimed = blocking_op(move || {
            let (task, wt, busy) = mgr.hold_worktree(id)?;
            // A worktree segue ocupada até a publicação estar gravada: quem a solta é o `Held`.
            std::mem::forget(busy);
            Ok((task, wt, Held { mgr: mgr.clone(), id }))
        })
        .await;
        match claimed {
            Ok((task, wt, held)) => (true, self.publish_claimed(task, wt, held, rebuild, given, allowed).await),
            Err(e) => (false, Err(e)),
        }
    }

    async fn publish_claimed(&self, task: Task, wt: TaskWorktree, held: Held, rebuild: bool, given: PullText, allowed: &Allowed) -> Result<Task> {
        let id = task.id;
        let mgr = self.clone();
        let (task, wt, start, files, subject, held) = blocking_op(move || {
            mgr.check_no_later(task.id)?;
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
            let subject = Self::commit_subject(&wt);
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
        // Antes de publicar: se alguém editou o texto lá, nada sai.
        let (seen, change) = match &previous {
            Some(pull) if !given.is_empty() => {
                editable(providers, &repo)?;
                let current = pulls::text(providers, &repo, pull.number).await.map_err(failed)?;
                let change = task_pull::changes(&given, &current);
                if !change.is_empty() {
                    untouched(pull, &current)?;
                }
                (current, change)
            }
            _ => Default::default(),
        };
        let title = task_pull::pull_title(&task, &given, subject.as_deref());
        let body = task_pull::pull_body(&task, &given);
        // Quem abre guarda o que mandou; quem atualiza, o que já estava guardado.
        let text = previous.as_ref().map_or_else(|| Some(task_pull::fingerprint(&title, &body)), |pull| pull.text.clone());
        // As consultas ao provedor demoram: a permissão pode ter saído durante elas.
        off_runtime(|| allowed())?;
        let published = pulls::publish(providers, &repo, Publish {
            number: previous.as_ref().map(|p| p.number),
            branch: &branch,
            title: &title,
            message: &task_pull::commit_message(&task, &title),
            body: &body,
            files,
            start: &start,
            base: wt.target.as_deref(),
            parent,
            expected: moved.as_deref().or_else(|| previous.as_ref().map(|pull| pull.commit.as_str())),
            rebuild,
        })
        .await
        .map_err(|e| match e {
            IntegrationError::Conflict(message) => conflict(message),
            e => invalid(clip(&format!("não deu para publicar em {full}: {e}"), MAX_REASON)),
        })?;

        let (mgr, number) = (self.clone(), published.number);
        let target = repo.clone();
        let saved = blocking_op(move || {
            let saved = {
                let _claim = mgr.inner.claims.lock(id);
                let mut task = mgr.get_task(id)?;
                let now = Utc::now();
                task.note_pull();
                task.pull = Some(TaskPull {
                    url: published.url,
                    number: published.number,
                    linked: false,
                    text,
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
                    standing: None,
                    size: None,
                    title: previous.as_ref().map_or_else(|| Some(title.clone()), |pull| pull.title.clone()),
                    published_at: previous.map_or(now, |pull| pull.published_at),
                    checked_at: None,
                });
                task.note_pull();
                mgr.inner.store.save_task_state(&mut task)?;
                mgr.publish(BusMessage::TaskUpdated(task.clone()));
                task
            };
            Ok((saved, held))
        })
        .await?;
        let (saved, held) = saved;
        if change.is_empty() {
            return Ok(saved);
        }
        // Os commits já saíram e estão gravados: uma falha aqui é só do texto, e a mensagem diz isso.
        let edited = match off_runtime(|| allowed()) {
            Ok(()) => self.change_text(id, &target, number, &change, &seen).await,
            Err(e) => Err(e),
        };
        drop(held);
        edited.map_err(|e| conflict(format!("as mudanças foram publicadas, mas o título e a descrição não: {e}")))
    }

    /// Troca o texto no serviço e guarda como ele ficou. Quem chama já conferiu que pode.
    async fn change_text(&self, id: Uuid, repo: &RepoId, number: u32, change: &PullText, seen: &PullWords) -> Result<Task> {
        let saved = pulls::edit(&self.inner.providers, repo, number, change.title.as_deref(), change.body.as_deref(), seen).await.map_err(failed)?;
        let mgr = self.clone();
        blocking_op(move || {
            let _claim = mgr.inner.claims.lock(id);
            let mut task = mgr.get_task(id)?;
            // Com um turno aberto nesse meio tempo, quem grava a tarefa é o `Runner`. O resumo fica o antigo, e a próxima
            // troca sem revisão é recusada: erra para o lado seguro.
            if !task.status.is_idle() || mgr.inner.running.lock().unwrap().contains_key(&id) {
                return Ok(task);
            }
            if let Some(pull) = task.pull.as_mut().filter(|pull| pull.number == number) {
                pull.text = Some(task_pull::fingerprint(&saved.title, &saved.body));
                pull.title = Some(saved.title);
                mgr.inner.store.save_task_state(&mut task)?;
                mgr.publish(BusMessage::TaskUpdated(task.clone()));
            }
            Ok(task)
        })
        .await
    }

    /// Os pull requests abertos (ou os mesclados) do repositório do projeto, os mexidos por último primeiro, sem os checks.
    pub async fn project_pulls(&self, project: Uuid, merged: bool) -> Result<Vec<PullView>> {
        let repo = self.pulls_repo(project).await?;
        pulls::list(&self.inner.providers, &repo, merged).await.map_err(failed)
    }

    /// Um pull request do repositório do projeto, com os checks do último commit.
    pub async fn project_pull(&self, project: Uuid, number: u32) -> Result<PullView> {
        let repo = self.pulls_repo(project).await?;
        pulls::view(&self.inner.providers, Capability::Pulls, &repo, number).await.map_err(failed)
    }

    /// [`Manager::project_pull`] com a descrição, se o provedor a lê.
    pub async fn project_pull_words(&self, project: Uuid, number: u32) -> Result<(PullView, Option<String>)> {
        let repo = self.pulls_repo(project).await?;
        let view = pulls::view(&self.inner.providers, Capability::Pulls, &repo, number).await.map_err(failed)?;
        let reads = self.inner.providers.get(&repo.provider).is_some_and(|info| info.pulls.edit_text);
        let words = if reads { pulls::text(&self.inner.providers, &repo, number).await.ok() } else { None };
        Ok((view, words.map(|words| words.body).filter(|body| !body.trim().is_empty())))
    }

    async fn pulls_repo(&self, project: Uuid) -> Result<RepoId> {
        let mgr = self.clone();
        blocking_op(move || super::bot_registry::pulls_of(&mgr.inner.providers, &mgr.project(project)?)).await
    }

    /// O título e a descrição para o usuário revisar: os que sairiam agora ou, com o PR aberto, os que estão no serviço. Só
    /// lê.
    pub async fn task_pull_draft(&self, id: Uuid) -> Result<PullDraft> {
        let mgr = self.clone();
        let (task, draft) = blocking_op(move || {
            let task = mgr.get_task(id)?;
            if task.pull.as_ref().is_some_and(|pull| pull.state == PublishedState::Open) {
                return Ok((task, None));
            }
            if !task.status.is_settled() || !task.has_open_worktree() {
                return Err(invalid("a tarefa precisa estar encerrada com a worktree ativa"));
            }
            let wt = task.worktree.as_ref().ok_or_else(|| invalid("tarefa sem worktree"))?;
            let repo = repo_offering(&mgr.inner.providers, Path::new(&wt.repo), Capability::Pulls)?;
            let places = mgr.inner.providers.get(&repo.provider).map(|info| info.pulls.templates).unwrap_or_default();
            let template = task_pull::template(Path::new(&wt.path), &places);
            let draft = PullDraft {
                number: None,
                title: task_pull::pull_title(&task, &PullText::default(), Self::commit_subject(wt).as_deref()),
                body: task_pull::draft_body(&task, template.as_deref()),
                template: template.is_some(),
                suggested: None,
            };
            Ok((task, Some(draft)))
        })
        .await?;
        if let Some(draft) = draft {
            return Ok(draft);
        }
        let pull = task.pull.as_ref().ok_or_else(|| invalid("a tarefa não tem pull request"))?;
        editable(&self.inner.providers, &repo_of(pull))?;
        let current = pulls::text(&self.inner.providers, &repo_of(pull), pull.number).await.map_err(failed)?;
        Ok(PullDraft { number: Some(pull.number), title: current.title, body: current.body, template: false, suggested: Some(task_pull::body(&task)) })
    }

    /// Troca o título e a descrição do PR aberto pelos que o usuário escreveu a partir de `seen`, o texto que ele viu. Se o
    /// do serviço já é outro, recusa. O que não vem fica como está, e nenhum commit sai.
    pub async fn edit_task_pull(&self, id: Uuid, given: PullText, seen: PullWords) -> Result<Task> {
        given.check().map_err(invalid)?;
        let mgr = self.clone();
        let task = blocking_op(move || {
            let task = mgr.get_task(id)?;
            if !task.status.is_settled() || mgr.engaged(id) { Err(ManagerError::Busy(id)) } else { Ok(task) }
        })
        .await?;
        let pull = task.pull.as_ref().ok_or_else(|| invalid("a tarefa não tem pull request"))?;
        if pull.state != PublishedState::Open {
            return Err(conflict("o pull request desta tarefa já foi encerrado"));
        }
        let repo = repo_of(pull);
        editable(&self.inner.providers, &repo)?;
        let change = task_pull::changes(&given, &seen);
        if change.is_empty() {
            return Ok(task);
        }
        self.change_text(id, &repo, pull.number, &change, &seen).await
    }

    /// O texto que um pedido de publicação levaria, para quem aprova ver o mesmo que sai: ao abrir, o título e a descrição
    /// inteiros; com o PR aberto, só o que o pedido troca. Devolve também o número do PR aberto.
    pub(super) fn pull_request_text(&self, task: &Task, given: PullText) -> Result<(Option<u32>, PullText)> {
        given.check().map_err(invalid)?;
        let body = given.body.as_deref().map(|text| task_pull::with_origin(task, text));
        if let Some(pull) = &task.pull {
            let title = given.title.is_some().then(|| task_pull::pull_title(task, &given, None));
            return Ok((Some(pull.number), PullText { title, body }));
        }
        let subject = task.worktree.as_ref().and_then(Self::commit_subject);
        let title = task_pull::pull_title(task, &given, subject.as_deref());
        Ok((None, PullText { title: Some(title), body: Some(body.unwrap_or_else(|| task_pull::body(task))) }))
    }

    /// O assunto do único commit do agent na worktree. É só um texto melhor para o título: sem ele, vale o da tarefa.
    fn commit_subject(wt: &TaskWorktree) -> Option<String> {
        crate::git::only_commit_subject(&wt.path, crate::git::start_point(wt).ok()?).ok()?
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
            let before = current.clone();
            current.state = state;
            if checks.is_some() {
                current.checks = checks;
            }
            current.standing = found.standing;
            // O que uma resposta não trouxe não deixou de existir.
            current.size = found.size.or(current.size);
            current.title = found.title.or(current.title.take());
            let changed = *current != before;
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

    /// As tarefas que a vigia do daemon consulta: com pull request aberto e a worktree de pé, ou com ele mesclado e o CI ainda
    /// rodando. Nesse caso a worktree pode já ter sido encerrada, e um check que nunca termina sai da vigia pelo tempo. Sem
    /// `round.settled`, só as que têm um check rodando, ou por aparecer.
    pub fn tasks_with_moving_pull(&self, round: PullRound) -> Result<Vec<Uuid>> {
        let mut tasks = self.inner.store.tasks_with_open_worktree()?;
        let start = Utc::now() - CHECKS_START;
        tasks.retain(|task| {
            task.pull.as_ref().is_some_and(|pull| {
                let sent_lately = pull.published_at >= start || task.active_since(start);
                pull.state == PublishedState::Open && (round.settled || runs(pull.checks.as_ref(), sent_lately))
            })
        });
        tasks.extend(self.inner.store.tasks_merged_with_running_checks(Utc::now() - Duration::days(super::conversation_links::WATCH_DAYS))?);
        Ok(tasks.into_iter().map(|task| task.id).collect())
    }
}
