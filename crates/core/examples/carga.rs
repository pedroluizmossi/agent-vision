//! Mede o armazenamento real com dados sintéticos num banco temporário.
use std::time::Instant;

use anyhow::{Result, bail};
use av_core::{EventKind, Store, Task, TaskEvent, TaskStatus, store::StoreFilter};
use chrono::{Duration, Utc};
use uuid::Uuid;

fn medir<T>(nome: &str, mut consulta: impl FnMut() -> Result<T>) -> Result<()> {
    consulta()?;
    let mut tempos = Vec::new();
    for _ in 0..40 {
        let inicio = Instant::now();
        std::hint::black_box(consulta()?);
        tempos.push(inicio.elapsed());
    }
    tempos.sort();
    println!("{nome}: p50 {:?}, p95 {:?}", tempos[19], tempos[37]);
    Ok(())
}

fn main() -> Result<()> {
    let (total, ativas) = match std::env::args().nth(1).as_deref() {
        None | Some("pequeno") => (100, 2),
        Some("medio") => (5_000, 10),
        Some("grande") => (25_000, 25),
        Some("estresse") => (100_000, 50),
        _ => bail!("use pequeno, medio, grande ou estresse"),
    };
    let pasta = tempfile::tempdir()?;
    let caminho = pasta.path().join("carga.db");
    let banco = Store::open(&caminho)?;
    let inicio = Instant::now();
    let base = "2026-01-01T00:00:00Z".parse::<chrono::DateTime<Utc>>()?;
    for i in 1..=total {
        let criada = base + Duration::minutes(i);
        let estado = if i <= ativas {
            TaskStatus::Running
        } else if i % 100 == 0 {
            TaskStatus::Failed
        } else {
            TaskStatus::Completed
        };
        let tarefa: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(i as u128), "agent": "codex", "cwd": format!("projeto-{}", i % 20),
            "prompt": format!("Analise o módulo {i} e atualize os testes"), "status": estado,
            "created_at": criada, "started_at": criada, "finished_at": estado.is_settled().then_some(criada + Duration::seconds(55))
        }))?;
        banco.save_task(&tarefa)?;
        let eventos: Vec<_> = (1..=50)
            .map(|seq| TaskEvent {
                task_id: tarefa.id,
                seq,
                ts: criada + Duration::seconds(seq as i64),
                kind: EventKind::UserMessage {
                    text: format!("Verifique a etapa {seq} do módulo {i}"),
                    attachments: vec![],
                    message_id: None, from: None, author: None, by_tool: false,
                },
            })
            .collect();
        banco.append_events(&eventos)?;
    }
    println!(
        "{total} tarefas ({ativas} ativas), {} eventos em {:?}",
        total * 50,
        inicio.elapsed()
    );
    let filtro = StoreFilter {
        chat: Some(false),
        ..Default::default()
    };
    medir("início", || banco.dashboard_tasks())?;
    medir("lista", || banco.list_tasks(50, None, &filtro))?;
    medir("contagens", || banco.task_counts(&filtro))?;
    let falhas = StoreFilter {
        status: Some(TaskStatus::Failed),
        ..filtro
    };
    medir("falhas", || banco.list_tasks(50, None, &falhas))?;
    medir("eventos", || banco.tail_events(Uuid::from_u128(1), 50))?;
    drop(banco);
    println!("Banco fechado: {} bytes", caminho.metadata()?.len());
    Ok(())
}
