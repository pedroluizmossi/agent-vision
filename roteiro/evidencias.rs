//! Um daemon isolado que roda workflows por arquivo de comando, para os prints do PR (veja o LEIA.md). Não é do projeto.
use std::collections::HashMap;
use std::path::PathBuf;

use av_core::manager::{ConfirmAnswer, WorkflowOrigin, WorkflowRequest};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let dir = PathBuf::from(std::env::args().nth(1).expect("pasta"));
    let mut config = av_daemon::Config::from_env()?;
    let manager = av_core::Manager::open_with_limits(&config.db_path, config.limits)?;
    config.token = av_daemon::token::load_or_create(&config.db_path)?;
    let listener = tokio::net::TcpListener::bind(config.addr).await?;
    manager.enable_orchestration(&format!("http://{}/mcp", listener.local_addr()?));
    manager.set_workflows_dir(dir.join("workflows"));
    let project = match manager.projects()?.into_iter().next() {
        Some(project) => project.id,
        None => manager.add_project(&dir.join("loja").display().to_string(), Some("loja".into()))?.id,
    };
    let app = av_daemon::router(manager.clone(), &config);
    tokio::spawn(async move { axum::serve(listener, app).await });
    println!("no ar em {}", config.addr);
    let (input, output) = (dir.join("comando"), dir.join("resposta"));
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let Ok(line) = std::fs::read_to_string(&input) else { continue };
        std::fs::remove_file(&input)?;
        let words: Vec<&str> = line.split_whitespace().collect();
        let answer = match words.as_slice() {
            ["roda", name] => {
                let request = WorkflowRequest { project, name: name.to_string(), inputs: HashMap::new(), origin: WorkflowOrigin::User };
                manager.run_workflow(request).map(|run| run.id.to_string()).map_err(|e| e.to_string())
            }
            ["aprova", run, step] => {
                manager.answer_workflow(run.parse()?, step, ConfirmAnswer::Approve(None)).map(|_| "ok".to_owned()).map_err(|e| e.to_string())
            }
            ["estado", run] => manager
                .workflow_run(run.parse()?)
                .map(|d| serde_json::json!({ "status": d.run.status, "error": d.run.error, "steps": d.steps }).to_string())
                .map_err(|e| e.to_string()),
            _ => Err("comando desconhecido".into()),
        };
        std::fs::write(&output, answer.unwrap_or_else(|e| format!("ERRO {e}")))?;
    }
}
