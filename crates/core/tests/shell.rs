//! `av_core::shell` (o shell do daemon e a sintaxe dos comandos), os comandos dos perfis de serviço em cada
//! sintaxe e as regras de programa do Windows (`av_core::process`). Fica fora dos testes de unidade para rodar
//! também no CI do Windows, onde o resto dos testes do core ainda depende de shell POSIX.

use std::path::{Path, PathBuf};

use av_core::service_profiles::jdk::JdkLocations;
use av_core::service_profiles::{SuggestContext, suggestions_with};
use av_core::shell::{Shell, ShellKind, Syntax, encode_powershell, quote_windows_arg};

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// `which` de mentira: só acha os nomes dados, em `C:\bin`.
#[cfg(windows)]
fn finder(found: &'static [&'static str]) -> impl Fn(&Path) -> Option<PathBuf> {
    move |name: &Path| {
        let name = name.to_str()?;
        found.contains(&name).then(|| PathBuf::from(format!(r"C:\bin\{name}.exe")))
    }
}

// Os caminhos `C:\...` só se dividem em pastas no Windows (o nome do programa sai do último componente).
#[cfg(windows)]
#[test]
fn no_windows_o_padrao_e_pwsh_depois_powershell_depois_comspec() {
    let comspec = || Some(r"C:\Windows\system32\cmd.exe".into());
    let pwsh = Shell::windows(None, finder(&["pwsh", "powershell"]), comspec());
    assert_eq!((pwsh.program, pwsh.kind), (PathBuf::from(r"C:\bin\pwsh.exe"), ShellKind::PowerShell));
    let ps = Shell::windows(None, finder(&["powershell"]), comspec());
    assert_eq!((ps.program, ps.kind), (PathBuf::from(r"C:\bin\powershell.exe"), ShellKind::PowerShell));
    let cmd = Shell::windows(None, finder(&[]), comspec());
    assert_eq!((cmd.program, cmd.kind), (PathBuf::from(r"C:\Windows\system32\cmd.exe"), ShellKind::Cmd));
    let nada = Shell::windows(None, finder(&[]), None);
    assert_eq!((nada.program, nada.kind), (PathBuf::from("cmd.exe"), ShellKind::Cmd));
}

#[cfg(windows)]
#[test]
fn av_shell_ganha_e_a_sintaxe_sai_do_nome() {
    let comspec = || Some(r"C:\Windows\system32\cmd.exe".into());
    // Nome achado no PATH vira o caminho; o resto da escolha não conta.
    let bash = Shell::windows(Some("bash".into()), finder(&["bash", "pwsh"]), comspec());
    assert_eq!((bash.program, bash.kind), (PathBuf::from(r"C:\bin\bash.exe"), ShellKind::Posix));
    // Não achado: fica como veio (o erro de abrir diz o resto).
    let cmd = Shell::windows(Some(r"D:\x\CMD.EXE".into()), finder(&["pwsh"]), comspec());
    assert_eq!((cmd.program, cmd.kind), (PathBuf::from(r"D:\x\CMD.EXE"), ShellKind::Cmd));
    let ps = Shell::windows(Some(r"C:\Program Files\PowerShell\7\pwsh.exe".into()), finder(&[]), comspec());
    assert_eq!(ps.kind, ShellKind::PowerShell);
    // Vazio conta como ausente.
    assert_eq!(Shell::windows(Some("".into()), finder(&["pwsh"]), comspec()).kind, ShellKind::PowerShell);
}

#[test]
fn no_unix_a_sintaxe_e_sempre_posix() {
    let unix = Shell::unix(Some("/usr/bin/pwsh".into()), Some("/bin/zsh".into()));
    assert_eq!((unix.program, unix.kind), (PathBuf::from("/usr/bin/pwsh"), ShellKind::Posix));
}

