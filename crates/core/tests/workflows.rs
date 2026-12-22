//! Execução dos workflows com uma CLI falsa: passos em sequência e em grafo, falha, cancelamento, confirmação da
//! pessoa, passo que pergunta, ferramenta pela porta do daemon, teto de autonomia, trava contra laço e a subida do
//! daemon no meio de uma execução.
//!
//! A CLI falsa responde `eco: <o que recebeu>`; com `ESPERE` no pedido, espera o arquivo `liberar` da pasta do teste;
//! com `FALHE`, sai com erro; com `JSON`, responde `{"nota": 7}`; com `PERGUNTE`, termina perguntando.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use av_core::manager::{ConfirmAnswer, ExternalRequest, ExternalResult, ExternalStep, WorkflowOrigin, WorkflowRequest, WorkflowRunDetail, WorkflowSteps, WorkflowWait};
use av_core::workflows::{WorkflowRunStatus, WorkflowStepStatus};
use av_core::{AgentKind, Autonomy, Manager, Store, TaskFilter, TaskStatus};
use uuid::Uuid;

struct Scene {
    dir: tempfile::TempDir,
    mgr: Manager,
    project: Uuid,
}

fn fake_cli(dir: &Path) -> PathBuf {
    let gate = av_fake_cli::sh_path(&dir.join("liberar"));
    let opened = av_fake_cli::sh_path(&dir.join("abriu"));
    let body = format!(
        r#"input=$(cat | tr -d '"\\' | tr '\n' ' ')
echo '{{"type":"system","subtype":"init","session_id":"sessao-falsa","model":"fake"}}'
case "$input" in *ESPERE*) touch '{opened}'; while [ ! -f '{gate}' ]; do sleep 0.02; done;; esac
case "$input" in *FALHE*) echo 'erro do passo' >&2; exit 3;; esac
case "$input" in *PERGUNTE*) printf '%s\n' '{{"type":"result","subtype":"success","is_error":false,"result":"Pergunta: azul ou verde?\nA) Azul\nB) Verde"}}'; exit 0;; esac
case "$input" in *JSON*) printf '%s\n' '{{"type":"result","subtype":"success","is_error":false,"result":"{{\"nota\": 7}}"}}'; exit 0;; esac
printf '{{"type":"result","subtype":"success","is_error":false,"result":"eco: %s"}}\n' "$input""#
    );
    av_fake_cli::sh(&dir.join("bin").join("claude"), &body)
}

impl Scene {
    fn new() -> Scene {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("bin")).unwrap();
        let mgr = Scene::open(dir.path(), Store::in_memory().unwrap());
        let project_dir = dir.path().join("projeto");
        std::fs::create_dir_all(&project_dir).unwrap();
        let project = mgr.add_project(project_dir.to_str().unwrap(), Some("projeto".into())).unwrap().id;
        Scene { dir, mgr, project }
    }

    fn open(dir: &Path, store: Store) -> Manager {
        let bins = HashMap::from([(AgentKind::ClaudeCode, fake_cli(dir))]);
        let mgr = Manager::with_binaries(store, bins).unwrap();
        mgr.set_workflows_dir(dir.join("global"));
        mgr
    }

    /// Grava um workflow global (confiável, sem aprovação).
    fn global(&self, name: &str, steps: &str) {
        let dir = self.dir.path().join("global");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.yaml")), format!("version: 3\nname: {name}\n{steps}")).unwrap();
    }

    fn request(&self, name: &str) -> WorkflowRequest {
        WorkflowRequest { project: self.project, name: name.into(), inputs: HashMap::new(), origin: WorkflowOrigin::User }
    }

    fn start(&self, name: &str) -> Uuid {
        self.mgr.run_workflow(self.request(name)).unwrap().id
    }

    fn release(&self) {
        std::fs::write(self.dir.path().join("liberar"), "").unwrap();
    }

    async fn finished(&self, run: Uuid) -> WorkflowRunDetail {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            let (_, detail) = self.mgr.wait_workflow_run(run, Duration::from_secs(5)).await.unwrap();
            if detail.run.status.is_finished() {
                return detail;
            }
            assert!(tokio::time::Instant::now() < deadline, "a execução não terminou: {detail:#?}");
        }
    }

    /// Espera até os passos `steps` estarem rodando.
    async fn running(&self, run: Uuid, steps: &[&str]) -> WorkflowRunDetail {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let detail = self.mgr.workflow_run(run).unwrap();
                let up = |id: &str| detail.steps.iter().any(|s| s.step == id && s.status == WorkflowStepStatus::Running);
                if steps.iter().all(|s| up(s)) {
                    return detail;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("os passos não abriram")
    }

    fn step<'a>(detail: &'a WorkflowRunDetail, id: &str) -> &'a av_core::workflows::WorkflowStepRun {
        detail.steps.iter().find(|s| s.step == id).unwrap_or_else(|| panic!("sem o passo {id}"))
    }

    fn tasks_of(&self, run: Uuid) -> Vec<av_core::Task> {
        let all = self.mgr.list_tasks(1000, None, &TaskFilter::default()).unwrap();
        all.into_iter().filter(|t| t.meta.get("workflow.run") == Some(&run.to_string())).collect()
    }
}

