//! Execução dos workflows com uma CLI falsa: passos em sequência e em grafo, falha, cancelamento, confirmação da
//! pessoa, passo que pergunta, ferramenta pela porta do daemon, teto de autonomia, trava contra laço, o trabalho isolado
//! passando de um passo ao outro (num repositório git de verdade), a resposta fora do formato pedida de novo e a subida
//! do daemon no meio de uma execução.
//!
//! A CLI falsa responde `eco: <o que recebeu>`; com `ESPERE` no pedido, espera o arquivo `liberar` da pasta do teste;
//! com `FALHE`, sai com erro; com `INSTAVEL`, também, até existir o arquivo `estavel`; com `JSON`, responde `{"nota": 7}`; com `PERGUNTE`, termina perguntando;
//! `GRAVE:<arquivo>=<texto>` grava o arquivo na pasta em que ela roda, e `LISTE` responde os `.txt` dela. Com `ERRE`, a
//! resposta não é JSON; pedida de novo, ela acerta, a menos que exista o arquivo `teimosa` na pasta do teste. Com `MUDO`,
//! ela espera o `liberar` antes de dizer a sessão; com o arquivo `pausa`, espera no meio da correção.
//!
//! Quem revisa um passo segue o arquivo `vereditos`, uma linha por turno (`reprova`, `falha`, `calado`, `pergunta`; sem linha, aprova), e quem
//! recebe os problemas grava `conserto.txt`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use av_core::manager::{ConfirmAnswer, ExternalRequest, ExternalResult, ExternalStep, WorkflowOrigin, WorkflowRequest, WorkflowRunDetail, WorkflowSteps, WorkflowWait};
use av_core::workflows::{ReviewPhase, WorkflowRunStatus, WorkflowStepStatus};
use av_core::{AgentKind, Autonomy, BusMessage, Manager, ManagerError, Store, TaskFilter, TaskStatus};
use uuid::Uuid;

struct Scene {
    dir: tempfile::TempDir,
    mgr: Manager,
    project: Uuid,
}

fn fake_cli(dir: &Path) -> PathBuf {
    let gate = av_fake_cli::sh_path(&dir.join("liberar"));
    let opened = av_fake_cli::sh_path(&dir.join("abriu"));
    let stubborn = av_fake_cli::sh_path(&dir.join("teimosa"));
    let paused = av_fake_cli::sh_path(&dir.join("pausa"));
    let verdicts = av_fake_cli::sh_path(&dir.join("vereditos"));
    let waits = av_fake_cli::sh_path(&dir.join("revisor-espera"));
    let stable = av_fake_cli::sh_path(&dir.join("estavel"));
    let breaks = av_fake_cli::sh_path(&dir.join("conserto-falha"));
    let body = format!(
        r#"input=$(cat | tr -d '"\\' | tr '\n' ' ')
case "$input" in *MUDO*) touch '{opened}'; while [ ! -f '{gate}' ]; do sleep 0.02; done;; esac
echo '{{"type":"system","subtype":"init","session_id":"sessao-falsa","model":"fake"}}'
say() {{ printf '{{"type":"result","subtype":"success","is_error":false,"result":"%s"}}\n' "$1"; exit 0; }}
last() {{ printf '{{"type":"result","subtype":"success","is_error":false,"result":"%s\\n%s"}}\n' "$1" "$2"; exit 0; }}
case "$input" in *"Revise o trabalho"*|*"O trabalho que você revisou"*|*"reiniciou"*)
  if [ -f '{waits}' ]; then rm '{waits}'; touch '{opened}'; while [ ! -f '{gate}' ]; do sleep 0.02; done; fi
  verdict=$(head -n 1 '{verdicts}' 2>/dev/null); if [ -n "$verdict" ]; then tail -n +2 '{verdicts}' > '{verdicts}.novo'; mv '{verdicts}.novo' '{verdicts}'; fi
  case "$verdict" in reprova) last 'falta tratar a lista vazia' AV_CHANGES;; falha) echo 'o revisor caiu' >&2; exit 3;; calado) say 'não sei dizer';; pergunta) last 'Pergunta: devolve vazio?' AV_CHANGES;; *) last 'tudo certo' AV_APPROVED;; esac;; esac
