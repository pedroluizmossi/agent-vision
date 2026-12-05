//! Terminais interativos num PTY: a TUI de um agent (`claude --resume`, `codex resume`) ou um
//! shell solto (`agent` vazio) aberto pelo painel inferior do app.
//!
//! O daemon é dono do processo. Clientes se conectam por WebSocket, recebem o scrollback
//! e depois a saída ao vivo; desconectar não encerra o terminal.
//!
//! [`Pty`] (processo, leitor, scrollback e `attach`) é a parte comum com os serviços
//! (`crate::service`); o resto do arquivo é só do terminal interativo.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use av_core::AgentKind;
use axum::body::Bytes;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use uuid::Uuid;

/// Ao passar de `SCROLLBACK_MAX`, descarta o começo até sobrar `SCROLLBACK_KEEP`.
const SCROLLBACK_MAX: usize = 2 << 20;
const SCROLLBACK_KEEP: usize = 3 << 19;

#[derive(Debug, Deserialize)]
pub struct TerminalSpec {
    /// `None`: shell do usuário ([`shell_program`]).
    #[serde(default)]
    pub agent: Option<AgentKind>,
    pub cwd: String,
    /// Sessão a retomar; sem ela, abre uma conversa nova.
    pub session_id: Option<String>,
    pub cols: u16,
    pub rows: u16,
    /// Pasta de configuração da conta do Claude Code dona da sessão (`CLAUDE_CONFIG_DIR`). O daemon
    /// preenche pela sessão; nunca vem do cliente.
    #[serde(skip)]
    pub config_dir: Option<PathBuf>,
    /// Tarefa aberta no terminal: o daemon tira dela o agent, a pasta e a sessão, e abre um turno com o
    /// MCP da tarefa (ADR 0019).
    #[serde(default)]
    pub task_id: Option<Uuid>,
    /// Argumentos que vão antes dos que retomam a sessão (o MCP da tarefa). Só o daemon preenche.
    #[serde(skip)]
    pub extra_args: Vec<String>,
    /// Variáveis a mais para o processo (o token da tarefa). Só o daemon preenche.
    #[serde(skip)]
    pub extra_env: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TerminalInfo {
    pub id: Uuid,
    pub agent: Option<AgentKind>,
    pub cwd: String,
    pub session_id: Option<String>,
    pub exit_code: Option<i32>,
    /// Tarefa com o turno aberto neste terminal.
    pub task_id: Option<Uuid>,
}

#[derive(Debug, Clone)]
pub enum Chunk {
    Data(Bytes),
    Exit(i32),
}

struct Output {
    scrollback: Vec<u8>,
    exit_code: Option<i32>,
    tx: broadcast::Sender<Chunk>,
}

/// Quem olha a saída de um [`Pty`] enquanto ela chega (ver [`Pty::spawn_observed`]).
pub type Observer = Box<dyn FnMut(&[u8]) + Send>;

/// Processo num PTY com o leitor e o scrollback: a peça comum dos terminais e dos serviços
/// (`crate::service`). Cada `Pty` é uma execução; o scrollback nasce vazio e acaba com ela.
pub struct Pty {
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Mutex<Box<dyn Write + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    output: Mutex<Output>,
    /// O `portable-pty` chama `setsid` no filho: o PID é também o do grupo de processos e da sessão.
    pid: Option<u32>,
}

/// O que um cliente recebe ao se conectar: tudo que já saiu e, se ainda roda, a saída nova.
pub enum Attach {
    Running(Vec<u8>, broadcast::Receiver<Chunk>),
    Exited(Vec<u8>, i32),
}

impl Pty {
    /// Abre o PTY e roda `cmd`. `on_exit` roda (numa thread própria) depois de a saída final entrar no
    /// scrollback e de os clientes receberem [`Chunk::Exit`]. `label` só nomeia as threads.
    pub fn spawn(
        cmd: CommandBuilder,
        cols: u16,
        rows: u16,
        label: &str,
        on_exit: impl FnOnce(i32) + Send + 'static,
    ) -> anyhow::Result<Arc<Pty>> {
        Self::spawn_observed(cmd, cols, rows, label, on_exit, None)
    }

