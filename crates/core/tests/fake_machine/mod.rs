//! Uma máquina de mentira do outro lado da ligação: um segundo repositório, as tarefas que o central pediu e as respostas dela, sem rede nenhuma.
//! Conversa com o `Manager` pelos mesmos métodos que o daemon usa ([`Manager::code_next`], `remote_outgoing`, `remote_synced`...), e cada troca é
//! um passo à parte, para o teste parar, cair ou recusar entre duas.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use av_core::machines::Machine;
use av_core::manager::{CodeJob, CodeOutcome};
use av_core::remote::{Catalog, CatalogAgent, CatalogModel, CatalogPreset, RemoteAction, RemotePermission, RemoteSpec, SharedProject};
use av_core::store::{RemoteOutcome, RemoteOutgoing, RemotePage, RemoteSource, RemoteSynced};
use av_core::{AgentKind, Manager, Task, TaskStatus};
use chrono::{Duration, Utc};
use uuid::Uuid;

/// Uma tarefa na máquina.
pub struct There {
    pub task_id: Uuid,
    pub task: Task,
    pub spec: RemoteSpec,
    /// O último commit dela.
    pub tip: String,
    pub messages: Vec<String>,
}

pub struct FakeMachine {
    pub name: String,
    pub source: RemoteSource,
    pub repo: PathBuf,
    pub catalog: Catalog,
    /// Pelo id daqui.
    pub tasks: HashMap<Uuid, There>,
    /// Os ids que ela recebeu para criar, na ordem, também os repetidos.
    pub asked: Vec<Uuid>,
    pub cancels: usize,
    cursor: u64,
}

/// Grava um commit com `files` sobre `parent`, sem pasta de trabalho.
pub fn commit_on(repo: &Path, parent: &str, files: &[(&str, &str)], message: &str) -> String {
    let repo = git2::Repository::open(repo).unwrap();
    let parent = repo.find_commit(git2::Oid::from_str(parent).unwrap()).unwrap();
    let mut tree = repo.treebuilder(Some(&parent.tree().unwrap())).unwrap();
    for (name, text) in files {
        tree.insert(name, repo.blob(text.as_bytes()).unwrap(), 0o100644).unwrap();
    }
    let tree = repo.find_tree(tree.write().unwrap()).unwrap();
    let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(None, &who, &who, message, &tree, &[&parent]).unwrap().to_string()
}

/// Copia um commit e o que ele alcança de um repositório para o outro.
pub fn copy_commit(from: &Path, to: &Path, commit: &str) -> Result<(), git2::Error> {
    let name = format!("refs/agent-vision/{}", Uuid::new_v4().simple());
    git2::Repository::open(from)?.reference(&name, git2::Oid::from_str(commit)?, true, "teste")?;
    let to = git2::Repository::open(to)?;
    to.remote_anonymous(from.to_str().unwrap())?.fetch(&[format!("+{name}:{name}")], None, None)
}

impl FakeMachine {
    /// Entra no central com uma cópia do projeto de `origin`, liberado com tudo.
    pub fn join(mgr: &Manager, dir: &Path, name: &str, origin: &Path) -> Self {
        let repo = dir.join(format!("maquina-{}", Uuid::new_v4().simple()));
        git2::Repository::clone(origin.to_str().unwrap(), &repo).unwrap();
        let project = SharedProject {
            id: Uuid::new_v4(),
            name: "projeto".into(),
            git: true,
            permissions: vec![RemotePermission::Talk, RemotePermission::Review, RemotePermission::Code],
            full: true,
        };
        let model = CatalogModel { id: "forte".into(), label: "Forte".into(), efforts: Vec::new() };
        let agent = CatalogAgent { kind: AgentKind::ClaudeCode, label: "Claude Code".into(), models: vec![model], accounts: Vec::new() };
        let preset = CatalogPreset { id: Uuid::new_v4(), name: "de lá".into(), agent: AgentKind::ClaudeCode };
        let catalog = Catalog { projects: vec![project], agents: vec![agent], presets: vec![preset] };
        let source = RemoteSource { machine: Uuid::new_v4(), entry: Uuid::new_v4(), generation: Uuid::new_v4() };
        let mut machine = FakeMachine { name: name.into(), source, repo, catalog, tasks: HashMap::new(), asked: Vec::new(), cancels: 0, cursor: 0 };
        machine.enroll(mgr);
        machine.publish(mgr);
        machine
    }