#[tokio::test]
async fn dois_passos_em_sequencia_passam_a_saida() {
    let s = Scene::new();
    s.global(
        "seq",
        "steps:\n  - id: a\n    agent: claude\n    prompt: primeiro\n  - id: b\n    agent: claude\n    prompt: \"segundo {{ steps.a.output }}\"\n",
    );
    let run = s.start("seq");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    let a = Scene::step(&detail, "a");
    let b = Scene::step(&detail, "b");
    assert!(a.output.as_deref().unwrap().starts_with("eco: "), "{a:?}");
    let b_out = b.output.as_deref().unwrap();
    assert!(b_out.contains("segundo") && b_out.contains("eco:") && b_out.contains("primeiro"), "{b_out}");
    let tasks = s.tasks_of(run);
    assert_eq!(tasks.len(), 2);
    let task_a = tasks.iter().find(|t| Some(t.id) == a.task).unwrap();
    assert_eq!(task_a.client_ref.as_deref(), Some(format!("workflow:{run}:a").as_str()));
    assert_eq!(task_a.meta.get("workflow.step").map(String::as_str), Some("a"));
    assert_eq!(task_a.meta.get("workflow.name").map(String::as_str), Some("seq"));
}

#[tokio::test]
async fn dag_com_dois_paralelos_e_um_que_junta() {
    let s = Scene::new();
    s.global(
        "dag",
        "steps:\n  - {id: a, agent: claude, prompt: ESPERE um}\n  - {id: b, agent: claude, prompt: ESPERE dois, needs: []}\n  - id: c\n    agent: claude\n    needs: [a, b]\n    prompt: \"junta {{ steps.a.output }} e {{ steps.b.output }}\"\n",
    );
    let run = s.start("dag");
    let detail = s.running(run, &["a", "b"]).await;
    assert_eq!(Scene::step(&detail, "c").status, WorkflowStepStatus::Pending);
    s.release();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    let c = Scene::step(&detail, "c").output.clone().unwrap();
    assert!(c.contains("um") && c.contains("dois"), "{c}");

    // `max_parallel: 1`: um de cada vez, mesmo prontos os dois.
    let _ = std::fs::remove_file(s.dir.path().join("liberar"));
    s.global(
        "um-por-vez",
        "limits:\n  max_parallel: 1\nsteps:\n  - {id: a, agent: claude, prompt: ESPERE um}\n  - {id: b, agent: claude, prompt: ESPERE dois, needs: []}\n",
    );
    let run = s.start("um-por-vez");
    let detail = s.running(run, &["a"]).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(Scene::step(&s.mgr.workflow_run(run).unwrap(), "b").status, WorkflowStepStatus::Pending, "{detail:#?}");
    s.release();
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
}

