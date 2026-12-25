//! O "Executar no terminal" da conversa (ADR 0068): escolhe um shell livre na pasta pedida, ou abre um, e entrega o comando.
//!
//! - **Conferir e escrever é uma operação só** ([`Pty::type_if`]): dois pedidos ao mesmo tempo não caem no mesmo prompt.
//! - Um terminal só é reaproveitado se for shell solto, vivo, no prompt principal, sem texto pendente (`crate::shell_line`),
//!   sem comando em primeiro plano, com a pasta **atual** igual à pedida e ainda rodando o programa com que abriu.
//!   Na dúvida, abre outro. O texto nunca vai para a TUI de um agent.
//! - Num terminal novo, o comando espera o shell ficar pronto. Passado o prazo, ele **não roda**, e o terminal diz isso.
//! - O comando não vai para log, [`TerminalInfo`] nem mensagem de erro. O que não pode ser colado como está passa por um arquivo
//!   numa pasta temporária privada, apagado pelo shell ao ler.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use av_core::shell::{Shell, ShellKind, encode_powershell, plain_path};
use serde::Deserialize;
use uuid::Uuid;

use super::{Pty, Terminal, TerminalError, TerminalInfo, TerminalSpec, Terminals};
use crate::shell_line::{Line, LineState};

/// Prazo do shell novo para chegar ao prompt. O fish espera até 10 s pela resposta de um terminal.
const START_MAX: Duration = Duration::from_secs(15);
/// Quanto o pedido espera a entrega num terminal novo antes de responder; ela segue sozinha até o prazo.
const REPLY_WAIT: Duration = Duration::from_millis(1500);
/// Sem editor de linha que avise, quanto silêncio depois do primeiro texto conta como prompt.
const QUIET: Duration = Duration::from_secs(1);
const POLL: Duration = Duration::from_millis(20);

/// Sem `Debug`: `command` não pode ir para o log.
#[derive(Deserialize)]
pub struct RunRequest {
    pub cwd: String,
    pub command: String,
    /// Os terminais preferidos, em ordem. Depois deles valem os outros shells livres da pasta.
    #[serde(default)]
    pub terminals: Vec<Uuid>,
    pub cols: u16,
    pub rows: u16,
}

/// O que um terminal guarda sobre os comandos que recebeu daqui.
pub(super) struct RunState {
    /// O terminal acabou de abrir para um comando que ainda não foi entregue.
    starting: AtomicBool,
    /// A pasta do arquivo do último comando; some com o próximo ou com o terminal.
    script: Mutex<Option<tempfile::TempDir>>,
}

impl RunState {
    pub(super) fn new(starting: bool) -> Self {
        RunState { starting: AtomicBool::new(starting), script: Mutex::new(None) }
    }
}

/// O que digitar no terminal, com a pasta do arquivo quando o comando vai por ele.
struct Typing {
    text: String,
    script: Option<tempfile::TempDir>,
}

impl Typing {
    fn new(shell: &Shell, command: &str) -> Result<Typing, TerminalError> {
        let command = command.trim_end_matches('\n');
        if shell.kind == ShellKind::Cmd || shell.pastes_as_is(command) {
            return Ok(Typing { text: command.to_owned(), script: None });
        }
        let failed = |e: std::io::Error| TerminalError::Internal(anyhow::anyhow!("não deu para guardar o comando para o shell: {e}"));
        // No Unix a pasta nasce 0700.
        let dir = tempfile::Builder::new().prefix("av-").tempdir().map_err(failed)?;
        let folder = dir.path().display().to_string().replace('\\', "/");
        let (text, script) = (format!("{folder}/comando"), format!("{folder}/roteiro"));
        if !plain_path(&text) {
            return Err(TerminalError::Invalid("a pasta temporária do daemon tem um nome que o shell não lê sem aspas".into()));
        }
        std::fs::write(dir.path().join("comando"), format!("{command}\n")).map_err(failed)?;
        std::fs::write(dir.path().join("roteiro"), Shell::command_script(&folder, &text, &script)).map_err(failed)?;
        // O espaço na frente deixa a linha fora do histórico de quem o configurou assim.
        Ok(Typing { text: format!(" . {script}"), script: Some(dir) })
    }

