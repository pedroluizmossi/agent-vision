//! O shell que o daemon usa nos terminais soltos e nos comandos dos serviços, e a sintaxe em que os
//! perfis de serviço e o "Configurar com IA" escrevem para ele.
//!
//! # Regras
//!
//! - **Um shell por daemon**, escolhido na primeira consulta e guardado ([`Shell::current`]):
//!   - `AV_SHELL`, em qualquer sistema (vazio conta como ausente). No Windows, nome ou caminho sem
//!     extensão são procurados como o sistema procura (`PATH` e `PATHEXT`).
//!   - Sem ela, no Unix: `$SHELL` e depois `/bin/sh`, como sempre foi.
//!   - Sem ela, no Windows: `pwsh` (PowerShell 7) se estiver no `PATH`, senão `powershell` (o Windows
//!     PowerShell 5.1, que vem com o sistema), senão `%COMSPEC%` (o `cmd.exe`).
//! - **A sintaxe ([`ShellKind`]) sai do shell.** No Unix é sempre POSIX, qualquer que seja o shell (o
//!   comportamento de antes: `-l` e `-lc`). No Windows, pelo nome do programa: `pwsh` e `powershell` são
//!   PowerShell, `cmd` é o cmd, e qualquer outro (o `bash` do Git, `sh`, `zsh`) é tratado como POSIX.
//! - **Argumentos por sintaxe** ([`Shell::interactive_args`], [`Shell::command_argv`],
//!   [`Shell::command_line`]):
//!   - terminal solto: `-l` (POSIX, shell de login), `-NoLogo` (PowerShell) e nada no cmd;
//!   - comando de um serviço: `-lc <comando>` (POSIX); `-NoLogo -EncodedCommand <base64>` (PowerShell: o
//!     texto vai em base64 de UTF-16LE, sem camada de aspas no meio); `/s /c "<comando>"` (cmd, que só tem
//!     linha de comando crua: o `/s` tira a primeira e a última aspa e roda o resto como foi escrito).
//!   - O perfil do PowerShell e o AutoRun do cmd carregam, como o shell de login no Unix (PATH, `fnm`,
//!     `sdkman`...). Nada de `-ExecutionPolicy`: vale a política do usuário, como no terminal dele.
//! - **Comando no terminal interativo** (o "Executar no terminal" da conversa, ADR 0068): roda no próprio shell aberto, para
//!   o `cd`, o `export` e o ambiente ativado continuarem valendo.
//!   - bash, zsh e fish recebem o texto como veio, colado de uma vez, quando o editor de linha não o muda e dá para saber que
//!     ele está completo ([`Shell::pastes_as_is`]). Senão (comentário no zsh, `!` do histórico, heredoc, aspas entre linhas), o
//!     texto vai num arquivo privado que o shell lê ([`Shell::command_script`]): nunca entre aspas montadas aqui.
//!   - PowerShell: só num terminal novo, por `-NoExit -EncodedCommand`. cmd: só uma linha, digitada.
//!   - [`Shell::prompt_mark`] faz o shell avisar que está no prompt principal: o de continuação (`>`) não avisa.
//! - **O comando é texto do shell do usuário**; quem monta argumento para o PowerShell ou o cmd nunca junta
//!   dado do usuário com aspas próprias: base64 no PowerShell e a linha crua do cmd.
//! - **Sintaxe dos perfis** ([`Syntax`]): o mesmo shell, mais se a máquina é Windows (wrappers
//!   `mvnw.cmd`/`gradlew.bat`, `.venv\Scripts\python.exe`, `python` em vez de `python3`). No PowerShell o
//!   comando tem de valer também no 5.1: sem `&&` (o encadeamento sai como
//!   `; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; `) e argumento com `.`, `,` ou `=` entre aspas
//!   simples (o 5.1 parte `-Dx.y=z` e trata `a,b` como lista).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// A sintaxe do shell (ver as regras no topo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum ShellKind {
    #[serde(rename = "posix")]
    Posix,
    #[serde(rename = "powershell")]
    PowerShell,
    #[serde(rename = "cmd")]
    Cmd,
}

