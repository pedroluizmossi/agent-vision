//! A orquestração direta (ADR 0076): uma conversa só, que propõe o plano, espera a aprovação e o coordena. Com uma CLI
//! falsa, e com as tentativas de furar o que ela pode.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use av_core::assistant::{self, ActionState, DecidedBy, PlanEdit};
use av_core::direct::{META_ROLE, ROLE_DIRECT};
use av_core::work::{WorkAction, WorkFields, WorkKind, WorkStatus};
use av_core::{AgentKind, Autonomy, Delegation, Limits, Manager, ManagerError, MessageOptions, Store, SubmitOptions, Task, TaskSpec, TaskStatus};
use serde_json::{Value, json};
use uuid::Uuid;

fn folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("av-direct-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    av_core::paths::canonicalize(&dir).unwrap()
}

fn repo() -> PathBuf {
    let dir = folder();
    let repo = git2::Repository::init(&dir).unwrap();
    std::fs::write(dir.join("README.md"), "Projeto.\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("README.md")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "primeiro", &tree, &[]).unwrap();
    dir
}

/// O `Manager`, um projeto e a CLI falsa: cada turno anota os argumentos e só acaba quando `hold` não existe.
struct Scene {
    mgr: Manager,
    project: Uuid,
    dir: PathBuf,
    hold: PathBuf,
    calls: PathBuf,
}

fn scene_in(dir: PathBuf, limits: Limits, store: Store) -> Scene {
    let bin = folder();
    let (hold, calls) = (bin.join("hold"), bin.join("calls"));
    let script = format!(
        r#"echo "$*" | tr '\n' ' ' >> "{calls}"
echo >> "{calls}"
echo '{{"type":"system","subtype":"init","session_id":"sessao","model":"fake"}}'
while [ -f "{hold}" ]; do sleep 0.05; done
echo '{{"type":"result","subtype":"success","result":"Certo."}}'"#,
        calls = av_fake_cli::sh_path(&calls),
        hold = av_fake_cli::sh_path(&hold),
    );
    let claude = av_fake_cli::sh(&bin.join("claude"), &script);
    let mgr = Manager::with_limits(store, HashMap::from([(AgentKind::ClaudeCode, claude)]), limits).unwrap();
    let project = mgr.add_project(dir.to_str().unwrap(), Some("Loja".into())).unwrap().id;
    Scene { mgr, project, dir, hold, calls }
}

fn scene() -> Scene {
    scene_in(folder(), Limits::default(), Store::in_memory().unwrap())
}

impl Scene {
    fn spec(&self, extra: Value) -> TaskSpec {
        let mut spec = json!({ "agent": "claude_code", "prompt": "Faça o login", "cwd": self.dir, "autonomy": "full", "chat": true });
        spec.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(spec).unwrap()
    }

    fn try_direct(&self, extra: Value) -> Result<Task, ManagerError> {
        let options = SubmitOptions { meta: role(), ..Default::default() };
        self.mgr.submit_with(self.spec(extra), options).map(|(task, _)| task)
    }

    async fn direct(&self, extra: Value) -> Task {
        self.settled(self.try_direct(extra).unwrap().id).await
    }

    async fn until(&self, id: Uuid, done: impl Fn(&Task) -> bool) -> Task {
        let mut rx = self.mgr.subscribe();
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let task = self.mgr.get_task(id).unwrap();
                if done(&task) {
                    return task;
                }
                let _ = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await;
            }
        })
        .await
        .expect("a tarefa não chegou ao estado esperado")
    }

    async fn settled(&self, id: Uuid) -> Task {
        self.until(id, |t| t.status.is_settled()).await
    }

    async fn propose(&self, id: Uuid) -> av_core::assistant::AssistantAction {
        let reply = self.mgr.direct_call(id, "plan_propose", &json!({ "plan": plan("Login") })).await.unwrap();
        assert!(reply.starts_with("pendente"), "{reply}");
        self.pending(id)
    }

    fn pending(&self, id: Uuid) -> av_core::assistant::AssistantAction {
        self.mgr.assistant_actions(id).unwrap().into_iter().find(|a| a.state == ActionState::Pending).expect("sem proposta pendente")
    }

    fn tasks(&self) -> usize {
        self.mgr.list_tasks(1000, None, &Default::default()).unwrap().len()
    }
}

