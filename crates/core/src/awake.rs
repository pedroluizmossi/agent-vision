//! Não deixar o computador dormir com um agent trabalhando: a escolha do usuário, a regra que decide ([`decide`]) e o pedido
//! ao sistema ([`SleepPort`]). Quem acompanha as tarefas e segura o pedido é o `manager/awake.rs`.
//!
//! # Regras
//!
//! - **Um pedido só para todas as tarefas**, enquanto alguma trabalha ([`works`]). Na fila ou esperando o usuário, não segura.
//! - **Só o sono por inatividade.** Ninguém pede a tela ligada, e fechar a tampa ou suspender à mão segue a regra do sistema.
//! - **O pedido nunca sobrevive ao daemon.**
//!   - Linux: um `systemd-inhibit` com um `cat` que lê de um pipe do daemon. Se o daemon cair, até com `SIGKILL`, o pipe
//!     fecha, o `cat` sai e o pedido acaba. O `cat` devolver a linha escrita é a prova de que o sistema aceitou.
//!   - Windows: um pedido de energia (`PowerCreateRequest`), que o sistema solta com o processo. Aparece em
//!     `powercfg /requests`.
//! - **Fora do [`crate::process::spawn`] de propósito:** o inibidor não é de nenhuma tarefa, e o `spawn` o poria no grupo do
//!   limite de CPU e memória ([`crate::limits`]).
//! - **Recusou, não insiste** ([`HoldError::Refused`]): o estado fica [`AwakeState::Unavailable`] até o usuário mexer na opção ou o
//!   daemon reiniciar. Quem só não respondeu ([`HoldError::Failed`]), com a máquina carregada por exemplo, é tentado de novo.
//! - Bateria só conta descarregando ([`Power::Battery`]); sem bateria, ou sem conseguir ler, é tomada.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::model::{Task, TaskStatus, WaitReason};

/// A escolha do usuário (chave `awake` em `settings`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(default, deny_unknown_fields)]
#[ts(export, export_to = "core.ts")]
pub struct AwakeSettings {
    pub enabled: bool,
    /// Também com a bateria descarregando.
    pub on_battery: bool,
}

impl Default for AwakeSettings {
    fn default() -> Self {
        Self { enabled: true, on_battery: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum AwakeState {
    /// O computador não dorme sozinho agora.
    Holding,
    /// Nenhum agent trabalhando.
    Idle,
    /// Há trabalho, mas o computador está na bateria e a escolha é só na tomada.
    Battery,
    Off,
    /// Este sistema não tem como, ou recusou.
    Unavailable,
}

/// `GET /api/awake`.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AwakeStatus {
    pub settings: AwakeSettings,
    pub state: AwakeState,
    /// O motivo de `unavailable`, quando o sistema deu um.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    Plugged,
    Battery,
}

/// O que fazer agora, sem contar se o sistema aceita.
pub fn decide(working: bool, settings: AwakeSettings, power: Power) -> AwakeState {
    match () {
        _ if !settings.enabled => AwakeState::Off,
        _ if !working => AwakeState::Idle,
        _ if power == Power::Battery && !settings.on_battery => AwakeState::Battery,
        _ => AwakeState::Holding,
    }
}

/// O turno da tarefa está andando? Comando em segundo plano conta; esperar o usuário, não.
pub fn works(task: &Task) -> bool {
    task.status == TaskStatus::Running && task.waiting != Some(WaitReason::Permission)
}

/// O pedido aberto no sistema. Largar solta.
pub trait Hold: Send {
    /// O pedido continua valendo?
    fn alive(&mut self) -> bool;
}

/// Por que o pedido não ficou de pé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldError {
    /// O sistema disse não: pedir de novo dá no mesmo.
    Refused(String),
    /// Não abriu ou não respondeu: pode passar.
    Failed(String),
}

/// O sistema, trocável nos testes. As chamadas bloqueiam: fora do runtime.
pub trait SleepPort: Send + Sync {
    /// Dá para pedir neste sistema? Só confere, sem pedir.
    fn available(&self) -> Result<(), String>;
    fn hold(&self) -> Result<Box<dyn Hold>, HoldError>;
    fn power(&self) -> Power;
}

/// O sistema de verdade.
pub fn system() -> Arc<dyn SleepPort> {
    Arc::new(sys::System)
}

#[cfg(any(target_os = "linux", windows))]
const WHY: &str = "Um agent está trabalhando";

#[cfg(target_os = "linux")]
mod sys {
    use std::io::{Read, Write};
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::{Child, Stdio};
    use std::time::Duration;

    use super::{Hold, HoldError, Power, SleepPort, WHY};