case "$input" in *"Outro agent revisou"*) if [ -f '{breaks}' ]; then exit 3; fi; echo certo > conserto.txt; say 'consertei';; esac
case "$input" in *"A pessoa leu o seu trabalho"*) say 'refiz como você pediu';; esac
case "$input" in *"não serve para o próximo passo"*ORDEM*) printf '%s\n' '{{"type":"result","subtype":"success","is_error":false,"result":"{{\"partes\": [{{\"nome\": \"a\"}}, {{\"nome\": \"b\", \"depois\": [\"a\"]}}]}}"}}'; exit 0;; esac
case "$input" in *ORDEM*) printf '%s\n' '{{"type":"result","subtype":"success","is_error":false,"result":"{{\"partes\": [{{\"nome\": \"b\", \"depois\": [\"z\"]}}]}}"}}'; exit 0;; esac
case "$input" in *GRAVE:*) rest=${{input#*GRAVE:}}; rest=${{rest%% *}}; printf '%s\n' "${{rest#*=}}" > "${{rest%%=*}}";; esac
case "$input" in *"não serve para o próximo passo"*) if [ -f '{paused}' ]; then touch '{opened}'; while [ ! -f '{gate}' ]; do sleep 0.02; done; fi; if [ -f '{stubborn}' ]; then say 'continuo em prosa'; else say '{{\"nota\": 7}}'; fi;; esac
case "$input" in *ERRE*) say 'a nota é sete';; esac
case "$input" in *LISTE*) say "arquivos: $(ls | grep 'txt$' | tr '\n' ' ')";; esac
case "$input" in *ESPERE*) touch '{opened}'; while [ ! -f '{gate}' ]; do sleep 0.02; done;; esac
case "$input" in *INSTAVEL*) if [ -f '{stable}' ]; then echo 1 > tela.txt; say 'agora foi'; else echo 'caiu' >&2; exit 3; fi;; esac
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
        WorkflowRequest::new(self.project, name, HashMap::new(), WorkflowOrigin::User)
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

    /// Com o banco em arquivo, que sobrevive a um reinício do daemon ([`Scene::restart`]).
    fn on_disk() -> Scene {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("bin")).unwrap();
        let mgr = Scene::open(dir.path(), Store::open(&dir.path().join("av.db")).unwrap());
        let project_dir = dir.path().join("projeto");
        std::fs::create_dir_all(&project_dir).unwrap();
        let project = mgr.add_project(project_dir.to_str().unwrap(), Some("projeto".into())).unwrap().id;
        Scene { dir, mgr, project }
    }

    /// O daemon desliga no meio do que roda e sobe de novo sobre o mesmo banco.
    async fn restart(self) -> Scene {
        self.mgr.shutdown().await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        let Scene { dir, mgr, project } = self;
        drop(mgr);
        let db = dir.path().join("av.db");
        for _ in 0..100 {
            match Store::open(&db) {
                Ok(store) => {
                    drop(store);
                    break;
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        Scene { mgr: Scene::open(dir.path(), Store::open(&db).unwrap()), dir, project }
    }

    /// Espera a CLI falsa que segura o turno (`ESPERE`, `MUDO`, `pausa`) avisar que abriu.
    async fn cli_opened(&self) {
        self.until("a CLI do passo abrir", || self.dir.path().join("abriu").exists()).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    /// O projeto como repositório git, com `base.txt` num commit.
    fn with_git() -> Scene {
        let s = Scene::new();
        s.commit("base.txt", "base");
        s
    }

    fn project_dir(&self) -> PathBuf {
        self.dir.path().join("projeto")
    }

    fn commit(&self, file: &str, text: &str) {
        let repo = git2::Repository::init(self.project_dir()).unwrap();
        // Checkout igual em todo sistema: o `core.autocrlf=true` global do Git do Windows trocaria o fim de linha.
        repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        std::fs::write(self.project_dir().join(file), text).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new(file)).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
        let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
        repo.commit(Some("HEAD"), &who, &who, file, &tree, &parent.iter().collect::<Vec<_>>()).unwrap();
    }

    /// Quantas worktrees o repositório do projeto registra.
    fn worktrees(&self) -> usize {
        git2::Repository::open(self.project_dir()).unwrap().worktrees().unwrap().len()
    }

    fn task(&self, detail: &WorkflowRunDetail, id: &str) -> av_core::Task {
        self.mgr.get_task(Scene::step(detail, id).task.unwrap_or_else(|| panic!("o passo {id} não abriu tarefa"))).unwrap()
    }

    /// Os arquivos que a pessoa revisa na worktree da tarefa.
    async fn reviewed(&self, task: Uuid) -> Vec<String> {
        let mut files: Vec<String> = self.mgr.task_review(task).await.unwrap().files.into_iter().map(|f| f.path).collect();
        files.sort();
        files
    }

    /// Espera a execução parar numa confirmação.
    async fn asked(&self, run: Uuid) -> WorkflowRunDetail {
        self.until("a confirmação", || self.mgr.workflow_run(run).unwrap().run.status == WorkflowRunStatus::WaitingHuman).await;
        self.mgr.workflow_run(run).unwrap()
    }

    async fn until(&self, what: &str, mut ok: impl FnMut() -> bool) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        while !ok() {
            assert!(tokio::time::Instant::now() < deadline, "não aconteceu: {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn tasks_of(&self, run: Uuid) -> Vec<av_core::Task> {
        let all = self.mgr.list_tasks(1000, None, &TaskFilter::default()).unwrap();
        all.into_iter().filter(|t| t.meta.get("workflow-run.id") == Some(&run.to_string())).collect()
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
    assert_eq!(task_a.client_ref.as_deref(), Some(format!("workflow-run:{run}:a").as_str()));
    assert_eq!(task_a.meta.get("workflow-run.step").map(String::as_str), Some("a"));
    assert_eq!(task_a.meta.get("workflow-run.name").map(String::as_str), Some("seq"));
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
async fn resposta_fora_do_formato_e_pedida_de_novo_na_mesma_conversa() {
    let s = Scene::new();
    let steps = |corrections: &str| {
        format!("steps:\n  - id: a\n    agent: claude\n    prompt: ERRE\n    output: {{format: json, schema: {{required: [nota]}}{corrections}}}\n  - {{id: b, agent: claude, prompt: \"vale {{{{ steps.a.json.nota }}}}\"}}\n")
    };
    s.global("corrige", &steps(""));
    let run = s.start("corrige");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    let a = Scene::step(&detail, "a");
    assert_eq!((&a.output_json, a.corrections, &a.error), (&Some(serde_json::json!({"nota": 7})), 1, &None));
    assert_eq!(s.task(&detail, "a").turns, 2, "o segundo turno é da mesma tarefa");
    assert!(Scene::step(&detail, "b").output.as_deref().unwrap().contains("vale <data>7</data>"));
    assert_eq!(s.tasks_of(run).len(), 2);
    // O agent fica sabendo o que estava errado e o formato.
    let events = s.mgr.events(a.task.unwrap(), None).unwrap();
    let asked = serde_json::to_string(&events).unwrap();
    assert!(asked.contains("não serve para o próximo passo do workflow: a saída do passo não é um JSON válido"), "{asked}");

    // Quem insiste no erro falha depois do limite; com `corrections: 0`, na primeira.
    std::fs::write(s.dir.path().join("teimosa"), "").unwrap();
    for (name, corrections, turns, error) in [
        ("padrao", "", 3, "não é um JSON válido, mesmo depois de 2 pedidos de correção"),
        ("um", ", corrections: 1", 2, "mesmo depois de um pedido de correção"),
        ("nenhum", ", corrections: 0", 1, "a saída do passo não é um JSON válido"),
    ] {
        s.global(name, &steps(corrections));
        let run = s.start(name);
        let detail = s.finished(run).await;
        assert_eq!(detail.run.status, WorkflowRunStatus::Failed, "{name}");
        assert_eq!(s.task(&detail, "a").turns, turns, "{name}");
        assert!(Scene::step(&detail, "a").error.as_deref().unwrap().ends_with(error), "{name}: {:?}", Scene::step(&detail, "a").error);
        assert_eq!(Scene::step(&detail, "b").status, WorkflowStepStatus::Cancelled);
    }
}

#[tokio::test]
async fn cada_item_do_laco_corrige_a_propria_resposta() {
    let s = Scene::new();
    s.global(
        "itens",
        "inputs:\n  - {id: l, default: '[\"x\", \"y\"]'}\nsteps:\n  - {id: a, agent: claude, prompt: \"ERRE {{ item }}\", for_each: \"{{ inputs.l }}\", max_items: 2, parallel: 2, output: {format: json}, outputs: {nota: {type: number}}}\n",
    );
    let run = s.start("itens");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(Scene::step(&detail, "a").output_json, Some(serde_json::json!([{"nota": 7}, {"nota": 7}])));
    assert_eq!((Scene::step(&detail, "a[0]").corrections, Scene::step(&detail, "a[1]").corrections), (1, 1));
    assert_eq!(s.tasks_of(run).len(), 2);
}

/// Um passo de agent que escreve.
fn writer(id: &str, prompt: &str, extra: &str) -> String {
    format!("  - {{id: {id}, agent: claude, permission: edit, prompt: \"{prompt}\"{extra}}}\n")
}

#[tokio::test]
async fn o_passo_seguinte_continua_na_worktree_do_anterior() {
    let s = Scene::with_git();
    let steps = writer("implementar", "GRAVE:novo.txt=feito ERRE", ", worktree: true, output: {format: json}")
        + "  - {id: ok, type: confirm, message: Pode?, reviews: implementar}\n"
        + &writer("testar", "GRAVE:teste.txt=ok LISTE", "")
        + "  - {id: revisar, agent: claude, prompt: LISTE}\n";
    s.global("cadeia", &format!("steps:\n{steps}"));
    let run = s.start("cadeia");
    s.asked(run).await;
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Approve(None)).unwrap();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    for id in ["testar", "revisar"] {
        assert_eq!(Scene::step(&detail, id).output.as_deref(), Some("arquivos: base.txt novo.txt teste.txt "), "{id}");
    }
    assert!(!s.project_dir().join("novo.txt").exists(), "nada chega à pasta do projeto sem a pessoa mesclar");

    // Uma worktree só, da tarefa que a abriu: é nela que a pessoa revisa o trabalho de todos.
    let (owner, tester, reviewer) = (s.task(&detail, "implementar"), s.task(&detail, "testar"), s.task(&detail, "revisar"));
    for id in ["implementar", "testar", "revisar"] {
        assert_eq!(Scene::step(&detail, id).worktrees, [owner.id], "{id}");
    }
    assert_eq!((owner.status, tester.status, reviewer.status), (TaskStatus::Review, TaskStatus::Completed, TaskStatus::Completed));
    assert_eq!((&tester.worktree, tester.spec.cwd.as_str()), (&None, owner.worktree.as_ref().unwrap().dir.as_str()));
    assert_eq!(s.reviewed(owner.id).await, ["novo.txt", "teste.txt"]);

    // Quem continua sabe o que já tem ali e, mesmo só lendo, vê o diff.
    assert!(tester.spec.prompt.contains("passos anteriores: `implementar`. Parta delas."), "{}", tester.spec.prompt);
    assert!(reviewer.spec.prompt.contains("`implementar`, `testar`"), "{}", reviewer.spec.prompt);
    assert_eq!((Manager::uses_review(&owner), Manager::uses_review(&reviewer)), (false, true));
    let diff = av_core::orchestration::changes(&s.mgr, reviewer.id, &serde_json::json!({})).await.unwrap();
    assert!(diff.contains("+feito") && diff.contains("+ok"), "{diff}");
    assert!(av_core::orchestration::changes(&s.mgr, owner.id, &serde_json::json!({})).await.is_err());

    s.mgr.merge_worktree(owner.id).await.unwrap();
    assert!(s.project_dir().join("novo.txt").exists() && s.project_dir().join("teste.txt").exists());
}

#[tokio::test]
async fn quem_depende_de_dois_trabalhos_isolados_recebe_os_dois() {
    let s = Scene::with_git();
    let isolated = ", worktree: true, needs: []";
    let steps = writer("backend", "GRAVE:back.txt=1", isolated)
        + &writer("frontend", "GRAVE:front.txt=1", isolated)
        + &writer("integrar", "LISTE", ", worktree: true, needs: [backend, frontend]")
        + "  - {id: revisar, agent: claude, prompt: LISTE, needs: [backend, integrar]}\n";
    s.global("junta", &format!("steps:\n{steps}"));
    let run = s.start("junta");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    for id in ["integrar", "revisar"] {
        assert_eq!(Scene::step(&detail, id).output.as_deref(), Some("arquivos: back.txt base.txt front.txt "), "{id}");
    }
    let joined = s.task(&detail, "integrar");
    assert_eq!(Scene::step(&detail, "revisar").worktrees, [joined.id], "a de `integrar` já tem o trabalho de `backend`");
    assert_eq!(s.reviewed(joined.id).await, ["back.txt", "front.txt"]);
    let diff = av_core::orchestration::changes(&s.mgr, joined.id, &serde_json::json!({ "path": "back.txt" })).await.unwrap();
    assert!(diff.contains("+1"), "{diff}");

    // Sobra uma revisão: as worktrees que `integrar` já contém são encerradas.
    let (back, front) = (s.task(&detail, "backend").id, s.task(&detail, "frontend").id);
    s.until("as origens encerradas", || {
        [back, front].iter().all(|id| s.mgr.get_task(*id).unwrap().status == TaskStatus::Completed)
    })
    .await;
    let closed = s.mgr.get_task(back).unwrap().worktree.unwrap();
    assert!(closed.commit.is_some() && !Path::new(&closed.path).exists());
    assert_eq!(s.mgr.get_task(joined.id).unwrap().status, TaskStatus::Review);
    s.mgr.merge_worktree(joined.id).await.unwrap();
    assert!(s.project_dir().join("back.txt").exists() && s.project_dir().join("front.txt").exists());
}

#[tokio::test]
async fn conflito_na_juncao_falha_o_passo_e_a_retomada_usa_o_acerto() {
    let s = Scene::with_git();
    let isolated = ", worktree: true, needs: []";
    let steps = writer("backend", "GRAVE:base.txt=um", isolated)
        + &writer("frontend", "GRAVE:base.txt=dois", isolated)
        + &writer("integrar", "LISTE", ", worktree: true, needs: [backend, frontend]");
    s.global("conflito", &format!("steps:\n{steps}"));
    let run = s.start("conflito");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Failed, "{detail:#?}");
    let step = Scene::step(&detail, "integrar");
    let error = step.error.as_deref().unwrap();
    assert!(error.contains("não deu para juntar o trabalho do passo `frontend`") && error.contains("conflito em base.txt"), "{error}");
    assert_eq!((step.task, step.worktrees.len()), (None, 0));
    // As origens continuam para a pessoa revisar, e a worktree que não serviu saiu.
    let (back, front) = (s.task(&detail, "backend"), s.task(&detail, "frontend"));
    assert_eq!((back.status, front.status), (TaskStatus::Review, TaskStatus::Review));
    assert_eq!(s.worktrees(), 2);

    // A pessoa acerta pela conversa e retoma: só a junção roda de novo.
    s.mgr.send_message(front.id, "GRAVE:base.txt=um".into()).unwrap();
    s.until("o acerto", || s.mgr.get_task(front.id).unwrap().status == TaskStatus::Review).await;
    let again = s.mgr.resume_workflow_run(run, WorkflowOrigin::User).unwrap().id;
    let detail = s.finished(again).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(s.tasks_of(again).len(), 1);
    let joined = s.task(&detail, "integrar").worktree.unwrap();
    assert_eq!(std::fs::read_to_string(Path::new(&joined.path).join("base.txt")).unwrap(), "um\n");
}

#[tokio::test]
async fn os_itens_isolados_de_um_laco_se_juntam_no_passo_seguinte() {
    let s = Scene::with_git();
    let steps = writer("fazer", "GRAVE:item{{ item_index }}.txt=x", ", worktree: true, for_each: \"{{ inputs.l }}\", max_items: 3, parallel: 2")
        + &writer("juntar", "LISTE", ", worktree: true");
    s.global("laco", &format!("inputs:\n  - {{id: l, default: '[\"a\", \"b\", \"c\"]'}}\nsteps:\n{steps}"));
    let run = s.start("laco");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(Scene::step(&detail, "juntar").output.as_deref(), Some("arquivos: base.txt item0.txt item1.txt item2.txt "));
    assert_eq!(Scene::step(&detail, "fazer").worktrees.len(), 3);
}

#[tokio::test]
async fn refazer_um_passo_isolado_continua_na_worktree_dele() {
    let s = Scene::with_git();
    let steps = writer("implementar", "GRAVE:novo.txt=feito", ", worktree: true")
        + "  - {id: ok, type: confirm, message: Pode?, reviews: implementar}\n"
        + &writer("fim", "LISTE", "");
    s.global("refaz", &format!("steps:\n{steps}"));
    let run = s.start("refaz");
    let first = s.task(&s.asked(run).await, "implementar");
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Redo("falta o teste".into())).unwrap();
    s.until("a nova rodada", || Scene::step(&s.mgr.workflow_run(run).unwrap(), "implementar").task.is_some_and(|id| id != first.id)).await;
    let detail = s.asked(run).await;
    let second = s.task(&detail, "implementar");
    assert_eq!((&second.worktree, second.spec.cwd.as_str()), (&None, first.worktree.as_ref().unwrap().dir.as_str()));
    assert!(second.spec.prompt.contains("já tem mudanças da versão anterior deste passo"), "{}", second.spec.prompt);
    assert_eq!(Scene::step(&detail, "implementar").worktrees, [first.id]);
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Approve(None)).unwrap();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(Scene::step(&detail, "fim").output.as_deref(), Some("arquivos: base.txt novo.txt "));
    assert_eq!(s.worktrees(), 1, "nenhuma worktree fica para trás");
}

#[tokio::test]
async fn mesclar_no_meio_da_execucao_vale_e_descartar_falha_o_seguinte() {
    let s = Scene::with_git();
    let steps = writer("implementar", "GRAVE:novo.txt=feito", ", worktree: true")
        + "  - {id: ok, type: confirm, message: Pode?}\n"
        + &writer("depois", "GRAVE:mais.txt=x LISTE", "");
    s.global("meio", &format!("steps:\n{steps}"));

    // Mesclada, o passo seguinte abre outra a partir do projeto, que já tem o trabalho: nunca a pasta do projeto.
    let run = s.start("meio");
    let first = s.task(&s.asked(run).await, "implementar").id;
    s.mgr.merge_worktree(first).await.unwrap();
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Approve(None)).unwrap();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(Scene::step(&detail, "depois").output.as_deref(), Some("arquivos: base.txt mais.txt novo.txt "));
    let next = s.task(&detail, "depois");
    assert_eq!((next.status, s.reviewed(next.id).await), (TaskStatus::Review, vec!["mais.txt".to_owned()]));
    assert!(!s.project_dir().join("mais.txt").exists());

    // Descartada, o trabalho não existe mais: o passo falha dizendo, e a retomada refaz quem o perdeu.
    let run = s.start("meio");
    let first = s.task(&s.asked(run).await, "implementar").id;
    s.mgr.discard_worktree(first).await.unwrap();
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Approve(None)).unwrap();
    let detail = s.finished(run).await;
    let error = Scene::step(&detail, "depois").error.clone().unwrap();
    assert!(error.contains("o trabalho isolado do passo `implementar` foi descartado"), "{error}");
    let again = s.mgr.resume_workflow_run(run, WorkflowOrigin::User).unwrap().id;
    let detail = s.asked(again).await;
    let redone = Scene::step(&detail, "implementar");
    assert!(redone.resumed_from.is_none() && redone.task != Some(first), "{redone:?}");
}

