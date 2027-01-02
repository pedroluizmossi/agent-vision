//! Tradução entre o modelo do orquestrador e cada CLI de agent, uma por arquivo: como montar a invocação e
//! como normalizar a saída JSONL em [`EventKind`].
//!
//! # Regras
//!
//! - **O que é particular de uma CLI fica no [`Adapter`] dela.** `Runner`, banco e app só veem o formato
//!   comum. Um provider novo é um arquivo ao lado, listado em [`of`].
//! - **Campo ausente é "a CLI não informou"**: o adapter não inventa valor, e quem mostra esconde.
//! - O adapter é puro (linha → evento) e o [`ParseState`] vive uma invocação. Número acumulado na sessão sai
//!   marcado em `Result.cumulative`; quem desconta o que já contou é o `Runner`, pela `Task.meter`.
//! - O que a CLI só grava em arquivo sai de [`Adapter::after_turn`] e [`Adapter::session_tokens`].
//! - O login sai do comando de status da própria CLI ([`Adapter::login_status_args`]), nunca de arquivo de
//!   credencial; o parser guarda só o estado e o tipo.
//! - A sessão viva (ADR 0028) existe nas quatro CLIs, cada uma com o protocolo dela: [`live`] escolhe, e a leitura dos
//!   eventos continua sendo a deste trait sempre que o formato é o mesmo.

pub mod claude;
pub(crate) mod running;
pub(crate) mod live;
pub(crate) mod agy;
pub(crate) mod codex;
pub(crate) mod omp;
pub(crate) mod ops;

pub use agy::{failure_text as agy_failure, model_slug as agy_slug, split_variant as agy_variant};
pub use live::split_command;
pub use ops::{McpServer, McpState};

pub(crate) use claude::claude_limits;
pub(crate) use codex::codex_tokens;

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use crate::compaction;
use crate::model::{AgentKind, Attachment, Autonomy, ContentSize, ContextUse, EventKind, LoginMethod, LoginState, TaskSpec, TokenUsage, ToolImage, UsageLimit};

/// Limite de caracteres guardado por saída de ferramenta, para não inflar o banco (`AV_TOOL_OUTPUT_CHARS`).
pub fn tool_output_chars() -> usize {
    static LIMIT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *LIMIT.get_or_init(|| {
        std::env::var("AV_TOOL_OUTPUT_CHARS").ok().and_then(|v| v.trim().parse().ok()).filter(|n| *n > 0).unwrap_or(16_000)
    })
}

/// O Claude Code recebe uma ferramenta de plano, de onde o app tira o plano à vista (ADR 0030): a `update_plan` do
/// agent-vision ou, sem o MCP da tarefa, as dele (`TaskCreate`, `TaskUpdate`). `AV_CLAUDE_PLAN_TOOLS=0` desliga.
pub fn claude_plan_tools() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("AV_CLAUDE_PLAN_TOOLS").map_or(true, |v| v.trim() != "0"))
}

/// Se os agents são orientados a manter o plano à vista em trabalho longo ([`plan_guide`]), com a ferramenta que o Codex
/// deixa desligada. `AV_AGENT_PLAN=0` desliga nas quatro CLIs.
pub fn agent_plan() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("AV_AGENT_PLAN").map_or(true, |v| v.trim() != "0"))
}

/// Se o daemon pede ao Codex o resumo do raciocínio quando o usuário não escolheu um no `config.toml`: com os modelos novos, a
/// CLI não o pede sozinha (conferido com o `gpt-6.3-astra` na 0.179.0). `AV_CODEX_REASONING_SUMMARY=0` desliga.
pub fn codex_reasoning_summary() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("AV_CODEX_REASONING_SUMMARY").map_or(true, |v| v.trim() != "0"))
}

/// Se o daemon pede ao Claude Code o resumo do raciocínio (`--thinking-display summarized`): sem o pedido, a CLI manda o bloco
/// vazio (conferido com a 2.1.358). `AV_CLAUDE_THINKING_SUMMARY=0` desliga.
pub fn claude_thinking_summary() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("AV_CLAUDE_THINKING_SUMMARY").map_or(true, |v| v.trim() != "0"))
}

/// Se as tarefas do usuário aprendem a perguntar a ele ([`USER_GUIDE`]). `AV_AGENT_QUESTIONS=0` desliga.
pub fn agent_questions() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("AV_AGENT_QUESTIONS").map_or(true, |v| v.trim() != "0"))
}

/// Se as subtarefas de uma mesma tarefa podem se avisar (`notify_sibling`, ADR 0094). `AV_SIBLING_NOTES=0` desliga.
pub fn sibling_notes() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("AV_SIBLING_NOTES").map_or(true, |v| v.trim() != "0"))
}

/// Quantas vezes seguidas o daemon pede ao agent que corrija um painel (ADR 0066). `AV_PANEL_FIXES=0` desliga.
pub fn panel_fixes() -> u32 {
    static MAX: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MAX.get_or_init(|| std::env::var("AV_PANEL_FIXES").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(2).min(5))
}