    /// Usa um convite novo, como uma entrada nova da mesma máquina.
    pub fn enroll(&mut self, mgr: &Manager) {
        self.source.entry = Uuid::new_v4();
        let code = Uuid::new_v4().to_string();
        let RemoteSource { machine, entry, generation } = self.source;
        let row = Machine { id: machine, entry, generation, name: self.name.clone(), os: "linux".into(), version: "1".into(), created_at: Utc::now(), last_seen_at: None };
        mgr.add_machine_invite(&code, Utc::now() + Duration::minutes(10)).unwrap();
        mgr.enroll_machine(&code, &format!("token-{entry}"), &row).unwrap();
        self.link(mgr);
    }

    pub fn link(&self, mgr: &Manager) {
        mgr.remote_link_up(self.source).unwrap().expect("a máquina é deste central");
    }

    /// Conta ao central o catálogo de agora.
    pub fn publish(&self, mgr: &Manager) {
        mgr.set_machine_catalog(self.source, &self.catalog).unwrap().expect("a máquina é deste central");
    }

    pub fn project(&mut self) -> &mut SharedProject {
        &mut self.catalog.projects[0]
    }

    /// Faz uma troca de código, se houver. `None`: não há.
    pub fn code(&mut self, mgr: &Manager) -> Option<CodeJob> {
        let job = mgr.code_next(self.source, &HashSet::new()).unwrap()?;
        let outcome = self.carry(&job);
        mgr.code_done(self.source, job.key(), outcome).unwrap();
        Some(job)
    }

    /// Move os commits de uma troca, sem contar ao central.
    pub fn carry(&self, job: &CodeJob) -> CodeOutcome {
        match job {
            CodeJob::Send { project, remote_project, tip, .. } => {
                assert_eq!(*remote_project, self.catalog.projects[0].id);
                copy_commit(project, &self.repo, tip).unwrap();
                CodeOutcome::Sent
            }
            CodeJob::Receive { project, task, base, .. } => {
                let there = self.tasks.values().find(|t| t.task_id == *task).expect("a máquina tem a tarefa");
                assert_eq!(there.spec.base_sha.as_ref(), Some(base));
                copy_commit(&self.repo, project, &there.tip).unwrap();
                CodeOutcome::Received { tip: there.tip.clone() }
            }
        }
    }

    /// Atende um pedido da fila, se houver.
    pub fn serve(&mut self, mgr: &Manager) -> bool {
        let Some(next) = mgr.remote_outgoing(self.source, &HashSet::new()).unwrap() else { return false };
        match next {
            RemoteOutgoing::Create { id, spec } => {
                let source = self.source;
                let there = self.create(id, *spec);
                assert!(mgr.remote_accepted(source, id, there.task_id, Some((&there.task, None))).unwrap());
            }
            RemoteOutgoing::Act { id, task_id, action_id, action } => {
                let there = self.tasks.get_mut(&id).unwrap();
                match action {
                    RemoteAction::Message { text } => {
                        there.messages.push(text);
                        there.task.turns += 1;
                        there.task.status = TaskStatus::Running;
                        there.task.summary = None;
                        there.task.asking = false;
                    }
                    RemoteAction::Cancel => {
                        self.cancels += 1;
                        there.task.status = TaskStatus::Cancelled;
                    }
                    other => panic!("ação inesperada: {other:?}"),
                }
                let done = RemoteOutcome::Done { task_id, task: Some(Box::new(there.task.clone())), rev: None };
                mgr.remote_settled(self.source, action_id, &done).unwrap();
            }
        }
        true
    }