impl ShellKind {
    /// A sintaxe de um shell do Windows pelo nome do programa.
    pub fn on_windows(program: &Path) -> ShellKind {
        let stem = program.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        match stem.as_str() {
            "pwsh" | "powershell" => ShellKind::PowerShell,
            "cmd" => ShellKind::Cmd,
            _ => ShellKind::Posix,
        }
    }
}

/// O shell do daemon: o programa e a sintaxe dele.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    pub program: PathBuf,
    pub kind: ShellKind,
}

/// O shell POSIX pelo nome do programa: muda o que o editor de linha faz com o texto e como ele avisa o prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Bash,
    Zsh,
    Fish,
    /// `sh`, `dash`, `ksh`...: sem saber se há editor de linha.
    Sh,
}

/// O começo dos avisos que o shell escreve para o daemon, e que os terminais ignoram:
///
/// - `ESC ] 7717 ; <pid> ; <código> BEL` a cada prompt principal ([`Shell::prompt_mark`]), com o código de saída do último comando;
/// - `... ; <pid> ; C BEL` e `... ; <pid> ; D ; <código> BEL` em volta de um comando que o daemon mandou por um script
///   ([`Shell::command_script`], [`powershell_followed`]). O fish escreve os dois em volta de todo comando: ele mexe no
///   editor também sem sair do prompt, e apaga uma última linha sem quebra antes de avisar o prompt.
///
/// O PID separa o shell do terminal dos que rodam dentro dele. O zsh, que não o sabe a tempo, escreve [`ZSH_MARK_ID`].
pub const PROMPT_MARK: &str = "\x1b]7717;";
/// O que o zsh põe no lugar do PID.
pub const ZSH_MARK_ID: &str = "z";

impl Shell {
    /// `None`: PowerShell, cmd ou um shell que não sabemos operar (nushell, tcsh).
    pub fn dialect(&self) -> Option<Dialect> {
        if self.kind != ShellKind::Posix {
            return None;
        }
        let name = self.program.file_name()?.to_string_lossy().to_lowercase();
        match name.split(|c: char| !c.is_ascii_alphabetic()).next()? {
            "bash" => Some(Dialect::Bash),
            "zsh" => Some(Dialect::Zsh),
            "fish" => Some(Dialect::Fish),
            "sh" | "dash" | "ash" | "ksh" | "mksh" => Some(Dialect::Sh),
            _ => None,
        }
    }

    /// Argumentos e variáveis que fazem o shell interativo escrever [`PROMPT_MARK`] a cada prompt principal. O zsh já limpa a
    /// linha antes de cada um, e a marca vai na frente do sinal que ele escreve ali (`PROMPT_EOL_MARK`, com o valor padrão
    /// depois dela). `inherited`: o `PROMPT_COMMAND` do ambiente do daemon.
    pub fn prompt_mark(&self, inherited: Option<&str>) -> (Vec<String>, Vec<(String, String)>) {
        match self.dialect() {
            Some(Dialect::Fish) => {
                let hook = "function __av_prompt --on-event fish_prompt; printf '\\e]7717;%s;%s\\a' $fish_pid $status; end; \
                            function __av_start --on-event fish_preexec; printf '\\e]7717;%s;C\\a' $fish_pid; end; \
                            function __av_end --on-event fish_postexec; printf '\\e]7717;%s;D;%s\\a' $fish_pid $status; end";
                (vec!["-C".into(), hook.into()], Vec::new())
            }
            // O subshell devolve o `$?` para o resto do `PROMPT_COMMAND` do usuário.
            Some(Dialect::Bash | Dialect::Sh) => {
                let mut hook = "(s=$?; printf '\\033]7717;%s;%s\\007' \"$$\" \"$s\"; exit $s)".to_owned();
                if let Some(rest) = inherited.filter(|v| !v.trim().is_empty()) {
                    hook = format!("{hook}; {rest}");
                }
                (Vec::new(), vec![("PROMPT_COMMAND".into(), hook)])
            }
            Some(Dialect::Zsh) => {
                let mark = format!("%{{{PROMPT_MARK}{ZSH_MARK_ID};%?\x07%}}%B%S%#%s%b");
                (Vec::new(), vec![("PROMPT_EOL_MARK".into(), mark)])
            }
            None => (Vec::new(), Vec::new()),
        }
    }

