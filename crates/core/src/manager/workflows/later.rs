//! O que a pessoa pede na conversa de outra máquina **depois** de o passo acabar (ADR 0130). Num passo daqui, a conversa mexe na própria worktree que
//! os outros usam; aqui, o trabalho precisa vir de novo.
//!
//! - **O turno novo que acaba bem é buscado** para a worktree daqui, pela mesma troca do fim do passo, e só como continuação do que já voltou. Fica
//!   gravado na linha ([`StepRemote::later`]) e recomeça depois de uma queda. O passo continua como acabou, e a execução não reabre.
//! - **Nunca por cima de algo feito aqui.** Com a worktree encerrada, ou com commits ou mudanças que não são desta tarefa, nada é buscado, e o
//!   aviso do passo diz que aquilo não voltou.
//! - **Quem usa a worktree espera** ([`Manager::later_reason`]): o passo que parte dela, também numa execução retomada, e a pessoa que a mescla. E a
//!   entrega espera o passo que já trabalha nela.
//! - **Só a linha mais nova da tarefa traz**: a retomada copia a linha do passo que reaproveita, e as velhas andam junto com ela.

use super::remote::{CodeOutcome, talk_pending, talks};
use super::*;
use crate::git;
use crate::model::{TaskWorktree, WorktreeState};
use crate::workflows::run::{StepLater, StepRemote, StepRemotePhase};

/// O que dá para fazer agora com a worktree que recebe o trabalho.
enum Spot {
    Free(Box<TaskWorktree>),
    /// Alguém trabalha nela: depois.
    Taken,
    /// Não dá mais, com o motivo.
    Gone(String),
}

/// Junta um aviso aos que o passo já tem.
pub(super) fn add_notice(remote: &mut StepRemote, text: String) {
    remote.notice = Some(match remote.notice.take() {
        Some(before) if before.contains(&text) => before,
        Some(before) => format!("{before}; {text}"),
        None => text,
    });
}

/// A parte remota de um passo que acabou bem e trouxe trabalho.
fn brought(row: &WorkflowStepRun) -> Option<&StepRemote> {
    row.remote.as_ref().filter(|r| row.status == WorkflowStepStatus::Succeeded && r.phase == StepRemotePhase::Done && r.tip.is_some() && !r.stopping)
}

fn name_of(row: &WorkflowStepRun) -> &str {
    row.label.as_deref().unwrap_or(&row.step)
}

impl Manager {
    /// Olha se a conversa de um passo acabado andou e faz o que couber: pede a busca, entrega o que chegou ou desiste dizendo por quê. Repetir só
    /// confere. `true`: a linha mudou. Com a trava da execução na mão.
    pub(super) fn check_later_locked(&self, mut row: WorkflowStepRun) -> Result<bool> {
        let Some(remote) = brought(&row).cloned() else { return Ok(false) };
        let Some(id) = remote.task else { return Ok(false) };
        let newest = off_runtime(|| self.inner.store.rows_of_remote(id))?;
        if newest.first().is_none_or(|newest| (newest.run, &newest.step) != (row.run, &row.step)) {
            return Ok(false);
        }
        if let Some(later) = &remote.later {
            return match &later.tip {
                Some(tip) => self.land_later_locked(row, tip),
                None if self.machine(remote.machine)?.is_none() => self.give_up_later(row, "a máquina foi removida deste central"),
                None => Ok(false),
            };
        }
        let Some(copy) = off_runtime(|| self.inner.store.remote_task(id))?.filter(|copy| !copy.detached && !copy.withheld && !talk_pending(copy)) else {
            return Ok(false);
        };
        let ended = |task: &Task| task.turns > remote.turns && task.status.is_settled() && task.status.succeeded() && !task.asking && task.queue.is_empty();
        let Some(task) = copy.task.filter(ended) else { return Ok(false) };
        row.remote = Some(StepRemote { later: Some(StepLater { turns: task.turns, tip: None }), waiting: None, ..remote });
        if let Spot::Gone(why) = self.spot(&row)? {
            return self.give_up_later(row, &why);
        }
        self.save_step(&row)?;
        self.arm_remote_sweep();
        tracing::info!(run = %row.run, step = %row.step, "a conversa na outra máquina andou depois do passo: o trabalho novo vem para cá");
        Ok(true)
    }

