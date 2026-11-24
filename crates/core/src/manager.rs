//! Ciclo de vida das tarefas: delega para a CLI, acompanha a saída,
//! persiste eventos e publica tudo no barramento.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

use crate::cache::TtlCache;
use crate::adapters::{self, ParseState, Turn};
use crate::git::{self, GitError, TaskReview};
use crate::model::{
    AgentInfo, AgentKind, BusMessage, EventKind, Project, Task, TaskCounts, TaskEvent, TaskSpec,
    TaskStatus, TaskWorktree, WorktreeState,
};
use crate::store::Store;

#[derive(Debug, thiserror::Error)]
pub enum ManagerError {
    #[error("tarefa não encontrada: {0}")]
    NotFound(Uuid),
    #[error("{0}")]
    Invalid(String),
    #[error("a tarefa {0} não está em execução")]
    NotRunning(Uuid),
    #[error("a tarefa {0} ainda está em execução")]
    Busy(Uuid),
    #[error("projeto não encontrado: {0}")]
    ProjectNotFound(Uuid),
    #[error("{0}")]
    Conflict(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<GitError> for ManagerError {
    fn from(e: GitError) -> Self {
        match e {
            GitError::Invalid(m) => ManagerError::Invalid(m),
            GitError::Conflict(m) => ManagerError::Conflict(m),
            GitError::Other(e) => ManagerError::Internal(e),
        }
    }
}

pub type Result<T> = std::result::Result<T, ManagerError>;

#[derive(Clone)]
pub struct Manager {
    inner: Arc<Inner>,
}

struct Inner {
    store: Store,
    bus: broadcast::Sender<BusMessage>,
    running: Mutex<HashMap<Uuid, oneshot::Sender<()>>>,
    /// Caminhos explícitos das CLIs (env `AV_CLAUDE_BIN` / `AV_CODEX_BIN` ou testes).
    binaries: HashMap<AgentKind, PathBuf>,
    /// Onde ficam as worktrees das tarefas.
    worktrees: PathBuf,
    /// Listar modelos abre a CLI (o Claude Code sobe inteiro); o catálogo muda pouco.
    models: TtlCache<AgentKind, Vec<crate::ModelInfo>>,
    /// Status de repositórios grandes demora; várias janelas pedem o mesmo projeto.
    git: TtlCache<Uuid, Option<crate::GitInfo>>,
}

const MODELS_TTL: Duration = Duration::from_secs(10 * 60);
const GIT_TTL: Duration = Duration::from_secs(5);

impl Manager {
    pub fn new(store: Store) -> anyhow::Result<Self> {
        Self::with_binaries(store, env_binaries())
    }

    /// As worktrees ficam em `AV_WORKTREES` ou numa pasta temporária; `open` usa a pasta do banco.
    pub fn with_binaries(
        store: Store,
        binaries: HashMap<AgentKind, PathBuf>,
    ) -> anyhow::Result<Self> {
        let worktrees = std::env::var_os("AV_WORKTREES")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("agent-vision-worktrees"));
        Self::build(store, binaries, worktrees)
    }

    fn build(
        store: Store,
        binaries: HashMap<AgentKind, PathBuf>,
        worktrees: PathBuf,
    ) -> anyhow::Result<Self> {
        // Processos de uma execução anterior do daemon morreram com ele.
        for mut task in store.tasks_with_status(TaskStatus::Running)?
            .into_iter()
            .chain(store.tasks_with_status(TaskStatus::Queued)?)
        {
            task.status = TaskStatus::Failed;
            task.finished_at = Some(Utc::now());
            task.summary = Some("interrompida: o daemon foi reiniciado".into());
            store.save_task(&task)?;
        }
        let (bus, _) = broadcast::channel(4096);
        Ok(Self {
            inner: Arc::new(Inner {
                store,
                bus,
                running: Mutex::new(HashMap::new()),
                binaries,
                worktrees,
                models: TtlCache::new(MODELS_TTL),
                git: TtlCache::new(GIT_TTL),
            }),
        })
    }

    pub fn open(db_path: &Path) -> anyhow::Result<Self> {
        let worktrees = std::env::var_os("AV_WORKTREES").map(PathBuf::from).unwrap_or_else(|| {
            db_path.parent().unwrap_or(Path::new(".")).join("worktrees")
        });
        Self::build(Store::open(db_path)?, env_binaries(), worktrees)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<BusMessage> {
        self.inner.bus.subscribe()
    }

    pub fn agents(&self) -> Vec<AgentInfo> {
        AgentKind::ALL
            .iter()
            .map(|&kind| {
                let path = self.resolve_binary(kind);
                AgentInfo {
                    kind,
                    label: kind.label().into(),
                    binary: kind.binary().into(),
                    available: path.is_some(),
                    path: path.map(|p| p.display().to_string()),
                }
            })
            .collect()
    }

    /// Catálogo de modelos da CLI, guardado por alguns minutos. `refresh` força uma nova consulta.
    pub async fn models(&self, kind: AgentKind, refresh: bool) -> Result<Vec<crate::ModelInfo>> {
        let program = self.program_for(kind)?;
        self.inner
            .models
            .get(kind, refresh, || async {
                crate::catalog::models(kind, &program).await.map_err(ManagerError::Internal)
            })
            .await
    }

    /// Catálogo já consultado, sem abrir a CLI; vazio se ninguém pediu ainda.
    pub fn cached_models(&self, kind: AgentKind) -> Vec<crate::ModelInfo> {
        self.inner.models.peek(&kind).unwrap_or_default()
    }

    /// Mais recentes primeiro. `before` é o id da última tarefa da página anterior.
    pub fn list_tasks(&self, limit: usize, before: Option<Uuid>) -> Result<Vec<Task>> {
        let cursor = before.map(|id| self.get_task(id)).transpose()?;
        Ok(self.inner.store.list_tasks(limit, cursor.as_ref())?)
    }

    pub fn task_counts(&self) -> Result<TaskCounts> {
        Ok(self.inner.store.task_counts()?)
    }

    /// Apaga uma tarefa parada e todo o seu histórico.
    pub fn delete_task(&self, id: Uuid) -> Result<()> {
        let task = self.get_task(id)?;
        if !task.status.is_terminal() || self.inner.running.lock().unwrap().contains_key(&id) {
            return Err(ManagerError::Busy(id));
        }
        // O que não foi mesclado vai embora junto com a tarefa.
        if let Some(wt) = task.worktree.as_ref().filter(|w| w.state == WorktreeState::Active) {
            git::remove_worktree(wt)?;
        }
        if !self.inner.store.delete_task(id)? {
            return Err(ManagerError::NotFound(id));
        }
        self.publish(BusMessage::TaskDeleted(id));
        Ok(())
    }

    /// O que a tarefa mudou na worktree dela.
    pub async fn task_review(&self, id: Uuid) -> Result<TaskReview> {
        let wt = self.worktree_of(&self.get_task(id)?)?;
        blocking(move || git::review(&wt)).await
    }

    /// Leva o trabalho da tarefa para a branch atual do projeto e remove a worktree.
    pub async fn merge_worktree(&self, id: Uuid) -> Result<Task> {
        let (mut task, mut wt) = self.idle_worktree(id)?;
        let summary = task.spec.prompt.lines().next().unwrap_or_default().trim().to_owned();
        let summary: String = summary.chars().take(72).collect();
        wt = blocking(move || {
            let commit = git::merge(&wt, &summary)?;
            wt.commit = Some(commit.to_string());
            wt.state = WorktreeState::Merged;
            git::remove_worktree(&wt)?;
            Ok(wt)
        })
        .await?;
        task.worktree = Some(wt);
        self.save_and_publish(task)
    }

    /// Joga fora a worktree e a branch da tarefa.
    pub async fn discard_worktree(&self, id: Uuid) -> Result<Task> {
        let (mut task, mut wt) = self.idle_worktree(id)?;
        wt = blocking(move || {
            git::remove_worktree(&wt)?;
            wt.state = WorktreeState::Discarded;
            Ok(wt)
        })
        .await?;
        task.worktree = Some(wt);
        self.save_and_publish(task)
    }

    fn worktree_of(&self, task: &Task) -> Result<TaskWorktree> {
        task.worktree
            .clone()
            .ok_or_else(|| ManagerError::Invalid("a tarefa não rodou numa worktree".into()))
    }

    /// Tarefa parada com a worktree ainda de pé.
    fn idle_worktree(&self, id: Uuid) -> Result<(Task, TaskWorktree)> {
        let task = self.get_task(id)?;
        if !task.status.is_terminal() || self.inner.running.lock().unwrap().contains_key(&id) {
            return Err(ManagerError::Busy(id));
        }
        let wt = self.worktree_of(&task)?;
        if wt.state != WorktreeState::Active {
            return Err(ManagerError::Invalid("a worktree desta tarefa já foi encerrada".into()));
        }
        Ok((task, wt))
    }

    fn save_and_publish(&self, task: Task) -> Result<Task> {
        self.inner.store.save_task(&task)?;
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        Ok(self.inner.store.list_projects()?)
    }

    /// Cadastra um diretório existente. O nome padrão é o da pasta.
    pub fn add_project(&self, path: &str, name: Option<String>) -> Result<Project> {
        let dir = expand_home(path);
        if path.trim().is_empty() || !dir.is_dir() {
            return Err(ManagerError::Invalid(format!("diretório não existe: {}", dir.display())));
        }
        let dir = dir.canonicalize().map_err(anyhow::Error::from)?;
        let name = name
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| dir.display().to_string());
        let project = Project {
            id: Uuid::new_v4(),
            name,
            path: dir.display().to_string(),
            created_at: Utc::now(),
        };
        if !self.inner.store.insert_project(&project)? {
            return Err(ManagerError::Conflict(format!(
                "o projeto {} já foi adicionado",
                project.path
            )));
        }
        self.publish(BusMessage::ProjectsChanged);
        Ok(project)
    }

    /// Só tira o diretório da lista; as tarefas dele continuam guardadas.
    pub fn remove_project(&self, id: Uuid) -> Result<()> {
        if !self.inner.store.delete_project(id)? {
            return Err(ManagerError::ProjectNotFound(id));
        }
        self.publish(BusMessage::ProjectsChanged);
        Ok(())
    }

    /// Estado do git do projeto; `None` se a pasta não estiver num repositório.
    pub async fn project_git(&self, id: Uuid) -> Result<Option<crate::GitInfo>> {
        let project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(ManagerError::ProjectNotFound(id))?;
        let path = PathBuf::from(project.path);
        self.inner
            .git
            .get(id, false, || async move {
                tokio::task::spawn_blocking(move || crate::git::inspect(&path))
                    .await
                    .map_err(anyhow::Error::from)?
                    .map_err(ManagerError::Internal)
            })
            .await
    }

    pub fn get_task(&self, id: Uuid) -> Result<Task> {
        self.inner
            .store
            .get_task(id)?
            .ok_or(ManagerError::NotFound(id))
    }

    pub fn events(&self, id: Uuid, after: Option<u64>) -> Result<Vec<TaskEvent>> {
        self.get_task(id)?;
        Ok(self.inner.store.events(id, after)?)
    }

    /// Delega uma nova tarefa e começa a executá-la imediatamente.
    pub fn submit(&self, spec: TaskSpec) -> Result<Task> {
        self.submit_inner(spec, None)
    }

    /// Reenvia uma tarefa com a mesma especificação, como uma nova tarefa.
    pub fn retry(&self, id: Uuid) -> Result<Task> {
        let original = self.get_task(id)?;
        self.submit_inner(original.spec, Some(id))
    }

    /// Continua a conversa de uma tarefa parada, retomando a sessão da CLI.
    pub fn send_message(&self, id: Uuid, text: String) -> Result<Task> {
        if text.trim().is_empty() {
            return Err(ManagerError::Invalid("a mensagem não pode ser vazia".into()));
        }
        let mut task = self.get_task(id)?;
        if !task.status.is_terminal() || self.inner.running.lock().unwrap().contains_key(&id) {
            return Err(ManagerError::Busy(id));
        }
        if task.worktree.as_ref().is_some_and(|w| w.state != WorktreeState::Active) {
            return Err(ManagerError::Invalid(
                "a worktree desta tarefa já foi encerrada; reenvie como uma tarefa nova".into(),
            ));
        }
        let session = task.session_id.clone().ok_or_else(|| {
            ManagerError::Invalid("a tarefa não registrou sessão; não há como continuar".into())
        })?;
        let program = self.program_for(task.spec.agent)?;

        task.status = TaskStatus::Queued;
        task.finished_at = None;
        task.exit_code = None;
        task.summary = None;
        task.turns += 1;
        let seq = self.inner.store.last_seq(id)?;
        let turn = Turn {
            prompt: text,
            resume: Some(session),
        };
        Ok(self.start(task, program, turn, seq)?)
    }

    pub fn cancel(&self, id: Uuid) -> Result<()> {
        self.get_task(id)?;
        let tx = self
            .inner
            .running
            .lock()
            .unwrap()
            .remove(&id)
            .ok_or(ManagerError::NotRunning(id))?;
        let _ = tx.send(());
        Ok(())
    }

    fn submit_inner(&self, mut spec: TaskSpec, retry_of: Option<Uuid>) -> Result<Task> {
        if spec.prompt.trim().is_empty() {
            return Err(ManagerError::Invalid("o prompt não pode ser vazio".into()));
        }
        let cwd = expand_home(&spec.cwd);
        if !cwd.is_dir() {
            return Err(ManagerError::Invalid(format!(
                "diretório de trabalho não existe: {}",
                cwd.display()
            )));
        }
        spec.cwd = cwd
            .canonicalize()
            .map_err(anyhow::Error::from)?
            .display()
            .to_string();
        let program = self.program_for(spec.agent)?;
        let turn = Turn::first(&spec);

        let id = Uuid::new_v4();
        let worktree = if spec.isolated {
            let short = &id.simple().to_string()[..8];
            let dest = self.inner.worktrees.join(format!("av-{short}"));
            let wt = git::create_worktree(Path::new(&spec.cwd), &dest, short)?;
            // A subpasta do projeto pode não ter nada rastreado e não existir na worktree.
            std::fs::create_dir_all(&wt.dir).map_err(anyhow::Error::from)?;
            Some(wt)
        } else {
            None
        };

        let task = Task {
            id,
            spec,
            status: TaskStatus::Queued,
            created_at: Utc::now(),
            started_at: None,
            finished_at: None,
            exit_code: None,
            session_id: None,
            cost_usd: None,
            summary: None,
            retry_of,
            turns: 1,
            worktree,
        };
        Ok(self.start(task, program, turn, 0)?)
    }

    fn start(&self, task: Task, program: PathBuf, turn: Turn, seq: u64) -> anyhow::Result<Task> {
        self.inner.store.save_task(&task)?;
        self.publish(BusMessage::TaskUpdated(task.clone()));

        let (cancel_tx, cancel_rx) = oneshot::channel();
        self.inner
            .running
            .lock()
            .unwrap()
            .insert(task.id, cancel_tx);

        let runner = Runner {
            mgr: self.clone(),
            task: task.clone(),
            seq,
            turn,
        };
        tokio::spawn(runner.run(program, cancel_rx));
        Ok(task)
    }

    fn program_for(&self, kind: AgentKind) -> Result<PathBuf> {
        self.resolve_binary(kind).ok_or_else(|| {
            ManagerError::Invalid(format!(
                "`{}` não foi encontrado no PATH do daemon (ou defina {})",
                kind.binary(),
                binary_env_var(kind)
            ))
        })
    }

    fn resolve_binary(&self, kind: AgentKind) -> Option<PathBuf> {
        match self.inner.binaries.get(&kind) {
            Some(p) => which::which(p).ok(),
            None => which::which(kind.binary()).ok(),
        }
    }

    fn publish(&self, msg: BusMessage) {
        // Sem assinantes não é erro.
        let _ = self.inner.bus.send(msg);
    }
}

/// Executa um turno de uma tarefa, do início ao fim.
struct Runner {
    mgr: Manager,
    task: Task,
    seq: u64,
    turn: Turn,
}

impl Runner {
    async fn run(mut self, program: PathBuf, mut cancel: oneshot::Receiver<()>) {
        let id = self.task.id;
        let outcome = self.execute(program, &mut cancel).await;
        self.mgr.inner.running.lock().unwrap().remove(&id);

        let (status, exit_code, failure) = match outcome {
            Ok(o) => o,
            Err(e) => (TaskStatus::Failed, None, Some(format!("{e:#}"))),
        };
        if let Some(message) = failure {
            self.emit(EventKind::Error {
                message: message.clone(),
            });
            if self.task.summary.is_none() {
                self.task.summary = Some(message);
            }
        }
        self.task.exit_code = exit_code;
        self.task.finished_at = Some(Utc::now());
        // O agent provavelmente mexeu nos arquivos: o próximo pedido relê o git.
        self.mgr.inner.git.clear();
        self.set_status(status);
    }

