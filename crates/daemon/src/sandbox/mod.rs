//! Execução dos plugins (ADR 0011). Linux exige bubblewrap. No Windows o hospedeiro
//! pode abrir um plugin aprovado por conteúdo e com consentimento explícito para
//! execução sem isolamento. O teste de desenvolvimento continua exigindo sandbox.
//!
//! Regras do sandbox Linux:
//!
//! - **O que o plugin vê:** a pasta dele só para leitura, `data_dir` para leitura e escrita (a única
//!   gravável além de um temporário privado), o sistema só para leitura e as variáveis de
//!   [`SandboxSpec::env`] mais `PATH`, `HOME` (= `data_dir`) e `TMPDIR`. Nada do `HOME` real nem da
//!   pasta de dados do daemon. Rede só com [`SandboxSpec::network`].
//! - **O interpretador** (`command[0]`) tem de ser um binário do sistema ou da pasta do plugin; fora
//!   disso (um node em `~/.nvm`, por exemplo) o `command` recusa com o motivo. [`check_interpreter`]
//!   aplica a mesma regra sem abrir processo (o `av plugin validate` avisa antes de o plugin ficar
//!   bloqueado).
//! - **`plugin_dir` e `data_dir` vão canônicos** (sem links simbólicos no caminho): o sandbox monta e
//!   libera exatamente esses caminhos, e o argv do plugin os cita.
//! - **Encerrar com [`stop`].** No Linux o bwrap faz `setsid` (`--new-session`), então sinal no grupo
//!   dele não alcança quem está dentro; o namespace de PID e o `--die-with-parent` derrubam tudo quando
//!   o bwrap morre.
//! - [`detect`] guarda o resultado na primeira chamada (que roda um teste real e bloqueia por até alguns
//!   segundos; chame fora do runtime assíncrono, com `spawn_blocking`). Instalar a ferramenta depois
//!   pede reiniciar o daemon.
//!
//! A montagem do argv é uma função pura, testada em qualquer plataforma;
//! os testes de integração rodam no sistema da máquina e pulam quando o sandbox não está disponível,
//! menos com `AV_REQUIRE_SANDBOX=1` (o CI), quando viram falha.

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, bail};
use tokio::process::{Child, Command};

/// O que um processo de plugin recebe dentro do sandbox.
#[derive(Debug, Clone)]
pub struct SandboxSpec {
    /// Pasta do plugin, só leitura. Caminho absoluto e canônico.
    pub plugin_dir: PathBuf,
    /// Leitura e escrita; a única pasta gravável além do temporário privado. Vira `HOME` e o
    /// diretório de trabalho. Caminho absoluto e canônico (pode ficar dentro de `plugin_dir`).
    pub data_dir: PathBuf,
    /// argv já resolvido: `command[0]` é o caminho absoluto do executável.
    pub command: Vec<String>,
    pub network: bool,
    /// As únicas variáveis que o plugin recebe (além de `PATH`, `HOME` e `TMPDIR`, que o sandbox
    /// define e que por isso não podem vir aqui).
    pub env: Vec<(String, String)>,
    /// Quem abre o processo ainda vai pôr segredos no ambiente dele (`Command::env`). Por `env` eles iriam nos argumentos do
    /// bwrap, que qualquer processo da máquina lê.
    pub secret_env: bool,
}

/// Se o sandbox funciona nesta máquina.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// A ferramenta existe e o teste real passou.
    Ready { tool: PathBuf, version: String },
    /// Plugins ficam bloqueados; `reason` diz o que fazer e `kind`, por que (para o app separar o sistema
    /// sem sandbox da instalação que falta ou não funciona).
    Unavailable { kind: Unavailable, reason: String },
}

/// Por que o sandbox está indisponível.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unavailable {
    /// Este sistema não tem sandbox de plugins (só o Linux tem).
    Unsupported,
    /// A ferramenta não foi encontrada (`AV_BWRAP_BIN` errado ou o `bwrap` fora do PATH).
    Missing,
    /// A ferramenta existe, mas não funciona (versão, teste real, permissão do kernel).
    Broken,
}

/// Variáveis que o sandbox define e a spec não pode trocar.
const RESERVED_ENV: &[&str] = &["PATH", "HOME", "TMPDIR"];

