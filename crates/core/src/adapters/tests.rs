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
        let alone = build_invocation(&no_role, "claude".into(), &Turn::first(&no_role)).args;
        assert!(!alone.iter().any(|a| a.contains("notify_parent")), "{alone:?}");

        let omp = build_invocation(&spec(AgentKind::Omp), "omp".into(), &sub(&spec(AgentKind::Omp))).args;
        assert!(omp.iter().any(|a| a.starts_with("--append-system-prompt=") && a.contains(SUBTASK_GUIDE)));
        // O Codex leva a orientação fora do prompt.
        let codex = build_invocation(&spec(AgentKind::Codex), "codex".into(), &sub(&spec(AgentKind::Codex)));
        assert!(codex_instructions(&codex).contains(SUBTASK_GUIDE) && codex.stdin == "--faça algo", "{}", codex.stdin);
    }

    #[test]
    fn as_quatro_clis_aprendem_a_manter_o_plano_com_a_ferramenta_delas() {
        for (agent, tool) in [
            (AgentKind::ClaudeCode, "ToolSearch"),
            (AgentKind::Codex, "com update_plan:"),
            (AgentKind::Omp, "com a ferramenta todo:"),
            (AgentKind::Agy, "com update_steps:"),
        ] {
            let full = spec(agent);
            let text = |s: &TaskSpec| {
                let inv = build_invocation(s, "cli".into(), &Turn::first(s));
                format!("{}\n{}", inv.args.join("\n"), inv.stdin)
            };
            let guided = text(&full);
            assert!(guided.contains("mantenha o plano à vista") && guided.contains(tool), "{agent:?}: {guided}");
            let read_only = TaskSpec { autonomy: Autonomy::ReadOnly, ..full };
            assert!(!text(&read_only).contains("mantenha o plano à vista"), "{agent:?}");
        }
        // O Codex só oferece a ferramenta com a opção, nos dois jeitos de abrir.
        let s = spec(AgentKind::Codex);
        for inv in [build_invocation(&s, "codex".into(), &Turn::first(&s)), super::codex::live_invocation(&s, "codex".into(), &Turn::first(&s))] {
            assert!(inv.args.windows(2).any(|w| w == ["-c", "tools.update_plan.enabled=true"]), "{:?}", inv.args);
        }
    }

    #[test]
    fn quem_pode_delegar_aprende_a_preferir_o_agent_vision_nas_quatro_clis() {
        for agent in AgentKind::ALL {
            let spec = spec(agent);
            let guided = |delegate: Option<bool>| {
                let orchestration = delegate.map(|delegate| Orchestration {
                    url: "http://127.0.0.1:1/mcp".into(), omp_extension: None, agy_dir: None, token: "t".into(), delegate });
                let inv = build_invocation(&spec, "cli".into(), &Turn { orchestration, ..Turn::first(&spec) });
                format!("{}\n{}", inv.args.join("\n"), inv.stdin).contains(DELEGATE_GUIDE)
            };
            assert!(guided(Some(true)), "{agent:?}");
            // Sem a ferramenta, a orientação mandaria usar o que não existe.
            assert!(!guided(Some(false)) && !guided(None), "{agent:?}");
        }
    }

    #[test]
    fn tarefa_do_usuario_aprende_a_perguntar_a_ele_nas_quatro_clis() {
        for agent in AgentKind::ALL {
            let spec = spec(agent);
            let text = |turn: &Turn| {
                let inv = build_invocation(&spec, "cli".into(), turn);
                format!("{}\n{}", inv.args.join("\n"), inv.stdin).replace("\\n", "\n").replace("\\\"", "\"")
            };
            let user = text(&Turn { asks_user: true, ..Turn::first(&spec) });
            assert!(user.contains(USER_GUIDE) && !user.contains(SUBTASK_GUIDE), "{agent:?}: {user}");
            // A subtarefa pergunta a quem a delegou, e só a ele.
            let sub = text(&Turn { subtask: true, asks_user: true, ..Turn::first(&spec) });
            assert!(sub.contains(SUBTASK_GUIDE) && !sub.contains(USER_GUIDE), "{agent:?}");
            // E o que um comando vivo faz com a entrega dela. O Antigravity solta sozinho o demorado: ali ela espera por ele.
            assert!(sub.contains("Não vigie o CI") && !user.contains("Não vigie o CI"), "{agent:?}: {sub}");
            assert_eq!(sub.contains("não termine antes dele"), agent == AgentKind::Agy, "{agent:?}: {sub}");
            assert!(!text(&Turn::first(&spec)).contains("Pergunta:"), "{agent:?}");
        }
        // A conexão pode falhar mesmo com o servidor configurado na abertura.
        assert!(USER_GUIDE.contains("question_create"));
        assert!(USER_GUIDE.contains("Pergunta:"));
        assert!(crate::model::asks_question("Pergunta: Qual é a data da festa?"));
    }

    #[test]
    fn tarefa_do_usuario_aprende_a_mostrar_imagem_pela_pasta_de_anexos() {
        for agent in AgentKind::ALL {
            let full = spec(agent);
            let text = |spec: &TaskSpec, turn: &Turn| {
                let inv = build_invocation(spec, "cli".into(), turn);
                format!("{}\n{}", inv.args.join("\n"), inv.stdin)
            };
            let turn = Turn { asks_user: true, images_dir: Some("/dados/attachments/t".into()), ..Turn::first(&full) };
            assert!(text(&full, &turn).contains("copie o arquivo para /dados/attachments/t "), "{agent:?}");
            let sub = Turn { subtask: true, ..turn.clone() };
            assert!(!text(&full, &sub).contains("copie o arquivo para"), "{agent:?}");
            let read_only = TaskSpec { autonomy: Autonomy::ReadOnly, ..full };
            assert!(!text(&read_only, &turn).contains("copie o arquivo para"), "{agent:?}");
        }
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
            base_branch: None,
            shared_dirs: Vec::new(),
            panels: false,
            agent,
            prompt: "--faça algo".into(),
            cwd: "/tmp".into(),
            role: Some("revisor".into()),
            model: None,
            effort: None,
            autonomy: Autonomy::Full,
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
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            connections: None,
            skills: None,
            account: None,
            chosen_by: None,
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
        // Com o MCP, o plano sai da `update_plan` do agent-vision, e as ferramentas da CLI ficam desligadas (ADR 0030).
        assert_eq!(inv.env, token_env);
        assert!(inv.args.iter().any(|a| a.contains("update_plan do agent-vision") && !a.contains("TaskCreate")));
        let alone = build_invocation(&s, "claude".into(), &Turn::first(&s));
        assert_eq!(alone.env, [(super::claude::PLAN_TOOLS_ENV.to_string(), "1".to_string())]);
        assert!(no_token_in_argv(&inv.args), "{:?}", inv.args);
        let args = inv.args;
        let config = &args[args.iter().position(|a| a == "--mcp-config").unwrap() + 1];
        let config: Value = serde_json::from_str(config).unwrap();
        assert_eq!(config["mcpServers"]["agent_vision"]["url"], orchestration.url);
        assert_eq!(config["mcpServers"]["agent_vision"]["headers"]["Authorization"], "Bearer ${AV_MCP_TOKEN}");
        // Sem prazo próprio, o Claude Code corta o `wait` em ~60 s.
        assert_eq!(config["mcpServers"]["agent_vision"]["timeout"], 600_000);
        assert!(args.windows(2).any(|w| w == ["--allowedTools", "mcp__agent_vision"]));

        // Só leitura com MCP: `plan` bloquearia o MCP; vai `dontAsk` só com leitura.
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
    fn revisao_roda_em_total_como_qualquer_tarefa() {
        for (agent, flag) in [
            (AgentKind::ClaudeCode, "--dangerously-skip-permissions"),
            (AgentKind::Codex, "--dangerously-bypass-approvals-and-sandbox"),
            (AgentKind::Omp, "--approval-mode=yolo"),
            (AgentKind::Agy, "--dangerously-skip-permissions"),
        ] {
            let s = TaskSpec { review_of: Some(uuid::Uuid::nil()), ..spec(agent) };
            let args = build_invocation(&s, "cli".into(), &Turn::first(&s)).args;
            assert!(args.iter().any(|a| a == flag), "{agent:?}: {args:?}");
        }
    }

    #[test]
    fn claude_invocation_uses_stdin_and_stream_json() {
        let s = spec(AgentKind::ClaudeCode);
        let inv = build_invocation(&s, "claude".into(), &Turn::first(&s));
        assert_eq!(inv.stdin, "--faça algo");
        assert!(inv.args.windows(2).any(|w| w == ["--output-format", "stream-json"]));
        assert!(inv.args.contains(&"--dangerously-skip-permissions".to_string()));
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

        // O ambiente do daemon pode trazer um "0", que vetaria o modo.
        let env = |turn: &Turn| build_invocation(&s, "claude".into(), turn).env.into_iter().find(|(k, _)| k == CODE_MODE_ENV).map(|(_, v)| v);
        assert_eq!((env(&off), env(&on).as_deref()), (None, Some("1")));

        // Retomada ou nova, com ou sem o MCP do daemon: só as ferramentas de leitura, sem pedir permissão.
        let read_only = TaskSpec { autonomy: Autonomy::ReadOnly, ..s.clone() };
        let new = Turn { resume: None, ..on.clone() };
        let mcp = Turn {
            orchestration: Some(Orchestration { url: "http://127.0.0.1:7317/mcp/a".into(), omp_extension: None, agy_dir: None, token: "t".into(), delegate: true }),
            ..new.clone()
        };
        for turn in [&on, &new, &mcp] {
            let args = build_invocation(&read_only, "claude".into(), turn).args;
            assert!(args.windows(2).any(|w| w == ["--tools", "Read,Grep,Glob"]), "{args:?}");
            assert!(args.windows(2).any(|w| w == ["--permission-mode", "dontAsk"]));
            assert!(!args.iter().any(|a| a == "--dangerously-skip-permissions"));
        }
    }

    #[test]
    fn pastas_do_espaco_chegam_a_cada_cli_tambem_ao_retomar() {
        let shared = |agent, autonomy| TaskSpec { autonomy, shared_dirs: vec!["/dev/back".into()], ..spec(agent) };
        let args = |s: &TaskSpec, resume: bool| {
            let turn = Turn { resume: resume.then(|| "s1".to_owned()), ..Turn::first(s) };
            build_invocation(s, "cli".into(), &turn)
        };
        for resume in [false, true] {
            for agent in [AgentKind::ClaudeCode, AgentKind::Agy] {
                let inv = args(&shared(agent, Autonomy::Full), resume);
                assert!(inv.args.windows(2).any(|w| w == ["--add-dir", "/dev/back"]), "{agent:?}: {:?}", inv.args);
            }
            let omp = args(&shared(AgentKind::Omp, Autonomy::Full), resume);
            assert!(omp.args.iter().any(|a| a == "--add-dir=/dev/back"), "{:?}", omp.args);
        }
        // O agent fica sabendo das pastas, e na só leitura o texto não promete edição.
        assert!(codex_instructions(&args(&shared(AgentKind::Codex, Autonomy::Full), false)).contains("ler e editar estas pastas"));
        let read = codex_instructions(&args(&shared(AgentKind::Codex, Autonomy::ReadOnly), false));
        assert!(read.contains("/dev/back") && !read.contains("editar estas pastas"));
        assert!(!args(&spec(AgentKind::ClaudeCode), false).args.iter().any(|a| a == "--add-dir"));
    }

    #[test]
    fn codex_invocation_reads_prompt_from_stdin() {
        let s = spec(AgentKind::Codex);
        let inv = build_invocation(&s, "codex".into(), &Turn::first(&s));
        assert_eq!(inv.args.last().unwrap(), "-");
        assert!(inv.args.contains(&"--dangerously-bypass-approvals-and-sandbox".to_string()));
        assert_eq!(inv.stdin, "--faça algo", "só o que o usuário escreveu: os hooks leem isto como texto dele");
    }

    /// O que o Codex lê do `-c developer_instructions=…`.
    fn codex_instructions(inv: &Invocation) -> String {
        let arg = inv.args.iter().find(|a| a.starts_with("developer_instructions=")).unwrap_or_else(|| panic!("{:?}", inv.args));
        arg.parse::<toml::Table>().unwrap()["developer_instructions"].as_str().unwrap().to_owned()
    }

    #[test]
    fn codex_por_turno_recebe_as_instrucoes_fora_do_prompt() {
        let text = "use \"aspas\", \\barra e 'apóstrofo'\n\n```toml\na = 1\n```\u{7f}";
        let s = TaskSpec { instructions: Some(text.into()), ..spec(AgentKind::Codex) };
        // Na retomada também: depois de compactar, a CLI remonta o começo da conversa com o que recebeu agora.
        for resume in [None, Some("th-1".to_owned())] {
            let inv = build_invocation(&s, "codex".into(), &Turn { resume, ..Turn::first(&s) });
            let read = codex_instructions(&inv);
            assert!(read.contains("revisor") && read.contains(text), "{read}");
            assert_eq!(inv.stdin, "--faça algo");
        }
        // O que não cabe num argumento volta a abrir o primeiro prompt, e só ele.
        let long = TaskSpec { instructions: Some("x".repeat(30_000)), ..s };
        let inv = build_invocation(&long, "codex".into(), &Turn::first(&long));
        assert!(inv.stdin.contains("revisor") && inv.stdin.ends_with("--faça algo") && !inv.args.iter().any(|a| a.starts_with("developer_")));
        let resumed = Turn { resume: Some("th-1".into()), ..Turn::first(&long) };
        assert_eq!(build_invocation(&long, "codex".into(), &resumed).stdin, "--faça algo");
        // Sem função nem instruções, a do `config.toml` do usuário fica valendo.
        let bare = TaskSpec { role: None, ..spec(AgentKind::Codex) };
        let turn = Turn::first(&bare);
        let has = build_invocation(&bare, "codex".into(), &turn).args.iter().any(|a| a.starts_with("developer_"));
        assert_eq!(has, persona(&bare, &turn).is_some());
    }

    #[test]
    fn resume_continues_the_session() {
        let turn = Turn {
            fork: false,
            message_id: None,
            prompt: "e agora?".into(),
            resume: Some("sess-9".into()),
            orchestration: None,
            attachments: vec![],
            author: None,
            deliveries: Vec::new(),
            notes: Vec::new(),
            watches: Vec::new(),
            panel: None,
            code_mode: false,
            subtask: false,
            asks_user: false,
            images_dir: None,
            rules_dir: None,
        };
        let claude = build_invocation(&spec(AgentKind::ClaudeCode), "claude".into(), &turn);
        assert!(claude.args.windows(2).any(|w| w == ["--resume", "sess-9"]));
        assert_eq!(claude.stdin, "e agora?");

        let codex = build_invocation(&spec(AgentKind::Codex), "codex".into(), &turn);
        assert_eq!(&codex.args[..2], ["exec", "resume"]);
        assert!(!codex.args.contains(&"-C".to_string()));
        assert!(codex.args.contains(&"--dangerously-bypass-approvals-and-sandbox".to_string()));
        let read_only = TaskSpec { autonomy: Autonomy::ReadOnly, ..spec(AgentKind::Codex) };
        let args = build_invocation(&read_only, "codex".into(), &turn).args;
        assert!(args.contains(&r#"sandbox_mode="read-only""#.to_string()), "{args:?}");
        assert_eq!(&codex.args[codex.args.len() - 2..], ["sess-9", "-"]);
        // O papel só é anunciado no primeiro turno.
        assert_eq!(codex.stdin, "e agora?");

        let omp = build_invocation(&spec(AgentKind::Omp), "omp".into(), &turn);
        assert!(omp.args.iter().any(|arg| arg == "--resume=sess-9"));
        assert!(omp.args.iter().any(|arg| arg == "--approval-mode=yolo"));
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
            EventKind::SessionStarted { session_id: "omp-1".into(), model: None, commands: Vec::new(), command_details: Vec::new() },
            EventKind::Context { used: Some(180), window: None },
            EventKind::Thinking { text: "Análise".into() },
            EventKind::ToolCall { id: Some("call-1".into()), name: "read".into(), input: json!({"path":"README.md"}), parent: None, script: None, full_content: None },
            EventKind::ToolResult { id: Some("call-1".into()), output: "olá".into(), is_error: false, full_chars: None, parent: None, images: Vec::new(), patch: None },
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
                command_details: Vec::new(),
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
                EventKind::SessionStarted { session_id: "s1".into(), model: Some("opus".into()), commands: Vec::new(), command_details: Vec::new() },
                EventKind::Message { text: "Olá".into() },
                EventKind::ToolCall {
                    id: Some("tu1".into()),
                    name: "Bash".into(),
                    input: json!({"command":"ls"}), parent: None, script: None, full_content: None },
                EventKind::ToolResult {
                    id: Some("tu1".into()),
                    output: "a.txt".into(),
                    is_error: false, full_chars: None, parent: None, images: Vec::new(), patch: None },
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
                r#"{"type":"tool_progress","tool_use_id":"tu1","tool_name":"Bash","elapsed_time_seconds":30,"heartbeat":true,"session_id":"s1"}"#,
                r#"{"type":"keep_alive","session_id":"s1"}"#,
                r#"{"type":"tipo_inventado","session_id":"s1"}"#,
                r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","total_cost_usd":0.1,"session_id":"s1"}"#,
                "texto solto",
            ],
        );
        assert_eq!(lines, 9);
        assert_eq!(unknown, [("tipo_inventado".to_owned(), 1)]);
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
        assert_eq!(unknown, []);
    }

    #[test]
    fn anexos_vao_para_cada_cli_do_jeito_dela() {
        let turn = Turn {
            fork: false,
            message_id: None,
            prompt: "o que tem na tela?".into(),
            resume: Some("sess-9".into()),
            orchestration: None,
            attachments: vec![
                Attachment { name: "a.png".into(), path: "/dados/attachments/t/a.png".into(), mime: "image/png".into() },
                Attachment { name: "b.jpg".into(), path: "/dados/attachments/t/b.jpg".into(), mime: "image/jpeg".into() },
            ],
            author: None,
            deliveries: Vec::new(),
            notes: Vec::new(),
            watches: Vec::new(),
            panel: None,
            code_mode: false,
            subtask: false,
            asks_user: false,
            images_dir: None,
            rules_dir: None,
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
    fn anexo_binario_vai_pelo_caminho_nas_quatro_clis_e_nunca_como_imagem() {
        let binary = |name: &str| Attachment { name: name.into(), path: format!("/dados/attachments/t/{name}"), mime: "application/octet-stream".into() };
        for agent in [AgentKind::ClaudeCode, AgentKind::Codex, AgentKind::Omp, AgentKind::Agy] {
            let s = spec(agent);
            // O `foto.png` chegou com nome de imagem, mas o conteúdo não confere.
            let turn = Turn { attachments: vec![binary("dados.xlsx"), binary("foto.png")], ..Turn::first(&s) };
            let inv = build_invocation(&s, "cli".into(), &turn);
            assert!(!inv.args.iter().any(|a| a.starts_with("--image")), "{agent:?}: {:?}", inv.args);
            let live = live::turn_message(agent, &s, &turn, "u1", Some("t1"), &[]);
            for sent in [&inv.stdin, &live] {
                assert!(sent.contains("- /dados/attachments/t/dados.xlsx") && sent.contains("- /dados/attachments/t/foto.png"), "{agent:?}: {sent}");
                assert!(sent.contains("Arquivos binários anexados") && !sent.contains("leia cada um"), "{agent:?}: {sent}");
            }
            // Com um texto junto, só ele vem com o pedido de leitura.
            let log = Attachment { name: "a.log".into(), path: "/dados/attachments/t/a.log".into(), mime: "text/plain; charset=utf-8".into() };
            let mixed = Turn { attachments: vec![binary("dados.xlsx"), log], ..turn };
            let sent = mixed.prompt_with_paths(true);
            let (read, rest) = sent.split_once("Arquivos binários anexados").unwrap();
            assert!(read.contains("(leia cada um):\n- /dados/attachments/t/a.log") && !read.contains("dados.xlsx"), "{sent}");
            assert!(rest.contains("dados.xlsx") && !rest.contains("a.log"), "{sent}");
            for image in ["localImage", "\"type\":\"image\"", "\"mime\""] {
                assert!(!live.contains(image), "{agent:?}: {live}");
            }
        }
    }

    #[test]
    fn a_fala_do_claude_no_meio_do_turno_vira_mensagem() {
        let mut state = ParseState::default();
        let mut parse = |v: Value| parse_line(AgentKind::ClaudeCode, &v.to_string(), &mut state);
        let block = |display: Option<&str>, text: &str, parent: Option<&str>| {
            let mut v = json!({ "type": "assistant", "parent_tool_use_id": parent, "message": { "content": [{ "type": "thinking", "thinking": text, "signature": "x" }] } });
            if let Some(display) = display { v["thinking_display"] = json!(display); }
            v
        };
        let delta = |text: &str| json!({
            "type": "stream_event", "parent_tool_use_id": null, "thinking_display": "updates",
            "event": { "type": "content_block_delta", "index": 1, "delta": { "type": "thinking_delta", "thinking": text } }
        });
        // O raciocínio vem vazio, e a fala chega aos pedaços e depois inteira.
        assert!(parse(delta("")).is_empty() && parse(block(Some("updates"), "", None)).is_empty());
        assert_eq!(parse(delta("Achei a")), [EventKind::Partial { thinking: false, text: "Achei a".into() }]);
        assert_eq!(parse(delta(" causa.")), [EventKind::Partial { thinking: false, text: "Achei a causa.".into() }]);
        assert_eq!(parse(block(Some("updates"), "Achei a causa.", None)), [EventKind::Message { text: "Achei a causa.".into() }]);
        // Nos outros modos o texto é o raciocínio, e a fala de um subagente continua de fora.
        for display in [None, Some("summarized")] {
            assert_eq!(parse(block(display, "Hmm", None)), [EventKind::Thinking { text: "Hmm".into() }]);
        }
        assert!(parse(block(Some("updates"), "do subagente", Some("t1"))).is_empty());
    }

    #[test]
    fn a_fala_do_claude_com_o_resumo_do_raciocinio_ligado_vira_mensagem() {
        // O começo de assinaturas reais (2.1.358).
        const THINKING: &str = "CAQS6AYKEAgkGAI4AUIIdGhpbmtpbmcSDEzDdJ84OAbPifqYEBoMI6kktQth";
        const NARRATION: &str = "CAQS9goKEQgkGAI4AUIJbmFycmF0aW9uEgz4plySIOgRk8RGmzsaDP0I9nKh";
        let parse = |signature: &str, parent: Option<&str>| parse_line(AgentKind::ClaudeCode, &json!({
            "type": "assistant", "parent_tool_use_id": parent, "thinking_display": "summarized",
            "message": { "content": [{ "type": "thinking", "thinking": "Quase pronto.", "signature": signature }] }
        }).to_string(), &mut ParseState::default());
        assert_eq!(parse(NARRATION, None), [EventKind::Message { text: "Quase pronto.".into() }]);
        assert!(parse(NARRATION, Some("t1")).is_empty());
        // Sem a marca, ou com uma assinatura que não se lê, é raciocínio.
        for signature in [THINKING, "", "x", "não é base64, nem de longe"] {
            assert_eq!(parse(signature, None), [EventKind::Thinking { text: "Quase pronto.".into() }], "{signature}");
        }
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
        let compacted = EventKind::Compacted { trigger: Some(crate::model::CompactTrigger::Manual), before: Some(29_709), after: Some(4364), duration_ms: Some(7833) };
        assert_eq!(compact.iter().filter(|e| **e == compacted).count(), 1);
        // Retomada: o custo é o do turno, não o acumulado (0,00826).
        let EventKind::Result { cost_usd, .. } = result(&compact) else { unreachable!() };
        assert!((cost_usd.unwrap() - 0.001382545).abs() < 1e-9);
    }

    /// O uso de cada `message_delta` de um script com dois comandos (Claude Code 2.1.358): o do meio é de uma
    /// chamada feita de dentro do script.
    #[test]
    fn claude_ignora_o_uso_zerado_das_chamadas_de_um_script() {
        let jsonl = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_delta","usage":{"input_tokens":2,"cache_creation_input_tokens":26861,"cache_read_input_tokens":0,"output_tokens":243}}}
{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_delta","usage":{"input_tokens":0,"cache_creation_input_tokens":null,"cache_read_input_tokens":null,"output_tokens":0}}}
{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_delta","usage":{"input_tokens":2,"cache_creation_input_tokens":527,"cache_read_input_tokens":26861,"output_tokens":4}}}"#;
        let used: Vec<_> = events(AgentKind::ClaudeCode, jsonl).into_iter()
            .filter_map(|e| match e { EventKind::Context { used, .. } => used, _ => None }).collect();
        assert_eq!(used, [27_106, 27_394]);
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
    fn a_edicao_do_omp_leva_o_diff_que_a_cli_mandou() {
        let events = events(AgentKind::Omp, include_str!("fixtures/omp1.jsonl"));
        let patches: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                EventKind::ToolResult { patch: Some(patch), .. } => Some((patch.added, patch.removed, patch.diff.as_str())),
                _ => None,
            })
            .collect();
        // O número de cada linha (`-1|`) sai: o app mostra o diff como o das outras CLIs.
        assert_eq!(patches, [(1, 1, "-linha um\n+linha 1\n linha dois")]);
    }

    #[test]
    fn saida_cortada_diz_o_tamanho_que_tinha() {
        let limit = tool_output_chars();
        assert_eq!(truncate("curta"), ("curta".into(), None));
        let (kept, full) = truncate(&"é".repeat(limit + 5));
        assert!(kept.starts_with('é') && full == Some(limit as u64 + 5));
    }

    #[test]
    fn so_o_arquivo_escrito_inteiro_e_cortado_na_gravacao() {
        let limit = tool_output_chars();
        let big = "é\n".repeat(limit);
        let cap = |name: &str, input: Value| {
            let mut kind = EventKind::ToolCall { id: None, name: name.into(), input, parent: None, script: None, full_content: None };
            cap_written(&mut kind);
            let once = serde_json::to_value(&kind).unwrap();
            cap_written(&mut kind);
            assert_eq!(serde_json::to_value(&kind).unwrap(), once, "cortar de novo não muda nada");
            let EventKind::ToolCall { input, full_content, .. } = kind else { unreachable!() };
            (input, full_content)
        };
        for (name, path, key) in [("Write", "file_path", "content"), ("write", "path", "content"), ("write_file", "Path", "Content")] {
            let (input, full) = cap(name, json!({ path: "/p/a.ts", key: big }));
            assert_eq!(input[path], "/p/a.ts");
            assert_eq!(input[key].as_str().unwrap(), big.chars().take(limit).collect::<String>(), "{name}");
            assert_eq!(full, Some(ContentSize { chars: 2 * limit as u64, lines: limit as u64 }), "{name}");
        }
        // No teto exato nada sai, e as outras chamadas ficam inteiras: a edição, a de um plugin ou MCP e a mensagem entre agents.
        let whole = [
            ("Write", json!({ "file_path": "/p/a.ts", "content": "x".repeat(limit) })),
            ("Edit", json!({ "file_path": "/p/a.ts", "old_string": big, "new_string": big })),
            ("MultiEdit", json!({ "file_path": "/p/a.ts", "edits": [{ "old_string": big, "new_string": "" }] })),
            ("mcp__agent_vision__excalidraw__write", json!({ "path": "a", "content": big })),
            ("agent_vision.excalidraw__write", json!({ "path": "a", "content": big })),
            ("write", json!({ "path": "agent://Revisor", "content": big })),
            ("write", json!({ "path": "xd://excalidraw__draw", "content": big })),
            ("write", json!({ "content": big })),
        ];
        for (name, input) in whole {
            assert_eq!(cap(name, input.clone()), (input, None), "{name}");
        }
        // O pedido de permissão é o que o usuário aprova.
        let mut asked: EventKind = serde_json::from_value(json!({
            "type": "permission_request", "request_id": "p", "tool": "Write", "input": { "file_path": "/p/a.ts", "content": big },
        })).unwrap();
        cap_written(&mut asked);
        assert!(matches!(asked, EventKind::PermissionRequest { input, .. } if input["content"] == big));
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
            // O item do Codex que só chega pronto traz a chamada junto.
            [EventKind::ToolResult { output, images, .. }] | [EventKind::ToolCall { .. }, EventKind::ToolResult { output, images, .. }] => (output.clone(), images.clone()),
            other => panic!("esperava um tool_result: {other:?}"),
        }
    }

    #[test]
    fn imagem_de_ferramenta_sai_do_texto_e_vem_a_parte_nas_tres_clis() {
        let png = |data: &str| ToolImage { name: String::new(), mime: "image/png".into(), data: Some(data.into()), source_path: None };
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

    /// Linhas reais (encurtadas) da CLI 2.1.358 em Code Mode: o script não vem, só as chamadas de dentro dele.
    #[test]
    fn claude_junta_as_chamadas_do_script_e_traz_o_diff_do_write() {
        let lines = [
            r#"{"type":"assistant","message":{"id":"msg_011","role":"assistant","content":[{"type":"tool_use","id":"toolu_cc_1","name":"Bash","input":{"command":"echo um"}}]},"parent_tool_use_id":null}"#,
            r#"{"type":"assistant","message":{"id":"msg_011","role":"assistant","content":[{"type":"tool_use","id":"toolu_cc_2","name":"Write","input":{"file_path":"/p/a.txt","content":"olá"}}]},"parent_tool_use_id":null}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_cc_2","content":"updated","is_error":false}]},"parent_tool_use_id":null,"tool_use_result":{"type":"update","filePath":"/p/a.txt","structuredPatch":[{"oldStart":1,"lines":["-oi","+olá","\\ No newline at end of file"]}]}}"#,
            r#"{"type":"assistant","message":{"id":"msg_012","role":"assistant","content":[{"type":"tool_use","id":"toolu_01","name":"Write","input":{"file_path":"/p/b.txt","content":"novo"}}]},"parent_tool_use_id":null}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_01","content":"created"}]},"parent_tool_use_id":null,"tool_use_result":{"type":"create","filePath":"/p/b.txt","structuredPatch":[]}}"#,
        ];
        let mut state = ParseState::default();
        let events: Vec<EventKind> = lines.iter()
            .flat_map(|line| parse_value(AgentKind::ClaudeCode, &serde_json::from_str(line).unwrap(), &mut state))
            .collect();
        let scripts: Vec<_> = events.iter().filter_map(|e| match e {
            EventKind::ToolCall { script, .. } => Some(script.as_deref()),
            _ => None,
        }).collect();
        assert_eq!(scripts, [Some("msg_011"), Some("msg_011"), None]);
        let patches: Vec<_> = events.iter().filter_map(|e| match e {
            EventKind::ToolResult { patch, .. } => Some(patch.as_ref().map(|p| (p.added, p.removed, p.diff.as_str()))),
            _ => None,
        }).collect();
        assert_eq!(patches, [Some((1, 1, "-oi\n+olá")), None]);
    }

    #[test]
    fn referencia_da_imagem_vai_ao_banco_sem_os_bytes() {
        let event = EventKind::ToolResult {
            id: None, output: String::new(), is_error: false, full_chars: None, parent: None,
            images: vec![ToolImage { name: "a-ferramenta.png".into(), mime: "image/png".into(), data: Some("segredo".into()), source_path: Some("/home/ana/segredo.png".into()) }],
            patch: None,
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
    fn sem_as_regras_gravadas_a_funcao_abre_o_primeiro_turno() {
        let s = spec(Autonomy::Full);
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

    fn rules(dir: &std::path::Path) -> Vec<(String, String)> {
        let entries = std::fs::read_dir(dir.join(".agents/rules")).into_iter().flatten().flatten();
        let mut all: Vec<_> = entries.map(|e| (e.file_name().into_string().unwrap(), std::fs::read_to_string(e.path()).unwrap())).collect();
        all.sort();
        all
    }

    #[test]
    fn instrucoes_vao_como_regras_e_a_mensagem_leva_so_o_que_o_usuario_escreveu() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().display().to_string();
        let s = spec(Autonomy::Full);
        for resume in [None, Some("conv-9".to_owned())] {
            let mut turn = Turn { resume, orchestration: Some(orchestration()), ..Turn::first(&s) };
            assert!(crate::adapters::agy::write_rules(dir.path(), &s, &turn).unwrap());
            turn.rules_dir = Some(path.clone());
            let inv = build_invocation(&s, "agy".into(), &turn);
            let line: Value = serde_json::from_str(inv.stdin.trim_end()).unwrap();
            assert_eq!(line["message"]["content"], "--faça algo");
            let line: Value = serde_json::from_str(&crate::adapters::agy::live_turn_message(&s, &turn, "u1")).unwrap();
            assert_eq!(line["text"], "--faça algo");
            let live = crate::adapters::agy::live_invocation(&s, "/bin/agy".into(), &turn, "/usr/bin/av".as_ref());
            for inv in [inv, live] {
                assert_eq!(inv.args.windows(2).filter(|w| w == &["--add-dir", &path]).count(), 1, "{:?}", inv.args);
                assert!(!inv.args.iter().any(|a| a.contains("revisor")), "{:?}", inv.args);
            }
        }
        let all = rules(dir.path());
        let [(name, body)] = all.as_slice() else { panic!("{all:?}") };
        assert!(name == "agent-vision-01.md" && body.starts_with("---\ntrigger: always_on\n---\n") && body.contains("revisor"), "{body}");
        assert_eq!(crate::adapters::agy::rules_args(dir.path()), ["--add-dir", path.as_str()]);
    }

    #[test]
    fn regras_grandes_viram_varios_arquivos_e_o_que_sobra_some() {
        let dir = tempfile::tempdir().unwrap();
        let write = |text: Option<String>| {
            let s = TaskSpec { role: None, instructions: text, ..spec(Autonomy::ReadOnly) };
            crate::adapters::agy::write_rules(dir.path(), &s, &Turn::first(&s)).unwrap()
        };
        // Uma linha maior que o arquivo, com acentos, no meio de parágrafos comuns.
        let text = format!("{}\n\n{}\n\nfim", "parágrafo curto.\n\n".repeat(1_500).trim_end(), "é".repeat(15_000));
        assert!(write(Some(text.clone())));
        let all = rules(dir.path());
        assert!(all.len() >= 3 && all.iter().all(|(_, body)| body.len() < 24_000), "{:?}", all.iter().map(|(n, b)| (n, b.len())).collect::<Vec<_>>());
        let joined: String = all.iter().map(|(_, body)| body.trim_start_matches("---\ntrigger: always_on\n---\n")).collect();
        let letters = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        assert!(letters(&joined).ends_with(&letters(&text)), "nada se perde nem troca de ordem");
        // O arquivo do usuário fica; os do turno anterior, não.
        std::fs::write(dir.path().join(".agents/rules/minha.md"), "x").unwrap();
        assert!(write(Some("curto".into())));
        assert_eq!(rules(dir.path()).into_iter().map(|(n, _)| n).collect::<Vec<_>>(), ["agent-vision-01.md", "minha.md"]);
        assert!(!write(None));
        assert_eq!(rules(dir.path()).len(), 1);
        assert!(crate::adapters::agy::rules_args(dir.path()).is_empty());
    }

    #[test]
    fn autonomia_vira_modo_e_regras_de_permissao() {
        // Só leitura: o `--mode plan` não bloqueia escrita, então vai por `deny`.
        let ro = spec(Autonomy::ReadOnly);
        let args = build_invocation(&ro, "agy".into(), &Turn::first(&ro)).args;
        assert!(!args.iter().any(|a| a == "plan" || a == "--dangerously-skip-permissions"), "{args:?}");
        assert_eq!(settings(&args).unwrap(), json!({ "permissions": { "deny": ["write_file(*)", "command(*)"] } }));
        // Tudo liberado, e sem a sandbox que o usuário possa ter ligado.
        let full = spec(Autonomy::Full);
        let args = build_invocation(&full, "agy".into(), &Turn::first(&full)).args;
        assert!(args.contains(&"--dangerously-skip-permissions".to_string()));
        assert_eq!(settings(&args).unwrap(), json!({ "permissions": {}, "enableTerminalSandbox": false }));
    }

    #[test]
    fn modelo_e_esforco_so_o_que_a_cli_aceita() {
        let s = TaskSpec { model: Some("gemini-4-neon-high".into()), effort: Some("xhigh".into()), ..spec(Autonomy::Full) };
        let args = build_invocation(&s, "agy".into(), &Turn::first(&s)).args;
        // A CLI recusa `--model gemini-4-neon-high --effort xhigh` ("conflicts with --effort"): vai a família.
        assert!(args.windows(2).any(|w| w == ["--model", "gemini-4-neon"]));
        assert!(args.windows(2).any(|w| w == ["--effort", "xhigh"]));
        let s = TaskSpec { model: Some("gemini-4-neon-high".into()), ..spec(Autonomy::Full) };
        assert!(build_invocation(&s, "agy".into(), &Turn::first(&s)).args.windows(2).any(|w| w == ["--model", "gemini-4-neon-high"]));
        let s = TaskSpec { effort: Some("turbo".into()), ..spec(Autonomy::Full) };
        assert!(!build_invocation(&s, "agy".into(), &Turn::first(&s)).args.contains(&"--effort".to_string()));
    }

    #[test]
    fn mcp_pela_pasta_extra_com_o_token_so_no_ambiente() {
        for autonomy in [Autonomy::ReadOnly, Autonomy::Full] {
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
        let s = spec(Autonomy::Full);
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
    fn sessao_viva_abre_a_ponte_sem_segredo_no_argv_e_reaproveita_com_anexo_novo() {
        let bridge = std::path::Path::new("/usr/bin/av");
        let ro = spec(Autonomy::ReadOnly);
        let turn = Turn { orchestration: Some(orchestration()), resume: Some("conv-9".into()), ..Turn::first(&ro) };
        let inv = crate::adapters::agy::live_invocation(&ro, "/bin/agy".into(), &turn, bridge);
        assert_eq!((inv.program.as_path(), &inv.args[..3]), (bridge, &["agy-hub".to_owned(), "--agy".into(), "/bin/agy".into()][..]));
        assert!(inv.args.contains(&"--read-only".to_owned()) && inv.args.contains(&"--ask".to_owned()), "{:?}", inv.args);
        assert!(inv.args.windows(2).any(|w| w == ["--add-dir", "/dados/agy-mcp"]));
        assert!(!inv.args.iter().any(|a| a.contains("token-da-tarefa")) && inv.env.iter().any(|(k, _)| k == MCP_TOKEN_ENV));
        // Quem não tem a quem perguntar não abre pergunta.
        let subtask = Turn { subtask: true, ..turn.clone() };
        assert!(!crate::adapters::agy::live_invocation(&ro, "/bin/agy".into(), &subtask, bridge).args.contains(&"--ask".to_owned()));
        // O anexo vai na mensagem, com a pasta dele: o processo aberto serve, também no meio do turno.
        let image = Attachment { name: "a.png".into(), path: "/dados/attachments/t/a.png".into(), mime: "image/png".into() };
        let attached = Turn { attachments: vec![image], ..turn };
        let next = crate::adapters::agy::live_invocation(&ro, "/bin/agy".into(), &attached, bridge);
        assert_eq!(crate::adapters::agy::live_reconcile(&inv, &next), claude::session::Reconcile::Keep(Vec::new()));
        let line: Value = serde_json::from_str(&crate::adapters::agy::live_steer(&attached, "u1")).unwrap();
        assert_eq!((&line["type"], &line["id"], &line["dirs"][0]), (&json!("steer"), &json!("steer-u1"), &json!("/dados/attachments/t")));
        assert_eq!(line["images"][0], json!({ "path": "/dados/attachments/t/a.png", "mime": "image/png" }));
    }

    #[test]
    fn anexos_vao_pelo_caminho_com_a_pasta_no_workspace() {
        let s = spec(Autonomy::Full);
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
        assert_eq!(events[0], EventKind::SessionStarted { session_id: "id-agy-1".into(), model: None, commands: Vec::new(), command_details: Vec::new() });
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
    fn imagem_lida_vai_pelo_caminho() {
        // Montadas (não capturadas) a partir da conversa de um usuário na 1.6.1: a leitura de um PNG volta sem saída.
        let line = |tool: &str, path: &str, state: &str, output: Value| json!({ "event": "step_update", "step_update": {
            "step_index": 3, "state": state, "step_type": "tool", "tool_name": tool,
            "tool_info": { "name": tool, "parameters": { "ImageOptions": { "MediaResolution": "high" }, "Path": path }, "output": output },
        } }).to_string();
        let images = |line: String| events(&line).0.into_iter().find_map(|e| match e {
            EventKind::ToolResult { images, .. } => Some(images.into_iter().map(|i| (i.data, i.source_path)).collect::<Vec<_>>()),
            _ => None,
        }).unwrap();
        let path = "C:/Users/ana/.gemini/antigravity-cli/brain/c90/scratch/debug_f3.png";
        assert_eq!(images(line("read_file", path, "DONE", Value::Null)), [(None, Some(path.to_owned()))]);
        assert_eq!(images(line("read_file", "/p/a.GIF", "DONE", json!(""))), [(None, Some("/p/a.GIF".to_owned()))]);
        assert!(images(line("read_file", "/p/a.rs", "DONE", json!("1 lines"))).is_empty());
        assert!(images(line("edit_file", "/p/a.png", "DONE", Value::Null)).is_empty(), "só a leitura");
        assert!(images(line("read_file", path, "ERROR", Value::Null)).is_empty(), "a leitura falhou");
    }

    #[test]
    fn comando_negado_por_regra_segue_e_conclui() {
        // `fixtures/agy_edit_denied.jsonl` foi montada (não capturada) no formato real da 1.5.30: a tarefa
        // tenta `cargo test`, a regra `deny` nega, e o agent continua e termina.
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
        // A linha real do 1.6.4 com a conexão cortada: o motivo, e não o JSON, e a marca de que vale repetir.
        let cut = r#"AGY_ERROR: {"short_error":"request failed: unexpected EOF","status":"UNKNOWN","error_code":2,"code_kind":"grpc","retryable":true,"error_id":"8ad5-9"}"#;
        assert_eq!(agy.parse_stderr(cut.into()), EventKind::Error { message: "request failed: unexpected EOF (tentar de novo pode resolver)".into() });
        let classify = |message: &str, status, code, retryable| crate::model::FailureKind::classify(&agy_failure(message, status, code, retryable));
        use crate::model::FailureKind::*;
        assert_eq!(classify("falhou", Some("UNAVAILABLE"), Some(503), Some(true)), Some(Network));
        assert_eq!(classify("falhou", None, Some(14), None), Some(Network), "o hub só manda o código");
        assert_eq!(classify("request failed: unexpected EOF", None, Some(2), None), Some(Network), "a conexão cortada, pelo hub");
        assert_eq!(classify("falhou", None, Some(8), None), Some(RateLimit));
        assert_eq!(classify("falhou", Some("UNAUTHENTICATED"), Some(16), Some(false)), Some(Auth));
        assert_eq!(classify("network issue: x509", None, Some(2), Some(false)), None, "repetir não resolve");
        assert_eq!(agy_failure("falhou", None, Some(2), None), "falhou");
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

/// O mesmo turno nas quatro sessões vivas (issue 148): o provedor falha uma vez, um comando demora, o agent marca o plano,
/// e a resposta fecha o turno depois de duas chamadas ao modelo. Uma CLI nova entra em [`parity::script`], e o que ela
/// não informa fica escrito em [`parity::missing`] e na matriz de `features.rs`.
mod parity {
    use super::*;

    /// A aprovação do plano (ADR 0076) troca a autonomia entre dois turnos. O processo vivo tem de reabrir em todas: é na
    /// abertura que a CLI lê a lista de ferramentas, e sem isso a conversa coordenaria sem as de delegação.
    #[test]
    fn passar_de_so_leitura_a_full_reabre_a_sessao_viva_em_cada_cli() {
        use crate::adapters::{Tuning, live};
        use super::claude::session::Reconcile;
        let orchestration = Some(crate::adapters::Orchestration {
            url: "http://127.0.0.1:7317/mcp/t".into(), token: "t".into(), omp_extension: None, agy_dir: None, delegate: false,
        });
        for agent in AgentKind::ALL {
            let inv = |autonomy: &str| {
                let spec: TaskSpec = serde_json::from_value(serde_json::json!({ "agent": agent, "prompt": "oi", "cwd": "/p", "autonomy": autonomy })).unwrap();
                let turn = Turn { resume: Some("s1".into()), orchestration: orchestration.clone(), ..Turn::first(&spec) };
                live::invocation(&spec, "cli".into(), &turn, &Tuning::default(), None, std::path::Path::new("/anexos"))
            };
            assert_eq!(live::reconcile(agent, &inv("read_only"), &inv("full")), Reconcile::Reopen, "{agent:?}");
            assert_eq!(live::reconcile(agent, &inv("read_only"), &inv("read_only")), Reconcile::Keep(Vec::new()), "{agent:?}");
        }
    }

    #[test]
    fn limite_de_compactacao_em_cada_cli() {
        use crate::adapters::{Tuning, live};
        let task = |agent: AgentKind| -> TaskSpec { serde_json::from_value(serde_json::json!({ "agent": agent, "prompt": "oi", "cwd": "/p" })).unwrap() };
        let tuning = Tuning { compact_at: Some(300_000), omp_overlay: Some("/dados/c.yml".into()), ..Default::default() };
        for agent in AgentKind::ALL {
            let s = task(agent);
            for resume in [None, Some("s1".to_owned())] {
                let turn = Turn { resume, ..Turn::first(&s) };
                let per_turn = |t: &Tuning| t.apply(agent, build_invocation(&s, "cli".into(), &turn), false);
                let live = |t: &Tuning| live::invocation(&s, "cli".into(), &turn, t, None, std::path::Path::new("/anexos"));
                let seen = [per_turn(&tuning), live(&tuning)].map(|inv| format!("{} | {:?}", inv.args.join(" "), inv.env));
                let expected = match agent {
                    AgentKind::ClaudeCode => ["(\"CLAUDE_CODE_AUTO_COMPACT_WINDOW\", \"300000\")"; 2],
                    AgentKind::Codex => ["-c model_auto_compact_token_limit=300000"; 2],
                    AgentKind::Omp => ["--config=/dados/c.yml"; 2],
                    AgentKind::Agy => ["(\"AGY_CLI_AUTO_COMPACT_OVERRIDE\", \"300000\")", "--compact-at 300000"],
                };
                for (seen, expected) in seen.iter().zip(expected) {
                    assert!(seen.contains(expected), "{agent:?}: {seen}");
                }
                // Herdar não muda nada, e o processo vivo com outro limite reabre.
                let plain = Tuning::default();
                assert_eq!(per_turn(&plain).args, build_invocation(&s, "cli".into(), &turn).args);
                assert_eq!(live::reconcile(agent, &live(&plain), &live(&tuning)), super::claude::session::Reconcile::Reopen, "{agent:?}");
                assert_eq!(live::reconcile(agent, &live(&tuning), &live(&tuning)), super::claude::session::Reconcile::Keep(Vec::new()), "{agent:?}");
            }
        }
        // O resumo do raciocínio, nos dois modos: no Codex, junto do limite e antes do prompt; no Claude Code, por opção própria.
        for agent in AgentKind::ALL {
            let s = task(agent);
            let turn = Turn { resume: Some("s1".into()), ..Turn::first(&s) };
            let both = Tuning { compact_at: Some(300_000), reasoning_summary: true, ..Default::default() };
            let per_turn = both.apply(agent, build_invocation(&s, "cli".into(), &turn), false);
            let live = live::invocation(&s, "cli".into(), &turn, &both, None, std::path::Path::new("/anexos"));
            for (inv, before) in [(per_turn, "exec resume "), (live, "app-server ")] {
                let args = inv.args.join(" ");
                let sent = format!("{before}-c model_auto_compact_token_limit=300000 -c model_reasoning_summary=\"auto\"");
                assert_eq!(args.starts_with(&sent), agent == AgentKind::Codex, "{agent:?}: {args}");
                assert_eq!(args.contains("--thinking-display summarized"), agent == AgentKind::ClaudeCode, "{agent:?}: {args}");
            }
        }
        // O hub ignora a variável da CLI: o valor herdado vai pela ponte.
        let inherited = crate::compaction::inherited(AgentKind::Agy, None, |_| Some("400K".into()));
        let s = task(AgentKind::Agy);
        let inv = live::invocation(&s, "agy".into(), &Turn::first(&s), &Tuning { inherited_compaction: inherited, ..Default::default() }, None, std::path::Path::new("/anexos"));
        assert!(inv.args.windows(2).any(|w| w == ["--compact-at", "400000"]), "{:?}", inv.args);
    }

    #[test]
    fn compactacao_do_antigravity_vira_evento() {
        let lines = [
            r#"{"event":"step_update","step_update":{"step_index":6,"step_type":"checkpoint","state":"ACTIVE"}}"#,
            r#"{"event":"step_update","step_update":{"conversation_id":"c","step_index":6,"state":"DONE","step_type":"checkpoint","duration_seconds":23.7,"usage":{"input_tokens":28920,"output_tokens":485,"total_tokens":29405}}}"#,
        ];
        let (events, _) = read(AgentKind::Agy, &lines);
        assert_eq!(events, [EventKind::Compacted { trigger: Some(crate::model::CompactTrigger::Auto), before: None, after: None, duration_ms: None }]);
    }

    #[test]
    fn compactacao_do_oh_my_pi_so_conta_quando_acontece() {
        let (events, _) = read(AgentKind::Omp, &[
            r#"{"type":"auto_compaction_start","reason":"threshold","action":"context-full"}"#,
            r#"{"type":"auto_compaction_end","action":"context-full","aborted":true,"willRetry":false}"#,
            r#"{"type":"auto_compaction_end","action":"context-full","result":{"summary":"s","tokensBefore":900},"aborted":false,"willRetry":false}"#,
        ]);
        assert_eq!(events, [EventKind::Compacted { trigger: Some(crate::model::CompactTrigger::Auto), before: Some(900), after: None, duration_ms: None }]);
    }

    fn known() -> Vec<live::SlashCommand> {
        let skill = live::SlashCommand { path: Some("/s/SKILL.md".into()), skill: true, ..live::SlashCommand::named("pdf:pdf") };
        ["compact", "review", "context", "skill:x", "init"].map(live::SlashCommand::named).into_iter().chain([skill]).collect()
    }

    fn sent(agent: AgentKind, autonomy: Autonomy, prompt: &str) -> Value {
        let spec: TaskSpec = serde_json::from_value(json!({ "agent": agent, "prompt": prompt, "cwd": "/p", "autonomy": autonomy })).unwrap();
        serde_json::from_str(&live::turn_message(agent, &spec, &Turn::first(&spec), "u1", Some("t1"), &known())).unwrap()
    }

    #[test]
    fn comando_de_barra_do_codex_vira_o_pedido_dele() {
        let sent = |prompt: &str| sent(AgentKind::Codex, Autonomy::Full, prompt);
        assert_eq!(sent("/compact")["method"], "thread/compact/start");
        assert_eq!(sent("/review")["params"]["target"], json!({ "type": "uncommittedChanges" }));
        assert_eq!(sent("/review veja os locks")["params"]["target"], json!({ "type": "custom", "instructions": "veja os locks" }));
        let skill = sent("/pdf:pdf leia a.pdf");
        assert_eq!(skill["method"], "turn/start");
        assert_eq!(skill["params"]["input"], json!([{ "type": "text", "text": "$pdf:pdf leia a.pdf" }, { "type": "skill", "name": "pdf:pdf", "path": "/s/SKILL.md" }]));
        for text in ["/home/x existe?", "/nada disso", "compact"] {
            assert_eq!(sent(text)["params"]["input"][0]["text"], text);
        }
        let mut state = ParseState::default();
        let mut codex = codex::CodexLiveState::default();
        let line = r#"{"id":"av-commands","result":{"data":[{"skills":[{"name":"a","path":"/a","enabled":true},{"name":"b","path":"/b","enabled":false}]}]}}"#;
        live::read_line(AgentKind::Codex, line, &mut state, &mut codex);
        assert_eq!(state.commands.unwrap().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["compact", "review", "a"]);
    }

    #[test]
    fn so_um_comando_da_lista_sai_com_a_barra_no_oh_my_pi() {
        let sent = |autonomy, prompt: &str| sent(AgentKind::Omp, autonomy, prompt);
        assert_eq!(sent(Autonomy::Full, "/skill:x agora")["message"], "/skill:x agora");
        assert_eq!(sent(Autonomy::Full, "/compact")["id"], "compact-u1");
        // Fora da lista (`/move` mudaria a pasta por trás do daemon) e, em só leitura, o que vem de um arquivo do projeto.
        assert_eq!(sent(Autonomy::Full, "/move /tmp")["message"], "Instrução:\n/move /tmp");
        assert_eq!(sent(Autonomy::ReadOnly, "/init")["message"], "Instrução:\n/init");
        assert_eq!(sent(Autonomy::ReadOnly, "/skill:x")["message"], "/skill:x");
        let mut state = ParseState::default();
        let line = r#"{"type":"available_commands_update","commands":[{"name":"move","source":"builtin"},{"name":"compact","source":"builtin"},{"name":"skill:x","source":"skill"},{"name":"review","source":"custom"},{"name":"init","source":"file"}]}"#;
        omp::read_live_line(line, &mut state);
        let read: Vec<(String, bool)> = state.commands.unwrap().into_iter().map(|c| (c.name, c.skill)).collect();
        assert_eq!(read, [("compact".into(), false), ("skill:x".into(), true), ("init".into(), false)]);
    }

    #[test]
    fn descricoes_do_claude_saem_do_initialize_sem_a_conta() {
        let mut state = ParseState::default();
        let long = "palavra ".repeat(60);
        let line = json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "r", "response": {
            "commands": [{ "name": "compact", "description": "Libera\n contexto", "builtin": true }, { "name": "pdf", "description": long }],
            "account": { "email": "x@y" },
        } } });
        claude::session::read_line(&line.to_string(), &mut state);
        let details: Vec<_> = state.commands.unwrap().iter().map(live::SlashCommand::detail).collect();
        assert_eq!((details[0].skill, details[0].description.as_deref()), (false, Some("Libera contexto")));
        assert!(details[1].skill);
        assert_eq!(details[1].description.as_ref().unwrap().chars().count(), 201);
    }

    #[test]
    fn comando_local_do_oh_my_pi_fecha_o_turno_uma_vez() {
        let results = |events: &[EventKind]| events.iter().filter_map(|e| match e {
            EventKind::Result { text, is_error, .. } => Some((text.clone(), *is_error)),
            _ => None,
        }).collect::<Vec<_>>();
        let context = [
            r#"{"type":"command_output","text":"1% usado"}"#,
            r#"{"id":"u1","type":"response","command":"prompt","success":true,"data":{"agentInvoked":false}}"#,
        ];
        let (events, ends) = read(AgentKind::Omp, &context);
        assert_eq!((results(&events), ends), (vec![(Some("```\n1% usado\n```".into()), false)], 1));
        let compact = |end: &str| {
            let lines = [r#"{"id":"compact-u1","type":"response","command":"prompt","success":true,"data":{"agentInvoked":false}}"#, r#"{"type":"manual_compaction_start"}"#, end,
                r#"{"type":"command_output","text":"repetido"}"#, context[0], context[1]];
            let (events, ends) = read(AgentKind::Omp, &lines);
            assert_eq!(ends, 2);
            // A saída que repete o fim da compactação não entra no comando seguinte.
            assert_eq!(results(&events)[1].0.as_deref(), Some("```\n1% usado\n```"));
            (events.iter().any(|e| matches!(e, EventKind::Compacted { before: Some(900), .. })), results(&events)[0].clone())
        };
        assert_eq!(compact(r#"{"type":"manual_compaction_end","aborted":false,"result":{"summary":"s","tokensBefore":900}}"#), (true, (None, false)));
        assert_eq!(compact(r#"{"type":"manual_compaction_end","aborted":false,"skipped":true,"errorMessage":"pequena"}"#), (false, (Some("pequena".into()), false)));
        assert_eq!(compact(r#"{"type":"manual_compaction_end","aborted":false,"errorMessage":"sem rede"}"#), (false, (Some("sem rede".into()), true)));
    }

    /// As linhas do turno, no formato da sessão viva de cada CLI.
    fn script(agent: AgentKind) -> Vec<&'static str> {
        match agent {
            AgentKind::ClaudeCode => vec![
                r#"{"type":"system","subtype":"init","session_id":"s1","model":"m"}"#,
                r#"{"type":"system","subtype":"api_retry","attempt":1,"max_retries":3,"retry_delay_ms":500,"error_status":529,"error":"overloaded"}"#,
                r#"{"type":"assistant","message":{"id":"m1","model":"m","content":[{"type":"tool_use","id":"c1","name":"Bash","input":{"command":"ls"}}],"usage":{"input_tokens":100,"output_tokens":1}}}"#,
                r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"c1","content":"a.txt"}]}}"#,
                r#"{"type":"assistant","message":{"id":"m2","model":"m","content":[{"type":"text","text":"pronto"}],"usage":{"input_tokens":200,"output_tokens":1}}}"#,
                r#"{"type":"result","subtype":"success","is_error":false,"result":"pronto","session_id":"s1","usage":{"input_tokens":300,"output_tokens":2}}"#,
            ],
            AgentKind::Codex => vec![
                r#"{"method":"thread/started","params":{"thread":{"id":"s1"}}}"#,
                r#"{"method":"turn/started","params":{"threadId":"s1","turn":{"id":"t1"}}}"#,
                r#"{"method":"error","params":{"threadId":"s1","turnId":"t1","willRetry":true,"error":{"message":"Reconnecting... 1/3","additionalDetails":"overloaded"}}}"#,
                r#"{"method":"item/started","params":{"threadId":"s1","turnId":"t1","item":{"type":"commandExecution","id":"c1","command":"ls","status":"inProgress"}}}"#,
                r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"s1","turnId":"t1","tokenUsage":{"total":{"inputTokens":100,"outputTokens":1},"last":{"inputTokens":100,"outputTokens":1}}}}"#,
                r#"{"method":"item/completed","params":{"threadId":"s1","turnId":"t1","item":{"type":"commandExecution","id":"c1","command":"ls","aggregatedOutput":"a.txt","exitCode":0,"status":"completed"}}}"#,
                r#"{"method":"turn/plan/updated","params":{"threadId":"s1","turnId":"t1","plan":[{"step":"ler","status":"completed"},{"step":"mudar","status":"inProgress"}]}}"#,
                r#"{"method":"item/completed","params":{"threadId":"s1","turnId":"t1","item":{"type":"agentMessage","id":"m1","text":"pronto"}}}"#,
                r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"s1","turnId":"t1","tokenUsage":{"total":{"inputTokens":300,"outputTokens":2},"last":{"inputTokens":200,"outputTokens":1}}}}"#,
                r#"{"method":"turn/completed","params":{"threadId":"s1","turn":{"id":"t1","status":"completed"}}}"#,
            ],
            AgentKind::Omp => vec![
                r#"{"type":"session","id":"s1"}"#,
                r#"{"type":"auto_retry_start","attempt":1,"maxAttempts":3,"delayMs":500,"errorMessage":"overloaded"}"#,
                r#"{"type":"message_end","message":{"role":"assistant","model":"m","content":[{"type":"toolCall","id":"c1","name":"bash","arguments":{"command":"ls"}}],"usage":{"input":100,"output":1,"totalTokens":101}}}"#,
                r#"{"type":"tool_execution_start","toolCallId":"c1","toolName":"bash","args":{"command":"ls"}}"#,
                r#"{"type":"tool_execution_end","toolCallId":"c1","toolName":"bash","result":{"content":[{"type":"text","text":"a.txt"}]},"isError":false}"#,
                r#"{"type":"tool_execution_end","toolCallId":"c2","toolName":"todo","result":{"content":[],"details":{"phases":[{"name":"I","tasks":[{"content":"ler","status":"completed"},{"content":"mudar","status":"in_progress"},{"content":"desistiu","status":"abandoned"}]}]}},"isError":false}"#,
                r#"{"type":"message_end","message":{"role":"assistant","model":"m","content":[{"type":"text","text":"pronto"}],"usage":{"input":200,"output":1,"totalTokens":201}}}"#,
                r#"{"type":"agent_end","messages":[{"role":"assistant","stopReason":"stop"}],"isTerminal":true}"#,
            ],
            AgentKind::Agy => vec![
                r#"{"event":"init","conversation_id":"s1","init":{"cwd":"/p"}}"#,
                r#"{"event":"step_update","step_update":{"conversation_id":"s1","step_index":1,"state":"ACTIVE","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"ls"}}}}"#,
                r#"{"event":"step_update","step_update":{"conversation_id":"s1","step_index":1,"state":"DONE","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"ls"},"output":"a.txt"}}}"#,
                r#"{"event":"step_update","step_update":{"conversation_id":"s1","step_index":2,"state":"ACTIVE","step_type":"tool","tool_name":"update_steps","tool_info":{"name":"update_steps","parameters":{"steps":[{"title":"ler","status":"done"},{"title":"mudar","status":"in_progress"}]}}}}"#,
                r#"{"event":"step_update","step_update":{"conversation_id":"s1","step_index":3,"state":"DONE","step_type":"agent_response","text_delta":"pronto","usage":{"input_tokens":200,"output_tokens":1,"total_tokens":201}}}"#,
                r#"{"event":"result","result":{"conversation_id":"s1","status":"SUCCESS","response":"pronto","usage_by_model":{"m":{"input_tokens":100,"output_tokens":1},"n":{"input_tokens":200,"output_tokens":1}}}}"#,
            ],
        }
    }

    /// O que a CLI não conta neste turno, e por quê.
    fn missing(agent: AgentKind) -> &'static [&'static str] {
        match agent {
            // O plano são chamadas (`TaskCreate`/`TaskUpdate`), que o app junta (`lib/plan.ts`).
            AgentKind::ClaudeCode => &["plan ler=Completed mudar=InProgress"],
            AgentKind::Codex | AgentKind::Omp => &[],
            // O hub diz a tentativa, mas não o máximo (`hub_do_antigravity_vira_os_quadros_da_sessao_viva`).
            AgentKind::Agy => &["retry 1/3"],
        }
    }

    fn read(agent: AgentKind, lines: &[&str]) -> (Vec<EventKind>, usize) {
        let (mut state, mut codex) = (ParseState::default(), codex::CodexLiveState::default());
        let (mut events, mut ends) = (Vec::new(), 0);
        for line in lines {
            let line = live::read_line(agent, line, &mut state, &mut codex);
            ends += usize::from(matches!(line.frame, Some(claude::session::Frame::TurnEnded(_))));
            events.extend(line.events);
        }
        (events, ends)
    }

    /// O evento sem o que é de cada CLI (nome da ferramenta, ids). `None`: não faz parte da comparação.
    fn common(event: &EventKind) -> Option<String> {
        Some(match event {
            EventKind::SessionStarted { session_id, .. } => format!("session {session_id}"),
            EventKind::Retry { attempt, max, .. } => format!("retry {}/{}", attempt.unwrap_or(0), max.unwrap_or(0)),
            EventKind::ToolCall { input, .. } if input.to_string().contains("ls") && !input.to_string().contains("ler") => "call".into(),
            EventKind::ToolResult { output, is_error, .. } if !output.is_empty() => format!("output {output} {is_error}"),
            EventKind::Plan { items } => items.iter().fold("plan".into(), |all, i| format!("{all} {}={:?}", i.text, i.status)),
            EventKind::Message { text } => format!("message {text}"),
            EventKind::Result { is_error, tokens, .. } => format!("result {is_error} {}", tokens.as_ref().map_or(0, |t| t.input)),
            _ => return None,
        })
    }

    #[test]
    fn o_mesmo_turno_vira_os_mesmos_eventos_nas_quatro_clis() {
        let wanted = [
            "session s1",
            "retry 1/3",
            "call",
            "output a.txt false",
            "plan ler=Completed mudar=InProgress",
            "message pronto",
            // As duas chamadas ao modelo.
            "result false 300",
        ];
        for agent in AgentKind::ALL {
            let (events, ends) = read(agent, &script(agent));
            let got: Vec<String> = events.iter().filter_map(common).collect();
            let expected: Vec<&str> = wanted.into_iter().filter(|w| !missing(agent).contains(w)).collect();
            assert_eq!(got, expected, "{agent:?}: {events:#?}");
            assert_eq!(ends, 1, "{agent:?}");
        }
    }

    #[test]
    fn hub_do_antigravity_vira_os_quadros_da_sessao_viva() {
        use claude::session::{Frame, Line};
        let (mut state, mut codex) = (ParseState::default(), codex::CodexLiveState::default());
        let mut read = |line: Value| -> Line { live::read_line(AgentKind::Agy, &line.to_string(), &mut state, &mut codex) };
        let hub = |v: Value| json!({ "event": "hub", "hub": v });
        assert!(matches!(read(hub(json!({ "type": "ready", "error": "sem login" }))).frame, Some(Frame::Response { request_id, outcome: Err(e) }) if request_id == "ready" && e.message == "sem login"));
        assert!(matches!(read(hub(json!({ "type": "ready" }))).frame, Some(Frame::Response { outcome: Ok(_), .. })));
        let retry = EventKind::Retry { attempt: Some(2), max: None, delay_ms: None, reason: Some("x".into()) };
        assert_eq!(read(hub(json!({ "type": "retry", "attempt": 2, "reason": "x" }))).events, [retry]);
        assert_eq!(read(hub(json!({ "type": "window", "tokens": 9 }))).events, [EventKind::Context { used: None, window: Some(9) }]);
        assert!(matches!(read(hub(json!({ "type": "question", "request_id": "q", "input": {} }))).frame, Some(Frame::Permission(p)) if p.tool == crate::model::QUESTION_TOOL));
        // Ferramentas em paralelo, e a de um subagent dentro da que o abriu: uma chamada para cada, sem cortar o texto parcial.
        let step = |index: u64, state: &str, first: bool, call: &str, parent: Option<&str>| json!({ "event": "step_update", "step_update": {
            "step_index": index, "step_type": "tool", "state": state, "first": first, "call_id": call, "parent": parent,
            "tool_name": "run_command", "tool_info": { "name": "run_command", "parameters": {}, "output": "" },
        } });
        let text = |piece: &str| json!({ "event": "step_update", "step_update": { "step_index": 5, "step_type": "agent_response", "state": "ACTIVE", "text_delta": piece } });
        read(text("ab"));
        let lines = [step(2, "ACTIVE", true, "step-2", None), step(3, "ACTIVE", true, "b-step-3", Some("step-2")), step(2, "DONE", false, "step-2", None)];
        let calls: Vec<EventKind> = lines.into_iter().flat_map(|l| read(l).events).filter(|e| matches!(e, EventKind::ToolCall { .. })).collect();
        assert_eq!(calls.len(), 2);
        assert!(matches!(&calls[1], EventKind::ToolCall { id: Some(id), parent: Some(parent), .. } if id == "b-step-3" && parent == "step-2"));
        assert_eq!(read(text("c")).events, [EventKind::Partial { thinking: false, text: "abc".into() }]);
        assert!(state.tally.unknown.is_empty(), "{:?}", state.tally.unknown);
    }

    #[test]
    fn codex_conta_o_mesmo_turno_igual_nos_dois_modos() {
        let turn = [
            r#"{"type":"thread.started","thread_id":"s1"}"#,
            r#"{"type":"turn.started"}"#,
            r#"{"type":"error","message":"Reconnecting... 1/3 (overloaded)"}"#,
            r#"{"type":"item.started","item":{"id":"c1","type":"command_execution","command":"ls","aggregated_output":"","exit_code":null,"status":"in_progress"}}"#,
            r#"{"type":"item.completed","item":{"id":"c1","type":"command_execution","command":"ls","aggregated_output":"a.txt","exit_code":0,"status":"completed"}}"#,
            r#"{"type":"item.started","item":{"id":"c2","type":"mcp_tool_call","server":"agent_vision","tool":"service_propose","arguments":{"name":"web"},"status":"in_progress"}}"#,
            r#"{"type":"item.completed","item":{"id":"c2","type":"mcp_tool_call","server":"agent_vision","tool":"service_propose","arguments":{"name":"web"},"result":{"content":[{"type":"text","text":"ok"}]},"status":"completed"}}"#,
            r#"{"type":"item.completed","item":{"id":"m1","type":"agent_message","text":"pronto"}}"#,
        ];
        let live = [
            r#"{"method":"thread/started","params":{"thread":{"id":"s1"}}}"#,
            r#"{"method":"turn/started","params":{"threadId":"s1","turn":{"id":"t1"}}}"#,
            r#"{"method":"error","params":{"threadId":"s1","willRetry":true,"error":{"message":"Reconnecting... 1/3","additionalDetails":"overloaded"}}}"#,
            r#"{"method":"item/started","params":{"threadId":"s1","item":{"type":"commandExecution","id":"c1","command":"ls","status":"inProgress"}}}"#,
            r#"{"method":"item/completed","params":{"threadId":"s1","item":{"type":"commandExecution","id":"c1","command":"ls","aggregatedOutput":"a.txt","exitCode":0,"status":"completed"}}}"#,
            r#"{"method":"item/started","params":{"threadId":"s1","item":{"type":"mcpToolCall","id":"c2","server":"agent_vision","tool":"service_propose","arguments":{"name":"web"},"status":"inProgress"}}}"#,
            r#"{"method":"item/completed","params":{"threadId":"s1","item":{"type":"mcpToolCall","id":"c2","server":"agent_vision","tool":"service_propose","arguments":{"name":"web"},"result":{"content":[{"type":"text","text":"ok"}]},"status":"completed"}}}"#,
            r#"{"method":"item/completed","params":{"threadId":"s1","item":{"type":"agentMessage","id":"m1","text":"pronto"}}}"#,
        ];
        let mut state = ParseState::default();
        let by_turn: Vec<EventKind> = turn.iter().flat_map(|l| parse_line(AgentKind::Codex, l, &mut state)).collect();
        let (by_live, _) = read(AgentKind::Codex, &live);
        assert_eq!(by_live, by_turn);
        let (compacted, _) = read(AgentKind::Codex, &[r#"{"method":"item/completed","params":{"threadId":"s1","item":{"type":"contextCompaction","id":"x1"}}}"#]);
        assert_eq!(compacted, [EventKind::Compacted { trigger: None, before: None, after: None, duration_ms: None }]);
        assert!(by_live.iter().any(|e| matches!(e, EventKind::ToolCall { name, .. } if name == "agent_vision.service_propose")));
    }
}

#[test]
fn codex_mostra_o_motivo_da_ferramenta_mcp_que_falhou() {
    let run = |answer: &str| {
        let line = format!(r#"{{"type":"item.completed","item":{{"id":"c1","type":"mcp_tool_call","server":"s","tool":"t","arguments":{{}},"status":"failed",{answer}}}}}"#);
        match parse_line(AgentKind::Codex, &line, &mut ParseState::default()).pop() {
            Some(EventKind::ToolResult { output, is_error: true, .. }) => output,
            other => panic!("esperava uma falha: {other:?}"),
        }
    };
    // `isError` da própria ferramenta: o `error` vem nulo.
    assert_eq!(run(r#""result":{"content":[{"type":"text","text":"tarefa não encontrada"}],"isError":true},"error":null"#), "tarefa não encontrada");
    assert_eq!(run(r#""result":null,"error":{"message":"tempo esgotado"}"#), "tempo esgotado");
}

#[test]
fn codex_conta_a_linha_apagada_que_parece_cabecalho_do_diff() {
    let diff = "--- a/x.sql\n+++ b/x.sql\n@@ -1,2 +1,2 @@\n--- antigo\n+++ novo\n SELECT 1;\n";
    let line = serde_json::json!({ "method": "item/completed", "params": { "threadId": "s1", "item": {
        "type": "fileChange", "id": "f1", "status": "completed", "changes": [{ "path": "x.sql", "kind": { "type": "update" }, "diff": diff }],
    } } });
    let events = codex::read_live_line(&line.to_string(), &mut ParseState::default(), &mut codex::CodexLiveState::default()).events;
    let Some(EventKind::ToolCall { input, .. }) = events.first() else { panic!("{events:?}") };
    assert_eq!((&input[0]["added"], &input[0]["removed"]), (&serde_json::json!(1), &serde_json::json!(1)));
}

#[test]
fn claude_acha_a_janela_do_modelo_com_o_sufixo_da_janela_longa() {
    let mut state = ParseState::default();
    let window = |usage: &str, state: &mut ParseState| {
        parse_line(AgentKind::ClaudeCode, r#"{"type":"assistant","message":{"model":"claude-opus-4-6","content":[]}}"#, state);
        let events = parse_line(AgentKind::ClaudeCode, &format!(r#"{{"type":"result","subtype":"success","modelUsage":{usage}}}"#), state);
        events.iter().find_map(|e| match e { EventKind::Context { window, .. } => *window, _ => None })
    };
    assert_eq!(window(r#"{"claude-opus-4-6[1m]":{"contextWindow":1000000}}"#, &mut state), Some(1_000_000));
    // O nome igual vence, e outro modelo não serve.
    assert_eq!(window(r#"{"claude-opus-4-6[1m]":{"contextWindow":1000000},"claude-opus-4-6":{"contextWindow":200000}}"#, &mut state), Some(200_000));
    assert_eq!(window(r#"{"claude-opus-4-8":{"contextWindow":7}}"#, &mut state), None);
}

/// Pelo esquema do `app-server` 0.179.0 (`ThreadItem`): o começo do subagent vem num item ou no outro, e às vezes nos dois.
#[test]
fn codex_mostra_uma_vez_a_chamada_que_abriu_o_subagent() {
    let item = |method: &str, item: &str| format!(r#"{{"method":"item/{method}","params":{{"threadId":"s1","turnId":"t1","item":{item}}}}}"#);
    let mut state = ParseState::default();
    let mut live = codex::CodexLiveState::default();
    let mut events = Vec::new();
    for line in [
        r#"{"method":"thread/started","params":{"thread":{"id":"s1"}}}"#.to_owned(),
        // Sem a thread, a linha espera.
        item("started", r#"{"type":"collabAgentToolCall","id":"c1","tool":"spawnAgent","status":"inProgress","senderThreadId":"s1","receiverThreadIds":[],"prompt":"conte","agentsStates":{}}"#),
        item("completed", r#"{"type":"collabAgentToolCall","id":"c1","tool":"spawnAgent","status":"completed","senderThreadId":"s1","receiverThreadIds":["f1"],"prompt":"conte","agentsStates":{"f1":{"status":"running","message":null}}}"#),
        item("completed", r#"{"type":"subAgentActivity","id":"a1","kind":"started","agentThreadId":"f1","agentPath":"/root/contar"}"#),
        item("completed", r#"{"type":"subAgentActivity","id":"a2","kind":"started","agentThreadId":"f2","agentPath":"/root/ler"}"#),
        item("completed", r#"{"type":"subAgentActivity","id":"a3","kind":"completed","agentThreadId":"f2","agentPath":"/root/ler"}"#),
        item("completed", r#"{"type":"collabAgentToolCall","id":"c2","tool":"wait","status":"completed","senderThreadId":"s1","receiverThreadIds":["f1"],"prompt":null,"agentsStates":{}}"#),
    ] {
        events.extend(codex::read_live_line(&line, &mut state, &mut live).events);
    }
    let calls: Vec<_> = events.iter().filter_map(|e| match e {
        EventKind::ToolCall { id, name, input, .. } => Some((id.clone().unwrap(), name.as_str(), input["threads"][0].as_str().unwrap())),
        _ => None,
    }).collect();
    assert_eq!(calls, [("c1".to_owned(), "spawn_agent", "f1"), ("a2".to_owned(), "spawn_agent", "f2")]);
    assert_eq!(events.iter().filter(|e| matches!(e, EventKind::ToolResult { is_error: false, .. })).count(), 2);
}

/// Sem a variável, o Claude Code encerra em 10 min o comando ou o workflow em segundo plano de um turno cuja entrada acabou.
#[test]
fn claude_espera_o_segundo_plano_ate_o_teto_do_daemon() {
    use crate::adapters::{Tuning, live};
    let ceiling = (crate::manager::Limits::from_env().live_background_secs * 1000).to_string();
    let wanted = ("CLAUDE_CODE_PRINT_BG_WAIT_CEILING_MS".to_owned(), ceiling);
    for agent in AgentKind::ALL {
        let s: TaskSpec = serde_json::from_value(serde_json::json!({ "agent": agent, "prompt": "oi", "cwd": "/p" })).unwrap();
        let turn = Turn::first(&s);
        let per_turn = Tuning::default().apply(agent, build_invocation(&s, "cli".into(), &turn), false);
        let live = live::invocation(&s, "cli".into(), &turn, &Tuning::default(), None, std::path::Path::new("/anexos"));
        for inv in [per_turn, live] {
            assert_eq!(inv.env.contains(&wanted), agent == AgentKind::ClaudeCode, "{agent:?}: {:?}", inv.env);
        }
    }
}
