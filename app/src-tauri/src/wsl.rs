//! O app do Windows com o daemon dentro do WSL2 (ADR 0012). O daemon usa APIs de Unix e não roda no
//! Windows; o app fala com ele pela porta que o WSL encaminha para o `localhost` do Windows.
//!
//! - **Token:** `AV_TOKEN`, ou a saída de `av token show` rodado na distro, que lê ou cria o arquivo
//!   `token` ao lado do banco do WSL. Vem antes do daemon subir, então os dois usam o mesmo arquivo.
//! - **Daemon:** se a porta já responde (um `av daemon` aberto pelo usuário, ou um serviço do systemd),
//!   o app só se conecta. Senão, sobe `av daemon --exit-on-eof` pelo `wsl.exe` e segura a entrada padrão
//!   dele. Ao sair do app, fecha a entrada: o daemon para os serviços e as CLIs das tarefas e termina,
//!   como o embutido do Linux. Enquanto isso, o `wsl.exe` aberto mantém a distro ligada.
//! - **Onde:** `AV_WSL_DISTRO` escolhe a distro (padrão: a padrão do WSL) e `AV_WSL_AV` o comando `av`
//!   dentro dela (padrão `av`, achado pelo `PATH` do shell de login; sem espaços no caminho).
//!
//! Os comandos rodam com `sh -lc` (o `~/.profile` põe `~/.local/bin` e `~/.cargo/bin` no `PATH`) e sem
//! janela de console (`CREATE_NO_WINDOW`).

use std::fs::File;
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};

/// Endereço do daemon; o mesmo do `connect-src` da CSP em `tauri.conf.json`.
pub const ADDR: &str = "127.0.0.1:7317";

/// Sem janela de console para o `wsl.exe` (o app é uma aplicação gráfica).
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Prazo de parada dos serviços do daemon (`AV_SERVICE_STOP_SECS`, padrão 10). O valor do WSL não é
/// visível daqui; vale o padrão.
pub const STOP_SECS: u64 = 10;

/// A primeira chamada pode ligar a distro, o que leva alguns segundos.
const TOKEN_TIMEOUT: Duration = Duration::from_secs(60);

pub struct Wsl {
    distro: Option<String>,
    av: String,
}

impl Wsl {
    pub fn from_env() -> Self {
        let var = |key: &str| std::env::var(key).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        Self { distro: var("AV_WSL_DISTRO"), av: var("AV_WSL_AV").unwrap_or_else(|| "av".into()) }
    }

    /// `wsl.exe [-d distro] -- sh -lc '<script>' <av>`: o script chama o `av` por `$0`, sem montar
    /// texto de shell com o valor da variável.
    fn command(&self, script: &str) -> Command {
        let mut cmd = Command::new("wsl.exe");
        if let Some(distro) = &self.distro {
            cmd.args(["-d", distro]);
        }
        cmd.args(["--", "sh", "-lc", script, &self.av]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }

    /// O token mestre: `AV_TOKEN`, ou `av token show` na distro.
    pub fn token(&self) -> anyhow::Result<String> {
        if let Some(token) = std::env::var("AV_TOKEN").ok().filter(|t| !t.trim().is_empty()) {
            return Ok(token.trim().to_owned());
        }
        let mut child = self
            .command("exec $0 token show")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("não deu para rodar o wsl.exe; o WSL está instalado?")?;
        let deadline = Instant::now() + TOKEN_TIMEOUT;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                bail!("o `av token show` no WSL não respondeu em {}s", TOKEN_TIMEOUT.as_secs());
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let read = |pipe: Option<&mut dyn Read>| {
            let mut text = String::new();
            if let Some(pipe) = pipe {
                let _ = pipe.read_to_string(&mut text);
            }
            text
        };
        let out = read(child.stdout.as_mut().map(|p| p as &mut dyn Read));
        let err = read(child.stderr.as_mut().map(|p| p as &mut dyn Read));
        let token = parse_token(&out);
        match token {
            Some(token) if status.success() => Ok(token),
            _ => bail!(
                "não deu para ler o token do daemon no WSL ({}); instale o `av` na distro ou defina AV_WSL_AV/AV_TOKEN",
                err.trim().lines().last().unwrap_or("sem saída")
            ),
        }
    }

    /// Sobe o daemon no WSL se a porta não responde. Devolve o processo quando foi o app que subiu.
    pub fn start(&self, log: &Path) -> anyhow::Result<Option<Child>> {
        let addr: SocketAddr = ADDR.parse().expect("endereço fixo");
        if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok() {
            tracing::info!(addr = ADDR, "usando daemon existente");
            return Ok(None);
        }
        if let Some(dir) = log.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let log_file = File::create(log).with_context(|| format!("não deu para criar {}", log.display()))?;
        let child = self
            .command("exec $0 daemon --exit-on-eof")
            .stdin(Stdio::piped())
            .stdout(log_file.try_clone()?)
            .stderr(log_file)
            .spawn()
            .context("não deu para subir o daemon pelo wsl.exe")?;
        tracing::info!(log = %log.display(), "daemon subindo no WSL");
        Ok(Some(child))
    }
}

/// Fecha a entrada do daemon que o app subiu e espera ele terminar (no máximo `wait`); passado o prazo,
/// encerra o `wsl.exe`.
pub fn stop(mut child: Child, wait: Duration) {
    drop(child.stdin.take());
    let deadline = Instant::now() + wait;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    tracing::warn!("o daemon do WSL não terminou em {wait:?}; encerrando o wsl.exe");
    let _ = child.kill();
}

/// A última linha não vazia da saída, se parecer um token (sem espaços). O shell de login pode
/// escrever outras coisas antes.
fn parse_token(out: &str) -> Option<String> {
    let line = out.lines().map(str::trim).rfind(|l| !l.is_empty())?;
    (line.len() >= 16 && !line.contains(char::is_whitespace)).then(|| line.to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn token_e_a_ultima_linha_da_saida() {
        assert_eq!(super::parse_token("bem-vindo\n\nabcdef0123456789abcd\r\n").as_deref(), Some("abcdef0123456789abcd"));
        assert_eq!(super::parse_token(""), None);
        assert_eq!(super::parse_token("erro: av não encontrado\n"), None);
    }
}
