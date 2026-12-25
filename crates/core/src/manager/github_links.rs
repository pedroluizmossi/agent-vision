//! Os pull requests e as issues do GitHub ligados à conversa (ADR 0069): achar no fim do turno, consultar o estado e
//! gravar. O que conta como vínculo está em [`crate::github_links`].
//!
//! # Regras
//!
//! - **Só lê do GitHub**, pelo `gh` já logado: nada aqui comenta, fecha ou publica, nem muda o item de origem
//!   (`TaskSpec::source`) ou o PR da worktree (`Task::pull`).
//! - **A lista é gravada só por [`crate::Store::update_task`]** (está em `UserFields`): o `Runner` pode estar gravando o
//!   andamento ao mesmo tempo.
//! - **A detecção relê a conversa** e é repetível: não há cursor a perder, e a conversa antiga ganha os vínculos no
//!   próximo turno. A consulta ao banco já traz só os eventos que podem ter um.
//! - **Falha do `gh` não apaga nada**: o vínculo fica como estava.
//! - `AV_GITHUB_LINKS=0` desliga a detecção e a vigia; ligar e tirar pelo app continua valendo.

use std::collections::HashMap;

use chrono::{Duration, Utc};
use uuid::Uuid;

use super::pulls::github_json;
use super::{Manager, ManagerError, Result, blocking_op};
use crate::bots::PublishedState;
use crate::github_links::{self, GithubLink, GithubLinkKind, GithubLinkOrigin, LinkKey, LinkView};
use crate::model::{BusMessage, Task};

/// Quantas consultas ao `gh` uma tarefa ou uma volta da vigia faz.
const MAX_VIEWS: usize = 30;
/// A vigia só acompanha conversas com atividade nestes dias.
const WATCH_DAYS: i64 = 7;

/// Se o daemon liga sozinho os PRs e as issues da conversa. `AV_GITHUB_LINKS=0` desliga.
pub fn github_links_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("AV_GITHUB_LINKS").map_or(true, |v| v.trim() != "0"))
}