    /// Cria a tarefa, ou devolve a que já existe para o mesmo pedido.
    pub fn create(&mut self, id: Uuid, spec: RemoteSpec) -> &There {
        self.asked.push(id);
        let base = spec.base_sha.clone().expect("o pedido de um passo diz o commit");
        let repo = git2::Repository::open(&self.repo).unwrap();
        repo.find_commit(git2::Oid::from_str(&base).unwrap()).expect("o commit de partida já está na máquina");
        self.tasks.entry(id).or_insert_with(|| {
            let task = serde_json::from_value(serde_json::json!({
                "id": id, "agent": "claude_code", "prompt": spec.prompt, "cwd": "/longe", "status": "running", "created_at": Utc::now(), "started_at": Utc::now(),
                "finished_at": null, "exit_code": null, "session_id": null, "cost_usd": 0.25, "summary": null, "retry_of": null, "turns": 1,
                "tokens": { "input": 100, "output": 10 },
            }));
            There { task_id: Uuid::new_v4(), task: task.unwrap(), spec, tip: base, messages: Vec::new() }
        })
    }

    /// Leva código e pedidos até não haver mais nada a fazer.
    pub fn pump(&mut self, mgr: &Manager) {
        for _ in 0..50 {
            if self.code(mgr).is_none() && !self.serve(mgr) {
                return;
            }
        }
        panic!("a fila da máquina não sossega");
    }

    /// Conta ao central o estado de todas as tarefas, menos as de `withheld`.
    pub fn sync_without(&mut self, mgr: &Manager, withheld: &[Uuid]) {
        self.cursor += 1;
        let (hidden, shown): (Vec<_>, Vec<_>) = self.tasks.iter().partition(|(id, _)| withheld.contains(id));
        let tasks = shown
            .into_iter()
            .map(|(id, t)| RemoteSynced { task_id: t.task_id, client_ref: *id, task: Some(Box::new(t.task.clone())), last_seq: 0, rev: None })
            .collect();
        let page = RemotePage {
            asked: mgr.remote_cursor(self.source).unwrap().expect("a ligação vale"),
            tasks,
            withheld: hidden.into_iter().map(|(_, t)| t.task_id).collect(),
            kept: Vec::new(),
            cursor: self.cursor.to_string(),
            more: false,
            reset: false,
        };
        mgr.remote_synced(self.source, &page).unwrap().expect("a página serve");
    }

    pub fn sync(&mut self, mgr: &Manager) {
        self.sync_without(mgr, &[]);
    }

    /// Uma consulta sem novidade: só confirma que tudo continua como estava.
    pub fn quiet_sync(&mut self, mgr: &Manager) {
        self.cursor += 1;
        let asked = mgr.remote_cursor(self.source).unwrap().unwrap();
        let page = RemotePage { asked, tasks: Vec::new(), withheld: Vec::new(), kept: Vec::new(), cursor: self.cursor.to_string(), more: false, reset: false };
        assert!(mgr.remote_synced(self.source, &page).unwrap().unwrap().updated.is_empty());
    }

    /// Muda a tarefa na máquina e conta ao central.
    pub fn change(&mut self, mgr: &Manager, id: Uuid, change: impl FnOnce(&mut Task)) {
        change(&mut self.tasks.get_mut(&id).expect("a máquina tem a tarefa").task);
        self.sync(mgr);
    }

    /// O agent da máquina grava `files` num commit, sem acabar.
    pub fn commit(&mut self, id: Uuid, files: &[(&str, &str)]) -> String {
        let there = self.tasks.get_mut(&id).expect("a máquina tem a tarefa");
        there.tip = commit_on(&self.repo, &there.tip, files, "trabalho de longe");
        there.tip.clone()
    }

    /// O turno acaba bem, com `files` num commit.
    pub fn finish(&mut self, mgr: &Manager, id: Uuid, files: &[(&str, &str)], answer: &str) -> String {
        let tip = if files.is_empty() { self.tasks[&id].tip.clone() } else { self.commit(id, files) };
        let status = if self.tasks[&id].task.spec.autonomy == av_core::Autonomy::Full { TaskStatus::Review } else { TaskStatus::Completed };
        self.change(mgr, id, |task| (task.status, task.summary) = (status, Some(answer.into())));
        tip
    }
}