    /// Retorna (status final, exit code, mensagem de falha).
    async fn execute(
        &mut self,
        program: PathBuf,
        cancel: &mut oneshot::Receiver<()>,
    ) -> anyhow::Result<(TaskStatus, Option<i32>, Option<String>)> {
        // Os adapters leem o diretório de `spec.cwd`; numa worktree ele é outro.
        let mut spec = self.task.spec.clone();
        spec.cwd = self.task.run_dir().to_owned();
        let inv = adapters::build_invocation(&spec, program, &self.turn);
        let mut cmd = Command::new(&inv.program);
        cmd.args(&inv.args)
            .current_dir(&spec.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            // Evita que a CLI filha ache que está aninhada numa sessão do Claude Code.
            .env_remove("CLAUDECODE")
            .env_remove("CLAUDE_CODE_ENTRYPOINT");
        #[cfg(unix)]
        cmd.process_group(0);

        self.emit(EventKind::UserMessage {
            text: self.turn.prompt.clone(),
        });
        let mut child = cmd.spawn()?;
        self.task.started_at = Some(Utc::now());
        self.set_status(TaskStatus::Running);

        let mut stdin = child.stdin.take().expect("stdin piped");
        let prompt = inv.stdin;
        tokio::spawn(async move {
            let _ = stdin.write_all(prompt.as_bytes()).await;
            let _ = stdin.shutdown().await;
        });

        let mut stdout = BufReader::new(child.stdout.take().expect("stdout piped")).lines();
        let mut stderr = BufReader::new(child.stderr.take().expect("stderr piped")).lines();
        let agent = self.task.spec.agent;
        let mut state = ParseState::default();
        let (mut out_open, mut err_open) = (true, true);
        let mut result_error: Option<bool> = None;

        while out_open || err_open {
            tokio::select! {
                _ = &mut *cancel => {
                    terminate(&mut child).await;
                    return Ok((TaskStatus::Cancelled, None, None));
                }
                line = stdout.next_line(), if out_open => match line? {
                    Some(line) => {
                        for ev in adapters::parse_line(agent, &line, &mut state) {
                            if let EventKind::Result { is_error, .. } = &ev {
                                result_error = Some(*is_error);
                            }
                            self.emit(ev);
                        }
                    }
                    None => out_open = false,
                },
                line = stderr.next_line(), if err_open => match line? {
                    Some(line) if !line.trim().is_empty() => self.emit(EventKind::Stderr { line }),
                    Some(_) => {}
                    None => err_open = false,
                },
            }
        }

        let status = tokio::select! {
            _ = &mut *cancel => {
                terminate(&mut child).await;
                return Ok((TaskStatus::Cancelled, None, None));
            }
            s = child.wait() => s?,
        };
        let code = status.code();
        Ok(match (status.success(), result_error) {
            (true, Some(true)) => (TaskStatus::Failed, code, None),
            (true, _) => (TaskStatus::Completed, code, None),
            (false, _) => (
                TaskStatus::Failed,
                code,
                Some(format!("processo terminou com {status}")),
            ),
        })
    }

    fn emit(&mut self, kind: EventKind) {
        let mut changed = false;
        match &kind {
            EventKind::SessionStarted { session_id, .. } => {
                self.task.session_id = Some(session_id.clone());
                changed = true;
            }
            EventKind::Result { text, cost_usd, .. } => {
                if let Some(t) = text {
                    self.task.summary = Some(t.clone());
                }
                // Cada turno é um processo novo e reporta o próprio custo.
                if let Some(c) = cost_usd {
                    self.task.cost_usd = Some(self.task.cost_usd.unwrap_or(0.0) + c);
                }
                changed = true;
            }
            _ => {}
        }

        self.seq += 1;
        let event = TaskEvent {
            task_id: self.task.id,
            seq: self.seq,
            ts: Utc::now(),
            kind,
        };
        if let Err(e) = self.mgr.inner.store.append_event(&event) {
            tracing::error!(task = %self.task.id, "falha ao gravar evento: {e:#}");
        }
        self.mgr.publish(BusMessage::TaskEvent(event));
        if changed {
            self.save();
        }
    }

    fn set_status(&mut self, status: TaskStatus) {
        self.task.status = status;
        self.emit(EventKind::Status { status });
        self.save();
    }

    fn save(&self) {
        if let Err(e) = self.mgr.inner.store.save_task(&self.task) {
            tracing::error!(task = %self.task.id, "falha ao gravar tarefa: {e:#}");
        }
        self.mgr.publish(BusMessage::TaskUpdated(self.task.clone()));
    }
}

/// SIGTERM no grupo de processos (a CLI costuma ter filhos), SIGKILL após 5s.
async fn terminate(child: &mut Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // SAFETY: kill(2) com pid negativo sinaliza o grupo criado via process_group(0).
        unsafe {
            libc::kill(-(pid as i32), libc::SIGTERM);
        }
        if tokio::time::timeout(Duration::from_secs(5), child.wait())
            .await
            .is_ok()
        {
            return;
        }
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    let _ = child.kill().await;
}

/// libgit2 é síncrona; não pode segurar uma thread do runtime.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> std::result::Result<T, GitError> + Send + 'static,
) -> Result<T> {
    Ok(tokio::task::spawn_blocking(f).await.map_err(anyhow::Error::from)??)
}

fn env_binaries() -> HashMap<AgentKind, PathBuf> {
    AgentKind::ALL
        .iter()
        .filter_map(|&k| std::env::var_os(binary_env_var(k)).map(|p| (k, PathBuf::from(p))))
        .collect()
}

fn binary_env_var(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::ClaudeCode => "AV_CLAUDE_BIN",
        AgentKind::Codex => "AV_CODEX_BIN",
        AgentKind::Omp => "AV_OMP_BIN",
    }
}

fn expand_home(path: &str) -> PathBuf {
    let path = path.trim();
    if let Some(rest) = path.strip_prefix("~")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest.trim_start_matches('/'));
    }
    PathBuf::from(path)
}
