//! Os avisos ao agent (ADR 0105), a volta depois do limite do plano (ADR 0106), a tarefa sugerida e o fecho, com a CLI falsa.
mod provider;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use av_core::manager::{AgentHelpersPatch, LIMIT_MESSAGE, SUGGESTED_META};
use av_core::problems::ProblemKind;
use av_core::suggestions::{SuggestionAction, SuggestionState};
use av_core::turn_notes::TurnNote;
use av_core::{AgentKind, EventKind, FailureKind, Manager, RESUME_MESSAGE, Store, Task, TaskSpec, TaskStatus};
use chrono::Utc;
use serde_json::json;
use uuid::Uuid;

struct Scene {
    dir: tempfile::TempDir,
    mgr: Manager,
}

/// Guarda o pedido inteiro em `pedidos`. `espera` segura o turno até `go`; com `limite` na pasta, o plano recusa e a renovação é a
/// hora escrita nele.
const CLI: &str = r#"prompt=$(cat)
printf '%s\n====\n' "$prompt" >> "$ctl/pedidos"
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
case "$prompt" in *"gh pr create"*)
  echo '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"gh pr create --fill"}}]}}'
  echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"https://github.com/acme/app/pull/2"}]}}' ;;
esac
case "$prompt" in "/troca de branch"*) echo 'ref: refs/heads/fix' > .git/HEAD ;; esac
case "$prompt" in espera*) while [ -d "$ctl" ] && [ ! -f "$ctl/go" ]; do sleep 0.02; done ;; esac
if [ -f "$ctl/limite" ]; then
  echo '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":'"$(cat "$ctl/limite")"',"rateLimitType":"'"$(cat "$ctl/janela" 2>/dev/null || echo five_hour)"'"}}'
  echo '{"type":"result","subtype":"success","is_error":true,"result":"Claude AI usage limit reached"}'
  exit 1
fi
echo '{"type":"result","subtype":"success","is_error":false,"result":"feito"}'"#;

impl Scene {
    fn new() -> Self {
        Self::with(Store::in_memory().unwrap())
    }