/// Prazo do teste real do [`detect`].
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Se o sandbox funciona aqui. A primeira chamada roda um teste real (bloqueante); as outras devolvem
/// o mesmo resultado.
pub fn detect() -> Availability {
    static CACHE: OnceLock<Availability> = OnceLock::new();
    CACHE.get_or_init(probe).clone()
}

#[cfg(target_os = "linux")]
fn probe() -> Availability {
    linux::probe()
}

#[cfg(not(target_os = "linux"))]
fn probe() -> Availability {
    Availability::Unavailable {
        kind: Unavailable::Unsupported,
        reason: if cfg!(windows) {
            "Windows sem sandbox. Só plugins com autorização explícita podem rodar com os seus privilégios.".into()
        } else { "não há sandbox de plugins para este sistema (só Linux)".into() },
    }
}

/// Apenas o hospedeiro recebe a aprovação do registro. A ausência de sandbox no
/// Linux nunca permite usar o modo de confiança do Windows.
pub(crate) fn host_command(spec: &SandboxSpec, trusted: bool) -> anyhow::Result<Command> {
    #[cfg(windows)]
    if trusted {
        let exe = Path::new(spec.command.first().context("command vazio")?);
        if !exe.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
            bail!("o modo de confiança do Windows exige um executável .exe");
        }
        let checked = check(spec, &[exe.to_owned()])?;
        let mut cmd = Command::new(exe);
        cmd.args(&checked.command[1..]).current_dir(&checked.data_dir)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .kill_on_drop(true).env_clear()
            .envs(checked.env).env("HOME", &checked.data_dir).env("USERPROFILE", &checked.data_dir)
            .env("TEMP", &checked.data_dir).env("TMP", &checked.data_dir).env("PYTHONUTF8", "1")
            // Sem sandbox a pasta do plugin é gravável: o `__pycache__` do Python mudaria o resumo aprovado.
            .env("PYTHONDONTWRITEBYTECODE", "1");
        for key in ["SystemRoot", "WINDIR", "PATH", "PATHEXT", "ComSpec"] {
            if let Some(value) = std::env::var_os(key) { cmd.env(key, value); }
        }
        return Ok(cmd);
    }
    let _ = trusted;
    command(spec)
}

/// O processo do plugin já dentro do sandbox, com stdin, stdout e stderr em pipe, no próprio grupo de
/// processos e morto se o `Child` for largado. Erro se a spec é inválida ou se o sandbox não está
/// disponível: não há como abrir o processo sem ele.
pub fn command(spec: &SandboxSpec) -> anyhow::Result<Command> {
    let checked = check(spec, &system_roots())?;
    let (tool, version) = match detect() {
        Availability::Ready { tool, version } => (tool, version),
        Availability::Unavailable { reason, .. } => bail!("sandbox indisponível: {reason}"),
    };
    let plan = build_plan(&checked, &tool, &version)?;
    Ok(plan.into_command())
}

#[cfg(target_os = "linux")]
fn build_plan(checked: &Checked, tool: &Path, version: &str) -> anyhow::Result<Plan> {
    Ok(linux::plan(checked, tool, &linux::Layout::detect(), linux::Features::from_version(version)))
}

#[cfg(not(target_os = "linux"))]
fn build_plan(_checked: &Checked, _tool: &Path, _version: &str) -> anyhow::Result<Plan> {
    bail!("não há sandbox de plugins para este sistema")
}

/// Pastas do sistema de onde o interpretador pode vir.
fn system_roots() -> Vec<PathBuf> {
    #[cfg(target_os = "linux")]
    return linux::Layout::detect().exec_roots();
    #[cfg(not(target_os = "linux"))]
    Vec::new()
}

/// Encerra um processo aberto por [`command`] e tudo o que ele abriu, esperando até `grace` antes de
/// forçar. No Linux, `SIGTERM` ao grupo do bwrap (que morre e, com `--die-with-parent`, derruba o init
/// do namespace de PID e com ele todos os processos de dentro), `SIGKILL` depois do prazo, e espera o
/// namespace acabar.
pub async fn stop(child: &mut Child, grace: Duration) {
    #[cfg(target_os = "linux")]
    let init = child.id().and_then(linux::namespace_init);
    av_core::process::terminate(child, grace).await;
    #[cfg(target_os = "linux")]
    if let Some(init) = init {
        linux::wait_gone(init, grace.max(Duration::from_secs(2))).await;
    }
}

