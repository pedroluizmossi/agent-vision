//! Bancos de versões anteriores com as tabelas de funcionalidades que saíram do app: abrem, os projetos e itens
//! citados nelas continuam editáveis e removíveis, e as linhas ficam para quem voltar à versão anterior.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use av_core::work::{WorkAction, WorkFields, WorkKind};
use av_core::{AgentKind, Manager, Store, SubmitOptions, TaskSpec};
use uuid::Uuid;

/// As tabelas removidas, como a 0.42 as criava.
const OLD_TABLES: &str = "
    CREATE TABLE templates (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, data TEXT NOT NULL);
    CREATE TABLE work_continuous (project_id TEXT PRIMARY KEY, data TEXT NOT NULL);
    CREATE TABLE work_continuous_seen (
        project_id TEXT NOT NULL, origin TEXT NOT NULL, version TEXT NOT NULL, title TEXT NOT NULL,
        at TEXT NOT NULL, outcome TEXT NOT NULL, task TEXT, detail TEXT,
        PRIMARY KEY (project_id, origin, version)
    );";
const NAMES: [&str; 3] = ["templates", "work_continuous", "work_continuous_seen"];

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-old-db-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

fn open(db: &Path, bin: &Path) -> Manager {
    Manager::with_binaries(Store::open(db).unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin.to_owned())])).unwrap()
}

fn rows(db: &Path, table: &str) -> i64 {
    let conn = rusqlite::Connection::open(db).unwrap();
    conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn banco_antigo_com_funcionalidades_removidas_abre_e_deixa_remover_o_projeto() {
    let root = folder();
    let db = root.join("av.db");
    let bin = av_fake_cli::sh(&root.join("claude"), r#"echo '{"type":"result","subtype":"success","result":"Certo."}'"#);
    let mgr = open(&db, &bin);
    let project = mgr.add_project(folder().to_str().unwrap(), None).unwrap();
    let fields = |title: &str| WorkFields { title: title.into(), ..Default::default() };
    let item = mgr.create_work_item(project.id, WorkKind::Task, fields("Antiga")).unwrap();
    // A tarefa que o trabalho contínuo abriu, com a origem em `meta` e no `client_ref`.
    let spec: TaskSpec = serde_json::from_value(serde_json::json!({ "agent": "claude_code", "prompt": "faça", "cwd": project.path })).unwrap();
    let options = SubmitOptions {
        client_ref: Some(format!("continuous:{}:v1", item.id)),
        meta: [("continuous.project".to_owned(), project.id.to_string())].into(),
        ..Default::default()
    };
    let task = mgr.submit_with(spec, options).unwrap().0.id;
    for _ in 0..200 {
        if mgr.get_task(task).unwrap().status.is_settled() { break; }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    mgr.shutdown().await;
    drop(mgr);

    let conn = rusqlite::Connection::open(&db).unwrap();
    for name in NAMES {
        let found: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE name = ?1", [name], |r| r.get(0)).unwrap();
        assert_eq!(found, 0, "um banco novo não cria {name}");
    }
    conn.execute_batch(OLD_TABLES).unwrap();
    let (project_id, origin) = (project.id.to_string(), format!("local:{}", item.id));
    let template = serde_json::json!({ "id": Uuid::new_v4(), "name": "Rodar testes", "agent": "codex", "prompt": "rode", "project_id": project_id });
    conn.execute("INSERT INTO templates VALUES (?1, 'Rodar testes', ?2)", [&Uuid::new_v4().to_string(), &template.to_string()]).unwrap();
    conn.execute("INSERT INTO work_continuous VALUES (?1, '{\"mode\":\"active\"}')", [&project_id]).unwrap();
    conn.execute(
        "INSERT INTO work_continuous_seen VALUES (?1, ?2, 'v1', 'Antiga', '2026-12-20T00:00:00Z', 'started', ?3, NULL)",
        [&project_id, &origin, &task.to_string()],
    ).unwrap();
    drop(conn);

    let mgr = open(&db, &bin);
    let old = mgr.get_task(task).unwrap();
    assert_eq!(old.meta["continuous.project"], project_id);
    assert!(av_core::client_ref_from_api("continuous:x").is_err(), "o prefixo segue reservado");
    mgr.update_work_item(project.id, item.id, fields("Editada")).unwrap();
    mgr.set_work_external(project.id, item.id, None).unwrap();
    assert!(mgr.transition_work_item(project.id, item.id, WorkAction::Reopen, false).is_err(), "o item em aberto segue as regras de sempre");
    mgr.delete_task(task).unwrap();
    mgr.remove_project(project.id).unwrap();
    assert!(mgr.projects().unwrap().is_empty());
    drop(mgr);
    for name in NAMES {
        assert_eq!(rows(&db, name), 1, "{name} fica como estava");
    }
}

/// As tabelas das esperas, dos gatilhos e dos pedidos do assistente, como a 0.44 as criava.
const OLD_COLUMNS: &str = "
    CREATE TABLE task_watches (
        id TEXT PRIMARY KEY, waiter TEXT NOT NULL, target TEXT NOT NULL, title TEXT NOT NULL, state TEXT NOT NULL, outcome TEXT,
        deadline TEXT NOT NULL, reason TEXT, sent_turn INTEGER, woken INTEGER NOT NULL DEFAULT 0, service INTEGER NOT NULL DEFAULT 0,
        pull TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL
    );
    CREATE TABLE bot_seen (
        bot_id TEXT NOT NULL, trigger_id TEXT NOT NULL, home TEXT NOT NULL, number INTEGER NOT NULL,
        head_sha TEXT NOT NULL, state TEXT NOT NULL, at TEXT NOT NULL,
        PRIMARY KEY(bot_id, trigger_id, home, number)
    );
    CREATE TABLE assistant_actions (
        id TEXT PRIMARY KEY, task_id TEXT NOT NULL, tool TEXT NOT NULL, summary TEXT NOT NULL, arguments TEXT NOT NULL, state TEXT NOT NULL,
        reason TEXT, result TEXT, decided_by TEXT, created_at TEXT NOT NULL, decided_at TEXT, guarded INTEGER NOT NULL DEFAULT 0
    );
    INSERT INTO assistant_actions (id, task_id, tool, summary, arguments, state, created_at)
        VALUES ('p', 't', 'project_add', 'Cadastrar', '{}', 'pending', '2026-12-01T00:00:00Z');
    INSERT INTO task_watches (id, waiter, target, title, state, deadline, created_at, updated_at)
        VALUES ('a', 'b', 'c', 'Antiga', 'waiting', '2099-01-01T00:00:00Z', '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z');
    INSERT INTO bot_seen VALUES ('bot', 'gatilho', 'github.com/acme/api', 7, 'abc', 'open', '2026-12-01T00:00:00Z');";

#[test]
fn as_tabelas_da_versao_anterior_ganham_as_colunas_novas_sem_perder_linhas() {
    let db = folder().join("av.db");
    rusqlite::Connection::open(&db).unwrap().execute_batch(OLD_COLUMNS).unwrap();
    // Abrir duas vezes: a migração já feita não repete.
    for _ in 0..2 {
        drop(Store::open(&db).unwrap());
    }
    let conn = rusqlite::Connection::open(&db).unwrap();
    let one = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
    assert_eq!(one("SELECT workflow FROM task_watches WHERE id = 'a' AND state = 'waiting'"), 0);
    assert_eq!(one("SELECT failed FROM bot_seen WHERE number = 7 AND state = 'open'"), 0);
    assert_eq!(one("SELECT count(*) FROM assistant_actions WHERE state = 'pending' AND expires_at IS NULL"), 1);
}