    /// Como [`Pty::spawn`], com `observe` recebendo cada pedaço da saída na thread do leitor, antes de
    /// ele entrar no scrollback e fora do lock (os serviços procuram a porta assim). Precisa ser
    /// rápido: o leitor espera por ele.
    pub fn spawn_observed(
        cmd: CommandBuilder,
        cols: u16,
        rows: u16,
        label: &str,
        on_exit: impl FnOnce(i32) + Send + 'static,
        mut observe: Option<Observer>,
    ) -> anyhow::Result<Arc<Pty>> {
        let pair = native_pty_system().openpty(size(cols, rows))?;
        let mut child = pair.slave.spawn_command(cmd)?;
        // Sem o slave aberto aqui, o leitor recebe EOF quando o processo sai.
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;

        let pty = Arc::new(Pty {
            pid: child.process_id(),
            killer: Mutex::new(child.clone_killer()),
            master: Mutex::new(pair.master),
            writer: Mutex::new(writer),
            output: Mutex::new(Output {
                scrollback: Vec::new(),
                exit_code: None,
                tx: broadcast::channel(1024).0,
            }),
        });

        let reading = {
            let pty = pty.clone();
            std::thread::Builder::new()
                .name(format!("pty-read-{label}"))
                .spawn(move || {
                    let mut buf = [0u8; 16 * 1024];
                    loop {
                        let n = match reader.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        if let Some(observe) = observe.as_mut() {
                            observe(&buf[..n]);
                        }
                        let mut out = pty.output.lock().unwrap();
                        out.scrollback.extend_from_slice(&buf[..n]);
                        if out.scrollback.len() > SCROLLBACK_MAX {
                            let excess = out.scrollback.len() - SCROLLBACK_KEEP;
                            out.scrollback.drain(..excess);
                        }
                        let _ = out.tx.send(Chunk::Data(Bytes::copy_from_slice(&buf[..n])));
                    }
                })?
        };

        {
            let pty = pty.clone();
            std::thread::Builder::new()
                .name(format!("pty-wait-{label}"))
                .spawn(move || {
                    let code = child.wait().map(|s| s.exit_code() as i32).unwrap_or(-1);
                    // A saída final precisa estar no scrollback antes de anunciar o fim.
                    let _ = reading.join();
                    {
                        let mut out = pty.output.lock().unwrap();
                        out.exit_code = Some(code);
                        let _ = out.tx.send(Chunk::Exit(code));
                    }
                    on_exit(code);
                })?;
        }
        Ok(pty)
    }

    pub fn attach(&self) -> Attach {
        // Snapshot e inscrição sob o mesmo lock: nenhum byte se perde nem se repete.
        let out = self.output.lock().unwrap();
        match out.exit_code {
            Some(code) => Attach::Exited(out.scrollback.clone(), code),
            None => Attach::Running(out.scrollback.clone(), out.tx.subscribe()),
        }
    }

    pub fn write(&self, data: &[u8]) -> std::io::Result<()> {
        let mut writer = self.writer.lock().unwrap();
        writer.write_all(data)?;
        writer.flush()
    }

    pub fn resize(&self, cols: u16, rows: u16) -> anyhow::Result<()> {
        self.master.lock().unwrap().resize(size(cols, rows))
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.output.lock().unwrap().exit_code
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// Encerra só o processo direto (o terminal). Os serviços param pelo grupo (`crate::service`).
    pub fn kill(&self) {
        if self.exit_code().is_none() {
            let _ = self.killer.lock().unwrap().kill();
        }
    }
}

pub struct Terminal {
    id: Uuid,
    agent: Option<AgentKind>,
    cwd: String,
    session_id: Option<String>,
    task_id: Option<Uuid>,
    pty: Arc<Pty>,
    /// No Windows, a árvore da CLI de uma tarefa (ver [`task_tree`]); largar o terminal fecha o job.
    _tree: Option<av_core::process::Tree>,
}

/// No Windows, a CLI de uma tarefa aberta no terminal (ADR 0019) entra no job das tarefas, como as que o
/// daemon abre por pipe: o `av mcp` que ela carregar se reconhece dentro de uma tarefa mesmo que a CLI
/// limpe o ambiente dos servidores MCP. O processo já roda quando entra (o `portable-pty` não deixa
/// abrir suspenso), e sem entrar o terminal não abre. No Unix a marca é só a variável de ambiente.
#[cfg(windows)]
fn task_tree(pty: &Pty, task: bool) -> anyhow::Result<Option<av_core::process::Tree>> {
    if !task {
        return Ok(None);
    }
    let pid = pty.pid().ok_or_else(|| anyhow::anyhow!("o terminal da tarefa abriu sem processo"))?;
    let tree = av_core::process::Tree::adopt_agent(pid).map_err(|e| anyhow::anyhow!("o terminal da tarefa não entrou no job das tarefas: {e}"))?;
    Ok(Some(tree))
}

#[cfg(not(windows))]
fn task_tree(_pty: &Pty, _task: bool) -> anyhow::Result<Option<av_core::process::Tree>> {
    Ok(None)
}

impl Terminal {
    pub fn info(&self) -> TerminalInfo {
        TerminalInfo {
            id: self.id,
            agent: self.agent,
            cwd: self.cwd.clone(),
            session_id: self.session_id.clone(),
            exit_code: self.pty.exit_code(),
            task_id: self.task_id,
        }
    }

