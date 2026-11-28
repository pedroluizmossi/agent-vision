//! Sandbox no macOS com `sandbox-exec` e um perfil SBPL gerado (`deny default`).
//!
//! **Não roda nas máquinas de desenvolvimento** (Linux): só o CI de macOS (job `sandbox-macos`) roda os
//! testes de integração. A geração do perfil é pura e testada em qualquer plataforma. Uma permissão que
//! falte para o processo iniciar não dá erro legível: o dyld aborta o filho (SIGABRT, sem stderr) e o
//! motivo só aparece no log do sistema (`log show --predicate 'eventMessage CONTAINS "Sandbox:"'`).
//!
//! O perfil é explícito: não importa `system.sb` nem `bsd.sb`, que funcionam mas liberam bem mais
//! (`mach-lookup` de qualquer serviço XPC, `syscall*`, `mach-register`, leitura de `/Library/Apple`,
//! `/usr/share` etc.).
//!
//! O perfil libera:
//!
//! - `process-fork` e `process-exec`; sinais e informações de processo só dentro do mesmo sandbox
//!   (`target same-sandbox`: o plugin e o que ele abriu); `sysctl-read` (a libc consulta);
//!   `file-read-metadata` em tudo (programas fazem `stat` nos caminhos; nome, tamanho e datas ficam
//!   visíveis, o conteúdo e a listagem de pastas não); `file-read-data` só da raiz `/` (o dyld lê a raiz
//!   ao iniciar qualquer processo e, sem isso, aborta com SIGABRT antes do `main`; com isso, a listagem
//!   da raiz fica visível, e a de nenhuma outra pasta).
//! - Leitura (e mapear código) do sistema: `/usr`, `/bin`, `/sbin`, `/System` (inclui o dyld shared
//!   cache em `/System/Volumes/Preboot/Cryptexes`), `/private/var/db/dyld`, `/private/var/db/timezone`,
//!   `/private/var/select` (o `/bin/sh` escolhe o shell por ali) e `/private/etc/localtime`; leitura de
//!   `/dev/null`, `/dev/zero`, `/dev/random` e `/dev/urandom`, escrita só em `/dev/null`.
//! - Leitura (e mapear código) de `plugin_dir`; leitura e escrita de `data_dir` e de um temporário
//!   próprio (`TMPDIR`), criado em `$TMPDIR/av-sandbox-<uuid>` do daemon e limpo pelo sistema.
//! - Com rede: `network*`, `system-socket`, os serviços de DNS, configuração de rede e validação de
//!   certificados (`mach-lookup`), e `/private/etc/hosts`, `resolv.conf` e `ssl`. Sem rede, `deny
//!   network*` explícito, que vale também para `localhost` e sockets Unix.
//!
//! Caminhos vão canônicos (`/tmp` é link para `/private/tmp`, `/var` para `/private/var`): o kernel
//! confere o caminho resolvido. Aspas e barras invertidas são escapadas; caracteres de controle fazem o
//! perfil ser recusado.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};

use super::{Availability, Checked, PROBE_TIMEOUT, Plan, ProbeDirs, run_with_timeout};

/// A ferramenta, sempre no mesmo lugar.
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// `PATH` dentro do sandbox.
const PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// De onde o interpretador pode vir (além da pasta do plugin). `/usr` inclui `/usr/local` (Homebrew
/// no Intel); `/opt/homebrew` (Apple Silicon) não é do sistema.
pub(crate) const SYSTEM_EXEC_ROOTS: &[&str] = &["/usr", "/bin", "/sbin", "/System"];

/// Leitura e mapear código: o necessário para um binário comum e o `/bin/sh` rodarem.
const SYSTEM_READ: &[&str] = &[
    "/usr",
    "/bin",
    "/sbin",
    "/System",
    "/private/var/db/dyld",
    "/private/var/db/timezone",
    "/private/var/select",
];

const SYSTEM_READ_FILES: &[&str] = &["/private/etc/localtime"];

const DEVICES_READ: &[&str] = &["/dev/null", "/dev/zero", "/dev/random", "/dev/urandom"];

/// Com rede: resolver nomes e validar TLS.
const NETWORK_READ: &[&str] = &["/private/etc/hosts", "/private/etc/resolv.conf", "/private/var/run/resolv.conf"];
const NETWORK_READ_DIRS: &[&str] = &["/private/etc/ssl"];
const NETWORK_SERVICES: &[&str] = &[
    "com.apple.dnssd.service",
    "com.apple.SystemConfiguration.configd",
    "com.apple.SystemConfiguration.DNSConfiguration",
    "com.apple.networkd",
    "com.apple.trustd",
    "com.apple.trustd.agent",
    "com.apple.SecurityServer",
    "com.apple.ocspd",
];