/// O que o daemon ajusta no processo da CLI além do que a tarefa pede: o prazo do cache de prompt (ADR 0028), o limite de
/// compactação (ADR 0075) e o resumo do raciocínio (Codex e Claude Code). Vai na invocação, que a sessão viva compara: mudar um deles reabre o processo no turno seguinte.
#[derive(Debug, Clone, Default)]
pub struct Tuning {
    pub cache_ttl: Option<crate::model::CacheTtl>,
    /// O limite do agent-vision, em tokens; `None` herda da CLI.
    pub compact_at: Option<u64>,
    /// O arquivo de configuração a mais do Oh My Pi com o limite.
    pub omp_overlay: Option<PathBuf>,
    /// O que a CLI tem configurado, para o limite em uso.
    pub inherited_compaction: Vec<compaction::InheritedLimit>,
    /// Pede o resumo do raciocínio ([`codex_reasoning_summary`], [`claude_thinking_summary`]).
    pub reasoning_summary: bool,
}

impl Tuning {
    /// O limite de compactação em uso na conversa ([`compaction::in_use`]).
    pub fn compaction(&self, model: Option<&str>, window: Option<u64>) -> Option<crate::model::CompactionLimit> {
        compaction::in_use(self.compact_at, &self.inherited_compaction, model, window)
    }

    /// A invocação com os ajustes, no modo por turno e na sessão viva (`live`).
    pub fn apply(&self, agent: AgentKind, inv: Invocation, live: bool) -> Invocation {
        let mut inv = if agent == AgentKind::ClaudeCode { claude::with_background_ceiling(claude::with_cache_ttl(inv, self.cache_ttl)) } else { inv };
        if agent == AgentKind::Agy && live {
            // O hub ignora a variável da CLI: o valor herdado também vai pela ponte.
            if let Some(limit) = self.compaction(None, None) {
                inv.args.extend(["--compact-at".into(), limit.tokens.to_string()]);
            }
            return inv;
        }
        if agent == AgentKind::Codex {
            let compact = self.compact_at.map(|tokens| format!("model_auto_compact_token_limit={tokens}"));
            let summary = self.reasoning_summary.then(|| "model_reasoning_summary=\"auto\"".to_owned());
            // Logo depois do subcomando: o prompt e a sessão fecham os argumentos do `exec`.
            let at = if inv.args.get(1).is_some_and(|a| a == "resume") { 2 } else { 1 };
            inv.args.splice(at..at, compact.into_iter().chain(summary).flat_map(|value| ["-c".to_owned(), value]));
            return inv;
        }
        if agent == AgentKind::ClaudeCode && self.reasoning_summary {
            inv.args.extend(["--thinking-display", "summarized"].map(String::from));
        }
        let Some(tokens) = self.compact_at else { return inv };
        match agent {
            AgentKind::ClaudeCode => inv.env.push((compaction::CLAUDE_ENV.into(), tokens.to_string())),
            AgentKind::Agy => inv.env.push((compaction::AGY_ENV.into(), tokens.to_string())),
            AgentKind::Codex => {}
            AgentKind::Omp => inv.args.extend(self.omp_overlay.iter().map(|path| format!("--config={}", path.display()))),
        }
        inv
    }
}

/// Processo a ser executado. O prompt vai por stdin para não depender de
/// escaping de argumentos (e para prompts que começam com `-`).
#[derive(Debug, Clone)]
pub struct Invocation {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub stdin: String,
    /// Variáveis de ambiente a mais para o processo.
    pub env: Vec<(String, String)>,
}

/// Nome do servidor MCP de orquestração dentro das CLIs (`mcp__agent_vision__delegate`...).
pub const MCP_SERVER: &str = "agent_vision";

/// Ferramentas do Claude Code que uma tarefa só leitura com MCP mantém (`--tools`).
const READ_TOOLS: &str = "Read,Grep,Glob";

/// Como a CLI alcança as ferramentas de orquestração (delegar, esperar, mesclar) desta tarefa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Orchestration {
    /// Endpoint MCP (HTTP) do daemon já com o id da tarefa.
    pub url: String,
    /// Extensão que expõe as mesmas ferramentas no Oh My Pi, que não aceita MCP por execução.
    pub omp_extension: Option<PathBuf>,
    /// Pasta com o `.agents/mcp_config.json` que leva a ponte `av mcp task` ao Antigravity (`--add-dir`), que
    /// também não aceita MCP no argv. `None` sem o `av` para a ponte.
    pub agy_dir: Option<PathBuf>,
    /// Token desta tarefa no `/mcp/{id}`, criado quando o turno abre. Vai para a CLI só pela
    /// variável [`MCP_TOKEN_ENV`], nunca no argv (que qualquer usuário da máquina lê no `ps`).
    pub token: String,
    /// A tarefa pode delegar: no Oh My Pi, a extensão só registra as ferramentas de orquestração com isto.
    pub delegate: bool,
}

/// Variável de ambiente com o token da tarefa no servidor MCP do daemon (todas as CLIs).
pub const MCP_TOKEN_ENV: &str = "AV_MCP_TOKEN";

/// Marca toda CLI que o daemon abre para um agent, com ou sem MCP: é por ela que o `av mcp` da configuração
/// do usuário sabe que está numa tarefa e não oferece as ferramentas do terminal (ADR 0020).
pub const TASK_ENV: &str = "AV_TASK";

