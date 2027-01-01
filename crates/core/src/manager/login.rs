//! Login das CLIs dos agents, para o assistente de configuração do app (`GET /api/agents/{kind}/login`) e para a lista de
//! problemas ([`Manager::problems`]).
//!
//! - **Só a pedido.** Roda quando uma tela, a `av doctor` ou o assistente conferem: nunca na subida, nunca em
//!   laço e sem cache, porque o usuário confere logo depois de fazer login.
//! - **O comando é o do adapter** ([`crate::adapters::Adapter::login_status_args`]): argv fixo, sem shell,
//!   entrada fechada, prazo de [`LOGIN_TIMEOUT`] e saída cortada em [`LOGIN_OUTPUT`] bytes por canal. A CLI
//!   sem comando de status responde `supported: false`.
//! - **Da saída sai só o estado e o tipo** ([`crate::adapters::Adapter::parse_login_status`]). E-mail,
//!   organização, chave e caminho nunca chegam ao app, nem no texto de erro. Arquivo de credencial não é
//!   lido.
//! - No Claude Code, uma linha por conta: o mesmo comando com a pasta de cada uma
//!   ([`crate::adapters::Adapter::account_env`]), em paralelo.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::adapters;
use crate::model::{AccountLogin, AgentKind, AgentLogin, LoginState};

use super::{Manager, Result};

/// Prazo de cada comando de status.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(15);
/// Bytes lidos de cada canal (stdout e stderr); o resto é descartado.
const LOGIN_OUTPUT: u64 = 64 * 1024;

/// Uma execução: a conta (se houver) e as variáveis que a escolhem.
type Probe = (Option<String>, Vec<(&'static str, Option<PathBuf>)>);

impl Manager {
    /// Confere o login da CLI pelo comando de status dela. Abre processos: chame só a pedido do usuário.
    pub async fn agent_login(&self, kind: AgentKind) -> Result<AgentLogin> {
        let program = self.program_for(kind)?;
        let adapter = adapters::of(kind);
        let Some(args) = adapter.login_status_args() else {
            return Ok(AgentLogin { kind, supported: false, accounts: Vec::new() });
        };
        let probes: Vec<Probe> = match (kind, self.homes()) {
            (AgentKind::ClaudeCode, Some(homes)) if !homes.claude.is_empty() => homes
                .claude
                .iter()
                .map(|home| (Some(crate::sessions::claude_account(home)), adapter.account_env(home)))
                .collect(),
            _ => vec![(None, Vec::new())],
        };
        let mut runs = tokio::task::JoinSet::new();
        for (index, (account, env)) in probes.into_iter().enumerate() {
            let program = program.clone();
            runs.spawn(async move {
                let login = match run_status(&program, args, &env).await {
                    Ok((success, output)) => match adapters::of(kind).parse_login_status(success, &output) {
                        Some((state, method)) => AccountLogin { account, state, method, error: None },
                        None => unknown(account, format!("`{} {}` respondeu algo que o agent-vision não reconhece", kind.binary(), args.join(" "))),
                    },
                    Err(error) => unknown(account, error),
                };
                (index, login)
            });
        }
        let mut accounts: Vec<(usize, AccountLogin)> = runs.join_all().await;
        accounts.sort_by_key(|(index, _)| *index);
        let accounts: Vec<AccountLogin> = accounts.into_iter().map(|(_, login)| login).collect();
        // A primeira conta é a que as tarefas usam por padrão. Na dúvida (`Unknown`), não falta login.
        self.note_cli(kind, |cli| cli.logged_out = accounts.first().is_some_and(|login| login.state == LoginState::LoggedOut));
        Ok(AgentLogin { kind, supported: true, accounts })
    }
}

fn unknown(account: Option<String>, error: String) -> AccountLogin {
    AccountLogin { account, state: LoginState::Unknown, method: None, error: Some(error) }
}

/// Roda um comando curto de consulta da CLI (status de login, cota de uso) e devolve se saiu com 0
/// e a saída (stdout e depois stderr), cortada.
pub(super) async fn run_status(
    program: &std::path::Path,
    args: &[&str],
    env: &[(&'static str, Option<PathBuf>)],
) -> std::result::Result<(bool, String), String> {
    let command_text = || format!("{} {}", program.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(), args.join(" "));
    let mut cmd = Command::from(crate::process::agent_command(program));
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        // Como nas tarefas: a CLI não se acha aninhada numa sessão, e o `av mcp` sabe que não é o terminal.
        .env(adapters::TASK_ENV, "1")
        .env("NO_COLOR", "1")
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT");
    for (name, value) in env {
        match value {
            Some(value) => cmd.env(name, value),
            None => cmd.env_remove(name),
        };
    }
    let mut child = crate::process::spawn_agent(&mut cmd).map_err(|e| format!("não deu para rodar `{}`: {e}", command_text()))?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let finished = tokio::time::timeout(LOGIN_TIMEOUT, async {
        let (out, err) = tokio::join!(read_capped(stdout), read_capped(stderr));
        (child.wait().await, out, err)
    })
    .await;
    let (status, out, err) = match finished {
        Ok(result) => result,
        Err(_) => {
            child.terminate(Duration::from_secs(1)).await;
            return Err(format!("`{}` não respondeu em {} s", command_text(), LOGIN_TIMEOUT.as_secs()));
        }
    };
    let status = status.map_err(|e| format!("`{}` falhou: {e}", command_text()))?;
    let mut text = String::from_utf8_lossy(&out).into_owned();
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&err));
    Ok((status.success(), text))
}

async fn read_capped(pipe: Option<impl tokio::io::AsyncRead + Unpin>) -> Vec<u8> {
    let mut out = Vec::new();
    if let Some(pipe) = pipe {
        let _ = pipe.take(LOGIN_OUTPUT).read_to_end(&mut out).await;
    }
    out
}
