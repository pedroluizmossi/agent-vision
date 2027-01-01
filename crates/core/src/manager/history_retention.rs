//! Encurtar o detalhe das ferramentas nas tarefas paradas há muito tempo (ADR 0119): a opção, a contagem e a passada. O que muda
//! num evento está em `store/history.rs`.
//!
//! **Não tem volta, por isso nasce desligada.** Nunca toca uma tarefa na fila, rodando ou com um turno aberto.

use super::task_data::days_ago;
use super::{Manager, ManagerError, Result};
use crate::model::{HistoryReport, HistoryRetention};

/// Chave da tabela `settings`: os dias. Ausente ou `null` é desligada.
const KEY: &str = "history_retention";
/// Os prazos que a opção aceita.
const DAYS: [u32; 3] = [30, 90, 180];

impl Manager {
    pub fn history_retention(&self) -> Result<HistoryRetention> {
        Ok(HistoryRetention { days: self.load_setting::<Option<u32>>(KEY)?.filter(|days| DAYS.contains(days)) })
    }

    pub fn set_history_retention(&self, setting: HistoryRetention) -> Result<HistoryRetention> {
        if setting.days.is_some_and(|days| !DAYS.contains(&days)) {
            return Err(ManagerError::Invalid("o prazo é de 30, 90 ou 180 dias, ou nenhum".into()));
        }
        self.save_setting(KEY, &setting.days)?;
        self.history_retention()
    }

    /// Encurta o detalhe das tarefas paradas há mais de `days` dias. Com `dry_run`, só conta.
    pub fn shorten_history(&self, days: u32, dry_run: bool) -> Result<HistoryReport> {
        if days == 0 {
            return Err(ManagerError::Invalid("informe pelo menos 1 dia".into()));
        }
        let before = days_ago(days);
        let store = &self.inner.store;
        let mut report = HistoryReport { dry_run, ..HistoryReport::default() };
        for id in store.history_candidates(before)? {
            if self.engaged(id) {
                continue;
            }
            let bytes = store.shorten_history(id, before, dry_run)?;
            report.tasks += usize::from(bytes > 0);
            report.bytes += bytes;
        }
        if !dry_run && report.tasks > 0 {
            match store.compact() {
                Ok(freed) => report.freed_bytes = freed,
                Err(e) => tracing::warn!("o detalhe antigo foi encurtado, mas não deu para compactar o banco: {e:#}"),
            }
        }
        Ok(report)
    }

