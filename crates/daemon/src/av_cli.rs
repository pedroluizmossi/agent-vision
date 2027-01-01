//! O executável `av` que as CLIs abrem (`av mcp`), quando quem roda o daemon é o app (ADR 0119).
//!
//! - **O app traz o `av` ao lado do executável dele, e ninguém o abre dali.** Na subida, o daemon mantém uma cópia em `<dados>/bin`
//!   ([`keep_bundled`]), e é ela que as CLIs registram. No Windows, um `av mcp` aberto travaria o arquivo que o instalador precisa
//!   trocar; no AppImage, a pasta do app muda a cada abertura.
//! - O caminho da cópia nunca muda, e a versão dela é a deste daemon: atualizar o app não pede para ligar as CLIs de novo.
//! - **Sem o `av` do app** (compilado à mão, ou apagado), o usuário pode pedir o da release **desta** versão ([`install_job`]), que vai
//!   para `~/.local/bin`. Vale a assinatura, como no `av update` (`av_core::update`), e nada é baixado sem o clique.
//! - **Um binário só toma o lugar do outro depois de rodar** (`--version`): um que não abre neste sistema não substitui o que funciona.
//! - A troca é um `rename` na mesma pasta. No Windows o executável em uso não pode ser apagado, mas pode mudar de nome: o antigo vira
//!   `av.exe.old`, que a troca seguinte apaga.

use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context, bail};
use av_core::cli_link::{AV_FILE, av_binary, set_kept_av, user_av};
use av_core::jobs::JobSpec;
use av_core::update::{MAX_PACKAGE_BYTES, own_manifest_url, url_override, verify};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::json;

use crate::AppState;
use crate::routes::{error, jobs::accepted};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const INSTALL_JOB: &str = "av.install";
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Mantém em dia a cópia do `av` que veio com o app, ao lado do banco `db`. Com o daemon aberto pelo próprio `av`, ou sem um no
/// pacote, não faz nada. A falha só vai para o log: a cópia anterior, se houver, continua valendo.
pub(crate) fn keep_bundled(db: &Path) {
    let Some(target) = crate::token::sibling(db, "bin").map(|dir| dir.join(AV_FILE)) else { return };
    let Some(exe) = std::env::current_exe().ok().filter(|exe| exe.file_stem().is_some_and(|name| name != "av")) else { return };
    let Some(bundled) = beside(&exe) else { return };
    if let Err(e) = keep(&bundled, &target, VERSION) {
        tracing::warn!("não deu para copiar o av do app para {}: {e:#}", target.display());
    }
    if target.is_file() {
        set_kept_av(target);
    }
}

/// O `av` que veio com o app `exe`. No AppImage, o que fica ao lado é um lançador (`sharun`), que procura o programa pelo próprio
/// nome e só funciona na pasta dele: vale o de verdade, em `shared/bin`.
fn beside(exe: &Path) -> Option<PathBuf> {
    let unpacked = exe.parent()?.parent().map(|root| root.join("shared/bin").join(AV_FILE));
    unpacked.into_iter().chain([exe.with_file_name(AV_FILE)]).find(|av| av.is_file())
}

/// Copia `bundled` para `target`, se ele mudou desde a última cópia.
fn keep(bundled: &Path, target: &Path, version: &str) -> anyhow::Result<()> {
    let meta = std::fs::metadata(bundled)?;
    let modified = meta.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let stamp = format!("{version} {} {modified}", meta.len());
    let stamp_file = target.with_file_name("av.stamp");
    if target.is_file() && std::fs::read_to_string(&stamp_file).is_ok_and(|known| known == stamp) {
        return Ok(());
    }
    place(&std::fs::read(bundled)?, target, version)?;
    std::fs::write(stamp_file, stamp)?;
    Ok(())
}

