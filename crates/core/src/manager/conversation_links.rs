//! Os pull requests e as issues ligados à conversa (ADR 0069): achar no fim do turno, consultar o estado e
//! gravar. O que conta como vínculo está em [`crate::conversation_links`].
//!
//! # Regras
//!
//! - **Só lê do provedor**: nada aqui comenta, fecha ou publica, nem muda o item de origem
//!   (`TaskSpec::source`) ou o PR da worktree (`Task::pull`).
//! - **A lista é gravada só por [`crate::Store::update_task`]** (está em `UserFields`): o `Runner` pode estar gravando o
//!   andamento ao mesmo tempo.
//! - **A detecção relê a conversa** e é repetível: não há cursor a perder, e a conversa antiga ganha os vínculos no
//!   próximo turno. A consulta ao banco já traz só os eventos que podem ter um.
//! - **Falha do provedor não apaga nada**: o vínculo fica como estava.
//! - **A consulta não segura o `Manager`** (só um `Weak`): o banco fecha sem esperar o provedor.
//! - `AV_CONVERSATION_LINKS=0` desliga a detecção e a vigia; ligar e tirar pelo app continua valendo.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use chrono::{Duration, Utc};
use uuid::Uuid;

use super::{Inner, Manager, ManagerError, Result, blocking_op};
use crate::bots::PublishedState;
use crate::conversation_links::{self, ConversationLink, LinkOrigin, LinkKey, LinkView};
use crate::providers::pulls::{self, RepoId};
use crate::providers::rules::FoundLink;
use crate::providers::{Capability, LinkKind, Providers};
use crate::model::{BusMessage, PullChecks, Task, pull_moves};

/// Quantas consultas uma tarefa ou uma volta da vigia faz.
const MAX_VIEWS: usize = 30;
/// A vigia só acompanha conversas com atividade nestes dias. Também é o que encerra a consulta de um check que nunca termina.
pub(super) const WATCH_DAYS: i64 = 7;

/// Por quanto tempo um pull request sem check nenhum conta como andando: o provedor só os registra um pouco depois do envio.
pub(super) const CHECKS_START: Duration = Duration::minutes(15);

/// O que uma volta da vigia consulta além dos pull requests com um check rodando, que vão em todas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PullRound {
    /// Os pull requests abertos com o CI parado: mudam quando alguém os revisa, mescla ou envia um commit.
    pub settled: bool,
    pub issues: bool,
}

impl PullRound {
    pub const ALL: Self = Self { settled: true, issues: true };

    fn reads(self, link: &ConversationLink, sent_lately: bool) -> bool {
        match link.kind {
            LinkKind::Issue => self.issues,
            LinkKind::Pull => self.settled || runs(link.checks.as_ref(), sent_lately),
        }
    }
}

/// Um check ainda roda, ninguém leu os checks ainda, ou nenhum apareceu e o último envio é recente ([`CHECKS_START`]).
pub(super) fn runs(checks: Option<&PullChecks>, sent_lately: bool) -> bool {
    checks.is_none_or(|checks| checks.pending > 0 || (sent_lately && checks.passed + checks.failed == 0))
}

/// Se o daemon liga sozinho os PRs e as issues da conversa. `AV_CONVERSATION_LINKS=0` desliga.
pub fn links_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| enabled_by(|name| std::env::var(name).ok()))
}

/// [`links_enabled`] sobre qualquer fonte de variáveis (os testes não mexem no ambiente do processo).
fn enabled_by(get: impl Fn(&str) -> Option<String>) -> bool {
    get("AV_CONVERSATION_LINKS").filter(|v| !v.trim().is_empty()).is_none_or(|v| v.trim() != "0")
}

impl Manager {
    /// Depois de um turno: grava os vínculos novos e consulta o estado em segundo plano, sem segurar o fim dele.
    pub(super) fn links_after_turn(&self, id: Uuid) {
        if !links_enabled() || self.stopping() {
            return;
        }
        let pending = match self.collect_links(id) {
            Ok(pending) => pending,
            Err(e) => return tracing::debug!(task = %id, "vínculos não atualizados: {e}"),
        };
        if let (false, Ok(runtime)) = (pending.is_empty(), tokio::runtime::Handle::try_current()) {
            let (mgr, providers) = (Arc::downgrade(&self.inner), self.inner.providers.clone());
            runtime.spawn(async move {
                if let Err(e) = refresh(&mgr, &providers, id, pending).await {
                    tracing::debug!(task = %id, "estado dos vínculos não atualizado: {e}");
                }
            });
        }
    }

