//! Sandbox no Linux com bubblewrap (`bwrap`).
//!
//! O que entra no sandbox, e por quê:
//!
//! - **Namespaces:** usuário, PID, IPC, UTS e cgroup (`--unshare-cgroup-try`: kernels sem cgroup
//!   namespace seguem sem ele); rede só quando a spec não pede rede (`--unshare-net` deixa só um
//!   loopback vazio, então nem `127.0.0.1` do host é alcançável). Com bwrap 0.8 ou mais novo,
//!   `--disable-userns` impede o plugin de criar user namespaces aninhados (menos superfície do kernel).
//! - **`--die-with-parent` e `--new-session`:** morre junto com o bwrap; sessão própria (contra
//!   `TIOCSTI` no terminal do daemon). Por causa do `setsid`, sinal no grupo do bwrap não chega aos de
//!   dentro: o encerramento é pelo bwrap (ver `stop` em `mod.rs`).
//! - **`--cap-drop ALL`**, `--clearenv` e `--setenv` só com `PATH` mínimo, `HOME` = `data_dir`,
//!   `TMPDIR` = `/tmp` e as variáveis da spec.
//! - **Sistema só leitura:** `/usr` e `/bin`, `/sbin`, `/lib*` como bind (pasta de verdade) ou link
//!   (usr mesclado, como Arch, Fedora e Debian recentes), conforme existirem na máquina.
//! - **`/proc` novo** (do namespace de PID), **`/dev` mínimo** (null, zero, random, urandom, tty, pts,
//!   shm) e **`tmpfs` em `/tmp`**.
//! - **De `/etc`, sempre:** `ld.so.cache` (sem ele o carregador não acha bibliotecas fora dos caminhos
//!   padrão, como `/usr/lib/x86_64-linux-gnu` do Debian), `localtime` (hora certa nos logs) e
//!   `alternatives` (no Debian, `/usr/bin/node` e afins são links que passam por ali). **Com rede:**
//!   `resolv.conf`, `hosts`, `nsswitch.conf`, `host.conf` e `gai.conf` (resolver nomes) e `ssl`,
//!   `ca-certificates`, `pki` e `crypto-policies` (validar TLS: certificados públicos e a configuração
//!   do OpenSSL). **Não entram `passwd` e `group`:** listam os usuários da máquina e as pastas de cada
//!   um; os interpretadores comuns usam `HOME` e funcionam sem achar o próprio usuário (`whoami`
//!   falha). O resto de `/etc` (inclusive `shadow`, configurações de serviços e de rede) fica de fora.
//! - **Pastas do plugin:** `plugin_dir` só leitura e `data_dir` gravável, no mesmo caminho de fora, com
//!   `--chdir` em `data_dir`. Nada do `HOME` real: quando as pastas ficam dentro dele, o bwrap cria só as
//!   pastas intermediárias, vazias.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Availability, Checked, PROBE_TIMEOUT, Plan, ProbeDirs, Unavailable, run_with_timeout};

/// Pastas do sistema que o sandbox monta só para leitura, se existirem.
const SYSTEM_DIRS: &[&str] = &["/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", "/libx32"];

/// O que entra de `/etc` sempre.
const ETC_BASE: &[&str] = &["/etc/ld.so.cache", "/etc/localtime", "/etc/alternatives"];

/// O que entra de `/etc` só com rede: resolver nomes e validar TLS.
const ETC_NETWORK: &[&str] = &[
    "/etc/resolv.conf",
    "/etc/hosts",
    "/etc/nsswitch.conf",
    "/etc/host.conf",
    "/etc/gai.conf",
    "/etc/ssl",
    "/etc/ca-certificates",
    "/etc/pki",
    "/etc/crypto-policies",
];

/// `PATH` dentro do sandbox.
const PATH: &str = "/usr/local/bin:/usr/bin:/bin";