#[tokio::test]
async fn a_worktree_nao_some_debaixo_de_um_passo() {
    let s = Scene::with_git();
    let steps = writer("implementar", "GRAVE:novo.txt=feito", ", worktree: true") + &writer("lento", "ESPERE", "");
    s.global("trava", &format!("steps:\n{steps}"));
    let run = s.start("trava");
    let owner = s.task(&s.running(run, &["lento"]).await, "implementar").id;
    for refused in [s.mgr.merge_worktree(owner).await.map(drop), s.mgr.discard_worktree(owner).await.map(drop), s.mgr.delete_task(owner)] {
        let error = refused.unwrap_err().to_string();
        assert!(error.contains("o passo `lento` do workflow trava ainda usa esta worktree"), "{error}");
    }
    s.release();
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
    s.mgr.merge_worktree(owner).await.unwrap();
}

#[tokio::test]
async fn o_passo_espera_a_worktree_em_que_a_pessoa_continuou_a_conversa() {
    let s = Scene::with_git();
    let steps = writer("implementar", "GRAVE:novo.txt=feito", ", worktree: true")
        + "  - {id: ok, type: confirm, message: Pode?}\n"
        + &writer("depois", "LISTE", "");
    s.global("espera", &format!("steps:\n{steps}"));
    let run = s.start("espera");
    let owner = s.task(&s.asked(run).await, "implementar").id;
    // A pessoa pede um ajuste na conversa e aprova antes de ele acabar.
    s.mgr.send_message(owner, "GRAVE:ajuste.txt=x ESPERE".into()).unwrap();
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Approve(None)).unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(Scene::step(&s.mgr.workflow_run(run).unwrap(), "depois").status, WorkflowStepStatus::Pending);
    s.release();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(Scene::step(&detail, "depois").output.as_deref(), Some("arquivos: ajuste.txt base.txt novo.txt "));
}


