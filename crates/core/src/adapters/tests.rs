use super::*;
use crate::model::{Autonomy, Cumulative, LimitStatus, StopReason};
use super::claude::claude_tokens;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn subtarefa_aprende_a_perguntar_pelo_prompt_de_sistema_nas_tres_clis() {
        let sub = |s: &TaskSpec| Turn { subtask: true, ..Turn::first(s) };
        let mut no_role = spec(AgentKind::ClaudeCode);
        no_role.role = None;
        let claude = build_invocation(&no_role, "claude".into(), &sub(&no_role)).args;
        let system = &claude[claude.iter().position(|a| a == "--append-system-prompt").unwrap() + 1];
        assert!(system.contains("\"Pergunta:\"") && system.contains("notify_parent"), "{system}");
        assert!(!build_invocation(&no_role, "claude".into(), &Turn::first(&no_role)).args.contains(&"--append-system-prompt".to_string()));

        let omp = build_invocation(&spec(AgentKind::Omp), "omp".into(), &sub(&spec(AgentKind::Omp))).args;
        assert!(omp.iter().any(|a| a.starts_with("--append-system-prompt=") && a.contains(SUBTASK_GUIDE)));
        // O Codex leva a orientação no primeiro turno, antes do prompt.
        let codex = build_invocation(&spec(AgentKind::Codex), "codex".into(), &sub(&spec(AgentKind::Codex)));
        assert!(codex.stdin.contains(SUBTASK_GUIDE) && codex.stdin.ends_with("--faça algo"), "{}", codex.stdin);
    }

    #[test]
    fn terminal_recebe_o_mcp_da_tarefa_com_o_token_so_no_ambiente() {
        let o = Orchestration { url: "http://127.0.0.1:7317/mcp/abc".into(), omp_extension: Some("/x/ext.ts".into()), agy_dir: None,
            token: "segredo".into(), delegate: true };
        for agent in [AgentKind::ClaudeCode, AgentKind::Codex, AgentKind::Omp] {
            let (args, env) = interactive_tools(agent, &o);
            assert!(!args.is_empty(), "{agent:?}");
            assert!(args.iter().all(|a| !a.contains("segredo")), "token no argv de {agent:?}");
            assert!(env.contains(&(MCP_TOKEN_ENV.to_owned(), "segredo".to_owned())), "{agent:?}");
        }
        let (claude, _) = interactive_tools(AgentKind::ClaudeCode, &o);
        assert!(claude.iter().any(|a| a.contains("/mcp/abc")));
        assert!(!claude.iter().any(|a| a == "--strict-mcp-config" || a == "-p"), "o terminal mantém os MCP do usuário");
    }

    pub(crate) fn spec(agent: AgentKind) -> TaskSpec {
        TaskSpec {
            agent,
            prompt: "--faça algo".into(),
            cwd: "/tmp".into(),
            role: Some("revisor".into()),
            model: None,
            effort: None,
            autonomy: Autonomy::Edit,
            isolated: false,
            source: None,
            related: Vec::new(),
            preset_id: None,
            instructions: None,
            delegates_to: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            review_of: None,
            criteria: Vec::new(),
            timeout_secs: None,
            chat: false,
            chat_kind: Default::default(),
            code_index: false,
            ai_memory: false,
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            commands: Vec::new(),
            connections: None,
            skills: None,
            account: None,
        }
    }

    #[test]
    fn effort_vai_para_a_flag_de_cada_cli() {
        let turn = |s: &TaskSpec| Turn::first(s);
        let mut s = spec(AgentKind::ClaudeCode);
        s.effort = Some("high".into());
        let args = build_invocation(&s, "claude".into(), &turn(&s)).args;
        assert!(args.windows(2).any(|w| w == ["--effort", "high"]));

        s.agent = AgentKind::Codex;
        let args = build_invocation(&s, "codex".into(), &turn(&s)).args;
        assert!(args.windows(2).any(|w| w == ["-c", "model_reasoning_effort=\"high\""]));

        s.agent = AgentKind::Omp;
        let args = build_invocation(&s, "omp".into(), &turn(&s)).args;
        assert!(args.contains(&"--thinking=high".to_string()));
    }

    #[test]
    fn orquestracao_chega_a_cada_cli_do_jeito_dela() {
        let orchestration = Orchestration {
            url: "http://127.0.0.1:7317/mcp/abc".into(),
            omp_extension: Some("/tmp/av.ts".into()), agy_dir: None,
            token: "token-da-tarefa".into(),
            delegate: true,
        };
        let token_env = [(MCP_TOKEN_ENV.to_string(), "token-da-tarefa".to_string())];
        let no_token_in_argv = |args: &[String]| !args.iter().any(|a| a.contains("token-da-tarefa"));
        let turn = |s: &TaskSpec| Turn { orchestration: Some(orchestration.clone()), ..Turn::first(s) };

        let s = spec(AgentKind::ClaudeCode);
        let inv = build_invocation(&s, "claude".into(), &turn(&s));
        // O token e, no Claude Code, as ferramentas de plano (ADR 0030).
        let plan = (super::claude::PLAN_TOOLS_ENV.to_string(), "1".to_string());
        assert_eq!(inv.env, [token_env[0].clone(), plan]);
        assert!(no_token_in_argv(&inv.args), "{:?}", inv.args);
        let args = inv.args;
        let config = &args[args.iter().position(|a| a == "--mcp-config").unwrap() + 1];
        let config: Value = serde_json::from_str(config).unwrap();
        assert_eq!(config["mcpServers"]["agent_vision"]["url"], orchestration.url);
        assert_eq!(config["mcpServers"]["agent_vision"]["headers"]["Authorization"], "Bearer ${AV_MCP_TOKEN}");
        // Sem prazo próprio, o Claude Code corta o `wait` em ~60 s.
        assert_eq!(config["mcpServers"]["agent_vision"]["timeout"], 600_000);
        assert!(args.windows(2).any(|w| w == ["--allowedTools", "mcp__agent_vision"]));

        // Só leitura com MCP (code-index): `plan` bloquearia o MCP; vai `dontAsk` só com leitura.
        let read_only = TaskSpec { autonomy: Autonomy::ReadOnly, ..spec(AgentKind::ClaudeCode) };
        let args = build_invocation(&read_only, "claude".into(), &turn(&read_only)).args;
        assert!(args.windows(2).any(|w| w == ["--permission-mode", "dontAsk"]), "{args:?}");
        assert!(args.windows(2).any(|w| w == ["--tools", "Read,Grep,Glob"]));
        assert!(args.windows(2).any(|w| w == ["--allowedTools", "mcp__agent_vision,Read,Grep,Glob"]));
        assert!(!args.contains(&"plan".to_string()));
        assert!(args.contains(&"--strict-mcp-config".to_string()));
        let without_mcp = build_invocation(&read_only, "claude".into(), &Turn::first(&read_only)).args;
        assert!(without_mcp.windows(2).any(|w| w == ["--permission-mode", "plan"]));

        let s = spec(AgentKind::Codex);
        let inv = build_invocation(&s, "codex".into(), &turn(&s));
        assert_eq!(inv.env, token_env);
        assert!(no_token_in_argv(&inv.args), "{:?}", inv.args);
        let args = inv.args;
        assert!(args.contains(&"mcp_servers.agent_vision.url=\"http://127.0.0.1:7317/mcp/abc\"".to_string()));
        assert!(args.contains(&"mcp_servers.agent_vision.bearer_token_env_var=\"AV_MCP_TOKEN\"".to_string()));
        assert_eq!(args.last().map(String::as_str), Some("-"));

        let s = spec(AgentKind::Omp);
        let inv = build_invocation(&s, "omp".into(), &turn(&s));
        assert!(inv.args.contains(&"--extension=/tmp/av.ts".to_string()));
        assert_eq!(
            inv.env,
            [
                ("AV_MCP_URL".to_string(), orchestration.url.clone()),
                ("AV_MCP_DELEGATE".to_string(), "1".to_string()),
                token_env[0].clone()
            ]
        );
        assert!(no_token_in_argv(&inv.args), "{:?}", inv.args);

        // Sem orquestração nada disso aparece.
        let inv = build_invocation(&s, "omp".into(), &Turn::first(&s));
        assert!(inv.env.is_empty() && !inv.args.iter().any(|a| a.contains("extension=")));
    }

    #[test]
    fn effort_invalido_e_ignorado() {
        let mut s = spec(AgentKind::Codex);
        s.effort = Some("high\"\nsandbox_mode=\"danger".into());
        let args = build_invocation(&s, "codex".into(), &Turn::first(&s)).args;
        assert!(!args.iter().any(|a| a.contains("reasoning")));
    }

    #[test]
    fn claude_invocation_uses_stdin_and_stream_json() {
        let s = spec(AgentKind::ClaudeCode);
        let inv = build_invocation(&s, "claude".into(), &Turn::first(&s));
        assert_eq!(inv.stdin, "--faça algo");
        assert!(inv.args.windows(2).any(|w| w == ["--output-format", "stream-json"]));
        assert!(inv.args.windows(2).any(|w| w == ["--permission-mode", "acceptEdits"]));
        assert!(inv.args.contains(&"--append-system-prompt".to_string()));
    }

    #[test]
    fn code_mode_do_claude_segue_a_sessao_e_mantem_o_so_leitura() {
        let s = spec(AgentKind::ClaudeCode);
        let settings = |turn: &Turn| build_invocation(&s, "claude".into(), turn).args.windows(2)
            .find(|w| w[0] == "--settings").map(|w| w[1].clone());
        let off = Turn::first(&s);
        assert_eq!(settings(&off).as_deref(), Some(r#"{"env":{"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"0"}}"#));
        let on = Turn { code_mode: true, resume: Some("s1".into()), ..Turn::first(&s) };
        assert_eq!(settings(&on).as_deref(), Some(r#"{"env":{"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"1"}}"#));

        let read_only = TaskSpec { autonomy: Autonomy::ReadOnly, ..s.clone() };
        let args = build_invocation(&read_only, "claude".into(), &on).args;
        assert!(args.windows(2).any(|w| w == ["--tools", "Read,Grep,Glob"]), "{args:?}");
        assert!(args.windows(2).any(|w| w == ["--permission-mode", "dontAsk"]));
    }

    #[test]
    fn comandos_liberados_viram_regras_do_claude_e_rede_na_sandbox_do_codex() {
        let commands = |agent, autonomy, list: &[&str]| TaskSpec {
            autonomy,
            commands: list.iter().map(|c| c.to_string()).collect(),
            ..spec(agent)
        };
        let orchestration = Orchestration {
            url: "http://127.0.0.1:7317/mcp/t".into(),
            token: "t".into(),
            omp_extension: None, agy_dir: None,
            delegate: false,
        };
        let with_mcp = |s: &TaskSpec| Turn { orchestration: Some(orchestration.clone()), ..Turn::first(s) };

        // Claude Code em `edit`: sem MCP, uma regra por comando; com MCP, junto das ferramentas do daemon.
        let s = commands(AgentKind::ClaudeCode, Autonomy::Edit, &["gh", "az"]);
        let args = build_invocation(&s, "claude".into(), &Turn::first(&s)).args;
        assert!(args.windows(2).any(|w| w == ["--allowedTools", "Bash(gh:*),Bash(az:*)"]), "{args:?}");
        assert!(args.windows(2).any(|w| w == ["--permission-mode", "acceptEdits"]));
        let args = build_invocation(&s, "claude".into(), &with_mcp(&s)).args;
        assert!(args.windows(2).any(|w| w == ["--allowedTools", "mcp__agent_vision,Bash(gh:*),Bash(az:*)"]), "{args:?}");
        assert_eq!(args.iter().filter(|a| *a == "--allowedTools").count(), 1);
        // `*` libera o shell inteiro.
        let any = commands(AgentKind::ClaudeCode, Autonomy::Edit, &["*"]);
        let args = build_invocation(&any, "claude".into(), &Turn::first(&any)).args;
        assert!(args.windows(2).any(|w| w == ["--allowedTools", "Bash"]), "{args:?}");
        // Só leitura não ganha shell, e `full` já roda tudo.
        for autonomy in [Autonomy::ReadOnly, Autonomy::Full] {
            let s = commands(AgentKind::ClaudeCode, autonomy, &["gh"]);
            let args = build_invocation(&s, "claude".into(), &Turn::first(&s)).args;
            assert!(!args.iter().any(|a| a.contains("Bash")), "{autonomy:?}: {args:?}");
        }

        // Codex: a sandbox já roda comandos; a lista liga a rede, e o `az` ganha a pasta do login.
        let s = commands(AgentKind::Codex, Autonomy::Edit, &["gh"]);
        let args = build_invocation(&s, "codex".into(), &Turn::first(&s)).args;
        assert!(args.windows(2).any(|w| w == ["-c", "sandbox_workspace_write.network_access=true"]), "{args:?}");
        assert!(!args.iter().any(|a| a.contains("writable_roots")));
        let s = commands(AgentKind::Codex, Autonomy::Edit, &["az"]);
        let args = build_invocation(&s, "codex".into(), &Turn::first(&s)).args;
        assert!(args.iter().any(|a| a.starts_with("sandbox_workspace_write.writable_roots=[") && a.contains(".azure")), "{args:?}");
        for autonomy in [Autonomy::ReadOnly, Autonomy::Full] {
            let s = commands(AgentKind::Codex, autonomy, &["gh"]);
            let args = build_invocation(&s, "codex".into(), &Turn::first(&s)).args;
            assert!(!args.iter().any(|a| a.contains("network_access")), "{autonomy:?}: {args:?}");
        }
        let plain = spec(AgentKind::Codex);
        assert!(!build_invocation(&plain, "codex".into(), &Turn::first(&plain)).args.iter().any(|a| a.contains("network_access")));
    }

    #[test]
    fn revisao_com_comandos_roda_o_shell_sem_as_ferramentas_de_edicao() {
        let review = |agent, list: &[&str]| TaskSpec {
            autonomy: Autonomy::ReadOnly,
            review_of: Some(uuid::Uuid::nil()),
            commands: list.iter().map(|c| c.to_string()).collect(),
            ..spec(agent)
        };
        let orchestration = Orchestration {
            url: "http://127.0.0.1:7317/mcp/t".into(),
            token: "t".into(),
            omp_extension: None, agy_dir: None,
            delegate: false,
        };
        let with_mcp = |s: &TaskSpec| Turn { orchestration: Some(orchestration.clone()), ..Turn::first(s) };
        let pair = |args: &[String], flag: &str| args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone());

        // Claude Code com o MCP do daemon: leitura + Bash, e as regras junto das ferramentas do daemon.
        let s = review(AgentKind::ClaudeCode, &["cargo"]);
        let args = build_invocation(&s, "claude".into(), &with_mcp(&s)).args;
        assert!(args.windows(2).any(|w| w == ["--permission-mode", "dontAsk"]), "{args:?}");
        assert_eq!(pair(&args, "--tools").as_deref(), Some("Read,Grep,Glob,Bash"));
        assert_eq!(pair(&args, "--allowedTools").as_deref(), Some("mcp__agent_vision,Read,Grep,Glob,Bash(cargo:*)"));
        // Sem o MCP: sai do `plan`, que não roda comando, e libera a leitura com as regras.
        let args = build_invocation(&s, "claude".into(), &Turn::first(&s)).args;
        assert!(!args.iter().any(|a| a == "plan"), "{args:?}");
        assert_eq!(pair(&args, "--tools").as_deref(), Some("Read,Grep,Glob,Bash"));
        assert_eq!(pair(&args, "--allowedTools").as_deref(), Some("Read,Grep,Glob,Bash(cargo:*)"));
        assert_eq!(args.iter().filter(|a| *a == "--allowedTools").count(), 1);
        // No Code Mode, uma lista só.
        let args = build_invocation(&s, "claude".into(), &Turn { code_mode: true, ..Turn::first(&s) }).args;
        assert_eq!(pair(&args, "--allowedTools").as_deref(), Some("Read,Grep,Glob,Bash(cargo:*)"), "{args:?}");
        assert_eq!(args.iter().filter(|a| *a == "--allowedTools").count(), 1);
        // Revisão sem comandos e só leitura comum com comandos continuam sem shell.
        for s in [review(AgentKind::ClaudeCode, &[]), TaskSpec { review_of: None, ..review(AgentKind::ClaudeCode, &["cargo"]) }] {
            let args = build_invocation(&s, "claude".into(), &Turn::first(&s)).args;
            assert!(args.windows(2).any(|w| w == ["--permission-mode", "plan"]), "{args:?}");
            assert!(!args.iter().any(|a| a.contains("Bash")), "{args:?}");
        }

        // Codex: a revisão com comandos grava o que os testes gravam e tem rede; sem comandos, só leitura.
        let s = review(AgentKind::Codex, &["cargo"]);
        let args = build_invocation(&s, "codex".into(), &Turn::first(&s)).args;
        assert!(args.windows(2).any(|w| w == ["-s", "workspace-write"]), "{args:?}");
        assert!(args.windows(2).any(|w| w == ["-c", "sandbox_workspace_write.network_access=true"]), "{args:?}");
        let s = review(AgentKind::Codex, &[]);
        let args = build_invocation(&s, "codex".into(), &Turn::first(&s)).args;
        assert!(args.windows(2).any(|w| w == ["-s", "read-only"]), "{args:?}");
    }

    #[test]
    fn writable_roots_do_codex_somam_as_do_usuario() {
        use crate::adapters::codex::writable_roots;
        assert_eq!(writable_roots(None, "/h/.azure"), r#"["/h/.azure"]"#);
        assert_eq!(writable_roots(Some("isto não é toml ["), "/h/.azure"), r#"["/h/.azure"]"#);
        let user = "model = \"x\"\n[sandbox_workspace_write]\nwritable_roots = [\"/dados\", \"/h/.azure\"]\n";
        assert_eq!(writable_roots(Some(user), "/h/.azure"), r#"["/dados","/h/.azure"]"#);
        let user = "[sandbox_workspace_write]\nwritable_roots = [\"C:\\\\dados\"]\n";
        assert_eq!(writable_roots(Some(user), r"C:\Users\p\.azure"), r#"["C:\\dados","C:\\Users\\p\\.azure"]"#);
    }

    #[test]
    fn codex_invocation_reads_prompt_from_stdin() {
        let s = spec(AgentKind::Codex);
        let inv = build_invocation(&s, "codex".into(), &Turn::first(&s));
        assert_eq!(inv.args.last().unwrap(), "-");
        assert!(inv.args.windows(2).any(|w| w == ["-s", "workspace-write"]));
        assert!(inv.stdin.contains("revisor") && inv.stdin.ends_with("--faça algo"));
    }

    #[test]
    fn resume_continues_the_session() {
        let turn = Turn {
            prompt: "e agora?".into(),
            resume: Some("sess-9".into()),
            orchestration: None,
            attachments: vec![],
            deliveries: Vec::new(),
            code_mode: false,
            subtask: false,
        };
        let claude = build_invocation(&spec(AgentKind::ClaudeCode), "claude".into(), &turn);
        assert!(claude.args.windows(2).any(|w| w == ["--resume", "sess-9"]));
        assert_eq!(claude.stdin, "e agora?");

        let codex = build_invocation(&spec(AgentKind::Codex), "codex".into(), &turn);
        assert_eq!(&codex.args[..2], ["exec", "resume"]);
        assert!(!codex.args.contains(&"-C".to_string()));
        assert!(codex.args.contains(&r#"sandbox_mode="workspace-write""#.to_string()));
        assert_eq!(&codex.args[codex.args.len() - 2..], ["sess-9", "-"]);
        // O papel só é anunciado no primeiro turno.
        assert_eq!(codex.stdin, "e agora?");

        let omp = build_invocation(&spec(AgentKind::Omp), "omp".into(), &turn);
        assert!(omp.args.iter().any(|arg| arg == "--resume=sess-9"));
        assert!(omp.args.iter().any(|arg| arg == "--approval-mode=write"));
        assert_eq!(omp.stdin, "e agora?");
    }

    #[test]
    fn omp_read_only_does_not_dispatch_slash_commands_or_enable_writes() {
        let mut s = spec(AgentKind::Omp);
        s.autonomy = Autonomy::ReadOnly;
        s.prompt = "/move /tmp\ncontinue".into();
        let inv = build_invocation(&s, "omp".into(), &Turn::first(&s));
        assert!(inv.args.iter().any(|arg| arg == "--approval-mode=always-ask"));
        assert!(inv.args.iter().any(|arg| arg == "--tools=read,grep,glob"));
        assert!(inv.args.iter().any(|arg| arg == "--no-extensions"));
        assert!(!inv.stdin.trim_start().starts_with('/'));
        assert!(inv.stdin.ends_with(&s.prompt));
    }

    #[test]
    fn omp_reports_tool_activity_and_cost_once_even_if_loop_pauses() {
        let mut state = ParseState::default();
        let lines = [
            r#"{"type":"session","id":"omp-1"}"#,
            r#"{"type":"message_end","message":{"role":"assistant","content":[{"type":"thinking","thinking":"Análise"},{"type":"toolCall","id":"call-1","name":"read","arguments":{"path":"README.md"}}],"usage":{"input":100,"output":20,"cacheRead":50,"cacheWrite":10,"totalTokens":180,"cost":{"total":0.125}}}}"#,
            r#"{"type":"tool_execution_start","toolCallId":"call-1","toolName":"read","args":{"path":"README.md"}}"#,
            r#"{"type":"tool_execution_end","toolCallId":"call-1","toolName":"read","result":{"content":[{"type":"text","text":"olá"}]},"isError":false}"#,
            r#"{"type":"agent_end","isTerminal":false,"messages":[]}"#,
            r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"Feito"}}"#,
            r#"{"type":"message_end","message":{"role":"assistant","model":"gpt-6.2-sol","content":[{"type":"text","text":"Feito"}],"usage":{"input":30,"output":5,"cacheRead":0,"cacheWrite":0,"totalTokens":35,"cost":{"total":0.25}}}}"#,
            r#"{"type":"agent_end","isTerminal":true,"messages":[{"role":"assistant","stopReason":"stop"}]}"#,
        ];
        let events: Vec<_> = lines.into_iter().flat_map(|line| parse_line(AgentKind::Omp, line, &mut state)).collect();
        assert_eq!(events, vec![
            EventKind::SessionStarted { session_id: "omp-1".into(), model: None, commands: Vec::new() },
            EventKind::Context { used: Some(180), window: None },
            EventKind::Thinking { text: "Análise".into() },
            EventKind::ToolCall { id: Some("call-1".into()), name: "read".into(), input: json!({"path":"README.md"}), parent: None },
            EventKind::ToolResult { id: Some("call-1".into()), output: "olá".into(), is_error: false, full_chars: None, parent: None, images: Vec::new() },
            EventKind::Partial { thinking: false, text: "Feito".into() },
            EventKind::Context { used: Some(35), window: None },
            EventKind::Message { text: "Feito".into() },
            EventKind::Result { text: Some("Feito".into()), is_error: false, cost_usd: Some(0.375), duration_ms: None, tokens: Some(crate::model::TokenUsage { input: 190, output: 25, cached: 50, cache_write: 10 }), model: Some("gpt-6.2-sol".into()), stop: None, by_model: Vec::new(), cumulative: Default::default() },
        ]);
        let error = parse_line(
            AgentKind::Omp,
            r#"{"type":"agent_end","messages":[{"role":"assistant","stopReason":"error","errorMessage":"falha do provedor"}]}"#,
            &mut ParseState::default(),
        );
        assert!(matches!(&error[..], [EventKind::Result { is_error: true, text: Some(text), .. }] if text == "falha do provedor"));
    }

    #[test]
    fn claude_init_traz_os_comandos_de_barra_sem_os_internos() {
        let mut st = ParseState::default();
        let line = r#"{"type":"system","subtype":"init","session_id":"s1","model":"opus","slash_commands":["compact","code-review","__remote-workflow",""],"terminal_slash_commands":["login"]}"#;
        assert_eq!(
            parse_line(AgentKind::ClaudeCode, line, &mut st),
            vec![EventKind::SessionStarted {
                session_id: "s1".into(),
                model: Some("opus".into()),
                commands: vec!["compact".into(), "code-review".into()],
            }]
        );
    }

    #[test]
    fn parses_claude_stream() {
        let mut st = ParseState::default();
        let lines = [
            r#"{"type":"system","subtype":"init","session_id":"s1","model":"opus"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Olá"},{"type":"tool_use","id":"tu1","name":"Bash","input":{"command":"ls"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tu1","content":[{"type":"text","text":"a.txt"}],"is_error":false}]}}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Pronto","total_cost_usd":0.01,"duration_ms":1200}"#,
        ];
        let events: Vec<_> = lines
            .iter()
            .flat_map(|l| parse_line(AgentKind::ClaudeCode, l, &mut st))
            .collect();
        assert_eq!(
            events,
            vec![
                EventKind::SessionStarted { session_id: "s1".into(), model: Some("opus".into()), commands: Vec::new() },
                EventKind::Message { text: "Olá".into() },
                EventKind::ToolCall {
                    id: Some("tu1".into()),
                    name: "Bash".into(),
                    input: json!({"command":"ls"}), parent: None },
                EventKind::ToolResult {
                    id: Some("tu1".into()),
                    output: "a.txt".into(),
                    is_error: false, full_chars: None, parent: None, images: Vec::new() },
                EventKind::Result {
                    text: Some("Pronto".into()),
                    is_error: false,
                    cost_usd: Some(0.01),
                    duration_ms: Some(1200),
                    tokens: None,
                    model: None, stop: None, by_model: Vec::new(), cumulative: Cumulative { cost: true, tokens: false } },
            ]
        );
    }

    #[test]
    fn claude_informa_limites_do_plano() {
        let line = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1795584600,"rateLimitType":"five_hour","overageStatus":"rejected","overageDisabledReason":"org_level_disabled","isUsingOverage":false,"unifiedWindows":{"five_hour":{"utilization":0.01,"resetsAt":1795584600,"status":"allowed"},"seven_day":{"utilization":0.92,"resetsAt":1796112000,"status":"allowed_warning"}}},"uuid":"u","session_id":"s"}"#;
        let events = parse_line(AgentKind::ClaudeCode, line, &mut ParseState::default());
        let [EventKind::RateLimit { limits }] = &events[..] else { panic!("{events:?}") };
        assert_eq!(limits.len(), 2);
        assert_eq!(limits[0].window, "five_hour");
        assert_eq!(limits[0].used_percent, Some(1.0));
        assert_eq!(limits[0].resets_at.unwrap().timestamp(), 1795584600);
        assert_eq!(limits[1].window, "weekly");
        assert_eq!(limits[1].status, LimitStatus::Warning);

        // Versões sem `unifiedWindows`: só a janela que bloqueou.
        let line = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1795511400,"rateLimitType":"five_hour"}}"#;
        let events = parse_line(AgentKind::ClaudeCode, line, &mut ParseState::default());
        let [EventKind::RateLimit { limits }] = &events[..] else { panic!("{events:?}") };
        assert_eq!(limits[0].status, LimitStatus::Rejected);
        assert_eq!(limits[0].used_percent, None);
    }

    #[test]
    fn parses_codex_stream() {
        let mut st = ParseState::default();
        let lines = [
            r#"{"type":"thread.started","thread_id":"t1"}"#,
            r#"{"type":"item.started","item":{"id":"1","type":"command_execution","command":"ls","status":"in_progress"}}"#,
            r#"{"type":"item.completed","item":{"id":"1","type":"command_execution","command":"ls","aggregated_output":"a.txt\n","exit_code":0,"status":"completed"}}"#,
            r#"{"type":"item.completed","item":{"id":"2","type":"agent_message","text":"Feito"}}"#,
            r#"{"type":"turn.completed","usage":{"input_tokens":10}}"#,
            "texto solto",
        ];
        let events: Vec<_> = lines
            .iter()
            .flat_map(|l| parse_line(AgentKind::Codex, l, &mut st))
            .collect();
        assert_eq!(events.len(), 6);
        assert!(
            matches!(&events[1], EventKind::ToolCall { id: Some(i), name, .. } if name == "shell" && i == "1")
        );
        assert!(
            matches!(&events[2], EventKind::ToolResult { id: Some(i), is_error: false, .. } if i == "1")
        );
        assert!(
            matches!(&events[4], EventKind::Result { text: Some(t), is_error: false, .. } if t == "Feito")
        );
        assert!(matches!(&events[5], EventKind::Raw { .. }));
    }
}

#[cfg(test)]
mod token_tests {
    use super::*;
    use super::tests::spec;

    #[test]
    fn tokens_vem_do_usage_do_claude_e_do_codex() {
        let claude = serde_json::json!({"input_tokens": 10, "cache_read_input_tokens": 90, "cache_creation_input_tokens": 5, "output_tokens": 7});
        assert_eq!(claude_tokens(&claude), Some(crate::model::TokenUsage { input: 105, output: 7, cached: 90, cache_write: 5 }));
        assert_eq!(claude_tokens(&serde_json::Value::Null), None);
        let codex = serde_json::json!({"input_tokens": 200, "cached_input_tokens": 150, "output_tokens": 30});
        assert_eq!(codex_tokens(&codex), Some(crate::model::TokenUsage { input: 200, output: 30, cached: 150, cache_write: 0 }));
    }

    fn unknown_after(agent: AgentKind, lines: &[&str]) -> (u64, Vec<(String, u64)>) {
        let mut state = ParseState::default();
        for line in lines {
            parse_line(agent, line, &mut state);
        }
        let mut list: Vec<_> = state.tally.unknown.into_iter().collect();
        list.sort();
        (state.tally.lines, list)
    }

    #[test]
    fn stream_do_claude_conta_tipos_desconhecidos_e_ignora_o_ruido() {
        let (lines, unknown) = unknown_after(
            AgentKind::ClaudeCode,
            &[
                r#"{"type":"system","subtype":"init","session_id":"s1","model":"claude-opus-5-5","tools":[]}"#,
                r#"{"type":"system","subtype":"hook_response","hook_name":"SessionStart:startup","exit_code":0,"session_id":"s1"}"#,
                r#"{"type":"system","subtype":"compact_boundary","session_id":"s1"}"#,
                r#"{"type":"stream_event","event":{"type":"content_block_delta"},"session_id":"s1"}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"oi"}]},"session_id":"s1"}"#,
                r#"{"type":"tool_progress","tool_use_id":"tu1","session_id":"s1"}"#,
                r#"{"type":"keep_alive","session_id":"s1"}"#,
                r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","total_cost_usd":0.1,"session_id":"s1"}"#,
                "texto solto",
            ],
        );
        assert_eq!(lines, 8);
        assert_eq!(unknown, [("tool_progress".to_owned(), 1)]);
    }

    #[test]
    fn stream_do_codex_nomeia_itens_desconhecidos_pelo_tipo_do_item() {
        let (lines, unknown) = unknown_after(
            AgentKind::Codex,
            &[
                r#"{"type":"thread.started","thread_id":"0199a213-81c0-7800-8aa1-bbab2a035a53"}"#,
                r#"{"type":"turn.started"}"#,
                r#"{"type":"item.started","item":{"id":"item_0","type":"agent_message","text":""}}"#,
                r#"{"type":"item.updated","item":{"id":"item_1","type":"todo_list","items":[{"text":"ler","completed":true}]}}"#,
                r#"{"type":"item.completed","item":{"id":"item_1","type":"todo_list","items":[]}}"#,
                r#"{"type":"item.completed","item":{"id":"item_2","type":"image_view","path":"a.png"}}"#,
                r#"{"type":"turn.completed","usage":{"input_tokens":24763,"cached_input_tokens":24448,"output_tokens":122}}"#,
                r#"{"type":"turn.rate_limits","primary":{"used_percent":12.0}}"#,
            ],
        );
        assert_eq!(lines, 8);
        assert_eq!(unknown, [("item.completed/image_view".to_owned(), 1), ("turn.rate_limits".to_owned(), 1)]);
    }

    #[test]
    fn stream_do_omp_trata_fim_de_mensagem_do_usuario_e_laco_intermediario_como_conhecidos() {
        let (lines, unknown) = unknown_after(
            AgentKind::Omp,
            &[
                r#"{"type":"session","version":3,"id":"omp-1","timestamp":"2026-11-24T10:00:00Z","cwd":"/tmp"}"#,
                r#"{"type":"agent_start"}"#,
                r#"{"type":"turn_start"}"#,
                r#"{"type":"message_start","message":{"role":"user","content":[]}}"#,
                r#"{"type":"message_end","message":{"role":"user","content":[]}}"#,
                r#"{"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_delta","delta":"Fe"}}"#,
                r#"{"type":"agent_end","isTerminal":false,"messages":[]}"#,
                r#"{"type":"queue_update","steering":[],"followUp":[]}"#,
            ],
        );
        assert_eq!(lines, 8);
        assert_eq!(unknown, [("queue_update".to_owned(), 1)]);
    }

    #[test]
    fn anexos_vao_para_cada_cli_do_jeito_dela() {
        let turn = Turn {
            prompt: "o que tem na tela?".into(),
            resume: Some("sess-9".into()),
            orchestration: None,
            attachments: vec![
                Attachment { name: "a.png".into(), path: "/dados/attachments/t/a.png".into(), mime: "image/png".into() },
                Attachment { name: "b.jpg".into(), path: "/dados/attachments/t/b.jpg".into(), mime: "image/jpeg".into() },
            ],
            deliveries: Vec::new(),
            code_mode: false,
            subtask: false,
        };
        // Claude Code: a pasta liberada uma vez só e os caminhos no fim do prompt.
        let claude = build_invocation(&spec(AgentKind::ClaudeCode), "claude".into(), &turn);
        assert_eq!(claude.args.iter().filter(|a| *a == "--add-dir").count(), 1);
        assert!(claude.args.windows(2).any(|w| w == ["--add-dir", "/dados/attachments/t"]));
        assert!(claude.stdin.starts_with("o que tem na tela?") && claude.stdin.contains("- /dados/attachments/t/b.jpg"));
        // Codex: `--image=` num argumento só, antes da sessão e do `-`.
        let codex = build_invocation(&spec(AgentKind::Codex), "codex".into(), &turn);
        assert!(codex.args.contains(&"--image=/dados/attachments/t/a.png,/dados/attachments/t/b.jpg".to_string()));
        assert_eq!(&codex.args[codex.args.len() - 2..], ["sess-9", "-"]);
        assert_eq!(codex.stdin, "o que tem na tela?");
        // Texto junto com imagem: no Codex o texto vai pelo caminho no prompt, a imagem por `--image`.
        let mut mixed = turn.clone();
        mixed.attachments.push(Attachment { name: "c.log".into(), path: "/dados/attachments/t/c.log".into(), mime: "text/plain; charset=utf-8".into() });
        let codex_mixed = build_invocation(&spec(AgentKind::Codex), "codex".into(), &mixed);
        assert!(!codex_mixed.args.iter().any(|a| a.contains("c.log")));
        assert!(codex_mixed.stdin.contains("- /dados/attachments/t/c.log") && !codex_mixed.stdin.contains("a.png"));
        // SVG e AVIF o modelo não recebe como imagem: vão pelo caminho, como o texto.
        let mut vector = turn.clone();
        vector.attachments = vec![
            Attachment { name: "d.svg".into(), path: "/dados/attachments/t/d.svg".into(), mime: "image/svg+xml".into() },
            Attachment { name: "e.avif".into(), path: "/dados/attachments/t/e.avif".into(), mime: "image/avif".into() },
        ];
        let codex_vector = build_invocation(&spec(AgentKind::Codex), "codex".into(), &vector);
        assert!(!codex_vector.args.iter().any(|a| a.starts_with("--image")), "{:?}", codex_vector.args);
        assert!(codex_vector.stdin.contains("- /dados/attachments/t/d.svg") && codex_vector.stdin.contains("- /dados/attachments/t/e.avif"));
        // Oh My Pi: os caminhos no prompt, lidos pela ferramenta `read`.
        let omp = build_invocation(&spec(AgentKind::Omp), "omp".into(), &turn);
        assert!(omp.stdin.contains("- /dados/attachments/t/a.png"));
    }

    #[test]
    fn claude_pede_e_le_os_pedacos_da_resposta() {
        let inv = build_invocation(&spec(AgentKind::ClaudeCode), "claude".into(), &Turn::first(&spec(AgentKind::ClaudeCode)));
        assert!(inv.args.contains(&"--include-partial-messages".to_string()));
        let mut state = ParseState::default();
        let mut parse = |line: &str| parse_line(AgentKind::ClaudeCode, line, &mut state);
        parse(r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"parent_tool_use_id":null}"#);
        assert_eq!(
            parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Olá"}},"parent_tool_use_id":null}"#),
            [EventKind::Partial { thinking: false, text: "Olá".into() }]
        );
        // O texto sai acumulado: quem perdeu um pedaço não fica com a resposta furada.
        assert_eq!(
            parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":", mundo"}},"parent_tool_use_id":null}"#),
            [EventKind::Partial { thinking: false, text: "Olá, mundo".into() }]
        );
        // Bloco novo recomeça; pedaço de subagente e de argumento de ferramenta não entram.
        parse(r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"thinking"}},"parent_tool_use_id":null}"#);
        assert_eq!(
            parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"thinking_delta","thinking":"Hmm"}},"parent_tool_use_id":null}"#),
            [EventKind::Partial { thinking: true, text: "Hmm".into() }]
        );
        assert!(parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}},"parent_tool_use_id":"toolu_1"}"#).is_empty());
        assert!(parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":"{"}},"parent_tool_use_id":null}"#).is_empty());
        assert!(state.tally.unknown.is_empty());
    }

    #[test]
    fn omp_le_os_pedacos_da_resposta() {
        let mut state = ParseState::default();
        let mut parse = |line: &str| parse_line(AgentKind::Omp, line, &mut state);
        parse(r#"{"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_start"}}"#);
        parse(r#"{"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_delta","delta":"Fe"}}"#);
        assert_eq!(
            parse(r#"{"type":"message_update","message":{"role":"assistant"},"assistantMessageEvent":{"type":"text_delta","delta":"ito"}}"#),
            [EventKind::Partial { thinking: false, text: "Feito".into() }]
        );
        assert!(state.tally.unknown.is_empty());
    }
}

/// Streams reais das CLIs (Claude Code 2.1.333, Codex 0.172.0, Oh My Pi 19.3.0), sem caminhos, ids nem conta.
mod captured {
    use super::*;

    fn events(agent: AgentKind, jsonl: &str) -> Vec<EventKind> {
        let mut state = ParseState::default();
        jsonl.lines().flat_map(|line| parse_line(agent, line, &mut state)).collect()
    }

    fn result(events: &[EventKind]) -> &EventKind {
        events.iter().rfind(|e| matches!(e, EventKind::Result { .. })).expect("um resultado")
    }

    fn context(events: &[EventKind]) -> (Option<u64>, Option<u64>) {
        events.iter().fold((None, None), |(u, w), e| match e {
            EventKind::Context { used, window } => (used.or(u), window.or(w)),
            _ => (u, w),
        })
    }

    #[test]
    fn claude_mede_so_o_turno_com_os_subagentes_e_o_contexto() {
        let events = events(AgentKind::ClaudeCode, include_str!("fixtures/claude1.jsonl"));
        let EventKind::Result { tokens, cost_usd, cumulative, model, by_model, stop, .. } = result(&events) else { unreachable!() };
        assert_eq!(*tokens, Some(TokenUsage { input: 125_011, output: 1336, cached: 93_567, cache_write: 31_432 }));
        assert!((cost_usd.unwrap() - 0.006873745).abs() < 1e-9);
        assert_eq!((*cumulative, by_model.len(), *stop), (Cumulative::default(), 1, None));
        assert_eq!(model.as_deref(), Some("claude-haiku-5-5"));
        // O que a compactação seguinte informou como `pre_tokens`.
        assert_eq!(context(&events), (Some(29_709), Some(1_000_000)));
        let compact = super::captured::events(AgentKind::ClaudeCode, include_str!("fixtures/claude_compact.jsonl"));
        assert_eq!(context(&compact).0, Some(4364));
        // Retomada: o custo é o do turno, não o acumulado (0,00826).
        let EventKind::Result { cost_usd, .. } = result(&compact) else { unreachable!() };
        assert!((cost_usd.unwrap() - 0.001382545).abs() < 1e-9);
    }

    #[test]
    fn claude_separa_o_que_e_do_subagente() {
        let events = events(AgentKind::ClaudeCode, include_str!("fixtures/claude1.jsonl"));
        let agent = events.iter().find_map(|e| match e {
            EventKind::ToolCall { id, name, parent: None, .. } if name == "Agent" => id.clone(),
            _ => None,
        }).expect("a chamada que abriu o subagente");
        let inner: Vec<_> = events.iter().filter(|e| match e {
            EventKind::ToolCall { parent, .. } | EventKind::ToolResult { parent, .. } => parent.as_deref() == Some(&agent),
            _ => false,
        }).collect();
        assert!(matches!(inner[..], [EventKind::ToolCall { name, .. }, EventKind::ToolResult { .. }] if name == "Read"), "{inner:?}");
        let said: Vec<_> = events.iter().filter_map(|e| match e { EventKind::Message { text } => Some(text.as_str()), _ => None }).collect();
        assert_eq!(said, ["FIM"]);
    }

    #[test]
    fn claude_diz_por_que_parou_e_o_modelo_que_respondeu() {
        let jsonl = include_str!("fixtures/claude_turns.jsonl");
        let events = events(AgentKind::ClaudeCode, jsonl);
        // O `init` disse Haiku.
        assert!(events.iter().any(|e| matches!(e, EventKind::SessionStarted { model: Some(m), .. } if m == "claude-haiku-5-5")));
        let EventKind::Result { text, is_error: true, stop: got, model, tokens, .. } = result(&events) else { panic!() };
        assert_eq!((text.as_deref(), *got, model.as_deref()), (Some("Reached maximum number of turns (1)"), Some(StopReason::MaxTurns), Some("claude-sonnet-5-5")));
        assert!(tokens.unwrap().output > 0, "o `usage` do teto vem zerado");
    }

    #[test]
    fn claude_sem_uso_por_turno_marca_o_custo_como_acumulado() {
        let line = r#"{"type":"result","subtype":"success","result":"ok","total_cost_usd":0.5,"usage":{"input_tokens":1,"output_tokens":2}}"#;
        let events = events(AgentKind::ClaudeCode, line);
        assert!(matches!(result(&events), EventKind::Result { cumulative: Cumulative { cost: true, tokens: false }, cost_usd: Some(c), .. } if *c == 0.5));
    }

    #[test]
    fn codex_marca_os_tokens_como_acumulados_e_mostra_o_patch_que_falhou() {
        let events = events(AgentKind::Codex, include_str!("fixtures/codex1.jsonl"));
        assert!(matches!(result(&events), EventKind::Result { cumulative: Cumulative { cost: false, tokens: true }, .. }));
        let failed = of(AgentKind::Codex).parse_stderr("ERROR codex_core: error=apply_patch verification failed: Failed to find expected lines".into());
        assert!(matches!(failed, EventKind::Error { message } if message.starts_with("apply_patch verification failed")));
        assert!(matches!(of(AgentKind::Codex).parse_stderr("aviso".into()), EventKind::Stderr { .. }));
    }

    #[test]
    fn omp_informa_o_contexto_e_soma_so_o_turno() {
        let events = events(AgentKind::Omp, include_str!("fixtures/omp1.jsonl"));
        assert_eq!(context(&events), (Some(53_748), None), "o tamanho da janela não vem no stream");
        assert!(matches!(result(&events), EventKind::Result { cumulative: Cumulative { cost: false, tokens: false }, .. }));
    }

    #[test]
    fn saida_cortada_diz_o_tamanho_que_tinha() {
        let limit = tool_output_chars();
        assert_eq!(truncate("curta"), ("curta".into(), None));
        let (kept, full) = truncate(&"é".repeat(limit + 5));
        assert!(kept.starts_with('é') && full == Some(limit as u64 + 5));
    }
}

#[cfg(test)]
mod login_tests {
    use super::*;

    #[test]
    fn status_do_claude_le_so_o_estado_e_o_tipo_de_login() {
        let claude = of(AgentKind::ClaudeCode);
        assert_eq!(claude.login_status_args(), Some(&["auth", "status", "--json"][..]));
        let logged = r#"{"loggedIn": true, "authMethod": "claude.ai", "email": "ana@example.com", "orgName": "Org", "subscriptionType": "max"}"#;
        assert_eq!(claude.parse_login_status(true, logged), Some((LoginState::LoggedIn, Some(LoginMethod::Subscription))));
        let key = r#"{"loggedIn": true, "authMethod": "api_key", "apiKeySource": "ANTHROPIC_API_KEY"}"#;
        assert_eq!(claude.parse_login_status(true, key), Some((LoginState::LoggedIn, Some(LoginMethod::ApiKey))));
        let out = r#"{"loggedIn": false, "authMethod": "none"}"#;
        assert_eq!(claude.parse_login_status(false, out), Some((LoginState::LoggedOut, None)));
        let other = "aviso antes\n{\"loggedIn\": true, \"authMethod\": \"oauth_token\"}\n";
        assert_eq!(claude.parse_login_status(true, other), Some((LoginState::LoggedIn, Some(LoginMethod::Other))));
        assert_eq!(claude.parse_login_status(false, "error: unknown command 'auth'"), None);
    }

    #[test]
    fn status_do_codex_vem_do_texto_sem_ler_a_chave() {
        let codex = of(AgentKind::Codex);
        assert_eq!(codex.login_status_args(), Some(&["login", "status"][..]));
        let chatgpt = "WARNING: proceeding, even though we could not create PATH aliases\nLogged in using ChatGPT\n";
        assert_eq!(codex.parse_login_status(true, chatgpt), Some((LoginState::LoggedIn, Some(LoginMethod::Subscription))));
        assert_eq!(
            codex.parse_login_status(true, "Logged in using an API key - sk-proj-***ABCDE"),
            Some((LoginState::LoggedIn, Some(LoginMethod::ApiKey)))
        );
        assert_eq!(codex.parse_login_status(false, "Not logged in"), Some((LoginState::LoggedOut, None)));
        assert_eq!(codex.parse_login_status(false, "error: unrecognized subcommand"), None);
    }

    #[test]
    fn oh_my_pi_nao_tem_comando_de_status_de_login() {
        assert_eq!(of(AgentKind::Omp).login_status_args(), None);
    }

    /// O resultado de ferramenta de uma linha, com as imagens.
    fn images_of(agent: AgentKind, line: &str) -> (String, Vec<ToolImage>) {
        let events = parse_line(agent, line, &mut ParseState::default());
        match events.as_slice() {
            [EventKind::ToolResult { output, images, .. }] => (output.clone(), images.clone()),
            other => panic!("esperava um tool_result: {other:?}"),
        }
    }

    #[test]
    fn imagem_de_ferramenta_sai_do_texto_e_vem_a_parte_nas_tres_clis() {
        let png = |data: &str| ToolImage { name: String::new(), mime: "image/png".into(), data: Some(data.into()) };
        // Claude Code: o Read de um PNG e um screenshot de MCP chegam como bloco `source` em base64.
        let claude = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":[{"type":"text","text":"tela"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgo="}}]}]}}"#;
        assert_eq!(images_of(AgentKind::ClaudeCode, claude), ("tela".into(), vec![png("iVBORw0KGgo=")]));
        // Codex: o resultado de MCP traz o bloco do MCP (`data` + `mimeType`), dentro de `content`.
        let codex = r#"{"type":"item.completed","item":{"id":"i1","type":"mcp_tool_call","status":"completed","result":{"content":[{"type":"image","data":"AAAA","mimeType":"image/png"}]}}}"#;
        assert_eq!(images_of(AgentKind::Codex, codex), (String::new(), vec![png("AAAA")]));
        // Oh My Pi: o mesmo formato no fim da ferramenta.
        let omp = r#"{"type":"tool_execution_end","toolCallId":"c1","result":{"content":[{"type":"image","data":"BBBB","mimeType":"image/png"},{"type":"text","text":"ok"}]},"isError":false}"#;
        assert_eq!(images_of(AgentKind::Omp, omp), ("ok".into(), vec![png("BBBB")]));
    }

    #[test]
    fn imagens_alem_do_limite_viram_nota_e_o_base64_nunca_vai_para_o_texto() {
        let block = r#"{"type":"image","source":{"type":"base64","media_type":"image/png","data":"QUJD"}}"#;
        let blocks = [block; MAX_TOOL_IMAGES + 2].join(",");
        let line = format!(r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","content":[{blocks}]}}]}}}}"#);
        let (output, images) = images_of(AgentKind::ClaudeCode, &line);
        assert_eq!(images.len(), MAX_TOOL_IMAGES);
        assert_eq!(output, "[2 imagem(ns) a mais não guardada(s)]");
        // Bloco de imagem sem dados não é imagem: fica como JSON, como qualquer bloco desconhecido.
        let empty = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":[{"type":"image","source":{"type":"url","url":"https://x"}}]}]}}"#;
        let (output, images) = images_of(AgentKind::ClaudeCode, empty);
        assert!(images.is_empty() && output.contains("https://x"), "{output}");
    }

    #[test]
    fn referencia_da_imagem_vai_ao_banco_sem_os_bytes() {
        let event = EventKind::ToolResult {
            id: None, output: String::new(), is_error: false, full_chars: None, parent: None,
            images: vec![ToolImage { name: "a-ferramenta.png".into(), mime: "image/png".into(), data: Some("segredo".into()) }],
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("a-ferramenta.png") && !json.contains("segredo"), "{json}");
        // Evento sem imagem continua igual ao de antes, e o de antes continua lendo.
        let plain: EventKind = serde_json::from_str(r#"{"type":"tool_result","id":null,"output":"x","is_error":false}"#).unwrap();
        assert!(matches!(plain, EventKind::ToolResult { ref images, .. } if images.is_empty()));
        assert!(!serde_json::to_string(&plain).unwrap().contains("images"));
    }

    #[test]
    fn lista_de_tarefas_do_codex_vira_o_plano_inteiro_com_o_passo_em_andamento() {
        use crate::model::{PlanItem, PlanStatus as S};
        let plan = |line: &str| match parse_line(AgentKind::Codex, line, &mut ParseState::default()).as_slice() {
            [EventKind::Plan { items }] => items.clone(),
            other => panic!("esperava um plano: {other:?}"),
        };
        let item = |text: &str, status| PlanItem { text: text.into(), status };
        let started = r#"{"type":"item.started","item":{"id":"i1","type":"todo_list","items":[{"text":"ler","completed":false},{"text":"mudar","completed":false}]}}"#;
        assert_eq!(plan(started), [item("ler", S::Pending), item("mudar", S::Pending)]);
        let updated = r#"{"type":"item.updated","item":{"id":"i1","type":"todo_list","items":[{"text":"ler","completed":true},{"text":"mudar","completed":false},{"text":" ","completed":false},{"text":"testar","completed":false}]}}"#;
        assert_eq!(plan(updated), [item("ler", S::Completed), item("mudar", S::InProgress), item("testar", S::Pending)]);
        let done = r#"{"type":"item.completed","item":{"id":"i1","type":"todo_list","items":[{"text":"ler","completed":true}]}}"#;
        assert_eq!(plan(done), [item("ler", S::Completed)]);
    }
}

/// Antigravity (`agy` 1.5.30). `fixtures/agy1.jsonl` é a saída real de dois turnos seguidos da mesma conversa
/// (`--conversation`), capturada num HOME temporário e sem caminhos, ids nem conta; a lista de ferramentas do `init`
/// foi encurtada. As linhas de `denied_actions`, `status: ERROR` e `AGY_ERROR` abaixo foram montadas a partir das
/// notas de teste da CLI (não capturadas).
mod agy {
    use super::*;
    use crate::model::{Cumulative, StopReason, TokenUsage};

    fn spec(autonomy: Autonomy) -> TaskSpec {
        TaskSpec { autonomy, ..tests::spec(AgentKind::Agy) }
    }

    fn orchestration() -> Orchestration {
        Orchestration {
            url: "http://127.0.0.1:7317/mcp/abc".into(),
            omp_extension: None,
            agy_dir: Some("/dados/agy-mcp".into()),
            token: "token-da-tarefa".into(),
            delegate: true,
        }
    }

    fn settings(args: &[String]) -> Option<Value> {
        let at = args.iter().position(|a| a == "--settings")?;
        Some(serde_json::from_str(&args[at + 1]).unwrap())
    }

    #[test]
    fn prompt_vai_pelo_stdin_em_stream_json_com_a_funcao_no_primeiro_turno() {
        let s = spec(Autonomy::Edit);
        let inv = build_invocation(&s, "agy".into(), &Turn::first(&s));
        assert!(inv.args.windows(2).any(|w| w == ["--input-format", "stream-json"]));
        assert!(inv.args.windows(2).any(|w| w == ["--output-format", "stream-json"]));
        assert!(!inv.args.iter().any(|a| a == "-p" || a.contains("faça algo")), "{:?}", inv.args);
        let line: Value = serde_json::from_str(inv.stdin.trim_end()).unwrap();
        assert_eq!(line["event"], "user");
        let content = line["message"]["content"].as_str().unwrap();
        assert!(content.contains("revisor") && content.ends_with("--faça algo"), "{content}");

        let resumed = Turn { resume: Some("conv-9".into()), ..Turn::first(&s) };
        let inv = build_invocation(&s, "agy".into(), &resumed);
        assert!(inv.args.windows(2).any(|w| w == ["--conversation", "conv-9"]));
        let line: Value = serde_json::from_str(inv.stdin.trim_end()).unwrap();
        assert_eq!(line["message"]["content"], "--faça algo", "a função só abre o primeiro turno");
    }

    #[test]
    fn autonomia_vira_modo_e_regras_de_permissao() {
        // Só leitura: o `--mode plan` não bloqueia escrita, então vai por `deny`.
        let ro = spec(Autonomy::ReadOnly);
        let args = build_invocation(&ro, "agy".into(), &Turn::first(&ro)).args;
        assert!(!args.iter().any(|a| a == "plan" || a == "--dangerously-skip-permissions"), "{args:?}");
        assert_eq!(settings(&args).unwrap(), json!({ "permissions": { "deny": ["write_file(*)", "command(*)"] } }));
        // Revisão com comandos: os do preset, sem gravar.
        let review = TaskSpec { review_of: Some(uuid::Uuid::nil()), commands: vec!["cargo".into()], ..spec(Autonomy::ReadOnly) };
        let args = build_invocation(&review, "agy".into(), &Turn::first(&review)).args;
        assert_eq!(settings(&args).unwrap(), json!({ "permissions": { "allow": ["command(cargo)"], "deny": ["write_file(*)"] } }));
        // Edição sem lista: todo comando negado por regra, que volta ao agent como erro da ferramenta (o turno segue).
        let plain = spec(Autonomy::Edit);
        let args = build_invocation(&plain, "agy".into(), &Turn::first(&plain)).args;
        assert!(args.windows(2).any(|w| w == ["--mode", "accept-edits"]), "{args:?}");
        assert_eq!(settings(&args).unwrap(), json!({ "permissions": { "deny": ["command(*)"] } }));
        // `ask` cai em `edit`.
        let ask = spec(Autonomy::Ask);
        assert_eq!(settings(&build_invocation(&ask, "agy".into(), &Turn::first(&ask)).args).unwrap(), json!({ "permissions": { "deny": ["command(*)"] } }));
        // Com lista: só o `allow`, sem o `deny` (não conferido se o `allow` mais específico venceria).
        let edit = TaskSpec { commands: vec!["gh".into(), "az".into()], ..spec(Autonomy::Edit) };
        let args = build_invocation(&edit, "agy".into(), &Turn::first(&edit)).args;
        assert_eq!(settings(&args).unwrap(), json!({ "permissions": { "allow": ["command(gh)", "command(az)"] } }));
        let any = TaskSpec { commands: vec!["*".into()], ..spec(Autonomy::Edit) };
        assert_eq!(settings(&build_invocation(&any, "agy".into(), &Turn::first(&any)).args).unwrap(), json!({ "permissions": { "allow": ["command(*)"] } }));
        // Tudo liberado.
        let full = spec(Autonomy::Full);
        let args = build_invocation(&full, "agy".into(), &Turn::first(&full)).args;
        assert!(args.contains(&"--dangerously-skip-permissions".to_string()) && settings(&args).is_none());
    }

    #[test]
    fn modelo_e_esforco_so_o_que_a_cli_aceita() {
        let s = TaskSpec { model: Some("gemini-4-neon-high".into()), effort: Some("xhigh".into()), ..spec(Autonomy::Edit) };
        let args = build_invocation(&s, "agy".into(), &Turn::first(&s)).args;
        assert!(args.windows(2).any(|w| w == ["--model", "gemini-4-neon-high"]));
        assert!(args.windows(2).any(|w| w == ["--effort", "xhigh"]));
        let s = TaskSpec { effort: Some("turbo".into()), ..spec(Autonomy::Edit) };
        assert!(!build_invocation(&s, "agy".into(), &Turn::first(&s)).args.contains(&"--effort".to_string()));
    }

    #[test]
    fn mcp_pela_pasta_extra_com_o_token_so_no_ambiente() {
        for autonomy in [Autonomy::ReadOnly, Autonomy::Edit, Autonomy::Full] {
            let s = spec(autonomy);
            let inv = build_invocation(&s, "agy".into(), &Turn { orchestration: Some(orchestration()), ..Turn::first(&s) });
            assert!(inv.args.windows(2).any(|w| w == ["--add-dir", "/dados/agy-mcp"]), "{autonomy:?}: {:?}", inv.args);
            assert!(!inv.args.iter().any(|a| a.contains("token-da-tarefa")), "token no argv: {:?}", inv.args);
            assert!(inv.env.contains(&(MCP_TOKEN_ENV.to_owned(), "token-da-tarefa".to_owned())));
            assert!(inv.env.contains(&(crate::orchestration::OMP_URL_ENV.to_owned(), "http://127.0.0.1:7317/mcp/abc".to_owned())));
            let allow = settings(&inv.args).unwrap()["permissions"]["allow"].clone();
            assert_eq!(allow[0], "mcp(agent_vision/*)", "{autonomy:?}: sem regra, a CLI nega o MCP");
        }
        // Sem a pasta (o daemon não achou o `av`), a tarefa roda sem o MCP.
        let s = spec(Autonomy::Edit);
        let o = Orchestration { agy_dir: None, ..orchestration() };
        let inv = build_invocation(&s, "agy".into(), &Turn { orchestration: Some(o.clone()), ..Turn::first(&s) });
        assert!(!inv.args.contains(&"--add-dir".to_string()) && inv.env.is_empty());
        assert_eq!(interactive_tools(AgentKind::Agy, &o), (Vec::new(), Vec::new()));
        // O terminal recebe a mesma pasta e a regra do MCP; o token, só no ambiente.
        let (args, env) = interactive_tools(AgentKind::Agy, &orchestration());
        assert!(args.windows(2).any(|w| w == ["--add-dir", "/dados/agy-mcp"]));
        assert!(args.iter().all(|a| !a.contains("token-da-tarefa")) && env.iter().any(|(k, _)| k == MCP_TOKEN_ENV));
        // O arquivo leva só o comando da ponte: nada de endereço nem token.
        let config = crate::adapters::agy::mcp_config(std::path::Path::new("/usr/bin/av"));
        assert_eq!(config["mcpServers"]["agent_vision"], json!({ "command": "/usr/bin/av", "args": ["mcp", "task"], "timeoutSeconds": 600 }));
    }

    #[test]
    fn anexos_vao_pelo_caminho_com_a_pasta_no_workspace() {
        let s = spec(Autonomy::Edit);
        let turn = Turn {
            attachments: vec![Attachment { name: "a.png".into(), path: "/dados/attachments/t/a.png".into(), mime: "image/png".into() }],
            ..Turn::first(&s)
        };
        let inv = build_invocation(&s, "agy".into(), &turn);
        assert!(inv.args.windows(2).any(|w| w == ["--add-dir", "/dados/attachments/t"]));
        let line: Value = serde_json::from_str(inv.stdin.trim_end()).unwrap();
        assert!(line["message"]["content"].as_str().unwrap().contains("- /dados/attachments/t/a.png"));
    }

    fn events(jsonl: &str) -> (Vec<EventKind>, ParseState) {
        let mut state = ParseState::default();
        let events = jsonl.lines().flat_map(|line| parse_line(AgentKind::Agy, line, &mut state)).collect();
        (events, state)
    }

    #[test]
    fn le_o_stream_real_de_dois_turnos() {
        let (events, state) = events(include_str!("fixtures/agy1.jsonl"));
        assert!(state.tally.unknown.is_empty(), "{:?}", state.tally.unknown);
        assert_eq!(events[0], EventKind::SessionStarted { session_id: "id-agy-1".into(), model: None, commands: Vec::new() });
        let calls: Vec<_> = events.iter().filter_map(|e| match e {
            EventKind::ToolCall { id, name, input, .. } => Some((id.clone().unwrap(), name.clone(), input.clone())),
            _ => None,
        }).collect();
        assert_eq!(calls[0], ("step-5".into(), "read_file".into(), json!({ "Path": "/projeto/nota.txt" })));
        assert_eq!(calls[1], ("step-7".into(), "run_command".into(), json!({ "CommandLine": "ls" })));
        assert_eq!(calls.len(), 4);
        let results: Vec<_> = events.iter().filter_map(|e| match e {
            EventKind::ToolResult { id, output, is_error, .. } => Some((id.clone().unwrap(), output.clone(), *is_error)),
            _ => None,
        }).collect();
        assert_eq!(results[0], ("step-5".into(), "1 lines, 9 bytes".into(), false));
        assert!(results[1].1.contains("nota.txt") && !results[1].2);
        // A regra `deny` vira erro da ferramenta, e o turno continua.
        assert!(results[2].2 && results[2].1.contains("Permission denied for command(ls)"), "{:?}", results[2]);
        // Os pedaços da resposta saem acumulados, e a resposta inteira no fim do passo.
        assert!(events.contains(&EventKind::Partial { thinking: false, text: "Conteúdo de [nota.txt](file:///".into() }) || events.iter().any(|e| matches!(e, EventKind::Partial { text, .. } if text.starts_with("Conteúdo de [nota.txt]"))));
        assert!(events.contains(&EventKind::Message { text: "Conteúdo de [nota.txt](file:///projeto/nota.txt): `linha um`\n\nSaída do `ls`: `nota.txt`".into() }));
        assert!(events.contains(&EventKind::Context { used: Some(2138 + 8297 + 75), window: None }));
        let results: Vec<_> = events.iter().filter(|e| matches!(e, EventKind::Result { .. })).collect();
        let EventKind::Result { text, is_error, tokens, cumulative, duration_ms, stop, .. } = results[0] else { unreachable!() };
        assert_eq!(text.as_deref(), Some("Conteúdo de [nota.txt](file:///projeto/nota.txt): `linha um`\n\nSaída do `ls`: `nota.txt`"));
        assert!(!is_error && stop.is_none());
        // `duration_seconds` do Antigravity é acumulado da sessão, não do turno.
        assert_eq!(*duration_ms, None);
        // O `usage` do `result` é o total da conversa (`num_turns` 2): o `Runner` desconta pela `Task.meter`.
        assert_eq!(*tokens, Some(TokenUsage { input: 16_727 + 24_076, output: 344, cached: 24_076, cache_write: 0 }));
        assert_eq!(*cumulative, Cumulative { cost: false, tokens: true });
        assert!(matches!(results[1], EventKind::Result { tokens: Some(t), .. } if t.output == 952));
    }

    #[test]
    fn edicao_com_comando_negado_segue_e_conclui() {
        // `fixtures/agy_edit_denied.jsonl` foi montada (não capturada) no formato real da 1.5.30: uma tarefa `edit`
        // sem lista tenta `cargo test`, a regra `deny` nega, e o agent continua e termina.
        let (events, state) = events(include_str!("fixtures/agy_edit_denied.jsonl"));
        assert!(state.tally.unknown.is_empty(), "{:?}", state.tally.unknown);
        assert!(events.iter().any(|e| matches!(e, EventKind::ToolResult { id: Some(id), is_error: true, output, .. }
            if id == "step-2" && output.contains("Permission denied for command(cargo test)"))));
        assert!(events.iter().any(|e| matches!(e, EventKind::ToolResult { id: Some(id), is_error: false, .. } if id == "step-3")));
        assert!(!events.iter().any(|e| matches!(e, EventKind::Error { .. })));
        assert!(matches!(events.last(), Some(EventKind::Result { is_error: false, stop: None, text: Some(t), .. })
            if t == "Editei a.txt; o cargo test foi negado."));
    }

    #[test]
    fn negacao_sem_regra_e_erro_viram_eventos_claros() {
        // Montadas a partir das notas: `denied_actions` encerra o turno, mas com `SUCCESS` ele não conta como falha.
        let (events, state) = events(concat!(
            r#"{"event":"result","result":{"conversation_id":"c","status":"SUCCESS","response":"","num_turns":1,"denied_actions":[{"action":"command","display_name":"Bash"}],"usage":{"input_tokens":10,"output_tokens":2,"cache_read_tokens":0}}}"#,
            "\n",
            r#"{"event":"result","result":{"conversation_id":"c","status":"ERROR","error":{"message":"cota esgotada"}}}"#,
            "\n",
            r#"{"event":"step_update","step_update":{"step_index":1,"state":"DONE","step_type":"plan_update"}}"#,
        ));
        assert_eq!(events[0], EventKind::Error { message: "o Antigravity negou sem ninguém para aprovar: command (Bash)".into() });
        assert!(matches!(&events[1], EventKind::Result { is_error: false, stop: None, .. }), "{:?}", events[1]);
        assert!(matches!(&events[2], EventKind::Result { is_error: true, stop: Some(StopReason::Error), text: Some(t), .. } if t == "cota esgotada"));
        assert_eq!(state.tally.unknown.get("step_update/plan_update"), Some(&1), "passo de tipo novo aparece no formato dos logs");
        let agy = of(AgentKind::Agy);
        assert_eq!(agy.parse_stderr(r#"AGY_ERROR: {"message":"falha do modelo"}"#.into()), EventKind::Error { message: "falha do modelo".into() });
        assert_eq!(agy.parse_stderr("AGY_ERROR: sem json".into()), EventKind::Error { message: "sem json".into() });
        assert!(matches!(agy.parse_stderr("aviso".into()), EventKind::Stderr { .. }));
    }

    #[test]
    fn status_de_login_le_so_o_tipo() {
        let agy = of(AgentKind::Agy);
        assert_eq!(agy.login_status_args(), Some(&["login", "--status"][..]));
        assert_eq!(agy.parse_login_status(true, "Signed in as ana@example.com (Google OAuth).\n"), Some((LoginState::LoggedIn, Some(LoginMethod::Subscription))));
        assert_eq!(agy.parse_login_status(true, "Signed in as x (API key)."), Some((LoginState::LoggedIn, Some(LoginMethod::ApiKey))));
        assert_eq!(agy.parse_login_status(false, "Not signed in."), Some((LoginState::LoggedOut, None)));
        assert_eq!(agy.parse_login_status(true, "outra coisa"), None);
    }

    #[test]
    fn limites_do_plano_saem_do_agy_usage_json() {
        let agy = of(AgentKind::Agy);
        assert_eq!(agy.usage_limits_args(), Some(&["usage", "--json"][..]));
        let sample = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[
            {"name":"Gemini Models","buckets":[
                {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.85,"reset_time":"2026-12-27T13:27:22Z"},
                {"id":"gemini-5h","window":"5h","remaining_fraction":0.97,"reset_time":"2026-12-21T02:41:34Z"}
            ]},
            {"name":"Claude and GPT models","buckets":[
                {"id":"3p-weekly","window":"weekly","remaining_fraction":0.0},
                {"id":"3p-5h","window":"5h","remaining_fraction":1}
            ]}
        ]}}}"#;
        let (limits, plan) = agy.parse_usage_limits(true, sample).unwrap();
        assert_eq!(plan, None);
        assert_eq!(limits.len(), 4);
        // 5 horas vem antes de semanal dentro de cada grupo.
        assert_eq!(limits[0].window, "Gemini Models · five_hour");
        assert!((limits[0].used_percent.unwrap() - 3.0).abs() < 1e-6);
        assert_eq!(limits[0].status, LimitStatus::Allowed);
        assert!(limits[0].resets_at.is_some());
        assert_eq!(limits[1].window, "Gemini Models · weekly");
        assert!((limits[1].used_percent.unwrap() - 15.0).abs() < 1e-6);
        assert_eq!(limits[2].window, "Claude and GPT models · five_hour");
        assert_eq!(limits[2].used_percent, Some(0.0));
        assert_eq!(limits[2].resets_at, None);
        assert_eq!(limits[3].window, "Claude and GPT models · weekly");
        assert_eq!(limits[3].used_percent, Some(100.0));
        assert_eq!(limits[3].status, LimitStatus::Rejected);

        // Um único grupo usa os nomes padrão sem prefixo.
        let single = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[
            {"name":"Gemini Models","buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":0.6}]}
        ]}}}"#;
        let (limits, _) = agy.parse_usage_limits(true, single).unwrap();
        assert_eq!(limits[0].window, "five_hour");
        assert!((limits[0].used_percent.unwrap() - 40.0).abs() < 1e-6);

        assert_eq!(agy.parse_usage_limits(false, sample), None);
        assert_eq!(agy.parse_usage_limits(true, r#"{"status":"ERROR"}"#), None);
        assert_eq!(agy.parse_usage_limits(true, "nao e json"), None);
    }
}