    /// Os bytes do teclado. Colado, o texto entra de uma vez, sem os atalhos e as abreviações do shell.
    fn keys(&self, editor: bool) -> Vec<u8> {
        if editor { format!("\x1b[200~{}\x1b[201~\r", self.text) } else { format!("{}\r", self.text) }.into_bytes()
    }
}

impl Terminals {
    /// Roda o comando num shell livre da pasta ou num novo; o `bool` diz se abriu.
    pub fn run(&self, request: RunRequest) -> Result<(TerminalInfo, bool), TerminalError> {
        self.run_in(Shell::current(), request, Vec::new(), START_MAX)
    }

    pub(super) fn run_in(&self, shell: &Shell, request: RunRequest, env: Vec<(String, String)>, start_max: Duration)
        -> Result<(TerminalInfo, bool), TerminalError> {
        shell.check_terminal_command(&request.command).map_err(TerminalError::Invalid)?;
        let powershell = shell.kind == ShellKind::PowerShell;
        let mut typing = if powershell { None } else { Some(Typing::new(shell, &request.command)?) };
        if let (Some(ready), Ok(dir)) = (&typing, av_core::paths::canonicalize(&request.cwd)) {
            for term in self.candidates(&request.terminals) {
                if term.take_command(ready, &dir)? {
                    *term.run.script.lock().unwrap() = typing.take().and_then(|typing| typing.script);
                    return Ok((term.info(), false));
                }
            }
        }
        let extra_args = if powershell { vec!["-NoExit".into(), "-EncodedCommand".into(), encode_powershell(&request.command)] } else { Vec::new() };
        let spec = TerminalSpec {
            agent: None, cwd: request.cwd, session_id: None, cols: request.cols, rows: request.rows,
            config_dir: None, task_id: None, extra_args, extra_env: env,
        };
        let term = self.open(shell, shell.program.clone(), spec, |_| {}, true)?;
        let Some(typing) = typing else {
            term.run.starting.store(false, Ordering::SeqCst);
            return Ok((term.info(), true));
        };
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let (starting, shell_kind) = (term.clone(), shell.clone());
        let spawned = std::thread::Builder::new().name("pty-run".into()).spawn(move || {
            starting.first_command(&shell_kind, typing, start_max);
            starting.run.starting.store(false, Ordering::SeqCst);
            drop(done);
        });
        if let Err(e) = spawned {
            self.close(term.id);
            return Err(TerminalError::Internal(e.into()));
        }
        let _ = wait.recv_timeout(REPLY_WAIT);
        Ok((term.info(), true))
    }

    /// Os preferidos, na ordem do pedido, e depois os outros, do mais novo para o mais antigo.
    fn candidates(&self, preferred: &[Uuid]) -> Vec<Arc<Terminal>> {
        let mut all: Vec<_> = self.inner.lock().unwrap().values().filter(|t| t.agent.is_none() && t.task_id.is_none()).cloned().collect();
        all.sort_by_key(|t| (preferred.iter().position(|id| *id == t.id).unwrap_or(usize::MAX), std::cmp::Reverse(t.opened)));
        all
    }
}