impl Manager {
    /// Depois de um turno, sem segurar o fim dele: acha os vínculos novos e consulta o estado.
    pub(super) fn github_links_after_turn(&self, id: Uuid) {
        if !github_links_enabled() || self.stopping() {
            return;
        }
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let mgr = self.clone();
            runtime.spawn(async move {
                if let Err(e) = mgr.collect_github_links(id).await {
                    tracing::debug!(task = %id, "vínculos do GitHub não atualizados: {e}");
                }
            });
        }
    }

    async fn collect_github_links(&self, id: Uuid) -> Result<()> {
        let mgr = self.clone();
        let task = blocking_op(move || {
            let events = mgr.inner.store.events_about_github(id)?;
            let found = github_links::detect(events.iter().map(|e| &e.kind));
            mgr.change_github_links(id, |links| {
                let mut changed = false;
                for link in found {
                    changed |= github_links::merge(links, link);
                }
                changed
            })
        })
        .await?;
        // Mesclado não muda mais; o resto pode ter mudado no turno.
        if task.github_links.iter().any(|l| !l.hidden && l.state != Some(PublishedState::Merged)) {
            self.refresh_github_links(id).await?;
        }
        Ok(())
    }

    fn change_github_links(&self, id: Uuid, change: impl FnOnce(&mut Vec<GithubLink>) -> bool) -> Result<Task> {
        let (task, changed) = self.inner.store.update_task(id, |task| change(&mut task.github_links))?.ok_or(ManagerError::NotFound(id))?;
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        Ok(task)
    }

    async fn view_github_link(&self, link: &GithubLink) -> Result<LinkView> {
        let (command, fields) = match link.kind {
            GithubLinkKind::Pull => ("pr", "state,title,statusCheckRollup,closingIssuesReferences"),
            GithubLinkKind::Issue => ("issue", "state,title"),
        };
        let (number, repo) = (link.number.to_string(), link.full_repo());
        let json = github_json(&self.bot_gh(), &[command, "view", &number, "--repo", &repo, "--json", fields]).await?;
        github_links::parse_view(link, &json).map_err(ManagerError::Invalid)
    }

    /// Consulta `links` e devolve o que respondeu, com o erro da última que falhou.
    async fn view_github_links(&self, links: Vec<GithubLink>) -> (HashMap<LinkKey, LinkView>, Option<ManagerError>) {
        let (mut views, mut failed) = (HashMap::new(), None);
        for link in links.into_iter().take(MAX_VIEWS) {
            if self.stopping() {
                break;
            }
            match self.view_github_link(&link).await {
                Ok(view) => drop(views.insert(link.key(), view)),
                Err(e) => {
                    tracing::debug!(repo = %link.full_repo(), number = link.number, "vínculo do GitHub não consultado: {e}");
                    failed = Some(e);
                }
            }
        }
        (views, failed)
    }

    async fn save_github_views(&self, id: Uuid, views: HashMap<LinkKey, LinkView>) -> Result<Task> {
        let mgr = self.clone();
        blocking_op(move || {
            mgr.change_github_links(id, |links| {
                let mut changed = false;
                let mut closes = Vec::new();
                for link in links.iter_mut().filter(|l| !l.hidden) {
                    if let Some(view) = views.get(&link.key()) {
                        changed |= github_links::apply(link, view);
                        closes.extend(view.closes.iter().cloned());
                    }
                }
                closes.into_iter().fold(changed, |changed, issue| github_links::merge(links, issue) || changed)
            })
        })
        .await
    }

    /// Consulta agora o estado de cada vínculo da tarefa, e o das issues que os PRs dela fecham. Erro só se nenhuma
    /// consulta respondeu.
    pub async fn refresh_github_links(&self, id: Uuid) -> Result<Task> {
        let mgr = self.clone();
        let mut task = blocking_op(move || mgr.get_task(id)).await?;
        let mut pending: Vec<GithubLink> = task.github_links.iter().filter(|l| !l.hidden).cloned().collect();
        let mut asked = std::collections::HashSet::new();
        // A segunda volta é a das issues que a primeira trouxe.
        for round in 0..2 {
            asked.extend(pending.iter().map(GithubLink::key));
            let (views, failed) = self.view_github_links(pending).await;
            if views.is_empty() {
                match failed {
                    Some(e) if round == 0 => return Err(e),
                    _ => break,
                }
            }
            task = self.save_github_views(id, views).await?;
            pending = task.github_links.iter().filter(|l| !l.hidden && !asked.contains(&l.key())).cloned().collect();
        }
        Ok(task)
    }

    /// O usuário liga (`linked`) ou tira um PR ou issue da conversa, pelo endereço.
    pub fn set_github_link(&self, id: Uuid, url: &str, linked: bool) -> Result<Task> {
        let link = match github_links::links_in(url, GithubLinkOrigin::Added).as_slice() {
            [link] => link.clone(),
            _ => return Err(ManagerError::Invalid("use o endereço de um pull request ou de uma issue do github.com".into())),
        };
        let mut full = false;
        let task = self.change_github_links(id, |links| {
            match links.iter_mut().find(|l| l.key() == link.key()) {
                Some(known) if known.hidden == linked => known.hidden = !linked,
                Some(_) => return false,
                None if !linked => return false,
                None => {
                    // Os que ele tirou dão lugar ao que ele pede agora.
                    if links.len() >= github_links::MAX_LINKS
                        && let Some(at) = links.iter().position(|l| l.hidden)
                    {
                        links.remove(at);
                    }
                    full = !github_links::merge(links, link);
                    return !full;
                }
            }
            true
        })?;
        if full {
            return Err(ManagerError::Invalid(format!("uma conversa guarda até {} pull requests e issues", github_links::MAX_LINKS)));
        }
        Ok(task)
    }

    /// Uma volta da vigia: consulta os vínculos abertos das conversas recentes, uma vez cada um mesmo que esteja em várias.
    pub async fn watch_github_links(&self) -> Result<()> {
        if !github_links_enabled() {
            return Ok(());
        }
        let mgr = self.clone();
        let tasks = blocking_op(move || Ok(mgr.inner.store.tasks_with_github_links(Utc::now() - Duration::days(WATCH_DAYS))?)).await?;
        let open = |link: &&GithubLink| !link.hidden && link.state == Some(PublishedState::Open);
        let mut links: Vec<GithubLink> = Vec::new();
        for link in tasks.iter().flat_map(|t| t.github_links.iter().filter(open)) {
            if links.len() < MAX_VIEWS && !links.iter().any(|l| l.key() == link.key()) {
                links.push(link.clone());
            }
        }
        let (views, _) = self.view_github_links(links).await;
        for task in tasks {
            let mine: HashMap<_, _> = task.github_links.iter().filter(open)
                .filter_map(|l| views.get(&l.key()).map(|view| (l.key(), view.clone()))).collect();
            if !mine.is_empty() {
                self.save_github_views(task.id, mine).await?;
            }
        }
        Ok(())
    }
}