    fn with(store: Store) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("app")).unwrap();
        let body = format!("ctl=\"{}\"\n{CLI}", av_fake_cli::sh_path(dir.path()));
        let bin = av_fake_cli::sh(&dir.path().join("claude"), &body);
        let mgr = Manager::with_binaries(store, HashMap::from([(AgentKind::ClaudeCode, bin)])).unwrap();
        Self { dir, mgr }
    }

    fn git(&self) -> git2::Repository {
        let repo = git2::Repository::init(self.dir.path().join("app")).unwrap();
        {
            let sig = git2::Signature::now("t", "t@t").unwrap();
            let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
            let head = repo.commit(Some("HEAD"), &sig, &sig, "início", &tree, &[]).unwrap();
            let commit = repo.find_commit(head).unwrap();
            for branch in ["fix", "outra"] {
                repo.branch(branch, &commit, true).unwrap();
            }
        }
        repo.set_head("refs/heads/fix").unwrap();
        repo
    }

    fn submit(&self, prompt: &str) -> Uuid {
        self.submit_as(prompt, "full")
    }

    fn submit_as(&self, prompt: &str, autonomy: &str) -> Uuid {
        let spec: TaskSpec = serde_json::from_value(json!({
            "agent": "claude_code", "prompt": prompt, "cwd": self.dir.path().join("app"), "autonomy": autonomy,
        }))
        .unwrap();
        self.mgr.submit(spec).unwrap().id
    }

    async fn until(&self, id: Uuid, ok: impl Fn(&Task) -> bool) -> Task {
        let wait = async {
            loop {
                let task = self.mgr.get_task(id).unwrap();
                if ok(&task) {
                    return task;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(15), wait).await.expect("a tarefa não chegou ao estado esperado")
    }

    async fn settled(&self, id: Uuid, turns: u32) -> Task {
        self.until(id, |t| t.turns == turns && t.status.is_settled()).await
    }

    async fn say(&self, id: Uuid, text: &str) -> Task {
        let turns = self.mgr.send_message(id, text.into()).unwrap().turns;
        self.settled(id, turns).await
    }

    /// Os avisos de cada mensagem que levou algum.
    fn notes(&self, id: Uuid) -> Vec<Vec<TurnNote>> {
        let events = self.mgr.events(id, None).unwrap();
        events.into_iter().filter_map(|e| if let EventKind::TurnNotes { notes } = e.kind { Some(notes) } else { None }).collect()
    }

    fn last_prompt(&self) -> String {
        let all = std::fs::read_to_string(self.dir.path().join("pedidos")).unwrap();
        all.trim_end().trim_end_matches("====").rsplit("\n====\n").next().unwrap().trim().to_owned()
    }

    fn mark(&self, name: &str, text: &str) {
        std::fs::write(self.dir.path().join(name), text).unwrap();
    }
}

#[tokio::test]
async fn branch_trocada_entre_os_turnos_e_avisada_uma_vez() {
    let s = Scene::new();
    let repo = s.git();
    let id = s.submit("oi");
    s.settled(id, 1).await;
    s.say(id, "nada mudou").await;
    assert!(s.notes(id).is_empty() && s.last_prompt() == "nada mudou");

    repo.set_head("refs/heads/outra").unwrap();
    s.say(id, "/compact").await;
    assert!(s.notes(id).is_empty() && s.last_prompt() == "/compact", "o comando de barra não leva aviso");
    s.say(id, "e agora").await;
    assert_eq!(s.notes(id), [[TurnNote::BranchChanged { from: "fix".into(), to: "outra".into() }]], "o turno sem avisos não o gasta");
    assert!(s.last_prompt().starts_with("e agora\n\n[agent-vision] ") && s.last_prompt().contains("era `fix`, agora é `outra`"));
    // A mensagem do usuário fica no log como ele a escreveu.
    assert!(s.mgr.events(id, None).unwrap().iter().any(|e| matches!(&e.kind, EventKind::UserMessage { text, .. } if text == "e agora")));
    s.say(id, "de novo").await;
    assert_eq!(s.notes(id).len(), 1);
    // A troca feita durante o turno é do agent, também num comando de barra.
    s.say(id, "/troca de branch").await;
    s.say(id, "segue").await;
    assert_eq!((s.notes(id).len(), repo.head().unwrap().shorthand().unwrap()), (1, "fix"));

    s.mgr.set_agent_helpers(AgentHelpersPatch { turn_notes: Some(false), ..Default::default() }).unwrap();
    repo.set_head("refs/heads/outra").unwrap();
    s.say(id, "calado").await;
    assert_eq!((s.notes(id).len(), s.last_prompt().as_str()), (1, "calado"), "desligado, nada vai ao agent");
}

#[tokio::test]
async fn aviso_que_a_cli_nao_recebeu_vai_na_mensagem_seguinte() {
    let s = Scene::new();
    let repo = s.git();
    let id = s.submit("oi");
    s.settled(id, 1).await;
    repo.set_head("refs/heads/outra").unwrap();
    // Um executável vazio: não abre, ou sai sem escrever nada.
    let bin = av_fake_cli::program(&s.dir.path().join("claude"));
    let kept = s.dir.path().join("guardada");
    let mode = std::fs::metadata(&bin).unwrap().permissions();
    std::fs::rename(&bin, &kept).unwrap();
    std::fs::write(&bin, "").unwrap();
    std::fs::set_permissions(&bin, mode).unwrap();
    s.say(id, "não chega").await;
    std::fs::remove_file(&bin).unwrap();
    std::fs::rename(&kept, &bin).unwrap();
    s.say(id, "chega").await;
    assert!(s.last_prompt().starts_with("chega") && s.last_prompt().contains("era `fix`, agora é `outra`"), "{}", s.last_prompt());
    s.say(id, "de novo").await;
    assert_eq!(s.last_prompt(), "de novo");
}

#[tokio::test]
async fn pasta_dividida_avisa_quem_chega_e_so_por_quem_escreve() {
    let s = Scene::new();
    s.git();
    let first = s.submit("espera aí");
    s.until(first, |t| t.status == TaskStatus::Running).await;
    let second = s.submit("oi");
    s.settled(second, 1).await;
    let [notes] = &s.notes(second)[..] else { panic!("um aviso") };
    assert!(matches!(&notes[..], [TurnNote::SharedFolder { tasks }] if tasks.len() == 1 && tasks[0].id == first && tasks[0].title == "espera aí"));
    s.say(second, "segue").await;
    assert_eq!(s.notes(second).len(), 1, "o mesmo conjunto não repete");
    let reader = s.submit_as("leia", "read_only");
    s.settled(reader, 1).await;
    assert!(s.notes(reader).is_empty() && s.notes(first).is_empty());
    s.mark("go", "");
    s.settled(first, 1).await;
    s.say(second, "sozinha").await;
    assert_eq!(s.notes(second).len(), 1);
}

#[tokio::test]
async fn pr_mesclado_da_branch_atual_e_avisado_uma_vez() {
    let s = Scene::new();
    s.git();
    let fake = provider::Fake::new();
    let respond = |state: &str| {
        let mut pull = provider::pull(2, "fix", &"a".repeat(40));
        pull["state"] = json!(state);
        fake.respond("pulls/view 2", json!({ "pull": pull }));
    };
    respond("open");
    s.mgr.providers().set_host(Arc::new(fake.clone()));
    let id = s.submit("rode gh pr create");
    s.until(id, |t| t.status.is_settled() && t.links.iter().any(|l| l.branch.as_deref() == Some("fix"))).await;
    s.say(id, "aberto").await;
    assert!(s.notes(id).is_empty());
    // A consulta que sai sozinha no fim do turno gravaria o estado de antes por cima do novo.
    let (mut before, mut still) = (usize::MAX, 0);
    while still < 10 {
        let now = fake.calls().len();
        still = if now == before { still + 1 } else { 0 };
        before = now;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    respond("merged");
    s.mgr.refresh_links(id).await.unwrap();
    s.say(id, "corrija mais uma coisa").await;
    s.say(id, "e outra").await;
    assert_eq!(s.notes(id), [[TurnNote::PullMerged { repo: "acme/app".into(), number: 2, branch: "fix".into(), worktree: false }]]);
}

#[tokio::test]
async fn a_primeira_mensagem_depois_da_queda_conta_os_comandos_que_ficaram() {
    let store = Store::in_memory().unwrap();
    let running: Task = serde_json::from_value(json!({
        "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "longa", "cwd": std::env::temp_dir(), "status": "running", "autonomy": "full",
        "created_at": Utc::now(), "started_at": Utc::now(), "finished_at": null, "exit_code": null, "session_id": "sess-x", "cost_usd": null,
        "summary": null, "retry_of": null
    }))
    .unwrap();
    store.save_task(&running).unwrap();
    let call = EventKind::ToolCall { id: Some("t".into()), name: "Bash".into(), input: json!({ "command": "cargo test" }), parent: None, script: None, full_content: None };
    store.append_event(&av_core::TaskEvent { task_id: running.id, seq: 1, ts: Utc::now(), kind: call }).unwrap();
    let s = Scene::with(store);
    s.say(running.id, RESUME_MESSAGE).await;
    s.say(running.id, "e agora").await;
    assert_eq!(s.notes(running.id), [[TurnNote::Interrupted { commands: vec!["cargo test".into()] }]]);
}

#[tokio::test]
async fn depois_do_limite_a_conversa_volta_na_mesma_sessao_ate_o_teto() {
    let s = Scene::new();
    let soon = Utc::now() + chrono::Duration::hours(1);
    let later = |hours: i64| Utc::now() + chrono::Duration::hours(hours);
    s.mark("limite", &soon.timestamp().to_string());
    let off = s.submit("desligado");
    let task = s.settled(off, 1).await;
    assert_eq!((task.failure, task.limit_resume), (Some(FailureKind::RateLimit), None), "sem a opção, espera o usuário");
    let failed = async || s.mgr.problems(false).await.unwrap().problems.iter().filter(|p| matches!(p.kind, ProblemKind::TaskFailed { .. })).count();
    assert_eq!(failed().await, 1);

    s.mgr.set_agent_helpers(AgentHelpersPatch { resume_on_limit: Some(true), ..Default::default() }).unwrap();
    let id = s.submit("oi");
    let planned = s.settled(id, 1).await.limit_resume.expect("a volta marcada");
    assert!(planned.attempt == 1 && planned.at >= soon && planned.at <= soon + chrono::Duration::minutes(6), "{planned:?}");
    assert_eq!(s.mgr.resume_limited(Utc::now()), 0, "ainda não renovou");
    assert_eq!(failed().await, 1, "a que vai continuar sozinha não pede nada ao usuário");

    // Renovou, e o plano enche de novo a cada volta: ela para no teto.
    for turn in 2..=4 {
        s.mark("limite", &(later(i64::from(turn) * 3)).timestamp().to_string());
        assert_eq!(s.mgr.resume_limited(later(i64::from(turn - 1) * 3 + 1)), 1);
        let task = s.settled(id, turn).await;
        assert_eq!(task.limit_resume.map(|r| r.attempt), Some(turn).filter(|n| *n <= 3));
        assert!(s.last_prompt() == LIMIT_MESSAGE && task.session_id.as_deref() == Some("sessao"));
    }
    // O usuário voltou: a conta recomeça, e ele pode cancelar.
    let task = s.say(id, "tente agora").await;
    assert_eq!(task.limit_resume.map(|r| r.attempt), Some(1));
    assert!(s.mgr.cancel_limit_resume(id).unwrap().limit_resume.is_none());
    assert_eq!(s.mgr.resume_limited(later(100)), 0);
    s.say(id, "mais uma").await;
    s.mgr.set_agent_helpers(AgentHelpersPatch { resume_on_limit: Some(false), ..Default::default() }).unwrap();
    assert!(s.mgr.get_task(id).unwrap().limit_resume.is_none(), "desligar tira o que estava marcado");
}

#[tokio::test]
async fn parar_tudo_desmarca_a_volta_depois_do_limite() {
    let s = Scene::new();
    s.mgr.set_agent_helpers(AgentHelpersPatch { resume_on_limit: Some(true), ..Default::default() }).unwrap();
    s.mark("limite", &(Utc::now() + chrono::Duration::hours(1)).timestamp().to_string());
    let id = s.submit("oi");
    assert!(s.settled(id, 1).await.limit_resume.is_some());

    assert_eq!(s.mgr.cancel_all(None).unwrap(), 1);
    assert!(s.mgr.get_task(id).unwrap().limit_resume.is_none());
    assert_eq!(s.mgr.resume_limited(Utc::now() + chrono::Duration::hours(100)), 0);
}

#[tokio::test]
async fn a_janela_esgotada_de_outro_modelo_nao_adia_a_volta() {
    let s = Scene::new();
    s.mgr.set_agent_helpers(AgentHelpersPatch { resume_on_limit: Some(true), ..Default::default() }).unwrap();
    let (soon, far) = (Utc::now() + chrono::Duration::hours(1), Utc::now() + chrono::Duration::hours(144));
    s.mark("janela", "seven_day_opus");
    s.mark("limite", &far.timestamp().to_string());
    let other = s.submit("no opus");
    let planned = s.settled(other, 1).await.limit_resume.expect("a recusada neste turno vale");
    assert!(planned.at >= far - chrono::Duration::seconds(1), "{planned:?}");
    s.mark("janela", "five_hour");
    s.mark("limite", &soon.timestamp().to_string());
    let id = s.submit("oi");
    let planned = s.settled(id, 1).await.limit_resume.expect("a volta marcada");
    assert!(planned.at < soon + chrono::Duration::minutes(6), "{planned:?}");
}

#[tokio::test]
async fn concluir_desmarca_e_a_tarefa_de_um_terminal_nao_volta() {
    let s = Scene::new();
    s.mgr.set_agent_helpers(AgentHelpersPatch { resume_on_limit: Some(true), ..Default::default() }).unwrap();
    s.mark("limite", &(Utc::now() + chrono::Duration::hours(1)).timestamp().to_string());
    let id = s.submit("oi");
    assert!(s.settled(id, 1).await.limit_resume.is_some());
    s.mgr.set_closed(id, true).unwrap();
    assert!(s.mgr.set_closed(id, false).unwrap().limit_resume.is_none());

    s.mgr.add_project(s.dir.path().join("app").to_str().unwrap(), None).unwrap();
    let cwd = av_core::paths::canonicalize(s.dir.path().join("app")).unwrap().display().to_string();
    let caller = s.mgr.terminal_caller("sessao-um", "kiro-cli", &cwd).unwrap().unwrap();
    let ask = av_core::Delegation {
        preset: None, agent: Some(AgentKind::ClaudeCode), prompt: "delegada".into(), role: None, model: None, effort: None,
        autonomy: None, isolated: Some(false), work_item: None, review: None,
    };
    let task = s.mgr.delegate_from_terminal(&caller, ask).unwrap();
    let task = s.settled(task.id, 1).await;
    assert!(task.terminal.is_some());
    assert_eq!((task.failure, task.limit_resume), (Some(FailureKind::RateLimit), None), "quem delegou é que decide");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_na_hora_da_volta_vale_ou_a_encontra_rodando() {
    let s = Scene::new();
    s.mgr.set_agent_helpers(AgentHelpersPatch { resume_on_limit: Some(true), ..Default::default() }).unwrap();
    let hours = |hours: i64| Utc::now() + chrono::Duration::hours(hours);
    s.mark("limite", &hours(1).timestamp().to_string());
    let id = s.submit("oi");
    let mut task = s.settled(id, 1).await;
    for _ in 0..40 {
        assert!(task.limit_resume.is_some());
        let mgr = s.mgr.clone();
        let resumes = tokio::task::spawn_blocking(move || mgr.resume_limited(hours(2)));
        let cancelled = s.mgr.cancel_limit_resume(id).unwrap();
        let resumed = resumes.await.unwrap();
        if cancelled.turns == task.turns {
            assert_eq!((resumed, s.mgr.get_task(id).unwrap().turns), (0, task.turns), "cancelou, e ela continuou mesmo assim");
        }
        s.until(id, |t| t.status.is_settled()).await;
        task = s.say(id, "de novo").await;
    }
}

/// O Antigravity só diz os limites por um comando à parte, que roda depois do turno.
#[tokio::test]
async fn no_antigravity_a_volta_espera_a_leitura_dos_limites() {
    let dir = tempfile::tempdir().unwrap();
    let hours = |hours: i64| Utc::now() + chrono::Duration::hours(hours);
    let (soon, far) = (hours(1), hours(100));
    let bucket = |window: &str, at: chrono::DateTime<Utc>| json!({ "id": window, "window": window, "remaining_fraction": 0.0, "reset_time": at.to_rfc3339() });
    let usage = json!({ "status": "SUCCESS", "command": { "name": "usage", "data": { "groups": [
        { "name": "Gemini Models", "buckets": [bucket("5h", soon)] },
        { "name": "Claude and GPT models", "buckets": [bucket("weekly", far)] },
    ] } } });
    let body = format!(
        "if [ \"$1\" = usage ]; then sleep 0.3; echo '{usage}'; exit 0; fi\ncat > /dev/null\n\
         echo '{{\"event\":\"init\",\"conversation_id\":\"agy-1\"}}'\necho 'RESOURCE_EXHAUSTED: quota' >&2\nexit 1"
    );
    let bin = av_fake_cli::sh(&dir.path().join("agy"), &body);
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::Agy, bin)])).unwrap();
    mgr.set_agent_helpers(AgentHelpersPatch { resume_on_limit: Some(true), ..Default::default() }).unwrap();
    let s = Scene { dir, mgr };
    let spec: TaskSpec = serde_json::from_value(json!({ "agent": "agy", "prompt": "oi", "cwd": s.dir.path(), "model": "gemini-3-pro", "autonomy": "full" })).unwrap();
    let id = s.mgr.submit(spec).unwrap().id;
    assert_eq!(s.settled(id, 1).await.failure, Some(FailureKind::RateLimit));
    let planned = s.until(id, |t| t.limit_resume.is_some()).await.limit_resume.unwrap();
    assert!(planned.at > soon - chrono::Duration::seconds(2) && planned.at < soon + chrono::Duration::minutes(6), "{planned:?}");
}