/// Uma string SBPL entre aspas, com `\` e `"` escapados. Recusa caracteres de controle.
fn quote(text: &str) -> anyhow::Result<String> {
    if text.chars().any(char::is_control) {
        bail!("caminho com caractere de controle não entra no perfil do sandbox: {text:?}");
    }
    Ok(format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")))
}

fn quote_path(path: &Path) -> anyhow::Result<String> {
    quote(path.to_str().with_context(|| format!("caminho que não é UTF-8: {}", path.display()))?)
}

fn filters(kind: &str, paths: &[&str]) -> anyhow::Result<String> {
    let parts: anyhow::Result<Vec<String>> = paths.iter().map(|p| Ok(format!("({kind} {})", quote(p)?))).collect();
    Ok(parts?.join(" "))
}

/// O perfil SBPL para a spec (função pura). `tmp` é o temporário próprio, já canônico.
pub(crate) fn profile(spec: &Checked, tmp: &Path) -> anyhow::Result<String> {
    let plugin = quote_path(&spec.plugin_dir)?;
    let data = quote_path(&spec.data_dir)?;
    let tmp = quote_path(tmp)?;
    let mut p = String::from("(version 1)\n(deny default)\n");
    p.push_str("(allow process-fork)\n(allow process-exec)\n");
    p.push_str("(allow signal (target same-sandbox))\n(allow process-info* (target same-sandbox))\n");
    p.push_str("(allow sysctl-read)\n(allow file-read-metadata)\n");
    // O dyld lê a raiz ao iniciar qualquer processo; sem isso o filho aborta (SIGABRT) antes do `main`.
    p.push_str("(allow file-read-data (literal \"/\"))\n");
    p.push_str(&format!(
        "(allow file-read* file-map-executable {} {})\n",
        filters("subpath", SYSTEM_READ)?,
        filters("literal", SYSTEM_READ_FILES)?
    ));
    p.push_str(&format!("(allow file-read* {})\n", filters("literal", DEVICES_READ)?));
    p.push_str("(allow file-write-data (literal \"/dev/null\"))\n");
    p.push_str(&format!("(allow file-read* file-map-executable (subpath {plugin}))\n"));
    p.push_str(&format!("(allow file-read* file-write* (subpath {data}) (subpath {tmp}))\n"));
    if spec.network {
        p.push_str("(allow network*)\n(allow system-socket)\n");
        let names: Vec<String> = NETWORK_SERVICES.iter().map(|n| format!("(global-name \"{n}\")")).collect();
        p.push_str(&format!("(allow mach-lookup {})\n", names.join(" ")));
        p.push_str(&format!(
            "(allow file-read* {} {})\n",
            filters("literal", NETWORK_READ)?,
            filters("subpath", NETWORK_READ_DIRS)?
        ));
    } else {
        p.push_str("(deny network*)\n");
    }
    Ok(p)
}

/// O argv do `sandbox-exec` e o ambiente (função pura).
pub(crate) fn plan(spec: &Checked, tool: &Path, tmp: &Path) -> anyhow::Result<Plan> {
    let mut args: Vec<OsString> = vec!["-p".into(), profile(spec, tmp)?.into()];
    args.extend(spec.command.iter().map(OsString::from));
    let mut env = vec![
        ("PATH".to_owned(), PATH.to_owned()),
        ("HOME".to_owned(), spec.data_dir.display().to_string()),
        ("TMPDIR".to_owned(), tmp.display().to_string()),
    ];
    env.extend(spec.env.iter().cloned());
    Ok(Plan { program: tool.to_owned(), args, env, cwd: spec.data_dir.clone() })
}

/// Cria o temporário próprio e monta o plano.
pub(crate) fn build(spec: &Checked, tool: &Path) -> anyhow::Result<Plan> {
    let tmp = private_tmp()?;
    plan(spec, tool, &tmp)
}

/// `$TMPDIR/av-sandbox-<uuid>` do daemon, só do usuário, canônico.
fn private_tmp() -> anyhow::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("av-sandbox-{}", uuid::Uuid::new_v4()));
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir).with_context(|| format!("não consegui criar {}", dir.display()))?;
    Ok(dir.canonicalize()?)
}

/// Confere o `sandbox-exec` e roda um teste real com o mesmo perfil de um plugin.
pub(crate) fn probe() -> Availability {
    let unavailable = |reason: String| Availability::Unavailable { reason };
    let tool = PathBuf::from(SANDBOX_EXEC);
    if !tool.exists() {
        return unavailable(format!("{SANDBOX_EXEC} não existe neste macOS"));
    }
    let version = run_with_timeout(std::process::Command::new("/usr/bin/sw_vers").arg("-productVersion"), PROBE_TIMEOUT)
        .map(|v| format!("macOS {}", v.trim()))
        .unwrap_or_else(|_| "macOS (versão desconhecida)".into());
    let dirs = match ProbeDirs::create() {
        Ok(dirs) => dirs,
        Err(e) => return unavailable(format!("não consegui criar a pasta do teste do sandbox: {e}")),
    };
    let spec = dirs.spec(vec!["/bin/sh".into(), "-c".into(), "echo ok".into()]);
    let plan = match build(&spec, &tool) {
        Ok(plan) => plan,
        Err(e) => return unavailable(format!("não consegui montar o perfil do sandbox: {e:#}")),
    };
    let result = plan.run_probe(PROBE_TIMEOUT);
    if let Some(tmp) = plan.env.iter().find(|(k, _)| k == "TMPDIR") {
        let _ = std::fs::remove_dir_all(&tmp.1);
    }
    match result {
        Ok(out) if out.trim() == "ok" => Availability::Ready { tool, version },
        Ok(out) => unavailable(format!("o teste do sandbox-exec devolveu {out:?} em vez de \"ok\"")),
        Err(e) => unavailable(format!("o sandbox-exec não conseguiu rodar o teste: {e}")),
    }
}
