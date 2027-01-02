//! O que o motor de workflows pede a outra máquina (ADR 0128) chega às telas pela porta que este módulo liga. A troca inteira, sem rede, é testada
//! no core (`tests/workflows_remote.rs`), com a mesma máquina de mentira.

use std::sync::Arc;

use av_core::manager::{WorkflowOrigin, WorkflowRequest};
use av_core::{BusMessage, Manager, Store};

#[path = "../../../../core/tests/fake_machine/mod.rs"]
mod fake_machine;

use crate::Config;
use crate::machines::Machines;
use crate::machines::tests::{db_in, tuning};
use crate::vault::Vault;
use fake_machine::FakeMachine;

#[tokio::test(flavor = "multi_thread")]
async fn a_tarefa_que_o_motor_pede_aparece_nas_telas_como_de_um_passo() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("projeto");
    let repo = git2::Repository::init(&folder).unwrap();
    let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    let who = git2::Signature::now("Teste", "teste@example.com").unwrap();
    repo.commit(Some("HEAD"), &who, &who, "base", &tree, &[]).unwrap();
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), Default::default()).unwrap();
    mgr.set_workflows_dir(dir.path().join("global"));
    let project = mgr.add_project(folder.to_str().unwrap(), Some("projeto".into())).unwrap().id;
    let db = db_in(dir.path());
    let config = Config { db_path: db.clone(), machines_tuning: tuning("a"), ..Config::for_tests() };
    let machines = Machines::new(mgr.clone(), Arc::new(Vault::system(&db)), &config);

    let mut machine = FakeMachine::join(&mgr, dir.path(), "perto", &folder);
    std::fs::create_dir_all(dir.path().join("global")).unwrap();
    let source = "version: 3\nname: longe\nsteps:\n  - {id: a, agent: claude, machine: perto, prompt: leia}\n";
    std::fs::write(dir.path().join("global/longe.yaml"), source).unwrap();
    let run = mgr.run_workflow(WorkflowRequest::new(project, "longe", Default::default(), WorkflowOrigin::User)).unwrap().id;
    let mut bus = mgr.subscribe();
    machine.code(&mgr).expect("o código vai");
    let mut told = Vec::new();
    while let Ok(message) = bus.try_recv() {
        if let BusMessage::RemoteTaskUpdated(task) = message {
            told.push(*task);
        }
    }
    let [task] = &told[..] else { panic!("um aviso da tarefa: {told:#?}") };
    let of = task.workflow.as_ref().expect("diz de que passo é");
    assert_eq!((of.run, of.step.as_str(), task.online), (run, "a", false));
    // A porta não segura as máquinas de pé.
    assert_eq!(Arc::strong_count(&machines), 1);
}