fn role() -> BTreeMap<String, String> {
    BTreeMap::from([(META_ROLE.to_owned(), ROLE_DIRECT.to_owned())])
}

fn plan(title: &str) -> String {
    json!({
        "kind": "feature", "title": title, "criteria": ["Sessão válida"],
        "children": [
            { "kind": "task", "title": format!("API de {title}"), "criteria": ["Autentica"] },
            { "kind": "task", "title": format!("Tela de {title}"), "criteria": ["Mostra erros"], "dependencies": [format!("API de {title}")] },
        ],
    })
    .to_string()
}

fn delegation(prompt: &str, work_item: Option<Uuid>) -> Delegation {
    Delegation {
        preset: None, agent: Some(AgentKind::ClaudeCode), prompt: prompt.into(), role: None, model: None, effort: None,
        autonomy: None, isolated: None, work_item, review: None,
    }
}

#[tokio::test]
async fn um_chat_so_propoe_espera_a_aprovacao_e_coordena_na_mesma_sessao() {
    let s = scene_in(repo(), Limits::default(), Store::in_memory().unwrap());
    let chat = s.direct(json!({ "isolated": true })).await;
    // Só ela existe, na própria worktree e só lendo, mesmo com `full` pedido.
    assert_eq!((s.tasks(), chat.parent_id, chat.spec.autonomy), (1, None, Autonomy::ReadOnly));
    let worktree = chat.worktree.clone().unwrap();
    assert!(s.mgr.uses_direct_tools(&chat) && !Manager::uses_assistant_tools(&chat) && !s.mgr.can_delegate(&chat));

    let proposal = s.propose(chat.id).await;
    assert_eq!((proposal.tool.as_str(), proposal.task_id, proposal.guarded), ("plan_propose", chat.id, true));
    assert_eq!((&proposal.arguments["project"], &proposal.arguments["autonomy"], &proposal.arguments["isolated"]), (&json!(s.project), &json!("full"), &json!(true)));
    assert!(s.mgr.work_items(s.project).unwrap().is_empty() && s.tasks() == 1, "a proposta não grava nem abre nada");
    let again = s.mgr.direct_call(chat.id, "plan_propose", &json!({ "plan": plan("Outro") })).await.unwrap_err();
    assert!(again.to_string().contains("plan_revise"), "{again}");

    let done = s.mgr.assistant_decide(chat.id, proposal.id, true).await.unwrap();
    assert_eq!((done.state, done.decided_by), (ActionState::Done, Some(DecidedBy::User)), "{done:?}");
    let after = s.until(chat.id, |t| t.turns == 2 && t.status.is_settled()).await;
    // Nenhuma coordenadora à parte: a conversa responde pelo objetivo, com a sessão e a worktree que já tinha.
    assert_eq!((s.tasks(), after.spec.autonomy, after.session_id.as_deref()), (1, Autonomy::Full, Some("sessao")));
    assert_eq!(after.worktree.as_ref().map(|w| &w.dir), Some(&worktree.dir));
    let lead = s.mgr.work_coordinated(chat.id).unwrap().unwrap();
    assert_eq!((lead.fields.title.as_str(), lead.execution_id, lead.status), ("Login", Some(chat.id), WorkStatus::InProgress));
    assert_eq!(s.mgr.work_items(s.project).unwrap().len(), 3);
    assert!(s.mgr.can_delegate(&after) && !s.mgr.uses_direct_tools(&after));
    let calls = std::fs::read_to_string(&s.calls).unwrap();
    let second = calls.lines().nth(1).unwrap();
    assert!(second.contains("sessao"), "a aprovação continua a mesma sessão da CLI: {second}");
    let log = serde_json::to_string(&s.mgr.events(chat.id, None).unwrap()).unwrap();
    assert!(log.contains("O usuário aprovou o plano desta conversa") && log.contains(&lead.id.to_string()), "{log}");
    // O estado do plano é o dela, com uma linha só de tarefa.
    let state = s.mgr.plan_state(chat.id).unwrap();
    assert_eq!((state["tasks"].as_array().unwrap().len(), &state["next"]), (1, &json!("work")), "{state}");

    // Um pedido só tem um fim, e a conversa, um plano só.
    assert!(matches!(s.mgr.assistant_decide(chat.id, proposal.id, true).await, Err(ManagerError::Conflict(_))));
    let more = s.mgr.direct_call(chat.id, "plan_propose", &json!({ "plan": plan("Outro") })).await.unwrap_err();
    assert!(more.to_string().contains("já tem um plano aprovado"), "{more}");
}

