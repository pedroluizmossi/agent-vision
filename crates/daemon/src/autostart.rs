//! O daemon que sobe sozinho com o computador (`av daemon autostart`).
//!
//! - **Linux:** uma unidade permanente do systemd do usuário ([`linux`]). O nome é outro, e não o da unidade temporária do app
//!   (`agent-vision-daemon`, ADR 0112): com um arquivo de mesmo nome, o app passaria a mandar nesta. Com esta no ar, o app só se conecta.
//! - **Windows:** uma tarefa agendada do próprio usuário, ao entrar ([`windows`]), sem administrador.
//! - **Só mexe no que criou.** O arquivo e a tarefa levam uma marca. Sem ela, [`enable`] e [`disable`] recusam.
//! - **Só o que está em [`Settings`] é gravado.** O resto do ambiente pode ter segredo, e o arquivo fica no disco: de outra
//!   variável `AV_*` sai só o nome, num aviso ([`left_out`]).
//! - O texto da tarefa do Windows é uma função pura, testada também no Linux.

use std::path::PathBuf;

use anyhow::{Context, bail, ensure};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, test))]
mod windows;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(windows)]
use windows as system;

#[cfg(windows)]
pub use windows::launch;

/// As variáveis do daemon que valem na subida.
const KEPT: [&str; 3] = ["AV_DB", "AV_ADDR", "AV_MACHINES_ADDR"];

/// Com o que o daemon sobe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub exe: PathBuf,
    pub addr: String,
    pub db: Option<String>,
    pub machines: Option<String>,
    /// O `PATH` de quem ligou. O do systemd do usuário costuma não ter as pastas onde as CLIs dos agents ficam. No Windows, o de quem entra já tem.
    pub path: Option<String>,
}

impl Settings {
    /// O executável em uso, `addr` e o ambiente de agora.
    pub fn current(addr: &str) -> anyhow::Result<Self> {
        let parsed: std::net::SocketAddr = addr.parse().context("endereço inválido")?;
        ensure!(parsed.port() != 0, "para subir sozinho, o daemon precisa de uma porta fixa em AV_ADDR");
        let var = |name: &str| match std::env::var(name) {
            Ok(value) => Ok(Some(value).filter(|v| !v.trim().is_empty())),
            Err(std::env::VarError::NotPresent) => Ok(None),
            Err(_) => bail!("{name} não é um texto válido"),
        };
        // O systemd não tem o XDG_DATA_HOME do terminal, que também decide onde fica o banco padrão.
        let db = if var("AV_DB")?.is_some() || var("XDG_DATA_HOME")?.is_some() {
            // Relativo, ele dependeria da pasta de quem ligou.
            let path = std::path::absolute(crate::token::client_db_path())?;
            Some(path.to_str().context("o caminho do banco não é um texto válido")?.to_owned())
        } else {
            None
        };
        let settings = Self {
            exe: std::env::current_exe().context("não deu para achar o executável do av")?,
            addr: addr.to_owned(),
            db,
            machines: var("AV_MACHINES_ADDR")?,
            path: if cfg!(windows) { None } else { var("PATH")? },
        };
        ensure!(settings.exe.is_file(), "o executável {} não existe mais; rode o av de novo", settings.exe.display());
        Ok(settings)
    }

    fn exe(&self) -> anyhow::Result<&str> {
        plain(self.exe.to_str().context("o caminho do executável não é um texto válido")?)
    }
}

/// Uma quebra de linha abriria outra diretiva no arquivo da unidade.
fn plain(value: &str) -> anyhow::Result<&str> {
    ensure!(!value.chars().any(char::is_control), "há um caractere de controle em {value:?}");
    Ok(value)
}

/// As `AV_*` definidas agora que não valem na subida, só pelo nome.
pub fn left_out() -> Vec<String> {
    left_out_of(std::env::vars_os().filter_map(|(name, _)| name.into_string().ok()))
}

fn left_out_of(names: impl Iterator<Item = String>) -> Vec<String> {
    // As três últimas não são do daemon: a CLI e as tarefas é que leem.
    let skip = [av_core::adapters::TASK_ENV, av_core::adapters::MCP_TOKEN_ENV, "AV_MCP_URL", "AV_TOKEN"];
    let mut names: Vec<String> =
        names.filter(|n| n.starts_with("AV_") && !KEPT.contains(&n.as_str()) && !skip.contains(&n.as_str())).collect();
    names.sort();
    names
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Status {
    /// Sobe sozinho na próxima vez.
    pub enabled: bool,
    /// O executável que ele abre.
    pub executable: Option<String>,
    /// O arquivo da unidade ou o nome da tarefa.
    pub place: String,
    /// Há algo com esse nome que não foi criado aqui.
    pub foreign: bool,
    /// Linux: sobe com o computador, antes de alguém entrar (`loginctl enable-linger`). Nulo se não deu para saber.
    pub before_login: Option<bool>,
}

/// Liga, ou atualiza o que já estava ligado. Não abre o daemon: veja [`start`].
pub fn enable(settings: &Settings) -> anyhow::Result<()> {
    system::Entry::current()?.enable(settings)
}

/// Desliga. `false`: não estava ligado. O daemon no ar continua.
pub fn disable() -> anyhow::Result<bool> {
    system::Entry::current()?.disable()
}

pub fn status() -> anyhow::Result<Status> {
    system::Entry::current()?.status()
}

/// Abre agora o daemon que [`enable`] deixou pronto.
pub fn start() -> anyhow::Result<()> {
    system::Entry::current()?.start()
}

/// O sistema desistiu de abri-lo.
pub fn failed() -> bool {
    system::Entry::current().is_ok_and(|entry| entry.failed())
}

fn not_ours(place: &str) -> anyhow::Error {
    anyhow::anyhow!("{place} já existe e não foi criado por `av daemon autostart enable`; nada foi mudado. Renomeie ou apague para usar o comando")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_o_nome_das_variaveis_que_ficam_de_fora() {
        let names = ["AV_DB", "AV_STORE_KEY", "AV_ADDR", "PATH", "AV_TOKEN", "AV_LOG", "AV_MCP_TOKEN", "AV_MACHINES_ADDR", "GH_TOKEN"];
        assert_eq!(left_out_of(names.iter().map(|n| n.to_string())), ["AV_LOG", "AV_STORE_KEY"]);
    }

    #[test]
    fn recusa_endereco_sem_porta_fixa() {
        assert!(Settings::current("127.0.0.1:0").unwrap_err().to_string().contains("porta fixa"));
        assert!(Settings::current("casa").is_err());
        assert_eq!(Settings::current("127.0.0.1:7999").unwrap().addr, "127.0.0.1:7999");
    }
}
