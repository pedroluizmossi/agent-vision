//! O painel com erro volta ao agent (ADR 0066).
//!
//! - Só na conversa de quem fala com o usuário: subtarefa, revisão, bot, passo de workflow e item planejado ficam de fora,
//!   porque outra coisa já leu o fim deles.
//! - Só num turno que acabou bem e não perguntou nada. **O usuário passa na frente:** com mensagem na fila ou projeto
//!   pausado, não há correção.
//! - No máximo [`panel_fixes`] vezes seguidas, contadas pelo evento que abriu o turno. Esgotadas, um aviso na conversa diz o
//!   que continua errado.
//! - **Ligar** é uma opção só, para todo o sistema ([`KEY`]), ligada de fábrica. Ela decide se a tarefa nova aprende a
//!   montar painéis (`TaskSpec::panels`); a conferência vale para qualquer painel, também o de quem ensinou à mão.
//! - **A resposta do usuário** fica na tarefa (`Task::panel_answers`), como as perguntas: o app mostra o painel travado, com
//!   o que foi preenchido. O id é do app; aqui ele é só um texto opaco.
//! - Quem confere é [`crate::panels`]; quem desenha e recusa na tela é o app, que não depende daqui.

use std::collections::BTreeMap;
use std::path::Path;

use uuid::Uuid;

use super::chat::{MessageOptions, TurnOrigin};
use super::{Manager, ManagerError};
use crate::adapters::panel_fixes;
use crate::model::{BusMessage, EventKind, Task, TaskEvent, TaskSpec, TaskStatus};
use crate::panels::{self, MAX_PROBLEMS, PanelAnswer, PanelReply, Refused};

/// Chave na tabela `settings`: `true` ou `false`. Sem ela, vale ligado; o `false` de quem desligou continua valendo.
const KEY: &str = "panels";
/// Respostas que a tarefa guarda; as mais antigas saem primeiro.
const MAX_ANSWERS: usize = 20;
/// Bytes do que foi preenchido num painel. Acima disso, o painel trava sem mostrar os valores.
const MAX_VALUES: usize = 4 * 1024;

/// Quem lê o fim da tarefa é um bot ou um workflow, e não a conversa.
fn read_elsewhere(meta: &BTreeMap<String, String>) -> bool {
    meta.keys().any(|key| key.starts_with("bot.") || key.starts_with("workflow-run."))
}

fn wants_check(task: &Task) -> bool {
    task.parent_id.is_none()
        // Concluída pela pessoa: um turno novo a reabriria.
        && task.closed_at.is_none()
        && task.spec.review_of.is_none()
        && !(task.status == TaskStatus::Review && task.spec.review_with.is_some())
        && matches!(task.status, TaskStatus::Completed | TaskStatus::Review)
        && !task.asking
        && !read_elsewhere(&task.meta)
}

fn message(refused: &Refused) -> String {
    let list: String = refused.problems.iter().map(|p| format!("- {p}\n")).collect();
    format!(
        "[Aviso do agent-vision, não é uma mensagem do usuário] O painel da sua última resposta tem erro:\n\n{list}\n\
         Mande de novo o bloco ```spec inteiro, corrigido, com uma frase antes dele. Se havia mais de um painel, mande só os que têm erro. Não mude o que estava certo nem \
         comente a correção."
    )
}

impl Manager {
    /// Se as tarefas novas aprendem a montar painéis.
    pub fn panels_enabled(&self) -> super::Result<bool> {
        Ok(self.inner.store.setting(KEY)?.as_deref() != Some("false"))
    }

    pub fn set_panels(&self, enabled: bool) -> super::Result<bool> {
        if self.panels_enabled()? != enabled {
            self.save_setting(KEY, &enabled)?;
            self.publish(BusMessage::PanelsChanged);
        }
        Ok(enabled)
    }

    pub(super) fn teaches_panels(&self, parent: Option<Uuid>, spec: &TaskSpec, meta: &BTreeMap<String, String>) -> bool {
        parent.is_none() && spec.review_of.is_none() && !read_elsewhere(meta) && self.panels_enabled().unwrap_or(false)
    }