#[tokio::test]
async fn nenhuma_subtarefa_abre_antes_da_aprovacao_e_depois_a_conversa_delega_os_itens() {
    let s = scene();
    std::fs::write(&s.hold, "").unwrap();
    let chat = s.try_direct(json!({})).unwrap();
    s.until(chat.id, |t| t.status == TaskStatus::Running && t.session_id.is_some()).await;
    let gated = |e: ManagerError| assert!(e.to_string().contains("não tem um plano aprovado"), "{e}");
    // Com o turno aberto, que é quando uma ferramenta chamaria, e também com a proposta já feita.
    gated(s.mgr.delegate(chat.id, delegation("Faça já", None)).unwrap_err());
    let proposal = s.propose(chat.id).await;
    gated(s.mgr.delegate(chat.id, delegation("Faça já", None)).unwrap_err());
    let item: Uuid = proposal.arguments["plan"][1]["id"].as_str().unwrap().parse().unwrap();
    assert!(s.mgr.delegate(chat.id, delegation("Faça já", Some(item))).is_err());
    gated(s.mgr.assistant_ask(chat.id, "delegue por mim", Vec::new()).unwrap_err());
    assert_eq!(s.tasks(), 1);

    // Aprovar no meio do turno: o plano fica gravado e o aviso espera o turno acabar, sem entrar nele.
    let done = s.mgr.assistant_decide(chat.id, proposal.id, true).await.unwrap();
    assert_eq!(done.state, ActionState::Done, "{done:?}");
    let now = s.mgr.get_task(chat.id).unwrap();
    assert_eq!((now.turns, now.queue.len(), s.mgr.can_delegate(&now)), (1, 1, false), "este turno ainda é o só leitura");
    std::fs::remove_file(&s.hold).unwrap();
    s.until(chat.id, |t| t.turns == 2 && t.status.is_settled()).await;

    // Coordenando: delega a tarefa liberada, e a que depende dela ainda não.
    std::fs::write(&s.hold, "").unwrap();
    s.mgr.send_message(chat.id, "siga".into()).unwrap();
    s.until(chat.id, |t| t.status == TaskStatus::Running).await;
    let blocked: Uuid = proposal.arguments["plan"][2]["id"].as_str().unwrap().parse().unwrap();
    assert!(s.mgr.delegate(chat.id, delegation("Tela", Some(blocked))).unwrap_err().to_string().contains("depende"));
    let child = s.mgr.delegate(chat.id, delegation("API", Some(item))).unwrap();
    assert_eq!((child.parent_id, child.spec.autonomy), (Some(chat.id), Autonomy::Full));
    // A subtarefa não herda o papel nem as ferramentas de planejar.
    assert!(!s.mgr.uses_direct_tools(&child) && !child.meta.contains_key(META_ROLE));
    assert!(s.mgr.direct_call(child.id, "plan_propose", &json!({ "plan": plan("X") })).await.is_err());
    std::fs::remove_file(&s.hold).unwrap();
    s.settled(child.id).await;
    s.settled(chat.id).await;
}

#[tokio::test]
async fn o_aceite_das_dependencias_retoma_a_propria_conversa() {
    let s = scene();
    let chat = s.direct(json!({})).await;
    let proposal = s.propose(chat.id).await;
    s.mgr.assistant_decide(chat.id, proposal.id, true).await.unwrap();
    s.until(chat.id, |t| t.turns == 2 && t.status.is_settled()).await;
    let api = s.mgr.work_items(s.project).unwrap()[1].id;
    s.mgr.transition_work_item(s.project, api, WorkAction::Accept, false).unwrap();
    s.until(chat.id, |t| t.turns == 3 && t.status.is_settled()).await;
    let log = serde_json::to_string(&s.mgr.events(chat.id, None).unwrap()).unwrap();
    assert!(log.contains("Dependências aceitas liberaram as tarefas"), "{log}");
}

