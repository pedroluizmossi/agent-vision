//! A unidade do systemd do usuário, em `<pasta de configuração>/systemd/user`.

use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use av_core::systemd;

use super::{Settings, Status, not_ours, plain};

const NAME: &str = "agent-vision-autostart.service";
/// A primeira linha do arquivo: sem ela, ele não é nosso.
const MARK: &str = "# Criado por `av daemon autostart enable`, que o reescreve. Para mudar algo, use `systemctl --user edit`.";
/// O prazo dos serviços (`AV_SERVICE_STOP_SECS`, 10 s) e uma folga, como o `av daemon stop`.
const STOP: Duration = Duration::from_secs(25);

pub struct Entry {
    name: String,
    path: PathBuf,
}

impl Entry {
    pub fn current() -> anyhow::Result<Self> {
        Self::named(NAME)
    }

    fn named(name: &str) -> anyhow::Result<Self> {
        let dir = dirs::config_dir().context("não deu para achar a pasta de configuração do usuário")?;
        Ok(Self { name: name.to_owned(), path: dir.join("systemd/user").join(name) })
    }

    /// O texto da unidade; `None` se ela não existe. Um arquivo que não é nosso é erro.
    fn read(&self) -> anyhow::Result<Option<String>> {
        let foreign = || not_ours(&self.path.display().to_string());
        match std::fs::symlink_metadata(&self.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("falha ao ler {}", self.path.display())),
            // Um link (o `systemctl mask` cria um) é de quem o pôs ali.
            Ok(meta) if !meta.is_file() => return Err(foreign()),
            Ok(_) => {}
        }
        let text = std::fs::read(&self.path).with_context(|| format!("falha ao ler {}", self.path.display()))?;
        match String::from_utf8(text) {
            Ok(text) if text.lines().next() == Some(MARK) => Ok(Some(text)),
            _ => Err(foreign()),
        }
    }

    pub fn enable(&self, settings: &Settings) -> anyhow::Result<()> {
        ready()?;
        let text = text(settings)?;
        let before = self.read()?;
        if before.is_none() {
            // Uma de mesmo nome em outra pasta (`/etc/systemd/user`) ficaria escondida por esta.
            let other = systemd::show(&self.name, "FragmentPath").map_err(|e| anyhow!(e))?;
            if !other.is_empty() && std::path::Path::new(&other) != self.path {
                return Err(not_ours(&other));
            }
        }
        let dir = self.path.parent().context("a unidade não tem pasta")?;
        std::fs::create_dir_all(dir).with_context(|| format!("falha ao criar {}", dir.display()))?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(text.as_bytes())?;
        if before.is_some() {
            file.persist(&self.path).map_err(|e| e.error)?;
        } else {
            // Alguém pode ter criado o arquivo desde a leitura.
            file.persist_noclobber(&self.path).map_err(|e| e.error).with_context(|| format!("falha ao criar {}", self.path.display()))?;
        }
        let enabled = systemctl(&["daemon-reload"]).and_then(|()| systemctl(&["enable", "--quiet", &self.name]));
        if enabled.is_err() && before.is_none() {
            let _ = std::fs::remove_file(&self.path);
            let _ = systemctl(&["daemon-reload"]);
        }
        enabled
    }

    pub fn disable(&self) -> anyhow::Result<bool> {
        if self.read()?.is_none() {
            return Ok(false);
        }
        ready()?;
        systemctl(&["disable", "--quiet", &self.name])?;
        std::fs::remove_file(&self.path).with_context(|| format!("falha ao apagar {}", self.path.display()))?;
        systemctl(&["daemon-reload"])?;
        Ok(true)
    }

    pub fn status(&self) -> anyhow::Result<Status> {
        let place = self.path.display().to_string();
        let before_login = linger();
        let (text, foreign) = match self.read() {
            Ok(text) => (text, false),
            Err(_) if self.path.symlink_metadata().is_ok() => (None, true),
            Err(e) => return Err(e),
        };
        let Some(text) = text else { return Ok(Status { enabled: false, executable: None, place, foreign, before_login }) };
        ready()?;
        let enabled = systemd::show(&self.name, "UnitFileState").map_err(|e| anyhow!(e))? == "enabled";
        Ok(Status { enabled, executable: executable(&text), place, foreign, before_login })
    }

    pub fn start(&self) -> anyhow::Result<()> {
        // Depois de várias quedas seguidas, o systemd recusa até um pedido de quem usa.
        let _ = systemctl(&["reset-failed", &self.name]);
        systemctl(&["start", &self.name])
    }

    pub fn failed(&self) -> bool {
        systemd::show(&self.name, "ActiveState").is_ok_and(|state| state == "failed")
    }
}