#[tokio::test]
async fn sugestao_vira_uma_coisa_so_e_nao_se_repete() {
    let s = Scene::new();
    s.git();
    let id = s.submit("oi");
    s.settled(id, 1).await;
    let suggest = |title: &str| s.mgr.suggest_task(id, title, "vi no caminho", "Corrija src/a.rs");
    let open = |number: u32| s.mgr.get_task(id).unwrap().suggestions.into_iter().find(|x| x.number == number).unwrap();
    assert_eq!(suggest("Corrigir A").unwrap().number, 1);
    assert!(suggest("corrigir a.").is_err(), "repetida");
    suggest("Corrigir B").unwrap();
    suggest("Corrigir C").unwrap();
    assert!(suggest("Corrigir D").is_err(), "três abertas");

    let started = s.mgr.resolve_suggestion(id, 1, SuggestionAction::Start).unwrap().suggestions[0].clone();
    assert_eq!(started.state, SuggestionState::Started);
    let opened = s.settled(started.task.unwrap(), 1).await;
    assert_eq!((opened.title.as_deref(), opened.spec.prompt.as_str(), opened.parent_id), (Some("Corrigir A"), "Corrija src/a.rs", None));
    assert!(opened.worktree.is_some() && opened.meta[SUGGESTED_META] == id.to_string(), "isolada, com a origem");
    assert!(s.mgr.resolve_suggestion(id, 1, SuggestionAction::Dismiss).is_err(), "já resolvida");

    // A pasta não é de um projeto: guardar falha, e a sugestão continua aberta.
    assert!(s.mgr.resolve_suggestion(id, 2, SuggestionAction::Save).is_err() && open(2).is_open());
    let project = s.mgr.add_project(s.dir.path().join("app").to_str().unwrap(), None).unwrap();
    s.mgr.resolve_suggestion(id, 2, SuggestionAction::Save).unwrap();
    let item = s.mgr.work_item(project.id, open(2).item.unwrap()).unwrap();
    assert_eq!((item.project_id, item.fields.title.as_str()), (project.id, "Corrigir B"));

    s.mgr.resolve_suggestion(id, 3, SuggestionAction::Here).unwrap();
    s.settled(id, 2).await;
    assert!(s.last_prompt().contains("\"Corrigir C\"") && open(3).state == SuggestionState::Here);
    suggest("Corrigir E").unwrap();
    s.mgr.resolve_suggestion(id, 4, SuggestionAction::Dismiss).unwrap();
    assert!(suggest("Corrigir E").is_err(), "dispensada não volta");
}

#[tokio::test]
async fn fecho_vale_para_o_turno_e_obedece_a_opcao() {
    let s = Scene::new();
    let id = s.submit("oi");
    s.settled(id, 1).await;
    s.mgr.wrap_up(id, "Login corrigido", &["Rode os testes"]).unwrap();
    // O andamento gravado pelo turno seguinte não o apaga: o app compara o número do turno.
    let task = s.say(id, "segue").await;
    let done = task.wrap_up.unwrap();
    assert_eq!((done.turn, done.next_steps.as_slice(), task.turns), (1, &["Rode os testes".to_owned()][..], 2));
    s.mgr.set_agent_helpers(AgentHelpersPatch { wrap_up: Some(false), suggest_tasks: Some(false), ..Default::default() }).unwrap();
    assert!(s.mgr.wrap_up(id, "x", &[]).is_err() && s.mgr.suggest_task(id, "x", "y", "z").is_err());
    assert_eq!(s.mgr.closing_tools(&s.mgr.get_task(id).unwrap()), (false, false));
}
