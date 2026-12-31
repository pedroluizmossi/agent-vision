//! O que uma conversa nova já sabe ao começar (ADR 0115): quem recebe o quê e as decisões do mesmo número.
mod provider;
mod scene;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use av_core::assistant::{META_ROLE, ROLE_CONVERSATION};
use av_core::bots::BotRunInput;
use av_core::manager::Opened;
use av_core::preferences::{MemorySettings, PreferenceInput, PreferenceSource, RuleOwner};
use av_core::questions::{QuestionAnswer, QuestionInput};
use av_core::{AgentKind, Manager, Project, Store, SubmitOptions, Task, TaskSpec};
use serde_json::json;
use uuid::Uuid;

/// `espera` segura o turno até `go`; `falha` termina mal.
const CLI: &str = r#"prompt=$(cat)
echo '{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}'
case "$prompt" in
  espera*) while [ -d "$ctl" ] && [ ! -f "$ctl/go" ]; do sleep 0.02; done ;;
  falha*) echo '{"type":"result","subtype":"error_during_execution","is_error":true,"result":"caiu"}'; exit 1 ;;
esac
echo '{"type":"result","subtype":"success","is_error":false,"result":"Feito. O resto fica para depois."}'"#;

struct Home {
    dir: tempfile::TempDir,
    mgr: Manager,
    app: Project,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let body = format!("ctl=\"{}\"\n{CLI}", av_fake_cli::sh_path(dir.path()));
        let bin = av_fake_cli::sh(&dir.path().join("claude"), &body);
        let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin)])).unwrap();
        let app = Self::project(&dir, &mgr, "app");
        Self { dir, mgr, app }
    }

    fn project(dir: &tempfile::TempDir, mgr: &Manager, name: &str) -> Project {
        let path: PathBuf = dir.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        mgr.add_project(path.to_str().unwrap(), Some(name.into())).unwrap()
    }

    fn rule(&self, text: &str, owner: RuleOwner) {
        self.mgr.add_rule(PreferenceInput { text: text.into(), owner, ..Default::default() }, PreferenceSource::User).unwrap();
    }

    fn submit(&self, project: &Project, prompt: &str, meta: &[(&str, String)]) -> Task {
        let spec: TaskSpec = serde_json::from_value(json!({ "agent": "claude_code", "prompt": prompt, "cwd": project.path })).unwrap();
        let meta: BTreeMap<String, String> = meta.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect();
        self.mgr.submit_with(spec, SubmitOptions { meta, ..Default::default() }).unwrap().0
    }

    async fn done(&self, id: Uuid) -> Task {
        scene::until(&self.mgr, id, |t| t.status.is_settled()).await
    }

    async fn run(&self, prompt: &str, meta: &[(&str, String)]) -> Task {
        self.done(self.submit(&self.app, prompt, meta).id).await
    }

    /// Uma conversa em que o usuário respondeu a uma pergunta.
    async fn decided(&self, project: &Project, prompt: &str, question: &str, answer: &str) -> Task {
        let id = self.done(self.submit(project, prompt, &[]).id).await.id;
        let made = self.mgr.create_question(id, QuestionInput { text: question.into(), ..Default::default() }).unwrap().0;
        self.mgr.answer_question(id, made.number, &QuestionAnswer { option: None, text: Some(answer.into()) }).unwrap();
        self.done(id).await
    }
}

fn rules(task: &Task) -> Vec<&str> {
    task.remembered.iter().flat_map(|r| &r.rules).map(|r| r.text.as_str()).collect()
}

fn ends(task: &Task) -> Vec<(&str, &str, bool)> {
    task.remembered.iter().flat_map(|r| &r.tasks).map(|t| (t.title.as_str(), t.outcome.as_str(), t.good)).collect()
}

fn answers(task: &Task) -> Vec<(&str, &str)> {
    task.remembered.iter().flat_map(|r| &r.decisions).map(|d| (d.about.as_str(), d.answer.as_str())).collect()
}

