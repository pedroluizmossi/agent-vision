//! `av update` (ADR 0062): troca o próprio `av` pela versão mais recente. A regra da assinatura está em `av_core::update`.
//!
//! - **O binário novo só entra depois de a assinatura conferir e de ele rodar.** A troca é a de `av_daemon::av_cli`.
//! - **O daemon só reinicia com `--restart`**, porque isso encerra as tarefas em andamento.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, bail};
use av_core::update::{MAX_PACKAGE_BYTES, UpdateChannel, is_newer, manifest_url, url_override, verify};

use crate::client::Client;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// O valor de `--channel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Channel {
    /// Só as versões prontas.
    Stable,
    /// Também as versões de teste (só Linux x86_64).
    Beta,
}

/// Guarda o canal, menos quando ele não teria efeito.
fn choose(db: &Path, channel: Channel, url_override: Option<&str>) -> anyhow::Result<()> {
    if url_override.is_some() {
        bail!("AV_UPDATE_URL está definida e ganha do canal: tire a variável para escolher");
    }
    let channel = match channel {
        Channel::Beta if !UpdateChannel::BETA_SUPPORTED => bail!("o canal beta só existe para Linux e Windows x86_64"),
        Channel::Beta => UpdateChannel::Beta,
        Channel::Stable => UpdateChannel::Stable,
    };
    av_daemon::update::write_channel(db, channel)
}

pub async fn run(client: &Client, addr: &str, check: bool, restart: bool, channel: Option<Channel>, json: bool) -> anyhow::Result<()> {
    let db = av_daemon::token::client_db_path();
    if let Some(channel) = channel {
        choose(&db, channel, url_override().as_deref())?;
    }
    let Some(url) = manifest_url(av_daemon::update::read_channel(&db)) else { bail!("a procura por versão nova está desligada (AV_UPDATE_URL=0)") };
    let manifest = av_daemon::update::fetch_manifest(&url).await?;
    let newer = manifest.is_newer_than(CURRENT);
    if json {
        println!("{}", serde_json::json!({ "current": CURRENT, "latest": manifest.version.to_string(), "available": newer, "notes_url": manifest.notes_url() }));
        if check {
            return Ok(());
        }
    }
    // Lido antes da troca: depois dela, o Linux responde com o caminho do arquivo apagado.
    let exe = std::env::current_exe().and_then(|p| p.canonicalize()).context("não achei o executável do av")?;
    if !newer {
        eprintln!("av {CURRENT}: já é a versão mais recente");
        return daemon_step(client, addr, &exe, CURRENT, !check && restart).await;
    }
    eprintln!("av {} disponível (a sua é a {CURRENT}). Changelog: {}", manifest.version, manifest.notes_url());
    if check {
        eprintln!("para atualizar, rode `av update`");
        return Ok(());
    }
    let package = manifest.cli_package()?;
    let mut shown = 0;
    let bytes = av_daemon::update::fetch(&package.url, MAX_PACKAGE_BYTES, DOWNLOAD_TIMEOUT, |done, total| {
        let percent = total.filter(|t| *t > 0).map_or(0, |t| done as u64 * 100 / t);
        if percent >= shown + 10 {
            shown = percent - percent % 10;
            eprintln!("baixando… {shown}%");
        }
    })
    .await
    .context("não deu para baixar a versão nova")?;
    let version = manifest.version.to_string();
    verify(&bytes, &package.signature, &manifest.version, &format!("av-v{version}-"))?;
    let exe_new = exe.clone();
    let wanted = version.clone();
    tokio::task::spawn_blocking(move || av_daemon::av_cli::install(&exe_new, &bytes, &wanted))
        .await?
        .context("o av não foi trocado; se ele veio por outro meio, atualize por ele")?;
    eprintln!("av atualizado para a {version} ({})", exe.display());
    daemon_step(client, addr, &exe, &version, restart).await
}

/// O daemon no ar segue na versão antiga até reiniciar.
async fn daemon_step(client: &Client, addr: &str, exe: &Path, version: &str, restart: bool) -> anyhow::Result<()> {
    let Some(health) = client.health_info().await else { return Ok(()) };
    if health["version"] == version {
        return Ok(());
    }
    // O do app, no canal beta: reiniciar com este `av` o levaria de volta.
    if let Some(newer) = health["version"].as_str().filter(|running| is_newer(running, version)) {
        eprintln!("o daemon no ar é mais novo que este av ({newer}) e continua como está");
        return Ok(());
    }
    if restart {
        let status = tokio::process::Command::new(exe).args(["--addr", addr, "daemon", "restart"]).status().await.context("não deu para reiniciar o daemon")?;
        if !status.success() {
            bail!("o av foi atualizado, mas o daemon não reiniciou");
        }
        return Ok(());
    }
    let running = health["tasks"]["running"].as_u64().unwrap_or(0);
    let busy = if running > 0 { format!(" Isso encerra o que está rodando ({running} em andamento).") } else { String::new() };
    eprintln!("o daemon segue na {}: rode `av daemon restart`.{busy} Se ele for o do app, atualize pelo app", health["version"].as_str().unwrap_or("versão anterior"));
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn canal_escolhido_fica_guardado_e_a_variavel_ganha() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("agent-vision.db");
        assert!(choose(&db, Channel::Beta, Some("0")).unwrap_err().to_string().contains("AV_UPDATE_URL"));
        assert_eq!(av_daemon::update::read_channel(&db), UpdateChannel::Stable);
        assert_eq!(choose(&db, Channel::Beta, None).is_ok(), UpdateChannel::BETA_SUPPORTED);
        assert_eq!(av_daemon::update::read_channel(&db) == UpdateChannel::Beta, UpdateChannel::BETA_SUPPORTED);
        choose(&db, Channel::Stable, None).unwrap();
        assert_eq!(av_daemon::update::read_channel(&db), UpdateChannel::Stable);
    }

    #[tokio::test]
    async fn um_daemon_mais_novo_nao_e_reiniciado_na_versao_antiga() {
        let app = axum::Router::new().route("/api/health", axum::routing::get(|| async { axum::Json(serde_json::json!({ "version": "99.0.0-beta.1" })) }));
        let (client, server) = crate::client::tests::mock_client(app).await;
        // Reiniciar daria erro: o executável não existe.
        daemon_step(&client, "127.0.0.1:1", Path::new("/nao/existe/av"), CURRENT, true).await.unwrap();
        assert!(daemon_step(&client, "127.0.0.1:1", Path::new("/nao/existe/av"), "100.0.0", true).await.is_err());
        server.abort();
    }
}