#[tokio::test]
async fn falha_cancela_o_resto() {
    let s = Scene::new();
    s.global(
        "falha",
        "steps:\n  - {id: a, agent: claude, prompt: FALHE, needs: []}\n  - {id: b, agent: claude, prompt: ESPERE, needs: []}\n  - {id: c, agent: claude, prompt: fim, needs: [a, b]}\n",
    );
    let run = s.start("falha");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Failed, "{detail:#?}");
    assert!(detail.run.error.as_deref().unwrap().contains("`a` falhou"), "{:?}", detail.run.error);
    assert_eq!(Scene::step(&detail, "a").status, WorkflowStepStatus::Failed);
    assert_eq!(Scene::step(&detail, "c").status, WorkflowStepStatus::Cancelled);
    // A tarefa viva de `b` é cancelada; o passo fica cancelado quando ela para.
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let detail = s.mgr.workflow_run(run).unwrap();
            if Scene::step(&detail, "b").status == WorkflowStepStatus::Cancelled {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("o passo b não foi cancelado");
    let b_task = Scene::step(&s.mgr.workflow_run(run).unwrap(), "b").task.unwrap();
    assert_eq!(s.mgr.get_task(b_task).unwrap().status, TaskStatus::Cancelled);
}

#[tokio::test]
async fn cancelar_a_execucao_cancela_as_tarefas() {
    let s = Scene::new();
    s.global("longo", "steps:\n  - {id: a, agent: claude, prompt: ESPERE}\n  - {id: b, agent: claude, prompt: depois}\n");
    let run = s.start("longo");
    s.running(run, &["a"]).await;
    let cancelled = s.mgr.cancel_workflow_run(run).unwrap();
    assert_eq!(cancelled.status, WorkflowRunStatus::Cancelled);
    let detail = s.finished(run).await;
    assert_eq!(Scene::step(&detail, "b").status, WorkflowStepStatus::Cancelled);
    let task = Scene::step(&detail, "a").task.unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !s.mgr.get_task(task).unwrap().status.is_settled() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(s.mgr.get_task(task).unwrap().status, TaskStatus::Cancelled);
    assert!(s.mgr.cancel_workflow_run(run).is_err(), "cancelar de novo é recusado");
}


#[tokio::test]
async fn autonomia_nunca_passa_do_teto_e_tarefa_de_workflow_nao_inicia_outro() {
    let s = Scene::new();
    let preset: av_core::PresetInput =
        serde_json::from_value(serde_json::json!({ "name": "solto", "agent": "claude_code", "autonomy": "full" })).unwrap();
    s.mgr.create_preset(preset).unwrap();
    s.global(
        "teto",
        "steps:\n  - {id: a, preset: solto, prompt: um}\n  - {id: b, agent: claude, prompt: dois, permission: edit}\n  - {id: c, preset: solto, prompt: tres, permission: unattended}\n",
    );
    let run = s.start("teto");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    let autonomy = |id: &str| s.mgr.get_task(Scene::step(&detail, id).task.unwrap()).unwrap().spec.autonomy;
    assert_eq!(autonomy("a"), Autonomy::ReadOnly, "o preset `full` fica no teto só leitura do passo");
    assert_eq!(autonomy("b"), Autonomy::Full, "`edit` vale `full` (ADR 0050)");
    assert_eq!(autonomy("c"), Autonomy::Full);

    // Uma tarefa de workflow não inicia outro workflow, nem uma subtarefa dela.
    let step_task = Scene::step(&detail, "a").task.unwrap();
    let request = WorkflowRequest { origin: WorkflowOrigin::Task(step_task), ..s.request("teto") };
    let err = s.mgr.run_workflow(request).unwrap_err().to_string();
    assert!(err.contains("não inicia outro workflow"), "{err}");

    // Quem pede de uma tarefa não roda workflow com passo acima da própria autonomia.
    s.global("le", "steps:\n  - {id: a, agent: claude, prompt: ler}\n");
    let reader = s.start("le");
    s.finished(reader).await;
    let terminal = WorkflowRequest { origin: WorkflowOrigin::Terminal(Autonomy::ReadOnly), ..s.request("teto") };
    let err = s.mgr.run_workflow(terminal).unwrap_err().to_string();
    assert!(err.contains("acima da de quem pediu"), "{err}");
}