#[tokio::test]
async fn cada_um_recebe_as_regras_e_as_conversas_dele() {
    let home = Home::new();
    let mgr = &home.mgr;
    let bot = mgr.save_bot(None, serde_json::from_value(json!({ "name": "Revisor", "instructions": "Revise.", "home_project": home.app.id })).unwrap()).unwrap();
    home.rule("Em tudo", RuleOwner::Everywhere);
    home.rule("No projeto", RuleOwner::Project { id: home.app.id });
    home.rule("No Assistente", RuleOwner::Assistant);
    home.rule("No bot", RuleOwner::Bot { id: bot.id });
    home.decided(&home.app, "Revisar #12", "Manter a coluna?", "Manter").await;
    let decided = [("#12", "Manter")];

    // Chat ou tarefa do usuário.
    let user = home.run("Continuar o #12", &[]).await;
    assert_eq!((rules(&user), ends(&user), answers(&user)), (vec!["Em tudo", "No projeto"], vec![], decided.to_vec()));
    let text = user.spec.instructions.as_deref().unwrap();
    assert!(text.contains("- Em tudo\n- No projeto\n") && text.contains("escritos por outros agents") && text.contains("“Manter a coluna?” Resposta: “Manter”"), "{text}");
    assert!(!text.contains("No bot") && !text.contains("No Assistente"), "{text}");

    // Assistente: só as conversas dele, da mais nova para a mais antiga, até cinco.
    let role = [(META_ROLE, ROLE_CONVERSATION.to_owned())];
    home.run("falha da conversa 1", &role).await;
    for n in 2..7 {
        home.run(&format!("conversa {n}"), &role).await;
    }
    let assistant = home.run("E o #12?", &role).await;
    assert_eq!((rules(&assistant), answers(&assistant)), (vec!["Em tudo", "No Assistente"], decided.to_vec()));
    let titles: Vec<&str> = ends(&assistant).iter().map(|(title, ..)| *title).collect();
    assert_eq!(titles, ["conversa 6", "conversa 5", "conversa 4", "conversa 3", "conversa 2"]);
    assert_eq!(ends(&assistant)[0], ("conversa 6", "Feito.", true));

    // Bot.
    let ask = |prompt: &str| mgr.bot_run(bot.id, BotRunInput { prompt: prompt.into(), ..Default::default() }).unwrap().id;
    assert_eq!(ends(&home.done(ask("falha primeiro")).await), []);
    let run = home.done(ask("Revise o #12")).await;
    assert_eq!((rules(&run), ends(&run), answers(&run)), (vec!["Em tudo", "No projeto", "No bot"], vec![("Revisor: falha primeiro", "falhou", false)], decided.to_vec()));

    // Agendamento: a última execução da mesma agenda, sem as decisões.
    let schedule = |name: &str| {
        let input = json!({
            "name": name, "recurrence": { "every": "interval", "minutes": 60 },
            "target": { "kind": "task", "project_id": home.app.id, "prompt": format!("{name} do #12") },
        });
        mgr.save_schedule(None, serde_json::from_value(input).unwrap()).unwrap().id
    };
    let (daily, other) = (schedule("Resumo"), schedule("Outra"));
    let mut last = None;
    for id in [other, daily, daily] {
        let Opened::Task(task) = mgr.run_schedule_now(id).unwrap() else { panic!("era uma tarefa") };
        last = Some(home.done(task.id).await);
    }
    let last = last.unwrap();
    assert_eq!((rules(&last), ends(&last), answers(&last)), (vec!["Em tudo", "No projeto"], vec![("Resumo do #12", "Feito.", true)], vec![]));

    // Passo de workflow e subtarefa: só as regras.
    let step = home.run("Passo do #12", &[("workflow-run.id", Uuid::new_v4().to_string())]).await;
    let parent = home.submit(&home.app, "espera", &[]);
    let child = mgr.delegate(parent.id, scene::delegation("Parte do #12")).unwrap();
    std::fs::write(home.dir.path().join("go"), "").unwrap();
    for task in [step, home.done(child.id).await] {
        assert_eq!((rules(&task), ends(&task), answers(&task)), (vec!["Em tudo", "No projeto"], vec![], vec![]));
    }
}

#[tokio::test]
async fn a_decisao_so_vem_do_mesmo_projeto_e_do_mesmo_numero() {
    let home = Home::new();
    home.mgr.providers().set_host(std::sync::Arc::new(provider::Fake::new()));
    let site = Home::project(&home.dir, &home.mgr, "site");
    home.decided(&site, "Revisar #12", "Qual cor?", "Do outro projeto").await;
    home.decided(&home.app, "Revisar #120", "E o #1200?", "De outro número").await;
    assert!(home.run("Veja o #12", &[]).await.remembered.is_none());

    home.decided(&home.app, "Revisar", "Fecho o issues/12 junto?", "Pela pergunta").await;
    let linked = home.done(home.submit(&home.app, "Revisar", &[]).id).await.id;
    home.mgr.set_link(linked, "https://github.com/acme/app/pull/12", true).unwrap();
    let ask = |text: &str, options: &[&str]| {
        let input = QuestionInput { text: text.into(), options: options.iter().map(|o| (*o).to_owned()).collect(), ..Default::default() };
        home.mgr.create_question(linked, input).unwrap().0.number
    };
    let (first, _open) = (ask("Squash?", &["Sim", "Não"]), ask("Sem resposta?", &[]));
    home.mgr.answer_question(linked, first, &QuestionAnswer { option: Some("A".into()), text: None }).unwrap();
    home.done(linked).await;
    let task = home.run("Continue https://github.com/acme/app/pull/12", &[]).await;
    assert_eq!(answers(&task), [("#12", "A) Sim"), ("#12", "Pela pergunta")]);
    assert_eq!(task.remembered.as_ref().unwrap().decisions[0].task_id, linked);

    // Só as três mais novas, e o segredo que o usuário colou não segue adiante.
    home.decided(&home.app, "Ainda o #12", "Qual senha?", "password=hunter2hunter2").await;
    home.decided(&home.app, "Ainda o #12", "Mais algo?", "Não").await;
    let task = home.run("Termine o #12", &[]).await;
    assert_eq!(answers(&task), [("#12", "Não"), ("#12", "password=[segredo removido]"), ("#12", "A) Sim")]);
    assert!(!task.spec.instructions.unwrap().contains("hunter2"));
}

#[tokio::test]
async fn o_reenvio_troca_o_bloco_e_a_opcao_desligada_deixa_so_as_regras() {
    let home = Home::new();
    home.rule("Em tudo", RuleOwner::Everywhere);
    let first = home.run("Continuar o #12", &[]).await;
    assert_eq!(first.remembered.as_ref().unwrap().decisions, []);
    home.decided(&home.app, "Revisar #12", "Manter a coluna?", "Manter").await;
    let again = home.done(home.mgr.retry(first.id).unwrap().id).await;
    let text = again.spec.instructions.clone().unwrap();
    assert_eq!((answers(&again), text.matches("av:preferences").count(), text.matches("- Em tudo").count()), (vec![("#12", "Manter")], 2, 1), "{text}");

    home.mgr.set_memory_settings(MemorySettings { start: false, suggestions: true }).unwrap();
    let off = home.done(home.mgr.retry(again.id).unwrap().id).await;
    assert_eq!((off.remembered, off.spec.instructions), (None, first.spec.instructions));
}