/// Liga ou desliga o Code Mode (experimental) do Claude Code.
pub const CODE_MODE_ENV: &str = "CLAUDE_CODE_EXPERIMENTAL_CODE_MODE";

/// Valor de `--settings` que fixa o Code Mode. Com `-p`, o Claude Code só o liga por aqui (a variável do
/// processo não basta). Um `"0"` aqui, no `settings.json` do usuário ou no ambiente do processo desliga: basta um deles
/// (conferido com a 2.1.358).
pub fn code_mode_settings(on: bool) -> String {
    json!({ "env": { CODE_MODE_ENV: if on { "1" } else { "0" } } }).to_string()
}

/// Variáveis que levam o token da tarefa à CLI.
fn token_env(o: &Orchestration) -> (String, String) {
    (MCP_TOKEN_ENV.to_owned(), o.token.clone())
}

/// Um turno da conversa: a instrução e, a partir do segundo, a sessão a retomar.
#[derive(Debug, Clone)]
pub struct Turn {
    /// O que quem mandou escreveu, até [`Turn::compose`]; daí em diante, o que a CLI recebe.
    pub prompt: String,
    /// O que vai junto do texto. Sai daqui quando o texto é montado.
    pub parts: Vec<crate::model::MessagePart>,
    /// Quem pediu o turno, também nos que o daemon abre ([`crate::model::MessageOrigin`]).
    pub origin: Option<crate::model::MessageOrigin>,
    /// O plugin que o pediu.
    pub plugin: Option<String>,
    pub resume: Option<String>,
    /// Continua uma cópia de `resume`, com outro id: a conversa original fica como está. Só no Claude Code; as outras copiam
    /// antes ([`ops::fork_line`]).
    pub fork: bool,
    /// O id da mensagem do usuário deste turno, para achá-la depois na conversa da CLI (voltar a ela).
    pub message_id: Option<String>,
    /// `None`: a tarefa roda sem as ferramentas de orquestração.
    pub orchestration: Option<Orchestration>,
    /// Arquivos anexados à mensagem (qualquer tipo). As imagens PNG, JPEG, GIF e WebP
    /// ([`crate::model::MODEL_IMAGE_TYPES`]) vão ao Codex por `--image` e, na sessão viva do Claude Code, como bloco
    /// `image` da mensagem (ADR 0030); o resto (SVG e AVIF também) vai pelo caminho no fim do prompt (lido pela
    /// ferramenta de leitura da CLI), com a pasta liberada no Claude.
    pub attachments: Vec<Attachment>,
    /// Quem escreveu a mensagem, se não foi o usuário: vai ao log, e o `Runner` o diz à CLI antes do texto.
    pub author: Option<crate::model::MessageAuthor>,
    /// Entregas de subtarefas que este turno leva: foi o daemon que o abriu, não o usuário.
    pub deliveries: Vec<crate::model::DeliveryItem>,
    /// Avisos e achados de subtarefas que este turno leva, com ou sem entrega.
    pub notes: Vec<crate::model::DeliveryNote>,
    /// Avisos de esperas (ADR 0079) que este turno leva: também foi o daemon que o abriu.
    pub watches: Vec<crate::model::WatchItem>,
    /// Um painel da resposta anterior tem erro: foi o daemon que abriu este turno, para o agent corrigir.
    pub panel: Option<crate::panels::Refused>,
    /// O turno roda em Code Mode do Claude Code: a sessão retomada é dele ou, numa nova, a opção do usuário está ligada
    /// (`manager/code_mode.rs`).
    pub code_mode: bool,
    /// A tarefa foi delegada por outra, que recebe a resposta final: o prompt de sistema ensina a perguntar.
    pub subtask: bool,
    /// Quem lê a resposta final é o usuário, e o prompt de sistema ensina a perguntar a ele ([`USER_GUIDE`]).
    pub asks_user: bool,
    /// A pasta de anexos da tarefa: o prompt de sistema ensina a mostrar por ela uma imagem na resposta ([`images_guide`]).
    pub images_dir: Option<String>,
    /// Pasta em que a função e as instruções do turno já estão gravadas como regras do Antigravity
    /// ([`agy::write_rules`]). `None`: não há instruções ou não deu para gravar, e então elas abrem a primeira mensagem.
    pub rules_dir: Option<String>,
}

impl Turn {
    pub fn first(spec: &TaskSpec) -> Self {
        Self {
            prompt: spec.prompt.clone(),
            parts: spec.parts.clone(),
            origin: None,
            plugin: None,
            resume: None,
            fork: false,
            message_id: None,
            orchestration: None,
            attachments: Vec::new(),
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
        }
    }

    /// Junta as partes ao texto, para a CLI. Chame depois de gravar a mensagem no log.
    pub fn compose(&mut self) {
        self.prompt = crate::model::compose_sent(&self.prompt, &std::mem::take(&mut self.parts));
    }