#[tokio::test]
async fn saida_json_com_schema() {
    let s = Scene::new();
    s.global(
        "json",
        "steps:\n  - id: a\n    agent: claude\n    prompt: JSON\n    output:\n      format: json\n      schema:\n        type: object\n        required: [nota]\n  - id: b\n    agent: claude\n    prompt: \"nota {{ steps.a.json.nota }}\"\n",
    );
    let run = s.start("json");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(Scene::step(&detail, "a").output_json, Some(serde_json::json!({"nota": 7})));
    assert!(Scene::step(&detail, "b").output.as_deref().unwrap().contains("nota <data>7</data>"));

    s.global(
        "json-errado",
        "steps:\n  - id: a\n    agent: claude\n    prompt: JSON\n    output:\n      format: json\n      schema:\n        required: [resumo]\n",
    );
    let run = s.start("json-errado");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Failed);
    assert!(Scene::step(&detail, "a").error.as_deref().unwrap().contains("falta o campo obrigatório `resumo`"));
}


#[tokio::test]
async fn reinicio_do_daemon_nao_duplica_a_tarefa() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("bin")).unwrap();
    let db = dir.path().join("av.db");
    let mgr = Scene::open(dir.path(), Store::open(&db).unwrap());
    let project_dir = dir.path().join("projeto");
    std::fs::create_dir_all(&project_dir).unwrap();
    let project = mgr.add_project(project_dir.to_str().unwrap(), Some("projeto".into())).unwrap().id;
    let s = Scene { dir, mgr, project };
    s.global("queda", "steps:\n  - {id: a, agent: claude, prompt: ESPERE}\n  - {id: b, agent: claude, prompt: depois}\n");
    let run = s.start("queda");
    s.running(run, &["a"]).await;
    assert_eq!(s.tasks_of(run).len(), 1);
    // A CLI do passo abriu a sessão e espera: a queda pega o passo no meio, como numa CLI real.
    tokio::time::timeout(Duration::from_secs(5), async {
        while !s.dir.path().join("abriu").exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a CLI do passo não abriu");
    tokio::time::sleep(Duration::from_millis(100)).await;

    s.mgr.shutdown().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let Scene { dir, mgr, project } = s;
    drop(mgr);
    for _ in 0..100 {
        match Store::open(&db) {
            Ok(store) => {
                drop(store);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
    let s = Scene { mgr: Scene::open(dir.path(), Store::open(&db).unwrap()), dir, project };
    s.release();
    assert_eq!(s.mgr.reconcile_workflows(), 1);
    // Uma segunda passada (outra subida) não abre nada de novo.
    s.mgr.reconcile_workflows();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    let tasks = s.tasks_of(run);
    assert_eq!(tasks.len(), 2, "uma tarefa por passo: {tasks:#?}");
    let a = tasks.iter().find(|t| t.meta["workflow.step"] == "a").unwrap();
    assert_eq!(a.id, Scene::step(&detail, "a").task.unwrap(), "o passo a continuou a mesma tarefa");
}

#[tokio::test]
async fn laco_reduce_when_e_on_error_com_a_cli_falsa() {
    let s = Scene::new();
    s.global(
        "fluxo",
        "inputs:\n  - {id: lista, default: \"[\\\"um\\\", \\\"dois\\\", \\\"FALHE\\\"]\"}\nsteps:\n  - id: doc\n    agent: claude\n    prompt: \"item {{ item }}\"\n    for_each: \"{{ inputs.lista }}\"\n    max_items: 5\n    parallel: 2\n    on_item_error: drop\n  - {id: juntar, type: reduce, needs: [doc], op: concat, separator: \" | \", from: \"{{ steps.doc.outputs.result }}\"}\n  - {id: falha, agent: claude, prompt: FALHE, needs: [], on_error: continue}\n  - {id: socorro, agent: claude, prompt: socorro, needs: [falha], when: \"failed('falha')\"}\n  - {id: pulado, agent: claude, prompt: nunca, needs: [falha]}\n",
    );
    let run = s.start("fluxo");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    let joined = Scene::step(&detail, "juntar").output.clone().unwrap();
    assert!(joined.contains("um") && joined.contains("dois") && !joined.contains("FALHE"), "{joined}");
    assert_eq!(Scene::step(&detail, "falha").status, WorkflowStepStatus::Failed);
    assert_eq!(Scene::step(&detail, "socorro").status, WorkflowStepStatus::Succeeded);
    assert_eq!(Scene::step(&detail, "pulado").status, WorkflowStepStatus::Skipped);
    assert_eq!(s.tasks_of(run).len(), 5, "três itens, falha e socorro; o reduce não abre tarefa");
}
#[tokio::test]
async fn confirm_espera_a_pessoa_sem_pendencia() {
    let s = Scene::new();
    s.global("confirma", "steps:\n  - {id: a, agent: claude, prompt: um}\n  - {id: ok, type: confirm, message: Pode?, reviews: a}\n  - {id: b, agent: claude, prompt: \"dois {{ steps.a.output }}\"}\n");
    let wait = |run: Uuid| {
        let mgr = s.mgr.clone();
        async move {
            let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
            loop {
                let (wait, detail) = mgr.wait_workflow_run(run, Duration::from_secs(5)).await.unwrap();
                if wait == WorkflowWait::WaitingHuman { return detail; }
                assert!(wait == WorkflowWait::StillRunning && tokio::time::Instant::now() < deadline, "não parou na confirmação: {detail:#?}");
            }
        }
    };
    // Aprovar segue.
    let run = s.start("confirma");
    let detail = wait(run).await;
    let ask = Scene::step(&detail, "ok").ask.clone().expect("a pergunta fica na execução");
    assert!(ask.contains("Pode?") && ask.contains("<data>eco:"), "{ask}");
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Approve(None)).unwrap();
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
    assert!(s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Approve(None)).is_err(), "só uma resposta");
    // Refazer repete o passo revisado com o comentário, e pergunta de novo; rejeitar falha.
    let run = s.start("confirma");
    wait(run).await;
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Redo("mais curto".into())).unwrap();
    let detail = wait(run).await;
    assert!(Scene::step(&detail, "a").output.as_deref().unwrap().contains("mais curto"));
    assert!(s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Redo("de novo".into())).is_err(), "uma vez só");
    let detail = s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Reject(Some("não".into()))).unwrap();
    assert_eq!(detail.run.status, WorkflowRunStatus::Failed);
}

