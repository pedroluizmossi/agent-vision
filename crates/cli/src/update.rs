//! `av update` (ADR 0062): troca o próprio `av` pela versão mais recente. A regra da assinatura está em `av_core::update`.
//!
//! - **O binário novo só entra depois de a assinatura conferir e de ele rodar** (`--version`): um que não abre neste sistema
//!   não toma o lugar do que funciona.
//! - A troca é um `rename` na mesma pasta. No Windows o executável em uso não pode ser apagado, mas pode mudar de nome: o antigo
//!   vira `av.exe.old`, que a atualização seguinte apaga.
//! - **O daemon só reinicia com `--restart`**, porque isso encerra as tarefas em andamento.

use std::path::{Path, PathBuf};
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
        Channel::Beta if !UpdateChannel::BETA_SUPPORTED => bail!("o canal beta só existe para Linux x86_64"),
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
    tokio::task::spawn_blocking(move || install(&exe_new, &bytes, &wanted)).await??;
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

/// Põe o `av` do pacote no lugar de `exe`.
fn install(exe: &Path, package: &[u8], version: &str) -> anyhow::Result<()> {
    let dir = exe.parent().context("o executável do av não tem pasta")?;
    let denied = || format!("sem permissão para gravar em {}: atualize pelo mesmo meio com que instalou o av", dir.display());
    let fresh = Fresh(dir.join(format!(".av-{version}-{}{}", std::process::id(), std::env::consts::EXE_SUFFIX)));
    std::fs::write(&fresh.0, binary(package)?).with_context(denied)?;
    #[cfg(unix)]
    std::fs::set_permissions(&fresh.0, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    let out = std::process::Command::new(&fresh.0).arg("--version").output().context("a versão nova não abre neste sistema")?;
    let said = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() || said.split_whitespace().last() != Some(version) {
        bail!("a versão nova não roda neste sistema; a atual ficou como estava: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    replace(&fresh.0, exe).with_context(denied)
}

/// O arquivo novo antes de tomar o lugar do atual: some se algo der errado.
struct Fresh(PathBuf);

impl Drop for Fresh {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(unix)]
fn replace(fresh: &Path, exe: &Path) -> std::io::Result<()> {
    std::fs::rename(fresh, exe)
}

#[cfg(windows)]
fn replace(fresh: &Path, exe: &Path) -> std::io::Result<()> {
    let old = exe.with_extension("exe.old");
    // De uma atualização anterior; se ainda houver um `av` dela aberto, sai um nome livre.
    let old = if old.exists() && std::fs::remove_file(&old).is_err() { exe.with_extension(format!("exe.{}.old", std::process::id())) } else { old };
    std::fs::rename(exe, &old)?;
    std::fs::rename(fresh, exe).inspect_err(|_| {
        let _ = std::fs::rename(&old, exe);
    })
}

/// O `av` dentro do pacote (`av-vX.Y.Z-<alvo>/av`), lido para a memória: nada é extraído pelo caminho que vem nele.
#[cfg(unix)]
fn binary(package: &[u8]) -> anyhow::Result<Vec<u8>> {
    use std::io::Read;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(package));
    for entry in archive.entries()? {
        let entry = entry?;
        if entry.header().entry_type().is_file() && entry.path()?.file_name().is_some_and(|n| n == "av") {
            return capped(entry.take(MAX_PACKAGE_BYTES as u64 + 1));
        }
    }
    bail!("o pacote não traz o av")
}

#[cfg(windows)]
use binary_from_zip as binary;

/// O pacote do Windows. Compila também nos testes do Linux, para um erro aqui não aparecer só na release.
#[cfg(any(windows, test))]
fn binary_from_zip(package: &[u8]) -> anyhow::Result<Vec<u8>> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package))?;
    let name = archive
        .file_names()
        .filter_map(Result::ok)
        .find(|n| n.rsplit(['/', '\\']).next() == Some("av.exe"))
        .map(|n| n.into_owned())
        .context("o pacote não traz o av.exe")?;
    capped(archive.by_name(&name)?.take(MAX_PACKAGE_BYTES as u64 + 1))
}

fn capped(mut from: impl std::io::Read) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    from.read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PACKAGE_BYTES {
        bail!("o av do pacote é grande demais");
    }
    Ok(bytes)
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

    #[test]
    fn acha_o_av_exe_no_pacote_do_windows() {
        use std::io::Write;
        let zip = |files: &[(&str, &str)]| {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for (name, data) in files {
                zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(data.as_bytes()).unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        let package = zip(&[("av-v9.9.9-x/README.md", "leia"), ("av-v9.9.9-x/av.exe", "binario")]);
        assert_eq!(binary_from_zip(&package).unwrap(), b"binario");
        assert!(binary_from_zip(&zip(&[("av-v9.9.9-x/README.md", "leia")])).is_err());
    }

    fn package(script: &str) -> Vec<u8> {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (name, data) in [("av-v9.9.9-x/README.md", "leia"), ("av-v9.9.9-x/av", script)] {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, name, data.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn so_troca_por_um_av_que_roda_e_diz_a_versao_certa() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("av");
        std::fs::write(&exe, "antigo").unwrap();
        for broken in ["#!/bin/sh\necho av 1.0.0\n", "#!/bin/sh\nexit 1\n", "lixo"] {
            assert!(install(&exe, &package(broken), "9.9.9").is_err(), "{broken}");
            assert_eq!(std::fs::read_to_string(&exe).unwrap(), "antigo");
        }
        let good = "#!/bin/sh\necho av 9.9.9\n";
        install(&exe, &package(good), "9.9.9").unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), good);
        // Nada sobra na pasta.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(install(&exe, b"nada", "9.9.9").is_err());
    }
}
