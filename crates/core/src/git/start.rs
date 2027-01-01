//! O commit de onde o trabalho de uma tarefa isolada parte agora ([`start_point`]).
//!
//! `TaskWorktree.base` é o commit em que a worktree nasceu. Um `reset` ou um rebase põe a branch sobre outro commit, e
//! comparar com o antigo mostraria como da tarefa o que é só a diferença entre os dois. O diff, o texto original dos
//! arquivos e o pull request partem todos daqui.
//!
//! # Regras
//!
//! - **Esconder trabalho da tarefa é pior do que mostrar a mais, e não saber vira [`GitError::StartUnknown`].**
//! - Quem diz que a base mudou é o reflog do HEAD da worktree: comparar com outras branches não basta, porque o trabalho
//!   da tarefa também chega a elas (um merge à mão, um push).
//! - Um salto (`reset`, `checkout`, começo de um rebase) para um commit que já era da tarefa volta à base que valia ali.
//!   Para um commit do tronco ([`Walk::trunk`]), ele é a base nova.
//! - **Para um commit fora do tronco, ele nunca é a base**: pode ter trabalho da tarefa (a branch dela com um commit de
//!   outra pessoa, a de um subagente, a do pull request). Vale a mais nova entre as bases que a tarefa já teve e o ponto
//!   em que ele se separa do tronco ([`Walk::outside`]).
//! - O fast-forward só muda a base antes do primeiro commit da tarefa, e só para um commit do tronco.
//! - **A decisão é tomada uma vez**: o começo e o fim de cada turno gravam onde o HEAD estava e a base dali
//!   ([`mark_start`], `TaskWorktree.trail`), e só as linhas de depois dependem das branches de agora.
//! - O HEAD andou sem o reflog contar (linha apagada pelo `gc`, escrita desligada): a base continua se o tronco não se
//!   separa mais adiante; senão, não há como saber ([`Walk::gap`]).

use std::cell::LazyCell;
use std::collections::HashMap;
use std::ops::Deref;

use git2::{BranchType, Oid, Repository};

use super::GitError;
use crate::model::{StartMark, TaskWorktree, WorktreeState};

/// Quantos commits de uma vez só a leitura do histórico percorre atrás do que já conhece.
const MAX_CHAIN: usize = 5_000;
/// Pontos guardados por worktree. Um novo só entra quando o HEAD sai da linha em que estava.
const MAX_TRAIL: usize = 20;

/// Uma base e se o commit dela foi reescrito pela tarefa (`git commit --amend` antes do primeiro commit): ele sai do
/// histórico, mas a diferença até ele continua sendo o que a tarefa mudou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Start {
    commit: Oid,
    rewritten: bool,
}

/// O que uma linha do reflog fez com o HEAD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Foi para outro ponto do histórico.
    Jump,
    FastForward,
    Amend,
    /// Um commit, um merge ou qualquer outra coisa que segue de onde estava.
    Advance,
}

fn step(message: &str) -> Step {
    let (action, rest) = message.split_once(": ").unwrap_or((message, ""));
    let rebasing = action.starts_with("rebase") || action.starts_with("pull");
    if action == "reset" || action == "checkout" || (rebasing && rest.starts_with("checkout ")) {
        Step::Jump
    } else if (rebasing || action.starts_with("merge")) && rest == "Fast-forward" {
        Step::FastForward
    } else if action == "commit (amend)" {
        Step::Amend
    } else {
        Step::Advance
    }
}

/// De onde o trabalho da worktree parte. Aberta, pelo histórico atual; mesclada, o que foi gravado ao mesclar.
pub(crate) fn start_point(wt: &TaskWorktree) -> Result<Oid, GitError> {
    let base = Oid::from_str(&wt.base)?;
    match wt.state {
        WorktreeState::Active => Ok(follow(wt, base)?.0.commit),
        WorktreeState::Merged => {
            if wt.start_unknown {
                return Err(GitError::StartUnknown);
            }
            if let Some(start) = &wt.start {
                return Ok(Oid::from_str(start)?);
            }
            // Mesclada sem a base conferida: o reflog foi embora com a worktree.
            let commit = wt.commit.as_deref().ok_or_else(|| {
                GitError::Invalid("a tarefa foi mesclada sem registrar o commit".into())
            })?;
            let repo = Repository::open(&wt.repo)?;
            if contains(&repo, Oid::from_str(commit)?, base)? { Ok(base) } else { Err(GitError::StartUnknown) }
        }
        WorktreeState::Discarded => Err(GitError::Invalid("as mudanças desta tarefa foram descartadas".into())),
    }
}