#[tokio::test]
async fn as_ferramentas_do_assistente_recusam_a_orquestracao_direta() {
    let s = scene();
    let chat = s.direct(json!({})).await;
    let other = s.mgr.add_project(folder().to_str().unwrap(), Some("Outro".into())).unwrap().id;
    for tool in assistant::TOOLS {
        let arguments = json!({ "project": other, "prompt": "x", "plan": plan("X"), "id": chat.id, "text": "x", "ids": [chat.id], "changes": "{}", "path": folder(), "name": "x" });
        let refused = s.mgr.assistant_call(chat.id, tool.name, &arguments).await.unwrap_err();
        assert!(refused.to_string().contains("não é uma conversa do assistente"), "{}: {refused}", tool.name);
        if !tool.name.starts_with("plan_") {
            assert!(s.mgr.direct_call(chat.id, tool.name, &arguments).await.unwrap_err().to_string().contains("desconhecida"), "{}", tool.name);
        }
    }
    assert!(s.mgr.assistant_actions(chat.id).unwrap().is_empty());
    // Nem o nível do Assistente vale para ela.
    assert!(s.mgr.set_assistant_conversation_level(chat.id, Some(assistant::AssistantLevel::Full)).is_err());

    // Um projeto nos argumentos não muda o da proposta, e uma dependência de outro projeto não entra.
    let foreign = s.mgr.create_work_item(other, WorkKind::Task, WorkFields { title: "Externa".into(), ..Default::default() }).unwrap();
    let mut draft: Value = serde_json::from_str(&plan("Login")).unwrap();
    draft["children"][0]["dependencies"] = json!([foreign.id]);
    assert!(s.mgr.direct_call(chat.id, "plan_propose", &json!({ "plan": draft.to_string() })).await.is_err());
    s.mgr.direct_call(chat.id, "plan_propose", &json!({ "plan": plan("Login"), "project": other })).await.unwrap();
    assert_eq!(s.pending(chat.id).arguments["project"], json!(s.project));
}

#[tokio::test]
async fn so_quem_tem_o_papel_propoe_e_a_autonomia_nao_sobe_por_mensagem() {
    let s = scene();
    // A tarefa comum e a conversa do Assistente não têm as ferramentas.
    let plain = s.settled(s.mgr.submit(s.spec(json!({}))).unwrap().id).await;
    let meta = BTreeMap::from([(assistant::META_ROLE.to_owned(), assistant::ROLE_CONVERSATION.to_owned())]);
    let helper = s.mgr.submit_with(s.spec(json!({})), SubmitOptions { meta, ..Default::default() }).unwrap().0;
    let helper = s.settled(helper.id).await;
    for id in [plain.id, helper.id] {
        for tool in ["plan_propose", "plan_proposal", "plan_revise"] {
            let refused = s.mgr.direct_call(id, tool, &json!({ "plan": plan("X"), "changes": "{}" })).await.unwrap_err();
            assert!(refused.to_string().contains("não é uma orquestração direta"), "{refused}");
        }
    }
    assert!(s.mgr.can_delegate(&plain), "a tarefa comum segue delegando");

    let chat = s.direct(json!({})).await;
    s.propose(chat.id).await;
    let options = MessageOptions { autonomy: Some(Autonomy::Full), ..Default::default() };
    s.mgr.send_message_with(chat.id, "comece já".into(), options).unwrap();
    let after = s.settled(chat.id).await;
    assert_eq!((after.turns, after.spec.autonomy, s.mgr.can_delegate(&after)), (2, Autonomy::ReadOnly, false));
    // Ramificar daria uma conversa sem o portão, com o mesmo contexto.
    assert!(s.mgr.fork_task(chat.id, "siga".into()).await.is_err());
    // O reenvio é outra orquestração, no mesmo ponto: ainda sem plano.
    let retried = s.settled(s.mgr.retry(chat.id).unwrap().id).await;
    assert!(s.mgr.uses_direct_tools(&retried) && retried.spec.autonomy == Autonomy::ReadOnly);
}