    fn spot(&self, row: &WorkflowStepRun) -> Result<Spot> {
        let gone = |why: &str| Ok(Spot::Gone(why.to_owned()));
        let (Some(owner), Some(remote)) = (row.worktrees.last().copied(), &row.remote) else { return gone("o passo não tem mais uma worktree aqui") };
        let Some(task) = off_runtime(|| self.inner.store.get_task(owner))? else { return gone("a tarefa daqui que guardava o trabalho foi apagada") };
        let Some(wt) = task.worktree.clone().filter(|wt| wt.state == WorktreeState::Active) else { return gone("a worktree daqui já foi encerrada") };
        let works = |r: &WorkflowStepRun| r.step != row.step && r.status == WorkflowStepStatus::Running && r.worktrees.contains(&owner);
        if !task.status.is_idle() || self.engaged(owner) || off_runtime(|| self.inner.store.has_open_review_of(owner))? || self.rows(row.run)?.values().any(works) {
            return Ok(Spot::Taken);
        }
        let landed = remote.later.as_ref().and_then(|later| later.tip.as_ref());
        let intact = remote.tip.iter().chain(landed).any(|tip| git::still_at(&wt, tip).unwrap_or(false));
        let of_review = || remote.review_left.as_ref().is_some_and(|left| git::snapshot(&wt.path).is_ok_and(|now| now == *left));
        if intact || of_review() { Ok(Spot::Free(Box::new(wt))) } else { gone("a worktree daqui tem commits ou mudanças feitos aqui") }
    }

    /// Os commits já estão no repositório: leva a worktree até eles, se ela estiver livre.
    fn land_later_locked(&self, mut row: WorkflowStepRun, tip: &str) -> Result<bool> {
        let Some(mut remote) = row.remote.clone() else { return Ok(false) };
        let Some(owner) = row.worktrees.last().copied() else { return self.give_up_later(row, "o passo não tem mais uma worktree aqui") };
        {
            // Quem mescla ocupa a worktree com esta trava: um dos dois vê o outro.
            let _claim = self.inner.claims.lock(owner);
            let wt = match self.spot(&row)? {
                Spot::Free(wt) => wt,
                Spot::Taken => return Ok(false),
                Spot::Gone(why) => return self.give_up_later(row, &why),
            };
            if !git::follows(&wt.path, remote.tip.as_deref().unwrap_or(&remote.base), tip).unwrap_or(false) {
                return self.give_up_later(row, "a máquina reescreveu o que já tinha entregado");
            }
            self.set_review_aside(&wt, &mut remote)?;
            if let Err(e) = git::advance(&wt, &remote.base, None, tip) {
                row.remote = Some(remote);
                return self.give_up_later(row, &e.to_string());
            }
            self.holder_moved(owner, tip)?;
        }
        let turns = remote.later.take().map_or(remote.turns, |later| later.turns);
        (remote.tip, remote.turns, remote.waiting) = (Some(tip.to_owned()), turns, None);
        row.remote = Some(remote);
        self.save_step(&row)?;
        // As linhas de execuções anteriores são do mesmo trabalho: retomar uma delas parte do que está aqui agora.
        for mut old in off_runtime(|| self.inner.store.rows_of_remote(row.remote.as_ref().and_then(|r| r.task).unwrap_or_default()))? {
            if (old.run, &old.step) == (row.run, &row.step) || brought(&old).is_none() {
                continue;
            }
            if let Some(remote) = &mut old.remote {
                (remote.tip, remote.turns, remote.later, remote.review_left) = (Some(tip.to_owned()), turns, None, None);
            }
            self.save_step(&old)?;
        }
        tracing::info!(run = %row.run, step = %row.step, "o que foi feito depois na outra máquina chegou");
        Ok(true)
    }

    fn give_up_later(&self, mut row: WorkflowStepRun, why: &str) -> Result<bool> {
        if let Some(remote) = &mut row.remote {
            if let Some(later) = remote.later.take() {
                remote.turns = later.turns;
            }
            remote.waiting = None;
            let text = format!("o que foi feito depois na máquina `{}` não voltou: {why}", remote.machine_name);
            add_notice(remote, text);
        }
        self.save_step(&row)?;
        Ok(true)
    }

    /// O fim da troca que buscava o trabalho de depois. `true`: a linha mudou.
    pub(super) fn later_done_locked(&self, mut row: WorkflowStepRun, outcome: CodeOutcome) -> Result<bool> {
        match outcome {
            CodeOutcome::Received { tip } if git::is_full_sha(&tip) => {
                if let Some(later) = row.remote.as_mut().and_then(|remote| remote.later.as_mut()) {
                    later.tip = Some(tip.clone());
                }
                // Antes de mexer na pasta: uma queda daqui em diante só repete a entrega.
                self.save_step(&row)?;
                self.land_later_locked(row, &tip)?;
                Ok(true)
            }
            CodeOutcome::Received { .. } => self.give_up_later(row, "a resposta não traz um commit"),
            CodeOutcome::Refused(why) => self.give_up_later(row, &why),
            CodeOutcome::Later(why) => {
                if let Some(remote) = row.remote.as_mut().filter(|remote| remote.waiting.as_ref() != Some(&why)) {
                    remote.waiting = Some(why);
                    self.save_step(&row)?;
                }
                Ok(false)
            }
            CodeOutcome::Sent => Ok(false),
        }
    }