    /// Grava o que a conversa ganhou e devolve o que falta consultar.
    fn collect_links(&self, id: Uuid) -> Result<Vec<ConversationLink>> {
        let events = self.inner.store.events_with_links(id)?;
        if events.is_empty() {
            return Ok(Vec::new());
        }
        let found = conversation_links::detect(events.iter().map(|e| &e.kind));
        let task = self.change_links(id, |links| {
            let mut changed = false;
            for link in found {
                changed |= conversation_links::merge(links, link);
            }
            changed
        })?;
        // Mesclado com os checks terminados não muda mais; o resto pode ter mudado no turno.
        let moving = task.links.iter().any(|l| !l.hidden && (l.state != Some(PublishedState::Merged) || watched(l)));
        Ok(if moving { shown(&task) } else { Vec::new() })
    }

    fn change_links(&self, id: Uuid, change: impl FnOnce(&mut Vec<ConversationLink>) -> bool) -> Result<Task> {
        let (task, changed) = self.inner.store.update_task(id, |task| change(&mut task.links))?.ok_or(ManagerError::NotFound(id))?;
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        Ok(task)
    }

    async fn save_link_views(&self, id: Uuid, views: HashMap<LinkKey, LinkView>) -> Result<Task> {
        let mgr = self.clone();
        blocking_op(move || {
            mgr.change_links(id, |links| {
                let mut changed = false;
                let mut closes = Vec::new();
                for link in links.iter_mut().filter(|l| !l.hidden) {
                    if let Some(view) = views.get(&link.key()) {
                        changed |= conversation_links::apply(link, view);
                        closes.extend(view.closes.iter().cloned());
                    }
                }
                closes.into_iter().fold(changed, |changed, issue| conversation_links::merge(links, issue) || changed)
            })
        })
        .await
    }

    /// Consulta agora o estado de cada vínculo da tarefa, e o das issues que os PRs dela fecham. Erro só se nenhuma
    /// consulta respondeu.
    pub async fn refresh_links(&self, id: Uuid) -> Result<Task> {
        let mgr = self.clone();
        let task = blocking_op(move || mgr.get_task(id)).await?;
        refresh(&Arc::downgrade(&self.inner), &self.inner.providers, id, shown(&task)).await?;
        let mgr = self.clone();
        blocking_op(move || mgr.get_task(id)).await
    }

    /// O usuário tira um vínculo da lista, pelo que ele é: o plugin que sabe o endereço pode nem existir mais.
    pub fn hide_link(&self, id: Uuid, kind: LinkKind, host: &str, owner: &str, repo: &str, number: u32) -> Result<Task> {
        let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        self.change_links(id, |links| {
            let found = links.iter_mut().find(|l| !l.hidden && l.kind == kind && l.number == number && same(&l.host, host) && same(&l.owner, owner) && same(&l.repo, repo));
            found.map(|link| link.hidden = true).is_some()
        })
    }

    /// O usuário liga (`linked`) ou tira um PR ou issue da conversa, pelo endereço.
    pub fn set_link(&self, id: Uuid, url: &str, linked: bool) -> Result<Task> {
        let link = match conversation_links::links_in(url, LinkOrigin::Added).as_slice() {
            [link] => link.clone(),
            _ => return Err(ManagerError::Invalid("use o endereço de um pull request ou de uma issue de um provedor ligado".into())),
        };
        let mut full = false;
        let task = self.change_links(id, |links| {
            match links.iter_mut().find(|l| l.key() == link.key()) {
                Some(known) if known.hidden == linked => known.hidden = !linked,
                Some(_) => return false,
                None if !linked => return false,
                None => {
                    // Os que ele tirou dão lugar ao que ele pede agora.
                    if links.len() >= conversation_links::MAX_LINKS
                        && let Some(at) = links.iter().position(|l| l.hidden)
                    {
                        links.remove(at);
                    }
                    full = !conversation_links::merge(links, link);
                    return !full;
                }
            }
            true
        })?;
        if full {
            return Err(ManagerError::Invalid(format!("uma conversa guarda até {} pull requests e issues", conversation_links::MAX_LINKS)));
        }
        Ok(task)
    }

    /// Uma volta da vigia: consulta os vínculos abertos das conversas recentes que cabem em `round`, e os mesclados com o CI rodando, uma
    /// vez cada um mesmo que esteja em várias.
    pub async fn watch_links(&self, round: PullRound) -> Result<()> {
        if !links_enabled() {
            return Ok(());
        }
        let mgr = self.clone();
        let tasks = blocking_op(move || Ok(mgr.inner.store.tasks_with_links(Utc::now() - Duration::days(WATCH_DAYS))?)).await?;
        let open = |link: &&ConversationLink| !link.hidden && watched(link);
        let start = Utc::now() - CHECKS_START;
        let mut links: Vec<ConversationLink> = Vec::new();
        for task in &tasks {
            // Quem abre o pull request ou envia um commit é o turno da conversa.
            let sent_lately = task.active_since(start);
            for link in task.links.iter().filter(open).filter(|link| round.reads(link, sent_lately)) {
                if links.len() < MAX_VIEWS && !links.iter().any(|l| l.key() == link.key()) {
                    links.push(link.clone());
                }
            }
        }
        let (views, _) = view_links(&Arc::downgrade(&self.inner), &self.inner.providers, links).await;
        for task in tasks {
            let mine: HashMap<_, _> = task.links.iter().filter(open)
                .filter_map(|l| views.get(&l.key()).map(|view| (l.key(), view.clone()))).collect();
            if !mine.is_empty() {
                self.save_link_views(task.id, mine).await?;
            }
        }
        Ok(())
    }
}

