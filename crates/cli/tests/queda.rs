//! A queda do daemon de verdade (`kill -9`, como na falta de memória): a CLI que ficou trabalhando sozinha sai antes de a tarefa
//! continuar em outra. Só no Linux; no Windows os jobs levam as CLIs junto com o daemon.
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A primeira responde o `initialize` (na sessão viva), abre a sessão e trabalha sem parar. A seguinte só anota se a primeira ainda
/// vivia. Fora de uma tarefa (a versão, os modelos), não faz nada.
const CLI: &str = r#"case " $* " in *" --output-format "*) ;; *) exit 0 ;; esac
[ "$AV_TASK" = 1 ] && [ -z "$AV_MCP_TOKEN" ] && exit 0
if [ -f "$ctl/primeira" ]; then
  [ -f "$ctl/segunda" ] && exit 1
  if ps -o stat= -p "$(cat "$ctl/primeira")" | grep -q '^[^Z]'; then echo juntas; else echo sozinha; fi > "$ctl/segunda.tmp"
  mv "$ctl/segunda.tmp" "$ctl/segunda"
  exit 1
fi
while read -r line; do
  case "$line" in
    *'"initialize"'*)
      id=$(printf '%s' "$line" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
      echo '{"type":"control_response","response":{"subtype":"success","request_id":"'"$id"'","response":{}}}' ;;
    *) break ;;
  esac
done
echo $$ > "$ctl/primeira"
echo '{"type":"system","subtype":"init","session_id":"s1","model":"fake"}'
exec sleep 300"#;

struct Scene {
    dir: tempfile::TempDir,
    addr: String,
    claude: PathBuf,
    live: &'static str,
    daemon: Option<Child>,
}

impl Scene {
    fn new(live: &'static str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let claude = av_fake_cli::sh(&dir.path().join("claude"), &format!("ctl='{}'\n{CLI}", dir.path().display()));
        let addr = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
        Self { dir, addr, claude, live, daemon: None }
    }

    /// Banco, pastas e endereço próprios: nunca o daemon de quem roda o teste.
    fn av(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_av"));
        cmd.args(args)
            .current_dir(self.dir.path())
            .env("AV_ADDR", &self.addr)
            .env("AV_DB", self.dir.path().join("av.db"))
            .env("AV_CLAUDE_BIN", &self.claude)
            .env("AV_LIVE_SESSIONS", self.live)
            .env("AV_RESUME_INTERRUPTED", "1")
            .env("AV_UPDATE_URL", "0")
            .env("HOME", self.dir.path())
            .env("XDG_DATA_HOME", self.dir.path().join("dados"))
            .env_remove("AV_TOKEN");
        cmd
    }

    fn start(&mut self) {
        self.daemon = Some(self.av(&["daemon"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
        until("o daemon subir", || self.av(&["daemon", "status"]).output().unwrap().status.success().then_some(()));
    }

    fn json(&self, args: &[&str]) -> serde_json::Value {
        let out = self.av(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.dir.path().join(name)).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = self.av(&["daemon", "stop"]).output();
        if let Some(daemon) = &mut self.daemon {
            let _ = daemon.kill();
            let _ = daemon.wait();
        }
        // Só sobra se o teste falhou: seriam 5 minutos rodando à toa.
        if let Some(pid) = self.read("primeira").filter(|pid| sleeping(pid)) {
            let _ = Command::new("kill").arg(pid).status();
        }
    }
}

fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "demorou demais: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// O `sleep` da CLI falsa ainda roda com este pid?
fn sleeping(pid: &str) -> bool {
    std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|args| args.starts_with(b"sleep\0"))
}

fn a_que_sobrou_sai_antes(live: &'static str) {
    let mut scene = Scene::new(live);
    scene.start();
    let id = scene.json(&["run", "claude", "trabalha", "--json"])["id"].as_str().unwrap().to_owned();
    until("a CLI abrir a sessão", || scene.json(&["show", &id, "--json"])["session_id"].as_str().map(str::to_owned));
    let first = until("a CLI trabalhar", || scene.read("primeira").filter(|pid| sleeping(pid)));

    let mut daemon = scene.daemon.take().unwrap();
    daemon.kill().unwrap();
    daemon.wait().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(sleeping(&first), "sem ninguém ouvindo, ela segue trabalhando");

    scene.start();
    assert_eq!(until("a tarefa continuar", || scene.read("segunda")), "sozinha");
    assert!(!sleeping(&first));
}

#[test]
fn depois_de_uma_queda_a_tarefa_continua_com_uma_cli_so_na_sessao_viva() {
    a_que_sobrou_sai_antes("10");
}

#[test]
fn depois_de_uma_queda_a_tarefa_continua_com_uma_cli_so_no_modo_por_turno() {
    a_que_sobrou_sai_antes("0");
}
