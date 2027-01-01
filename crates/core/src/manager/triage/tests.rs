//! Um projeto e worktrees em pastas temporárias. Nenhuma CLI de verdade: a dos laudos é falsa.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use git2::{Repository, Signature};
use serde_json::json;

use super::*;
use crate::model::{AgentKind, MergedPull, WorktreeDelivery, WorktreeState};
use crate::store::Store;

struct World {
    dir: tempfile::TempDir,
    mgr: Manager,
    busy: Arc<AtomicBool>,
}

fn commit(path: &Path, file: &str, text: &str) -> String {
    let repo = Repository::open(path).unwrap();
    std::fs::write(path.join(file), text).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(file)).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = Signature::now("Teste", "teste@example.com").unwrap();
    let parent = repo.head().ok().map(|head| head.peel_to_commit().unwrap());
    repo.commit(Some("HEAD"), &sig, &sig, file, &tree, &parent.iter().collect::<Vec<_>>()).unwrap().to_string()
}

impl World {
    fn new() -> Self {
        Self::with(HashMap::new())
    }

    fn with(binaries: HashMap<AgentKind, PathBuf>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("app");
        std::fs::create_dir(&project).unwrap();
        let repo = Repository::init(&project).unwrap();
        repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        commit(&project, ".gitignore", ".env\n");
        let mgr = Manager::build(Store::open(&dir.path().join("av.db")).unwrap(), binaries, dir.path().join("worktrees"), Default::default()).unwrap();
        mgr.set_attachments_dir(dir.path().join("attachments"));
        let busy = Arc::new(AtomicBool::new(false));
        let seen = busy.clone();
        mgr.set_folder_watch(move |_| seen.load(Ordering::SeqCst));
        Self { dir, mgr, busy }
    }

    fn project(&self) -> PathBuf {
        self.dir.path().join("app")
    }

    /// Uma tarefa parada há `hours` horas, com worktree se `status` for `review`.
    fn task(&self, status: &str, parent: Option<Uuid>, hours: i64) -> Uuid {
        let (id, at) = (Uuid::new_v4(), Utc::now() - chrono::Duration::hours(hours));
        let mut task: Task = serde_json::from_value(json!({
            "id": id, "agent": "claude_code", "prompt": "conserte o login", "cwd": self.project(), "status": status, "created_at": at, "started_at": at,
            "finished_at": at, "exit_code": 0, "session_id": null, "cost_usd": null, "summary": "pronto", "retry_of": null,
            "parent_id": parent, "root_id": parent,
        })).unwrap();
        if status == "review" {
            let short = &id.simple().to_string()[..8];
            task.worktree = Some(git::create_worktree(&self.project(), &self.dir.path().join(format!("worktrees/av-{short}")), short).unwrap());
        }
        self.mgr.inner.store.save_task(&task).unwrap();
        id
    }

    fn get(&self, id: Uuid) -> Task {
        self.mgr.get_task(id).unwrap()
    }

    fn change(&self, id: Uuid, change: impl FnOnce(&mut Task)) {
        let mut task = self.get(id);
        change(&mut task);
        self.mgr.inner.store.save_task(&task).unwrap();
    }

    fn folder(&self, id: Uuid) -> PathBuf {
        self.get(id).worktree.unwrap().path.into()
    }

    async fn item(&self, id: Uuid) -> WorktreeTriage {
        self.mgr.worktree_triage().await.unwrap().items.into_iter().find(|item| item.task.id == id).unwrap()
    }

    async fn pick(&self, id: Uuid) -> TriagePick {
        TriagePick { id, stamp: self.item(id).await.stamp }
    }

    fn patches(&self) -> usize {
        std::fs::read_dir(self.dir.path().join("discarded")).map_or(0, |dir| dir.count())
    }
}