#[tokio::test]
async fn o_envio_recusa_o_que_abriria_trabalho_sem_plano() {
    let s = scene();
    let preset = |delegates_to: Value| {
        let input = json!({ "name": format!("P{}", Uuid::new_v4().simple()).chars().take(20).collect::<String>(), "description": "x", "agent": "claude_code",
            "autonomy": "full", "isolated": false, "instructions": "x", "delegates_to": delegates_to });
        s.mgr.create_preset(serde_json::from_value(input).unwrap()).unwrap().id
    };
    let free = preset(json!([]));
    let refused = |extra: Value, why: &str| {
        let error = s.try_direct(extra).unwrap_err().to_string();
        assert!(error.contains(why), "{error}");
    };
    refused(json!({ "cwd": folder() }), "projeto cadastrado");
    refused(json!({ "review_with": free }), "revisão automática");
    refused(json!({ "repeat_daily": true, "start_at": chrono::Utc::now() + chrono::Duration::hours(1) }), "repetição");
    let item = s.mgr.create_work_item(s.project, WorkKind::Feature, WorkFields { title: "Pronta".into(), ..Default::default() }).unwrap().id;
    s.mgr.create_work_item(s.project, WorkKind::Task, WorkFields { title: "Filha".into(), parent_id: Some(item), ..Default::default() }).unwrap();
    let options = SubmitOptions { meta: role(), work_id: Some(item), ..Default::default() };
    assert!(s.mgr.submit_with(s.spec(json!({})), options).unwrap_err().to_string().contains("começa sem item"));
    let mut both = role();
    both.insert(assistant::META_ROLE.into(), assistant::ROLE_CONVERSATION.into());
    assert!(s.mgr.submit_with(s.spec(json!({})), SubmitOptions { meta: both, ..Default::default() }).is_err());
    s.mgr.set_terminal_delegation(s.project, Some(Autonomy::ReadOnly)).unwrap();
    refused(json!({}), "só leitura");
    assert_eq!(s.tasks(), 0);

    // Sem subtarefas nos limites não há o que coordenar.
    let none = scene_in(folder(), Limits { max_depth: 0, ..Limits::default() }, Store::in_memory().unwrap());
    assert!(none.try_direct(json!({})).unwrap_err().to_string().contains("não permitem subtarefas"));
    // Fora de um repositório com commits a isolação pedida cede, em vez de recusar.
    let bare = scene();
    git2::Repository::init(&bare.dir).unwrap();
    assert!(bare.direct(json!({ "isolated": true })).await.worktree.is_none());
}

#[tokio::test]
async fn editar_aceitar_revisar_e_recusar_valem_na_propria_conversa() {
    let s = scene();
    let chat = s.direct(json!({})).await;
    let first = s.propose(chat.id).await;
    let id = |n: usize| -> Uuid { first.arguments["plan"][n]["id"].as_str().unwrap().parse().unwrap() };
    let edit = PlanEdit {
        version: 0, title: "API segura".into(), description: String::new(), criteria: vec!["Limita tentativas".into()],
        dependencies: vec![], review_required: true, integration_required: false,
    };
    s.mgr.assistant_edit_plan(chat.id, first.id, id(1), edit).unwrap();
    // O que ele escreveu está aceito: o agent não muda, e só revê o resto.
    let revise = |item: Uuid| json!({ "changes": json!({ "update": [{ "item": item, "title": "Novo" }] }).to_string() });
    assert!(s.mgr.direct_call(chat.id, "plan_revise", &revise(id(1))).await.unwrap_err().to_string().contains("já aceitou"));
    s.mgr.direct_call(chat.id, "plan_revise", &revise(id(2))).await.unwrap();
    let seen: Value = serde_json::from_str(&s.mgr.direct_call(chat.id, "plan_proposal", &json!({})).await.unwrap()).unwrap();
    assert_eq!((&seen[0]["items"][1]["accepted"], &seen[0]["items"][2]["title"]), (&json!(true), &json!("Novo")));
    // Aprovar a versão que não está mais na tela é recusado, e o pedido segue pendente.
    assert!(matches!(s.mgr.assistant_decide_version(chat.id, first.id, true, Some(1)).await, Err(ManagerError::Conflict(_))));

    // Recusada: nada grava, a conversa fica sabendo e pode propor de novo.
    let denied = s.mgr.assistant_decide(chat.id, first.id, false).await.unwrap();
    assert_eq!(denied.state, ActionState::Denied);
    let told = s.until(chat.id, |t| t.turns == 2 && t.status.is_settled()).await;
    assert!(s.mgr.work_items(s.project).unwrap().is_empty() && s.mgr.uses_direct_tools(&told));
    let second = s.propose(chat.id).await;
    let done = s.mgr.assistant_decide(chat.id, second.id, true).await.unwrap();
    assert_eq!(done.state, ActionState::Done, "{done:?}");
}

