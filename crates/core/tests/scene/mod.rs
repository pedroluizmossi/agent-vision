//! Cena comum aos testes de subtarefas, com uma CLI falsa.
//!
//! Cada turno se chama pela primeira palavra do pedido e espera o arquivo `go-<nome>` na pasta de controle; o
//! turno aberto por uma entrega se chama `aviso`. `mudo-<nome>` segura a CLI antes do primeiro evento e
//! `falha-<nome>` a faz sair com erro. `prompts` guarda os pedidos inteiros.
#![allow(dead_code)]

use std::collections::HashMap;
use std::time::Duration;

use av_core::manager::{Limits, Manager};
use av_core::{AgentKind, Delegation, DeliveryState, EventKind, Store, Task, TaskSpec, TaskStatus};
use uuid::Uuid;

/// O subshell que espera um sinal pode sobreviver à CLI. Quando o teste remove
/// a pasta, a espera precisa terminar sem executar a ação que viria depois dela.
pub fn controlled(dir: &std::path::Path, body: &str) -> String {
    let ctl = av_fake_cli::sh_path(dir);
    format!(
        r#"ctl="{ctl}"
pause() {{ [ -d "$ctl" ] || exit 0; sleep "$1"; }}
{body}"#
    )
}

pub struct Scene {
    pub dir: tempfile::TempDir,
    pub mgr: Manager,
}

impl Scene {
    pub fn new() -> Self {
        Self::with(Limits::default())
    }

    pub fn with(limits: Limits) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("cwd")).unwrap();
        let scene = Self { mgr: Self::open(&dir, limits), dir };
        scene.go("aviso");
        scene
    }

    pub fn open(dir: &tempfile::TempDir, limits: Limits) -> Manager {
        let bins = HashMap::from([(AgentKind::ClaudeCode, Self::write_cli(dir))]);
        Manager::with_limits(Store::open(&dir.path().join("av.db")).unwrap(), bins, limits).unwrap()
    }

    /// [`Scene::open`] depois de um `shutdown` e do `drop` do `Manager`: o `Runner` e as tarefas de fundo ainda
    /// seguram a trava do banco por um instante (no Windows, mais demorado), então espera até 5 s por ela.
    pub async fn reopen(dir: &tempfile::TempDir, limits: Limits) -> Manager {
        let db = dir.path().join("av.db");
        tokio::time::timeout(Duration::from_secs(5), async {
            while Store::open(&db).is_err() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("o banco não foi solto");
        Self::open(dir, limits)
    }

    /// O caminho da CLI falsa (o `.exe` no Windows): renomeá-lo a faz faltar.
    pub fn cli(&self) -> std::path::PathBuf {
        av_fake_cli::program(&self.dir.path().join("cli"))
    }

    pub fn write_cli(dir: &tempfile::TempDir) -> std::path::PathBuf {
        let body = r#"prompt=$(cat)
printf '%s\n====\n' "$prompt" >> "$ctl/prompts"
case "$prompt" in "["*) name=aviso ;; *) name=${prompt%%[[:space:]]*} ;; esac
while [ -f "$ctl/mudo-$name" ]; do pause 0.01; done
echo '{"type":"system","subtype":"init","session_id":"sessao-'$$'","model":"fake"}'
while [ ! -f "$ctl/go-$name" ]; do pause 0.01; done
[ -f "$ctl/falha-$name" ] && exit 3
result="feito: $name"
[ -f "$ctl/pergunta-$name" ] && result="Pergunta: qual porta usar em $name?"
echo '{"type":"result","subtype":"success","is_error":false,"result":"'"$result"'","total_cost_usd":1.0}'"#;
        av_fake_cli::sh(&dir.path().join("cli"), &controlled(dir.path(), body))
    }

    pub fn mark(&self, name: &str) {
        std::fs::write(self.dir.path().join(name), "").unwrap();
    }

    pub fn unmark(&self, name: &str) {
        std::fs::remove_file(self.dir.path().join(name)).unwrap();
    }

    pub fn go(&self, name: &str) {
        self.mark(&format!("go-{name}"));
    }

    pub fn prompts(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("prompts")).unwrap_or_default()
    }

    pub fn spec(&self, prompt: &str) -> TaskSpec {
        serde_json::from_value(serde_json::json!({
            "agent": "claude_code", "prompt": prompt, "cwd": self.dir.path().join("cwd"), "autonomy": "full",
        }))
        .unwrap()
    }

    pub async fn submit(&self, prompt: &str) -> Task {
        self.submit_spec(self.spec(prompt)).await
    }

    pub async fn submit_spec(&self, spec: TaskSpec) -> Task {
        let task = self.mgr.submit(spec).unwrap();
        self.until(task.id, |t| t.status == TaskStatus::Running).await
    }

    pub fn delegate(&self, parent: Uuid, prompt: &str) -> Uuid {
        self.mgr.delegate(parent, delegation(prompt)).unwrap().id
    }

    pub async fn until(&self, id: Uuid, ok: impl Fn(&Task) -> bool) -> Task {
        until(&self.mgr, id, ok).await
    }

    /// Espera a tarefa ficar neste estado, depois deste tanto de turnos.
    pub async fn at(&self, id: Uuid, turns: u32, status: TaskStatus) -> Task {
        self.until(id, |t| t.turns == turns && t.status == status).await
    }

    /// Espera a CLI da tarefa escrever. `Running` não basta para tirar o executável do lugar: o `sh` reabre o
    /// script pelo caminho depois do `exec`.
    pub async fn opened(&self, id: Uuid) {
        self.until(id, |t| t.session_id.is_some()).await;
    }

    pub fn states(&self, parent: Uuid) -> Vec<(Uuid, DeliveryState)> {
        self.mgr.deliveries(parent).unwrap().iter().map(|d| (d.child, d.state)).collect()
    }

    /// As filhas de cada turno de entrega do log, em ordem.
    pub fn delivered(&self, parent: Uuid) -> Vec<Vec<Uuid>> {
        delivered(&self.mgr, parent)
    }

    pub async fn quiet(&self) {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }

    pub fn git(&self) {
        let repo = git2::Repository::init(self.dir.path().join("cwd")).unwrap();
        let sig = git2::Signature::now("t", "t@t").unwrap();
        let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "início", &tree, &[]).unwrap();
    }
}

pub fn delegation(prompt: &str) -> Delegation {
    Delegation {
        preset: None,
        agent: Some(AgentKind::ClaudeCode),
        prompt: prompt.into(),
        role: None,
        model: None,
        effort: None,
        autonomy: None,
        isolated: Some(false),
        work_item: None,
        review: None,
    }
}

pub async fn until(mgr: &Manager, id: Uuid, ok: impl Fn(&Task) -> bool) -> Task {
    let done = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let task = mgr.get_task(id).unwrap();
            if ok(&task) {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    done.unwrap_or_else(|_| {
        let task = mgr.get_task(id).unwrap();
        panic!("não chegou: {:?} turno {} {:?} {:?}", task.status, task.turns, task.summary, mgr.deliveries(id))
    })
}

pub fn delivered(mgr: &Manager, parent: Uuid) -> Vec<Vec<Uuid>> {
    mgr.events(parent, None)
        .unwrap()
        .into_iter()
        .filter_map(|e| match e.kind {
            EventKind::Delivery { items, .. } => Some(items.iter().map(|i| i.child).collect()),
            _ => None,
        })
        .collect()
}