#[tokio::test]
async fn reinicio_do_daemon_nao_duplica_a_tarefa() {
    let s = Scene::on_disk();
    s.global("queda", "steps:\n  - {id: a, agent: claude, prompt: ESPERE}\n  - {id: b, agent: claude, prompt: depois}\n");
    let run = s.start("queda");
    s.running(run, &["a"]).await;
    assert_eq!(s.tasks_of(run).len(), 1);
    // A CLI do passo abriu a sessão e espera: a queda pega o passo no meio, como numa CLI real.
    s.cli_opened().await;
    let s = s.restart().await;
    s.release();
    assert_eq!(s.mgr.reconcile_workflows(), 1);
    // Uma segunda passada (outra subida) não abre nada de novo.
    s.mgr.reconcile_workflows();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    let tasks = s.tasks_of(run);
    assert_eq!(tasks.len(), 2, "uma tarefa por passo: {tasks:#?}");
    let a = tasks.iter().find(|t| t.meta["workflow-run.step"] == "a").unwrap();
    assert_eq!(a.id, Scene::step(&detail, "a").task.unwrap(), "o passo a continuou a mesma tarefa");
}

#[tokio::test]
async fn reinicio_antes_da_sessao_abre_de_novo_a_worktree_com_o_trabalho_junto() {
    let s = Scene::on_disk();
    s.commit("base.txt", "base");
    let isolated = ", worktree: true, needs: []";
    let steps = writer("backend", "GRAVE:back.txt=1", isolated)
        + &writer("frontend", "GRAVE:front.txt=1", isolated)
        + &writer("integrar", "MUDO LISTE", ", worktree: true, needs: [backend, frontend]");
    s.global("junta-queda", &format!("steps:\n{steps}"));
    let run = s.start("junta-queda");
    s.running(run, &["integrar"]).await;
    s.cli_opened().await;
    let s = s.restart().await;
    s.release();
    assert_eq!(s.mgr.reconcile_workflows(), 1);
    s.mgr.reconcile_workflows();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(Scene::step(&detail, "integrar").output.as_deref(), Some("arquivos: back.txt base.txt front.txt "));
    assert_eq!(s.tasks_of(run).len(), 4, "backend, frontend e duas de integrar");
}

#[tokio::test]
async fn reinicio_no_meio_da_correcao_termina_na_mesma_conversa() {
    let s = Scene::on_disk();
    std::fs::write(s.dir.path().join("pausa"), "").unwrap();
    s.global("corrige-queda", "steps:\n  - {id: a, agent: claude, prompt: ERRE, output: {format: json}}\n");
    let run = s.start("corrige-queda");
    s.cli_opened().await;
    assert_eq!(Scene::step(&s.mgr.workflow_run(run).unwrap(), "a").corrections, 1);
    let s = s.restart().await;
    s.release();
    assert_eq!(s.mgr.reconcile_workflows(), 1);
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    // A conversa retomada respondeu em prosa, e o segundo pedido acertou.
    assert_eq!((Scene::step(&detail, "a").corrections, s.tasks_of(run).len()), (2, 1));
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
    s.global("confirma", "steps:\n  - {id: a, agent: claude, prompt: um}\n  - {id: ok, type: confirm, message: \"Pode? {{ steps.a.output }}\", reviews: a}\n  - {id: b, agent: claude, prompt: \"dois {{ steps.a.output }}\"}\n");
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
    // Aprovar segue. O barramento avisa quando a pergunta abre e quando a execução acaba.
    let mut bus = s.mgr.subscribe();
    let run = s.start("confirma");
    let detail = wait(run).await;
    let ask = Scene::step(&detail, "ok").ask.clone().expect("a pergunta fica na execução");
    assert_eq!((ask.message.as_str(), ask.reviews.as_deref()), ("Pode? eco: um", Some("a")), "a pessoa lê sem as marcas de dado");
    s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Approve(None)).unwrap();
    assert_eq!(s.finished(run).await.run.status, WorkflowRunStatus::Succeeded);
    let again = s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Approve(None));
    assert!(matches!(again, Err(ManagerError::Conflict(_))), "só uma resposta: {again:?}");
    let mut notices = Vec::new();
    while let Ok(msg) = bus.try_recv() {
        if let BusMessage::WorkflowRunChanged { run: changed, notice: Some(notice) } = msg {
            assert_eq!((changed, notice.workflow.as_str()), (run, "confirma"));
            notices.push((notice.status, notice.detail));
        }
    }
    let expected = [(WorkflowRunStatus::WaitingHuman, "Pode? eco: um".to_owned()), (WorkflowRunStatus::Succeeded, String::new())];
    assert_eq!(notices, expected);
    // Refazer repete o passo revisado com a resposta recusada e o comentário, quantas vezes a pessoa pedir.
    let run = s.start("confirma");
    wait(run).await;
    for (comment, refused) in [("mais curto", "<data>eco: um</data>"), ("sem o título", "mais curto")] {
        s.mgr.answer_workflow(run, "ok", ConfirmAnswer::Redo(comment.into())).unwrap();
        let detail = wait(run).await;
        let output = Scene::step(&detail, "a").output.clone().unwrap();
        assert!(output.contains(comment) && output.contains(refused), "{output}");
    }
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
    assert_eq!(Scene::step(&s.mgr.workflow_run(run).unwrap(), "a").question, Some(task), "a tela leva à pergunta");
    s.mgr.send_message(task, "azul".into()).unwrap();
    let detail = s.finished(run).await;
    assert_eq!(Scene::step(&detail, "a").question, None);
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert!(Scene::step(&detail, "a").output.as_deref().unwrap().contains("azul"));
}

/// A pergunta sobrevive ao reinício do daemon: ela não vira a resposta do passo.
#[tokio::test]
async fn passo_que_pergunta_espera_a_resposta_tambem_depois_do_reinicio() {
    let s = Scene::on_disk();
    s.global("p", "steps:\n  - {id: a, agent: claude, prompt: PERGUNTE}\n  - {id: b, agent: claude, prompt: \"segue com {{ steps.a.output }}\"}\n");
    let run = s.start("p");
    let task = Scene::step(&s.running(run, &["a"]).await, "a").task.unwrap();
    s.until("a pergunta", || s.mgr.workflow_run(run).unwrap().run.waiting_since.is_some()).await;
    let s = s.restart().await;
    s.mgr.reconcile_workflows();
    let detail = s.mgr.workflow_run(run).unwrap();
    assert_eq!((Scene::step(&detail, "a").status, Scene::step(&detail, "b").status), (WorkflowStepStatus::Running, WorkflowStepStatus::Pending));
    s.mgr.send_message(task, "azul".into()).unwrap();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert!(Scene::step(&detail, "a").output.as_deref().unwrap().contains("azul"));
}

/// O prazo não corre enquanto a pessoa não responde, e volta a correr depois.
#[tokio::test]
async fn o_prazo_para_enquanto_o_passo_pergunta() {
    let s = Scene::new();
    s.global("p", "limits: {max_duration: 3s}\nsteps:\n  - {id: a, agent: claude, prompt: PERGUNTE}\n  - {id: b, agent: claude, prompt: ESPERE}\n");
    let run = s.start("p");
    let task = Scene::step(&s.running(run, &["a"]).await, "a").task.unwrap();
    s.until("a pergunta", || s.mgr.workflow_run(run).unwrap().run.waiting_since.is_some()).await;
    tokio::time::sleep(Duration::from_millis(3_200)).await;
    assert_eq!(s.mgr.workflow_run(run).unwrap().run.status, WorkflowRunStatus::Running);
    // A resposta religa o relógio na hora: um turno que não acaba também tem prazo.
    s.mgr.send_message(task, "ESPERE".into()).unwrap();
    let detail = s.finished(run).await;
    assert!(detail.run.error.as_deref().unwrap().contains("max_duration"), "{detail:#?}");
    assert_ne!(Scene::step(&detail, "a").status, WorkflowStepStatus::Succeeded);
}