/// Uma pasta do sistema: montada como está ou recriada como link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SysMount {
    Bind(PathBuf),
    Link { path: PathBuf, target: PathBuf },
}

/// O que existe nesta máquina para montar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Layout {
    pub system: Vec<SysMount>,
    pub etc: Vec<PathBuf>,
    pub etc_network: Vec<PathBuf>,
}

impl Layout {
    /// Olha o disco: cada distro organiza `/bin` e `/lib*` de um jeito.
    pub fn detect() -> Self {
        let mut system = Vec::new();
        for dir in SYSTEM_DIRS {
            let path = Path::new(dir);
            let Ok(meta) = path.symlink_metadata() else { continue };
            if meta.file_type().is_symlink() {
                if let Ok(target) = std::fs::read_link(path) {
                    system.push(SysMount::Link { path: path.to_owned(), target });
                }
            } else if meta.is_dir() {
                system.push(SysMount::Bind(path.to_owned()));
            }
        }
        // `exists` segue links: `/etc/resolv.conf` costuma apontar para `/run`, e o bind monta o alvo.
        let existing = |list: &[&str]| list.iter().map(PathBuf::from).filter(|p| p.exists()).collect();
        Self { system, etc: existing(ETC_BASE), etc_network: existing(ETC_NETWORK) }
    }

    /// Pastas do sistema montadas de verdade, de onde o interpretador pode vir.
    pub fn exec_roots(&self) -> Vec<PathBuf> {
        self.system
            .iter()
            .filter_map(|m| match m {
                SysMount::Bind(p) => Some(p.clone()),
                SysMount::Link { .. } => None,
            })
            .collect()
    }
}

/// O que a versão do bwrap aceita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Features {
    pub disable_userns: bool,
}

impl Features {
    /// A partir da saída de `bwrap --version` (`bubblewrap 0.13.0`).
    pub fn from_version(version: &str) -> Self {
        let numbers: Vec<u32> = version
            .split_whitespace()
            .last()
            .unwrap_or("")
            .split('.')
            .map_while(|n| n.parse().ok())
            .collect();
        let at_least = |major: u32, minor: u32| match numbers.as_slice() {
            [a, b, ..] => (*a, *b) >= (major, minor),
            _ => false,
        };
        Self { disable_userns: at_least(0, 8) }
    }
}

/// O argv do bwrap para a spec (função pura).
pub(crate) fn plan(spec: &Checked, tool: &Path, layout: &Layout, features: Features) -> Plan {
    let mut args: Vec<OsString> = Vec::new();
    let mut push = |items: &[&dyn AsRef<std::ffi::OsStr>]| {
        args.extend(items.iter().map(|i| i.as_ref().to_owned()));
    };
    push(&[&"--unshare-user", &"--unshare-pid", &"--unshare-ipc", &"--unshare-uts", &"--unshare-cgroup-try"]);
    if !spec.network {
        push(&[&"--unshare-net"]);
    }
    if features.disable_userns {
        push(&[&"--disable-userns"]);
    }
    push(&[&"--die-with-parent", &"--new-session", &"--cap-drop", &"ALL"]);

    // O bwrap já abre com o ambiente vazio (`Plan::into_command`): sem isto, o plugin herda só os segredos que o daemon puser ali.
    if !spec.secret_env {
        push(&[&"--clearenv"]);
    }
    push(&[&"--setenv", &"PATH", &PATH]);
    push(&[&"--setenv", &"HOME", &spec.data_dir]);
    push(&[&"--setenv", &"TMPDIR", &"/tmp"]);
    for (key, value) in &spec.env {
        push(&[&"--setenv", key, value]);
    }

    for mount in &layout.system {
        match mount {
            SysMount::Bind(path) => push(&[&"--ro-bind", path, path]),
            SysMount::Link { path, target } => push(&[&"--symlink", target, path]),
        }
    }
    push(&[&"--proc", &"/proc", &"--dev", &"/dev", &"--tmpfs", &"/tmp"]);
    let etc = layout.etc.iter().chain(spec.network.then_some(&layout.etc_network).into_iter().flatten());
    for path in etc {
        push(&[&"--ro-bind", path, path]);
    }
    // Depois do `/tmp` (as pastas podem estar lá) e `data` depois da pasta do plugin, que a contém.
    push(&[&"--ro-bind", &spec.plugin_dir, &spec.plugin_dir]);
    push(&[&"--bind", &spec.data_dir, &spec.data_dir]);
    push(&[&"--chdir", &spec.data_dir]);

    push(&[&"--"]);
    args.extend(spec.command.iter().map(OsString::from));
    Plan { program: tool.to_owned(), args, env: Vec::new(), cwd: PathBuf::from("/") }
}

