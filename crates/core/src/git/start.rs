//! O commit de onde o trabalho de uma tarefa isolada parte agora ([`start_point`]).
//!
//! `TaskWorktree.base` é o commit em que a worktree nasceu. Um `reset` ou um rebase põe a branch sobre outro commit, e
//! comparar com o antigo mostraria como da tarefa o que é só a diferença entre os dois. O diff, o texto original dos
//! arquivos e o pull request partem todos daqui.
//!
//! # Regras
//!
//! - **Quem diz que a base mudou é o reflog do HEAD da worktree**, nunca a comparação com outras branches: o trabalho da
//!   tarefa também chega a elas (um merge à mão, um push), e a base andaria por cima dele.
//! - Um salto (`reset`, `checkout`, começo de um rebase) para um commit que já era da tarefa mantém a base que valia ali:
//!   desfazer um commit, reordenar os próprios commits e abortar um rebase não mudam nada.
//! - Um commit que só outra tarefa tem (branch `av/…`) é trabalho entregue, e não uma base nova.
//! - O fast-forward só muda a base antes do primeiro commit da tarefa, e só para um commit da branch do projeto ou da
//!   principal de um remoto: o de uma branch de ajudante é trabalho dela.
//! - Sem o registro do salto (o git apaga os antigos), vale o ponto em que a branch se separa da do projeto ou da
//!   principal, se nenhuma outra branch o contradisser. Fora isso, [`GitError::StartUnknown`]: **melhor nenhum diff do
//!   que um enganoso.**

use std::cell::LazyCell;
use std::collections::HashMap;
use std::ops::Deref;

use git2::{BranchType, Oid, Repository};

use super::GitError;
use crate::model::{TaskWorktree, WorktreeState};