/// A spec conferida, com o executável canônico.
#[derive(Debug, Clone)]
pub(crate) struct Checked {
    pub plugin_dir: PathBuf,
    pub data_dir: PathBuf,
    pub command: Vec<String>,
    pub network: bool,
    pub env: Vec<(String, String)>,
    pub secret_env: bool,
}

/// Confere a spec contra o disco: pastas existentes e canônicas, fora do `HOME` inteiro, e o
/// executável dentro da pasta do plugin ou de `roots`.
fn check(spec: &SandboxSpec, roots: &[PathBuf]) -> anyhow::Result<Checked> {
    for (name, dir) in [("plugin_dir", &spec.plugin_dir), ("data_dir", &spec.data_dir)] {
        let canon = dir.canonicalize().with_context(|| format!("{name} {} não existe", dir.display()))?;
        if !canon.is_dir() {
            bail!("{name} {} não é uma pasta", dir.display());
        }
        if &canon != dir {
            bail!("{name} precisa ser o caminho canônico ({} em vez de {})", canon.display(), dir.display());
        }
        if dirs::home_dir().is_some_and(|home| home.starts_with(&canon)) || canon == Path::new("/") {
            bail!("{name} {} não pode conter o HOME nem ser a raiz", dir.display());
        }
    }
    check_env(&spec.env)?;
    let program = spec.command.first().context("command vazio")?;
    let program = Path::new(program);
    if !program.is_absolute() {
        bail!("o executável do plugin precisa de caminho absoluto: {}", program.display());
    }
    let exe = program
        .canonicalize()
        .with_context(|| format!("o executável do plugin {} não existe", program.display()))?;
    check_executable(&exe, &spec.plugin_dir, roots)?;
    Ok(Checked {
        plugin_dir: spec.plugin_dir.clone(),
        data_dir: spec.data_dir.clone(),
        command: spec.command.clone(),
        network: spec.network,
        env: spec.env.clone(),
        secret_env: spec.secret_env,
    })
}

/// Só confere, sem abrir processo nenhum, se o sandbox aceitaria `program` como executável de um plugin
/// em `plugin_dir`: a mesma regra de [`command`] (o caminho canônico, com os links seguidos, fica na
/// pasta do plugin ou numa das pastas do sistema que o sandbox monta). Devolve o caminho canônico, ou o
/// motivo da recusa. Serve ao `av plugin validate`, que avisa antes de o plugin ficar bloqueado.
/// No Windows, sem sandbox, vale a regra do modo de confiança: um `.exe` de qualquer lugar.
pub fn check_interpreter(program: &Path, plugin_dir: &Path) -> Result<PathBuf, String> {
    let plugin_dir = plugin_dir
        .canonicalize()
        .map_err(|e| format!("a pasta do plugin {} não abre: {e}", plugin_dir.display()))?;
    let exe = program
        .canonicalize()
        .map_err(|_| format!("o executável {} não existe", program.display()))?;
    // No Windows não há pastas montadas: o modo de confiança roda qualquer `.exe` ([`host_command`]).
    if cfg!(windows) && exe.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
        return Ok(exe);
    }
    check_executable(&exe, &plugin_dir, &system_roots()).map_err(|e| e.to_string())?;
    Ok(exe)
}

/// O executável (já canônico) está na pasta do plugin ou numa pasta do sistema montada no sandbox?
fn check_executable(exe: &Path, plugin_dir: &Path, roots: &[PathBuf]) -> anyhow::Result<()> {
    if exe.starts_with(plugin_dir) || roots.iter().any(|r| exe.starts_with(r)) {
        return Ok(());
    }
    let roots: Vec<String> = roots.iter().map(|r| r.display().to_string()).collect();
    bail!(
        "o interpretador {} fica fora do sandbox: ele precisa ser do sistema ({}) ou estar na pasta do plugin",
        exe.display(),
        roots.join(", ")
    )
}

/// Nomes de variável válidos, sem as que o sandbox define.
fn check_env(env: &[(String, String)]) -> anyhow::Result<()> {
    for (key, value) in env {
        if key.is_empty() || key.contains(['=', '\0']) || value.contains('\0') {
            bail!("variável de ambiente inválida para o plugin: {key:?}");
        }
        if RESERVED_ENV.contains(&key.as_str()) {
            bail!("a variável {key} é definida pelo sandbox e não pode vir na spec");
        }
    }
    Ok(())
}