impl Terminal {
    /// Entrega o comando se este shell estiver livre em `dir`. Um prompt que acabou de aparecer tem um instante para assentar.
    fn take_command(&self, typing: &Typing, dir: &Path) -> Result<bool, TerminalError> {
        let deadline = Instant::now() + Duration::from_millis(400);
        loop {
            if self.run.starting.load(Ordering::SeqCst) || !self.shell_at(dir) {
                return Ok(false);
            }
            let mut state = LineState::Busy;
            let sent = self.pty.type_if(&typing.keys(true), |line| {
                state = line.state();
                if state == LineState::Free && !self.shell_in_front() {
                    // O prompt está na tela e um programa dele ainda termina.
                    state = LineState::Settling;
                }
                // A pasta de novo, agora que nenhuma entrada passa.
                state == LineState::Free && self.shell_at(dir)
            });
            match sent {
                Ok(true) => return Ok(true),
                Ok(false) if state == LineState::Settling && Instant::now() < deadline => std::thread::sleep(POLL),
                // O shell saiu no meio: vale como ocupado, mas parte do comando pode ter ido, então não tenta outro.
                Err(e) => return Err(TerminalError::Internal(anyhow::anyhow!("o terminal fechou ao receber o comando: {e}"))),
                Ok(false) => return Ok(false),
            }
        }
    }

    #[cfg(unix)]
    fn shell_in_front(&self) -> bool {
        self.pty.shell_in_front()
    }

    /// O terminal ainda roda o shell com que abriu, e a pasta atual dele é `dir`.
    #[cfg(unix)]
    fn shell_at(&self, dir: &Path) -> bool {
        let Some(pid) = self.pty.pid() else { return false };
        let link = |name: &str| std::fs::read_link(format!("/proc/{pid}/{name}")).ok();
        let program = which::which(&self.program).ok().and_then(|p| p.canonicalize().ok());
        program.is_some() && link("exe") == program && link("cwd").as_deref() == Some(dir)
    }

    // PENDENTE (Windows): o ConPTY não diz quem está em primeiro plano nem a pasta atual do shell. Sem isso, cada comando
    // abre um terminal novo.
    #[cfg(windows)]
    fn shell_in_front(&self) -> bool {
        false
    }

    #[cfg(windows)]
    fn shell_at(&self, _dir: &Path) -> bool {
        false
    }

    /// O comando de um terminal recém-aberto: espera o prompt e entrega, uma vez, ou avisa no terminal que não rodou.
    fn first_command(&self, shell: &Shell, typing: Typing, max: Duration) {
        let deadline = Instant::now() + max;
        while Instant::now() < deadline && self.pty.exit_code().is_none() {
            // O terminal avisa se há editor; sem ele, a linha é curta e o próprio terminal a guarda.
            let editor = self.pty.line.lock().unwrap().editing();
            match self.pty.type_if(&typing.keys(editor), |line| line.editing() == editor && self.pty.ready_for_first(shell, line)) {
                Ok(true) => {
                    *self.run.script.lock().unwrap() = typing.script;
                    return;
                }
                Ok(false) => std::thread::sleep(POLL),
                Err(_) => break,
            }
        }
        if self.pty.exit_code().is_none() {
            self.pty.push(b"\r\n\x1b[33m[agent-vision] O shell n\xc3\xa3o ficou pronto a tempo: o comando n\xc3\xa3o foi executado.\x1b[0m\r\n".to_vec());
        }
    }
}

impl Pty {
    fn ready_for_first(&self, shell: &Shell, line: &Line) -> bool {
        use av_core::shell::Dialect;
        if line.editing() {
            return line.state() == LineState::Free;
        }
        let quiet = line.spoke.is_some_and(|at| at.elapsed() >= QUIET);
        if line.touched() || !quiet {
            return false;
        }
        match shell.dialect() {
            // Sempre avisam: sem o aviso, ainda estão abrindo.
            Some(Dialect::Zsh | Dialect::Fish) => false,
            // O bash antigo não avisa, mas o editor dele lê tecla a tecla.
            #[cfg(unix)]
            Some(Dialect::Bash) => self.shell_in_front() && self.local_modes().is_some_and(|modes| modes & libc::ICANON == 0),
            #[cfg(unix)]
            _ => self.shell_in_front(),
            #[cfg(windows)]
            _ => true,
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