/// Um passo que termina perguntando não acaba: a resposta da pessoa fecha outro turno, e só então o próximo abre.
#[tokio::test]
async fn passo_que_pergunta_espera_a_resposta() {
    let s = Scene::new();
    s.global("p", "steps:\n  - {id: a, agent: claude, prompt: PERGUNTE}\n  - {id: b, agent: claude, prompt: \"segue com {{ steps.a.output }}\"}\n");
    let run = s.start("p");
    let task = Scene::step(&s.running(run, &["a"]).await, "a").task.unwrap();
    tokio::time::timeout(Duration::from_secs(10), async { while !s.mgr.get_task(task).unwrap().asking { tokio::time::sleep(Duration::from_millis(20)).await; } }).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(Scene::step(&s.mgr.workflow_run(run).unwrap(), "b").status, WorkflowStepStatus::Pending);
    s.mgr.send_message(task, "azul".into()).unwrap();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert!(Scene::step(&detail, "a").output.as_deref().unwrap().contains("azul"));
}

/// Editar o workflow com a execução no meio não a afeta, nem com o daemon reiniciado.
#[tokio::test]
async fn editar_o_workflow_nao_muda_a_execucao() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("bin")).unwrap();
    let db = dir.path().join("av.db");
    let mgr = Scene::open(dir.path(), Store::open(&db).unwrap());
    let project_dir = dir.path().join("projeto");
    std::fs::create_dir_all(&project_dir).unwrap();
    let project = mgr.add_project(project_dir.to_str().unwrap(), Some("projeto".into())).unwrap().id;
    let s = Scene { dir, mgr, project };
    s.global("queda", "steps:\n  - {id: a, agent: claude, prompt: ESPERE}\n  - {id: b, agent: claude, prompt: depois}\n");
    let run = s.start("queda");
    s.running(run, &["a"]).await;
    tokio::time::timeout(Duration::from_secs(5), async { while !s.dir.path().join("abriu").exists() { tokio::time::sleep(Duration::from_millis(10)).await; } }).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    s.global("queda", "steps:\n  - {id: outro, agent: claude, prompt: nada a ver}\n");
    s.mgr.shutdown().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let Scene { dir, mgr, project } = s;
    drop(mgr);
    for _ in 0..100 { match Store::open(&db) { Ok(store) => { drop(store); break; } Err(_) => tokio::time::sleep(Duration::from_millis(20)).await } }
    let s = Scene { mgr: Scene::open(dir.path(), Store::open(&db).unwrap()), dir, project };
    s.release();
    s.mgr.reconcile_workflows();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert!(Scene::step(&detail, "b").output.as_deref().unwrap().contains("depois"));
}