/// Acha o bwrap (`AV_BWRAP_BIN` ou o `PATH`) e roda um teste real com as mesmas opções de um plugin.
pub(crate) fn probe() -> Availability {
    let missing = |reason: String| Availability::Unavailable { kind: Unavailable::Missing, reason };
    let unavailable = |reason: String| Availability::Unavailable { kind: Unavailable::Broken, reason };
    let tool = match std::env::var("AV_BWRAP_BIN").ok().filter(|v| !v.trim().is_empty()) {
        Some(bin) => match which::which(bin.trim()) {
            Ok(path) => path,
            Err(_) => return missing(format!("AV_BWRAP_BIN={bin} não foi encontrado")),
        },
        None => match which::which("bwrap") {
            Ok(path) => path,
            Err(_) => {
                return missing(
                    "o bubblewrap (bwrap) não está instalado; instale o pacote `bubblewrap` da sua distro".into(),
                );
            }
        },
    };
    let version = match run_with_timeout(std::process::Command::new(&tool).arg("--version"), PROBE_TIMEOUT) {
        Ok(out) => out.trim().to_owned(),
        Err(e) => return unavailable(format!("{} --version falhou: {e}", tool.display())),
    };
    let dirs = match ProbeDirs::create() {
        Ok(dirs) => dirs,
        Err(e) => return unavailable(format!("não consegui criar a pasta do teste do sandbox: {e}")),
    };
    let spec = dirs.spec(vec!["/bin/sh".into(), "-c".into(), "echo ok".into()]);
    let plan = plan(&spec, &tool, &Layout::detect(), Features::from_version(&version));
    match plan.run_probe(PROBE_TIMEOUT) {
        Ok(out) if out.trim() == "ok" => Availability::Ready { tool, version },
        Ok(out) => unavailable(format!("o teste do bubblewrap devolveu {out:?} em vez de \"ok\"")),
        Err(e) => unavailable(format!(
            "o bubblewrap não conseguiu criar o sandbox: {e}. Se o kernel bloqueia user namespaces sem \
             privilégio (AppArmor do Ubuntu 24.04+ ou `kernel.unprivileged_userns_clone=0`), libere com \
             `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0` (ou um perfil do AppArmor \
             para o bwrap) e reinicie o daemon"
        )),
    }
}

/// O init do namespace de PID: o único filho do bwrap de fora.
pub(crate) fn namespace_init(bwrap: u32) -> Option<u32> {
    let children = std::fs::read_to_string(format!("/proc/{bwrap}/task/{bwrap}/children")).ok()?;
    children.split_whitespace().next()?.parse().ok()
}

/// Espera o processo `pid` acabar (sumir ou virar zumbi), até `limit`. O init de um namespace de PID
/// só termina de sair depois que o kernel matou todos os processos do namespace.
pub(crate) async fn wait_gone(pid: u32, limit: Duration) {
    let deadline = tokio::time::Instant::now() + limit;
    loop {
        let state = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|s| s.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().next().map(str::to_owned)));
        if state.as_deref().is_none_or(|s| s == "Z" || s == "X") || tokio::time::Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