    /// Confere se este shell pode receber `command` num terminal. O erro é para o usuário e nunca traz o comando.
    pub fn check_terminal_command(&self, command: &str) -> Result<(), String> {
        if command.trim().is_empty() {
            return Err("o comando está vazio".into());
        }
        if command.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
            return Err("o comando tem caracteres de controle".into());
        }
        // PowerShell: a linha de comando do Windows vai até 32.767 caracteres, e o base64 do UTF-16 ocupa quase o triplo.
        let max = match self.kind {
            ShellKind::Posix => 100_000,
            ShellKind::PowerShell => 11_000,
            ShellKind::Cmd => 8_000,
        };
        if command.len() > max {
            return Err(format!("o comando passa de {max} bytes: salve num arquivo e rode o arquivo"));
        }
        match self.kind {
            ShellKind::Posix if self.dialect().is_none() => {
                Err(format!("não sei entregar um comando a este shell ({}): use bash, zsh ou fish", self.program.display()))
            }
            ShellKind::Cmd if command.trim_end_matches('\n').contains(['\n', '\t']) => {
                Err("o cmd não recebe um comando com várias linhas ou tabs sem mudá-lo: use o PowerShell".into())
            }
            _ => Ok(()),
        }
    }

    /// Colado no prompt, `command` roda como está escrito, e o shell volta ao prompt principal só depois da última linha?
    /// Na dúvida, não.
    pub fn pastes_as_is(&self, command: &str) -> bool {
        let command = command.trim_end_matches('\n');
        match self.dialect() {
            // Várias linhas são um texto só no editor do fish, e ele não tem histórico com `!`.
            Some(Dialect::Fish) => return true,
            Some(Dialect::Bash) => {}
            Some(Dialect::Zsh) => {
                // O zsh interativo não aceita comentários, e o oh-my-zsh põe barras nos endereços colados.
                let url = command.split_whitespace().any(|w| w.contains("://") && w.contains(['?', '=', '&', '*', '[']));
                if command.contains('#') || url {
                    return false;
                }
            }
            _ => return false,
        }
        if command.contains('!') || command.starts_with('^') || command.contains("\n^") {
            return false;
        }
        !command.contains('\n') || command.lines().all(complete_line)
    }

    /// O script que mostra o comando guardado em `text`, apaga os dois arquivos e a pasta `dir` deles e roda o comando no shell que o ler com `.`
    /// (bash, zsh e sh), entre os avisos de começo e de fim ([`PROMPT_MARK`]). Os caminhos são do daemon, conferidos por [`plain_path`].
    pub fn command_script(dir: &str, text: &str, script: &str) -> String {
        format!(
            "command cat {text}; printf '\\033]7717;%s;C\\007' \"$$\"; \
             eval \"$(command cat {text}; command rm -f {text} {script}; command rmdir {dir} 2>/dev/null)\"; \
             (s=$?; printf '\\033]7717;%s;D;%s\\007' \"$$\" \"$s\"; exit $s)\n"
        )
    }
}

/// O comando do PowerShell entre os avisos de começo e de fim ([`PROMPT_MARK`]), no mesmo escopo. O que só vale na primeira
/// linha de um script (`using`, `param`) não cabe dentro do bloco, e vai sem os avisos.
pub fn powershell_followed(command: &str) -> String {
    let first = command.trim_start().to_lowercase();
    if first.starts_with("using ") || first.starts_with("param") || first.starts_with("#requires") {
        return command.to_owned();
    }
    let mark = |body: &str| format!("[Console]::Write(\"$([char]27)]7717;$PID;{body}$([char]7)\")");
    format!(
        "$global:__av = 1\n{}\ntry {{\n{command}\n\
         $global:__av = if ($?) {{ 0 }} elseif ($LASTEXITCODE) {{ $LASTEXITCODE }} else {{ 1 }}\n}} finally {{ {} }}\n",
        mark("C"), mark("D;$global:__av")
    )
}

/// O caminho pode ir num comando sem aspas.
pub fn plain_path(path: &str) -> bool {
    !path.is_empty() && !path.starts_with('-') && path.chars().all(|c| c.is_ascii_alphanumeric() || "/._-:".contains(c))
}