    /// A mensagem deste turno como fica no log, antes de [`Turn::compose`].
    pub(crate) fn event(&self) -> EventKind {
        EventKind::UserMessage {
            text: self.prompt.clone(), parts: self.parts.clone(), origin: self.origin, plugin: self.plugin.clone(), attachments: self.attachments.clone(),
            message_id: self.message_id.clone(), from: None, author: self.author.clone(), by_tool: false,
        }
    }

    /// Foi o daemon que abriu o turno, e não uma mensagem do usuário.
    pub fn by_daemon(&self) -> bool {
        self.delivers() || !self.watches.is_empty() || self.panel.is_some()
    }

    /// O turno leva o que veio das subtarefas: resultado, aviso ou achado.
    pub fn delivers(&self) -> bool {
        !self.deliveries.is_empty() || !self.notes.is_empty()
    }

    /// O prompt com a lista dos anexos no fim, para as CLIs que leem o arquivo pelo caminho. Com
    /// `skip_images`, as imagens que o modelo recebe como imagem ficam de fora (o Codex as recebe por `--image`).
    fn prompt_with_paths(&self, skip_images: bool) -> String {
        self.prompt_listing(|a| !(skip_images && a.is_model_image()))
    }

    /// O prompt com a lista dos anexos que `read` aceita (os que a CLI lê pelo caminho) no fim. O binário vai à
    /// parte, sem pedir a leitura: a ferramenta de ler arquivos da CLI não o abre.
    fn prompt_listing(&self, read: impl Fn(&Attachment) -> bool) -> String {
        let (binary, readable): (Vec<_>, Vec<_>) = self.attachments.iter().filter(|a| read(a)).partition(|a| a.mime == crate::manager::BINARY_MIME);
        let mut text = self.prompt.clone();
        for (title, files) in [("Arquivos anexados (leia cada um):", readable), ("Arquivos binários anexados, que ficam em:", binary)] {
            if !files.is_empty() {
                let list: Vec<String> = files.iter().map(|a| format!("- {}", a.path)).collect();
                text.push_str(&format!("\n\n{title}\n{}", list.join("\n")));
            }
        }
        text
    }

    /// Pastas dos anexos, sem repetir, na ordem.
    fn attachment_dirs(&self) -> Vec<String> {
        let mut dirs: Vec<String> = Vec::new();
        for a in &self.attachments {
            if let Some(dir) = std::path::Path::new(&a.path).parent().map(|d| d.display().to_string())
                && !dirs.contains(&dir)
            {
                dirs.push(dir);
            }
        }
        dirs
    }
}

/// Onde achar o que a CLI grava da sessão de uma tarefa.
#[derive(Debug, Clone)]
pub struct SessionProbe {
    pub session: String,
    /// Quando a tarefa foi criada.
    pub started: DateTime<Utc>,
    /// Quando a CLI do turno atual começou: o que ela gravou antes disso é de outro turno.
    pub turn_started: Option<DateTime<Utc>>,
    pub codex_home: Option<PathBuf>,
}

/// O que a CLI grava no arquivo da sessão e não manda no stream.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct TurnExtras {
    pub model: Option<String>,
    /// Plano da assinatura; `None` com chave de API.
    pub plan: Option<String>,
    pub limits: Option<Vec<UsageLimit>>,
    pub context: Option<ContextUse>,
    /// Tokens acumulados na sessão inteira.
    pub session_tokens: Option<TokenUsage>,
    /// Imagens que a CLI gerou no turno sem mandar no stream (o `image_gen` do Codex), em ordem.
    pub images: Vec<GeneratedImage>,
}

/// Uma imagem gerada no turno: onde a CLI a gravou e os bytes em base64, que o `Runner` passa adiante como o
/// resultado de uma ferramenta [`GENERATED_IMAGE_TOOL`] (e daí para a pasta de anexos, como as outras).
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedImage {
    pub path: String,
    pub image: ToolImage,
}

/// Nome da ferramenta que aparece na conversa para uma [`GeneratedImage`].
pub const GENERATED_IMAGE_TOOL: &str = "image_gen";

/// Uma CLI de agent. Os métodos com corpo são o caso comum: só quem foge dele os escreve.
pub trait Adapter: Sync {
    /// Diagnóstico de abertura para o ID pedido. Nunca inferir expiração de erro genérico.
    fn missing_session(&self, line: &str, id: &str) -> bool;

    fn invocation(&self, spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation;

    /// Como o agent mantém o plano nesta CLI, para completar [`plan_guide`]; `None`: a ferramenta está desligada.
    fn plan_tool(&self, turn: &Turn) -> Option<&'static str>;

    /// A CLI recebe a `update_plan` do agent-vision ([`crate::orchestration::UPDATE_PLAN`]) em vez de usar a dela.
    fn uses_av_plan(&self) -> bool {
        false
    }

    /// A definição de uma ferramenta do daemon entra no contexto já na abertura; `false`: a CLI só a lê quando o modelo a
    /// procura. `source` é a fonte dela, e `always_load`, a marca `anthropic/alwaysLoad`.
    fn loads_tool(&self, _source: &str, _always_load: bool) -> bool {
        true
    }

    /// Uma linha JSON da saída; `None` quando ela não é de um tipo que o parser lê.
    fn parse(&self, v: &Value, state: &mut ParseState) -> Option<Vec<EventKind>>;

    /// Tipos da saída que de propósito não viram evento.
    fn ignored(&self) -> &'static [&'static str];