/// Um processo pronto para abrir: o programa da ferramenta de sandbox com os argumentos, o ambiente
/// inteiro (o do daemon não passa) e o diretório de trabalho do lado de fora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
}

impl Plan {
    fn into_command(self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.args)
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .current_dir(&self.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        cmd.process_group(0);
        cmd
    }

    /// Roda o plano sem stdin, com prazo, e devolve o stdout (ou o motivo da falha). Para o teste
    /// real do [`detect`]; bloqueia.
    fn run_probe(&self, timeout: Duration) -> Result<String, String> {
        run_with_timeout(
            std::process::Command::new(&self.program)
                .args(&self.args)
                .env_clear()
                .envs(self.env.iter().map(|(k, v)| (k, v)))
                .current_dir(&self.cwd),
            timeout,
        )
    }
}

/// Roda `cmd` sem stdin e com prazo; devolve o stdout se ele saiu com sucesso, ou o motivo.
fn run_with_timeout(cmd: &mut std::process::Command, timeout: Duration) -> Result<String, String> {
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("não consegui executar: {e}"))?;
    #[cfg(unix)]
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let output = match rx.recv_timeout(timeout) {
        Ok(output) => output,
        Err(_) => {
            #[cfg(unix)]
            // SAFETY: kill(2) no pid do filho que ainda não foi recolhido (a thread espera por ele).
            unsafe {
                libc::kill(pid as i32, libc::SIGKILL);
            }
            let _ = rx.recv();
            return Err(format!("não terminou em {} s", timeout.as_secs()));
        }
    };
    let output = output.map_err(|e| format!("falha ao esperar o processo: {e}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let mut stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if stderr.len() > 500 {
        let mut end = 500;
        while !stderr.is_char_boundary(end) {
            end -= 1;
        }
        stderr.truncate(end);
    }
    Err(format!("{} ({stderr})", output.status))
}

/// Pastas temporárias para o teste real do [`detect`], apagadas no fim.
struct ProbeDirs {
    root: PathBuf,
}