/// `POST /api/hub/av`: baixa o `av` desta versão, num job.
pub(crate) async fn install_job(State(s): State<AppState>) -> Response {
    if let Some(av) = av_binary() {
        return error(StatusCode::CONFLICT, &format!("o av já está em {}", av.display()));
    }
    let Some(url) = own_manifest_url(url_override().as_deref(), VERSION) else {
        return error(StatusCode::BAD_REQUEST, "os downloads de versão estão desligados (AV_UPDATE_URL=0)");
    };
    let Some(exe) = user_av() else {
        return error(StatusCode::BAD_REQUEST, "o daemon não sabe onde fica a pasta do usuário");
    };
    accepted(s.manager.start_job(JobSpec::new(INSTALL_JOB, ""), move |job| async move {
        let progress = move |done: usize, total: Option<u64>| {
            if let Some(total) = total.filter(|total| *total > 0) {
                job.progress((done as u64 * 100 / total) as u32, 100, None);
            }
        };
        download(&url, &exe, VERSION, progress).await.map_err(|e| av_core::ManagerError::Invalid(format!("{e:#}")))?;
        tracing::info!("av {VERSION} instalado em {}", exe.display());
        Ok(Some(json!({ "path": exe })))
    }))
}

/// Baixa o `av` da versão `version`, confere a assinatura e o põe em `exe`.
async fn download(url: &str, exe: &Path, version: &str, progress: impl FnMut(usize, Option<u64>)) -> anyhow::Result<()> {
    let manifest = crate::update::fetch_manifest(url).await?;
    if manifest.version.to_string() != version {
        bail!("o endereço de atualização só oferece a versão {}, e este daemon é da {version}", manifest.version);
    }
    let package = manifest.cli_package()?;
    let bytes = crate::update::fetch(&package.url, MAX_PACKAGE_BYTES, DOWNLOAD_TIMEOUT, progress).await.context("não deu para baixar o av")?;
    verify(&bytes, &package.signature, &manifest.version, &format!("av-v{version}-"))?;
    let (exe, version) = (exe.to_owned(), version.to_owned());
    tokio::task::spawn_blocking(move || install(&exe, &bytes, &version)).await?
}

/// Põe o `av` do pacote da release em `exe`, no lugar do que houver.
pub fn install(exe: &Path, package: &[u8], version: &str) -> anyhow::Result<()> {
    place(&binary(package)?, exe, version)
}