    /// Nome de uma linha para a contagem de formato, com o subtipo quando ele decide o que a linha é.
    fn stream_name(&self, v: &Value) -> String {
        crate::formats::type_name(&v["type"])
    }

    /// Uma linha do stderr. Algumas CLIs só contam uma falha por ali.
    fn parse_stderr(&self, line: String) -> EventKind {
        EventKind::Stderr { line }
    }

    /// Argumentos e variáveis que levam o MCP da tarefa à CLI interativa ([`interactive_tools`]).
    fn interactive_tools(&self, orchestration: &Orchestration) -> (Vec<String>, Vec<(String, String)>);

    /// Variáveis que escolhem a conta pela pasta de configuração; `None` remove a variável.
    fn account_env(&self, _home: &Path) -> Vec<(&'static str, Option<PathBuf>)> {
        Vec::new()
    }

    /// O custo que a CLI informa é sempre preço de lista, mesmo com plano por assinatura.
    fn always_list_price(&self) -> bool {
        false
    }

    /// Lê o fim da sessão quando o turno acaba. Síncrono: fora do runtime.
    fn after_turn(&self, _probe: &SessionProbe) -> Option<TurnExtras> {
        None
    }

    /// Tokens que a sessão já acumulava antes do turno, para a CLI que só informa o total.
    fn session_tokens(&self, probe: &SessionProbe) -> Option<TokenUsage> {
        self.after_turn(probe).and_then(|extras| extras.session_tokens)
    }

    /// Argumentos do comando com que o usuário entra na conta, num terminal ([`crate::problems::login_command`]).
    fn login_args(&self) -> &'static [&'static str] {
        &["login"]
    }

    /// Argumentos de um comando de status que diz se há login, local e sem efeito colateral
    /// (`Manager::agent_login`); `None`: a CLI não tem um, e o app mostra só binário e versão.
    fn login_status_args(&self) -> Option<&'static [&'static str]> {
        None
    }

    /// Lê a saída do comando de status (stdout e stderr juntos). Só o estado e o tipo de login: e-mail,
    /// organização e chave ficam de fora. `None` quando a saída não diz nada que o adapter reconheça.
    fn parse_login_status(&self, _success: bool, _output: &str) -> Option<(LoginState, Option<LoginMethod>)> {
        None
    }

    /// Argumentos de um comando que informa os limites do plano da CLI (como `agy usage --json`); `None`
    /// quando a CLI informa limites pelo stream ou pelos arquivos de sessão.
    fn usage_limits_args(&self) -> Option<&'static [&'static str]> {
        None
    }

    /// Lê os limites do plano da saída do comando [`Adapter::usage_limits_args`]. Devolve `None` quando
    /// a CLI falhou, não está logada ou devolveu um formato desconhecido.
    fn parse_usage_limits(&self, _success: bool, _output: &str) -> Option<(Vec<UsageLimit>, Option<String>)> {
        None
    }
}

/// O adapter de um agent: o único lugar que liga o tipo à implementação.
pub fn of(agent: AgentKind) -> &'static dyn Adapter {
    match agent {
        AgentKind::ClaudeCode => &claude::ClaudeCode,
        AgentKind::Codex => &codex::Codex,
        AgentKind::Omp => &omp::Omp,
        AgentKind::Agy => &agy::Agy,
    }
}

pub fn build_invocation(spec: &TaskSpec, program: PathBuf, turn: &Turn) -> Invocation {
    of(spec.agent).invocation(spec, program, turn)
}


/// Quantos comandos de barra o `SessionStarted` guarda: a lista vai ao log.
pub(crate) const MAX_COMMANDS: usize = 300;

/// Estado mantido entre linhas de um mesmo processo.
#[derive(Debug, Default)]
pub struct ParseState {
    last_message: Option<String>,
    /// Custo e tokens somados das mensagens, nas CLIs que os informam por mensagem.
    cost: Option<f64>,
    tokens: Option<TokenUsage>,
    /// Modelo da última resposta do próprio agent (não a de um subagente).
    model: Option<String>,
    /// Linhas JSON lidas e as que nenhum parser reconheceu; o `Runner` entrega ao `Manager`.
    pub tally: crate::formats::Tally,
    /// Bloco da resposta sendo gerado: se é raciocínio e o texto acumulado.
    partial: Option<(bool, String)>,
    /// Passo atual, nas CLIs que numeram os passos do turno (o `step_index` do Antigravity).
    step: Option<u64>,
    /// Chamadas de ferramenta já mostradas e ainda sem resultado (Codex).
    calls: std::collections::HashSet<String>,
    /// Codex: as threads dos subagents que já apareceram. O mesmo começo pode vir em dois tipos de item.
    spawned: std::collections::HashSet<String>,
    /// Comandos que a CLI passou para o segundo plano e ainda não acabaram (Oh My Pi).
    jobs: std::collections::HashSet<String>,
    /// Os comandos rodando e a saída deles, para o app.
    pub(crate) running: running::Running,
    /// O que segura o turno agora e a CLI pode passar para o segundo plano (Claude Code).
    pub(crate) foreground: std::collections::HashSet<String>,
    /// O tamanho da janela do modelo, nas CLIs que o informam à parte do uso (Oh My Pi, Antigravity).
    window: Option<u64>,
    /// O `Result` deste turno já saiu, na CLI que conta o fim dele em duas linhas (Oh My Pi).
    ended: bool,
    /// Claude Code: as chamadas que trocam o agent de worktree e ainda não têm resultado.
    moves: std::collections::HashSet<String>,
    /// A lista de comandos de barra que a última linha trouxe, para o dono do processo ([`live::SlashCommand`]).
    pub(crate) commands: Option<Vec<live::SlashCommand>>,
    /// O que um comando local do Oh My Pi escreveu até aqui (`/context`).
    output: String,
    /// A próxima saída de comando só repete o fim da compactação (Oh My Pi).
    skip_output: bool,
}