/// Quantos commits de uma vez só a leitura do histórico percorre atrás do que já conhece.
const MAX_CHAIN: usize = 5_000;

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
        WorktreeState::Active => active(wt, base),
        WorktreeState::Merged => {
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

fn active(wt: &TaskWorktree, base: Oid) -> Result<Oid, GitError> {
    let repo = Repository::open(&wt.path)?;
    let head = repo.head()?.peel_to_commit()?.id();
    // Só um salto precisa das branches.
    let refs = LazyCell::new(|| Refs::read(&repo, wt));
    let start = follow(&repo, &refs, base, head)?;
    if start.rewritten || contains(&repo, head, start.commit)? {
        return Ok(start.commit);
    }
    refs.fork_point(&repo, head)?.ok_or(GitError::StartUnknown)
}

/// `commit` está no histórico de `tip` (ou é ele).
fn contains(repo: &Repository, tip: Oid, commit: Oid) -> Result<bool, git2::Error> {
    Ok(tip == commit || repo.graph_descendant_of(tip, commit)?)
}

/// Refaz os passos do HEAD, do mais antigo ao mais novo, com a base que valia em cada commit.
fn follow(repo: &Repository, refs: &impl Deref<Target = Refs>, base: Oid, head: Oid) -> Result<Start, GitError> {
    let mut at = base;
    let mut start = Start { commit: base, rewritten: false };
    let mut known = HashMap::from([(base, start)]);
    // Sem reflog legível, vale a conferência de quem chama.
    let log = repo.reflog("HEAD").ok();
    for entry in log.iter().flat_map(|log| log.iter().rev()) {
        // Um passo que o reflog não tem (linha apagada, escrita desligada): segue de onde estava.
        if entry.id_old() != at && !entry.id_old().is_zero() {
            (at, start) = advance(repo, &mut known, start, entry.id_old());
        }
        let new = entry.id_new();
        if new == at || new.is_zero() {
            continue;
        }
        if let Some(before) = known.get(&new) {
            (at, start) = (new, *before);
            continue;
        }
        let moved = match step(entry.message().ok().flatten().unwrap_or_default()) {
            // O commit pode ter saído do repositório: sem ele, nada a conferir.
            _ if repo.find_commit(new).is_err() => false,
            Step::Jump => !refs.only_in_tasks(repo, new)?,
            Step::FastForward => at == start.commit && refs.in_trunk(repo, new)?,
            Step::Amend => {
                start.rewritten |= at == start.commit;
                false
            }
            Step::Advance => false,
        };
        if moved {
            at = new;
            start = Start { commit: new, rewritten: false };
            known.insert(new, start);
        } else {
            (at, start) = advance(repo, &mut known, start, new);
        }
    }
    if at != head {
        (_, start) = advance(repo, &mut known, start, head);
    }
    Ok(start)
}

/// O HEAD chegou a `new` sem trocar de base: `new` e os commits até o último conhecido são da tarefa.
fn advance(repo: &Repository, known: &mut HashMap<Oid, Start>, start: Start, new: Oid) -> (Oid, Start) {
    if let Some(before) = known.get(&new) {
        return (new, *before);
    }
    let mut chain = vec![new];
    let mut next = repo.find_commit(new).ok().and_then(|c| c.parent_id(0).ok());
    while let Some(id) = next {
        if known.contains_key(&id) {
            known.extend(chain.iter().map(|id| (*id, start)));
            break;
        }
        if chain.len() == MAX_CHAIN {
            break;
        }
        chain.push(id);
        next = repo.find_commit(id).ok().and_then(|c| c.parent_id(0).ok());
    }
    known.insert(new, start);
    (new, start)
}

/// As pontas das branches do repositório, pelo que dizem sobre a origem de um commit.
struct Refs {
    /// A branch atual do projeto, o upstream dela e a principal de cada remoto.
    trunk: Vec<Oid>,
    /// As outras branches, fora a da própria tarefa.
    others: Vec<Oid>,
    /// As branches de outras tarefas (`av/…`).
    tasks: Vec<Oid>,
}

impl Refs {
    fn read(repo: &Repository, wt: &TaskWorktree) -> Self {
        let mut refs = Self { trunk: Vec::new(), others: Vec::new(), tasks: Vec::new() };
        let current = repo.head().ok().filter(|h| h.is_branch()).and_then(|h| h.shorthand().ok().map(str::to_owned));
        let mine = |name: &str| name == wt.branch || Some(name) == current.as_deref();

        if let Ok(project) = Repository::open(&wt.repo)
            && let Ok(target) = project.head()
        {
            refs.trunk.extend(target.target());
            let upstream = target.shorthand().ok()
                .and_then(|name| project.find_branch(name, BranchType::Local).ok())
                .and_then(|branch| branch.upstream().ok())
                .and_then(|branch| branch.get().target());
            refs.trunk.extend(upstream);
        }
        for (branch, kind) in repo.branches(None).into_iter().flatten().flatten() {
            let Ok(tip) = branch.get().peel_to_commit().map(|c| c.id()) else { continue };
            // Fora do UTF-8, é uma branch qualquer.
            let full = branch.name().ok().flatten().unwrap_or_default().to_owned();
            let name = match kind {
                BranchType::Local => full.as_str(),
                BranchType::Remote => full.split_once('/').map_or("", |(_, name)| name),
            };
            if mine(name) {
                continue;
            }
            if name.starts_with("av/") {
                refs.tasks.push(tip);
            } else if kind == BranchType::Remote && matches!(name, "HEAD" | "main" | "master") {
                refs.trunk.push(tip);
            } else {
                refs.others.push(tip);
            }
        }
        for tips in [&mut refs.trunk, &mut refs.others, &mut refs.tasks] {
            tips.sort();
            tips.dedup();
        }
        refs
    }

    fn in_trunk(&self, repo: &Repository, commit: Oid) -> Result<bool, git2::Error> {
        any_contains(repo, &self.trunk, commit)
    }

    /// Está na branch de outra tarefa e em nenhuma outra.
    fn only_in_tasks(&self, repo: &Repository, commit: Oid) -> Result<bool, git2::Error> {
        Ok(any_contains(repo, &self.tasks, commit)?
            && !any_contains(repo, &self.trunk, commit)?
            && !any_contains(repo, &self.others, commit)?)
    }

    /// Onde `head` se separa da branch do projeto ou da principal. `None` se não dá para afirmar: `head` inteiro já está
    /// lá (o trabalho pode ter sido integrado à mão), ou há outra branch que se separa dele mais adiante.
    fn fork_point(&self, repo: &Repository, head: Oid) -> Result<Option<Oid>, git2::Error> {
        let forks = |tips: &[Oid]| -> Vec<Oid> { tips.iter().filter_map(|tip| repo.merge_base(head, *tip).ok()).collect() };
        let trunk = forks(&self.trunk);
        let Some(mut best) = trunk.first().copied() else { return Ok(None) };
        for fork in &trunk {
            if repo.graph_descendant_of(*fork, best)? {
                best = *fork;
            }
        }
        for fork in trunk.iter().chain(&forks(&self.others)) {
            if !contains(repo, best, *fork)? {
                return Ok(None);
            }
        }
        Ok((best != head).then_some(best))
    }
}

fn any_contains(repo: &Repository, tips: &[Oid], commit: Oid) -> Result<bool, git2::Error> {
    for tip in tips {
        if contains(repo, *tip, commit)? {
            return Ok(true);
        }
    }
    Ok(false)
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
