//! `av daemon autostart`: o que o usuário lê. Quem cria e apaga é o [`av_daemon::autostart`].

use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::bail;
use av_daemon::autostart::{self, Settings, Status};
use av_daemon::launch::START_WAIT;
use clap::Subcommand;

use crate::client::Client;

#[derive(Subcommand)]
pub enum Action {
    /// Liga, e já abre o daemon se não houver um no ar. Ele sobe com este executável e com os valores de agora de `AV_ADDR` (ou
    /// `--addr`), `AV_DB` e `AV_MACHINES_ADDR`. Rode de novo para trocar.
    Enable,
    /// Desliga. O daemon que está no ar continua.
    Disable,
    /// Diz se está ligado e com qual executável. Sai com código 1 se estiver desligado.
    Status,
    /// O que a tarefa agendada roda.
    #[cfg(windows)]
    #[command(hide = true)]
    Launch {
        #[arg(long)]
        db: Option<std::path::PathBuf>,
        #[arg(long)]
        machines_addr: Option<String>,
    },
}

pub async fn run(client: &Client, addr: &str, action: Action, json: bool) -> anyhow::Result<ExitCode> {
    match action {
        Action::Enable => enable(client, addr, json).await?,
        Action::Disable => {
            let was_on = autostart::disable()?;
            if json {
                crate::print_json(&serde_json::json!({ "disabled": was_on }))?;
            } else if was_on {
                println!("o daemon não sobe mais sozinho. O que estiver no ar continua; para pará-lo, rode `av daemon stop`");
            } else {
                println!("já estava desligado");
            }
        }
        Action::Status => {
            let status = autostart::status()?;
            if json {
                crate::print_json(&status)?;
            } else {
                print!("{}", describe(&status));
            }
            if !status.enabled {
                return Ok(ExitCode::FAILURE);
            }
        }
        #[cfg(windows)]
        Action::Launch { db, machines_addr } => autostart::launch(addr, db, machines_addr).await?,
    }
    Ok(ExitCode::SUCCESS)
}

async fn enable(client: &Client, addr: &str, json: bool) -> anyhow::Result<()> {
    autostart::enable(&Settings::current(addr)?)?;
    let left_out = autostart::left_out();
    if !left_out.is_empty() {
        eprintln!("aviso: estas variáveis estão definidas agora e não valem quando ele subir sozinho: {}", left_out.join(", "));
    }
    let running = client.health().await;
    if !running {
        autostart::start()?;
        wait(client, addr).await?;
    }
    let status = autostart::status()?;
    if json {
        return crate::print_json(&status);
    }
    print!("{}", describe(&status));
    if running {
        println!("já há um daemon em {addr}, e ele continua. Para trocar pelo que sobe sozinho, rode `av daemon stop` e este comando de novo");
    } else {
        println!("daemon no ar em {addr}");
    }
    Ok(())
}

async fn wait(client: &Client, addr: &str) -> anyhow::Result<()> {
    let start = Instant::now();
    while start.elapsed() < START_WAIT {
        tokio::time::sleep(Duration::from_millis(300)).await;
        if client.health().await {
            return Ok(());
        }
        if autostart::failed() {
            bail!("ficou ligado, mas o daemon não subiu; veja o motivo com `av daemon logs`");
        }
    }
    bail!("ficou ligado, mas o daemon ainda não respondeu em {addr}; veja `av daemon logs`")
}

fn describe(status: &Status) -> String {
    let mut out = if status.enabled { "ligado: o daemon sobe sozinho\n".to_owned() } else { "desligado\n".to_owned() };
    if let Some(exe) = &status.executable {
        let missing = if std::path::Path::new(exe).is_file() { "" } else { " (não existe mais; rode `av daemon autostart enable` com o av atual)" };
        out += &format!("  executável: {exe}{missing}\n");
    }
    if status.foreign {
        out += &format!("  {} existe, mas não foi criado por este comando\n", status.place);
    } else if status.executable.is_some() {
        out += &format!("  {}: {}\n", if cfg!(windows) { "tarefa agendada" } else { "unidade" }, status.place);
    }
    if status.enabled && status.before_login == Some(false) {
        out += if cfg!(windows) {
            "  sobe quando você entra no Windows, e não antes\n"
        } else {
            "  sobe quando você entra, e para quando você sai. Para subir com o computador, sem login: loginctl enable-linger\n"
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descreve_o_ligado_o_que_sumiu_e_o_de_outro_dono() {
        let exe = std::env::current_exe().unwrap().display().to_string();
        let on = Status { enabled: true, executable: Some(exe.clone()), place: "x.service".into(), foreign: false, before_login: Some(true) };
        let text = describe(&on);
        assert!(text.starts_with("ligado") && text.contains(&format!("executável: {exe}\n")) && !text.contains("sem login"), "{text}");
        assert!(describe(&Status { before_login: Some(false), ..on.clone() }).lines().count() == 4);
        assert!(describe(&Status { executable: Some("/nao/existe/av".into()), ..on.clone() }).contains("não existe mais"));
        let foreign = describe(&Status { enabled: false, executable: None, foreign: true, ..on });
        assert!(foreign.starts_with("desligado") && foreign.contains("não foi criado por este comando"), "{foreign}");
    }
}