fn ready() -> anyhow::Result<()> {
    if !systemd::available() {
        bail!("não há um systemd do usuário nesta sessão (num container ou depois de um `su`, por exemplo); entre direto com o usuário, pela tela ou por SSH");
    }
    Ok(())
}

fn systemctl(args: &[&str]) -> anyhow::Result<()> {
    let mut command = Command::new("systemctl");
    command.arg("--user").args(args);
    systemd::run(command).map(drop).map_err(|e| anyhow!(e))
}

/// O systemd do usuário sobe com o computador e continua sem ninguém na sessão.
fn linger() -> Option<bool> {
    // SAFETY: só lê o usuário do processo.
    let uid = unsafe { libc::getuid() };
    let mut command = Command::new("loginctl");
    command.args(["show-user", "--property=Linger", "--value"]).arg(uid.to_string());
    match systemd::run(command).ok()?.trim() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

fn text(settings: &Settings) -> anyhow::Result<String> {
    let (unit, service): (Vec<_>, Vec<_>) = crate::launch::keep_alive(STOP).into_iter().partition(|p| p.starts_with("StartLimit"));
    let mut out = format!("{MARK}\n[Unit]\nDescription=agent-vision: daemon que sobe sozinho\n{}\n\n[Service]\nType=exec\n", unit.join("\n"));
    let exe = settings.exe()?;
    if exe.contains(['"', '\'', '\\']) {
        bail!("o systemd não abre um executável com aspas ou barra invertida no caminho ({exe}); mude o av de pasta");
    }
    // O `:` desliga a troca de `$VARIÁVEL` no comando.
    out += &format!("ExecStart=\":{}\" daemon\n", escape(exe));
    let vars = [
        ("AV_ADDR", Some(&settings.addr)),
        ("AV_DB", settings.db.as_ref()),
        ("AV_MACHINES_ADDR", settings.machines.as_ref()),
        ("PATH", settings.path.as_ref()),
    ];
    for (name, value) in vars {
        if let Some(value) = value {
            out += &format!("Environment=\"{name}={}\"\n", escape(plain(value)?));
        }
    }
    // O erro fatal fica no journal: o arquivo do [`crate::launch::Stderr`] sumiria com a pasta dos logs, e a unidade não abriria mais.
    out += &service.join("\n");
    out += "\n\n[Install]\nWantedBy=default.target\n";
    Ok(out)
}

/// Para dentro de aspas duplas num arquivo de unidade (systemd.syntax(7)); o `%` começa um especificador.
fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%")
}

