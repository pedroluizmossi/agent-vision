//! Os pedidos de um bot ao usuário (ADR 0109): nada executa sem o clique, e só o que o bot alcança pode ser pedido.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use av_core::assistant::{ActionState, AssistantLevel, DecidedBy, MAX_PENDING, META_ROLE, ROLE_CONVERSATION};
use av_core::bots::{Bot, BotInput, BotLinkInput, BotRunInput, LinkEdit, RunSource};
use av_core::{AgentKind, AuthorKind, Autonomy, EventKind, Manager, MessageAuthor, ManagerError, PresetInput, Project, Store, SubmitOptions, Task, TaskFilter, TaskSpec, TaskStatus};
use serde_json::{Value, json};
use uuid::Uuid;

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-bot-requests-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

fn repo() -> PathBuf {
    let dir = folder();
    let repo = git2::Repository::init(&dir).unwrap();
    repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    repo.set_head("refs/heads/main").unwrap();
    std::fs::write(dir.join("README.md"), "oi\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("README.md")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "primeiro", &tree, &[]).unwrap();
    dir
}

/// A CLI falsa: escreve `feito.txt` na pasta em que roda, espera enquanto `segura` existe e falha se o pedido diz "quebre".
struct Setup {
    mgr: Manager,
    api: Project,
    other: Project,
    bot: Bot,
    hold: PathBuf,
}

fn setup(autonomy: Autonomy) -> Setup {
    let root = folder();
    let hold = root.join("segura");
    let claude = av_fake_cli::sh(
        &root.join("claude"),
        &format!(
            r#"pedido=$(cat)
echo '{{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}}'
echo pronto > feito.txt
while [ -f '{}' ]; do sleep 0.05; done
case "$pedido" in *quebre*) echo '{{"type":"result","subtype":"error_during_execution","is_error":true,"result":"quebrou"}}'; exit 1;; esac
echo '{{"type":"result","subtype":"success","result":"Pronto."}}'"#,
            hold.display()
        ),
    );
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, claude)])).unwrap();
    let api = mgr.add_project(repo().to_str().unwrap(), Some("api".into())).unwrap();
    let docs = mgr.add_project(repo().to_str().unwrap(), Some("docs".into())).unwrap();
    let other = mgr.add_project(repo().to_str().unwrap(), Some("outro".into())).unwrap();
    let preset = mgr
        .create_preset(PresetInput {
            name: "Vigia".into(), description: String::new(), agent: AgentKind::ClaudeCode, model: None, effort: None, autonomy,
            isolated: autonomy == Autonomy::Full, instructions: "Investigue.".into(), delegates_to: Vec::new(), mcp_servers: Vec::new(),
            plugin_tools: Vec::new(), connections: Vec::new(), skills: Vec::new(), avatar: None,
        })
        .unwrap();
    let link = BotLinkInput {
        id: None, name: String::new(), from_project: api.id, to_project: docs.id, role: String::new(), read: Vec::new(),
        edit: LinkEdit::Propose, ceiling: Autonomy::Full, instructions: String::new(),
    };
    let link = mgr.save_link(None, link).unwrap().id;
    let bot = mgr
        .save_bot(None, BotInput { name: "Cuida do CI".into(), instructions: "Vigie.".into(), link_ids: vec![link], preset_id: Some(preset.id), ..BotInput::default() })
        .unwrap();
    Setup { mgr, api, other, bot, hold }
}