    pub fn pty(&self) -> Arc<Pty> {
        self.pty.clone()
    }

    #[cfg(test)]
    fn attach(&self) -> Attach {
        self.pty.attach()
    }
}

#[derive(Clone, Default)]
pub struct Terminals {
    inner: Arc<Mutex<HashMap<Uuid, Arc<Terminal>>>>,
}

#[derive(Debug, thiserror::Error)]
pub enum TerminalError {
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl Terminals {
    pub fn list(&self) -> Vec<TerminalInfo> {
        self.inner.lock().unwrap().values().map(|t| t.info()).collect()
    }

    pub fn get(&self, id: Uuid) -> Option<Arc<Terminal>> {
        self.inner.lock().unwrap().get(&id).cloned()
    }

    /// Encerra o processo (se ainda roda) e esquece o terminal.
    pub fn close(&self, id: Uuid) -> bool {
        let Some(term) = self.inner.lock().unwrap().remove(&id) else {
            return false;
        };
        term.pty.kill();
        true
    }

    #[cfg(test)]
    pub fn spawn(&self, program: PathBuf, spec: TerminalSpec) -> Result<TerminalInfo, TerminalError> {
        self.spawn_with(program, spec, |_| {})
    }

    /// Como [`Terminals::spawn`], com `on_exit` recebendo o código de saída (numa thread própria).
    pub fn spawn_with(&self, program: PathBuf, spec: TerminalSpec, on_exit: impl FnOnce(i32) + Send + 'static)
        -> Result<TerminalInfo, TerminalError> {
        let session_id = spec
            .session_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if session_id.as_deref().is_some_and(|s| s.starts_with('-')) {
            return Err(TerminalError::Invalid("id de sessão inválido".into()));
        }
        if !Path::new(&spec.cwd).is_dir() {
            return Err(TerminalError::Invalid(format!("diretório não existe: {}", spec.cwd)));
        }

        let mut cmd = CommandBuilder::new(program);
        if spec.agent.is_some() {
            cmd.args(&spec.extra_args);
        }
        for (key, value) in &spec.extra_env {
            cmd.env(key, value);
        }
        match spec.agent {
            Some(agent) => cmd.args(resume_args(agent, session_id.as_deref())),
            // Shell de login, para carregar o PATH e os aliases como num terminal comum.
            None => cmd.arg("-l"),
        }
        cmd.cwd(&spec.cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        // A pasta padrão vai sem a variável, senão a CLI perde o `~/.claude.json` (servidores MCP do usuário).
        if let Some(dir) = &spec.config_dir {
            match av_core::sessions::claude_config_env(dir) {
                Some(dir) => cmd.env("CLAUDE_CONFIG_DIR", dir),
                None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
            }
        }

        let id = Uuid::new_v4();
        let pty = Pty::spawn(cmd, spec.cols, spec.rows, &id.to_string(), on_exit)?;
        let tree = match task_tree(&pty, spec.task_id.is_some()) {
            Ok(tree) => tree,
            Err(e) => {
                pty.kill();
                return Err(TerminalError::Internal(e));
            }
        };
        let term = Arc::new(Terminal {
            id,
            agent: spec.agent,
            cwd: spec.cwd,
            session_id,
            task_id: spec.task_id,
            pty,
            _tree: tree,
        });
        let info = term.info();
        self.inner.lock().unwrap().insert(term.id, term);
        Ok(info)
    }
}

/// O shell do usuário (`$SHELL`), ou `/bin/sh`.
pub fn shell_program() -> PathBuf {
    std::env::var_os("SHELL")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/bin/sh"))
}

fn resume_args(agent: AgentKind, session_id: Option<&str>) -> Vec<&str> {
    match (agent, session_id) {
        (_, None) => vec![],
        (AgentKind::ClaudeCode | AgentKind::Omp, Some(id)) => vec!["--resume", id],
        (AgentKind::Codex, Some(id)) => vec!["resume", id],
    }
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols: cols.clamp(2, 1000),
        rows: rows.clamp(1, 500),
        pixel_width: 0,
        pixel_height: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_flags_per_agent() {
        assert_eq!(resume_args(AgentKind::ClaudeCode, Some("s1")), ["--resume", "s1"]);
        assert_eq!(resume_args(AgentKind::Codex, Some("s1")), ["resume", "s1"]);
        assert!(resume_args(AgentKind::Codex, None).is_empty());
    }

    #[test]
    fn output_survives_exit_and_reaches_late_clients() {
        let terms = Terminals::default();
        let dir = std::env::temp_dir();
        let info = terms
            .spawn(
                PathBuf::from("/bin/echo"),
                TerminalSpec {
                    agent: Some(AgentKind::ClaudeCode),
                    cwd: dir.display().to_string(),
                    session_id: Some("abc".into()),
                    cols: 80,
                    rows: 24,
                    config_dir: None,
                    task_id: None,
                    extra_args: Vec::new(),
                    extra_env: Vec::new(),
                },
            )
            .unwrap();
        let term = terms.get(info.id).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Attach::Exited(scrollback, code) = term.attach() {
                assert_eq!(code, 0);
                assert!(String::from_utf8_lossy(&scrollback).contains("--resume abc"));
                break;
            }
            assert!(std::time::Instant::now() < deadline, "processo não terminou");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(terms.close(info.id));
        assert!(terms.get(info.id).is_none());
    }

    #[test]
    fn sessao_da_conta_padrao_abre_sem_claude_config_dir() {
        let terms = Terminals::default();
        let dir = std::env::temp_dir().join(format!("av-term-padrao-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("claude");
        std::fs::write(&script, "#!/bin/sh\necho \"config=${CLAUDE_CONFIG_DIR-nenhuma}\"\n").unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let home = std::env::var_os("HOME").expect("HOME");
        let info = terms
            .spawn(script, TerminalSpec {
                agent: Some(AgentKind::ClaudeCode),
                cwd: dir.display().to_string(),
                session_id: Some("abc".into()),
                cols: 80,
                rows: 24,
                config_dir: Some(PathBuf::from(home).join(".claude")),
                task_id: None,
                extra_args: Vec::new(),
                extra_env: Vec::new(),
            })
            .unwrap();
        let term = terms.get(info.id).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Attach::Exited(scrollback, _) = term.attach() {
                // Com a variável, o Claude Code leria `~/.claude/.claude.json` e perderia os MCP do usuário.
                assert!(String::from_utf8_lossy(&scrollback).contains("config=nenhuma"));
                break;
            }
            assert!(std::time::Instant::now() < deadline, "processo não terminou");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        terms.close(info.id);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sessao_de_outra_conta_abre_com_a_pasta_dela() {
        let terms = Terminals::default();
        let dir = std::env::temp_dir().join(format!("av-term-conta-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        // CLI falsa: mostra a pasta de configuração que recebeu.
        let script = dir.join("claude");
        std::fs::write(&script, "#!/bin/sh\necho \"config=$CLAUDE_CONFIG_DIR\"\n").unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let info = terms
            .spawn(
                script,
                TerminalSpec {
                    agent: Some(AgentKind::ClaudeCode),
                    cwd: dir.display().to_string(),
                    session_id: Some("abc".into()),
                    cols: 80,
                    rows: 24,
                    config_dir: Some(PathBuf::from("/home/u/.claude-work")),
                    task_id: None,
                    extra_args: Vec::new(),
                    extra_env: Vec::new(),
                },
            )
            .unwrap();
        let term = terms.get(info.id).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Attach::Exited(scrollback, _) = term.attach() {
                assert!(String::from_utf8_lossy(&scrollback).contains("config=/home/u/.claude-work"));
                break;
            }
            assert!(std::time::Instant::now() < deadline, "processo não terminou");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[test]
    fn shell_solto_roda_como_shell_de_login_sem_retomar_sessao() {
        let terms = Terminals::default();
        let info = terms
            .spawn(
                PathBuf::from("/bin/echo"),
                TerminalSpec {
                    agent: None,
                    cwd: std::env::temp_dir().display().to_string(),
                    session_id: Some("ignorada".into()),
                    cols: 80,
                    rows: 24,
                    config_dir: None,
                    task_id: None,
                    extra_args: Vec::new(),
                    extra_env: Vec::new(),
                },
            )
            .unwrap();
        assert_eq!(info.agent, None);
        let term = terms.get(info.id).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Attach::Exited(scrollback, _) = term.attach() {
                let out = String::from_utf8_lossy(&scrollback).trim().to_owned();
                assert_eq!(out, "-l");
                break;
            }
            assert!(std::time::Instant::now() < deadline, "processo não terminou");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        terms.close(info.id);
    }

    #[test]
    fn rejects_flag_like_session_ids() {
        let terms = Terminals::default();
        let err = terms.spawn(
            PathBuf::from("/bin/echo"),
            TerminalSpec {
                agent: Some(AgentKind::Codex),
                cwd: "/".into(),
                session_id: Some("--dangerously-bypass".into()),
                cols: 80,
                rows: 24,
                config_dir: None,
                task_id: None,
                extra_args: Vec::new(),
                extra_env: Vec::new(),
            },
        );
        assert!(matches!(err, Err(TerminalError::Invalid(_))));
    }
}