/// O estado conhecido ainda vai mudar sozinho.
fn watched(link: &ConversationLink) -> bool {
    link.state.is_some_and(|state| pull_moves(state, link.checks.as_ref()))
}

fn shown(task: &Task) -> Vec<ConversationLink> {
    task.links.iter().filter(|l| !l.hidden).cloned().collect()
}

/// Consulta `pending` e grava. Só segura o `Manager` para gravar: o provedor pode demorar, e o daemon pode fechar no meio.
async fn refresh(mgr: &Weak<Inner>, providers: &Providers, id: Uuid, mut pending: Vec<ConversationLink>) -> Result<()> {
    let mut asked = HashSet::new();
    // A segunda volta é a das issues que a primeira trouxe.
    for round in 0..2 {
        asked.extend(pending.iter().map(ConversationLink::key));
        let (views, failed) = view_links(mgr, providers, pending).await;
        if views.is_empty() {
            return match failed {
                Some(e) if round == 0 => Err(e),
                _ => Ok(()),
            };
        }
        let Some(inner) = mgr.upgrade() else { return Ok(()) };
        let task = Manager { inner }.save_link_views(id, views).await?;
        pending = shown(&task).into_iter().filter(|l| !asked.contains(&l.key())).collect();
    }
    Ok(())
}

async fn view_link(providers: &Providers, link: &ConversationLink) -> Result<LinkView> {
    let repo = link.repo_id();
    let failed = |e: crate::integrations::IntegrationError| ManagerError::Invalid(e.to_string());
    if link.kind == LinkKind::Issue {
        let (title, state) = pulls::issue(providers, &repo, link.number).await.map_err(failed)?;
        return Ok(LinkView { title, state, checks: None, branch: None, standing: None, size: None, closes: Vec::new() });
    }
    let found = pulls::view(providers, Capability::Links, &repo, link.number).await.map_err(failed)?;
    let closes = found.closes.into_iter().map(|(repo, number)| {
        let RepoId { provider, host, owner, repo } = repo;
        let issue = FoundLink { provider, kind: LinkKind::Issue, host, owner, repo, number };
        ConversationLink { closed_by: Some(link.number), ..ConversationLink::new(issue, LinkOrigin::Closes) }
    });
    Ok(LinkView { title: found.title, state: found.state, checks: found.checks, branch: Some(found.branch), standing: found.standing, size: found.size, closes: closes.collect() })
}

/// Consulta `links` e devolve o que respondeu, com o erro da última que falhou. Para quando o daemon está fechando.
async fn view_links(mgr: &Weak<Inner>, providers: &Providers, links: Vec<ConversationLink>) -> (HashMap<LinkKey, LinkView>, Option<ManagerError>) {
    let (mut views, mut failed) = (HashMap::new(), None);
    for link in links.into_iter().take(MAX_VIEWS) {
        if mgr.upgrade().is_none_or(|inner| Manager { inner }.stopping()) {
            break;
        }
        match view_link(providers, &link).await {
            Ok(view) => drop(views.insert(link.key(), view)),
            Err(e) => {
                tracing::debug!(repo = %link.full_repo(), number = link.number, "vínculo não consultado: {e}");
                failed = Some(e);
            }
        }
    }
    (views, failed)
}

#[cfg(test)]
mod tests {
    use super::{enabled_by, runs};
    use crate::model::PullChecks;

    #[test]
    fn sem_check_nenhum_o_envio_recente_conta_como_ci_que_vai_comecar() {
        let checks = |passed, failed, pending| PullChecks { passed, failed, pending, failing: Vec::new() };
        assert!(runs(None, false), "ninguém leu ainda");
        assert!(runs(Some(&checks(1, 1, 1)), false));
        assert!(runs(Some(&checks(0, 0, 0)), true));
        // Um repositório sem CI nunca tem check: passado o começo, é um pull request parado como os outros.
        assert!(!runs(Some(&checks(0, 0, 0)), false));
        assert!(!runs(Some(&checks(1, 0, 0)), true) && !runs(Some(&checks(0, 1, 0)), true));
    }

    #[test]
    fn a_deteccao_obedece_variavel_de_ambiente() {
        let on = |vars: &[(&str, &str)]| enabled_by(|name| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| (*v).into()));
        assert!(on(&[]) && on(&[("AV_CONVERSATION_LINKS", "1")]) && on(&[("AV_CONVERSATION_LINKS", "")]));
        assert!(!on(&[("AV_CONVERSATION_LINKS", "0")]) && !on(&[("AV_CONVERSATION_LINKS", " 0 ")]));
    }
}