    /// A passada automática: `None` com a opção desligada.
    pub fn apply_history_retention(&self) -> Result<Option<HistoryReport>> {
        self.history_retention()?.days.map(|days| self.shorten_history(days, false)).transpose()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::*;
    use crate::model::{Task, TaskStatus};
    use crate::store::Store;

    fn task(status: TaskStatus, days: i64) -> Task {
        let at = chrono::Utc::now() - chrono::Duration::days(days);
        serde_json::from_value(json!({
            "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "p", "cwd": "/tmp", "status": status, "created_at": at, "started_at": at,
            "finished_at": status.is_settled().then_some(at), "exit_code": null, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
        })).unwrap()
    }

    /// Os eventos de uma tarefa com detalhe para encurtar e com o que nunca muda.
    fn kinds() -> Vec<Value> {
        let big = "palavra\n".repeat(1_000);
        vec![
            json!({ "type": "user_message", "text": format!("pedido {big}") }),
            json!({ "type": "tool_call", "id": "w", "name": "Write", "input": { "file_path": "/p/a.ts", "content": big } }),
            json!({ "type": "tool_result", "id": "w", "output": format!("saida {big}"), "is_error": false,
                "images": [{ "name": "a.png", "mime": "image/png" }], "patch": { "added": 1, "removed": 0, "diff": big } }),
            json!({ "type": "tool_call", "id": "e", "name": "Edit", "input": { "file_path": "/p/a.ts", "old_string": big, "new_string": "x" } }),
            // Já cortada na gravação.
            json!({ "type": "tool_result", "id": "e", "output": format!("{big}\n… [saída truncada]"), "is_error": false, "full_chars": 90_000 }),
            json!({ "type": "tool_call", "id": "c", "name": "Write", "input": { "file_path": "/p/b.ts", "content": big }, "full_content": { "chars": 70_000, "lines": 9_000 } }),
            json!({ "type": "message", "text": format!("resposta {big}") }),
            json!({ "type": "result", "text": format!("resposta {big}"), "is_error": false, "cost_usd": 0.5, "duration_ms": 1 }),
        ]
    }

    fn save(store: &Store, task: &Task, first: u64) {
        store.save_task(task).unwrap();
        let events: Vec<_> = (first..).zip(kinds()).map(|(seq, mut kind)| {
            kind["task_id"] = json!(task.id);
            kind["seq"] = json!(seq);
            kind["ts"] = json!("2026-11-24T00:00:00Z");
            serde_json::from_value(kind).unwrap()
        }).collect();
        store.append_events(&events).unwrap();
    }

    fn log(mgr: &Manager, task: &Task) -> Vec<Value> {
        mgr.events(task.id, None).unwrap().iter().map(|e| serde_json::to_value(e).unwrap()).collect()
    }

    fn manager(store: Store) -> Manager {
        Manager::with_limits(store, Default::default(), Default::default()).unwrap()
    }

    #[test]
    fn encurta_so_o_detalhe_das_paradas_e_guarda_o_tamanho_original() {
        let mgr = manager(Store::in_memory().unwrap());
        let store = &mgr.inner.store;
        let (done, review) = (task(TaskStatus::Completed, 60), task(TaskStatus::Review, 60));
        let untouched = [task(TaskStatus::Completed, 5), task(TaskStatus::Running, 60), task(TaskStatus::Queued, 60), task(TaskStatus::Waiting, 60)];
        for t in [&done, &review].into_iter().chain(&untouched) {
            save(store, t, 1);
        }
        // O turno aberto que o estado gravado ainda não mostra.
        let engaged = task(TaskStatus::Completed, 60);
        save(store, &engaged, 1);
        mgr.inner.running.lock().unwrap().insert(engaged.id, tokio::sync::oneshot::channel().0);

        let before = log(&mgr, &done);
        let found = |text: &str| serde_json::to_value(store.search(text, 10).unwrap()).unwrap();
        let (words, outputs) = (found("palavra"), found("saida"));
        let usage = store.tool_usage(chrono::DateTime::<chrono::Utc>::MIN_UTC, 10).unwrap();

        let counted = mgr.shorten_history(30, true).unwrap();
        assert!(counted.tasks == 2 && counted.bytes > 40_000 && counted.dry_run && counted.freed_bytes == 0, "{counted:?}");
        assert_eq!(log(&mgr, &done), before, "contar não muda nada");

        let report = mgr.shorten_history(30, false).unwrap();
        assert_eq!((report.tasks, report.bytes), (counted.tasks, counted.bytes), "encurta o que contou");
        let after = log(&mgr, &done);
        for i in [0, 3, 6, 7] {
            assert_eq!(after[i], before[i], "o evento {i} não é detalhe de ferramenta");
        }
        let chars = |value: &Value| value.as_str().unwrap().chars().count();
        let marked = 2_000 + "\n… [saída truncada]".chars().count();
        assert_eq!((chars(&after[1]["input"]["content"]), &after[1]["full_content"]), (2_000, &json!({ "chars": 8_000, "lines": 1_000 })));
        assert_eq!((chars(&after[2]["output"]), &after[2]["full_chars"]), (marked, &json!(8_006)));
        assert_eq!((&after[2]["patch"], &after[2]["images"]), (&before[2]["patch"], &before[2]["images"]));
        assert_eq!((chars(&after[4]["output"]), &after[4]["full_chars"]), (marked, &json!(90_000)), "o tamanho é o de antes do primeiro corte");
        assert_eq!(after[5]["full_content"], json!({ "chars": 70_000, "lines": 9_000 }));
        assert_eq!(log(&mgr, &review)[1]["full_content"]["chars"], 8_000, "a que aguarda revisão também");
        for t in untouched.iter().chain([&engaged]) {
            assert_eq!(chars(&log(&mgr, t)[1]["input"]["content"]), 8_000, "{:?}", t.status);
        }
        assert_eq!((found("palavra"), found("saida")), (words, outputs), "a busca não muda");
        assert_eq!(store.tool_usage(chrono::DateTime::<chrono::Utc>::MIN_UTC, 10).unwrap(), usage);
    }

    #[test]
    fn rodar_de_novo_so_ve_os_eventos_novos() {
        let mgr = manager(Store::in_memory().unwrap());
        let store = &mgr.inner.store;
        let t = task(TaskStatus::Completed, 60);
        save(store, &t, 1);
        let before = crate::manager::task_data::days_ago(30);
        assert!(mgr.shorten_history(30, false).unwrap().bytes > 0);
        let once = log(&mgr, &t);
        assert!(store.history_candidates(before).unwrap().is_empty(), "a tarefa nem é relida");
        assert_eq!(mgr.shorten_history(30, false).unwrap(), HistoryReport::default());
        // Um turno depois: só os eventos dele entram.
        save(store, &t, 9);
        assert_eq!(mgr.shorten_history(30, false).unwrap().tasks, 1);
        assert_eq!(log(&mgr, &t)[..8], once);
        // Apagar a tarefa apaga a marca dela.
        store.delete_task(t.id).unwrap();
        save(store, &t, 1);
        assert_eq!(store.history_candidates(before).unwrap(), [t.id]);
    }

    #[test]
    fn desligada_nao_faz_nada_e_ligada_devolve_espaco() {
        let dir = tempfile::tempdir().unwrap();
        let mgr = manager(Store::open(&dir.path().join("av.db")).unwrap());
        for _ in 0..20 {
            save(&mgr.inner.store, &task(TaskStatus::Completed, 60), 1);
        }
        assert_eq!(mgr.history_retention().unwrap(), HistoryRetention { days: None }, "nasce desligada");
        assert_eq!(mgr.apply_history_retention().unwrap(), None);
        assert_eq!(mgr.shorten_history(30, true).unwrap().tasks, 20, "nada mudou");

        assert!(matches!(mgr.set_history_retention(HistoryRetention { days: Some(3) }), Err(ManagerError::Invalid(_))));
        assert!(matches!(mgr.shorten_history(0, true), Err(ManagerError::Invalid(_))));
        mgr.set_history_retention(HistoryRetention { days: Some(90) }).unwrap();
        assert_eq!(mgr.apply_history_retention().unwrap(), Some(HistoryReport::default()), "nenhuma parada há 90 dias");
        mgr.set_history_retention(HistoryRetention { days: Some(30) }).unwrap();
        let report = mgr.apply_history_retention().unwrap().unwrap();
        assert!(report.tasks == 20 && report.freed_bytes > 200_000, "{report:?}");
    }
}