#[tokio::test]
async fn apagar_a_tarefa_que_pergunta_falha_o_passo() {
    let s = Scene::new();
    s.global("p", "steps:\n  - {id: a, agent: claude, prompt: PERGUNTE}\n  - {id: b, agent: claude, prompt: segue}\n");
    let run = s.start("p");
    let task = Scene::step(&s.running(run, &["a"]).await, "a").task.unwrap();
    s.until("a pergunta", || s.mgr.workflow_run(run).unwrap().run.waiting_since.is_some()).await;
    s.mgr.delete_task(task).unwrap();
    let detail = s.mgr.workflow_run(run).unwrap();
    assert_eq!(detail.run.status, WorkflowRunStatus::Failed, "{detail:#?}");
    assert!(Scene::step(&detail, "a").error.as_deref().unwrap().contains("apagada"));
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

/// O tipo de passo que o daemon não executa é recusado antes de a execução existir: nenhum passo de agent é gasto à toa.
#[tokio::test]
async fn passo_que_o_daemon_nao_executa_e_recusado_no_comeco() {
    struct OnlyTools;
    impl WorkflowSteps for OnlyTools {
        fn start(&self, _: &Manager, _: ExternalStep) {}
        fn cancel(&self, _: Uuid) {}
        fn runs(&self, step: &av_core::workflows::StepKind) -> bool {
            matches!(step, av_core::workflows::StepKind::Tool(_))
        }
    }
    let s = Scene::new();
    s.global("c", "steps:\n  - {id: a, agent: claude, prompt: um}\n  - {id: b, run: [git, status], effects: {files: read}}\n");
    s.mgr.set_workflow_steps(std::sync::Arc::new(OnlyTools));
    let refused = s.mgr.run_workflow(s.request("c")).unwrap_err().to_string();
    assert!(refused.contains("`b` é do tipo `command`"), "{refused}");
    assert!(s.mgr.workflow_runs(&Default::default()).unwrap().is_empty() && s.mgr.workflows().unwrap()[0].errors[0].code == "step_unavailable");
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
                ExternalRequest::Command(_) => {
                    ExternalResult::Command(av_core::workflows::call::CommandReply { exit_code: Some(0), ..Default::default() })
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

/// Um comando só passa por uma worktree: o passo seguinte continua no trabalho mais novo que chega a ele.
#[tokio::test]
async fn comando_na_worktree_de_um_passo_nao_desvia_o_seguinte() {
    let s = Scene::with_git();
    let port = std::sync::Arc::new(Port { seen: Default::default(), runtime: tokio::runtime::Handle::current() });
    s.mgr.set_workflow_steps(port);
    let steps = writer("a", "GRAVE:a.txt=um", ", worktree: true")
        + &writer("b", "GRAVE:b.txt=dois", ", worktree: true, needs: [a]")
        + "  - {id: c, run: [ls], worktree: a, needs: [b], effects: {files: read}}\n"
        + &writer("d", "LISTE", ", needs: [c]");
    s.global("desvio", &format!("steps:\n{steps}"));
    let detail = s.finished(s.start("desvio")).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    let output = Scene::step(&detail, "d").output.clone().unwrap();
    assert!(["a.txt", "b.txt", "base.txt"].iter().all(|file| output.contains(&format!(" {file} "))), "{output}");
}

/// Os vereditos de quem revisa, um por turno.
fn verdicts(s: &Scene, list: &[&str]) {
    std::fs::write(s.dir.path().join("vereditos"), list.iter().map(|v| format!("{v}\n")).collect::<String>()).unwrap();
}

/// Um passo isolado que escreve `um.txt`, com a revisão `review`.
fn reviewed_step(review: &str) -> String {
    format!("steps:\n{}", writer("fazer", "GRAVE:um.txt=1", &format!(", worktree: true, review: {{{review}}}")))
}

#[tokio::test]
async fn os_problemas_da_revisao_voltam_a_quem_fez_na_mesma_conversa() {
    let s = Scene::with_git();
    s.global("revisado", &reviewed_step("agent: claude, prompt: Olhe os testes"));
    verdicts(&s, &["reprova"]);
    let run = s.start("revisado");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    let row = Scene::step(&detail, "fazer");
    assert_eq!(row.output.as_deref(), Some("consertei"), "vale a resposta depois da correção");
    let review = row.review.as_ref().unwrap();
    assert_eq!((review.rounds, review.phase), (1, ReviewPhase::Done));
    // Uma conversa de cada lado, com dois turnos.
    let worker = s.task(&detail, "fazer");
    let reviewer = s.mgr.get_task(review.task.unwrap()).unwrap();
    assert_eq!((s.tasks_of(run).len(), worker.turns, reviewer.turns), (2, 2, 2));
    assert_eq!(reviewer.spec.cwd, worker.run_dir(), "quem revisa trabalha na pasta de quem fez");
    assert!(Manager::uses_review(&reviewer) && Manager::uses_review_form(&reviewer) && !Manager::uses_review_form(&worker));
    assert!(reviewer.spec.prompt.contains("Olhe os testes") && reviewer.spec.prompt.contains("GRAVE:um.txt=1"), "{}", reviewer.spec.prompt);
    assert_eq!(s.reviewed(worker.id).await, ["conserto.txt", "um.txt"]);
}

#[tokio::test]
async fn sem_mais_correcoes_a_pessoa_decide_e_pode_mandar_refazer() {
    let s = Scene::with_git();
    s.global("revisado", &reviewed_step("agent: claude, rounds: 1"));
    verdicts(&s, &["reprova", "reprova"]);
    let run = s.start("revisado");
    let asked = s.asked(run).await;
    let row = Scene::step(&asked, "fazer");
    let ask = row.ask.as_ref().unwrap();
    assert!(ask.message.contains("depois de 1 correção"), "{}", ask.message);
    assert_eq!(ask.reason, Some(av_core::workflows::AskReason::Rejected { rounds: 1 }), "a tela traduz pelo motivo");
    assert_eq!((ask.reviews.as_deref(), row.output.as_deref()), (Some("fazer"), Some("consertei")), "a pessoa vê o que foi feito");
    // O que ela escreve direto na conversa de quem fez também conta.
    let worker = s.task(&asked, "fazer").id;
    let mine = av_core::MessageOptions { from_user: true, ..Default::default() };
    s.mgr.send_message_with(worker, "mude também o título".into(), mine).unwrap();
    s.until("a resposta à mensagem dela", || s.mgr.get_task(worker).is_ok_and(|t| t.turns == 3 && t.status.is_settled())).await;
    s.mgr.answer_workflow(run, "fazer", ConfirmAnswer::Redo("trate a lista vazia".into())).unwrap();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(Scene::step(&detail, "fazer").output.as_deref(), Some("refiz como você pediu"));
    assert_eq!((s.task(&detail, "fazer").turns, s.tasks_of(run).len()), (4, 2));
    // Quem revisa fica sabendo do pedido da pessoa: sem isso, mandaria desfazer o que ela quis.
    let reviewer = Scene::step(&detail, "fazer").review.as_ref().unwrap().task.unwrap();
    let told = s.mgr.events(reviewer, None).unwrap().into_iter().any(|e| {
        matches!(e.kind, av_core::EventKind::UserMessage { ref text, .. } if text.contains("Vale sobre ele") && text.contains("mude também o título") && text.contains("trate a lista vazia"))
    });
    assert!(told, "o pedido da pessoa não chegou a quem revisa");

    // Rejeitar falha o passo, e o trabalho continua na worktree.
    verdicts(&s, &["reprova", "reprova"]);
    let run = s.start("revisado");
    s.asked(run).await;
    s.mgr.answer_workflow(run, "fazer", ConfirmAnswer::Reject(Some("não serve".into()))).unwrap();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Failed);
    assert!(Scene::step(&detail, "fazer").error.as_deref().unwrap().contains("não serve"));
    assert_eq!(s.reviewed(s.task(&detail, "fazer").id).await, ["conserto.txt", "um.txt"]);
}

#[tokio::test]
async fn a_revisao_que_nao_se_resolve_segue_o_on_reject() {
    let s = Scene::with_git();
    // (vereditos, on_reject, como o passo acaba, o que o erro diz)
    let cases: [(&[&str], &str, WorkflowStepStatus, &str); 6] = [
        // Reprova e pergunta: o resultado vale, e a execução não fica parada na conversa de quem revisa.
        (&["pergunta"], "fail", WorkflowStepStatus::Failed, "devolve vazio?"),
        (&["reprova"], "fail", WorkflowStepStatus::Failed, "falta tratar a lista vazia"),
        (&["reprova"], "continue", WorkflowStepStatus::Succeeded, ""),
        (&["falha", "falha"], "fail", WorkflowStepStatus::Failed, "não terminou"),
        (&["falha"], "fail", WorkflowStepStatus::Succeeded, ""),
        (&["calado"], "fail", WorkflowStepStatus::Failed, "sem dizer"),
    ];
    for (n, (list, on_reject, status, error)) in cases.into_iter().enumerate() {
        let name = format!("caso-{n}");
        s.global(&name, &reviewed_step(&format!("agent: claude, rounds: 0, on_reject: {on_reject}")));
        verdicts(&s, list);
        let detail = s.finished(s.start(&name)).await;
        let row = Scene::step(&detail, "fazer");
        assert_eq!(row.status, status, "{name}: {row:#?}");
        if list == ["pergunta"] {
            assert!(s.mgr.get_task(row.review.as_ref().unwrap().task.unwrap()).unwrap().asking);
        }
        assert!(row.error.clone().unwrap_or_default().contains(error), "{name}: {:?}", row.error);
    }
    // A correção que cai não derruba o trabalho que já existia: a pessoa decide.
    s.global("queda", &reviewed_step("agent: claude"));
    verdicts(&s, &["reprova"]);
    std::fs::write(s.dir.path().join("conserto-falha"), "").unwrap();
    let run = s.start("queda");
    let asked = s.asked(run).await;
    assert!(Scene::step(&asked, "fazer").ask.as_ref().unwrap().message.contains("A correção pedida não terminou"));
    s.mgr.answer_workflow(run, "fazer", ConfirmAnswer::Approve(None)).unwrap();
    let detail = s.finished(run).await;
    assert_eq!((detail.run.status, Scene::step(&detail, "fazer").output.as_deref()), (WorkflowRunStatus::Succeeded, Some("eco: GRAVE:um.txt=1")));
}

/// Um laço isolado sobre `partes`, com `extra` no passo.
fn parts(list: &str, extra: &str) -> String {
    format!(
        "inputs:\n  - {{id: partes, default: '{list}'}}\nsteps:\n{}",
        writer("fazer", "{{ item.pedido }}", &format!(", worktree: true, for_each: \"{{{{ inputs.partes }}}}\", max_items: 5, parallel: 2, item_id: nome{extra}"))
    )
}

#[tokio::test]
async fn cada_item_espera_a_aprovacao_da_pessoa() {
    let s = Scene::with_git();
    let list = r#"[{"nome": "API", "pedido": "GRAVE:api.txt=1"}, {"nome": "Tela", "pedido": "GRAVE:tela.txt=1"}, {"nome": "Texto", "pedido": "GRAVE:texto.txt=1"}]"#;
    s.global("partes", &parts(list, ", review: {confirm: true}"));
    let run = s.start("partes");
    // Quem espera a pessoa não ocupa a vez de quem ainda vai rodar.
    s.until("as três partes esperarem", || s.mgr.workflow_run(run).unwrap().steps.iter().filter(|r| r.ask.is_some()).count() == 3).await;
    let asked = s.mgr.workflow_run(run).unwrap();
    assert_eq!(asked.run.status, WorkflowRunStatus::WaitingHuman);
    assert_eq!(Scene::step(&asked, "fazer[1]").label.as_deref(), Some("Tela"));
    assert!(s.task(&asked, "fazer[1]").title.unwrap().contains(": Tela · "));
    s.mgr.answer_workflow(run, "fazer[0]", ConfirmAnswer::Approve(None)).unwrap();
    s.mgr.answer_workflow(run, "fazer[2]", ConfirmAnswer::Approve(None)).unwrap();
    assert_eq!(s.mgr.workflow_run(run).unwrap().run.status, WorkflowRunStatus::WaitingHuman, "falta uma");
    s.mgr.answer_workflow(run, "fazer[1]", ConfirmAnswer::Redo("troque o título".into())).unwrap();
    s.until("a parte refeita voltar", || Scene::step(&s.mgr.workflow_run(run).unwrap(), "fazer[1]").ask.is_some()).await;
    s.mgr.answer_workflow(run, "fazer[1]", ConfirmAnswer::Approve(None)).unwrap();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(Scene::step(&detail, "fazer").output_json, Some(serde_json::json!([
        "eco: <data>GRAVE:api.txt=1</data>", "refiz como você pediu", "eco: <data>GRAVE:texto.txt=1</data>"
    ])));
}

#[tokio::test]
async fn um_item_espera_o_outro_e_parte_do_trabalho_dele() {
    let s = Scene::with_git();
    // `Tela` vem antes na lista e só roda depois de `API`, com o arquivo dela na pasta.
    let list = r#"[{"nome": "Tela", "pedido": "LISTE", "depois": ["API"]}, {"nome": "API", "pedido": "GRAVE:api.txt=1", "depois": []}, {"nome": "Solta", "pedido": "LISTE"}]"#;
    s.global("ordem", &parts(list, ", item_needs: depois"));
    let detail = s.finished(s.start("ordem")).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(Scene::step(&detail, "fazer[0]").output.as_deref(), Some("arquivos: api.txt base.txt "));
    assert_eq!(Scene::step(&detail, "fazer[2]").output.as_deref(), Some("arquivos: base.txt "), "a solta não vê o trabalho das outras");

    // O que esperava um item que falhou não abre; os outros seguem.
    let list = r#"[{"nome": "API", "pedido": "FALHE"}, {"nome": "Tela", "pedido": "x", "depois": ["API"]}, {"nome": "Fim", "pedido": "x", "depois": ["Tela"]}, {"nome": "Solta", "pedido": "LISTE"}]"#;
    s.global("queda", &parts(list, ", item_needs: depois, on_item_error: continue"));
    let run = s.start("queda");
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert!(Scene::step(&detail, "fazer[1]").error.as_deref().unwrap().contains("esperava `API`"));
    assert!(Scene::step(&detail, "fazer[2]").error.as_deref().unwrap().contains("esperava `Tela`"));
    assert_eq!(s.tasks_of(run).len(), 2);

    // A ordem impossível falha antes de abrir qualquer tarefa.
    let list = r#"[{"nome": "a", "pedido": "x", "depois": ["b"]}, {"nome": "b", "pedido": "x", "depois": ["a"]}]"#;
    s.global("circulo", &parts(list, ", item_needs: depois"));
    let run = s.start("circulo");
    let detail = s.finished(run).await;
    assert!(Scene::step(&detail, "fazer").error.as_deref().unwrap().contains("em círculo: a, b"), "{detail:#?}");
    assert!(s.tasks_of(run).is_empty());
}

#[tokio::test]
async fn a_lista_com_ordem_errada_volta_a_quem_a_escreveu() {
    let s = Scene::with_git();
    let steps = "steps:\n  - {id: dividir, agent: claude, prompt: ORDEM, output: {format: json, schema: {type: object, title: ORDEM}}}\n".to_owned()
        + &writer("fazer", "eu {{ item.nome }}", ", worktree: true, needs: [dividir], for_each: \"{{ steps.dividir.json.partes }}\", max_items: 5, item_id: nome, item_needs: depois");
    s.global("plano", &steps);
    let detail = s.finished(s.start("plano")).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(Scene::step(&detail, "dividir").corrections, 1);
    for (id, name) in [("fazer[0]", "eu <data>a"), ("fazer[1]", "eu <data>b")] {
        assert!(Scene::step(&detail, id).output.as_deref().unwrap().contains(name), "{detail:#?}");
    }
}

#[tokio::test]
async fn cancelar_e_reiniciar_no_meio_da_revisao() {
    let s = Scene::on_disk();
    s.global("revisado", "steps:\n  - {id: fazer, agent: claude, permission: edit, prompt: x, review: {agent: claude}}\n");
    std::fs::write(s.dir.path().join("revisor-espera"), "").unwrap();
    let run = s.start("revisado");
    s.cli_opened().await;
    s.mgr.cancel_workflow_run(run).unwrap();
    let detail = s.finished(run).await;
    let reviewer = Scene::step(&detail, "fazer").review.as_ref().unwrap().task.unwrap();
    s.until("a revisão parar", || s.mgr.get_task(reviewer).unwrap().status == TaskStatus::Cancelled).await;
    s.until("o passo fechar", || Scene::step(&s.mgr.workflow_run(run).unwrap(), "fazer").status == WorkflowStepStatus::Cancelled).await;

    std::fs::remove_file(s.dir.path().join("abriu")).unwrap();
    std::fs::write(s.dir.path().join("revisor-espera"), "").unwrap();
    let run = s.start("revisado");
    s.cli_opened().await;
    let s = s.restart().await;
    assert_eq!(s.mgr.reconcile_workflows(), 1);
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    assert_eq!(s.tasks_of(run).len(), 2, "a mesma conversa de revisão continua");
}

/// Retomar não paga de novo o que já está pronto: só o item que não terminou roda, e quem dependia dos prontos parte do trabalho deles.
#[tokio::test]
async fn a_retomada_do_laco_aproveita_os_itens_prontos() {
    let s = Scene::with_git();
    let list = r#"[{"nome": "API", "pedido": "GRAVE:api.txt=1"}, {"nome": "Tela", "pedido": "ESPERE", "depois": ["API"]}, {"nome": "Fim", "pedido": "LISTE", "depois": ["Tela"]}]"#;
    s.global("partes", &parts(list, ", item_needs: depois"));
    let run = s.start("partes");
    s.until("a Tela abrir", || s.dir.path().join("abriu").exists()).await;
    s.mgr.cancel_workflow_run(run).unwrap();
    let before = s.finished(run).await;
    std::fs::write(s.dir.path().join("liberar"), "").unwrap();
    let again = s.mgr.resume_workflow_run(run, WorkflowOrigin::User).unwrap().id;
    let detail = s.finished(again).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    let kept: Vec<bool> = (0..3).map(|k| Scene::step(&detail, &format!("fazer[{k}]")).resumed_from.is_some()).collect();
    assert_eq!(kept, [true, false, false]);
    assert_eq!(Scene::step(&detail, "fazer[0]").task, Scene::step(&before, "fazer[0]").task, "a conversa é a mesma");
    assert_eq!(s.tasks_of(again).len(), 2);
    assert_eq!(Scene::step(&detail, "fazer[2]").output.as_deref(), Some("arquivos: api.txt base.txt "));
}

/// Uma receita termina bem com uma parte que falhou. Retomar refaz só ela, em cima do que a junção já tinha, e junta de novo.
#[tokio::test]
async fn retomar_a_que_terminou_com_uma_parte_que_falhou_refaz_so_ela() {
    let s = Scene::with_git();
    let list = r#"[{"nome": "API", "pedido": "GRAVE:api.txt=1"}, {"nome": "Tela", "pedido": "INSTAVEL", "depois": ["API"]}]"#;
    let join = writer("juntar", "LISTE {{ steps.fazer.outputs.result }}", ", worktree: true");
    s.global("receita", &format!("{}\n{join}", parts(list, ", item_needs: depois, on_item_error: continue").trim_end()));
    let run = s.start("receita");
    let first = s.finished(run).await;
    assert_eq!(first.run.status, WorkflowRunStatus::Succeeded, "{first:#?}");
    assert_eq!(first.run.cause, Some(av_core::workflows::WorkflowCause::WithFailures { names: vec!["Tela".into()] }));
    assert_eq!(first.run.error.as_deref(), Some("concluída com falhas: Tela"));
    // A parte pronta foi absorvida pela junção: sobra uma revisão só.
    let part = s.task(&first, "fazer[0]").id;
    s.until("a parte ser absorvida", || s.mgr.get_task(part).unwrap().meta.contains_key("workflow-run.absorbed")).await;
    std::fs::write(s.dir.path().join("estavel"), "").unwrap();
    let again = s.mgr.resume_workflow_run(run, WorkflowOrigin::User).unwrap().id;
    let detail = s.finished(again).await;
    assert_eq!((detail.run.status, &detail.run.cause), (WorkflowRunStatus::Succeeded, &None), "{detail:#?}");
    let api = Scene::step(&detail, "fazer[0]");
    assert!(api.resumed_from.is_some() && api.task == Some(part));
    assert_eq!(api.worktrees, Scene::step(&first, "juntar").worktrees, "o trabalho dela está na junção");
    let joined = s.task(&detail, "juntar").id;
    assert_eq!(s.reviewed(joined).await, ["api.txt", "tela.txt"]);
    assert_eq!(s.tasks_of(again).len(), 2, "a parte que falhou e a junção");
}

/// A pessoa muda a divisão antes de aprovar: os passos seguintes recebem a dela, com as mesmas conferências da resposta do agent.
#[tokio::test]
async fn aprovar_com_a_divisao_mudada_pela_pessoa() {
    let s = Scene::new();
    let steps = "steps:\n  - {id: dividir, agent: claude, prompt: ORDEM, output: {format: json, schema: {type: object, title: ORDEM, required: [partes], properties: {partes: {type: array, minItems: 1}}}}}\n  - {id: ok, type: confirm, message: Confira, reviews: dividir}\n  - {id: fazer, agent: claude, prompt: \"eu {{ item.nome }}\", for_each: \"{{ steps.dividir.json.partes }}\", max_items: 5, item_id: nome, item_needs: depois}\n";
    s.global("plano", steps);
    let run = s.start("plano");
    s.running(run, &["ok"]).await;
    let edited = |answer: serde_json::Value| ConfirmAnswer::ApproveEdited { comment: None, answer };
    // Fora do schema ou com uma ordem impossível: recusada, e a pergunta continua aberta.
    for (bad, why) in [
        (serde_json::json!({ "partes": [] }), "schema"),
        (serde_json::json!({ "partes": [{ "nome": "b", "depois": ["a"] }] }), "partes"),
    ] {
        let error = s.mgr.answer_workflow(run, "ok", edited(bad)).unwrap_err().to_string();
        assert!(error.contains(why), "{error}");
        let detail = s.mgr.workflow_run(run).unwrap();
        assert!(Scene::step(&detail, "ok").ask.is_some() && !Scene::step(&detail, "dividir").edited, "{detail:#?}");
    }
    s.mgr.answer_workflow(run, "ok", edited(serde_json::json!({ "partes": [{ "nome": "só esta" }] }))).unwrap();
    let detail = s.finished(run).await;
    assert_eq!(detail.run.status, WorkflowRunStatus::Succeeded, "{detail:#?}");
    let split = Scene::step(&detail, "dividir");
    assert!(split.edited && split.output_intact() && split.output.as_deref().unwrap().contains("só esta"), "{split:#?}");
    assert_eq!(detail.steps.iter().filter(|r| r.step.starts_with("fazer[")).count(), 1);
    assert!(Scene::step(&detail, "fazer[0]").output.as_deref().unwrap().contains("só esta"));
}

/// Os anexos do pedido vão com cada passo de agent, menos o que os dispensa, e a retomada os leva junto.
#[tokio::test]
async fn os_anexos_do_pedido_chegam_a_cada_passo() {
    let s = Scene::new();
    s.mgr.set_attachments_dir(s.dir.path().join("anexos"));
    s.global("ver", "steps:\n  - {id: olhar, agent: claude, prompt: olhe}\n  - {id: resumir, agent: claude, prompt: resuma, attachments: false}\n  - {id: fechar, agent: claude, prompt: FALHE}\n");
    let file = s.mgr.save_pending_attachment(Some("tela.txt"), "text/plain", b"um print").unwrap().name;
    let missing = WorkflowRequest { attachments: vec!["0-nao-existe.txt".into()], ..s.request("ver") };
    assert!(s.mgr.run_workflow(missing).is_err());
    let run = s.mgr.run_workflow(WorkflowRequest { attachments: vec![file.clone()], ..s.request("ver") }).unwrap();
    assert_eq!((run.attachments.len(), &run.attachments[0].name), (1, &file));
    assert_eq!(s.mgr.read_attachment(run.id, &file).unwrap().0, b"um print");
    let files = |detail: &WorkflowRunDetail, step: &str| {
        let dir = s.mgr.attachments_dir(Scene::step(detail, step).task.unwrap());
        std::fs::read_dir(dir).map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().ends_with("tela.txt")).count()).unwrap_or_default()
    };
    let detail = s.finished(run.id).await;
    assert_eq!((files(&detail, "olhar"), files(&detail, "resumir"), files(&detail, "fechar")), (1, 0, 1));
    let again = s.mgr.resume_workflow_run(run.id, WorkflowOrigin::User).unwrap();
    assert!(again.attachments.len() == 1 && again.attachments[0].name.ends_with("tela.txt"), "{again:?}");
    let detail = s.finished(again.id).await;
    assert_eq!(files(&detail, "fechar"), 1);
}