impl ParseState {
    /// Junta um pedaço ao bloco atual (outro tipo de bloco começa um novo) e devolve o acumulado.
    fn push_partial(&mut self, thinking: bool, piece: Option<&str>) -> Option<EventKind> {
        let piece = piece.filter(|p| !p.is_empty())?;
        let block = match &mut self.partial {
            Some((kind, text)) if *kind == thinking => {
                text.push_str(piece);
                text
            }
            slot => &mut slot.insert((thinking, piece.to_owned())).1,
        };
        Some(EventKind::Partial { thinking, text: block.clone() })
    }
}


pub fn parse_line(agent: AgentKind, line: &str, state: &mut ParseState) -> Vec<EventKind> {
    let line = line.trim();
    if line.is_empty() {
        return vec![];
    }
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return vec![EventKind::Raw { line: line.to_string() }];
    };
    parse_value(agent, &value, state)
}

/// [`parse_line`] de uma linha já lida como JSON: para quem também olha a linha por outro motivo (a sessão viva
/// do Claude Code, [`claude::session::read_line`]) e não quer ler o JSON duas vezes.
pub fn parse_value(agent: AgentKind, value: &Value, state: &mut ParseState) -> Vec<EventKind> {
    let adapter = of(agent);
    let events = adapter.parse(value, state);
    let unhandled = events.is_none().then(|| adapter.stream_name(value));
    state.tally.line(unhandled, adapter.ignored());
    events.unwrap_or_default()
}

/// Argumentos e variáveis que levam o MCP da tarefa a uma CLI **interativa** (o terminal da tarefa,
/// ADR 0019): o mesmo servidor do modo não interativo, sem tocar no modo de permissão nem no modelo,
/// que ficam com quem digita. Os argumentos vão antes do `--resume`/`resume` da sessão. O token vai só
/// pela variável [`MCP_TOKEN_ENV`].
pub fn interactive_tools(agent: AgentKind, orchestration: &Orchestration) -> (Vec<String>, Vec<(String, String)>) {
    of(agent).interactive_tools(orchestration)
}


// -------------------------------------------------------------------- helpers