#[tokio::test]
async fn so_o_que_e_certo_vem_marcado() {
    let w = World::new();
    let (empty, work, secret) = (w.task("review", None, 1), w.task("review", None, 1), w.task("review", None, 1));
    commit(&w.folder(work), "novo.txt", "conteudo novo do arquivo\n");
    std::fs::write(w.folder(secret).join(".env"), "SENHA=1").unwrap();
    let found = w.item(empty).await;
    assert!(found.fate == WorktreeFate::Unchanged && found.preselect && found.discardable);
    let found = w.item(work).await;
    assert!(found.fate == WorktreeFate::Doubtful && !found.preselect && found.discardable);
    let found = w.item(secret).await;
    assert!(found.fate == WorktreeFate::Unchanged && !found.preselect && found.facts.ignored == [".env"]);
    // Um passo de workflow tem o próprio fechamento.
    w.change(empty, |task| drop(task.meta.insert("workflow-run.id".into(), "x".into())));
    let found = w.item(empty).await;
    assert!(found.planned && !found.preselect);
}

#[tokio::test]
async fn quem_ainda_trabalha_nao_e_examinado_nem_descartado() {
    let w = World::new();
    let parent = w.task("completed", None, 1);
    let child = w.task("review", Some(parent), 1);
    let pick = w.pick(child).await;
    let refused = async |reason| {
        let item = w.item(child).await;
        assert_eq!((item.fate, item.reason, item.discardable), (WorktreeFate::Busy, reason, false));
        let out = w.mgr.bury_worktrees(vec![pick.clone()]).await.unwrap();
        assert!(out[0].error.as_ref().unwrap().contains("em uso"), "{out:?}");
        assert!(w.folder(child).is_dir() && w.patches() == 0);
    };
    w.change(parent, |task| task.status = TaskStatus::Waiting);
    refused(TriageReason::ParentActive).await;
    w.change(parent, |task| task.status = TaskStatus::Completed);
    let below = w.task("completed", Some(child), 1);
    w.change(below, |task| (task.root_id, task.status) = (Some(parent), TaskStatus::Blocked));
    refused(TriageReason::InUse).await;
    w.change(below, |task| task.status = TaskStatus::Completed);
    w.busy.store(true, Ordering::SeqCst);
    refused(TriageReason::InUse).await;
    w.busy.store(false, Ordering::SeqCst);
    // Outra conversa aberta na mesma pasta.
    let other = w.task("completed", None, 1);
    let folder = w.folder(child).display().to_string();
    w.change(other, |task| (task.spec.cwd, task.status) = (folder, TaskStatus::Waiting));
    refused(TriageReason::InUse).await;
}

#[tokio::test]
async fn o_entregue_encerra_sozinho_e_a_sobra_e_duvida() {
    let w = World::new();
    let id = w.task("review", None, 1);
    let head = commit(&w.folder(id), "novo.txt", "conteudo novo do arquivo\n");
    let deliver = |commits| {
        w.change(id, |task| {
            let pull = MergedPull { number: 7, url: "https://github.com/acme/app/pull/7".into() };
            let turns = task.turns;
            task.worktree.as_mut().unwrap().delivery = Some(WorktreeDelivery { pull, commits, files: 0, head: head.clone(), turns, at: Utc::now() });
        });
    };
    deliver(0);
    let item = w.item(id).await;
    assert_eq!((item.fate, item.preselect, item.discardable), (WorktreeFate::Delivered, false, false));
    assert!(w.mgr.bury_worktrees(vec![TriagePick { id, stamp: item.stamp }]).await.unwrap()[0].error.is_some());
    deliver(2);
    let item = w.item(id).await;
    assert_eq!((item.fate, item.reason, item.preselect), (WorktreeFate::Doubtful, TriageReason::LeftOutOfPull, false));
    // Um commit depois da conferência: ela não diz mais nada.
    deliver(0);
    commit(&w.folder(id), "outro.txt", "conteudo de depois\n");
    assert_eq!(w.item(id).await.reason, TriageReason::DifferentLines);
}

