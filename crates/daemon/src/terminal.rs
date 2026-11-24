//! Terminais interativos: a TUI de um agent (`claude --resume`, `codex resume`) num PTY.
//!
//! O daemon é dono do processo. Clientes se conectam por WebSocket, recebem o scrollback
//! e depois a saída ao vivo; desconectar não encerra o terminal.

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
    pub agent: AgentKind,
    pub cwd: String,
    /// Sessão a retomar; sem ela, abre uma conversa nova.
    pub session_id: Option<String>,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct TerminalInfo {
    pub id: Uuid,
    pub agent: AgentKind,
    pub cwd: String,
    pub session_id: Option<String>,
    pub exit_code: Option<i32>,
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

pub struct Terminal {
    id: Uuid,
    agent: AgentKind,
    cwd: String,
    session_id: Option<String>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Mutex<Box<dyn Write + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    output: Mutex<Output>,
}

/// O que um cliente recebe ao se conectar: tudo que já saiu e, se ainda roda, a saída nova.
pub enum Attach {
    Running(Vec<u8>, broadcast::Receiver<Chunk>),
    Exited(Vec<u8>, i32),
}

impl Terminal {
    pub fn info(&self) -> TerminalInfo {
        TerminalInfo {
            id: self.id,
            agent: self.agent,
            cwd: self.cwd.clone(),
            session_id: self.session_id.clone(),
            exit_code: self.output.lock().unwrap().exit_code,
        }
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

    fn kill(&self) {
        if self.output.lock().unwrap().exit_code.is_none() {
            let _ = self.killer.lock().unwrap().kill();
        }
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
        term.kill();
        true
    }

    pub fn spawn(&self, program: PathBuf, spec: TerminalSpec) -> Result<TerminalInfo, TerminalError> {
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
        cmd.args(resume_args(spec.agent, session_id.as_deref()));
        cmd.cwd(&spec.cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");

        let pair = native_pty_system().openpty(size(spec.cols, spec.rows))?;
        let mut child = pair.slave.spawn_command(cmd)?;
        // Sem o slave aberto aqui, o leitor recebe EOF quando o processo sai.
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;

        let term = Arc::new(Terminal {
            id: Uuid::new_v4(),
            agent: spec.agent,
            cwd: spec.cwd,
            session_id,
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
            let term = term.clone();
            std::thread::Builder::new()
                .name(format!("pty-read-{}", term.id))
                .spawn(move || {
                    let mut buf = [0u8; 16 * 1024];
                    loop {
                        let n = match reader.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        let mut out = term.output.lock().unwrap();
                        out.scrollback.extend_from_slice(&buf[..n]);
                        if out.scrollback.len() > SCROLLBACK_MAX {
                            let excess = out.scrollback.len() - SCROLLBACK_KEEP;
                            out.scrollback.drain(..excess);
                        }
                        let _ = out.tx.send(Chunk::Data(Bytes::copy_from_slice(&buf[..n])));
                    }
                })
                .map_err(anyhow::Error::from)?
        };

        {
            let term = term.clone();
            std::thread::Builder::new()
                .name(format!("pty-wait-{}", term.id))
                .spawn(move || {
                    let code = child.wait().map(|s| s.exit_code() as i32).unwrap_or(-1);
                    // A saída final precisa estar no scrollback antes de anunciar o fim.
                    let _ = reading.join();
                    let mut out = term.output.lock().unwrap();
                    out.exit_code = Some(code);
                    let _ = out.tx.send(Chunk::Exit(code));
                })
                .map_err(anyhow::Error::from)?;
        }

        let info = term.info();
        self.inner.lock().unwrap().insert(term.id, term);
        Ok(info)
    }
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
                    agent: AgentKind::ClaudeCode,
                    cwd: dir.display().to_string(),
                    session_id: Some("abc".into()),
                    cols: 80,
                    rows: 24,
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
    fn rejects_flag_like_session_ids() {
        let terms = Terminals::default();
        let err = terms.spawn(
            PathBuf::from("/bin/echo"),
            TerminalSpec {
                agent: AgentKind::Codex,
                cwd: "/".into(),
                session_id: Some("--dangerously-bypass".into()),
                cols: 80,
                rows: 24,
            },
        );
        assert!(matches!(err, Err(TerminalError::Invalid(_))));
    }
}