/// O passo que cita a entrada do pedido leva as partes fora do texto, na repetição e na revisão também. Os outros, não.
#[tokio::test]
async fn as_partes_do_pedido_vao_com_o_passo_que_o_cita() {
    let s = Scene::with_git();
    s.global("pedir", "inputs: [{id: pedido, type: text, required: true}, {id: tom}]\nsteps:\n  - {id: outro, agent: claude, prompt: olhe}\n  - {id: a, agent: claude, prompt: \"FALHE {{ inputs.pedido }}\"}\n");
    s.global("revisado", &format!("inputs: [{{id: pedido, required: true}}]\n{}", reviewed_step("agent: claude").replace("GRAVE:um.txt=1", "GRAVE:um.txt=1 {{ inputs.pedido }}")));
    s.global("duas", "inputs: [{id: a, required: true}, {id: b, required: true}]\nsteps:\n  - {id: x, agent: claude, prompt: oi}\n");
    let parts: Vec<av_core::model::MessagePart> =
        serde_json::from_value(serde_json::json!([{ "type": "reference", "kind": "item", "label": "#1 Painel", "text": "conteúdo-citado" }])).unwrap();
    let asked = |name: &str, text: &str| WorkflowRequest {
        parts: parts.clone(), inputs: HashMap::from([("pedido".to_owned(), text.to_owned())]), ..s.request(name)
    };
    let run = s.mgr.run_workflow(asked("pedir", "Arrume isto")).unwrap();
    assert_eq!((run.inputs["pedido"].as_str(), &run.parts), ("Arrume isto", &parts));
    let detail = s.finished(run.id).await;
    let (step, other) = (s.task(&detail, "a"), s.task(&detail, "outro"));
    assert_eq!((&step.spec.parts, other.spec.parts.len()), (&parts, 0));
    assert!(step.spec.prompt.starts_with("FALHE Arrume isto") && !step.spec.prompt.contains("conteúdo-citado"), "{}", step.spec.prompt);
    // A busca acha pelo nome, e não pelo conteúdo.
    assert_eq!((s.mgr.search("Painel", 10, None).unwrap().len(), s.mgr.search("conteúdo-citado", 10, None).unwrap().len()), (1, 0));
    let again = s.mgr.resume_workflow_run(run.id, WorkflowOrigin::User).unwrap();
    assert_eq!((again.inputs["pedido"].as_str(), &again.parts), ("Arrume isto", &parts));
    assert_eq!(s.task(&s.finished(again.id).await, "a").spec.parts, parts);

    // O agent as recebe no fim, e quem revisa também.
    let run = s.mgr.run_workflow(asked("revisado", "")).unwrap();
    assert_eq!(run.inputs["pedido"], "", "só a referência já é um pedido");
    let detail = s.finished(run.id).await;
    let reviewer = s.mgr.get_task(Scene::step(&detail, "fazer").review.as_ref().unwrap().task.unwrap()).unwrap();
    assert_eq!((&s.task(&detail, "fazer").spec.parts, &reviewer.spec.parts), (&parts, &parts));
    assert!(!reviewer.spec.prompt.contains("conteúdo-citado") && reviewer.spec.full_prompt().ends_with("conteúdo-citado\"}]"), "{}", reviewer.spec.prompt);

    s.global("padrao", "inputs: [{id: pedido, required: true, default: Revise}]\nsteps:\n  - {id: x, agent: claude, prompt: \"{{ inputs.pedido }}\"}\n");
    let run = s.mgr.run_workflow(asked("padrao", "")).unwrap();
    assert_eq!((run.inputs["pedido"].as_str(), &run.parts), ("Revise", &parts), "sem texto, vale o padrão da entrada");
    s.finished(run.id).await;

    let refused = s.mgr.run_workflow(WorkflowRequest { inputs: HashMap::new(), ..asked("duas", "") }).unwrap_err();
    assert!(refused.to_string().contains("partes do pedido"), "{refused}");
}