/// Confere a base e a guarda em `wt.trail`, para as próximas leituras partirem daqui. Sem saber a base, o que estava
/// guardado fica: as linhas do reflog desde então ainda podem responder. Quem chama grava a tarefa.
pub(crate) fn mark_start(wt: &mut TaskWorktree) -> Result<Oid, GitError> {
    let (start, trail) = follow(wt, Oid::from_str(&wt.base)?)?;
    wt.trail = trail;
    Ok(start.commit)
}

/// Grava em `wt` a base que vale ao mesclar, ou que ela não era conhecida, antes de a worktree e o reflog dela saírem.
pub(crate) fn settle_start(wt: &mut TaskWorktree) {
    let start = start_point(wt);
    wt.start_unknown = start.is_err();
    wt.start = start.ok().map(|start| start.to_string());
}

/// `commit` está no histórico de `tip` (ou é ele).
fn contains(repo: &Repository, tip: Oid, commit: Oid) -> Result<bool, git2::Error> {
    Ok(tip == commit || repo.graph_descendant_of(tip, commit)?)
}

/// Refaz os passos do HEAD desde o último ponto guardado. Devolve a base e os pontos a guardar.
fn follow(wt: &TaskWorktree, base: Oid) -> Result<(Start, Vec<StartMark>), GitError> {
    let repo = Repository::open(&wt.path)?;
    let head = repo.head()?.peel_to_commit()?.id();
    let first = Start { commit: base, rewritten: false };
    let (mut at, mut start, mut since) = (base, first, None);
    if let Some(mark) = wt.trail.last() {
        at = Oid::from_str(&mark.head)?;
        start = Start { commit: Oid::from_str(&mark.start)?, rewritten: mark.rewritten };
        since = Some(mark.at);
    }

    let log = repo.reflog("HEAD").ok();
    let mut entries: Vec<_> = log.iter().flat_map(|log| log.iter().rev()).collect();
    if let Some(since) = since {
        // Sem a linha que levou até o ponto guardado (o commit em que a worktree nasceu não tem uma), vale a que saiu
        // dele e, por último, a hora, que um `GIT_COMMITTER_DATE` pode ter mudado.
        let next = entries.iter().rposition(|entry| entry.id_new() == at).map(|last| last + 1)
            .or_else(|| entries.iter().position(|entry| entry.id_old() == at));
        match next {
            Some(next) => drop(entries.drain(..next)),
            None => entries.retain(|entry| entry.committer().when().seconds() >= since),
        }
    }
    if entries.is_empty() && at == head && since.is_some() {
        return Ok((start, wt.trail.clone()));
    }

    let refs = LazyCell::new(|| Refs::read(&repo, wt));
    let mut walk = Walk { repo: &repo, refs: &refs, known: HashMap::from([(base, first)]), at, start: Some(start), left: Vec::new(), heads: Vec::new() };
    walk.remember(&wt.trail)?;
    for entry in &entries {
        if entry.id_old() != walk.at && !entry.id_old().is_zero() {
            walk.gap(entry.id_old())?;
        }
        if entry.id_new() != walk.at && !entry.id_new().is_zero() {
            walk.step(entry.id_new(), step(entry.message().ok().flatten().unwrap_or_default()))?;
        }
    }
    if walk.at != head {
        walk.gap(head)?;
    }

    let start = match walk.start {
        Some(start) if start.rewritten || contains(&repo, head, start.commit)? => start,
        // A base antiga ainda no histórico não diz se a branch passou a partir de outra mais nova.
        None if contains(&repo, head, base)? => return Err(GitError::StartUnknown),
        _ => Start { commit: refs.fork_point(&repo, &walk.trunk(), head)?.ok_or(GitError::StartUnknown)?, rewritten: false },
    };
    let mut trail = wt.trail.clone();
    trail.extend(walk.left.iter().map(|(head, start)| mark(*head, *start)));
    // Na mesma linha, o ponto novo toma o lugar do anterior.
    if trail.last().is_some_and(|last| last.start == start.commit.to_string() && last.rewritten == start.rewritten
        && Oid::from_str(&last.head).is_ok_and(|last| contains(&repo, head, last).unwrap_or(false)))
    {
        trail.pop();
    }
    trail.push(mark(head, start));
    trail.drain(..trail.len().saturating_sub(MAX_TRAIL));
    Ok((start, trail))
}