#[test]
fn argumentos_do_terminal_e_do_comando_por_sintaxe() {
    let shell = |kind| Shell { program: "x".into(), kind };
    assert_eq!(shell(ShellKind::Posix).interactive_args(), ["-l"]);
    assert_eq!(shell(ShellKind::PowerShell).interactive_args(), ["-NoLogo"]);
    assert!(shell(ShellKind::Cmd).interactive_args().is_empty());

    let command = r#"echo "oi" & dir C:\Temp\"#;
    assert_eq!(shell(ShellKind::Posix).command_argv(command).unwrap(), ["-lc", command]);
    let ps = shell(ShellKind::PowerShell).command_argv(command).unwrap();
    assert_eq!(ps, ["-NoLogo", "-EncodedCommand", &encode_powershell(command)]);
    assert!(shell(ShellKind::Cmd).command_argv(command).is_none());
    // A linha crua: o cmd recebe o texto como foi escrito; os outros, pelas regras do `CommandLineToArgvW`.
    assert_eq!(shell(ShellKind::Cmd).command_line(command), format!("/s /c \"{command}\""));
    assert_eq!(shell(ShellKind::Posix).command_line(command), r#"-lc "echo \"oi\" & dir C:\Temp\\""#);
    assert_eq!(shell(ShellKind::PowerShell).command_line("x"), format!("-NoLogo -EncodedCommand {}", encode_powershell("x")));
}

#[test]
fn base64_do_powershell_e_aspas_do_windows() {
    // Conferido com `[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes('Get-Date'))`.
    assert_eq!(encode_powershell("Get-Date"), "RwBlAHQALQBEAGEAdABlAA==");
    assert_eq!(encode_powershell("ação"), "YQDnAOMAbwA=");
    assert_eq!(quote_windows_arg("simples"), "simples");
    assert_eq!(quote_windows_arg(""), r#""""#);
    assert_eq!(quote_windows_arg("com espaço"), r#""com espaço""#);
    assert_eq!(quote_windows_arg(r#"a"b"#), r#""a\"b""#);
    assert_eq!(quote_windows_arg(r"C:\a b\"), r#""C:\a b\\""#);
    assert_eq!(quote_windows_arg(r#"x\"y z"#), r#""x\\\"y z""#);
}

#[test]
fn sintaxe_dos_perfis() {
    let ps = Syntax { kind: ShellKind::PowerShell, windows: true };
    let cmd = Syntax { kind: ShellKind::Cmd, windows: true };
    let bash = Syntax { kind: ShellKind::Posix, windows: true };
    assert_eq!(Syntax::UNIX.wrapper_file("mvnw"), "mvnw");
    assert_eq!(bash.wrapper_file("gradlew"), "gradlew");
    assert_eq!(ps.wrapper_file("mvnw"), "mvnw.cmd");
    assert_eq!(cmd.wrapper_file("gradlew"), "gradlew.bat");
    assert_eq!(ps.relative(0, "mvnw.cmd"), "./mvnw.cmd");
    assert_eq!(ps.relative(2, "mvnw.cmd"), "../../mvnw.cmd");
    assert_eq!(cmd.relative(1, ".venv/Scripts/python.exe"), r"..\.venv\Scripts\python.exe");
    assert_eq!(Syntax::UNIX.arg("-Dx.y=a,b"), "-Dx.y=a,b");
    assert_eq!(ps.arg("-Dx.y=a,b"), "'-Dx.y=a,b'");
    assert_eq!(ps.arg("-Ph2"), "-Ph2");
    assert_eq!(cmd.arg("-Dx.y=a,b"), r#""-Dx.y=a,b""#);
    assert_eq!(cmd.arg("-Dx.y"), "-Dx.y");
    assert_eq!(Syntax::UNIX.and_then("a", "b"), "a && b");
    assert_eq!(cmd.and_then("a", "b"), "a && b");
    assert_eq!(ps.and_then("a", "b"), "a; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; b");
    assert_eq!((Syntax::UNIX.python(), bash.python()), ("python3", "python"));
}

const BOOT_POM: &str = r#"<project>
  <parent><artifactId>spring-boot-starter-parent</artifactId></parent>
  <artifactId>pedidos</artifactId>
  <build><plugins><plugin><artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build>
</project>"#;

fn commands(root: &Path, syntax: Syntax) -> Vec<(String, String)> {
    let ctx = SuggestContext::with_jdks(JdkLocations::default()).with_syntax(syntax);
    suggestions_with(root, &ctx).into_iter().map(|s| (s.input.cwd, s.input.command)).collect()
}

#[test]
fn spring_no_windows_usa_o_mvnw_cmd_e_aspas_do_shell() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "pom.xml", "<project><artifactId>raiz</artifactId><packaging>pom</packaging></project>");
    write(root, "api/pom.xml", BOOT_POM);
    write(root, "mvnw", "#!/bin/sh");
    write(
        root,
        ".run/api.run.xml",
        r#"<component name="ProjectRunConfigurationManager"><configuration name="API dev" type="MavenRunConfiguration">
<MavenSettings><option name="myGeneralSettings" /><option name="myRunnerSettings" /><option name="myRunnerParameters">
<MavenRunnerParameters><option name="goals"><list><option value="spring-boot:run" /></list></option>
<option name="profilesMap"><map /></option><option name="workingDirPath" value="$PROJECT_DIR$/api" />
<option name="cmdOptions" value="-Dspring-boot.run.profiles=dev,local" /></MavenRunnerParameters></option></MavenSettings>
</configuration></component>"#,
    );
    let ps = Syntax { kind: ShellKind::PowerShell, windows: true };
    let cmd = Syntax { kind: ShellKind::Cmd, windows: true };
    // Só o `mvnw` do Unix: no Windows fora do POSIX ele não serve, e o comando cai no `mvn`.
    assert_eq!(commands(root, Syntax::UNIX)[0], ("api".into(), "../mvnw spring-boot:run".into()));
    assert_eq!(commands(root, ps)[0], ("api".into(), "mvn spring-boot:run".into()));
    write(root, "mvnw.cmd", "@echo off");
    assert_eq!(commands(root, ps)[0], ("api".into(), "../mvnw.cmd spring-boot:run".into()));
    assert_eq!(commands(root, cmd)[0], ("api".into(), r"..\mvnw.cmd spring-boot:run".into()));
    let runs: Vec<String> = commands(root, ps).into_iter().map(|(_, c)| c).filter(|c| c.contains("profiles")).collect();
    // Só quando a configuração do IntelliJ é reconhecida; o argumento vai entre aspas simples.
    for command in runs {
        assert!(command.contains("'-Dspring-boot.run.profiles=dev,local'"), "{command}");
    }
}

#[test]
fn python_no_windows_usa_o_python_do_scripts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "admin/manage.py", "os.environ.setdefault('DJANGO_SETTINGS_MODULE', 'x')\nexecute_from_command_line(sys.argv)\n");
    write(root, "admin/pyproject.toml", "[project]\nname = \"admin\"\n");
    let ps = Syntax { kind: ShellKind::PowerShell, windows: true };
    let cmd = Syntax { kind: ShellKind::Cmd, windows: true };
    assert_eq!(commands(root, Syntax::UNIX)[0].1, "python3 manage.py runserver");
    assert_eq!(commands(root, ps)[0].1, "python manage.py runserver");
    write(root, ".venv/pyvenv.cfg", "version = 3.13");
    assert_eq!(commands(root, Syntax::UNIX)[0].1, "../.venv/bin/python manage.py runserver");
    assert_eq!(commands(root, ps)[0].1, "../.venv/Scripts/python.exe manage.py runserver");
    assert_eq!(commands(root, cmd)[0].1, r"..\.venv\Scripts\python.exe manage.py runserver");
}

#[test]
fn java_no_powershell_sem_substituicao_posix_e_nada_no_cmd() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "pom.xml", "<project><artifactId>ferramenta</artifactId></project>");
    write(root, "mvnw.cmd", "@echo off");
    write(root, "src/main/java/com/x/Ferramenta.java", "package com.x;\npublic class Ferramenta {\n  public static void main(String[] args) {}\n}\n");
    let ps = Syntax { kind: ShellKind::PowerShell, windows: true };
    assert_eq!(
        commands(root, ps)[0].1,
        "./mvnw.cmd -q compile dependency:build-classpath '-Dmdep.outputFile=target/av-classpath.txt' '-Dmdep.includeScope=runtime'; \
         if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; \
         java -cp \"target/classes;$((Get-Content target/av-classpath.txt -Raw).Trim())\" com.x.Ferramenta"
    );
    assert!(commands(root, Syntax { kind: ShellKind::Cmd, windows: true }).is_empty());
    // Com o assembly, o jar mais novo pelo `Get-ChildItem`.
    write(
        root,
        "pom.xml",
        "<project><artifactId>ferramenta</artifactId><build><plugins><plugin><artifactId>maven-assembly-plugin</artifactId>\
         <configuration><descriptorRefs><descriptorRef>jar-with-dependencies</descriptorRef></descriptorRefs>\
         <archive><manifest><mainClass>com.x.Ferramenta</mainClass></manifest></archive></configuration></plugin></plugins></build></project>",
    );
    assert_eq!(
        commands(root, ps)[0].1,
        "./mvnw.cmd -q package -DskipTests; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; \
         java -jar (Get-ChildItem target/*-jar-with-dependencies.jar | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName"
    );
}

#[cfg(windows)]
mod windows {
    use std::path::Path;

    use av_core::process::{check_pty_args, is_batch, resolve_program, spawn_error};

    #[test]
    fn programa_pelo_nome_acha_o_cmd_do_path() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("ferramenta.cmd"), "@echo off\r\necho oi\r\n").unwrap();
        // Relativo à pasta dada, com o `PATHEXT`.
        let found = resolve_program(Path::new("./ferramenta"), dir.path());
        assert!(found.ends_with("ferramenta.cmd"), "{}", found.display());
        assert!(is_batch(&found));
        // `cmd` do sistema, pelo `PATH`.
        assert!(resolve_program(Path::new("cmd"), dir.path()).is_absolute());
        // Não achado: volta como veio.
        assert_eq!(resolve_program(Path::new("nao-existe-av"), dir.path()), Path::new("nao-existe-av"));
    }

    #[test]
    fn cmd_com_argumento_perigoso_nao_abre_e_a_mensagem_explica() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("eco.cmd");
        std::fs::write(&script, "@echo off\r\necho %*\r\n").unwrap();
        // O `Command` do Rust recusa (não afrouxamos) e a mensagem diz por quê.
        let err = std::process::Command::new(&script).arg("linha\nquebrada").output().unwrap_err();
        let message = spawn_error(&script, &err);
        assert!(message.contains("cmd.exe"), "{message}");
        // Argumento comum passa.
        let out = std::process::Command::new(&script).arg("simples").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "simples");
        // No PTY, só argumentos simples.
        assert!(check_pty_args(&script, &["--resume", "1234-abcd", r"C:\x\y.json"]).is_ok());
        for bad in [r#"{"a":1}"#, "a&b", "%PATH%", "com espaço", ""] {
            assert!(check_pty_args(&script, &[bad]).unwrap_err().contains("cmd.exe"), "{bad}");
        }
        assert!(check_pty_args(Path::new(r"C:\x\claude.exe"), &[r#"{"a":1}"#]).is_ok());
    }

    #[test]
    fn statusline_e_hooks_instalam_e_saem_no_windows() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("claude");
        let claude = home.join(".claude");
        let limits = dir.path().join("limits");
        std::fs::create_dir_all(&claude).unwrap();
        av_core::statusline::install(&claude, &limits).unwrap();
        let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(claude.join("settings.json")).unwrap()).unwrap();
        assert!(settings["statusLine"]["command"].as_str().unwrap().contains("powershell.exe"));
        let places = av_core::cli_link::Places::new(&home, None, &dir.path().join("codex"), &dir.path().join("omp"));
        let target = Some((Path::new(r"C:\av.exe"), "127.0.0.1:7317", Path::new(r"C:\av.db")));
        av_core::cli_hooks::set(&places, av_core::AgentKind::Codex, target).unwrap();
        assert!(av_core::cli_hooks::installed(&places, av_core::AgentKind::Codex));
        av_core::cli_hooks::set(&places, av_core::AgentKind::Codex, None).unwrap();
        assert!(!av_core::cli_hooks::installed(&places, av_core::AgentKind::Codex));
        av_core::statusline::remove(&claude, &limits).unwrap();
        // O Oh My Pi (extensão) e o Claude Code (forma `args`) abrem o `av` sem shell: instalam.
        av_core::cli_hooks::set(&places, av_core::AgentKind::Omp, target).unwrap();
        assert!(av_core::cli_hooks::installed(&places, av_core::AgentKind::Omp));
        av_core::cli_hooks::set(&places, av_core::AgentKind::ClaudeCode, target).unwrap();
        assert!(av_core::cli_hooks::installed(&places, av_core::AgentKind::ClaudeCode));
        let settings: serde_json::Value =
            serde_json::from_slice(&std::fs::read(home.join(".claude").join("settings.json")).unwrap()).unwrap();
        assert!(settings.get("statusLine").is_none());
        let hook = &settings["hooks"]["SessionStart"][0]["hooks"][0];
        assert_eq!(hook["command"], r"C:\av.exe");
        assert_eq!(hook["args"], serde_json::json!(["--addr", "127.0.0.1:7317", "session-hook", "claude_code", "start", r"C:\av.db"]));
    }
}