/// O agendamento de um workflow: as entradas são conferidas ao salvar, a hora marcada abre uma execução só, a que ainda roda
/// segura a próxima, e o workflow apagado desliga o agendamento.
#[tokio::test]
async fn agendamento_roda_o_workflow() {
    use av_core::schedules::{Recurrence, ScheduleInput, ScheduleTarget};
    let s = Scene::new();
    s.global("semanal", "inputs: [{id: alvo, required: true}]\nsteps:\n  - {id: a, agent: claude, prompt: \"ESPERE {{ inputs.alvo }}\"}\n");
    let target = |inputs: &[(&str, &str)]| ScheduleTarget::Workflow {
        project_id: s.project,
        workflow: "semanal".into(),
        inputs: inputs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
    };
    let input = |target| ScheduleInput { name: "Toda hora".into(), enabled: None, recurrence: Recurrence::Interval { minutes: 60 }, target, catch_up: Some(true), skip_if_running: None };
    let error = s.mgr.save_schedule(None, input(target(&[]))).unwrap_err().to_string();
    assert!(error.contains("alvo"), "{error}");
    let schedule = s.mgr.save_schedule(None, input(target(&[("alvo", "README")]))).unwrap();
    let due = schedule.next_run.unwrap();
    let opened = s.mgr.fire_schedule(schedule.id, due).unwrap().unwrap();
    let run = opened.workflow().expect("abre um workflow").clone();
    assert_eq!((run.origin_id, run.inputs["alvo"].as_str()), (Some(schedule.id), "README"));
    let saved = s.mgr.schedule(schedule.id).unwrap();
    assert_eq!((saved.last_task, saved.last_workflow, saved.last_workflow_status), (None, Some(run.id), Some(WorkflowRunStatus::Running)));

    let next = saved.next_run.unwrap();
    assert!(s.mgr.fire_schedule(schedule.id, next).unwrap().is_none(), "a anterior ainda roda");
    s.release();
    s.finished(run.id).await;
    // O mesmo pedido, como numa queda entre abrir e gravar, devolve a mesma execução.
    let request = WorkflowRequest { client_ref: Some("a mesma hora".into()), inputs: run.inputs.clone().into_iter().collect(), ..s.request("semanal") };
    let first = s.mgr.run_workflow(request.clone()).unwrap();
    assert_eq!(s.mgr.run_workflow(request).unwrap().id, first.id);
    s.finished(first.id).await;

    std::fs::remove_file(s.dir.path().join("global/semanal.yaml")).unwrap();
    let next = s.mgr.schedule(schedule.id).unwrap().next_run.unwrap();
    assert!(s.mgr.fire_schedule(schedule.id, next).unwrap().is_none());
    let gone = s.mgr.schedule(schedule.id).unwrap();
    assert!(!gone.enabled && gone.last_error.as_deref().unwrap().contains("semanal"), "{gone:?}");
}