/// A porta: o motor entrega o pedido montado e não sabe quem é o plugin.
struct Port { seen: std::sync::Mutex<Vec<ExternalRequest>>, runtime: tokio::runtime::Handle }
impl WorkflowSteps for Port {
    fn start(&self, mgr: &Manager, step: ExternalStep) {
        self.seen.lock().unwrap().push(step.request.clone());
        let mgr = mgr.clone();
        self.runtime.spawn_blocking(move || {
            let result = match step.request {
                ExternalRequest::Tool { tool, arguments, .. } if tool == "somar" => {
                    let n = arguments["n"].as_i64().unwrap() + 1;
                    ExternalResult::Tool { text: format!("{{\"n\":{n}}}"), json: Some(serde_json::json!({ "n": n })) }
                }
                _ => ExternalResult::Failed("ferramenta desconhecida".into()),
            };
            mgr.workflow_step_finished(step.run, &step.step, step.round, result);
        });
    }
    fn cancel(&self, _: Uuid) {}
}

#[tokio::test]
async fn passo_de_ferramenta_passa_pela_porta() {
    let s = Scene::new();
    let port = std::sync::Arc::new(Port { seen: Default::default(), runtime: tokio::runtime::Handle::current() });
    s.mgr.set_workflow_steps(port.clone());
    s.global("t", "steps:\n  - id: a\n    agent: claude\n    prompt: JSON\n    output: {format: json}\n  - id: mais\n    tool: contas__somar\n    inputs: {n: \"{{ steps.a.json.nota }}\"}\n    outputs: {n: {type: number}}\n  - {id: b, agent: claude, prompt: \"deu {{ steps.mais.outputs.n }}\", when: \"steps.mais.outputs.n == 8\"}\n");
    let detail = s.finished(s.start("t")).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert!(Scene::step(&detail, "b").output.as_deref().unwrap().contains("deu"), "{detail:#?}");
    let ExternalRequest::Tool { plugin, tool, arguments, .. } = port.seen.lock().unwrap()[0].clone() else { panic!() };
    assert_eq!((plugin.as_str(), tool.as_str(), &arguments["n"]), ("contas", "somar", &serde_json::json!(7)), "o número chega como número");
    // Ferramenta que falha falha o passo; sem plugin nenhum ligado à porta, idem.
    s.global("ruim", "steps:\n  - {id: x, tool: contas__nada}\n");
    assert!(s.finished(s.start("ruim")).await.run.error.unwrap().contains("ferramenta desconhecida"));
}