    /// Por que ainda não se parte do trabalho de um passo acabado: falta trazer o que foi feito depois, ou o agent de lá voltou a trabalhar. De uma
    /// máquina que saiu do central, ou que não mostra mais a tarefa, não se espera nada.
    pub(super) fn later_reason(&self, row: &WorkflowStepRun) -> Result<Option<String>> {
        let Some(remote) = brought(row) else { return Ok(None) };
        let (name, machine) = (name_of(row), &remote.machine_name);
        if remote.later.is_some() {
            let why = remote.waiting.as_ref().map(|why| format!(" ({why})")).unwrap_or_default();
            return Ok(Some(format!("o que foi feito depois do passo `{name}` ainda vem da máquina `{machine}`{why}")));
        }
        let Some(id) = remote.task else { return Ok(None) };
        let copy = off_runtime(|| self.inner.store.remote_task(id))?.filter(|copy| !copy.detached && !copy.withheld);
        Ok(copy.filter(talks).map(|_| format!("o agent do passo `{name}` voltou a trabalhar na máquina `{machine}`")))
    }

    /// Recusa mesclar ou publicar a worktree da tarefa enquanto falta trazer para ela o que foi feito em outra máquina. Chame com ela já ocupada.
    pub(in crate::manager) fn check_no_later(&self, owner: Uuid) -> Result<()> {
        let rows = off_runtime(|| self.inner.store.remote_work_in(owner))?;
        let mut seen = HashSet::new();
        // A primeira de cada tarefa é a mais nova.
        for row in rows.iter().filter(|row| seen.insert(row.remote.as_ref().and_then(|r| r.task))) {
            if let Some(why) = self.later_reason(row)? {
                return Err(ManagerError::Conflict(format!("{why}: espere chegar, ou tire a máquina deste central para ficar com o que está aqui")));
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------ o que a revisão deixa solto

    /// A worktree da guardadora do passo, se ele tem uma.
    fn holder_worktree(&self, row: &WorkflowStepRun) -> Option<TaskWorktree> {
        let task = off_runtime(|| self.inner.store.get_task(*row.worktrees.last()?).ok().flatten())?;
        task.worktree.filter(|wt| wt.state == WorktreeState::Active && task.meta.contains_key(super::remote::META_HOLDER))
    }

    /// A revisão vai abrir na worktree daqui: anota se ela a encontra limpa.
    pub(super) fn review_starts(&self, row: &mut WorkflowStepRun) {
        let clean = row.remote.as_ref().and_then(|r| r.tip.clone()).zip(self.holder_worktree(row)).is_some_and(|(tip, wt)| git::still_at(&wt, &tip).unwrap_or(false));
        if let Some(remote) = &mut row.remote {
            (remote.review_clean, remote.review_left) = (clean, None);
        }
    }

    /// Um turno de quem revisa acabou: guarda como ele deixou a pasta. Se não dá para saber que foi ele (`sure`), o solto conta como da pessoa.
    pub(super) fn review_ends(&self, row: &mut WorkflowStepRun, sure: bool) {
        let Some(tip) = row.remote.as_ref().filter(|r| r.review_clean).and_then(|r| r.tip.clone()) else { return };
        let left = self.holder_worktree(row).filter(|wt| sure && !git::still_at(wt, &tip).unwrap_or(true)).and_then(|wt| git::snapshot(&wt.path).ok());
        if let Some(remote) = &mut row.remote {
            // Um commit de quem revisa não é solto: a entrega seguinte o recusa e diz.
            remote.review_left = left.filter(|left| left.starts_with(&format!("{tip}:")));
            remote.review_clean = false;
        }
    }

    /// Tira da frente o que a revisão deixou solto, se a pasta ainda está como no fim dela. O que a pessoa mudou fica.
    pub(super) fn set_review_aside(&self, wt: &TaskWorktree, remote: &mut StepRemote) -> Result<()> {
        let Some(left) = remote.review_left.take() else { return Ok(()) };
        if let Some(aside) = git::set_aside(wt, &left, "agent-vision: o que a revisão deixou solto")? {
            let text = format!("a revisão deixou mudanças soltas na worktree daqui ({}). Elas saíram da pasta e estão guardadas no commit {}", aside.files, &aside.commit[..12]);
            add_notice(remote, text);
        }
        Ok(())
    }

    /// A worktree da tarefa foi até `tip`. A que voltou igual ao projeto não tem o que revisar, como numa tarefa local.
    pub(super) fn holder_moved(&self, owner: Uuid, tip: &str) -> Result<()> {
        let updated = off_runtime(|| {
            self.inner.store.update_task(owner, |task| {
                if !task.meta.contains_key(super::remote::META_HOLDER) {
                    return false;
                }
                let Some(wt) = task.worktree.as_mut().filter(|wt| wt.unchanged != (wt.base == tip)) else { return false };
                wt.unchanged = wt.base == tip;
                task.status = task.settled_as(TaskStatus::Review);
                true
            })
        })?;
        if let Some((task, true)) = updated {
            self.publish(BusMessage::TaskUpdated(task));
        }
        Ok(())
    }
}