fn str_field(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

/// Diz ao agent que pastas do espaço de trabalho ele alcança: sem isso, ele não sabe que o outro projeto está ali.
fn shared_guide(spec: &TaskSpec) -> Option<String> {
    if spec.shared_dirs.is_empty() {
        return None;
    }
    let dirs: Vec<String> = spec.shared_dirs.iter().map(|d| format!("- {d}")).collect();
    let access = if spec.autonomy == crate::Autonomy::ReadOnly {
        "Você pode ler estas pastas"
    } else {
        "Você pode ler e editar estas pastas quando a tarefa pedir mudanças nos dois lados, cada uma com as próprias \
         regras (AGENTS.md, CLAUDE.md)"
    };
    Some(format!("Outros projetos do mesmo espaço de trabalho. {access}:\n{}", dirs.join("\n")))
}

/// `--add-dir` das pastas do espaço de trabalho, nas CLIs que o aceitam em todo turno. No terminal da tarefa vale
/// para as quatro: o `codex resume` interativo aceita a opção, que só o `exec resume` recusa.
pub(crate) fn shared_dir_args(spec: &TaskSpec) -> Vec<String> {
    spec.shared_dirs.iter().flat_map(|dir| ["--add-dir".to_owned(), dir.clone()]).collect()
}

/// Texto de sistema da tarefa: a função e, quando ela vem de um preset, as instruções dele.
fn persona(spec: &TaskSpec, turn: &Turn) -> Option<String> {
    let role = non_empty(&spec.role).map(|role| {
        format!(
            "Você foi delegado pelo orquestrador agent-vision para atuar com a função: {role}. \
             Concentre-se nessa função."
        )
    });
    let shared = shared_guide(spec);
    let asking = if turn.subtask { Some(SUBTASK_GUIDE) } else { turn.asks_user.then_some(USER_GUIDE) };
    let commands = turn.subtask.then(|| live::subtask_commands_guide(spec.agent));
    let images = images_guide(spec, turn);
    let plan = plan_guide(spec, turn);
    let delegating = turn.orchestration.as_ref().is_some_and(|o| o.delegate).then_some(DELEGATE_GUIDE);
    let panels = spec.panels.then_some(crate::panels::GUIDE);
    let parts: Vec<&str> =
        role.as_deref().into_iter().chain(non_empty(&spec.instructions)).chain(shared.as_deref()).chain(asking).chain(commands).chain(images.as_deref()).chain(plan.as_deref()).chain(delegating).chain(panels).collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// Como mostrar uma imagem ao usuário (ADR 0029): a conversa só abre as das pastas da tarefa, e o agent costuma gravar em
/// `/tmp` e citar o caminho como código, que não vira imagem. A pasta não muda entre os turnos, e o prompt também não. A só
/// leitura não grava arquivo.
fn images_guide(spec: &TaskSpec, turn: &Turn) -> Option<String> {
    let dir = turn.images_dir.as_deref().filter(|_| turn.asks_user && !turn.subtask && spec.autonomy != Autonomy::ReadOnly)?;
    Some(format!(
        "Para mostrar ao usuário uma imagem ou um GIF que você gerou, copie o arquivo para {dir} (crie a pasta se faltar) e cite-o na \
         resposta como ![descrição](caminho absoluto), sem espaços no nome. Fora dessa pasta e da pasta de trabalho, ele não aparece."
    ))
}

/// Pede o plano à vista em trabalho longo (ADR 0030): sem isto, as CLIs quase nunca o montam, mesmo com a ferramenta
/// ligada (o Claude Code deixa a dele atrás do `ToolSearch`). A só leitura fica de fora: ali o Claude Code só recebe as
/// ferramentas de leitura.
fn plan_guide(spec: &TaskSpec, turn: &Turn) -> Option<String> {
    if !agent_plan() || spec.autonomy == Autonomy::ReadOnly {
        return None;
    }
    let tool = of(spec.agent).plan_tool(turn)?;
    Some(format!(
        "Em trabalho com várias etapas, mantenha o plano à vista do usuário com {tool}: crie os passos antes de começar e \
         marque cada um ao iniciar e ao concluir, na mesma mensagem que a próxima chamada de ferramenta. Em pedido simples, não crie plano."
    ))
}

/// O que toda subtarefa sabe: quem lê a resposta final é a tarefa que a delegou, e como perguntar a ela. Fica
/// igual em todo turno da tarefa (o prompt de sistema faz parte do cache do modelo).
pub(crate) const SUBTASK_GUIDE: &str = "Outra tarefa do agent-vision delegou este trabalho a você e recebe a sua \
resposta final. Se uma dúvida bloquear o trabalho e você não puder decidir com segurança, não chute: encerre o turno \
com a pergunta no começo da resposta, começando por \"Pergunta:\". Quem delegou responde, e você continua esta mesma \
conversa. O que dá para decidir sozinho, decida e conte na resposta final. Se tiver a ferramenta `notify_parent` do \
agent-vision, use-a para avisar algo sem parar o trabalho. Se o trabalho é revisar ou procurar problemas e você tiver a \
`report_finding`, mande cada um assim que o confirmar, sem juntar para o fim: quem delegou já começa a corrigir.";

/// A ferramenta registra a pergunta mesmo quando ela bloqueia o trabalho. Se o MCP falhar
/// depois da abertura da sessão, o prefixo ainda é reconhecido por [`crate::model::asks_question`].
pub(crate) const USER_GUIDE: &str = "Para pedir informação ou decisão ao usuário, use question_create mesmo se estiver bloqueado. \
Não repita a pergunta. Se a ferramenta faltar ou falhar, comece com “Pergunta:”.";

/// Só para quem pode delegar. Sem isto, a CLI abre os subagents dela, que não são tarefas: não usam os presets nem os níveis
/// do usuário, e ele não os acompanha nem responde por eles.
pub(crate) const DELEGATE_GUIDE: &str = "Para passar trabalho a outro agent (revisar, implementar, investigar em paralelo), use a \
ferramenta delegate do agent-vision em vez dos subagents da sua CLI: a subtarefa usa os presets e os modelos do usuário, e ele a \
acompanha no app. Os subagents da CLI ficam para uma busca rápida, para quando o trabalho precisa do contexto desta conversa ou de \
mudanças ainda sem commit, ou quando o usuário os pedir.";

/// Nome comum para as janelas que as CLIs chamam de jeitos diferentes.
pub(crate) fn limit_window(name: &str) -> String {
    match name {
        "five_hour" | "5h" => "five_hour".into(),
        "seven_day" | "weekly" => "weekly".into(),
        other => other.to_owned(),
    }
}

/// O esforço vai para a config TOML do Codex (`-c`), então só passa se for uma palavra simples.
/// O `Manager` já recusa valores inválidos; aqui é a última barreira.
fn effort(spec: &TaskSpec) -> Option<&str> {
    non_empty(&spec.effort).filter(|e| crate::model::valid_effort(e))
}

fn non_empty(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn push_text(out: &mut Vec<EventKind>, text: Option<&str>, thinking: bool) {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return;
    };
    let text = text.to_string();
    out.push(if thinking {
        EventKind::Thinking { text }
    } else {
        EventKind::Message { text }
    });
}

/// Mais imagens guardadas de uma saída de ferramenta; as outras viram uma nota no texto.
pub const MAX_TOOL_IMAGES: usize = 8;

/// Conteúdo de ferramenta pode vir como string, lista de blocos `{type:text}` ou JSON qualquer. Os blocos de
/// imagem saem do texto e voltam à parte, com os bytes ([`tool_image`]); passando de [`MAX_TOOL_IMAGES`], a
/// sobra vira uma nota no texto, nunca o base64.
pub(crate) fn tool_content(v: &Value) -> (String, Vec<ToolImage>) {
    let mut images = Vec::new();
    let mut dropped = 0;
    let mut text = content_text(v, &mut |image| {
        if images.len() < MAX_TOOL_IMAGES { images.push(image) } else { dropped += 1 }
    });
    if dropped > 0 {
        if !text.is_empty() { text.push('\n'); }
        text.push_str(&format!("[{dropped} imagem(ns) a mais não guardada(s)]"));
    }
    (text, images)
}

fn content_text(v: &Value, image: &mut dyn FnMut(ToolImage)) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(|i| match (i["text"].as_str(), tool_image(i)) {
                (Some(t), _) => Some(t.to_string()),
                (None, Some(found)) => {
                    image(found);
                    None
                }
                (None, None) => Some(i.to_string()),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(_) => match v["content"] {
            Value::Null => v.to_string(),
            ref inner => content_text(inner, image),
        },
        other => other.to_string(),
    }
}

/// Um bloco de imagem em base64: o do Claude Code (`{type:image, source:{type:base64, media_type, data}}`) ou o
/// do MCP e do Oh My Pi (`{type:image, data, mimeType}`). O tipo dito aqui é só um palpite: quem grava confere
/// pelos bytes.
pub(crate) fn tool_image(block: &Value) -> Option<ToolImage> {
    if block["type"] != "image" {
        return None;
    }
    let (data, mime) = match &block["source"] {
        Value::Object(_) if block["source"]["type"] == "base64" => (&block["source"]["data"], &block["source"]["media_type"]),
        Value::Null => (&block["data"], &block["mimeType"]),
        _ => return None,
    };
    let data = data.as_str().filter(|d| !d.is_empty())?;
    Some(ToolImage { name: String::new(), mime: mime.as_str().unwrap_or_default().to_owned(), data: Some(data.to_owned()), source_path: None })
}

/// A saída que fica guardada e, se foi cortada, quantos caracteres ela tinha.
pub(crate) fn truncate(s: &str) -> (String, Option<u64>) {
    truncate_at(s, tool_output_chars())
}

/// [`truncate`] com outro teto.
pub(crate) fn truncate_at(s: &str, limit: usize) -> (String, Option<u64>) {
    let total = s.chars().count();
    if total <= limit {
        return (s.to_string(), None);
    }
    let cut: String = s.chars().take(limit).collect();
    (format!("{cut}\n… [saída truncada]"), Some(total as u64))
}

/// O texto do arquivo, numa chamada que escreve um arquivo inteiro. `None` em todas as outras: a edição (o diff da conversa sai
/// dela), a ferramenta de um plugin ou MCP (a interface dela recebe a entrada inteira) e, no Oh My Pi, o `write` num endereço
/// (`agent://` é uma mensagem a outro agent, `xd://` chama uma ferramenta).
fn written_content<'a>(name: &str, input: &'a mut Value) -> Option<&'a mut String> {
    let key = match name {
        "Write" => "content",
        "write" if !input["path"].as_str()?.contains("://") => "content",
        "write_file" => "Content",
        _ => return None,
    };
    match input.get_mut(key) {
        Some(Value::String(content)) => Some(content),
        _ => None,
    }
}