/// Põe `binary` em `exe`, depois de conferir que ele roda e é da versão `version`.
fn place(binary: &[u8], exe: &Path, version: &str) -> anyhow::Result<()> {
    let dir = exe.parent().context("o executável do av não tem pasta")?;
    let denied = || format!("sem permissão para gravar em {}", dir.display());
    std::fs::create_dir_all(dir).with_context(denied)?;
    let fresh = Fresh(dir.join(format!(".av-{version}-{}{}", std::process::id(), std::env::consts::EXE_SUFFIX)));
    std::fs::write(&fresh.0, binary).with_context(denied)?;
    #[cfg(unix)]
    std::fs::set_permissions(&fresh.0, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    let out = ask_version(&fresh.0).context("o av novo não abre neste sistema")?;
    let said = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() || said.split_whitespace().last() != Some(version) {
        bail!("o av novo não roda neste sistema, e nada foi trocado: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    replace(&fresh.0, exe).with_context(denied)
}

fn ask_version(exe: &Path) -> std::io::Result<std::process::Output> {
    let mut command = std::process::Command::new(exe);
    command.arg("--version").stdin(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
    let mut attempt = 0;
    loop {
        match command.output() {
            // Um processo que outra thread abriu neste instante ainda segura o arquivo recém-gravado (só no Unix).
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && attempt < 5 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(10 << attempt));
            }
            result => return result,
        }
    }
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
    if !exe.exists() {
        return std::fs::rename(fresh, exe);
    }
    // Os de trocas anteriores; o que ainda está aberto não sai, e o nome dele continua ocupado.
    let old = |n: u32| exe.with_extension(if n == 0 { "exe.old".to_owned() } else { format!("exe.{n}.old") });
    let free = (0..100).map(old).filter(|path| !path.exists() || std::fs::remove_file(path).is_ok()).collect::<Vec<_>>();
    let old = free.into_iter().next().ok_or_else(|| std::io::Error::other("há versões antigas demais do av abertas"))?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, routing::get};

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

    /// O pacote vem de um servidor local: outra versão, ou uma assinatura que não é da chave das releases, não grava nada.
    #[tokio::test]
    async fn so_instala_o_av_desta_versao_e_assinado() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let platform = format!("cli-{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        let manifest = json!({ "version": "9.9.9", "platforms": { platform: { "url": format!("http://{addr}/av"), "signature": "bGl4bw==" } } }).to_string();
        let app = Router::new().route("/latest.json", get(move || async move { manifest })).route("/av", get(|| async { "pacote" }));
        tokio::spawn(async move { axum::serve(listener, app).await });
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("bin").join(AV_FILE);
        let url = format!("http://{addr}/latest.json");
        let other = download(&url, &exe, "9.9.8", |_, _| {}).await.unwrap_err().to_string();
        assert!(other.contains("9.9.9") && other.contains("9.9.8"), "{other}");
        let unsigned = download(&url, &exe, "9.9.9", |_, _| {}).await.unwrap_err().to_string();
        assert!(unsigned.contains("assinatura"), "{unsigned}");
        assert!(!dir.path().join("bin").exists());
    }

    /// Um `av mcp` aberto não impede a troca, e o antigo sai na seguinte, depois de fechar.
    #[cfg(windows)]
    #[test]
    fn troca_o_av_em_uso_no_windows() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("av.exe");
        let ping = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/ping.exe");
        let swap = |content: &str| {
            let fresh = dir.path().join("novo.exe");
            std::fs::write(&fresh, content).unwrap();
            replace(&fresh, &exe).unwrap();
            assert_eq!(std::fs::read_to_string(&exe).unwrap(), content);
        };
        std::fs::copy(ping, &exe).unwrap();
        let mut open = std::process::Command::new(&exe).args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        swap("dois");
        swap("três");
        assert!(open.try_wait().unwrap().is_none(), "o processo aberto continua");
        assert!(dir.path().join("av.exe.old").exists() && dir.path().join("av.exe.1.old").exists());
        open.kill().unwrap();
        open.wait().unwrap();
        swap("quatro");
        // Sobra só o que acabou de sair.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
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

    #[cfg(unix)]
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

    /// A pasta do AppImage: em `bin`, todo programa é o mesmo lançador, que procura o de verdade em `shared/bin` pelo próprio nome.
    #[cfg(unix)]
    #[test]
    fn a_copia_do_av_do_appimage_roda_sem_a_pasta_dele() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (app, kept) = (dir.path().join("appimage"), dir.path().join("dados/bin/av"));
        for (file, script) in [("bin/av", "#!/bin/sh\nexec \"$(dirname \"$0\")/../shared/bin/$(basename \"$0\")\" \"$@\"\n"), ("shared/bin/av", "#!/bin/sh\necho av 1.0.0\n")] {
            let file = app.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, script).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(ask_version(&app.join("bin/av")).unwrap().status.success(), "na pasta dele, o lançador funciona");
        keep(&beside(&app.join("bin/agent-vision-app")).unwrap(), &kept, "1.0.0").unwrap();
        std::fs::remove_dir_all(&app).unwrap();
        assert_eq!(ask_version(&kept).unwrap().stdout, b"av 1.0.0\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_copia_do_av_do_app_segue_a_versao_dele() {
        let dir = tempfile::tempdir().unwrap();
        let (bundled, kept) = (dir.path().join("app-av"), dir.path().join("dados/bin/av"));
        std::fs::write(&bundled, "#!/bin/sh\necho av 1.0.0\n").unwrap();
        keep(&bundled, &kept, "1.0.0").unwrap();
        // Sem mudança no app, a cópia não é refeita.
        std::fs::write(&kept, "a mesma").unwrap();
        keep(&bundled, &kept, "1.0.0").unwrap();
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), "a mesma");
        // O app atualizou, mas o `av` dele é de outra versão: fica a cópia que havia.
        assert!(keep(&bundled, &kept, "2.0.0").is_err());
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), "a mesma");
        std::fs::write(&bundled, "#!/bin/sh\necho av 2.0.0\n").unwrap();
        keep(&bundled, &kept, "2.0.0").unwrap();
        assert!(std::fs::read_to_string(&kept).unwrap().contains("2.0.0"));
    }
}
