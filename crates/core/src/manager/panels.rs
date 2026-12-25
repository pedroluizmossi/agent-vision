//! O painel com erro volta ao agent (ADR 0065).
//!
//! - Só na conversa de quem fala com o usuário: subtarefa, revisão, bot, passo de workflow e item planejado ficam de fora,
//!   porque outra coisa já leu o fim deles.
//! - Só num turno que acabou bem e não perguntou nada. **O usuário passa na frente:** com mensagem na fila ou projeto
//!   pausado, não há correção.
//! - No máximo [`panel_fixes`] vezes seguidas, contadas pelo evento que abriu o turno. Esgotadas, um aviso na conversa diz o
//!   que continua errado.
//! - Quem confere é [`crate::panels`]; quem desenha e recusa na tela é o app, que não depende daqui.

use std::path::Path;

use uuid::Uuid;

use super::chat::{MessageOptions, TurnOrigin};
use super::{Manager, ManagerError};
use crate::adapters::panel_fixes;
use crate::model::{BusMessage, EventKind, Task, TaskEvent, TaskStatus};
use crate::panels::{self, MAX_PROBLEMS, Refused};

fn wants_check(task: &Task) -> bool {
    let elsewhere = |key: &String| key.starts_with("bot.") || key.starts_with("workflow-run.");
    task.parent_id.is_none()
        && task.spec.review_of.is_none()
        && !(task.status == TaskStatus::Review && task.spec.review_with.is_some())
        && matches!(task.status, TaskStatus::Completed | TaskStatus::Review)
        && !task.asking
        && !task.meta.keys().any(elsewhere)
}

fn message(refused: &Refused) -> String {
    let list: String = refused.problems.iter().map(|p| format!("- {p}\n")).collect();
    format!(
        "[Aviso do agent-vision, não é uma mensagem do usuário] O painel da sua última resposta tem erro:\n\n{list}\n\
         Mande de novo o bloco ```spec inteiro, corrigido, com uma frase antes dele. Não mude o que estava certo nem \
         comente a correção."
    )
}

impl Manager {
    /// Confere os painéis do turno que acabou e, se há erro, abre outro para o agent corrigir. Chamado sem trava na mão.
    pub(super) fn fix_panel(&self, ended: &Task) {
        if self.stopping() || panel_fixes() == 0 || !wants_check(ended) {
            return;
        }
        if let Err(error) = self.fix_panel_within(ended.id, ended.turns, panel_fixes()) {
            tracing::warn!(task = %ended.id, "não deu para conferir os painéis da resposta: {error}");
        }
    }

    fn fix_panel_within(&self, id: Uuid, turns: u32, max: u32) -> super::Result<()> {
        let events = self.inner.store.turn_messages(id)?;
        // O que veio do terminal foi lido lá.
        if matches!(events.first().map(|e| &e.kind), Some(EventKind::Terminal { .. })) {
            return Ok(());
        }
        let blocks: Vec<String> = events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::Message { text } => Some(panels::blocks(text)),
                _ => None,
            })
            .flatten()
            .collect();
        if blocks.is_empty() {
            return Ok(());
        }
        let _claim = self.inner.claims.lock(id);
        let task = self.get_task(id)?;
        // Outro turno já começou, ou o usuário mandou algo: a vez é dele.
        if task.turns != turns || !wants_check(&task) || !task.queue.is_empty() || self.engaged(id) || self.paused_for(&task) || self.work_for_execution(id)?.is_some() {
            return Ok(());
        }
        let root = crate::paths::canonicalize(Path::new(task.run_dir())).ok();
        let mut problems: Vec<String> = Vec::new();
        for (at, block) in blocks.iter().enumerate() {
            let prefix = if blocks.len() > 1 { format!("painel {}: ", at + 1) } else { String::new() };
            problems.extend(panels::check(block, root.as_deref()).into_iter().map(|p| format!("{prefix}{p}")));
        }
        problems.truncate(MAX_PROBLEMS);
        if problems.is_empty() {
            return Ok(());
        }
        let done = events.first().map_or(0, |e| if let EventKind::PanelRefused { attempt, .. } = &e.kind { *attempt } else { 0 });
        if done >= max {
            let text = format!("O painel continua com erro depois de {done} correção(ões) do agent: {}", problems.join("; "));
            let event = TaskEvent { task_id: id, seq: self.inner.store.last_seq(id)? + 1, ts: chrono::Utc::now(), kind: EventKind::Notice { text } };
            self.inner.store.append_event(&event)?;
            self.publish(BusMessage::TaskEvent(event));
            return Ok(());
        }
        let refused = Refused { problems, attempt: done + 1, max };
        match self.send_locked(id, message(&refused), MessageOptions::default(), TurnOrigin::Panel(refused)) {
            Ok(_) | Err(ManagerError::Busy(_)) => Ok(()),
            // Sem sessão ou com a worktree encerrada não há como continuar; o app já mostra o erro na tela.
            Err(ManagerError::Refused(..)) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn so_confere_a_conversa_de_quem_fala_com_o_usuario() {
        let task = |change: serde_json::Value| -> Task {
            let mut base = json!({
                "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": "/", "status": "completed",
                "created_at": "2026-12-25T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
                "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
            });
            base.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
            serde_json::from_value(base).unwrap()
        };
        assert!(wants_check(&task(json!({}))));
        assert!(wants_check(&task(json!({ "status": "review" }))));
        for change in [
            json!({ "parent_id": Uuid::new_v4() }),
            json!({ "review_of": Uuid::new_v4() }),
            json!({ "meta": { "bot.id": "b" } }),
            json!({ "meta": { "workflow-run.id": "w" } }),
            json!({ "status": "failed" }),
            json!({ "status": "cancelled" }),
            json!({ "asking": true }),
        ] {
            assert!(!wants_check(&task(change.clone())), "{change}");
        }
    }
}
