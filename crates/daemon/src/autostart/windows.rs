//! A tarefa agendada do próprio usuário, que roda quando ele entra no Windows.
//!
//! - **Sem administrador:** o gatilho e a tarefa são só de quem ligou, sem privilégio elevado (`LeastPrivilege`). Subir antes do login
//!   pediria a senha ou um administrador.
//! - **Sem janela:** o `av.exe` é um programa de console, e o agendador abriria um. O `conhost.exe --headless` roda sem a janela. A opção não
//!   é documentada pela Microsoft, e um antivírus de empresa pode estranhá-la. O `av` só abre o daemon solto ([`launch`]) e sai.
//! - **O agendador é chamado pelo COM dele, num PowerShell:** a resposta do `schtasks` muda com o idioma e com a página de código. O que
//!   vai e o que volta passa por variável de ambiente e base64, nunca dentro do script.

use super::{Settings, plain};

/// No `<Source>` da tarefa: sem ela, a tarefa não é nossa.
const MARK: &str = "<Source>av daemon autostart</Source>";

/// A definição da tarefa. `sid`: o identificador do usuário.
fn xml(settings: &Settings, sid: &str, system_root: &str) -> anyhow::Result<String> {
    let mut args = vec![settings.exe()?, "--addr", &settings.addr, "daemon", "autostart", "launch"];
    if let Some(db) = &settings.db {
        args.extend(["--db", db]);
    }
    if let Some(machines) = &settings.machines {
        args.extend(["--machines-addr", machines]);
    }
    let line = args.into_iter().map(|a| plain(a).map(quote)).collect::<anyhow::Result<Vec<_>>>()?.join(" ");
    let (sid, line, conhost) = (escape(sid), escape(&format!("--headless {line}")), escape(&format!("{system_root}\\System32\\conhost.exe")));
    Ok(format!(
        r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    {MARK}
    <Description>Sobe o daemon do agent-vision ao entrar no Windows. Para desfazer: av daemon autostart disable</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{sid}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{conhost}</Command>
      <Arguments>{line}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    ))
}

fn ours(xml: &str) -> bool {
    xml.contains(MARK)
}

/// O executável que a tarefa de [`xml`] abre.
fn executable(xml: &str) -> Option<String> {
    let args = xml.split_once("<Arguments>")?.1.split_once("</Arguments>")?.0;
    let args = unescape(args);
    // Um caminho do Windows não tem aspas: o que vem entre elas é ele inteiro.
    Some(args.strip_prefix("--headless \"")?.split_once('"')?.0.to_owned())
}