#[tokio::test]
async fn a_copia_vem_antes_e_uma_que_falha_nao_para_as_outras() {
    let w = World::new();
    let (good, moved, broken) = (w.task("review", None, 1), w.task("review", None, 1), w.task("review", None, 1));
    for id in [good, moved, broken] {
        commit(&w.folder(id), "novo.txt", "conteudo novo do arquivo\n");
    }
    let picks = vec![w.pick(moved).await, w.pick(broken).await, w.pick(good).await];
    std::fs::write(w.folder(moved).join("depois.txt"), "depois da triagem").unwrap();
    std::fs::create_dir(w.folder(broken).join("dentro")).unwrap();
    Repository::init(w.folder(broken).join("dentro")).unwrap();
    std::fs::write(w.folder(broken).join("dentro/x"), "x").unwrap();
    let (kept, lost) = (w.folder(moved), w.folder(good));
    let out = w.mgr.bury_worktrees(picks).await.unwrap();
    assert!(out[0].error.as_ref().unwrap().contains("mudou depois da triagem"));
    assert!(out[1].error.is_some() && out[2].error.is_none(), "{out:?}");
    assert!(kept.is_dir() && w.folder(broken).is_dir() && !lost.exists());
    let patch = std::fs::read_to_string(out[2].patch.as_ref().unwrap()).unwrap();
    assert!(patch.contains("+conteudo novo do arquivo") && patch.contains(&good.to_string()));
    assert_eq!(w.patches(), 1);
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(out[2].patch.as_ref().unwrap()).unwrap().permissions()) & 0o777, 0o600);
    let done = w.get(good);
    assert_eq!((done.status, done.worktree.unwrap().state), (TaskStatus::Completed, WorktreeState::Discarded));
}

#[tokio::test]
async fn sem_gravar_a_copia_a_tarefa_fica() {
    let w = World::new();
    let id = w.task("review", None, 1);
    commit(&w.folder(id), "novo.txt", "conteudo novo do arquivo\n");
    let pick = w.pick(id).await;
    // Um arquivo no lugar da pasta das cópias.
    std::fs::write(w.dir.path().join("discarded"), "x").unwrap();
    let out = w.mgr.bury_worktrees(vec![pick]).await.unwrap();
    assert!(out[0].error.is_some() && w.folder(id).join("novo.txt").is_file());
    assert_eq!(w.get(id).status, TaskStatus::Review);
}

