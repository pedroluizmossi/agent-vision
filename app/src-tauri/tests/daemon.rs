//! O daemon do app (ADR 0112): o executável dele com o argumento `daemon`, sem janela nem display.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Daemon {
    dir: tempfile::TempDir,
    addr: String,
    child: Child,
}

impl Daemon {
    /// Banco, pastas e endereço próprios: nunca o daemon de quem roda o teste.
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let addr = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_agent-vision-app"));
        for name in ["DISPLAY", "WAYLAND_DISPLAY", "AV_TOKEN", "AV_EMBEDDED_DAEMON"] {
            cmd.env_remove(name);
        }
        let child = cmd
            .arg("daemon")
            .env("AV_ADDR", &addr)
            .env("AV_DB", dir.path().join("av.db"))
            .env("AV_UPDATE_URL", "0")
            .env("HOME", dir.path())
            .env("USERPROFILE", dir.path())
            .env("XDG_DATA_HOME", dir.path().join("dados"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Self { dir, addr, child }
    }

    fn request(&self, method: &str, path: &str) -> Option<(u16, serde_json::Value)> {
        let token = std::fs::read_to_string(self.dir.path().join("token")).ok()?;
        let mut stream = TcpStream::connect(&self.addr).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let (addr, token) = (&self.addr, token.trim());
        write!(stream, "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").ok()?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).ok()?;
        let (head, body) = answer.split_once("\r\n\r\n")?;
        Some((head.split(' ').nth(1)?.parse().ok()?, serde_json::from_str(body).ok()?))
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "demorou demais: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn o_executavel_do_app_roda_so_o_daemon_e_sai_por_bem_quando_a_ui_pede() {
    let mut daemon = Daemon::open();
    let (status, health) = until("o daemon responder", || {
        assert!(daemon.child.try_wait().unwrap().is_none(), "saiu antes de responder");
        daemon.request("GET", "/api/health")
    });
    assert_eq!((status, &health["started_by"], &health["automations"]), (200, &"app".into(), &0.into()), "{health}");
    assert_eq!(daemon.request("POST", "/api/shutdown").map(|(status, _)| status), Some(202));
    let exit = until("o daemon sair", || daemon.child.try_wait().unwrap());
    assert!(exit.success(), "sair com erro faria o systemd subir ele de novo: {exit}");
}
