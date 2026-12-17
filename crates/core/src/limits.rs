//! Limite de CPU e memória do que o daemon abre (ADR 0048): opcional, desligado por padrão e só no Linux com systemd.
//!
//! # Regras
//!
//! - **Um grupo só para tudo.** Tarefas, serviços e terminais entram num cgroup do daemon, e o teto vale para a soma.
//!   Um teto por processo não protegeria o computador: dez tarefas dentro do limite ainda o travariam.
//! - O grupo é uma unidade temporária do systemd do usuário ([`unit`]), mantida de pé por um `tail --pid` que sai
//!   junto com o daemon. `KillMode=process`: o fim da unidade não encerra quem está nela, porque parar processos é do
//!   [`crate::process::Tree`]. `OOMPolicy=continue`: sem memória, o kernel encerra um processo, não o grupo inteiro.
//! - O processo entra **logo depois de abrir** ([`confine`]), e os filhos que ele já tiver abrirem vão junto. Nada muda
//!   no comando nem no ambiente.
//! - **Falha aberta:** sem conseguir pôr o processo no grupo, ele roda sem limite. O limite é conforto, não segurança:
//!   isolar é outro assunto (o sandbox dos plugins).
//! - O que já rodava ao ligar fica de fora até ser aberto de novo. Trocar os números vale na hora para quem está no grupo.

use serde::{Deserialize, Serialize};

/// A escolha do usuário, em porcentagem do computador.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(default)]
#[ts(export, export_to = "core.ts")]
pub struct ResourceLimits {
    pub enabled: bool,
    /// Do total de CPU, somando os núcleos; 100 não põe teto e só deixa o resto do sistema na frente.
    pub cpu_percent: u32,
    pub memory_percent: u32,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        ResourceLimits { enabled: false, cpu_percent: 70, memory_percent: 60 }
    }
}

/// `GET /api/resource-limits`.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ResourceLimitsStatus {
    pub settings: ResourceLimits,
    /// O computador tem o que o limite precisa (Linux, cgroup v2 e o systemd do usuário).
    pub supported: bool,
    /// O que abrir agora entra no grupo.
    pub active: bool,
}