#[tokio::test]
async fn a_copia_fica_se_a_gravacao_falha_depois_de_a_worktree_sair() {
    let w = World::new();
    let id = w.task("review", None, 1);
    commit(&w.folder(id), "novo.txt", "conteudo novo do arquivo\n");
    let (pick, folder) = (w.pick(id).await, w.folder(id));
    // Só a gravação do fim da worktree falha: a que vem depois da remoção.
    let db = rusqlite::Connection::open(w.dir.path().join("av.db")).unwrap();
    db.execute_batch("CREATE TRIGGER cheio BEFORE UPDATE ON tasks WHEN json_extract(NEW.data, '$.worktree.state') <> 'active'
        BEGIN SELECT RAISE(ABORT, 'disco cheio'); END;").unwrap();
    let out = w.mgr.bury_worktrees(vec![pick]).await.unwrap();
    assert!(!folder.exists());
    assert!(out[0].error.as_ref().unwrap().contains("disco cheio"), "{out:?}");
    assert_eq!(w.patches(), 1, "a cópia é o que resta do trabalho");
    let patch = std::fs::read_to_string(out[0].patch.as_ref().unwrap()).unwrap();
    assert!(patch.contains("+conteudo novo do arquivo"));

    // A tarefa não fica presa: a triagem seguinte a vê sem nada, e o descarte a tira da fila.
    let item = w.item(id).await;
    assert_eq!((item.task.status, item.fate, item.discardable), (TaskStatus::Review, WorktreeFate::Gone, true));
    db.execute_batch("DROP TRIGGER cheio").unwrap();
    let out = w.mgr.bury_worktrees(vec![TriagePick { id, stamp: item.stamp }]).await.unwrap();
    assert!(out[0].error.is_none() && out[0].patch.is_none(), "{out:?}");
    assert_eq!((w.get(id).status, w.patches()), (TaskStatus::Completed, 1));
}

#[tokio::test]
async fn sem_pasta_a_copia_sai_da_branch_e_sem_nada_nao_ha_copia() {
    let w = World::new();
    let (lost, gone) = (w.task("review", None, 1), w.task("review", None, 1));
    commit(&w.folder(lost), "novo.txt", "conteudo novo do arquivo\n");
    for id in [lost, gone] {
        std::fs::remove_dir_all(w.folder(id)).unwrap();
    }
    let repo = Repository::open(w.project()).unwrap();
    let wt = w.get(gone).worktree.unwrap();
    repo.find_worktree(&wt.name).unwrap().prune(None).unwrap();
    repo.find_branch(&wt.branch, git2::BranchType::Local).unwrap().delete().unwrap();
    let (a, b) = (w.item(lost).await, w.item(gone).await);
    assert!(a.fate == WorktreeFate::Lost && !a.preselect && a.facts.commits == 1);
    assert!(b.fate == WorktreeFate::Gone && b.preselect);
    let out = w.mgr.bury_worktrees(vec![TriagePick { id: lost, stamp: a.stamp }, TriagePick { id: gone, stamp: b.stamp }]).await.unwrap();
    assert!(out.iter().all(|o| o.error.is_none()), "{out:?}");
    assert!(std::fs::read_to_string(out[0].patch.as_ref().unwrap()).unwrap().contains("+conteudo novo do arquivo"));
    assert!(out[1].patch.is_none());
    assert!(w.mgr.worktree_triage().await.unwrap().items.is_empty());
}

#[tokio::test]
async fn a_subtarefa_vazia_sai_da_fila_um_dia_depois_de_quem_a_delegou() {
    let w = World::new();
    let parent = w.task("completed", None, 25);
    let (empty, work, loose) = (w.task("review", Some(parent), 30), w.task("review", Some(parent), 30), w.task("review", Some(parent), 30));
    let alone = w.task("review", None, 30);
    commit(&w.folder(work), "novo.txt", "conteudo novo do arquivo\n");
    std::fs::write(w.folder(loose).join(".env"), "SENHA=1").unwrap();
    // O prazo conta do fim de quem delegou, e ele precisa ter terminado.
    w.change(parent, |task| task.finished_at = Some(Utc::now() - chrono::Duration::hours(23)));
    assert_eq!(w.mgr.release_unchanged().unwrap(), 0);
    w.change(parent, |task| (task.finished_at, task.status) = (Some(Utc::now() - chrono::Duration::hours(25)), TaskStatus::Waiting));
    assert_eq!(w.mgr.release_unchanged().unwrap(), 0);
    w.change(parent, |task| task.status = TaskStatus::Completed);
    // Um item de workflow fecha do jeito dele.
    w.change(empty, |task| drop(task.meta.insert("workflow-run.id".into(), "x".into())));
    assert_eq!(w.mgr.release_unchanged().unwrap(), 0);
    w.change(empty, |task| task.meta.clear());
    assert_eq!(w.mgr.release_unchanged().unwrap(), 1);
    let done = w.get(empty);
    assert!(done.status == TaskStatus::Completed && done.has_open_worktree() && w.folder(empty).is_dir(), "a conversa pode continuar");
    for id in [work, loose, alone] {
        assert_eq!(w.get(id).status, TaskStatus::Review);
    }
    assert_eq!(w.mgr.release_unchanged().unwrap(), 0, "uma vez só");
    // Alguém mexeu na pasta por fora: ela volta à fila.
    std::fs::write(w.folder(empty).join("x.txt"), "x").unwrap();
    w.mgr.release_unchanged().unwrap();
    assert_eq!(w.get(empty).status, TaskStatus::Review);
}

#[tokio::test]
async fn a_conversa_continua_com_a_subtarefa_que_saiu_da_fila() {
    let dir = tempfile::tempdir().unwrap();
    let cli = av_fake_cli::sh(&dir.path().join("claude"), r#"cat >/dev/null
echo mudou > novo.txt
echo '{"type":"system","subtype":"init","session_id":"s1"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"pronto","session_id":"s1","total_cost_usd":0}'
"#);
    let w = World::with(HashMap::from([(AgentKind::ClaudeCode, cli)]));
    let parent = w.task("completed", None, 25);
    let child = w.task("review", Some(parent), 30);
    w.change(child, |task| task.session_id = Some("s1".into()));
    assert_eq!(w.mgr.release_unchanged().unwrap(), 1);
    w.mgr.send_message(child, "mude algo".into()).unwrap();
    for _ in 0..200 {
        if w.get(child).status.is_settled() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let task = w.get(child);
    assert!(task.status == TaskStatus::Review && !task.worktree.unwrap().unchanged, "voltou a trabalhar, volta à fila");
    assert!(w.folder(child).join("novo.txt").is_file());
}

#[tokio::test]
async fn o_laudo_so_le_e_so_informa() {
    let dir = tempfile::tempdir().unwrap();
    let cli = av_fake_cli::sh(&dir.path().join("claude"), r#"cat >/dev/null
echo '{"type":"system","subtype":"init","session_id":"s1"}'
# O `echo` do dash trocaria o \n por uma quebra de linha.
printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"result":"**Laudo: superada**\nProva: commit abc","session_id":"s1","total_cost_usd":0}'
"#);
    let w = World::with(HashMap::from([(AgentKind::ClaudeCode, cli)]));
    let (work, empty) = (w.task("review", None, 1), w.task("review", None, 1));
    commit(&w.folder(work), "novo.txt", "conteudo novo do arquivo\n");
    assert!(w.mgr.request_opinions(vec![work], ModelLevel::Strong).await.is_err());
    assert!(w.mgr.request_opinions(vec![work, empty], ModelLevel::Light).await.is_err(), "sem mudanças não há laudo, e nada é aberto");
    assert!(w.item(work).await.opinion.is_none());
    let opened = w.mgr.request_opinions(vec![work], ModelLevel::Light).await.unwrap();
    let asked = &opened[0].spec;
    assert_eq!((asked.autonomy, asked.isolated, asked.model.as_deref()), (Autonomy::ReadOnly, false, Some("haiku")));
    assert!(crate::paths::same(&asked.cwd, &w.project().display().to_string()), "roda no projeto, não na worktree examinada");
    assert!(asked.prompt.contains("+conteudo novo do arquivo"));
    for _ in 0..200 {
        if w.get(opened[0].id).status.is_settled() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let item = w.item(work).await;
    let opinion = item.opinion.unwrap();
    assert_eq!((opinion.verdict, opinion.stale), (Some(TriageVerdict::Superseded), false), "{opinion:?}");
    assert_eq!(item.fate, WorktreeFate::Doubtful, "o laudo não muda a triagem");
    assert!(w.folder(work).is_dir());
    commit(&w.folder(work), "mais.txt", "mais\n");
    assert!(w.item(work).await.opinion.unwrap().stale);
}

#[test]
fn le_o_veredito_so_da_linha_do_laudo() {
    assert_eq!(verdict_in("Laudo: já entrou\nProva: x"), Some(TriageVerdict::Merged));
    assert_eq!(verdict_in("Vi o código.\n\n**Laudo:** Ainda vale."), Some(TriageVerdict::Stands));
    assert_eq!(verdict_in("## Laudo: não sei"), Some(TriageVerdict::Unknown));
    assert_eq!(verdict_in("Acho que já entrou"), None);
    assert_eq!(verdict_in("Laudo: talvez superada"), None);
}