/// A linha é um comando inteiro, que não continua na seguinte? Só diz sim no caso óbvio.
fn complete_line(line: &str) -> bool {
    const COMPOUND: &[&str] = &[
        "if", "then", "else", "elif", "for", "while", "until", "case", "select", "do", "function", "repeat", "foreach", "coproc", "time",
    ];
    let count = |c: char| line.matches(c).count();
    let line = line.trim();
    let quotes = (count('\''), count('"'));
    !line.contains(['\\', '`'])
        && !line.contains("<<")
        && (quotes.0 == 0 || quotes.1 == 0)
        && (quotes.0 + quotes.1) % 2 == 0
        && count('(') == count(')')
        && count('{') == count('}')
        && count('[') == count(']')
        && !line.ends_with(['|', '&'])
        && !line.split(|c: char| c.is_whitespace() || ";|&(){}".contains(c)).any(|word| COMPOUND.contains(&word))
}

impl Shell {
    /// O shell deste daemon, lido do ambiente na primeira consulta.
    pub fn current() -> &'static Shell {
        static SHELL: OnceLock<Shell> = OnceLock::new();
        SHELL.get_or_init(Shell::from_env)
    }

    /// O shell pelo ambiente do processo (regras no topo).
    pub fn from_env() -> Shell {
        let var = |key: &str| std::env::var_os(key).filter(|v| !v.is_empty());
        #[cfg(windows)]
        {
            Shell::windows(var("AV_SHELL"), |name| which::which(name).ok(), var("COMSPEC"))
        }
        #[cfg(not(windows))]
        {
            Shell::unix(var("AV_SHELL"), var("SHELL"))
        }
    }

    /// A escolha do Unix: `AV_SHELL`, `$SHELL`, `/bin/sh`; sempre POSIX.
    pub fn unix(av_shell: Option<OsString>, shell: Option<OsString>) -> Shell {
        let program = av_shell.or(shell).filter(|s| !s.is_empty()).map_or_else(|| PathBuf::from("/bin/sh"), PathBuf::from);
        Shell { program, kind: ShellKind::Posix }
    }

    /// A escolha do Windows: `AV_SHELL` (procurado por `find`), `pwsh`, `powershell`, `%COMSPEC%`.
    /// `find` resolve um nome ou caminho como o sistema (`which`, com o `PATHEXT`).
    pub fn windows(av_shell: Option<OsString>, find: impl Fn(&Path) -> Option<PathBuf>, comspec: Option<OsString>) -> Shell {
        let program = match av_shell.filter(|s| !s.is_empty()) {
            Some(raw) => {
                let raw = PathBuf::from(raw);
                find(&raw).unwrap_or(raw)
            }
            None => find(Path::new("pwsh"))
                .or_else(|| find(Path::new("powershell")))
                .or_else(|| comspec.filter(|c| !c.is_empty()).map(PathBuf::from))
                .unwrap_or_else(|| PathBuf::from("cmd.exe")),
        };
        Shell { kind: ShellKind::on_windows(&program), program }
    }

    /// Argumentos do terminal solto (interativo).
    pub fn interactive_args(&self) -> Vec<String> {
        match self.kind {
            ShellKind::Posix => vec!["-l".into()],
            ShellKind::PowerShell => vec!["-NoLogo".into()],
            ShellKind::Cmd => Vec::new(),
        }
    }

    /// Argumentos (argv) que rodam `command` neste shell; `None` no cmd, que só aceita linha crua
    /// ([`Shell::command_line`]).
    pub fn command_argv(&self, command: &str) -> Option<Vec<String>> {
        match self.kind {
            ShellKind::Posix => Some(vec!["-lc".into(), command.into()]),
            ShellKind::PowerShell => Some(vec!["-NoLogo".into(), "-EncodedCommand".into(), encode_powershell(command)]),
            ShellKind::Cmd => None,
        }
    }

    /// A linha de argumentos crua do Windows (sem o programa) que roda `command` neste shell.
    pub fn command_line(&self, command: &str) -> String {
        match self.kind {
            ShellKind::Cmd => format!("/s /c \"{command}\""),
            _ => {
                let argv = self.command_argv(command).unwrap_or_default();
                argv.iter().map(|a| quote_windows_arg(a)).collect::<Vec<_>>().join(" ")
            }
        }
    }
}