impl ProbeDirs {
    fn create() -> std::io::Result<Self> {
        let root = std::env::temp_dir().join(format!("av-sandbox-probe-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("plugin/data"))?;
        Ok(Self { root: root.canonicalize()? })
    }

    fn spec(&self, command: Vec<String>) -> Checked {
        Checked {
            plugin_dir: self.root.join("plugin"),
            data_dir: self.root.join("plugin/data"),
            command,
            network: false,
            env: Vec::new(),
            secret_env: false,
        }
    }
}

impl Drop for ProbeDirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No modo de confiança a pasta do plugin é gravável, e o Python não pode deixar `__pycache__` nela.
    #[cfg(windows)]
    #[test]
    fn confianca_no_windows_nao_deixa_o_python_gravar_na_pasta_do_plugin() {
        let tmp = tempfile::tempdir().unwrap();
        let plugin_dir = tmp.path().canonicalize().unwrap();
        let data_dir = plugin_dir.join("data");
        std::fs::create_dir_all(&data_dir).unwrap();
        let program = std::env::current_exe().unwrap().canonicalize().unwrap();
        let command = vec![program.to_str().unwrap().to_owned()];
        let spec = SandboxSpec { plugin_dir, data_dir, command, network: false, env: Vec::new(), secret_env: false };
        let cmd = host_command(&spec, true).unwrap();
        assert!(cmd.as_std().get_envs().any(|(key, value)| key == "PYTHONDONTWRITEBYTECODE" && value.is_some_and(|v| v == "1")));
    }

    fn fake(network: bool) -> Checked {
        Checked {
            plugin_dir: "/dados/plugins/x".into(),
            data_dir: "/dados/plugins/x/data".into(),
            command: vec!["/usr/bin/node".into(), "/dados/plugins/x/main.js".into()],
            network,
            env: vec![("AV_PLUGIN".into(), "x".into())],
            secret_env: false,
        }
    }

    // ---- Montagem pura (qualquer plataforma) ----

    fn strings(args: &[OsString]) -> Vec<String> {
        args.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    fn position(args: &[String], seq: &[&str]) -> usize {
        args.windows(seq.len())
            .position(|w| w.iter().zip(seq).all(|(a, b)| a == b))
            .unwrap_or_else(|| panic!("{seq:?} não aparece em {args:?}"))
    }

    fn layout() -> linux::Layout {
        linux::Layout {
            system: vec![
                linux::SysMount::Bind("/usr".into()),
                linux::SysMount::Link { path: "/bin".into(), target: "usr/bin".into() },
                linux::SysMount::Bind("/lib64".into()),
            ],
            etc: vec!["/etc/ld.so.cache".into()],
            etc_network: vec!["/etc/resolv.conf".into(), "/etc/ssl".into()],
        }
    }

    #[test]
    fn linux_monta_o_bwrap_na_ordem_certa() {
        let plan = linux::plan(&fake(false), Path::new("/usr/bin/bwrap"), &layout(), linux::Features { disable_userns: true });
        assert_eq!(plan.program, Path::new("/usr/bin/bwrap"));
        assert_eq!(plan.cwd, Path::new("/"));
        let args = strings(&plan.args);
        for flag in [
            "--unshare-user", "--unshare-pid", "--unshare-ipc", "--unshare-uts", "--unshare-cgroup-try",
            "--unshare-net", "--disable-userns", "--die-with-parent", "--new-session", "--clearenv",
        ] {
            assert!(args.contains(&flag.to_owned()), "faltou {flag}");
        }
        position(&args, &["--cap-drop", "ALL"]);
        // O ambiente é limpo antes de definir as variáveis.
        let clear = position(&args, &["--clearenv"]);
        assert!(clear < position(&args, &["--setenv", "PATH"]));
        assert!(clear < position(&args, &["--setenv", "AV_PLUGIN", "x"]));
        position(&args, &["--setenv", "HOME", "/dados/plugins/x/data"]);
        position(&args, &["--setenv", "TMPDIR", "/tmp"]);
        position(&args, &["--ro-bind", "/usr", "/usr"]);
        position(&args, &["--symlink", "usr/bin", "/bin"]);
        position(&args, &["--ro-bind", "/lib64", "/lib64"]);
        position(&args, &["--proc", "/proc"]);
        position(&args, &["--dev", "/dev"]);
        position(&args, &["--ro-bind", "/etc/ld.so.cache", "/etc/ld.so.cache"]);
        // Sem rede, nada de resolver nomes nem certificados.
        assert!(!args.contains(&"/etc/resolv.conf".to_owned()));
        // O /tmp privado vem antes das pastas do plugin (que podem estar em /tmp), e `data` depois da
        // pasta do plugin, que a contém.
        let tmp = position(&args, &["--tmpfs", "/tmp"]);
        let plugin = position(&args, &["--ro-bind", "/dados/plugins/x", "/dados/plugins/x"]);
        let data = position(&args, &["--bind", "/dados/plugins/x/data", "/dados/plugins/x/data"]);
        assert!(tmp < plugin && plugin < data);
        position(&args, &["--chdir", "/dados/plugins/x/data"]);
        // O comando vem por último, depois do `--`.
        let sep = position(&args, &["--", "/usr/bin/node", "/dados/plugins/x/main.js"]);
        assert_eq!(sep + 3, args.len());
        // O bwrap não recebe ambiente nenhum; as variáveis entram por `--setenv`.
        assert!(plan.env.is_empty());
    }

    #[test]
    fn linux_com_rede_nao_separa_a_rede_e_monta_o_resolvedor() {
        let plan = linux::plan(&fake(true), Path::new("/usr/bin/bwrap"), &layout(), linux::Features { disable_userns: false });
        let args = strings(&plan.args);
        assert!(!args.contains(&"--unshare-net".to_owned()));
        assert!(!args.contains(&"--disable-userns".to_owned()));
        position(&args, &["--ro-bind", "/etc/resolv.conf", "/etc/resolv.conf"]);
        position(&args, &["--ro-bind", "/etc/ssl", "/etc/ssl"]);
    }

    #[test]
    fn linux_desliga_user_namespaces_aninhados_so_no_bwrap_que_sabe() {
        assert!(linux::Features::from_version("bubblewrap 0.13.0").disable_userns);
        assert!(linux::Features::from_version("bubblewrap 0.8.0").disable_userns);
        assert!(!linux::Features::from_version("bubblewrap 0.6.2").disable_userns);
        assert!(!linux::Features::from_version("lixo").disable_userns);
    }

    #[test]
    fn linux_raizes_de_execucao_sao_as_pastas_montadas() {
        assert_eq!(layout().exec_roots(), vec![PathBuf::from("/usr"), PathBuf::from("/lib64")]);
    }

    #[test]
    fn interpretador_fora_do_sistema_e_da_pasta_do_plugin_e_recusado() {
        let roots = [PathBuf::from("/usr")];
        let plugin = Path::new("/dados/plugins/x");
        assert!(check_executable(Path::new("/usr/bin/node"), plugin, &roots).is_ok());
        assert!(check_executable(Path::new("/dados/plugins/x/bin/node"), plugin, &roots).is_ok());
        let err = check_executable(Path::new("/home/u/.nvm/versions/node/bin/node"), plugin, &roots).unwrap_err();
        assert!(err.to_string().contains("precisa ser do sistema"), "{err}");
        // Prefixo de texto não vale como pasta.
        assert!(check_executable(Path::new("/dados/plugins/xy/node"), plugin, &roots).is_err());
    }

    #[test]
    fn conferir_o_interpretador_nao_abre_processo_e_segue_a_mesma_regra() {
        let plugin = Plugin::new();
        let dentro = plugin.plugin.join("bin-plugin");
        std::fs::write(&dentro, "").unwrap();
        assert_eq!(check_interpreter(&dentro, &plugin.plugin).unwrap(), dentro);
        let outside = Dir::new();
        let fora = outside.path().join("node");
        std::fs::write(&fora, "").unwrap();
        let err = check_interpreter(&fora, &plugin.plugin).unwrap_err();
        assert!(err.contains("fora do sandbox"), "{err}");
        assert!(check_interpreter(&outside.path().join("ausente"), &plugin.plugin).unwrap_err().contains("não existe"));
        #[cfg(target_os = "linux")]
        assert!(check_interpreter(Path::new("/bin/sh"), &plugin.plugin).is_ok());
        // No Windows, o `node.exe` instalado roda no modo de confiança: conferir não pode recusá-lo.
        let exe = outside.path().join("node.exe");
        std::fs::write(&exe, "").unwrap();
        assert_eq!(check_interpreter(&exe, &plugin.plugin).is_ok(), cfg!(windows));
    }

    #[test]
    fn variaveis_reservadas_ou_invalidas_sao_recusadas() {
        assert!(check_env(&[("AV_X".into(), "1".into())]).is_ok());
        for key in ["PATH", "HOME", "TMPDIR", "", "A=B", "A\0"] {
            assert!(check_env(&[(key.into(), "1".into())]).is_err(), "{key:?}");
        }
        assert!(check_env(&[("A".into(), "x\0y".into())]).is_err());
    }

    // ---- Integração (sistema desta máquina) ----

    /// O sandbox está pronto? Sem ele, o teste pula, menos com `AV_REQUIRE_SANDBOX=1` (o CI).
    fn ready() -> bool {
        match detect() {
            Availability::Ready { .. } => true,
            Availability::Unavailable { reason, .. } => {
                if std::env::var("AV_REQUIRE_SANDBOX").as_deref() == Ok("1") {
                    panic!("AV_REQUIRE_SANDBOX=1, mas o sandbox está indisponível: {reason}");
                }
                eprintln!("pulando o teste: sandbox indisponível ({reason})");
                false
            }
        }
    }

    /// Pasta temporária canônica (sem links simbólicos no caminho).
    struct Dir(tempfile::TempDir);

    impl Dir {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }
        fn path(&self) -> PathBuf {
            self.0.path().canonicalize().unwrap()
        }
    }

    /// Plugin numa pasta temporária, com `data` dentro (como em `<dados>/plugins/<id>/data`).
    struct Plugin {
        _dir: Dir,
        plugin: PathBuf,
        data: PathBuf,
    }

    impl Plugin {
        fn new() -> Self {
            let dir = Dir::new();
            let plugin = dir.path().join("plugin");
            let data = plugin.join("data");
            std::fs::create_dir_all(&data).unwrap();
            Self { _dir: dir, plugin, data }
        }

        fn spec(&self, program: &str, script: &str, args: &[&str]) -> SandboxSpec {
            let mut command = vec![program.to_owned(), "-c".to_owned(), script.to_owned(), "plugin".to_owned()];
            command.extend(args.iter().map(|a| (*a).to_owned()));
            SandboxSpec {
                plugin_dir: self.plugin.clone(),
                data_dir: self.data.clone(),
                command,
                network: false,
                env: vec![("AV_PLUGIN_VAR".into(), "valor".into())],
                secret_env: false,
            }
        }
    }

    /// Roda a spec com `input` no stdin; devolve (sucesso, stdout, stderr).
    async fn run(spec: &SandboxSpec, input: &str) -> (bool, String, String) {
        use tokio::io::AsyncWriteExt;
        let mut child = command(spec).unwrap().spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).await.unwrap();
        drop(stdin);
        let out = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
            .await
            .expect("o processo no sandbox não terminou em 30 s")
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    #[tokio::test]
    async fn sandbox_stdin_e_stdout_servem_de_canal() {
        if !ready() {
            return;
        }
        let plugin = Plugin::new();
        let spec = plugin.spec("/bin/sh", r#"read linha; echo "eco:$linha"; read outra; echo "eco:$outra""#, &[]);
        let (ok, out, err) = run(&spec, "{\"jsonrpc\":\"2.0\"}\nsegunda\n").await;
        assert!(ok, "{err}");
        assert_eq!(out, "eco:{\"jsonrpc\":\"2.0\"}\neco:segunda\n");
    }

    #[tokio::test]
    async fn sandbox_nao_le_fora_das_pastas_do_plugin() {
        if !ready() {
            return;
        }
        let plugin = Plugin::new();
        // Arquivo sentinela numa pasta irmã, fora do plugin e de `data`.
        let outside = Dir::new();
        let sentinel = outside.path().join("sentinela");
        std::fs::write(&sentinel, "segredo").unwrap();
        let home = dirs::home_dir().unwrap();
        let script = r#"
            if cat "$1" 2>/dev/null; then echo "LEU_SENTINELA"; fi
            if ls "$2" >/dev/null 2>&1; then echo "LISTOU_HOME"; fi
            if [ "$HOME" = "$3" ]; then echo "HOME_E_DATA"; fi
            pwd
        "#;
        let spec = plugin.spec(
            "/bin/sh",
            script,
            &[sentinel.to_str().unwrap(), home.to_str().unwrap(), plugin.data.to_str().unwrap()],
        );
        let (ok, out, err) = run(&spec, "").await;
        assert!(ok, "{err}");
        assert!(!out.contains("segredo") && !out.contains("LEU_SENTINELA"), "leu o arquivo de fora: {out}");
        assert!(!out.contains("LISTOU_HOME"), "listou o HOME real: {out}");
        assert!(out.contains("HOME_E_DATA"), "{out}");
        assert!(out.contains(&format!("{}\n", plugin.data.display())), "diretório de trabalho: {out}");
    }

    #[tokio::test]
    async fn sandbox_grava_so_em_data() {
        if !ready() {
            return;
        }
        let plugin = Plugin::new();
        let script = r#"
            if echo x > "$1/invasor" 2>/dev/null; then echo "GRAVOU_PLUGIN"; fi
            echo conteudo > "$2/estado" && echo "GRAVOU_DATA"
            if echo x > "$TMPDIR/t" 2>/dev/null; then echo "GRAVOU_TMP"; fi
        "#;
        let spec = plugin.spec("/bin/sh", script, &[plugin.plugin.to_str().unwrap(), plugin.data.to_str().unwrap()]);
        let (ok, out, err) = run(&spec, "").await;
        assert!(ok, "{err}");
        assert!(!out.contains("GRAVOU_PLUGIN"), "{out}");
        assert!(!plugin.plugin.join("invasor").exists());
        assert!(out.contains("GRAVOU_DATA") && out.contains("GRAVOU_TMP"), "{out} {err}");
        assert_eq!(std::fs::read_to_string(plugin.data.join("estado")).unwrap(), "conteudo\n");
    }

    #[tokio::test]
    async fn sandbox_sem_rede_nao_alcanca_localhost_e_com_rede_alcanca() {
        if !ready() {
            return;
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port().to_string();
        listener.set_nonblocking(true).unwrap();
        let plugin = Plugin::new();
        // O `sh` do Debian (dash) não tem `/dev/tcp`; o bash tem.
        let script = r#"if (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null; then echo CONECTOU; else echo RECUSOU; fi"#;
        let mut spec = plugin.spec("/bin/bash", script, &[&port]);
        let (_, out, err) = run(&spec, "").await;
        assert!(out.contains("RECUSOU") && !out.contains("CONECTOU"), "sem rede conectou: {out} {err}");
        assert!(listener.accept().is_err(), "o servidor recebeu conexão do plugin sem rede");

        spec.network = true;
        let (_, out, err) = run(&spec, "").await;
        assert!(out.contains("CONECTOU"), "com rede não conectou: {out} {err}");
        assert!(listener.accept().is_ok());
    }

    #[tokio::test]
    async fn sandbox_nao_passa_o_ambiente_do_daemon() {
        if !ready() {
            return;
        }
        // SAFETY: só este teste lê ou grava esta variável.
        unsafe { std::env::set_var("AV_SEGREDO_DE_TESTE", "vazou") };
        let plugin = Plugin::new();
        let spec = plugin.spec("/bin/sh", "env", &[]);
        let (ok, out, err) = run(&spec, "").await;
        assert!(ok, "{err}");
        assert!(!out.contains("AV_SEGREDO_DE_TESTE") && !out.contains("vazou"), "{out}");
        assert!(out.contains("AV_PLUGIN_VAR=valor\n"), "{out}");
        // O shell acrescenta as dele; fora isso, só o que o sandbox define e o que a spec manda.
        let allowed = ["PATH", "HOME", "TMPDIR", "AV_PLUGIN_VAR", "PWD", "OLDPWD", "SHLVL", "_", "__CF_USER_TEXT_ENCODING"];
        for line in out.lines() {
            let key = line.split('=').next().unwrap();
            assert!(allowed.contains(&key), "variável inesperada no sandbox: {line}");
        }
    }

    /// Algum processo da máquina tem `marca` no argv?
    fn alive(marca: &str) -> bool {
        let out = std::process::Command::new("ps").args(["-A", "-o", "args="]).output().expect("ps");
        String::from_utf8_lossy(&out.stdout).lines().any(|l| l.contains(marca) && !l.contains("ps -A"))
    }

    #[tokio::test]
    async fn sandbox_stop_nao_deixa_neto_vivo() {
        if !ready() {
            return;
        }
        let plugin = Plugin::new();
        // Números de segundos únicos para achar os netos pelo `ps` de fora.
        let solto = format!("7{}1", std::process::id());
        let sessao = format!("7{}2", std::process::id());
        // Um neto em segundo plano, outro numa sessão própria (`setsid`, que escapa do grupo), e o principal ignorando SIGTERM.
        let script = r#"
            trap '' TERM
            sleep "$1" &
            if command -v setsid >/dev/null; then setsid sleep "$2" & fi
            echo pronto
            while :; do sleep 1; done
        "#;
        let spec = plugin.spec("/bin/sh", script, &[&solto, &sessao]);
        let mut child = command(&spec).unwrap().spawn().unwrap();
        let mut out = av_core::process::CappedLines::new(child.stdout.take().unwrap(), 1024);
        let line = tokio::time::timeout(Duration::from_secs(10), out.next_line()).await.unwrap().unwrap();
        assert_eq!(line, Some(av_core::process::Line::Text("pronto".into())));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !alive(&format!("sleep {solto}")) || (cfg!(target_os = "linux") && !alive(&format!("sleep {sessao}"))) {
            assert!(std::time::Instant::now() < deadline, "os netos não subiram");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        stop(&mut child, Duration::from_millis(500)).await;
        assert!(child.try_wait().unwrap().is_some(), "o processo do sandbox foi recolhido");
        // `stop` só volta depois que tudo acabou: nenhum dos dois pode estar vivo agora.
        assert!(!alive(&format!("sleep {solto}")), "o neto em segundo plano sobreviveu ao stop");
        if cfg!(target_os = "linux") {
            assert!(!alive(&format!("sleep {sessao}")), "o neto com setsid sobreviveu ao stop");
        }
    }

    #[tokio::test]
    async fn sandbox_recusa_interpretador_de_fora() {
        let plugin = Plugin::new();
        let outside = Dir::new();
        let exe = outside.path().join("node");
        std::fs::write(&exe, "#!/bin/sh\necho oi\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let spec = plugin.spec(exe.to_str().unwrap(), "", &[]);
        let err = command(&spec).unwrap_err().to_string();
        assert!(err.contains("precisa ser do sistema"), "{err}");
        // Caminho não canônico também é recusado. Sem a forma estendida do Windows (`\\?\`), que não resolve o
        // `..` e daria "não existe".
        let mut spec = plugin.spec("/bin/sh", "true", &[]);
        spec.data_dir = av_core::paths::native(&plugin.plugin).join("data/../data");
        assert!(command(&spec).unwrap_err().to_string().contains("canônico"));
    }
}