/// Um argumento entre aspas, pelas regras de `CommandLineToArgvW`: a barra só precisa dobrar antes de aspas.
fn quote(arg: &str) -> String {
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.push_str(&"\\".repeat(slashes));
    out.push('"');
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn unescape(text: &str) -> String {
    text.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

#[cfg(windows)]
pub use real::{Entry, launch};

#[cfg(windows)]
mod real {
    use std::path::PathBuf;
    use std::process::Stdio;

    use anyhow::{Context, bail, ensure};
    use base64::Engine;

    use super::super::{Settings, Status, not_ours};
    use crate::launch as daemon;

    const PREPARE: &str = "$ErrorActionPreference='Stop'; $s=New-Object -ComObject Schedule.Service; $s.Connect(); $f=$s.GetFolder('\\'); \
        $t=$f.GetTasks(1) | Where-Object { $_.Name -eq $env:TASK_NAME } | Select-Object -First 1; \
        function Out($x) { [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes([string]$x)) }; ";

    pub struct Entry {
        name: String,
        sid: String,
    }

    struct Found {
        enabled: bool,
        xml: String,
    }

    impl Entry {
        pub fn current() -> anyhow::Result<Self> {
            let sid = powershell("[Security.Principal.WindowsIdentity]::GetCurrent().User.Value", &[])?;
            ensure!(sid.starts_with("S-1-"), "não deu para saber o identificador do usuário do Windows");
            // As tarefas de todos os usuários dividem a mesma pasta.
            Ok(Self { name: format!("agent-vision-autostart-{sid}"), sid })
        }

        fn run(&self, script: &str, vars: &[(&str, &str)]) -> anyhow::Result<String> {
            let vars: Vec<_> = vars.iter().copied().chain([("TASK_NAME", self.name.as_str())]).collect();
            powershell(&format!("{PREPARE}{script}"), &vars)
        }

        fn find(&self) -> anyhow::Result<Option<Found>> {
            let out = self.run("if ($t) { \"$([int]$t.Enabled) $(Out $t.Xml)\" }", &[])?;
            let Some((enabled, xml)) = out.split_once(' ') else { return Ok(None) };
            let xml = base64::engine::general_purpose::STANDARD.decode(xml.trim()).context("resposta inesperada do agendador")?;
            Ok(Some(Found { enabled: enabled != "0", xml: String::from_utf8(xml)? }))
        }

        fn place(&self) -> String {
            format!("a tarefa agendada {}", self.name)
        }

        /// A nossa tarefa existe. Uma de outro dono é erro.
        fn exists(&self) -> anyhow::Result<bool> {
            match self.find()? {
                Some(found) if !super::ours(&found.xml) => Err(not_ours(&self.place())),
                found => Ok(found.is_some()),
            }
        }

        pub fn enable(&self, settings: &Settings) -> anyhow::Result<()> {
            let root = std::env::var("SystemRoot").context("o Windows não informou a pasta dele (SystemRoot)")?;
            let xml = base64::engine::general_purpose::STANDARD.encode(super::xml(settings, &self.sid, &root)?);
            // 2 só cria, 4 só atualiza: uma tarefa que apareça no meio não é trocada. 3 é o login do próprio usuário.
            let flags = if self.exists()? { "4" } else { "2" };
            self.run(
                "$x=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($env:TASK_XML)); \
                 [void]$f.RegisterTask($env:TASK_NAME, $x, [int]$env:TASK_FLAGS, $null, $null, 3)",
                &[("TASK_XML", &xml), ("TASK_FLAGS", flags)],
            )
            .map(drop)
        }

        pub fn disable(&self) -> anyhow::Result<bool> {
            if !self.exists()? {
                return Ok(false);
            }
            self.run("$f.DeleteTask($env:TASK_NAME, 0)", &[]).map(|_| true)
        }

        pub fn status(&self) -> anyhow::Result<Status> {
            let found = self.find()?;
            let foreign = found.as_ref().is_some_and(|f| !super::ours(&f.xml));
            let found = found.filter(|_| !foreign);
            Ok(Status {
                enabled: found.as_ref().is_some_and(|f| f.enabled),
                executable: found.and_then(|f| super::executable(&f.xml)),
                place: self.name.clone(),
                foreign,
                before_login: Some(false),
            })
        }

        pub fn start(&self) -> anyhow::Result<()> {
            ensure!(self.exists()?, "{} não existe", self.place());
            self.run("[void]$t.Run($null)", &[]).map(drop)
        }

        /// A tarefa só abre o daemon e termina: ela não diz se ele subiu.
        pub fn failed(&self) -> bool {
            false
        }
    }

    fn powershell(script: &str, vars: &[(&str, &str)]) -> anyhow::Result<String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .envs(vars.iter().copied())
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .context("não deu para abrir o PowerShell")?;
        if !out.status.success() {
            bail!("o agendador de tarefas recusou o pedido: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(String::from_utf8(out.stdout).context("resposta inesperada do PowerShell")?.trim().to_owned())
    }

    /// O que a tarefa roda: abre o daemon solto, como a CLI, e sai.
    pub async fn launch(addr: &str, db: Option<PathBuf>, machines: Option<String>) -> anyhow::Result<()> {
        if daemon::health(addr).await.is_some() {
            return Ok(());
        }
        let logs = db.as_deref().and_then(crate::logging::dir_for).unwrap_or_else(crate::logging::dir);
        let stderr = daemon::Stderr::open_in(&logs)?;
        daemon::start(addr, &stderr, daemon::START_WAIT, || {
            let mut cmd = std::process::Command::new(std::env::current_exe()?);
            cmd.args(["--addr", addr, "daemon"]);
            if let Some(db) = &db {
                cmd.env("AV_DB", db);
            }
            if let Some(machines) = &machines {
                cmd.env("AV_MACHINES_ADDR", machines);
            }
            Ok(daemon::detached(&mut cmd, &stderr)?)
        })
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            exe: r"C:\Users\Zé & Cia\av.exe".into(),
            addr: "127.0.0.1:7999".into(),
            db: Some(r"D:\meus dados\av.db".into()),
            machines: Some("0.0.0.0:7320".into()),
            path: None,
        }
    }

    #[test]
    fn a_tarefa_e_so_do_usuario_sem_elevar_e_sem_janela() {
        let xml = xml(&settings(), "S-1-5-21-1-2-3-1001", r"C:\Windows").unwrap();
        assert!(ours(&xml));
        assert_eq!(xml.matches("<UserId>S-1-5-21-1-2-3-1001</UserId>").count(), 2, "no gatilho e em quem roda");
        for part in [
            "<RunLevel>LeastPrivilege</RunLevel>",
            "<LogonType>InteractiveToken</LogonType>",
            r"<Command>C:\Windows\System32\conhost.exe</Command>",
            "<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>",
        ] {
            assert!(xml.contains(part), "{part}");
        }
        let args = unescape(xml.split_once("<Arguments>").unwrap().1.split_once("</Arguments>").unwrap().0);
        assert_eq!(
            args,
            r#"--headless "C:\Users\Zé & Cia\av.exe" "--addr" "127.0.0.1:7999" "daemon" "autostart" "launch" "--db" "D:\meus dados\av.db" "--machines-addr" "0.0.0.0:7320""#
        );
        assert!(xml.contains("Zé &amp; Cia"), "escapado no XML");
        assert_eq!(executable(&xml).as_deref(), Some(r"C:\Users\Zé & Cia\av.exe"));
    }

    #[test]
    fn tarefa_de_outro_dono_nao_e_nossa() {
        assert!(!ours("<Task><RegistrationInfo><Author>casa</Author></RegistrationInfo></Task>"));
        assert_eq!(executable("<Task><Arguments>/c av daemon</Arguments></Task>"), None);
    }

    #[test]
    fn aspas_e_barras_do_argumento() {
        assert_eq!(quote(r"C:\a b\"), r#""C:\a b\\""#);
        assert_eq!(quote(r#"a"b\"c"#), r#""a\"b\\\"c""#);
        assert_eq!(quote(""), r#""""#);
        let mut bad = settings();
        bad.machines = Some("a\nb".into());
        assert!(xml(&bad, "S-1", "C:").is_err());
    }
}