/// O pedido que cita a pasta do projeto pelo caminho inteiro mandaria o agent gravar por fora da cópia isolada: quem faz e quem revisa são
/// avisados. Na pasta do projeto, ou sem o caminho, não há o que dizer.
#[tokio::test]
async fn o_caminho_do_projeto_no_pedido_vira_aviso_na_copia_isolada() {
    let s = Scene::with_git();
    let steps = "inputs: [{id: pedido, required: true}]\nsteps:\n  - {id: isolado, agent: claude, permission: full, worktree: true, prompt: \"{{ inputs.pedido }}\", review: {agent: claude}}\n  - {id: projeto, agent: claude, worktree: false, prompt: \"{{ inputs.pedido }}\"}\n";
    s.global("caminho", steps);
    let project = s.mgr.projects().unwrap()[0].path.clone();
    let run = |text: String| s.mgr.run_workflow(WorkflowRequest { inputs: HashMap::from([("pedido".to_owned(), text)]), ..s.request("caminho") }).unwrap().id;
    let warned = |task: Uuid| s.mgr.get_task(task).unwrap().spec.prompt.contains("Não entre na original");
    for (text, expected) in [(format!("Crie {project}/a.py"), true), ("Crie a.py".to_owned(), false)] {
        let detail = s.finished(run(text)).await;
        let isolated = Scene::step(&detail, "isolado");
        let reviewer = isolated.review.as_ref().unwrap().task.unwrap();
        assert_eq!((warned(isolated.task.unwrap()), warned(reviewer)), (expected, expected));
        assert!(!warned(Scene::step(&detail, "projeto").task.unwrap()));
    }
}