async fn until(mgr: &Manager, id: Uuid, ok: impl Fn(&Task) -> bool) -> Task {
    for _ in 0..500 {
        let task = mgr.get_task(id).unwrap();
        if ok(&task) {
            return task;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("não chegou a tempo: {:?}", mgr.get_task(id).unwrap().status);
}

impl Setup {
    /// Uma execução do bot, como a de um agendamento, já parada.
    async fn run(&self) -> Task {
        let input = BotRunInput { prompt: "olhe o CI".into(), source: RunSource::Schedule, ..BotRunInput::default() };
        let id = self.mgr.bot_run(self.bot.id, input).unwrap().id;
        until(&self.mgr, id, |t| t.status.is_settled() || t.status == TaskStatus::Review).await
    }

    /// Uma tarefa do usuário que falhou no projeto `cwd`.
    async fn failed(&self, cwd: &str) -> Task {
        let spec: TaskSpec = serde_json::from_value(json!({ "agent": "claude_code", "prompt": "quebre", "cwd": cwd, "autonomy": "read_only" })).unwrap();
        let id = self.mgr.submit(spec).unwrap().id;
        until(&self.mgr, id, |t| t.status == TaskStatus::Failed).await
    }

    fn waiting(&self) -> Vec<(Uuid, String)> {
        self.mgr.pending_approvals().unwrap().into_iter().flat_map(|item| item.actions.into_iter().map(move |a| (item.task.id, a.summary))).collect()
    }
}

fn refused<T: std::fmt::Debug>(result: Result<T, ManagerError>) -> String {
    match result {
        Err(ManagerError::Invalid(why) | ManagerError::Conflict(why)) => why,
        other => panic!("devia recusar: {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nada_executa_sem_o_clique_nem_com_o_assistente_no_nivel_total() {
    let s = setup(Autonomy::ReadOnly);
    assert_eq!(s.mgr.assistant_settings().unwrap().level, AssistantLevel::Full);
    let run = s.run().await;
    assert_eq!(run.spec.autonomy, Autonomy::ReadOnly);
    let before = s.mgr.list_tasks(100, None, &TaskFilter::default()).unwrap().len();

    let ask = json!({ "action": "task_delegate", "why": "O teste de login quebrou no commit abc.", "prompt": "Corrija o login.\nRode os testes.", "autonomy": "full" });
    let reply = s.mgr.request_approval(run.id, &ask).unwrap();
    assert!(reply.contains("Nada aconteceu ainda") && reply.contains("encerre") && reply.contains("turno novo"), "{reply}");
    assert_eq!(s.mgr.list_tasks(100, None, &TaskFilter::default()).unwrap().len(), before, "nenhuma tarefa nasce antes do clique");
    let pending = s.mgr.pending_approvals().unwrap();
    assert_eq!((pending.len(), pending[0].task.id), (1, run.id));
    let action = pending[0].actions[0].clone();
    assert_eq!(action.summary, "Delegar em api (Claude Code, full, isolada): Corrija o login.");
    assert_eq!(action.reason.as_deref(), Some("O teste de login quebrou no commit abc."));
    assert!(action.arguments["prompt"].as_str().unwrap().contains("Rode os testes."), "o cartão tem o pedido inteiro");
    // O fim de semana cabe no prazo; depois dele, vence.
    let after = |hours| action.created_at + chrono::Duration::hours(hours);
    assert!(!action.overdue(after(72)) && action.overdue(after(24 * 7 + 1)));

    // O bot só lê, e a tarefa que o usuário aprovou edita: o acesso é o do cartão.
    let done = s.mgr.assistant_decide(run.id, action.id, true).await.unwrap();
    assert_eq!((done.state, done.decided_by), (ActionState::Done, Some(DecidedBy::User)), "{done:?}");
    let made: Value = serde_json::from_str(done.result.as_deref().unwrap()).unwrap();
    let child = s.mgr.get_task(made["id"].as_str().unwrap().parse().unwrap()).unwrap();
    assert_eq!((child.spec.autonomy, child.parent_id), (Autonomy::Full, Some(run.id)));
    assert!(s.waiting().is_empty());
    assert!(refused(s.mgr.assistant_decide(run.id, action.id, true).await).contains("já foi respondido"), "dois cliques não executam duas vezes");
    // O resultado volta ao bot num turno novo, como a ferramenta disse.
    until(&s.mgr, run.id, |t| t.turns > run.turns && t.status.is_idle()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resposta_nao_abre_um_turno_do_bot() {
    let s = setup(Autonomy::ReadOnly);
    let (run, failed) = (s.run().await, s.failed(&s.api.path).await);
    let retry = json!({ "action": "task_retry", "why": "Caiu por falta de rede.", "id": failed.id });

    // Recusado: nada muda, e o bot não volta para insistir.
    let reply = s.mgr.request_approval(run.id, &retry).unwrap();
    assert!(reply.contains("não volta para cá"), "{reply}");
    let asked = s.mgr.assistant_actions(run.id).unwrap().remove(0);
    assert_eq!(asked.summary, "Reenviar a tarefa quebre");
    assert_eq!(s.mgr.assistant_decide(run.id, asked.id, false).await.unwrap().state, ActionState::Denied);
    // Respondido, o mesmo pedido pode ser feito de novo.
    s.mgr.request_approval(run.id, &retry).unwrap();
    let again = s.mgr.pending_approvals().unwrap().remove(0).actions.remove(0);
    let done = s.mgr.assistant_decide(run.id, again.id, true).await.unwrap();
    assert_eq!(done.state, ActionState::Done, "{done:?}");
    let retried: Value = serde_json::from_str(done.result.as_deref().unwrap()).unwrap();
    assert_eq!(retried["retry_of"], json!(failed.id));
    until(&s.mgr, retried["id"].as_str().unwrap().parse().unwrap(), |t| t.status.is_settled()).await;
    let after = s.mgr.get_task(run.id).unwrap();
    assert_eq!((after.turns, after.queue.len(), after.status), (run.turns, 0, run.status));
}

#[tokio::test(flavor = "multi_thread")]
async fn o_trabalho_do_bot_so_sai_depois_que_ele_para() {
    let s = setup(Autonomy::Full);
    std::fs::write(&s.hold, "").unwrap();
    let input = BotRunInput { prompt: "conserte".into(), source: RunSource::Schedule, ..BotRunInput::default() };
    let id = s.mgr.bot_run(s.bot.id, input).unwrap().id;
    let run = until(&s.mgr, id, |t| t.status == TaskStatus::Running && t.worktree.as_ref().is_some_and(|wt| Path::new(&wt.path).join("feito.txt").exists())).await;
    // Sem `id`, o pedido é sobre a própria execução.
    s.mgr.request_approval(id, &json!({ "action": "worktree_merge", "why": "A correção está pronta." })).unwrap();
    let asked = s.mgr.assistant_actions(id).unwrap().remove(0);
    assert!(asked.guarded && asked.arguments["id"] == json!(run.id));

    let early = refused(s.mgr.assistant_decide(id, asked.id, true).await);
    assert!(early.contains("ainda está trabalhando"), "{early}");
    assert_eq!(s.waiting().len(), 1, "o clique cedo demais não gasta o pedido");
    std::fs::remove_file(&s.hold).unwrap();
    until(&s.mgr, id, |t| t.status == TaskStatus::Review).await;
    assert!(!Path::new(&s.api.path).join("feito.txt").exists(), "nada foi mesclado sozinho");
    assert_eq!(s.mgr.assistant_decide(id, asked.id, true).await.unwrap().state, ActionState::Done);
    assert!(Path::new(&s.api.path).join("feito.txt").exists());
}

/// O usuário também mescla pela Revisão e reenvia pela caixa. O pedido que esperava a mesma coisa não fica para trás.
#[tokio::test(flavor = "multi_thread")]
async fn o_que_ja_aconteceu_por_outro_caminho_sai_da_caixa_sozinho() {
    let s = setup(Autonomy::Full);
    let run = s.run().await;
    s.mgr.request_approval(run.id, &json!({ "action": "worktree_merge", "why": "Está pronto." })).unwrap();
    assert_eq!(s.waiting().len(), 1);
    s.mgr.merge_worktree(run.id).await.unwrap();
    assert!(s.waiting().is_empty());

    let failed = s.failed(&s.api.path).await;
    s.mgr.request_approval(run.id, &json!({ "action": "task_retry", "why": "Foi a rede.", "id": failed.id })).unwrap();
    assert_eq!(s.waiting().len(), 1);
    s.mgr.retry(failed.id).unwrap();
    assert!(s.waiting().is_empty());

    let actions = s.mgr.assistant_actions(run.id).unwrap();
    let ends: Vec<_> = actions.iter().map(|a| (a.state, a.result.as_deref().unwrap_or_default())).collect();
    assert_eq!(ends, [(ActionState::Expired, "o trabalho já foi mesclado"), (ActionState::Expired, "a tarefa já foi reenviada")]);
    assert!(refused(s.mgr.assistant_decide(run.id, actions[0].id, true).await).contains("já foi respondido"));

    // Apagada, a tarefa leva o pedido sobre ela.
    let gone = s.failed(&s.api.path).await;
    s.mgr.request_approval(run.id, &json!({ "action": "task_retry", "why": "Foi a rede.", "id": gone.id })).unwrap();
    s.mgr.delete_task(gone.id).unwrap();
    assert!(s.waiting().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn so_o_que_o_bot_alcanca_e_so_o_que_faz_o_trabalho_andar() {
    let s = setup(Autonomy::ReadOnly);
    let (run, failed) = (s.run().await, s.failed(&s.other.path).await);
    let delegate = |project: &str| json!({ "action": "task_delegate", "why": "x", "prompt": "y", "project": project });
    for (ask, says) in [
        (json!({ "action": "task_retry", "why": "x", "id": failed.id }), "projetos que ele alcança"),
        (delegate("outro"), "projetos que ele alcança"),
        (json!({ "action": "task_message", "why": "x", "id": run.id, "text": "oi" }), "não esta execução"),
        (json!({ "action": "pull_publish", "why": "x" }), "title"),
        (json!({ "action": "worktree_merge", "why": "x" }), "worktree aberta"),
        (json!({ "action": "task_cancel", "id": failed.id }), "why"),
    ] {
        let why = refused(s.mgr.request_approval(run.id, &ask));
        assert!(why.contains(says), "{ask}: {why}");
    }
    // Nada que apague, mude a configuração ou fale em nome do usuário.
    for action in ["task_delete", "worktree_discard", "project_remove", "project_add", "preset_create", "service_create", "schedule_save", "preference_save", "question_answer", "shell"] {
        let why = refused(s.mgr.request_approval(run.id, &json!({ "action": action, "why": "x", "id": failed.id })));
        assert!(why.contains("é uma destas"), "{action}: {why}");
    }
    assert!(s.waiting().is_empty());

    // O destino do vínculo vale, e o mesmo pedido não entra duas vezes, nem por outra execução do bot.
    s.mgr.request_approval(run.id, &delegate("docs")).unwrap();
    let second = s.run().await;
    for id in [run.id, second.id] {
        assert!(refused(s.mgr.request_approval(id, &delegate("docs"))).contains("já está esperando"));
    }
    // O teto é do bot, e não de cada execução.
    for n in 1..MAX_PENDING {
        let ask = json!({ "action": "task_delegate", "why": "x", "prompt": format!("parte {n}"), "project": "docs" });
        s.mgr.request_approval(if n % 2 == 0 { run.id } else { second.id }, &ask).unwrap();
    }
    assert!(refused(s.mgr.request_approval(run.id, &delegate("api"))).contains("esperando o usuário"));

    // Encerrada, a execução leva os pedidos dela para fora da caixa.
    s.mgr.set_closed(run.id, true).unwrap();
    assert!(s.waiting().iter().all(|(task, _)| *task == second.id) && !s.waiting().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn so_a_execucao_que_ninguem_pediu_pede_e_a_caixa_junta_todas_as_conversas() {
    let s = setup(Autonomy::Full);
    let spec = |chat: bool| -> TaskSpec { serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": s.api.path, "autonomy": "full", "chat": chat })).unwrap() };
    let plain = s.mgr.submit(spec(true)).unwrap().id;
    until(&s.mgr, plain, |t| t.status.is_settled()).await;
    let ask = json!({ "action": "task_delegate", "why": "x", "prompt": "y" });
    assert!(refused(s.mgr.request_approval(plain, &ask)).contains("só a execução de um bot"));
    // A que uma conversa pediu responde a ela.
    let input = BotRunInput { prompt: "olhe".into(), source: RunSource::Manual, parent_id: Some(plain), ..BotRunInput::default() };
    let child = s.mgr.bot_run(s.bot.id, input).unwrap();
    assert!(!Manager::uses_approval_requests(&child));
    assert!(refused(s.mgr.request_approval(child.id, &ask)).contains("só a execução de um bot"));

    // O pedido do assistente entra na mesma lista, e a conversa comum não.
    let meta = [(META_ROLE.to_owned(), ROLE_CONVERSATION.to_owned())].into();
    let assistant = s.mgr.submit_with(spec(true), SubmitOptions { meta, ..SubmitOptions::default() }).unwrap().0.id;
    until(&s.mgr, assistant, |t| t.status.is_settled()).await;
    s.mgr.assistant_call(assistant, "project_remove", &json!({ "project": "outro" })).await.unwrap();
    let run = s.run().await;
    s.mgr.request_approval(run.id, &ask).unwrap();
    let waiting: Vec<Uuid> = s.waiting().into_iter().map(|(task, _)| task).collect();
    assert_eq!(waiting, [run.id, assistant], "o pedido mais novo vem primeiro");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mensagem_aprovada_chega_a_uma_tarefa_que_ainda_roda() {
    let s = setup(Autonomy::ReadOnly);
    let run = s.run().await;
    std::fs::write(&s.hold, "").unwrap();
    let spec: TaskSpec = serde_json::from_value(json!({ "agent": "claude_code", "prompt": "oi", "cwd": s.api.path, "autonomy": "read_only" })).unwrap();
    let id = s.mgr.submit(spec).unwrap().id;
    until(&s.mgr, id, |t| t.status == TaskStatus::Running && t.session_id.is_some()).await;
    s.mgr.request_approval(run.id, &json!({ "action": "task_message", "why": "O CI quebrou.", "id": id, "text": "Rode os testes" })).unwrap();
    let asked = s.mgr.assistant_actions(run.id).unwrap().remove(0);
    let done = s.mgr.assistant_decide(run.id, asked.id, true).await.unwrap();
    assert_eq!(done.state, ActionState::Done, "{done:?}");
    std::fs::remove_file(&s.hold).unwrap();
    let task = until(&s.mgr, id, |t| t.turns == 2 && t.status.is_settled()).await;
    assert!(task.queue.is_empty());
    assert_eq!(s.mgr.get_task(run.id).unwrap().turns, run.turns, "a resposta não volta ao bot");
    let author = s.mgr.events(id, None).unwrap().into_iter().rev().find_map(|e| match e.kind { EventKind::UserMessage { author, .. } => Some(author), _ => None }).flatten();
    assert_eq!(author, Some(MessageAuthor { kind: AuthorKind::Bot, task: run.id, name: "Cuida do CI".into(), approved: true }));
}