fn mark(head: Oid, start: Start) -> StartMark {
    StartMark {
        head: head.to_string(),
        start: start.commit.to_string(),
        rewritten: start.rewritten,
        at: chrono::Utc::now().timestamp(),
    }
}

/// O caminho do HEAD, com a base que valia em cada commit da tarefa.
struct Walk<'a, R> {
    repo: &'a Repository,
    /// Só lidas quando algum passo precisa delas.
    refs: &'a R,
    known: HashMap<Oid, Start>,
    at: Oid,
    /// `None`: o HEAD andou sem registro, e a base ficou em dúvida.
    start: Option<Start>,
    /// Onde o HEAD estava ao sair de cada linha, e a base dela.
    left: Vec<(Oid, Start)>,
    /// O fim das linhas já guardadas.
    heads: Vec<Oid>,
}

impl<R: Deref<Target = Refs>> Walk<'_, R> {
    /// Os commits da tarefa nas linhas já guardadas.
    fn remember(&mut self, trail: &[StartMark]) -> Result<(), GitError> {
        for mark in trail {
            let (head, commit) = (Oid::from_str(&mark.head)?, Oid::from_str(&mark.start)?);
            self.known.entry(commit).or_insert(Start { commit, rewritten: false });
            self.learn(head, Start { commit, rewritten: mark.rewritten });
            self.heads.push(head);
        }
        Ok(())
    }

    /// As pontas do tronco. As que podem ser a própria branch da tarefa (o projeto fez checkout dela) ficam de fora
    /// quando já têm um commit que é trabalho dela.
    fn trunk(&self) -> Vec<Oid> {
        let has_work = |tip: Oid| {
            // O commit pode não ter chegado aqui por um fetch: aí a ponta também não o tem.
            if self.refs.published.iter().any(|commit| contains(self.repo, tip, *commit).unwrap_or(false)) {
                return true;
            }
            let heads = self.heads.iter().chain(self.left.iter().map(|(head, _)| head)).chain([&self.at]);
            heads.filter_map(|head| self.repo.merge_base(tip, *head).ok())
                .any(|meet| self.known.get(&meet).is_some_and(|start| start.commit != meet))
        };
        let mut tips = self.refs.trunk.clone();
        tips.extend(self.refs.shared.iter().filter(|tip| !has_work(**tip)));
        tips
    }

    fn in_trunk(&self, commit: Oid) -> Result<bool, git2::Error> {
        for tip in self.trunk() {
            if contains(self.repo, tip, commit)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `new` e os commits até o último conhecido são da tarefa, com a base `start`.
    fn learn(&mut self, new: Oid, start: Start) {
        let mut chain = vec![new];
        let parent = |id: Oid| self.repo.find_commit(id).ok().and_then(|c| c.parent_id(0).ok());
        let mut next = parent(new);
        while let Some(id) = next.filter(|_| chain.len() < MAX_CHAIN) {
            if self.known.contains_key(&id) {
                self.known.extend(chain.iter().map(|id| (*id, start)));
                break;
            }
            chain.push(id);
            next = parent(id);
        }
        self.known.insert(new, start);
    }

    /// Põe o HEAD em `new`, com a base `start`.
    fn go(&mut self, new: Oid, start: Option<Start>) {
        if let Some(before) = self.start
            && !self.repo.graph_descendant_of(new, self.at).unwrap_or(false)
        {
            self.left.push((self.at, before));
        }
        (self.at, self.start) = (new, start);
        if let Some(start) = start && !self.known.contains_key(&new) {
            self.learn(new, start);
        }
    }

    fn step(&mut self, new: Oid, step: Step) -> Result<(), GitError> {
        if let Some(before) = self.known.get(&new) {
            self.go(new, Some(*before));
            return Ok(());
        }
        let first = self.start.is_some_and(|start| start.commit == self.at);
        let start = match step {
            // O commit pode ter saído do repositório: sem ele, nada a conferir.
            _ if self.repo.find_commit(new).is_err() => self.start,
            Step::Jump if self.in_trunk(new)? => Some(Start { commit: new, rewritten: false }),
            Step::Jump => self.outside(new)?,
            Step::FastForward if first && self.in_trunk(new)? => Some(Start { commit: new, rewritten: false }),
            Step::Amend if first => self.start.map(|start| Start { rewritten: true, ..start }),
            Step::FastForward | Step::Amend | Step::Advance => self.start,
        };
        self.go(new, start);
        Ok(())
    }

    /// A base de `new`, que está fora do tronco: a mais nova entre as que a tarefa já teve e o ponto em que ele se separa
    /// do tronco. O que há dali até `new` aparece no diff, seja de quem for.
    fn outside(&self, new: Oid) -> Result<Option<Start>, GitError> {
        let mut starts: Vec<Oid> = self.known.values().map(|start| start.commit).collect();
        for fork in forks(self.repo, &self.trunk(), new) {
            // O tronco pode já ter trabalho da tarefa, integrado à mão.
            starts.push(self.known.get(&fork).map_or(fork, |start| start.commit));
        }
        starts.sort();
        starts.dedup();
        let mut inside = Vec::new();
        for start in starts {
            if contains(self.repo, new, start)? {
                inside.push(start);
            }
        }
        if inside.is_empty() {
            let meet = self.repo.merge_base(new, self.at).ok();
            return Ok(meet.and_then(|meet| self.known.get(&meet)).copied());
        }
        Ok(newest(self.repo, &inside)?.map(|commit| Start { commit, rewritten: false }))
    }

    /// O HEAD apareceu em `new` sem o reflog contar como.
    fn gap(&mut self, new: Oid) -> Result<(), GitError> {
        let start = match (self.known.get(&new), self.start) {
            (Some(before), _) => Some(*before),
            (None, Some(start)) if self.repo.find_commit(new).is_ok() => {
                let follows = contains(self.repo, new, if start.rewritten { self.at } else { start.commit })?;
                (follows && !self.trunk_beyond(new, start)?).then_some(start)
            }
            (None, _) => None,
        };
        self.go(new, start);
        Ok(())
    }

    /// O tronco se separa de `new` depois de `start`: a branch pode ter passado a partir dali.
    fn trunk_beyond(&self, new: Oid, start: Start) -> Result<bool, GitError> {
        for fork in forks(self.repo, &self.trunk(), new) {
            if self.known.get(&fork) != Some(&start) && !contains(self.repo, start.commit, fork)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Onde `commit` se separa de cada ponta.
fn forks(repo: &Repository, tips: &[Oid], commit: Oid) -> Vec<Oid> {
    tips.iter().filter_map(|tip| repo.merge_base(commit, *tip).ok()).collect()
}

/// O commit que tem todos os outros no histórico.
fn newest(repo: &Repository, commits: &[Oid]) -> Result<Option<Oid>, git2::Error> {
    let Some(mut best) = commits.first().copied() else { return Ok(None) };
    for commit in commits {
        if repo.graph_descendant_of(*commit, best)? {
            best = *commit;
        }
    }
    for commit in commits {
        if !contains(repo, best, *commit)? {
            return Ok(None);
        }
    }
    Ok(Some(best))
}

/// As pontas das branches do repositório, pelo que dizem sobre a origem de um commit.
struct Refs {
    /// A branch principal, local e de cada remoto.
    trunk: Vec<Oid>,
    /// Também são tronco, se não tiverem trabalho da tarefa ([`Walk::trunk`]): a branch atual do projeto, o upstream dela
    /// e a principal de um remoto com o nome da branch em que a worktree está.
    shared: Vec<Oid>,
    /// O que o pull request da tarefa já teve (`TaskWorktree.published`).
    published: Vec<Oid>,
    /// As outras branches, fora a da própria tarefa e as de outras tarefas (`av/…`).
    others: Vec<Oid>,
}

impl Refs {
    fn read(repo: &Repository, wt: &TaskWorktree) -> Self {
        let mut refs = Self {
            trunk: Vec::new(),
            shared: Vec::new(),
            published: wt.published.iter().filter_map(|commit| Oid::from_str(commit).ok()).collect(),
            others: Vec::new(),
        };
        let current = repo.head().ok().filter(|h| h.is_branch()).and_then(|h| h.shorthand().ok().map(str::to_owned));
        let mine = |name: &str| name == wt.branch || Some(name) == current.as_deref();

        // A branch de partida que só existe no remoto: a ponta dela lá é o tronco.
        let mut remote_target = None;
        let project = Repository::open(&wt.repo).ok();
        let target = project.as_ref().and_then(|project| super::receiver(project, wt).ok()).map(|into| into.head);
        if target.is_none() {
            remote_target = wt.target.as_deref();
        }
        if let (Some(project), Some(target)) = (&project, target) {
            refs.shared.extend(target.target());
            let upstream = target.shorthand().ok()
                .and_then(|name| project.find_branch(name, BranchType::Local).ok())
                .and_then(|branch| branch.upstream().ok())
                .and_then(|branch| branch.get().target());
            refs.shared.extend(upstream);
        }
        for (branch, kind) in repo.branches(None).into_iter().flatten().flatten() {
            let Ok(tip) = branch.get().peel_to_commit().map(|c| c.id()) else { continue };
            // Fora do UTF-8, é uma branch qualquer.
            let full = branch.name().ok().unwrap_or_default().to_owned();
            let name = match kind {
                BranchType::Local => full.as_str(),
                BranchType::Remote => full.split_once('/').map_or("", |(_, name)| name),
            };
            let main = matches!(name, "main" | "master") || (kind == BranchType::Remote && name == "HEAD");
            if mine(name) && !(main && kind == BranchType::Remote) || name.starts_with("av/") {
                continue;
            }
            if mine(name) || (kind == BranchType::Remote && Some(name) == remote_target) {
                refs.shared.push(tip);
            } else if main {
                refs.trunk.push(tip);
            } else {
                refs.others.push(tip);
            }
        }
        for tips in [&mut refs.trunk, &mut refs.shared, &mut refs.others] {
            tips.sort();
            tips.dedup();
        }
        refs
    }

    /// Onde `head` se separa do tronco. `None` se não dá para afirmar: `head` inteiro já está lá (o trabalho pode ter sido
    /// integrado à mão), ou há outra branch que se separa dele mais adiante.
    fn fork_point(&self, repo: &Repository, trunk: &[Oid], head: Oid) -> Result<Option<Oid>, git2::Error> {
        let Some(best) = newest(repo, &forks(repo, trunk, head))?.filter(|best| *best != head) else { return Ok(None) };
        for tip in &self.others {
            if let Ok(fork) = repo.merge_base(head, *tip)
                && !contains(repo, best, fork)?
            {
                return Ok(None);
            }
        }
        Ok(Some(best))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Textos como os que o git e a libgit2 gravam.
    #[test]
    fn le_os_textos_do_reflog() {
        for (message, expected) in [
            ("reset: moving to origin/master", Step::Jump),
            ("checkout: moving from av/1 to main", Step::Jump),
            ("rebase (start): checkout main", Step::Jump),
            ("rebase -i (start): checkout main", Step::Jump),
            ("pull --rebase -q origin main (start): checkout 0123456", Step::Jump),
            ("rebase: checkout main", Step::Jump),
            ("rebase (pick): ajusta o checkout", Step::Advance),
            ("rebase (finish): returning to refs/heads/av/1", Step::Advance),
            ("merge main: Fast-forward", Step::FastForward),
            ("pull -q origin main: Fast-forward", Step::FastForward),
            ("merge main: Merge made by the 'ort' strategy.", Step::Advance),
            ("commit (amend): checkout", Step::Amend),
            ("commit: reset: moving to main", Step::Advance),
            ("agent-vision: merge de av/1", Step::Advance),
            ("", Step::Advance),
        ] {
            assert_eq!(step(message), expected, "{message}");
        }
    }
}