/// Comando transportável entre o Git Bash, cmd e PowerShell. O identificador fica
/// dentro do script, sem depender da sintaxe de comentário do shell que o abre.
#[cfg(windows)]
pub(crate) fn windows_hook(tag: &str, body: &str) -> String {
    let source = format!("# agent-vision {tag}\n{body}");
    format!("powershell.exe -NoLogo -NoProfile -NonInteractive -OutputFormat Text -EncodedCommand {}", encode_powershell(&source))
}

#[cfg(windows)]
pub(crate) fn is_windows_hook(command: &str, tag: &str) -> bool {
    use base64::Engine;
    let prefix = "powershell.exe -NoLogo -NoProfile -NonInteractive -OutputFormat Text -EncodedCommand ";
    let Some(encoded) = command.strip_prefix(prefix) else { return false };
    let marker: Vec<_> = format!("# agent-vision {tag}\n").encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.decode(encoded).is_ok_and(|bytes| bytes.starts_with(&marker))
}

/// Dados do usuário não entram como sintaxe do PowerShell (inclusive aspas tipográficas).
#[cfg(windows)]
pub(crate) fn ps_data(value: &str) -> String {
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(value.as_bytes());
    format!("([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{encoded}')))")
}

/// O texto para o `-EncodedCommand` do PowerShell: base64 do UTF-16LE.
pub fn encode_powershell(text: &str) -> String {
    let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64(&bytes)
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(chunk.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Um argumento na linha de comando do Windows, pelas regras do `CommandLineToArgvW` (as do runtime do
/// C, que o PowerShell, o MSYS e quase todo programa seguem): aspas só quando precisa, `\` antes de aspas
/// dobradas.
pub fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\x0b', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// Como os perfis de serviço escrevem um comando (regras no topo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Syntax {
    pub kind: ShellKind,
    /// A máquina é Windows (vale também para o `bash` do Git).
    pub windows: bool,
}

impl Syntax {
    /// POSIX no Unix: o que os perfis sempre escreveram.
    pub const UNIX: Syntax = Syntax { kind: ShellKind::Posix, windows: false };

    /// A do shell deste daemon.
    pub fn current() -> Syntax {
        Syntax { kind: Shell::current().kind, windows: cfg!(windows) }
    }

    /// O arquivo do wrapper de build (`mvnw`, `gradlew`) nesta sintaxe: o `.cmd`/`.bat` do Windows fora do
    /// POSIX (no `bash` do Git o script `sh` roda).
    pub fn wrapper_file(&self, unix_name: &str) -> String {
        match (self.kind, unix_name) {
            (ShellKind::Posix, _) => unix_name.to_owned(),
            (_, "gradlew") => "gradlew.bat".to_owned(),
            _ => format!("{unix_name}.cmd"),
        }
    }

    /// Caminho de um programa relativo à pasta do serviço, `ups` pastas acima (`./mvnw`, `../../mvnw`;
    /// no cmd `.\mvnw.cmd`, `..\mvnw.cmd`). `path` usa `/` entre as pastas.
    pub fn relative(&self, ups: usize, path: &str) -> String {
        let text = if ups == 0 { format!("./{path}") } else { format!("{}{path}", "../".repeat(ups)) };
        if self.kind == ShellKind::Cmd { text.replace('/', "\\") } else { text }
    }

    /// Um argumento já conferido pelo perfil (só letras, números e `-_.:/,=+@`), com as aspas que a
    /// sintaxe pede: no PowerShell, aspas simples quando tem algo além de letras, números e `-_:/`; no cmd,
    /// aspas duplas quando tem `,`, `;` ou `=`; no POSIX, como veio.
    pub fn arg(&self, arg: &str) -> String {
        match self.kind {
            ShellKind::Posix => arg.to_owned(),
            ShellKind::PowerShell => {
                if arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_:/".contains(c)) {
                    arg.to_owned()
                } else {
                    format!("'{}'", arg.replace('\'', "''"))
                }
            }
            ShellKind::Cmd => {
                if arg.contains([',', ';', '=']) { format!("\"{arg}\"") } else { arg.to_owned() }
            }
        }
    }

    /// `first` e, se ele der certo, `then` (o `&&`).
    pub fn and_then(&self, first: &str, then: &str) -> String {
        match self.kind {
            ShellKind::PowerShell => format!("{first}; if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}; {then}"),
            _ => format!("{first} && {then}"),
        }
    }

    /// O Python fora de um ambiente virtual.
    pub fn python(&self) -> &'static str {
        if self.windows { "python" } else { "python3" }
    }

    /// O Python do `.venv` (relativo à pasta do ambiente).
    pub fn venv_python(&self) -> &'static str {
        if self.windows { ".venv/Scripts/python.exe" } else { ".venv/bin/python" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_confere_com_os_vetores_da_rfc() {
        for (input, expected) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(input.as_bytes()), expected);
        }
        // `Get-Date` em UTF-16LE, como o PowerShell decodifica.
        assert_eq!(encode_powershell("Get-Date"), "RwBlAHQALQBEAGEAdABlAA==");
    }

    #[test]
    fn unix_continua_com_shell_e_sh() {
        let shell = Shell::unix(None, Some("/bin/zsh".into()));
        assert_eq!((shell.program.as_path(), shell.kind), (Path::new("/bin/zsh"), ShellKind::Posix));
        assert_eq!(Shell::unix(None, None).program, Path::new("/bin/sh"));
        assert_eq!(Shell::unix(Some("/usr/bin/fish".into()), Some("/bin/zsh".into())).program, Path::new("/usr/bin/fish"));
        assert_eq!(shell.interactive_args(), ["-l"]);
        assert_eq!(shell.command_argv("echo oi").unwrap(), ["-lc", "echo oi"]);
    }

    fn posix(program: &str) -> Shell {
        Shell { program: program.into(), kind: ShellKind::Posix }
    }

    #[test]
    fn texto_que_o_editor_de_linha_mudaria_nao_e_colado() {
        let (bash, zsh, fish) = (posix("/bin/bash"), posix("/usr/bin/zsh-5.9"), posix("fish"));
        for ok in ["ls -la", "cd app\npnpm install\n", "echo 'it is'\necho \"$HOME\"", "echo 'aberta"] {
            assert!(bash.pastes_as_is(ok) && zsh.pastes_as_is(ok), "{ok}");
        }
        for bad in ["echo a!b", "^a^b", "cat <<EOF\na\nEOF", "echo 'a\nb'", "for f in *; do\n  echo $f\ndone", "a \\\nb", "a |\nb", "echo 1\n(cd x", "echo \"it's\"\nls"] {
            assert!(!bash.pastes_as_is(bad) && !zsh.pastes_as_is(bad), "{bad}");
            assert!(fish.pastes_as_is(bad));
        }
        for only_zsh in ["ls # lista", "curl http://x/?a=b"] {
            assert!(bash.pastes_as_is(only_zsh) && !zsh.pastes_as_is(only_zsh));
        }
        assert!(zsh.pastes_as_is("git clone https://github.com/a/b.git"));
        assert!(!posix("/bin/dash").pastes_as_is("ls"));
    }

    #[test]
    fn recusa_o_comando_que_nao_chega_inteiro() {
        let bash = posix("/bin/bash");
        for bad in ["", " \n", "echo a\u{1b}[201~b", "echo a\rb", "echo\0", "echo \u{9b}", &"a".repeat(100_001)] {
            let error = bash.check_terminal_command(bad).expect_err("devia recusar");
            assert!(!error.contains("echo"), "o erro não repete o comando");
        }
        assert!(bash.check_terminal_command("cat <<'EOF'\n\tação 🚀\nEOF\n").is_ok());
        assert!(posix("/usr/bin/nu").check_terminal_command("ls").is_err());
        let cmd = Shell { program: "cmd.exe".into(), kind: ShellKind::Cmd };
        assert!(cmd.check_terminal_command("dir\n").is_ok() && cmd.check_terminal_command("cd a\ndir").is_err());
        assert!(plain_path("/tmp/av-1/c.sh") && !plain_path("/tmp/a b") && !plain_path("/tmp/$x"));
    }
}