/// O executável do `ExecStart` que [`text`] escreveu.
fn executable(text: &str) -> Option<String> {
    let mut chars = text.lines().find_map(|l| l.strip_prefix("ExecStart=\":"))?.chars();
    let mut out = String::new();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            // O [`text`] dobra o `%`, e recusa aspas e barra.
            '%' => out.push(chars.next()?),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(exe: &str) -> Settings {
        Settings {
            exe: exe.into(),
            addr: "127.0.0.1:7999".into(),
            db: Some("/dados do av/50% \"x\" d'a\\b $HOME.db".into()),
            machines: Some("0.0.0.0:7320".into()),
            path: Some("/usr/bin:/bin".into()),
        }
    }

    #[test]
    fn a_unidade_leva_o_ambiente_com_espaco_aspas_e_porcento() {
        let text = text(&settings("/opt/meu av/50%d$e/av")).unwrap();
        assert!(text.starts_with(MARK));
        for line in [
            r#"ExecStart=":/opt/meu av/50%%d$e/av" daemon"#,
            r#"Environment="AV_DB=/dados do av/50%% \"x\" d'a\\b $HOME.db""#,
            r#"Environment="AV_ADDR=127.0.0.1:7999""#,
            r#"Environment="AV_MACHINES_ADDR=0.0.0.0:7320""#,
            "Restart=on-failure",
            "KillMode=mixed",
            "TimeoutStopSec=25",
            "WantedBy=default.target",
        ] {
            assert!(text.lines().any(|l| l == line), "{line}\n{text}");
        }
        let limit = text.find("StartLimitBurst").unwrap();
        assert!(text.find("[Unit]").unwrap() < limit && limit < text.find("[Service]").unwrap(), "essa diretiva só vale em [Unit]");
        assert_eq!(executable(&text).as_deref(), Some("/opt/meu av/50%d$e/av"));
    }

    #[test]
    fn quebra_de_linha_nao_abre_outra_diretiva() {
        let mut bad = settings("/av");
        bad.machines = Some("x\nExecStartPre=/bin/false".into());
        assert!(text(&bad).is_err());
        assert!(text(&settings("/a\nb")).is_err());
    }

    #[test]
    fn recusa_o_executavel_que_o_systemd_nao_abriria() {
        for path in ["/a\"b/av", "/d'água/av", "/a\\b/av"] {
            assert!(text(&settings(path)).unwrap_err().to_string().contains("mude o av de pasta"), "{path}");
        }
    }

    #[test]
    fn nao_le_nem_apaga_o_que_nao_criou() {
        let dir = tempfile::tempdir().unwrap();
        let entry = Entry { name: "av-teste.service".into(), path: dir.path().join("av-teste.service") };
        assert!(!entry.disable().unwrap(), "nada a desligar");
        let of_someone = "[Service]\nExecStart=/bin/true\n";
        std::fs::write(&entry.path, of_someone).unwrap();
        for error in [entry.read().map(drop), entry.disable().map(drop)] {
            assert!(error.unwrap_err().to_string().contains("não foi criado por"));
        }
        assert_eq!(std::fs::read_to_string(&entry.path).unwrap(), of_someone);
        let status = entry.status().unwrap();
        assert!(status.foreign && !status.enabled);
        // Um link para um arquivo nosso também é de quem o pôs ali.
        let real = dir.path().join("real");
        std::fs::write(&real, format!("{MARK}\n")).unwrap();
        std::fs::remove_file(&entry.path).unwrap();
        std::os::unix::fs::symlink(&real, &entry.path).unwrap();
        assert!(entry.read().is_err());
    }

    /// Com o systemd de quem roda o teste, numa unidade só dele; sem um, pula.
    #[test]
    fn liga_sobe_consulta_e_desliga_uma_unidade_de_verdade() {
        use std::os::unix::fs::PermissionsExt;
        if !systemd::available() {
            eprintln!("pulado: sem systemd do usuário");
            return;
        }
        struct Clean(Entry);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = systemctl(&["stop", &self.0.name]);
                let _ = self.0.disable();
                let _ = systemctl(&["reset-failed", &self.0.name]);
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("pasta com espaço, 50% e $HOME");
        std::fs::create_dir(&folder).unwrap();
        let exe = folder.join("av falso");
        std::fs::write(&exe, "#!/bin/sh\nprintf '%s\\n' \"$1\" \"$AV_ADDR\" \"$AV_DB\" \"$AV_MACHINES_ADDR\" > \"$0.saida\"\nexec sleep 60\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();

        let clean = Clean(Entry::named(&format!("av-teste-{}.service", uuid::Uuid::new_v4())).unwrap());
        let entry = &clean.0;
        assert!(!entry.status().unwrap().enabled);
        let settings = settings(exe.to_str().unwrap());
        entry.enable(&settings).unwrap();
        entry.enable(&settings).unwrap();
        let status = entry.status().unwrap();
        assert!(status.enabled && !status.foreign);
        assert_eq!(status.executable.as_deref(), exe.to_str());
        entry.start().unwrap();
        let out = folder.join("av falso.saida");
        let began = std::time::Instant::now();
        let expected = format!("daemon\n127.0.0.1:7999\n{}\n0.0.0.0:7320\n", settings.db.as_ref().unwrap());
        while std::fs::read_to_string(&out).unwrap_or_default() != expected {
            assert!(began.elapsed() < Duration::from_secs(10), "{:?}", std::fs::read_to_string(&out));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(entry.disable().unwrap());
        assert!(!entry.path.exists() && !entry.status().unwrap().enabled);
        assert_eq!(systemd::show(&entry.name, "ActiveState").unwrap(), "active", "desligar não para o que está no ar");
        assert!(!entry.disable().unwrap());
    }
}
