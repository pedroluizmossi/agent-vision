//! O limite de CPU e memória com o systemd de verdade. Pula sem o systemd do usuário, ou com o processo de teste fora dele (o CI). Fica num arquivo próprio
//! porque o grupo vale para o processo de teste inteiro.
#![cfg(target_os = "linux")]

use std::time::Duration;

use av_core::limits::{self, ResourceLimits};
use av_core::process;

fn group_of(pid: &str) -> String {
    std::fs::read_to_string(format!("/proc/{}/cgroup", pid.trim())).unwrap_or_default().trim().to_owned()
}

#[tokio::test]
async fn processo_e_filhos_entram_no_grupo_e_desligar_solta_os_proximos() {
    let on = ResourceLimits { enabled: true, cpu_percent: 50, memory_percent: 50 };
    if !limits::supported() {
        eprintln!("pulado: sem o systemd do usuário");
        return;
    }
    if let Err(e) = limits::apply(&on) {
        eprintln!("pulado: {e}");
        return;
    }
    let dir = std::env::temp_dir().join(format!("av-limits-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("neto");
    let mut command = tokio::process::Command::new("sh");
    command.args(["-c", "sleep 30 & echo $! > \"$0\"; wait"]).arg(&file);
    let mut child = process::spawn(&mut command).unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    let unit = format!("agent-vision-work-{}.service", std::process::id());
    let inside = group_of(&child.id().unwrap().to_string());
    // Mover um processo entre grupos pede escrita no ancestral comum dos dois. Fora do systemd do usuário (o CI roda
    // num serviço do sistema), o kernel recusa e o limite falha aberto: não há o que conferir.
    if !inside.ends_with(&unit) && !group_of("self").contains("/user@") {
        eprintln!("pulado: o processo de teste está fora do systemd do usuário ({})", group_of("self"));
        limits::apply(&ResourceLimits { enabled: false, ..on }).unwrap();
        child.terminate(Duration::from_secs(1)).await;
        std::fs::remove_dir_all(dir).unwrap();
        return;
    }
    assert!(inside.ends_with(&unit), "{inside}");
    assert_eq!(group_of(&std::fs::read_to_string(&file).unwrap()), inside);
    let cgroup = |name: &str| std::fs::read_to_string(format!("/sys/fs/cgroup{}/{name}", inside.trim_start_matches("0::"))).unwrap();
    assert_ne!(cgroup("memory.max").trim(), "max");
    assert!(!cgroup("cpu.max").starts_with("max"));

    // Desligado, quem está no grupo fica sem teto, e o próximo não entra.
    limits::apply(&ResourceLimits { enabled: false, ..on }).unwrap();
    assert_eq!(cgroup("memory.max").trim(), "max");
    assert!(cgroup("cpu.max").starts_with("max"));
    let mut next = process::spawn(tokio::process::Command::new("sleep").arg("30")).unwrap();
    assert!(!group_of(&next.id().unwrap().to_string()).ends_with(&unit));
    next.terminate(Duration::from_secs(1)).await;
    child.terminate(Duration::from_secs(1)).await;
    std::fs::remove_dir_all(dir).unwrap();
}