#[tokio::test]
async fn a_aprovacao_confere_de_novo_e_falhar_nao_libera_a_conversa() {
    let s = scene_in(repo(), Limits { max_active: 4, ..Limits::default() }, Store::in_memory().unwrap());
    let chat = s.direct(json!({ "isolated": true })).await;
    let turns = std::cell::Cell::new(1);
    let fails = async |why: &str| {
        let action = s.pending(chat.id);
        let closed = s.mgr.assistant_decide(chat.id, action.id, true).await.unwrap();
        assert_eq!(closed.state, ActionState::Failed);
        assert!(closed.result.as_deref().unwrap_or_default().contains(why), "{closed:?}");
        turns.set(turns.get() + 1);
        let task = s.until(chat.id, |t| t.turns == turns.get() && t.status.is_settled()).await;
        assert!(s.mgr.uses_direct_tools(&task) && !s.mgr.can_delegate(&task));
        assert!(s.mgr.work_items(s.project).unwrap().iter().all(|i| i.execution_id.is_none()));
    };
    s.propose(chat.id).await;
    s.mgr.set_subtask_limits(serde_json::from_value(json!({ "max_active": 6 })).unwrap()).unwrap();
    fails("mudou de 4 para 6").await;
    // Um item com o mesmo título nasceu depois da proposta.
    s.propose(chat.id).await;
    let twin = s.mgr.create_work_item(s.project, WorkKind::Feature, WorkFields { title: "login".into(), ..Default::default() }).unwrap();
    fails("já existe um item com esse título").await;
    s.mgr.update_work_item(s.project, twin.id, WorkFields { title: "Outro assunto".into(), ..twin.fields }).unwrap();
    // Sem a worktree não há onde coordenar.
    s.propose(chat.id).await;
    s.mgr.discard_worktree(chat.id).await.unwrap();
    let action = s.pending(chat.id);
    let closed = s.mgr.assistant_decide(chat.id, action.id, true).await.unwrap();
    assert_eq!(closed.state, ActionState::Failed);
    assert!(closed.result.unwrap().contains("worktree"));
}

#[tokio::test]
async fn o_banco_reaberto_mantem_a_espera_e_o_plano_e_as_conversas_antigas_seguem_iguais() {
    let path = folder().join("av.db");
    let dir = folder();
    let (waiting, leading, old, proposal) = {
        let s = scene_in(dir.clone(), Limits::default(), Store::open(&path).unwrap());
        let waiting = s.direct(json!({})).await;
        let proposal = s.propose(waiting.id).await;
        let leading = s.direct(json!({})).await;
        s.mgr.direct_call(leading.id, "plan_propose", &json!({ "plan": plan("Busca") })).await.unwrap();
        s.mgr.assistant_decide(leading.id, s.pending(leading.id).id, true).await.unwrap();
        s.until(leading.id, |t| t.turns == 2 && t.status.is_settled()).await;
        // Como antes desta mudança: a execução raiz de uma feature do quadro, sem marca nenhuma.
        let feature = s.mgr.create_work_item(s.project, WorkKind::Feature, WorkFields { title: "Antiga".into(), ..Default::default() }).unwrap().id;
        s.mgr.create_work_item(s.project, WorkKind::Task, WorkFields { title: "Filha antiga".into(), parent_id: Some(feature), ..Default::default() }).unwrap();
        let old = s.mgr.submit_with(s.spec(json!({})), SubmitOptions { work_id: Some(feature), ..Default::default() }).unwrap().0;
        let old = s.settled(old.id).await;
        (waiting.id, leading.id, old.id, proposal.id)
    };
    let mgr = Manager::with_limits(Store::open(&path).unwrap(), HashMap::new(), Limits::default()).unwrap();
    let get = |id| mgr.get_task(id).unwrap();
    assert!(mgr.uses_direct_tools(&get(waiting)) && !mgr.can_delegate(&get(waiting)));
    assert_eq!(mgr.assistant_actions(waiting).unwrap()[0].id, proposal);
    for id in [leading, old] {
        assert!(mgr.can_delegate(&get(id)) && !mgr.uses_direct_tools(&get(id)));
        assert_eq!(mgr.plan_state(id).unwrap()["tasks"].as_array().unwrap().len(), 1);
    }
    assert!(mgr.assistant_actions(old).is_err(), "a coordenadora comum não tem pedidos");
}

