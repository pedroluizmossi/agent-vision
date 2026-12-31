//! O systemd do usuário, pelos comandos dele: o limite de CPU e memória ([`crate::limits`]) e o daemon que o app abre
//! (`av_daemon::launch`).
//!
//! Os comandos rodam fora do [`crate::process::spawn`] de propósito: são síncronos e curtos, não são da árvore de nenhuma tarefa, e o
//! `spawn` os poria no grupo que o limite está configurando.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(5);

/// Há um systemd do usuário com quem falar.
pub fn available() -> bool {
    std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|dir| Path::new(&dir).join("systemd/private").exists())
}

/// Roda `command` e devolve a saída. Tem prazo: um systemd travado não pode segurar a subida do daemon.
pub fn run(mut command: Command) -> Result<String, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let failed = |e: std::io::Error| format!("não deu para rodar o {program}: {e}");
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(failed)?;
    let deadline = Instant::now() + TIMEOUT;
    while child.try_wait().map_err(failed)?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("o {program} não respondeu a tempo"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let output = child.wait_with_output().map_err(failed)?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(format!("o {program} recusou o pedido: {}", String::from_utf8_lossy(&output.stderr).trim()))
}

/// Uma propriedade da unidade do usuário `unit`; vazia se ela não existe.
pub fn show(unit: &str, property: &str) -> Result<String, String> {
    let mut command = Command::new("systemctl");
    command.args(["--user", "show", &format!("--property={property}"), "--value", unit]);
    run(command).map(|value| value.trim().to_owned())
}