    /// Guarda que o usuário respondeu ao painel com `text`. `message`: a mensagem da fila que o leva, se ele não saiu na hora.
    pub fn record_panel_answer(&self, id: Uuid, reply: PanelReply, text: &str, message: Option<Uuid>) -> super::Result<Task> {
        let values = if reply.values.to_string().len() > MAX_VALUES { serde_json::Value::Null } else { reply.values };
        let answer = PanelAnswer { id: reply.id, values, message, sent: panels::id(text), at: chrono::Utc::now() };
        let (task, _) = self
            .inner
            .store
            .update_task(id, |task| {
                task.panel_answers.retain(|a| a.id != answer.id);
                task.panel_answers.push(answer.clone());
                let extra = task.panel_answers.len().saturating_sub(MAX_ANSWERS);
                task.panel_answers.drain(..extra);
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    /// Confere os painéis do turno que acabou e, se há erro, abre outro para o agent corrigir. Chamado sem trava na mão.
    pub(super) fn fix_panel(&self, ended: &Task) {
        if self.stopping() || panel_fixes() == 0 || !wants_check(ended) {
            return;
        }
        // O bloco é texto de um agent: um pânico aqui não pode cortar o que ainda vem depois do turno (a fila, o líder).
        let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.fix_panel_within(ended.id, ended.turns, panel_fixes())));
        match checked {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!(task = %ended.id, "não deu para conferir os painéis da resposta: {error}"),
            Err(_) => tracing::error!(task = %ended.id, "a conferência dos painéis da resposta falhou"),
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
        let mut wrong: Vec<String> = Vec::new();
        for (at, block) in blocks.iter().enumerate() {
            let prefix = if blocks.len() > 1 { format!("painel {}: ", at + 1) } else { String::new() };
            let found = panels::check(block, root.as_deref());
            if !found.is_empty() {
                wrong.push(panels::id(block));
            }
            problems.extend(found.into_iter().map(|p| format!("{prefix}{p}")));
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
        let refused = Refused { problems, panels: wrong, attempt: done + 1, max };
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
    fn a_opcao_vale_so_para_as_tarefas_novas_de_quem_fala_com_o_usuario() {
        let m = Manager::with_limits(crate::Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let spec: TaskSpec = serde_json::from_value(json!({ "agent": "codex", "prompt": "p", "cwd": "/" })).unwrap();
        let none = BTreeMap::new();
        assert!(m.panels_enabled().unwrap() && m.teaches_panels(None, &spec, &none), "ligada de fábrica");
        let mut bus = m.subscribe();
        assert!(!m.set_panels(false).unwrap() && !m.set_panels(false).unwrap());
        assert!(matches!(bus.try_recv(), Ok(BusMessage::PanelsChanged)) && bus.try_recv().is_err());
        assert!(!m.panels_enabled().unwrap() && !m.teaches_panels(None, &spec, &none), "a escolha de quem desligou vale");
        assert!(m.set_panels(true).unwrap());
        assert!(m.teaches_panels(None, &spec, &none));
        assert!(!m.teaches_panels(Some(Uuid::new_v4()), &spec, &none));
        assert!(!m.teaches_panels(None, &TaskSpec { review_of: Some(Uuid::new_v4()), ..spec.clone() }, &none));
        assert!(!m.teaches_panels(None, &spec, &BTreeMap::from([("bot.id".into(), "b".into())])));
    }

    #[test]
    fn a_resposta_do_painel_fica_na_tarefa() {
        let m = Manager::with_limits(crate::Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let id = Uuid::new_v4();
        let queued = Uuid::new_v4();
        let task: Task = serde_json::from_value(json!({
            "id": id, "agent": "codex", "prompt": "p", "cwd": "/", "status": "running",
            "created_at": "2026-12-25T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
            "queue": [{ "id": queued, "text": "Nome: Ana", "created_at": "2026-12-25T10:00:00Z" }],
        })).unwrap();
        m.inner.store.save_task(&task).unwrap();
        let reply = |id: &str, values| PanelReply { id: id.into(), values };
        m.record_panel_answer(id, reply("a", json!({ "nome": "Ana" })), "Nome: Ana", Some(queued)).unwrap();
        m.record_panel_answer(id, reply("b", json!("x".repeat(MAX_VALUES))), "", None).unwrap();
        let saved = |m: &Manager| m.get_task(id).unwrap().panel_answers.into_iter().map(|a| (a.id, a.values)).collect::<Vec<_>>();
        assert_eq!(saved(&m), [("a".into(), json!({ "nome": "Ana" })), ("b".into(), json!(null))]);
        // Tirar a mensagem da fila reabre o painel.
        m.unqueue_message(id, queued).unwrap();
        assert_eq!(saved(&m).len(), 1);
        for i in 0..MAX_ANSWERS + 5 {
            m.record_panel_answer(id, reply(&i.to_string(), json!(null)), "", None).unwrap();
        }
        assert_eq!(saved(&m).len(), MAX_ANSWERS);
    }

    /// O daemon caiu com a correção no meio: o trabalho já estava pronto.
    #[test]
    fn a_queda_na_correcao_nao_vira_falha() {
        let store = crate::Store::in_memory().unwrap();
        let id = Uuid::new_v4();
        let task: Task = serde_json::from_value(json!({
            "id": id, "agent": "codex", "prompt": "p", "cwd": "/", "status": "running",
            "created_at": "2026-12-25T10:00:00Z", "started_at": "2026-12-25T10:00:00Z", "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": "Achei 3 bugs", "retry_of": null,
        })).unwrap();
        store.save_task(&task).unwrap();
        let kind = EventKind::PanelRefused { problems: vec!["x".into()], panels: vec![], attempt: 1, max: 2 };
        store.append_event(&TaskEvent { task_id: id, seq: 1, ts: chrono::Utc::now(), kind }).unwrap();
        let m = Manager::with_limits(store, Default::default(), Default::default()).unwrap();
        let task = m.get_task(id).unwrap();
        assert_eq!((task.status, task.summary.as_deref(), task.interrupted), (TaskStatus::Completed, Some("Achei 3 bugs"), false));
    }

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