    const PROGRAM: &str = "systemd-inhibit";
    const TIMEOUT: Duration = Duration::from_secs(3);

    pub struct System;

    impl SleepPort for System {
        fn available(&self) -> Result<(), String> {
            which::which(PROGRAM).map(drop).map_err(|_| format!("o {PROGRAM} não está instalado"))
        }

        fn hold(&self) -> Result<Box<dyn Hold>, HoldError> {
            // Só `sleep`: `idle` também impediria a tela de apagar e bloquear em alguns ambientes. Ele é a saída quando o
            // polkit recusa `sleep` (sessão remota, por exemplo).
            let held = open("sleep").or_else(|error| {
                let HoldError::Refused(refused) = error else { return Err(error) };
                let held = open("idle")?;
                static TOLD: std::sync::Once = std::sync::Once::new();
                TOLD.call_once(|| tracing::info!("o sistema só deixou segurar a inatividade, não o sono: {refused}"));
                Ok(held)
            })?;
            Ok(Box::new(held))
        }

        fn power(&self) -> Power {
            power_in(Path::new("/sys/class/power_supply"))
        }
    }

    /// `None` só dentro do `drop`.
    struct Inhibitor(Option<Child>);

    impl Hold for Inhibitor {
        fn alive(&mut self) -> bool {
            self.0.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None)))
        }
    }

    impl Drop for Inhibitor {
        fn drop(&mut self) {
            let Some(mut child) = self.0.take() else { return };
            // Sem o pipe o `cat` sai, e o `systemd-inhibit` com ele. Outra thread o recolhe.
            drop(child.stdin.take());
            std::thread::spawn(move || child.wait());
        }
    }

    fn open(what: &str) -> Result<Inhibitor, HoldError> {
        match open_with(what, true) {
            // Opção só dos systemd mais novos; os antigos não perguntam com a entrada num pipe.
            Err(HoldError::Refused(e)) if e.contains("no-ask-password") => open_with(what, false),
            result => result,
        }
    }

    fn open_with(what: &str, no_ask: bool) -> Result<Inhibitor, HoldError> {
        let mut cmd = tokio::process::Command::new(PROGRAM);
        if no_ask {
            cmd.arg("--no-ask-password");
        }
        cmd.args([&format!("--what={what}"), "--mode=block", "--who=agent-vision", &format!("--why={WHY}"), "cat"]);
        crate::process::restore_env(&mut cmd);
        let cmd = cmd.as_std_mut();
        // Grupo próprio: o Ctrl+C no terminal do `av daemon` não o derruba antes da hora.
        cmd.process_group(0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| HoldError::Failed(format!("não deu para abrir o {PROGRAM}: {e}")))?;
        let (mut stdout, mut stderr) = (child.stdout.take().expect("pipe"), child.stderr.take().expect("pipe"));
        // Se ele já saiu, a leitura abaixo é que conta.
        let _ = child.stdin.as_mut().expect("pipe").write_all(b"\n");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(stdout.read_exact(&mut [0]).is_ok());
        });
        match rx.recv_timeout(TIMEOUT) {
            Ok(true) => Ok(Inhibitor(Some(child))),
            answered => {
                let _ = child.kill();
                let _ = child.wait();
                if answered.is_err() {
                    return Err(HoldError::Failed(format!("o {PROGRAM} não respondeu a tempo")));
                }
                let mut message = String::new();
                let _ = stderr.read_to_string(&mut message);
                Err(HoldError::Refused(format!("o {PROGRAM} recusou: {}", message.trim())))
            }
        }
    }

    /// Alguma fonte ligada é tomada; senão, a bateria do computador (não a de um mouse) descarregando.
    fn power_in(dir: &Path) -> Power {
        let Ok(supplies) = std::fs::read_dir(dir) else { return Power::Plugged };
        let mut battery = false;
        for supply in supplies.flatten() {
            let read = |name: &str| std::fs::read_to_string(supply.path().join(name)).unwrap_or_default().trim().to_owned();
            if read("scope") == "Device" {
                continue;
            }
            if read("type") == "Battery" {
                battery |= read("status") == "Discharging";
            } else if read("online") == "1" {
                return Power::Plugged;
            }
        }
        if battery { Power::Battery } else { Power::Plugged }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn supply(dir: &Path, name: &str, files: &[(&str, &str)]) {
            let dir = dir.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            for (file, text) in files {
                std::fs::write(dir.join(file), format!("{text}\n")).unwrap();
            }
        }

        #[test]
        fn so_a_bateria_do_computador_descarregando_conta() {
            let temp = tempfile::tempdir().unwrap();
            let dir = temp.path();
            assert_eq!(power_in(&dir.join("nao-existe")), Power::Plugged);
            assert_eq!(power_in(dir), Power::Plugged);
            supply(dir, "hidpp_battery_0", &[("type", "Battery"), ("scope", "Device"), ("status", "Discharging")]);
            assert_eq!(power_in(dir), Power::Plugged, "a bateria do mouse não conta");
            supply(dir, "BAT0", &[("type", "Battery"), ("status", "Discharging")]);
            supply(dir, "AC", &[("type", "Mains"), ("online", "0")]);
            assert_eq!(power_in(dir), Power::Battery);
            supply(dir, "AC", &[("online", "1")]);
            assert_eq!(power_in(dir), Power::Plugged);
            supply(dir, "AC", &[("online", "0")]);
            supply(dir, "BAT0", &[("status", "Full")]);
            assert_eq!(power_in(dir), Power::Plugged);
        }
    }
}