impl ResourceLimits {
    pub fn check(&self) -> Result<(), String> {
        if !(10..=100).contains(&self.cpu_percent) {
            return Err("o limite de CPU vai de 10 a 100%".into());
        }
        if !(10..=90).contains(&self.memory_percent) {
            return Err("o limite de memória vai de 10 a 90%".into());
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
pub use linux::{active, apply, confine, supported};

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::{Mutex, RwLock};
    use std::time::{Duration, Instant};

    use super::ResourceLimits;

    const CGROUPS: &str = "/sys/fs/cgroup";
    const TIMEOUT: Duration = Duration::from_secs(5);

    /// A pasta do grupo, enquanto o limite está ligado.
    static GROUP: RwLock<Option<PathBuf>> = RwLock::new(None);
    /// Uma mudança por vez: duas juntas criariam a unidade duas vezes.
    static APPLYING: Mutex<()> = Mutex::new(());

    fn unit() -> String {
        // Dois daemons (o do app e um de desenvolvimento) não dividem o grupo.
        format!("agent-vision-work-{}.service", std::process::id())
    }

    pub fn supported() -> bool {
        let user_manager = std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|dir| Path::new(&dir).join("systemd/private").exists());
        Path::new(CGROUPS).join("cgroup.controllers").exists() && user_manager
    }

    pub fn active() -> bool {
        GROUP.read().is_ok_and(|group| group.is_some())
    }

    /// Liga, muda ou desliga o limite. Bloqueia enquanto o systemd responde.
    pub fn apply(limits: &ResourceLimits) -> Result<(), String> {
        let _one = APPLYING.lock().unwrap_or_else(|e| e.into_inner());
        let unit = unit();
        let current = control_group(&unit);
        if !limits.enabled {
            *GROUP.write().unwrap_or_else(|e| e.into_inner()) = None;
            // Quem já está no grupo continua nele, sem teto.
            return if current.is_some() { set(&unit, &lifted()) } else { Ok(()) };
        }
        limits.check()?;
        if !supported() {
            return Err("o limite de CPU e memória precisa do Linux com systemd e cgroup v2".into());
        }
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
        let properties = properties(limits, cores);
        if current.is_some() {
            set(&unit, &properties)?;
        } else {
            let mut command = Command::new("systemd-run");
            command.args(["--user", "--quiet", "--collect", "--unit", &unit, "--description", "agent-vision: tarefas e serviços"]);
            for property in ["Delegate=yes", "KillMode=process", "OOMPolicy=continue"].into_iter().map(str::to_owned).chain(properties) {
                command.args(["-p", &property]);
            }
            command.args(["tail", &format!("--pid={}", std::process::id()), "-f", "/dev/null"]);
            run(command)?;
        }
        let group = control_group(&unit).ok_or("o systemd não criou o grupo do limite")?;
        *GROUP.write().unwrap_or_else(|e| e.into_inner()) = Some(group);
        Ok(())
    }

    fn properties(limits: &ResourceLimits, cores: u32) -> [String; 4] {
        // `CPUQuota` conta 100% por núcleo; vazio tira o teto.
        let quota = if limits.cpu_percent >= 100 { String::new() } else { format!("{}%", limits.cpu_percent * cores) };
        [
            // Com a CPU disputada, o app e o resto do sistema passam na frente (o padrão de todos é 100).
            "CPUWeight=30".into(),
            format!("CPUQuota={quota}"),
            // Antes do teto, o kernel recupera memória do grupo; só no teto ele encerra um processo.
            format!("MemoryHigh={}%", limits.memory_percent * 9 / 10),
            format!("MemoryMax={}%", limits.memory_percent),
        ]
    }

    fn lifted() -> [String; 4] {
        ["CPUWeight=100".into(), "CPUQuota=".into(), "MemoryHigh=infinity".into(), "MemoryMax=infinity".into()]
    }

    fn set(unit: &str, properties: &[String]) -> Result<(), String> {
        let mut command = Command::new("systemctl");
        command.args(["--user", "set-property", "--runtime", unit]).args(properties);
        run(command).map(drop)
    }

    fn control_group(unit: &str) -> Option<PathBuf> {
        let mut command = Command::new("systemctl");
        command.args(["--user", "show", "--property=ControlGroup", "--value", unit]);
        let path = run(command).ok()?;
        let group = Path::new(CGROUPS).join(path.trim().trim_start_matches('/'));
        (!path.trim().is_empty() && group.join("cgroup.procs").exists()).then_some(group)
    }

    /// Roda o comando com prazo: um systemd travado não pode segurar a subida do daemon.
    ///
    /// Fora do [`crate::process::spawn`] de propósito: é síncrono e curto, não é da árvore de nenhuma tarefa, e o
    /// `spawn` chamaria [`confine`], pondo o `systemctl` no grupo que ele está configurando.
    fn run(mut command: Command) -> Result<String, String> {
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
        Err(format!("o {program} recusou o limite: {}", String::from_utf8_lossy(&output.stderr).trim()))
    }

    /// Põe o processo, e os filhos que ele já abriu, no grupo do limite. Desligado, não faz nada.
    pub fn confine(pid: u32) {
        let Some(procs) = GROUP.read().ok().and_then(|group| group.as_ref().map(|dir| dir.join("cgroup.procs"))) else { return };
        // O pai antes dos filhos: depois que ele entra, o que abrir já nasce no grupo.
        let mut pending = vec![pid];
        while let Some(pid) = pending.pop() {
            if let Err(e) = std::fs::write(&procs, pid.to_string()) {
                // ESRCH: o processo já saiu.
                if e.raw_os_error() != Some(libc::ESRCH) {
                    tracing::warn!("o processo {pid} ficou sem o limite de CPU e memória: {e}");
                }
                continue;
            }
            pending.extend(children(pid));
        }
    }

    fn children(pid: u32) -> Vec<u32> {
        let Ok(threads) = std::fs::read_dir(format!("/proc/{pid}/task")) else { return Vec::new() };
        threads
            .flatten()
            .filter_map(|thread| std::fs::read_to_string(thread.path().join("children")).ok())
            .flat_map(|list| list.split_whitespace().filter_map(|pid| pid.parse().ok()).collect::<Vec<u32>>())
            .collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn o_teto_de_cpu_conta_os_nucleos_e_cem_por_cento_fica_sem_teto() {
            let limits = |cpu_percent| ResourceLimits { enabled: true, cpu_percent, memory_percent: 60 };
            assert_eq!(properties(&limits(50), 8), ["CPUWeight=30", "CPUQuota=400%", "MemoryHigh=54%", "MemoryMax=60%"]);
            assert_eq!(properties(&limits(100), 8)[1], "CPUQuota=");
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod other {
    use super::ResourceLimits;

    pub fn supported() -> bool {
        false
    }

    pub fn active() -> bool {
        false
    }

    pub fn apply(limits: &ResourceLimits) -> Result<(), String> {
        if limits.enabled { Err("o limite de CPU e memória só existe no Linux".into()) } else { Ok(()) }
    }

    pub fn confine(_pid: u32) {}
}
#[cfg(not(target_os = "linux"))]
pub use other::{active, apply, confine, supported};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vem_desligado_e_recusa_porcentagem_fora_da_faixa() {
        assert!(!ResourceLimits::default().enabled);
        assert!(ResourceLimits::default().check().is_ok());
        assert!(ResourceLimits { cpu_percent: 5, ..Default::default() }.check().is_err());
        assert!(ResourceLimits { memory_percent: 95, ..Default::default() }.check().is_err());
    }
}