#[tokio::test]
async fn o_assistente_segue_pai_de_mais_de_uma_orquestracao() {
    let s = scene();
    let meta = BTreeMap::from([(assistant::META_ROLE.to_owned(), assistant::ROLE_CONVERSATION.to_owned())]);
    let chat = s.mgr.submit_with(s.spec(json!({ "cwd": folder() })), SubmitOptions { meta, ..Default::default() }).unwrap().0;
    s.settled(chat.id).await;
    let other = s.mgr.add_project(folder().to_str().unwrap(), Some("Outro".into())).unwrap().id;
    let mut leads = Vec::new();
    for (project, title) in [(s.project, "Login"), (s.project, "Busca"), (other, "Login")] {
        s.mgr.assistant_call(chat.id, "task_delegate", &json!({ "project": project, "prompt": "Coordene", "plan": plan(title) })).await.unwrap();
        let done = s.mgr.assistant_decide(chat.id, s.pending(chat.id).id, true).await.unwrap();
        assert_eq!(done.state, ActionState::Done, "{done:?}");
        let result: Value = serde_json::from_str(done.result.as_deref().unwrap()).unwrap();
        let lead: Uuid = result["id"].as_str().unwrap().parse().unwrap();
        s.settled(lead).await;
        s.settled(chat.id).await;
        leads.push(lead);
    }
    for lead in &leads {
        let task = s.mgr.get_task(*lead).unwrap();
        assert_eq!(task.parent_id, Some(chat.id));
        assert!(s.mgr.can_delegate(&task) && !s.mgr.uses_direct_tools(&task));
        assert!(s.mgr.work_coordinated(*lead).unwrap().is_some());
    }
    assert_eq!(s.mgr.assistant_actions(chat.id).unwrap().len(), 3);
}

/// O perfil escolhido no envio vai para o plano na aprovação, como uma cópia; sem escolha, o plano fica sem nenhum.
#[tokio::test]
async fn a_aprovacao_grava_no_plano_o_perfil_escolhido_no_envio() {
    for (chosen, expected) in [(Some("meu"), json!("meu")), (Some("apagado"), json!(null)), (None, json!(null))] {
        let s = scene();
        s.mgr.save_orchestration_profile(serde_json::from_value(json!({ "name": "Meu" })).unwrap()).unwrap();
        let mut meta = role();
        meta.extend(chosen.map(|id| (av_core::direct::META_PROFILE.to_owned(), id.to_owned())));
        let sent = s.mgr.submit_with(s.spec(json!({})), SubmitOptions { meta, ..Default::default() }).unwrap().0;
        let chat = s.settled(sent.id).await;
        let proposal = s.propose(chat.id).await;
        assert_eq!(s.mgr.assistant_decide(chat.id, proposal.id, true).await.unwrap().state, ActionState::Done);
        assert_eq!(s.mgr.plan_state(chat.id).unwrap()["policy"]["profile"]["id"], expected, "{chosen:?}");
        s.settled(chat.id).await;
    }
}

/// O perfil da pessoa vale já na prévia que ela aprova e, depois, nas vagas e nas correções; o embutido segue os limites do daemon.
#[tokio::test]
async fn os_limites_do_perfil_valem_na_previa_e_no_plano() {
    for (chosen, active, retries, corrections) in [("meu", 1, 3, 0), ("standard", 10, 1, 2)] {
        let s = scene();
        let input = json!({ "name": "Meu", "max_parallel": 1, "retries": 3, "corrections": 0 });
        s.mgr.save_orchestration_profile(serde_json::from_value(input).unwrap()).unwrap();
        let mut meta = role();
        meta.insert(av_core::direct::META_PROFILE.to_owned(), chosen.to_owned());
        let sent = s.mgr.submit_with(s.spec(json!({})), SubmitOptions { meta, ..Default::default() }).unwrap().0;
        let chat = s.settled(sent.id).await;
        let proposal = s.propose(chat.id).await;
        let shown = &proposal.arguments;
        assert_eq!(
            (&shown["max_active"], &shown["supervision"]["retries"], &shown["supervision"]["corrections"]),
            (&json!(active), &json!(retries), &json!(corrections)),
            "{chosen}"
        );
        assert_eq!(s.mgr.assistant_decide(chat.id, proposal.id, true).await.unwrap().state, ActionState::Done);
        s.settled(chat.id).await;
    }
}