#[cfg(windows)]
mod sys {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Power::{
        GetSystemPowerStatus, PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest, SYSTEM_POWER_STATUS,
    };
    use windows_sys::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};

    use super::{Hold, HoldError, Power, SleepPort, WHY};

    /// `POWER_REQUEST_CONTEXT_VERSION`.
    const VERSION: u32 = 0;
    /// Bit de `BatteryFlag`: o computador não tem bateria. O 255 (não se sabe) também o traz.
    const NO_BATTERY: u8 = 128;

    pub struct System;

    impl SleepPort for System {
        fn available(&self) -> Result<(), String> {
            Ok(())
        }

        fn hold(&self) -> Result<Box<dyn Hold>, HoldError> {
            let failed = || HoldError::Refused(format!("o Windows recusou o pedido: {}", std::io::Error::last_os_error()));
            let mut why: Vec<u16> = WHY.encode_utf16().chain([0]).collect();
            let context = REASON_CONTEXT {
                Version: VERSION,
                Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
                Reason: REASON_CONTEXT_0 { SimpleReasonString: why.as_mut_ptr() },
            };
            // SAFETY: o contexto e o texto vivem até a chamada voltar, e o sistema os copia.
            let handle = unsafe { PowerCreateRequest(&context) };
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return Err(failed());
            }
            let request = Request(handle);
            // SAFETY: o handle é válido e só este pedido o usa.
            if unsafe { PowerSetRequest(request.0, PowerRequestSystemRequired) } == 0 {
                return Err(failed());
            }
            Ok(Box::new(request))
        }

        fn power(&self) -> Power {
            // SAFETY: estrutura de dados simples, toda em zero é válida, e a chamada só escreve nela.
            let (read, status) = unsafe {
                let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
                (GetSystemPowerStatus(&mut status), status)
            };
            let battery = read != 0 && status.ACLineStatus == 0 && status.BatteryFlag & NO_BATTERY == 0;
            if battery { Power::Battery } else { Power::Plugged }
        }
    }

    struct Request(HANDLE);

    // SAFETY: o pedido é do processo, não da thread, e um handle pode ser usado de qualquer uma.
    unsafe impl Send for Request {}

    impl Hold for Request {
        fn alive(&mut self) -> bool {
            true
        }
    }

    impl Drop for Request {
        fn drop(&mut self) {
            // SAFETY: o handle é deste pedido e fecha uma vez só.
            unsafe {
                PowerClearRequest(self.0, PowerRequestSystemRequired);
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod sys {
    use super::{Hold, HoldError, Power, SleepPort};

    pub struct System;

    impl SleepPort for System {
        fn available(&self) -> Result<(), String> {
            Err("só no Linux com systemd e no Windows".into())
        }

        fn hold(&self) -> Result<Box<dyn Hold>, HoldError> {
            Err(HoldError::Refused("só no Linux com systemd e no Windows".into()))
        }

        fn power(&self) -> Power {
            Power::Plugged
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decide_por_trabalho_escolha_e_energia() {
        let choice = |enabled, on_battery| AwakeSettings { enabled, on_battery };
        let standard = AwakeSettings::default();
        assert_eq!(standard, choice(true, false));
        for (working, settings, power, expected) in [
            (true, standard, Power::Plugged, AwakeState::Holding),
            (true, standard, Power::Battery, AwakeState::Battery),
            (true, choice(true, true), Power::Battery, AwakeState::Holding),
            (false, choice(true, true), Power::Plugged, AwakeState::Idle),
            (false, standard, Power::Battery, AwakeState::Idle),
            (true, choice(false, true), Power::Plugged, AwakeState::Off),
            (false, choice(false, false), Power::Plugged, AwakeState::Off),
        ] {
            assert_eq!(decide(working, settings, power), expected, "{working} {settings:?} {power:?}");
        }
    }
}