/// Deixa no máximo `limit` caracteres do arquivo que a chamada escreveu. Devolve quanto ele tinha, se cortou. Só a retenção
/// (`store/history.rs`) chama: na gravação, o arquivo fica inteiro (ADR 0120).
pub(crate) fn cut_written(name: &str, input: &mut Value, limit: usize) -> Option<ContentSize> {
    let content = written_content(name, input)?;
    let (end, _) = content.char_indices().nth(limit)?;
    let full = ContentSize {
        chars: content.chars().count() as u64,
        lines: content.strip_suffix('\n').unwrap_or(content).split('\n').count() as u64,
    };
    content.truncate(end);
    Some(full)
}

/// O diff do `Write` do Claude Code, igual no stream e no histórico.
pub(crate) use claude::write_patch as claude_write_patch;

/// O resultado de uma ferramenta, com o texto já cortado.
fn tool_result(id: Option<String>, output: &str, is_error: bool, parent: Option<String>, images: Vec<ToolImage>) -> EventKind {
    let (output, full_chars) = truncate(output);
    EventKind::ToolResult { id, output, is_error, full_chars, parent, images, patch: None }
}

/// O resultado de uma ferramenta a partir do conteúdo que a CLI mandou, com as imagens à parte.
fn tool_result_of(id: Option<String>, content: &Value, is_error: bool, parent: Option<String>) -> EventKind {
    let (output, images) = tool_content(content);
    tool_result(id, &output, is_error, parent, images)
}

#[cfg(test)]
#[path = "tests.rs"]
mod adapter_tests;
