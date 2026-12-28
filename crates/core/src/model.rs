use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// CLI de agent que o orquestrador sabe dirigir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    ClaudeCode,
    Codex,
    Omp,
    /// Google Antigravity (CLI `agy`).
    Agy,
}

impl AgentKind {
    pub const ALL: [AgentKind; 4] = [AgentKind::ClaudeCode, AgentKind::Codex, AgentKind::Omp, AgentKind::Agy];

    pub fn as_str(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude_code",
            AgentKind::Codex => "codex",
            AgentKind::Omp => "omp",
            AgentKind::Agy => "agy",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude Code",
            AgentKind::Codex => "Codex",
            AgentKind::Omp => "Oh My Pi",
            AgentKind::Agy => "Antigravity",
        }
    }

    pub fn binary(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude",
            AgentKind::Codex => "codex",
            AgentKind::Omp => "omp",
            AgentKind::Agy => "agy",
        }
    }
}

impl std::str::FromStr for AgentKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "claude_code" | "claude-code" | "claude" => Ok(AgentKind::ClaudeCode),
            "codex" => Ok(AgentKind::Codex),
            "omp" | "oh-my-pi" => Ok(AgentKind::Omp),
            "agy" | "antigravity" => Ok(AgentKind::Agy),
            other => Err(format!("agent desconhecido: {other} (use claude, codex, omp ou agy)")),
        }
    }
}

/// Quanto o agent pode agir sozinho (ADR 0050). Cada adapter traduz para as flags da sua CLI. A ordem das variantes
/// é a do poder: uma subtarefa nunca passa da autonomia de quem a delegou.
///
/// `edit` e `ask` existiram até a ADR 0050 e seguem aceitos na leitura (bancos, bundles, manifestos e clientes
/// antigos) como `full`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum Autonomy {
    /// Só lê e planeja; não altera arquivos nem roda comandos.
    ReadOnly,
    /// Edita, roda comandos e usa a rede, sem sandbox nem aprovações.
    #[default]
    #[serde(alias = "edit", alias = "ask")]
    Full,
}

impl Autonomy {
    pub fn as_str(self) -> &'static str {
        match self {
            Autonomy::ReadOnly => "read_only",
            Autonomy::Full => "full",
        }
    }
}

impl std::str::FromStr for Autonomy {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().replace('-', "_").as_str() {
            "read_only" | "readonly" | "ro" => Ok(Autonomy::ReadOnly),
            "full" | "edit" | "ask" => Ok(Autonomy::Full),
            other => Err(format!("autonomia desconhecida: {other} (use read-only ou full)")),
        }
    }
}

/// Um nível de esforço é uma palavra curta (`low`, `xhigh`); qualquer outra coisa é recusada.
pub fn valid_effort(effort: &str) -> bool {
    !effort.is_empty()
        && effort.len() <= 32
        && effort.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A leitura aceita os campos antigos ([`crate::legacy_tools`]); a escrita é a derivada.
macro_rules! reads_legacy_tools {
    ($type:ident) => {
        impl<'de> Deserialize<'de> for $type {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                crate::legacy_tools::read(deserializer, |inner| $type::deserialize(inner), |out: &mut $type| &mut out.plugin_tools)
            }
        }

        impl Serialize for $type {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                $type::serialize(self, serializer)
            }
        }
    };
}

/// O que foi delegado: qual agent, com qual papel, fazendo o quê, onde.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(remote = "Self")]
pub struct TaskSpec {
    pub agent: AgentKind,
    pub prompt: String,
    pub cwd: String,
    /// Função atribuída ao agent (ex.: "revisor", "implementador").
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    /// Esforço de raciocínio (`low`, `high`...). No envio, como em `model`: ausente, o daemon escolhe
    /// ([`crate::run_choice`]); texto vazio é o padrão da CLI. Gravado, `None` é o padrão da CLI.
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub autonomy: Autonomy,
    /// Roda numa worktree e branch próprias do repositório, em vez da pasta do projeto.
    #[serde(default)]
    pub isolated: bool,
    /// Issue ou work item de onde a tarefa saiu.
    #[serde(default)]
    pub source: Option<WorkItemRef>,
    /// Outros itens de referência (até [`MAX_RELATED`]). Só `source` recebe o comentário e conta nas listas por
    /// item; subtarefas e revisão não herdam estes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<WorkItemRef>>")]
    pub related: Vec<WorkItemRef>,
    /// Preset de onde a tarefa saiu. No envio, o daemon copia dele `role` (o nome),
    /// `instructions` e `delegates_to`: a tarefa não muda se o preset for editado.
    #[serde(default)]
    pub preset_id: Option<Uuid>,
    /// Instruções de sistema do preset.
    #[serde(default)]
    pub instructions: Option<String>,
    /// Presets para os quais a tarefa pode delegar. `None`: livre (qualquer agent ou preset);
    /// lista vazia: não delega.
    #[serde(default)]
    pub delegates_to: Option<Vec<Uuid>>,
    /// Só começa quando esta outra tarefa terminar com sucesso; se ela falhar ou for cancelada,
    /// esta é cancelada sem rodar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Uuid>,
    /// Agendada: espera na fila até este horário.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_at: Option<DateTime<Utc>>,
    /// Com `start_at`: ao começar, já agenda a próxima para o mesmo horário do dia seguinte.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat_daily: bool,
    /// Quantas vezes ainda reenviar sozinha se falhar (até 3); cada reenvio leva um a menos.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub auto_retry: u8,
    /// Preset que revisa o diff da worktree quando a tarefa conclui (vira uma subtarefa na mesma worktree).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_with: Option<Uuid>,
    /// Revisa a worktree desta tarefa: roda na pasta dela e recebe a ferramenta `changes`,
    /// que devolve o diff. Só vale para a própria tarefa mãe ou uma irmã (`Manager::submit_inner_with`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_of: Option<Uuid>,
    /// Critérios de aceite: vão para as instruções do agent e para a revisão automática.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub criteria: Vec<String>,
    /// Tempo máximo de cada turno, em segundos: passado, a CLI é encerrada e a tarefa falha.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u32>,
    /// Conversa solta: fica fora das listas e das contagens, a menos que o filtro
    /// peça (`TaskFilter.chat`). [`crate::Manager::promote_chat`] a transforma em tarefa comum.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chat: bool,
    /// De onde veio o chat (só vale com `chat`): as listas de conversas do usuário mostram só as do painel.
    #[serde(default, skip_serializing_if = "ChatKind::is_panel")]
    pub chat_kind: ChatKind,
    /// Servidores MCP HTTP cujas ferramentas o daemon repassa à tarefa (`<nome>__<ferramenta>`).
    /// Vem do preset ([`Preset::mcp_servers`]); sem preset, a lista não pode levar `token_env`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<McpServerRef>,
    /// Plugins (ids) cujas ferramentas o daemon repassa à tarefa (`<plugin>__<ferramenta>`). Vem só do
    /// preset ([`Preset::plugin_tools`]): sem preset, a lista precisa vir vazia.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_tools: Vec<String>,
    /// Conexões (servidores MCP do usuário) cujas ferramentas o daemon repassa à tarefa, pelo nome
    /// ([`crate::connections`]). No envio, `None` vira a lista resolvida das camadas (toda tarefa, projeto,
    /// preset); uma lista vinda no envio vale como está (o Delegar liga e desliga). A definição de cada
    /// conexão vem do registro na hora da chamada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connections: Option<Vec<String>>,
    /// Skills da biblioteca do daemon entregues à tarefa ([`crate::skills`]); mesma regra de `connections`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<String>>,
    /// Conta do Claude Code que roda a tarefa: o nome da pasta de configuração (`claude-work` para
    /// `~/.claude-work`, ver [`crate::sessions::claude_account`]). Sem ela no envio, o daemon escolhe
    /// ([`crate::run_choice`]) e grava o nome; só tarefa antiga fica sem, e roda na conta principal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// De onde saíram o modelo, o esforço e a conta. Só o daemon grava; o que vier no envio é ignorado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub chosen_by: Option<crate::run_choice::ChosenBy>,
    // Pastas adicionais do espaço, sempre recalculadas pelo daemon no envio.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<String>>")]
    pub shared_dirs: Vec<String>,
    /// O agent aprende a montar painéis na resposta (ADR 0066). Decidido pelo daemon no envio, pela opção das configurações:
    /// mudá-la não mexe nas tarefas que já existem.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub panels: bool,
}

reads_legacy_tools!(TaskSpec);

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// Rosto de um preset ou de um bot. Sem avatar, o app sorteia uma arte pelo nome (sempre a mesma).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Avatar {
    /// Arte embutida no app (`app/src/assets/avatars/<id>.svg`).
    Art { id: String },
    /// Ícone do lucide da lista curada do app, com uma cor da paleta (`blue`, `green`, ...).
    Icon { icon: String, color: String },
    /// Imagem enviada pelo usuário, guardada pelo daemon em `<dados>/avatars/<id>.<ext>`.
    Image { id: Uuid },
}

impl Avatar {
    /// Confere os nomes: arte, ícone e cor são `[a-z0-9-]{1,32}`. Não confere se a arte ou o ícone
    /// existem no app (uma versão nova pode trazer outros; o app cai na arte padrão), nem se a imagem
    /// ainda está guardada (o daemon responde 404 e o app mostra a arte padrão).
    pub fn validate(&self) -> Result<(), String> {
        fn slug(what: &str, s: &str) -> Result<(), String> {
            let ok = (1..=32).contains(&s.len())
                && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            if ok {
                Ok(())
            } else {
                Err(format!("{what} de avatar inválido: {s:?} (use de 1 a 32 letras minúsculas, números ou -)"))
            }
        }
        match self {
            Avatar::Art { id } => slug("arte", id),
            Avatar::Icon { icon, color } => slug("ícone", icon).and_then(|()| slug("cor", color)),
            Avatar::Image { .. } => Ok(()),
        }
    }
}

/// Agent pré-configurado: um papel com CLI, modelo, autonomia e instruções, usado ao delegar
/// pelo app, pela CLI ou por outro agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(remote = "Self")]
pub struct Preset {
    pub id: Uuid,
    /// Único, sem diferenciar maiúsculas. É por ele que agents e a CLI escolhem o preset.
    pub name: String,
    /// Quando usar: é o que um agent orquestrador lê para escolher.
    #[serde(default)]
    pub description: String,
    pub agent: AgentKind,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub autonomy: Autonomy,
    /// Roda numa worktree própria quando a pasta for um repositório git.
    #[serde(default)]
    pub isolated: bool,
    #[serde(default)]
    pub instructions: String,
    /// Presets que este pode chamar. Vazio: não delega.
    #[serde(default)]
    pub delegates_to: Vec<Uuid>,
    /// Servidores MCP HTTP das tarefas do preset (ver [`TaskSpec::mcp_servers`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<McpServerRef>,
    /// Plugins (ids) que oferecem ferramentas às tarefas do preset (ver [`TaskSpec::plugin_tools`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_tools: Vec<String>,
    /// Conexões das tarefas do preset, pelo nome (ver [`TaskSpec::connections`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<String>,
    /// Skills das tarefas do preset (ver [`TaskSpec::skills`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// Preset que veio pronto com o agent-vision: a chave dele em [`crate::presets::BUILTIN`]. É por ela
    /// que uma versão nova do app o atualiza; editar o preset não tira a marca, duplicar não a copia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builtin: Option<String>,
    /// Rosto do preset nas listas. Vazio: o app sorteia uma arte pelo nome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<Avatar>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

reads_legacy_tools!(Preset);

/// O que o usuário edita num preset; o daemon cuida de id e datas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(remote = "Self")]
pub struct PresetInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub agent: AgentKind,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub autonomy: Autonomy,
    #[serde(default)]
    pub isolated: bool,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub delegates_to: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<McpServerRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugin_tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<Avatar>,
}

reads_legacy_tools!(PresetInput);

/// Quantos plugins um preset pode listar em `plugin_tools`.
pub const MAX_PLUGIN_TOOLS: usize = 8;

/// `id` de plugin: `^[a-z][a-z0-9-]{1,31}$` (o mesmo do manifesto, no daemon).
pub fn valid_plugin_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && (2..=32).contains(&id.len())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Confere e normaliza a lista `plugin_tools` de um preset: ids válidos, sem repetir, até
/// [`MAX_PLUGIN_TOOLS`]. Não confere se o plugin está instalado: o daemon ignora o que não estiver
/// ligado na hora de montar as ferramentas.
pub fn validate_plugin_tools(ids: &[String]) -> Result<Vec<String>, String> {
    if ids.len() > MAX_PLUGIN_TOOLS {
        return Err(format!("um preset aceita até {MAX_PLUGIN_TOOLS} plugins com ferramentas"));
    }
    let mut out: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        let id = id.trim().to_owned();
        if !valid_plugin_id(&id) {
            return Err(format!("id de plugin inválido: {id:?} (use de 2 a 32 letras minúsculas, números ou -, começando por letra)"));
        }
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

/// Um servidor MCP HTTP (Streamable HTTP) que o daemon consulta em nome das tarefas do preset. As
/// ferramentas dele chegam ao agent pelo MCP do daemon, com o nome `<name>__<ferramenta>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct McpServerRef {
    /// Prefixo das ferramentas: `[a-z0-9_-]`, até 32 caracteres, sem `__`.
    pub name: String,
    /// `https://`, ou `http://` só em localhost, 127.0.0.1 ou [::1].
    pub url: String,
    /// NOME da variável de ambiente do daemon com o token (vai como `Authorization: Bearer`), lida a
    /// cada pedido. O valor nunca é guardado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_env: Option<String>,
}

/// Quantos servidores MCP um preset pode listar.
pub const MAX_MCP_SERVERS: usize = 8;

/// Nomes que não podem virar prefixo: o servidor do daemon nas CLIs e as fontes embutidas.
const RESERVED_MCP_NAMES: &[&str] = &["agent_vision", "agent-vision", "av", "code_index", "code-index", "orchestration"];

/// Confere e normaliza a lista de servidores MCP de um preset ou tarefa.
pub fn validate_mcp_servers(servers: &[McpServerRef]) -> Result<Vec<McpServerRef>, String> {
    if servers.len() > MAX_MCP_SERVERS {
        return Err(format!("um preset aceita até {MAX_MCP_SERVERS} servidores MCP"));
    }
    let mut out: Vec<McpServerRef> = Vec::with_capacity(servers.len());
    for server in servers {
        let name = server.name.trim().to_owned();
        if !valid_mcp_server_name(&name) {
            return Err(format!(
                "nome de servidor MCP inválido: {name:?} (use de 1 a 32 letras minúsculas, números, - ou _, sem __)"
            ));
        }
        if RESERVED_MCP_NAMES.contains(&name.as_str()) {
            return Err(format!("o nome {name} é reservado"));
        }
        if out.iter().any(|s| s.name == name) {
            return Err(format!("dois servidores MCP com o nome {name}"));
        }
        let url = mcp_server_url(&server.url).map_err(|e| format!("servidor {name}: {e}"))?;
        let token_env = server.token_env.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
        if let Some(var) = &token_env
            && !valid_env_name(var)
        {
            return Err(format!(
                "servidor {name}: {var:?} não é nome de variável de ambiente (use A-Z, 0-9 e _, começando por letra)"
            ));
        }
        out.push(McpServerRef { name, url, token_env });
    }
    Ok(out)
}

/// `^[a-z0-9_-]{1,32}$`, sem `__` (o separador entre servidor e ferramenta).
pub fn valid_mcp_server_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && !name.contains("__")
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// `^[A-Z][A-Z0-9_]{0,63}$`.
pub fn valid_env_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_uppercase()
        && bytes.iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_')
}

/// URL `http(s)` sem usuário, `?` nem `#`, sem a barra do fim. `what` entra na mensagem de erro.
pub fn normalize_http_url(raw: &str, what: &str) -> Result<String, String> {
    let url = raw.trim().trim_end_matches('/');
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .ok_or_else(|| format!("a URL {what} precisa começar com http:// ou https://"))?;
    if rest.is_empty()
        || url.len() > 2048
        || rest.contains(['?', '#', '@', '\\'])
        || rest.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(format!("a URL {what} não pode levar usuário, token, ?parâmetros nem #fragmento"));
    }
    Ok(url.to_owned())
}

/// O host da URL é desta máquina: `localhost` ou um IP de loopback (`127.0.0.0/8`, `::1`).
pub fn is_loopback_url(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// URL de um servidor MCP: `https://`, ou `http://` só em loopback (o token não trafega sem TLS).
pub fn mcp_server_url(raw: &str) -> Result<String, String> {
    let url = normalize_http_url(raw, "do servidor MCP")?;
    if url[..5].eq_ignore_ascii_case("http:") && !is_loopback_url(&url) {
        return Err("http:// só vale para localhost, 127.0.0.1 ou [::1]; use https://".into());
    }
    Ok(url)
}

/// Modelo de tarefa: um envio que se repete (prompt, agent ou preset, projeto e opções), salvo
/// para rodar de novo com um clique.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskTemplate {
    pub id: Uuid,
    /// Inclui o nome, único sem diferenciar maiúsculas.
    #[serde(flatten)]
    pub input: TemplateInput,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// O que o usuário edita num modelo de tarefa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TemplateInput {
    #[serde(default)]
    pub name: String,
    pub agent: AgentKind,
    pub prompt: String,
    /// Projeto padrão; rodar o modelo pode escolher outro.
    #[serde(default)]
    pub project_id: Option<Uuid>,
    #[serde(default)]
    pub preset_id: Option<Uuid>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub autonomy: Autonomy,
    #[serde(default)]
    pub isolated: bool,
}

/// Configuração de execução de um projeto (a janela Serviços): um comando que o daemon roda num
/// PTY, como dono do processo. Só a configuração fica no banco; o estado de execução é do daemon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ServiceConfig {
    pub id: Uuid,
    pub project_id: Uuid,
    /// Inclui o nome, único no projeto sem diferenciar maiúsculas.
    #[serde(flatten)]
    pub input: ServiceInput,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// O que o usuário edita num serviço. O projeto vem da rota e não muda depois.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ServiceInput {
    #[serde(default)]
    pub name: String,
    /// Comando de shell, rodado por `$SHELL -lc`.
    #[serde(default)]
    pub command: String,
    /// Pasta de trabalho relativa à do projeto; vazia é a raiz do projeto.
    #[serde(default)]
    pub cwd: String,
    /// Variáveis de ambiente (nome → valor); valem sobre as de `env_file`.
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
    /// Arquivo `.env` relativo à pasta do projeto.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_file: Option<String>,
    /// Endereço de saúde, só em host local (`localhost`, `127.0.0.1`, `[::1]`): com ele, o daemon
    /// consulta em intervalo e o serviço fica `ready` enquanto a resposta for 2xx.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_url: Option<String>,
    /// Preparação antes do comando ("Before launch" do IntelliJ), como `mvn -q generate-sources`.
    /// Ausente nas linhas gravadas antes dela existir.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepare: Option<ServicePrepare>,
    // Variável do processo → nome no cofre. Só o cadastro explícito aceita esses vínculos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_env: Option<std::collections::BTreeMap<String, String>>,
}

/// Comando de preparação de um serviço: roda antes do principal, no mesmo PTY e com o mesmo
/// ambiente; se falhar, o principal não roda.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ServicePrepare {
    /// Comando de shell, rodado por `$SHELL -lc`.
    #[serde(default)]
    pub command: String,
    /// Pasta relativa à do projeto (vazia é a raiz), com as mesmas regras do `cwd` do serviço.
    #[serde(default)]
    pub cwd: String,
    /// Roda a cada start (padrão). Desligado, só roda enquanto não houver uma preparação bem-sucedida
    /// do mesmo comando e pasta desde que o daemon subiu (ou pelo `POST /services/{id}/prepare`).
    #[serde(default = "default_true")]
    pub every_start: bool,
}

fn default_true() -> bool {
    true
}

/// Quantos itens de referência uma tarefa guarda.
pub const MAX_RELATED: usize = 10;

/// Os itens de referência sem repetição e sem o de origem, até [`MAX_RELATED`].
pub fn normalize_related(source: Option<&WorkItemRef>, items: Vec<WorkItemRef>) -> Result<Vec<WorkItemRef>, String> {
    let mut out: Vec<WorkItemRef> = Vec::new();
    for item in items {
        if !source.into_iter().chain(&out).any(|other| other.same_item(&item)) {
            out.push(item);
        }
    }
    if out.len() > MAX_RELATED {
        return Err(format!("uma tarefa guarda até {MAX_RELATED} itens de referência"));
    }
    Ok(out)
}

impl WorkItemRef {
    pub fn same_item(&self, other: &WorkItemRef) -> bool {
        self.provider == other.provider && self.id == other.id
    }
}

/// Referência a um item de trabalho externo (issue do GitHub, work item do Azure DevOps).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemRef {
    pub provider: crate::integrations::ProviderId,
    pub id: String,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WorktreeState {
    /// A pasta e a branch existem; dá para revisar, mesclar ou descartar.
    Active,
    Merged,
    Discarded,
}

/// Cópia de trabalho isolada de uma tarefa (`git worktree` numa branch `av/…`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskWorktree {
    /// Raiz do repositório de origem.
    pub repo: String,
    /// Nome da worktree no repositório de origem.
    pub name: String,
    /// Raiz da worktree.
    pub path: String,
    /// Pasta dentro da worktree equivalente ao `cwd` da tarefa; é onde o agent roda.
    pub dir: String,
    pub branch: String,
    /// Commit em que a worktree nasceu. A branch pode ter passado a partir de outro (`git reset`, rebase): quem compara
    /// ou publica usa `git::start_point`.
    pub base: String,
    /// O ponto de partida conferido no começo do último turno e, mesclada, o que valia ao mesclar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub start: Option<String>,
    /// Mesclada sem que desse para saber de onde ela partia: o diff continua sem resposta.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub start_unknown: bool,
    /// Onde o HEAD estava e de onde a branch partia, conferidos no começo e no fim de cada turno (`git::mark_start`). O
    /// último é o ponto mais recente; os de antes, o fim de cada linha de histórico que a branch deixou.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trail: Vec<StartMark>,
    /// Os commits que o pull request da tarefa já teve. O publicado pela API não descende do trabalho da worktree, mas é o
    /// mesmo trabalho: a branch que o contém não serve de ponto de partida ([`Task::note_pull`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub published: Vec<String>,
    /// Commit com o trabalho da tarefa, gravado ao mesclar.
    #[serde(default)]
    pub commit: Option<String>,
    /// Árvore da worktree no início do turno mais recente, para alternar entre diff acumulado e diff do último turno.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_base_tree: Option<String>,
    pub state: WorktreeState,
    /// A worktree foi mesclada ou descartada, mas a pasta ou a branch não saiu (no Windows, um processo ainda
    /// está na pasta). O daemon tenta de novo até conseguir.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cleanup_pending: bool,
}

/// Um ponto do histórico de uma worktree em que a base dela foi conferida (`TaskWorktree.trail`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct StartMark {
    pub head: String,
    pub start: String,
    /// O commit de partida foi reescrito pela tarefa e saiu do histórico.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rewritten: bool,
    /// Quando, em segundos.
    pub at: i64,
}

/// O pull request de uma tarefa isolada: o trabalho da worktree publicado no provedor do repositório (ADR 0038).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskPull {
    pub url: String,
    pub number: u32,
    #[serde(default = "crate::providers::legacy::provider")]
    pub provider: crate::integrations::ProviderId,
    #[serde(default = "crate::providers::legacy::host")]
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub branch: String,
    /// O commit no vínculo ou na última publicação. Atualizar só move o branch se ele ainda estiver aqui.
    pub commit: String,
    /// O ponto de partida da worktree na última publicação. `None` no PR só vinculado e nos publicados antes de ele ser
    /// guardado, que partiram do commit em que a worktree nasceu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub base: Option<String>,
    #[serde(default)]
    pub state: crate::bots::PublishedState,
    /// Os checks do último commit, na última consulta; `None` antes da primeira.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub checks: Option<PullChecks>,
    /// O que falta para mesclar, na última consulta. Só se o provedor diz, como o tamanho.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub standing: Option<PullStanding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size: Option<PullSize>,
    /// O título no serviço, na última consulta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    pub published_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub checked_at: Option<DateTime<Utc>>,
    /// O resumo do título e da descrição que saíram daqui por último (`task_pull::fingerprint`): diferente do que está no
    /// serviço, alguém os editou lá. `None` no PR só vinculado e nos publicados antes de ele ser guardado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    // Até a primeira publicação pelo daemon, o commit vinculado precisa estar na worktree.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub linked: bool,
}

/// Os checks de um PR, contados, e os que falharam.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullChecks {
    pub passed: u32,
    pub failed: u32,
    pub pending: u32,
    /// Os que falharam, até [`crate::task_pull::MAX_FAILING`].
    #[serde(default)]
    pub failing: Vec<PullCheck>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullCheck {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url: Option<String>,
}

/// Se um PR aberto pode ser mesclado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PullMerge {
    /// Nada impede: nem conflito, nem check, nem revisão.
    Ready,
    /// Conflito com a branch de destino.
    Conflict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PullReview {
    Approved,
    ChangesRequested,
    /// O repositório exige uma revisão que ainda falta.
    Required,
    /// Ninguém revisou, e o repositório não exige.
    NotReviewed,
}

/// O tamanho da mudança de um PR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullSize {
    pub additions: u32,
    pub deletions: u32,
    pub files: u32,
}

/// O que falta para um PR ser mesclado. `None` num campo: o provedor não disse.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PullStanding {
    #[serde(default)]
    pub draft: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub merge: Option<PullMerge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub review: Option<PullReview>,
}

/// Estado do trabalho da tarefa, e não só da CLI dela: o turno pode ter acabado e o trabalho não.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Queued,
    Running,
    /// O turno acabou bem e há entregas de subtarefas em aberto.
    Waiting,
    /// Há entrega de subtarefa retida.
    Blocked,
    /// Terminou bem e a worktree própria continua aberta, à espera de mesclar ou descartar.
    Review,
    /// Terminou bem e sem worktree própria aberta.
    Completed,
    Failed,
    Cancelled,
}

impl TaskStatus {
    /// A CLI está fechada: dá para mandar mensagem ou abrir o terminal da tarefa.
    pub fn is_idle(self) -> bool {
        !matches!(self, TaskStatus::Queued | TaskStatus::Running)
    }

    /// O trabalho acabou, bem ou mal.
    pub fn is_settled(self) -> bool {
        self.succeeded() || matches!(self, TaskStatus::Failed | TaskStatus::Cancelled)
    }

    /// O trabalho acabou bem, com ou sem worktree para revisar.
    pub fn succeeded(self) -> bool {
        matches!(self, TaskStatus::Review | TaskStatus::Completed)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Queued => "queued",
            TaskStatus::Running => "running",
            TaskStatus::Waiting => "waiting",
            TaskStatus::Blocked => "blocked",
            TaskStatus::Review => "review",
            TaskStatus::Completed => "completed",
            TaskStatus::Failed => "failed",
            TaskStatus::Cancelled => "cancelled",
        }
    }
}

impl std::str::FromStr for TaskStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "queued" => TaskStatus::Queued,
            "running" => TaskStatus::Running,
            "waiting" => TaskStatus::Waiting,
            "blocked" => TaskStatus::Blocked,
            "review" => TaskStatus::Review,
            "completed" => TaskStatus::Completed,
            "failed" => TaskStatus::Failed,
            "cancelled" => TaskStatus::Cancelled,
            other => return Err(format!("status desconhecido: {other}")),
        })
    }
}

/// Projeção de leitura do Início. Desserializada diretamente do JSON de uma tarefa,
/// sem carregar instruções, anexos, fila de mensagens ou histórico de consumo.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskSummary {
    pub id: Uuid,
    pub status: TaskStatus,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub session_id: Option<String>,
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cost_estimated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_equivalent_usd: Option<f64>,
    pub summary: Option<String>,
    pub retry_of: Option<Uuid>,
    #[serde(default)]
    pub worktree: Option<TaskWorktree>,
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureKind>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asking: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<WaitReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub retry: Option<ProviderRetry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<crate::questions::AgentQuestion>>")]
    pub questions: Vec<crate::questions::AgentQuestion>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub meta: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    pub agent: AgentKind,
    pub prompt: String,
    pub cwd: String,
    /// Conversa do Chat: o app abre a tela dela em `/chat`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chat: bool,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub source: Option<WorkItemRef>,
    #[serde(default)]
    pub preset_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Task {
    pub id: Uuid,
    #[serde(flatten)]
    pub spec: TaskSpec,
    pub status: TaskStatus,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub exit_code: Option<i32>,
    /// Id de sessão/thread reportado pela CLI (permite retomar depois).
    pub session_id: Option<String>,
    pub cost_usd: Option<f64>,
    /// `cost_usd` (ou parte dele) foi calculado pelos tokens, porque a CLI não informa custo.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cost_estimated: bool,
    /// Quanto os turnos feitos num plano por assinatura custariam pela API. Não entra em `cost_usd`,
    /// mas entra no consumo total (ver [`Task::consumed_usd`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_equivalent_usd: Option<f64>,
    /// Modelo que a CLI informou ter usado no último turno (pode diferir de `spec.model`, que fica
    /// vazio quando vale o padrão da CLI).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_used: Option<String>,
    /// Última mensagem final do agent ou motivo da falha.
    pub summary: Option<String>,
    /// Tarefa de origem quando esta é um reenvio.
    pub retry_of: Option<Uuid>,
    /// Quantas instruções a tarefa já recebeu (a inicial conta como 1).
    #[serde(default = "one")]
    pub turns: u32,
    #[serde(default)]
    pub worktree: Option<TaskWorktree>,
    /// O pull request aberto com o trabalho da worktree (ADR 0038). Gravado pela publicação, com o resto do
    /// andamento.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pull: Option<TaskPull>,
    /// Tarefa que delegou esta pelas ferramentas de orquestração. `None` nas do usuário.
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    /// Tarefa do usuário no topo da árvore. `None` quando esta é a própria raiz.
    #[serde(default)]
    pub root_id: Option<Uuid>,
    /// Tokens somados dos turnos, quando a CLI informa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<TokenUsage>,
    /// Tokens e custo informado pela CLI por modelo, somados dos turnos. Guardam o que entrou no
    /// cálculo de `cost_usd`/`api_equivalent_usd` (ver [`crate::cost`]). Vazio nas tarefas antigas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub usage_by_model: Vec<ModelUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub context: Option<ContextUse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub meter: Option<SessionMeter>,
    /// O provedor do modelo falhou e a CLI está tentando de novo. Some quando o trabalho continua ou o turno acaba.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub retry: Option<ProviderRetry>,
    /// Interrompida porque o daemon parou com ela rodando; dá para continuar a sessão.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub interrupted: bool,
    /// Causa provável da falha, lida nas mensagens de erro da CLI (para sugerir o que fazer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureKind>,
    /// O turno terminou bem com uma pergunta ([`asks_question`]), que é o `summary`, ou com alguma de `questions` aberta: o
    /// trabalho não acabou. O texto sai de [`Task::asked`].
    /// Gravada no fim do turno que rodou a CLI e limpa no começo do próximo (ADR 0026).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asking: bool,
    /// Por que uma tarefa na fila ainda não começou. Some quando ela começa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<WaitReason>,
    /// Fixada pelo usuário: aparece primeiro na lateral.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// Anotações do usuário sobre a tarefa (decisões, o que falta). Não vão para o agent.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Etiquetas livres do usuário ("bug", "sprint-12"), já normalizadas por [`normalize_labels`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// Metadados de quem automatiza (cliente da API, plugin), com namespace na chave
    /// (`workflow.step`); limites em [`validate_meta`]. Campo do usuário: o andamento não o apaga, o
    /// reenvio copia e as subtarefas não herdam.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub meta: std::collections::BTreeMap<String, String>,
    /// Referência do cliente no envio ([`valid_client_ref`]): enviar de novo com a mesma devolve esta
    /// tarefa em vez de criar outra. Única entre as tarefas; reenvio, repetição, revisão e subtarefas
    /// não copiam.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ref: Option<String>,
    /// Nome dado pelo usuário (no lugar da primeira linha do pedido). Campo do usuário.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// Mensagens do usuário esperando o turno atual acabar; saem uma por turno, na ordem. Campo do
    /// usuário: só [`crate::Store::update_task`] grava.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<QueuedMessage>>")]
    pub queue: Vec<QueuedMessage>,
    /// As perguntas que o agent deixou para o usuário (`question_create`), da mais antiga para a mais nova. Gravadas só por
    /// [`crate::Store::update_task`], como a fila.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<crate::questions::AgentQuestion>>")]
    pub questions: Vec<crate::questions::AgentQuestion>,
    /// Os painéis que o usuário já respondeu, para o app os mostrar travados. Gravados só por [`crate::Store::update_task`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<crate::panels::PanelAnswer>>")]
    pub panel_answers: Vec<crate::panels::PanelAnswer>,
    /// Os pull requests e as issues ligados à conversa (ADR 0069), inclusive os que o usuário tirou. Gravados só por
    /// [`crate::Store::update_task`]. `github_links` é o nome antigo, de quando só o GitHub valia.
    #[serde(default, alias = "github_links", skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<crate::conversation_links::ConversationLink>>")]
    pub links: Vec<crate::conversation_links::ConversationLink>,
    /// Quando o usuário deu o assunto por encerrado; com o turno ainda aberto, o pedido de concluir no fim.
    /// Não muda `status` (ADR 0021). Campo do usuário: um turno novo, ou um fim que não seja `completed`,
    /// o limpa ([`Task::keeps_closed`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub closed_at: Option<DateTime<Utc>>,
    /// Quando o usuário comentou no item de origem por aqui; trocar a origem limpa. Campo do usuário.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub commented_at: Option<DateTime<Utc>>,
    /// O plano do agent que o usuário dispensou na conversa, pelo id que o app dá a ele (ADR 0030): um plano novo tem
    /// outro. Campo do usuário.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub dismissed_plan: Option<String>,
    /// Origem quando o diretório de execução pertence a outra worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub origin_dir: Option<String>,
    /// Sessão do terminal que delegou a tarefa (ADR 0020). Só o daemon grava; o reenvio não copia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub terminal: Option<TerminalOrigin>,
}

/// A sessão do terminal de onde uma tarefa saiu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TerminalOrigin {
    pub session: String,
    /// O nome que a CLI deu de si (`kiro-cli`, `gemini-cli`...): só informação, não identidade.
    pub client: String,
    pub project: Uuid,
}

/// O agent encerrou o turno com uma pergunta: a resposta começa por "Pergunta:" (ou "Question:"), mesmo em
/// negrito ou como título, ou traz uma linha dessas seguida das opções `A)` e `B)` (o modelo às vezes conta antes o que
/// já fez). É a convenção que o prompt de sistema ensina (`adapters::SUBTASK_GUIDE` e `adapters::USER_GUIDE`), e o app a
/// repete em `lib/asked-question.ts`.
pub fn asks_question(text: &str) -> bool {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    if lines.next().is_some_and(asks_line) {
        return true;
    }
    let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    lines.iter().enumerate().any(|(at, line)| {
        // A pergunta pode ocupar mais de uma linha antes das opções.
        asks_line(line) && lines[at + 1..].iter().take(4).zip(lines[at + 1..].iter().skip(1)).any(|(a, b)| is_option(a, 'A') && is_option(b, 'B'))
    })
}

fn asks_line(line: &str) -> bool {
    let start = line.trim_start().trim_start_matches(['#', '>', '*', '_', ' ']);
    let head: String = start.chars().take(9).collect::<String>().to_lowercase();
    head.starts_with("pergunta:") || head.starts_with("question:")
}

/// `A) texto`, também como item de lista ou em negrito.
fn is_option(line: &str, letter: char) -> bool {
    let start = line.trim_start_matches([' ', '\t', '-', '*', '•', '_']);
    start.strip_prefix(letter).is_some_and(|rest| rest.starts_with([')', '.', ':']))
}

impl Task {
    /// O que o agent espera saber do usuário, com o turno acabado: a pergunta aberta mais antiga ou o fim que é a pergunta.
    pub fn asked(&self) -> Option<&str> {
        let summary = self.summary.as_deref().filter(|s| asks_question(s));
        self.asking.then(|| summary.or_else(|| self.questions.iter().find(|q| q.is_open()).map(|q| q.text.as_str()))).flatten()
    }

    pub fn origin(&self) -> &str {
        self.origin_dir.as_deref().unwrap_or(&self.spec.cwd)
    }

    /// Se `closed_at` continua valendo quando o estado vai de `before` a `after`: voltar a trabalhar reabre,
    /// e o pedido feito durante o trabalho só vale se ele acabar em `completed`.
    pub fn keeps_closed(before: TaskStatus, after: TaskStatus) -> bool {
        if before.is_settled() {
            after.is_settled()
        } else {
            !after.is_settled() || after == TaskStatus::Completed
        }
    }

    /// Onde o agent roda: a worktree da tarefa, se houver, ou a pasta do projeto.
    pub fn run_dir(&self) -> &str {
        self.worktree.as_ref().map_or(&self.spec.cwd, |w| &w.dir)
    }

    /// Consumo da tarefa, somando gasto e equivalente em API dos turnos por assinatura.
    pub fn consumed_usd(&self) -> f64 {
        self.cost_usd.unwrap_or(0.0) + self.api_equivalent_usd.unwrap_or(0.0)
    }

    /// Guarda na worktree o commit atual do pull request, publicado ou vinculado. Também o de um PR aberto antes de
    /// `TaskWorktree.published` existir.
    pub(crate) fn note_pull(&mut self) {
        if let (Some(pull), Some(wt)) = (&self.pull, &mut self.worktree)
            && !wt.published.contains(&pull.commit)
        {
            wt.published.push(pull.commit.clone());
        }
    }

    /// A worktree da própria tarefa ainda está aberta (a de quem só revisa é de outra tarefa).
    pub fn has_open_worktree(&self) -> bool {
        self.worktree.as_ref().is_some_and(|w| w.state == WorktreeState::Active)
    }

    /// O estado que a tarefa grava ao terminar em `status`: quem terminou bem fica em revisão enquanto
    /// a worktree própria estiver aberta e conclui quando ela é mesclada ou descartada.
    pub fn settled_as(&self, status: TaskStatus) -> TaskStatus {
        match status {
            s if !s.succeeded() => s,
            _ if self.has_open_worktree() => TaskStatus::Review,
            _ => TaskStatus::Completed,
        }
    }

    /// Está na fila sem nunca ter aberto a CLI e, por ser agendada, subtarefa ou de um terminal, volta a esperar
    /// depois de um reinício.
    pub(crate) fn waits_again(&self) -> bool {
        self.status == TaskStatus::Queued
            && self.started_at.is_none()
            && (self.spec.start_at.is_some() || self.parent_id.is_some() || self.terminal.is_some())
    }

    /// Raiz da árvore de delegação a que a tarefa pertence.
    pub fn root(&self) -> Uuid {
        self.root_id.unwrap_or(self.id)
    }
}

fn one() -> u32 {
    1
}

/// Máximo de etiquetas por tarefa.
pub const MAX_LABELS: usize = 10;
/// Máximo de caracteres de uma etiqueta.
pub const MAX_LABEL_LEN: usize = 32;

/// Normaliza uma etiqueta: sem espaços nas pontas, minúsculas e espaços internos virando `-`.
/// `None` se sobrar vazia; erro se tiver caractere fora de letras, números, `-`, `_` e `.`
/// ou passar de [`MAX_LABEL_LEN`].
pub fn normalize_label(label: &str) -> Result<Option<String>, String> {
    let label = label.split_whitespace().collect::<Vec<_>>().join("-").to_lowercase();
    if label.is_empty() {
        return Ok(None);
    }
    if label.chars().count() > MAX_LABEL_LEN {
        return Err(format!("a etiqueta \"{label}\" passa de {MAX_LABEL_LEN} caracteres"));
    }
    if !label.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.')) {
        return Err(format!("a etiqueta \"{label}\" só pode ter letras, números, `-`, `_` e `.`"));
    }
    Ok(Some(label))
}

/// Normaliza a lista toda ([`normalize_label`]), sem repetir e mantendo a ordem, até [`MAX_LABELS`].
pub fn normalize_labels(labels: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for label in labels {
        if let Some(label) = normalize_label(label)?
            && !out.contains(&label)
        {
            out.push(label);
        }
    }
    if out.len() > MAX_LABELS {
        return Err(format!("no máximo {MAX_LABELS} etiquetas por tarefa"));
    }
    Ok(out)
}

/// Máximo de chaves em [`Task::meta`].
pub const MAX_META_KEYS: usize = 20;
/// Máximo de bytes de uma chave de [`Task::meta`].
pub const MAX_META_KEY_LEN: usize = 64;
/// Máximo de bytes de um valor de [`Task::meta`].
pub const MAX_META_VALUE_LEN: usize = 1024;
/// Máximo de bytes de [`Task::client_ref`].
pub const MAX_CLIENT_REF_LEN: usize = 128;

/// Chave de [`Task::meta`]: de 1 a [`MAX_META_KEY_LEN`] bytes, só `[a-z0-9._-]`, com um ponto que
/// separa o namespace do resto (`workflow.step`), nenhum dos dois vazio. A chave entra no caminho
/// JSON do filtro (`$.meta."<chave>"`), então esta regra também impede aspas ali.
pub fn validate_meta_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > MAX_META_KEY_LEN {
        return Err(format!("a chave de meta precisa ter de 1 a {MAX_META_KEY_LEN} bytes"));
    }
    if !key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')) {
        return Err(format!("a chave de meta \"{key}\" só pode ter a-z, 0-9, `.`, `_` e `-`"));
    }
    match key.split_once('.') {
        Some((namespace, rest)) if !namespace.is_empty() && !rest.is_empty() => Ok(()),
        _ => Err(format!("a chave de meta \"{key}\" precisa de um namespace separado por ponto (ex.: workflow.step)")),
    }
}

/// Namespace de uma chave de meta válida: o que vem antes do primeiro ponto.
pub fn meta_namespace(key: &str) -> &str {
    key.split_once('.').map_or(key, |(namespace, _)| namespace)
}

/// Valor de [`Task::meta`]: até [`MAX_META_VALUE_LEN`] bytes.
pub fn validate_meta_value(key: &str, value: &str) -> Result<(), String> {
    if value.len() > MAX_META_VALUE_LEN {
        return Err(format!("o valor de meta \"{key}\" passa de {MAX_META_VALUE_LEN} bytes"));
    }
    Ok(())
}

/// O mapa inteiro: até [`MAX_META_KEYS`] chaves, cada chave e valor dentro das regras.
pub fn validate_meta(meta: &std::collections::BTreeMap<String, String>) -> Result<(), String> {
    if meta.len() > MAX_META_KEYS {
        return Err(format!("no máximo {MAX_META_KEYS} chaves de meta por tarefa"));
    }
    for (key, value) in meta {
        validate_meta_key(key)?;
        validate_meta_value(key, value)?;
    }
    Ok(())
}

/// Prefixos de `client_ref` que só o daemon usa: as execuções dos bots (`bot:`), dos agendamentos
/// (`schedule:`), do trabalho contínuo (`continuous:`) e dos passos de workflow (`workflow-run:`). Quem envia pela API não pode ocupá-los antes (o envio idempotente devolveria a tarefa dele).
pub const RESERVED_CLIENT_REF_PREFIXES: [&str; 4] = ["bot:", "schedule:", "continuous:", "workflow-run:"];

/// O `client_ref` que veio de fora (rota, plugin, token com escopo): válido e sem prefixo reservado
/// ([`RESERVED_CLIENT_REF_PREFIXES`], sem diferenciar maiúsculas).
pub fn client_ref_from_api(client_ref: &str) -> Result<(), String> {
    valid_client_ref(client_ref)?;
    let lower = client_ref.to_ascii_lowercase();
    if let Some(prefix) = RESERVED_CLIENT_REF_PREFIXES.iter().find(|p| lower.starts_with(*p)) {
        return Err(format!("client_ref começando com `{prefix}` é reservado ao daemon"));
    }
    Ok(())
}

/// [`Task::client_ref`]: de 1 a [`MAX_CLIENT_REF_LEN`] bytes, só `[A-Za-z0-9._:-]`.
pub fn valid_client_ref(client_ref: &str) -> Result<(), String> {
    if client_ref.is_empty() || client_ref.len() > MAX_CLIENT_REF_LEN {
        return Err(format!("client_ref precisa ter de 1 a {MAX_CLIENT_REF_LEN} bytes"));
    }
    if !client_ref.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-')) {
        return Err("client_ref só pode ter letras sem acento, números, `.`, `_`, `:` e `-`".into());
    }
    Ok(())
}

/// O que mudou numa linha do feed durável ([`TaskChange`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum TaskChangeKind {
    /// A tarefa nasceu (`to_status` é o estado inicial).
    Created,
    /// Mudou de estado (`from_status` → `to_status`).
    Status,
    /// Foi apagada (`from_status` é o último estado).
    Deleted,
}

impl TaskChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskChangeKind::Created => "created",
            TaskChangeKind::Status => "status",
            TaskChangeKind::Deleted => "deleted",
        }
    }
}

impl std::str::FromStr for TaskChangeKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "created" => TaskChangeKind::Created,
            "status" => TaskChangeKind::Status,
            "deleted" => TaskChangeKind::Deleted,
            other => return Err(format!("tipo de mudança desconhecido: {other}")),
        })
    }
}

/// Uma linha do feed durável de mudanças das tarefas (tabela `task_changes`), gravada na mesma
/// transação que a tarefa. `seq` cresce sempre, na ordem em que as gravações aconteceram.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskChange {
    pub seq: u64,
    pub task_id: Uuid,
    pub kind: TaskChangeKind,
    pub from_status: Option<TaskStatus>,
    pub to_status: Option<TaskStatus>,
    pub at: DateTime<Utc>,
}

/// Uma página do feed ([`crate::Manager::changes`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskChanges {
    pub changes: Vec<TaskChange>,
    /// Cursor para o próximo pedido (`after`): o `seq` da última mudança devolvida, ou o mesmo
    /// cursor se não veio nada.
    pub next: u64,
    /// O cursor pedido ficou para trás da retenção (ou não é deste banco): mudanças se perderam, e o
    /// cliente precisa reler as listas antes de seguir pelo feed a partir de `next`.
    pub reset: bool,
}

/// Regra de etiqueta automática: a tarefa enviada pelo usuário ganha `label` quando todas as
/// condições presentes casam. O texto é comparado sem acento e sem maiúsculas; `project` é a
/// pasta de um projeto (vale para ela e as subpastas).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct LabelRule {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_contains: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentKind>,
}

/// Evento normalizado, independente da CLI que o produziu.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    Status {
        status: TaskStatus,
        /// Quem pediu o cancelamento. Ausente em `cancelled`: ninguém pediu (a tarefa anterior falhou, o plano parou).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        cancelled_by: Option<CancelledBy>,
    },
    /// O daemon caiu ou foi reiniciado com a tarefa em andamento. Gravado na subida seguinte, antes do `failed`.
    Interrupted,
    /// O modelo, o esforço ou a autonomia mudaram com esta mensagem. Vem antes dela.
    SettingsChanged {
        changes: Vec<SettingChange>,
    },
    /// A worktree da tarefa foi mesclada ou descartada.
    WorktreeClosed {
        state: WorktreeState,
        /// O commit que ficou na branch do projeto, numa mesclagem.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        commit: Option<String>,
    },
    /// A CLI resumiu a conversa para caber no contexto. Campo ausente: a CLI não disse.
    Compacted {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        trigger: Option<CompactTrigger>,
        /// Tokens da conversa antes e depois.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        before: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        after: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        duration_ms: Option<u64>,
    },
    /// Instrução enviada ao agent: a inicial ou uma continuação da conversa.
    UserMessage {
        text: String,
        /// Arquivos anexados à mensagem, guardados pelo daemon.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<Attachment>>")]
        attachments: Vec<Attachment>,
        /// O id com que a mensagem foi mandada à CLI na sessão viva: é por ele que dá para voltar a ela (ADR 0059).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        message_id: Option<String>,
    },
    /// A conversa voltou a antes da mensagem `to` (ADR 0059): ela e o que veio depois, até aqui, saíram do contexto do
    /// agent. Os eventos ficam no log.
    Rewound {
        #[ts(type = "number")]
        to: u64,
        /// Os arquivos que voltaram junto.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<String>>")]
        files: Vec<String>,
    },
    /// O turno foi aberto pelo daemon para entregar o resultado de subtarefas (ADR 0022).
    Delivery {
        items: Vec<DeliveryItem>,
    },
    /// O turno foi aberto pelo daemon para o agent corrigir um painel que ele montou com erro (ADR 0066). Vai no lugar do
    /// `UserMessage`.
    PanelRefused {
        problems: Vec<String>,
        /// Quais painéis da resposta anterior tinham erro (`panels::id`): o app os recolhe.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<String>>")]
        panels: Vec<String>,
        /// Qual correção esta é, desde a última mensagem, e quantas cabem.
        attempt: u32,
        max: u32,
    },
    /// A conversa passou para o terminal (`open`) ou voltou ao app: o que fica entre os dois veio de lá
    /// (ADR 0019).
    Terminal {
        open: bool,
    },
    /// A CLI abriu um turno sozinha, sem mensagem (ADR 0028): um comando em segundo plano acabou e ela voltou
    /// a falar. Vai no lugar do `UserMessage`.
    CliTurn {
        /// O aviso da tarefa em segundo plano que acabou, nas palavras da CLI.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        summary: Option<String>,
    },
    /// Aviso do daemon sobre o processo da sessão viva (ADR 0028): o turno rodou no modo por turno, ou um
    /// comando em segundo plano foi encerrado.
    Notice {
        text: String,
    },
    /// A CLI espera o usuário: uma pergunta do agent (ADR 0030) ou, em logs de antes da ADR 0050, a aprovação de uma ferramenta. A tarefa fica `running` com
    /// `waiting = permission` até o [`EventKind::PermissionDecision`] do mesmo `request_id`, que sempre vem.
    PermissionRequest {
        /// O id do pedido: é o que `POST /api/tasks/{id}/permissions/{request_id}` responde.
        request_id: String,
        tool: String,
        #[ts(type = "unknown")]
        input: serde_json::Value,
        /// O que dá para liberar junto, só nesta sessão do processo. A resposta escolhe uma pelo índice.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<PermissionSuggestion>>")]
        suggestions: Vec<PermissionSuggestion>,
        /// A chamada da ferramenta no log (`ToolCall.id`), quando a CLI informa.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        tool_use_id: Option<String>,
        /// O que a ferramenta vai fazer, nas palavras da CLI.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        description: Option<String>,
    },
    /// O plano que o agent mantém enquanto trabalha, inteiro a cada mudança (o `todo_list` do Codex, ADR 0030). O do
    /// Claude Code não vira este evento: o app o monta das chamadas `update_plan` (ou `TaskCreate`, `TaskUpdate` e
    /// `TodoWrite`) no log.
    Plan {
        items: Vec<PlanItem>,
    },
    /// Os comandos que a CLI deixou em segundo plano, a lista inteira a cada mudança (ADR 0032). Vazia: nenhum. Só
    /// vale com a tarefa `running`: o segundo plano segura o turno, e a tarefa assentada não tem nada rodando.
    BackgroundTasks {
        tasks: Vec<BackgroundTask>,
    },
    /// O fim de um [`EventKind::PermissionRequest`].
    PermissionDecision {
        request_id: String,
        allow: bool,
        by: PermissionBy,
        /// O motivo que foi ao modelo, numa negação.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        message: Option<String>,
        /// O índice da sugestão liberada junto (só na sessão), numa permissão.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        suggestion: Option<u32>,
        /// As respostas do usuário a um `AskUserQuestion` ([`QUESTION_TOOL`]): o texto de cada pergunta e o que ele
        /// escolheu ou escreveu (várias escolhas vão juntas, separadas por vírgula).
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        answers: std::collections::BTreeMap<String, String>,
    },
    SessionStarted {
        session_id: String,
        #[serde(default)]
        model: Option<String>,
        /// Os comandos de barra que a CLI aceita nesta sessão (comandos embutidos, do projeto e skills, sem a
        /// barra), quando ela informa: o campo da conversa os oferece ao digitar `/`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        commands: Vec<String>,
        /// O que a CLI diz de cada comando. Vem uma vez por processo, e não a cada turno: as descrições pesam no log.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        command_details: Vec<CommandDetail>,
    },
    Message {
        text: String,
    },
    Thinking {
        text: String,
    },
    ToolCall {
        /// Liga a chamada ao seu resultado. `None` quando a CLI não fornece
        /// ou quando a ação já chega concluída (ex.: `file_change` do Codex).
        #[serde(default)]
        id: Option<String>,
        name: String,
        #[ts(type = "unknown")]
        input: serde_json::Value,
        /// Chamada que abriu o subagente dono desta; `None` no próprio agent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        parent: Option<String>,
    },
    ToolResult {
        #[serde(default)]
        id: Option<String>,
        output: String,
        is_error: bool,
        /// Quantos caracteres a saída tinha, quando foi cortada.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        full_chars: Option<u64>,
        /// Como em `ToolCall`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        parent: Option<String>,
        /// Imagens que a ferramenta devolveu, fora do texto (um Read de PNG, um screenshot de MCP).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<ToolImage>,
    },
    Result {
        text: Option<String>,
        is_error: bool,
        cost_usd: Option<f64>,
        duration_ms: Option<u64>,
        /// Tokens do turno, quando a CLI informa.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens: Option<TokenUsage>,
        /// Modelo que respondeu no turno, quando a CLI informa só no fim (Oh My Pi).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// Por que o turno parou, quando não foi por ter acabado.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        stop: Option<StopReason>,
        /// O mesmo uso separado por modelo, quando a CLI separa (inclui os subagentes).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<ModelTurn>>")]
        by_model: Vec<ModelTurn>,
        /// Quais medidas o adapter leu como total da sessão. O `Runner` as troca pelo valor do turno antes
        /// de gravar, então isto não vai para o log.
        #[serde(skip)]
        cumulative: Cumulative,
    },
    Stderr {
        line: String,
    },
    /// Linha que o adapter não soube interpretar; preservada para debug.
    Raw {
        line: String,
    },
    Error {
        message: String,
    },
    /// Limites de uso do plano informados pela CLI. Não vai para o log da tarefa: o `Runner`
    /// entrega ao `Manager`, que guarda o último estado de cada agent.
    RateLimit {
        limits: Vec<UsageLimit>,
    },
    /// Contexto da conversa. O `Runner` guarda o último em `Task.context` e grava no log um só por turno, no fim dele.
    Context {
        used: Option<u64>,
        window: Option<u64>,
    },
    /// O provedor do modelo falhou e a CLI vai tentar de novo. Cada uma vai para o log; o aviso ao usuário é um só, da
    /// última, que o `Runner` guarda em `Task.retry` e tira quando o trabalho continua.
    Retry {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        attempt: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        max: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        delay_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        reason: Option<String>,
    },
    /// Pedaço da resposta enquanto ela é gerada: o texto acumulado do bloco atual. Não vai para o log
    /// da tarefa: o `Runner` publica no barramento ([`BusMessage::TaskPartial`]) e a resposta completa
    /// chega depois como `message` ou `thinking`.
    Partial {
        thinking: bool,
        text: String,
    },
}

/// Uma nova tentativa da CLI depois de uma falha do provedor do modelo ([`Task::retry`]). Campo ausente: a CLI não disse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProviderRetry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub attempt: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max: Option<u32>,
    /// O erro, nas palavras da CLI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    /// Quando a falha chegou.
    pub at: DateTime<Utc>,
    /// Quando a CLI tenta de novo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub next_at: Option<DateTime<Utc>>,
}

/// Um comando em segundo plano da CLI ([`EventKind::BackgroundTasks`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BackgroundTask {
    /// O id da CLI: é o que `POST /api/tasks/{id}/background/{task_id}/stop` encerra.
    pub task_id: String,
    /// `local_bash`, `local_agent`...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
}

/// Um comando em segundo plano visto por dentro (`GET /api/tasks/{id}/background/{task_id}`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BackgroundCommand {
    /// O comando como o agent o pediu; `None` quando a CLI não conta ou ele já acabou.
    pub command: Option<String>,
    /// O fim da saída até agora, sem as cores do terminal; `None` quando não há como ler.
    pub output: Option<String>,
    /// O começo da saída ficou de fora.
    pub cut: bool,
}

/// Um passo do plano do agent ([`EventKind::Plan`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PlanItem {
    pub text: String,
    pub status: PlanStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    Pending,
    InProgress,
    Completed,
}

/// A ferramenta com que o Claude Code pergunta ao usuário, com opções (ADR 0030). Chega como pedido de permissão
/// (`can_use_tool`), e a resposta leva as escolhas em `PermissionDecision.answers`.
pub const QUESTION_TOOL: &str = "AskUserQuestion";

/// Quem pediu o cancelamento de uma tarefa ([`EventKind::Status`]). As subtarefas canceladas junto levam o mesmo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum CancelledBy {
    User,
    /// A tarefa que a delegou.
    Parent,
    /// Um agent numa sessão do terminal, pelo `av mcp`.
    Terminal,
    /// O workflow de que ela era um passo.
    Workflow,
    /// O assistente do agent-vision.
    Assistant,
}

/// O que fez a CLI compactar a conversa ([`EventKind::Compacted`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum CompactTrigger {
    /// O usuário pediu (`/compact`).
    Manual,
    Auto,
}

/// Um comando de barra ou uma skill, para o menu do campo da conversa.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CommandDetail {
    pub name: String,
    #[serde(default)]
    pub skill: bool,
    /// Nas palavras da CLI, encurtada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
}

/// Uma opção da tarefa que mudou entre dois turnos ([`EventKind::SettingsChanged`]). `None`: o padrão da CLI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SettingChange {
    pub setting: TurnSetting,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum TurnSetting {
    Model,
    Effort,
    Autonomy,
}

/// Quem decidiu um pedido de permissão ([`EventKind::PermissionDecision`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum PermissionBy {
    /// O usuário respondeu (`POST /api/tasks/{id}/permissions/{request_id}`).
    User,
    /// Ninguém respondeu em `AV_PERMISSION_TIMEOUT_SECS`: negado.
    Timeout,
    /// A CLI desistiu do pedido (`control_cancel_request`): o turno foi interrompido ou um hook do usuário
    /// respondeu antes. Nada foi respondido à CLI.
    Cancelled,
    /// O processo caiu ou fechou com o pedido aberto.
    Shutdown,
}

/// Uma permissão que pode ser liberada junto com a ferramenta, sempre só na sessão do processo vivo: nunca grava
/// `.claude/settings*.json` (ADR 0028). O app mostra cada uma e devolve o índice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PermissionSuggestion {
    /// Regras como `Bash(npm test)`, aplicadas sem perguntar daí em diante.
    AddRules { rules: Vec<ToolRule>, behavior: RuleBehavior },
    /// Troca o modo de permissão da sessão (`accept_edits`: aceitar edições).
    SetMode { mode: SuggestedMode },
    /// Libera pastas fora da de trabalho.
    AddDirectories { directories: Vec<String> },
}

/// Uma regra de permissão: a ferramenta e, se houver, o conteúdo (`npm test` em `Bash(npm test)`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ToolRule {
    pub tool: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub content: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum RuleBehavior {
    Allow,
    Deny,
    Ask,
}

/// Os modos de permissão que uma sugestão liga: os que não mudam a autonomia da tarefa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum SuggestedMode {
    Default,
    AcceptEdits,
}

/// Por que um turno parou antes de acabar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// Limite de passos da CLI.
    MaxTurns,
    Aborted,
    #[serde(other)]
    Error,
}

/// Uso de um turno num modelo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ModelTurn {
    pub model: String,
    pub tokens: TokenUsage,
    pub cost_usd: Option<f64>,
}

/// Medidas de um `Result` que são o total da sessão, e não do turno.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cumulative {
    pub cost: bool,
    pub tokens: bool,
}

/// Quanto da janela do modelo a conversa ocupa. Sem `window`, a CLI não disse o tamanho.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContextUse {
    pub used: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub window: Option<u64>,
    /// Até onde a conversa cresce antes de a CLI compactar. Falta quando vale o padrão da CLI, que ela não conta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limit: Option<CompactionLimit>,
}

/// O limite de compactação em uso numa conversa ([`crate::compaction`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CompactionLimit {
    #[ts(type = "number")]
    pub tokens: u64,
    /// Veio da configuração da CLI, e não do agent-vision.
    pub inherited: bool,
}

/// Até onde o acumulado da sessão já foi contado. `None` numa medida: não se sabe (a sessão andou por fora).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SessionMeter {
    pub session: String,
    pub cost_usd: Option<f64>,
    pub tokens: Option<TokenUsage>,
}

/// O valor do turno a partir do total da sessão; `None` sem saber o que já foi contado. Um total menor que o
/// anterior quer dizer que a CLI recomeçou a conta.
fn since(base: Option<f64>, total: f64) -> Option<f64> {
    base.map(|base| if total < base { total } else { total - base })
}

impl SessionMeter {
    /// Troca um custo acumulado pelo do turno e anda a marca.
    pub fn cost_of_turn(&mut self, total: f64) -> Option<f64> {
        since(self.cost_usd.replace(total), total)
    }

    /// Como [`Self::cost_of_turn`], para os tokens.
    pub fn tokens_of_turn(&mut self, total: TokenUsage) -> Option<TokenUsage> {
        let base = self.tokens.replace(total)?;
        Some(total.checked_sub(base).unwrap_or(total))
    }
}

/// Arquivo anexado a uma mensagem (qualquer tipo), guardado na pasta de anexos do daemon.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Attachment {
    /// Nome do arquivo na pasta de anexos da tarefa (`GET /api/tasks/{id}/attachments/{name}`).
    pub name: String,
    /// Caminho absoluto, o que a CLI recebe.
    pub path: String,
    /// Tipo do conteúdo (`image/png`, `application/pdf`, `text/plain; charset=utf-8`). O que não é imagem, PDF nem
    /// texto UTF-8 é `application/octet-stream`, só para baixar.
    pub mime: String,
}

/// Os tipos de imagem que os modelos recebem como imagem (o bloco `image` da API do Claude, o `--image` do Codex).
/// SVG e AVIF ficam de fora: vão pelo caminho, e a CLI lê o arquivo como os outros anexos.
pub const MODEL_IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

impl Attachment {
    /// Imagem que o modelo recebe como imagem ([`MODEL_IMAGE_TYPES`]); as CLIs que mandam imagem à parte, como o
    /// Codex, usam isto.
    pub fn is_model_image(&self) -> bool {
        MODEL_IMAGE_TYPES.contains(&self.mime.as_str())
    }
}

/// Imagem que uma ferramenta devolveu. O adapter a tira do texto com os bytes em `data`; o `Runner` grava os
/// bytes na pasta de anexos da tarefa (`Manager::keep_tool_images`) e só a referência vai ao banco e ao app.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ToolImage {
    /// Nome na pasta de anexos da tarefa (`GET /api/tasks/{id}/attachments/{name}`).
    pub name: String,
    /// Tipo tirado dos bytes, não do que a ferramenta disse (`image/png`...).
    pub mime: String,
    /// O conteúdo em base64, só entre o adapter e a gravação: nunca vai ao banco, ao barramento nem ao app.
    #[serde(skip)]
    #[ts(skip)]
    pub data: Option<String>,
    /// O arquivo que a ferramenta leu, quando a CLI só diz o caminho (Antigravity), também só até a gravação. É texto
    /// do agent: quem lê confere a pasta (`Manager::read_local_images`).
    #[serde(skip)]
    #[ts(skip)]
    pub source_path: Option<String>,
}

/// Mensagem que espera o turno atual acabar para ser enviada (fila da conversa).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct QueuedMessage {
    pub id: Uuid,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Attachment>>")]
    pub attachments: Vec<Attachment>,
    /// O esforço que vale desta mensagem em diante (vazio: o padrão do modelo). Sem ele, segue o da tarefa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub effort: Option<String>,
    pub created_at: DateTime<Utc>,
    /// Ela podia sair já, mas este turno não a recebe (roda sem a sessão viva, ou ela pede outro processo da CLI): sai quando
    /// ele acabar.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub at_turn_end: bool,
    /// Entra no turno em andamento assim que o agent puder ler, em vez de esperar o fim dele (ADR 0073).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub enter_turn: bool,
}

/// Resposta parcial de uma tarefa, publicada enquanto o agent escreve ([`EventKind::Partial`]).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskPartial {
    pub task_id: Uuid,
    /// Último `seq` gravado quando o pedaço saiu: um evento gravado depois dele substitui o pedaço.
    pub seq: u64,
    pub thinking: bool,
    /// Texto acumulado do bloco atual (não só o que chegou agora).
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskEvent {
    pub task_id: Uuid,
    pub seq: u64,
    pub ts: DateTime<Utc>,
    #[serde(flatten)]
    pub kind: EventKind,
}

/// Mensagem do barramento consumida pela API/WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
// `TaskUpdated` é a mensagem mais comum; uma indireção ali não compensa.
#[allow(clippy::large_enum_variant)]
pub enum BusMessage {
    TaskUpdated(Task),
    TaskEvent(TaskEvent),
    /// Resposta parcial de uma tarefa. Não fica gravada; vai só a quem acompanha os eventos dela.
    TaskPartial(TaskPartial),
    TaskDeleted(Uuid),
    ProjectsChanged,
    PresetsChanged,
    TemplatesChanged,
    /// Um agent informou novos limites de uso.
    LimitsUpdated(AgentLimits),
    /// A opção de painéis mudou (`PUT /api/panels`).
    PanelsChanged,
    /// O usuário mudou os limites de subtarefas. O cliente relê `GET /api/system`. O daemon só repassa ao token mestre.
    SubtaskLimitsChanged,
    /// O usuário mudou os padrões de execução ([`crate::run_choice::RunDefaults`]). Só o token mestre recebe.
    RunDefaultsChanged,
    /// Sessões locais das CLIs que ganharam conteúdo na última passada do indexador.
    SessionsChanged(Vec<SessionRef>),
    /// Os serviços mudaram: configuração (criar, editar, apagar, projeto removido) ou estado de
    /// execução (o daemon avisa por [`crate::Manager::notify_services_changed`]). O cliente relê a lista.
    ServicesChanged,
    /// A preparação de um serviço terminou e pode ter alterado arquivos usados nas sugestões.
    ServiceSuggestionsChanged { project_id: Uuid },
    /// Os plugins mudaram: estado de execução (subiu, caiu, parou) ou ligar e desligar. O cliente relê
    /// a lista (`GET /api/plugins`). O daemon avisa por [`crate::Manager::notify_plugins_changed`].
    PluginsChanged,
    /// Um job começou, andou, recebeu pedido de cancelamento ou terminou (decisão 0017). O daemon só
    /// repassa a quem tem o escopo do job.
    JobChanged(crate::jobs::Job),
    /// A vigia dos work items leu as fontes ou o usuário viu um item (`GET /api/work-watch`). `changes` traz
    /// só o que mudou agora; o cliente relê o estado da vigia e as listas dos projetos citados. O daemon só
    /// repassa a quem lê work items.
    WorkWatchChanged { changes: Vec<crate::work_watch::WorkItemChange> },
    /// Uma subtarefa avisou quem a delegou (`notify_parent`). Só os ids: o cliente relê os avisos das duas
    /// (`GET /api/tasks/{id}/notes`).
    TaskNote { parent: Uuid, child: Uuid },
    /// As mudanças que o assistente pediu numa conversa mudaram (ADR 0039): um pedido novo, uma resposta, uma
    /// execução. Só o id: o cliente relê a lista (`GET /api/tasks/{id}/assistant/actions`). O daemon só repassa
    /// ao token mestre.
    AssistantActions { task_id: Uuid },
    /// Um workflow foi criado, salvo ou apagado: o cliente relê a lista (`GET /api/workflows`).
    WorkflowsChanged,
    /// Uma execução de workflow andou: um passo começou ou terminou, uma confirmação abriu, ela acabou. O cliente relê a
    /// execução (`GET /api/workflow-runs/{id}`). `notice` vem só quando há o que avisar à pessoa. O daemon só repassa a
    /// quem lê workflows.
    WorkflowRunChanged {
        run: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notice: Option<crate::workflows::WorkflowNotice>,
    },
}

/// Sessão local de uma CLI citada num aviso do barramento.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SessionRef {
    pub agent: AgentKind,
    pub id: String,
    /// Sessão filha: o ancestral da lista onde o uso dela soma (estatísticas e comunicação mudam lá também).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
}

/// Diretório que o usuário cadastrou. Só as sessões locais dentro de projetos são lidas.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Project {
    pub id: Uuid,
    pub name: String,
    /// Caminho absoluto e canônico.
    pub path: String,
    pub created_at: DateTime<Utc>,
    /// Contexto fixo que vai como instrução de sistema para toda tarefa nova do projeto.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instructions: String,
    /// O que o Delegar escolhe sozinho ao selecionar este projeto.
    #[serde(default, skip_serializing_if = "ProjectDefaults::is_empty")]
    pub defaults: ProjectDefaults,
    /// Pausado: tarefas novas do usuário esperam na fila até retomar; as que rodam seguem.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    /// Conexões que toda tarefa do projeto recebe, e as sessões do terminal abertas na pasta dele.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<String>,
    /// Skills que toda tarefa do projeto recebe, e as sessões do terminal abertas na pasta dele.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// Suíte que o daemon roda antes de aceitar a declaração de entrega de uma tarefa planejada do projeto
    /// (`cargo`, `python`, `go`, `node` ou `custom`, com `check_command`). Só o token mestre escolhe: a suíte
    /// executa código do projeto. Tarefa comum que termina bem também passa por ela, como aviso.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
    /// O comando da suíte quando `check` é `custom`: roda pelo shell do daemon, na pasta da execução.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_command: Option<String>,
    /// De onde o agent-vision clonou a pasta (ADR 0047); `None` numa pasta que já existia. Só o daemon grava.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ProjectOrigin>,
}

/// O clone que criou a pasta de um projeto.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProjectOrigin {
    /// Endereço do repositório, sem credencial.
    pub url: String,
    /// Só o histórico recente foi baixado.
    #[serde(default)]
    pub recent: bool,
    /// Última busca no remoto que deu certo.
    pub fetched_at: DateTime<Utc>,
}

/// Padrões de delegação de um projeto. Vazios: valem as preferências do usuário.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProjectDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autonomy: Option<Autonomy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolated: Option<bool>,
    /// Conta do Claude Code das tarefas do projeto. É desta máquina: não vai na exportação.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub account: Option<String>,
}

impl ProjectDefaults {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Uma entrega dentro do turno que a levou ao pai.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct DeliveryItem {
    pub delivery: Uuid,
    pub child: Uuid,
    /// `None`: a subtarefa foi apagada.
    pub status: Option<TaskStatus>,
    pub summary: Option<String>,
}

/// Onde está a entrega do resultado de uma subtarefa a quem a invocou.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    /// A subtarefa não assentou.
    Pending,
    /// Assentou e espera um turno do pai.
    Ready,
    /// O turno que a leva foi aberto, mas a CLI ainda não confirmou.
    Sending,
    Delivered,
    /// O pai a leu por `wait` ou `result`.
    Read,
    /// Não deu para abrir o turno; o motivo está em `reason`.
    Held,
    /// Não será entregue (o pai foi cancelado, ou a subtarefa recebeu outra instrução dele).
    Dropped,
}

/// Por que uma entrega foi retida ou descartada, ou a subtarefa dela não tem resultado. O que o código decide
/// sai daqui, nunca do texto em `reason`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum DeliveryReason {
    /// Quem invocou falhou. Só esta volta sozinha, no fim do próximo turno bom dele.
    ParentFailed,
    ParentCancelled,
    /// Quem invocou não registrou sessão.
    NoSession,
    /// A worktree de quem invocou foi encerrada.
    WorktreeClosed,
    /// A CLI de quem invocou não foi encontrada.
    CliMissing,
    ChildDeleted,
    /// Quem invocou mandou outra instrução à subtarefa.
    Superseded,
    /// Parada junto com as outras, com quem invocou já assentado.
    StoppedTogether,
    CancelledByParent,
    /// O texto em `reason` diz qual foi.
    Other,
}

impl DeliveryReason {
    /// O valor da coluna `reason_code`, igual ao do JSON.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ParentFailed => "parent_failed",
            Self::ParentCancelled => "parent_cancelled",
            Self::NoSession => "no_session",
            Self::WorktreeClosed => "worktree_closed",
            Self::CliMissing => "cli_missing",
            Self::ChildDeleted => "child_deleted",
            Self::Superseded => "superseded",
            Self::StoppedTogether => "stopped_together",
            Self::CancelledByParent => "cancelled_by_parent",
            Self::Other => "other",
        }
    }
}

/// Aviso de uma subtarefa para quem a delegou (`notify_parent`, ADR 0026).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskNote {
    pub id: Uuid,
    /// Quem recebe: a tarefa que delegou.
    pub parent: Uuid,
    /// Quem mandou.
    pub child: Uuid,
    pub text: String,
    pub urgent: bool,
    pub created_at: DateTime<Utc>,
    /// Quando o pai viu o aviso (`wait` ou turno de entrega). `None`: ainda não viu.
    pub read_at: Option<DateTime<Utc>>,
}

/// O resultado de uma invocação de subtarefa (`delegate` ou `send`), a caminho de quem a invocou.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Delivery {
    pub id: Uuid,
    pub parent: Uuid,
    pub child: Uuid,
    /// O turno da subtarefa que a invocação abriu.
    pub child_turn: u32,
    pub state: DeliveryState,
    /// O motivo em texto, para quem lê.
    pub reason: Option<String>,
    pub reason_code: Option<DeliveryReason>,
    /// O turno do pai que a levou.
    pub sent_turn: Option<u32>,
    /// O usuário cancelou a subtarefa (e não uma dependência).
    pub cancelled_by_user: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskCounts {
    pub queued: u64,
    pub running: u64,
    pub waiting: u64,
    pub blocked: u64,
    pub review: u64,
    pub completed: u64,
    pub failed: u64,
    pub cancelled: u64,
}

/// O que aconteceu com as entregas de uma CLI e modelo, depois de a execução terminar. É registro, não
/// recomendação: com poucas entregas, a diferença entre dois grupos não quer dizer nada.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct DeliveryGroup {
    pub agent: AgentKind,
    pub model: Option<String>,
    /// Tarefas planejadas que tiveram a primeira entrega declarada no período.
    pub delivered: u64,
    pub accepted: u64,
    /// Aceitas com uma execução só e sem nenhuma devolução antes.
    pub first_try: u64,
    /// Devoluções: pedido de ajuste, devolução da coordenadora ou reabertura.
    pub returned: u64,
    /// Execuções em que a suíte do projeto rodou, e em quantas passou na primeira rodada.
    pub checks: u64,
    pub checks_first: u64,
    /// Revisões que deram veredito sobre a entrega, e quantas aprovaram sem ressalvas.
    pub reviews: u64,
    pub reviews_approved: u64,
    /// O consumo das entregas aceitas, somando as tentativas descartadas de cada item. `null` sem custo medido.
    pub accepted_cost: Option<f64>,
}

/// Uso agregado por dia, agent, modelo e pasta (`GET /api/stats/usage`). Só tarefas do usuário
/// e subtarefas contam igual: cada linha soma as tarefas criadas naquele dia local.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageRow {
    /// Dia no fuso pedido, `AAAA-MM-DD`.
    pub day: String,
    pub agent: Option<AgentKind>,
    pub model: Option<String>,
    pub cwd: String,
    pub tasks: u64,
    pub failed: u64,
    /// Tarefas canceladas (já contadas em `tasks`, nunca em `failed`). Sessões locais ficam em 0.
    #[serde(default)]
    pub cancelled: u64,
    pub cost_usd: f64,
    /// Soma do tempo de execução das tarefas que já terminaram.
    pub duration_s: f64,
    /// Tokens somados (só das tarefas cujas CLIs informam).
    #[serde(default)]
    pub tokens_in: u64,
    #[serde(default)]
    pub tokens_out: u64,
    /// Quanto as tarefas feitas em planos por assinatura custariam pela API (estimado).
    #[serde(default)]
    pub api_equivalent_usd: f64,
    /// Parte de `cost_usd` calculada pelo preço do modelo, e não informada pela CLI.
    #[serde(default)]
    pub estimated_usd: f64,
    /// De onde veio a linha: tarefas do av ou sessões locais das CLIs.
    #[serde(default)]
    pub source: UsageSource,
    /// Tokens (entrada + saída) sem custo nem equivalente em API, porque o preço do modelo é
    /// desconhecido. Só as sessões locais, cujo custo é calculado na consulta, preenchem.
    #[serde(default)]
    pub unpriced_tokens: u64,
    /// Provedor registrado na medição do consumo, quando informado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub provider: Option<String>,
    /// Projeto atribuído ao medir o uso. Ausente em fontes que não capturam atribuição histórica.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project: Option<crate::store::UsageProject>,
    /// Quem foi contado, só quando o pedido quer (`subjects=true`): a mesma tarefa aparece numa linha por dia, modelo e
    /// provedor, e quem soma linhas precisa dos ids para não contá-la de novo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub subjects: Option<UsageSubjects>,
}

/// Os ids por trás de `tasks` e `failed` de um [`UsageRow`]: tarefas ou sessões.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageSubjects {
    pub counted: Vec<String>,
    pub failed: Vec<String>,
}

/// Atividade por dia da semana e hora local (`GET /api/stats/hours`): tarefas criadas naquela hora
/// ou, nas sessões locais, sessões que tiveram uso nela.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct HourActivity {
    /// 0 = domingo.
    pub weekday: u8,
    pub hour: u8,
    pub count: u64,
}

/// Origem de uma linha de uso (`GET /api/stats/usage?source=`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "UsageRowSource")]
#[serde(rename_all = "snake_case")]
pub enum UsageSource {
    #[default]
    Task,
    Session,
}

/// Commit da branch do projeto e, se veio do merge de uma tarefa, qual (`GET /api/projects/{id}/commits`).
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProjectCommit {
    #[serde(flatten)]
    pub commit: crate::git::GitCommit,
    pub task: Option<Task>,
}

/// Quantas vezes um agent chamou uma ferramenta (`GET /api/stats/tools`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ToolUsage {
    pub agent: AgentKind,
    pub tool: String,
    pub calls: u64,
    /// Tarefas diferentes em que a ferramenta apareceu.
    pub tasks: u64,
}

/// Uso de um preset num período (`GET /api/stats/presets`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PresetUsage {
    pub preset_id: Uuid,
    pub tasks: u64,
    pub failed: u64,
    pub cost_usd: f64,
    /// Equivalente em API das tarefas feitas em planos por assinatura (não entra em `cost_usd`).
    #[serde(default)]
    pub api_equivalent_usd: f64,
}

/// Última atividade de uma tarefa com a CLI aberta (`GET /api/tasks/activity`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskActivity {
    pub id: Uuid,
    pub last_event_at: DateTime<Utc>,
}

/// Prévia de um envio (`POST /api/tasks/preview`): o que o agent recebe, sem criar a tarefa.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskPreview {
    /// Instruções de sistema finais: preset, critérios de aceite e instruções do projeto.
    pub instructions: Option<String>,
    pub role: Option<String>,
    pub cwd: String,
    pub program: String,
    pub args: Vec<String>,
    /// O que vai pela entrada padrão (o prompt, em algumas CLIs).
    pub stdin: String,
    /// Etiquetas que as regras automáticas vão pôr na tarefa.
    #[serde(default)]
    pub labels: Vec<String>,
}

/// Início da mensagem de erro de quem passou do tempo máximo (reconhecida por `FailureKind::classify`).
pub const TIMEOUT_MARK: &str = "tempo máximo de";

/// Causa provável de uma falha, reconhecida no texto de erro da CLI.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// Limite de uso ou de taxa do provedor, ou serviço sobrecarregado: tentar mais tarde.
    RateLimit,
    /// A CLI não está logada ou a chave é inválida.
    Auth,
    /// Sem rede ou o provedor não respondeu.
    Network,
    /// A conversa passou do contexto do modelo.
    Context,
    /// Passou do tempo máximo da tarefa.
    Timeout,
}

impl FailureKind {
    /// Classifica o texto de erro; `None` quando não reconhece nada.
    pub fn classify(text: &str) -> Option<Self> {
        let text = text.to_lowercase();
        let has = |needles: &[&str]| needles.iter().any(|n| text.contains(n));
        // Código HTTP só como número inteiro: `214290 tokens` ou `req_4011` não são 429 nem 401.
        let code = |code: &str| {
            text.match_indices(code).any(|(at, _)| {
                let before = text[..at].chars().next_back();
                let after = text[at + code.len()..].chars().next();
                !before.is_some_and(|c| c.is_ascii_alphanumeric()) && !after.is_some_and(|c| c.is_ascii_alphanumeric())
            })
        };
        let context = has(&["prompt is too long", "context length", "context window", "context_length", "maximum context"]);
        if text.contains(TIMEOUT_MARK) {
            Some(Self::Timeout)
        } else if context {
            // Antes de limite e login: a mensagem de contexto cita a contagem de tokens, que pode ter `429` dentro.
            Some(Self::Context)
        } else if has(&["rate limit", "rate_limit", "ratelimit", "too many requests", "usage limit", "quota", "overloaded", "limit reached", "limit will reset"]) || code("429") {
            Some(Self::RateLimit)
        } else if has(&["not logged in", "please log in", "please run /login", "unauthorized", "invalid api key", "invalid_api_key", "authentication", "login required"]) || code("401") {
            Some(Self::Auth)
        } else if has(&["econnrefused", "enotfound", "network", "connection refused", "connection reset", "fetch failed", "timed out", "getaddrinfo", "dns error"]) {
            Some(Self::Network)
        } else {
            None
        }
    }
}

/// Uso de uma tarefa num modelo (`Task::usage_by_model`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ModelUsage {
    /// Modelo do turno; vazio quando a CLI não disse.
    pub model: String,
    pub tokens: TokenUsage,
    /// Soma do custo que a CLI informou nesses turnos (Claude Code, Oh My Pi); `None` no Codex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reported_usd: Option<f64>,
    /// Turnos que usaram o modelo.
    pub turns: u32,
}

/// Tokens de um turno ou somados na tarefa. A entrada inclui o que veio do cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TokenUsage {
    pub input: u64,
    pub output: u64,
    /// Parte da entrada lida do cache (mais barata), quando a CLI informa.
    #[serde(default, skip_serializing_if = "no_tokens")]
    pub cached: u64,
    /// Parte da entrada gravada no cache (no Claude, mais cara que a entrada comum).
    #[serde(default, skip_serializing_if = "no_tokens")]
    pub cache_write: u64,
}

fn no_tokens(n: &u64) -> bool {
    *n == 0
}

impl TokenUsage {
    /// `None` se alguma parte de `base` passa da daqui.
    pub fn checked_sub(self, base: TokenUsage) -> Option<TokenUsage> {
        Some(TokenUsage {
            input: self.input.checked_sub(base.input)?,
            output: self.output.checked_sub(base.output)?,
            cached: self.cached.checked_sub(base.cached)?,
            cache_write: self.cache_write.checked_sub(base.cache_write)?,
        })
    }
}

impl std::ops::Add for TokenUsage {
    type Output = TokenUsage;

    fn add(self, other: TokenUsage) -> TokenUsage {
        TokenUsage {
            input: self.input + other.input,
            output: self.output + other.output,
            cached: self.cached + other.cached,
            cache_write: self.cache_write + other.cache_write,
        }
    }
}

/// Preço de um modelo em dólares por milhão de tokens.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ModelPrice {
    pub input: f64,
    pub output: f64,
    /// Entrada lida do cache. Sem ele, vale o preço da entrada.
    #[serde(default)]
    pub cached: Option<f64>,
    /// Entrada gravada no cache. Sem ele, vale o preço da entrada.
    #[serde(default)]
    pub cache_write: Option<f64>,
}

impl ModelPrice {
    /// Custo dos tokens com este preço.
    pub fn cost(&self, tokens: &TokenUsage) -> f64 {
        let cached = tokens.cached.min(tokens.input);
        let written = tokens.cache_write.min(tokens.input - cached);
        let fresh = tokens.input - cached - written;
        (fresh as f64 * self.input
            + cached as f64 * self.cached.unwrap_or(self.input)
            + written as f64 * self.cache_write.unwrap_or(self.input)
            + tokens.output as f64 * self.output)
            / 1_000_000.0
    }
}

/// Situação de uma janela de limite de uso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum LimitStatus {
    Allowed,
    /// A CLI avisou que está perto do limite.
    Warning,
    /// Limite atingido: novos pedidos falham até o reset.
    Rejected,
}

/// Uma janela de limite de um plano por assinatura (ex.: 5 horas, semanal).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UsageLimit {
    /// `five_hour`, `weekly` ou o nome que a CLI usar para outra janela.
    pub window: String,
    /// Uso da janela, de 0 a 100, quando a CLI informa.
    #[serde(default)]
    pub used_percent: Option<f64>,
    #[serde(default)]
    pub resets_at: Option<DateTime<Utc>>,
    pub status: LimitStatus,
}

/// Últimos limites de uso informados por um agent (`GET /api/limits`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AgentLimits {
    pub agent: AgentKind,
    /// Conta do Claude Code (nome da pasta de configuração, como `claude-work`); `None` nas outras CLIs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub limits: Vec<UsageLimit>,
    /// Plano da assinatura, quando a CLI informa (`plus`, `pro`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    pub updated_at: DateTime<Utc>,
}

/// Motivo da espera de uma tarefa na fila.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WaitReason {
    /// Agendada: espera `spec.start_at`.
    Schedule,
    /// Espera `spec.after` terminar.
    Dependency,
    /// Espera uma vaga no projeto (`AV_MAX_RUNNING`).
    Slot,
    /// O projeto está pausado.
    Paused,
    /// Subtarefa esperando vaga na árvore, ou tarefa de terminal no projeto (`AV_MAX_SUBTASKS`).
    Subtask,
    /// Rodando: o turno da CLI acabou, mas um comando em segundo plano que ela abriu continua vivo, e o
    /// trabalho só assenta quando ele acabar (sessão viva do Claude Code, ADR 0028).
    Background,
    /// Rodando: a CLI espera a resposta do usuário a uma pergunta (ADR 0030). O tempo máximo do
    /// turno (`timeout_secs`) não corre enquanto isso.
    Permission,
}

/// Worktree aberta de uma tarefa, com o espaço que ocupa (`GET /api/worktrees`).
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct OpenWorktree {
    pub task: Task,
    /// Bytes dos arquivos da worktree; `None` se a pasta sumiu.
    pub size_bytes: Option<u64>,
    /// A contagem parou no limite de arquivos: o tamanho real é maior.
    pub size_partial: bool,
}

/// Worktrees abertas e pastas na pasta de worktrees que nenhuma tarefa usa mais.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorktreeReport {
    pub open: Vec<OpenWorktree>,
    pub orphans: Vec<String>,
}

/// A worktree aberta de uma tarefa e o que o merge dela encontraria agora (`GET /api/worktrees/checks`).
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorktreeCheck {
    pub task_id: Uuid,
    /// Raiz do repositório de origem: só worktrees do mesmo disputam arquivos.
    pub repo: String,
    pub check: Option<crate::git::MergeCheck>,
    /// Por que não deu para ler a worktree.
    pub error: Option<String>,
}

/// Resultado da limpeza de tarefas antigas (`POST /api/tasks/prune`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PruneReport {
    /// Tarefas do usuário apagadas (ou que seriam, num ensaio).
    pub tasks: usize,
    /// Subtarefas que foram junto.
    pub subtasks: usize,
    /// Pularam por ainda ter subtarefa rodando.
    pub skipped: usize,
    pub dry_run: bool,
}

/// Uma tarefa encontrada pela busca (`GET /api/search`), com os trechos que casaram.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SearchResult {
    pub task: Task,
    pub hits: Vec<SearchHit>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SearchHit {
    /// 0 quando o texto é da própria tarefa (prompt, função ou resultado); senão, o evento.
    pub seq: u64,
    /// `task` ou o tipo do evento (`message`, `tool_call`...).
    pub kind: String,
    /// Trecho com o que casou entre `\u{2}` e `\u{3}`.
    pub snippet: String,
}

/// De onde veio um chat ([`TaskSpec::chat`]). As conversas do usuário (o painel, a lateral, a tela de chat e as
/// sessões continuadas como chat) são `Panel`; as do bot de ajuda e do assistente do planejamento ficam nas telas
/// delas. A subtarefa de um chat herda a marca e a origem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ChatKind {
    #[default]
    Panel,
    Help,
    Planning,
}

impl ChatKind {
    pub fn is_panel(&self) -> bool {
        *self == ChatKind::Panel
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            ChatKind::Panel => "panel",
            ChatKind::Help => "help",
            ChatKind::Planning => "planning",
        }
    }
}

impl std::str::FromStr for ChatKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "panel" => Ok(ChatKind::Panel),
            "help" => Ok(ChatKind::Help),
            "planning" => Ok(ChatKind::Planning),
            other => Err(format!("origem de chat desconhecida: {other}")),
        }
    }
}

/// De quais projetos listar tarefas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectScope {
    Workspace(Uuid),
    Unassigned,
    /// Tarefas cujo `cwd` está no projeto, sem as de projetos cadastrados dentro dele.
    Project(Uuid),
    /// Tarefas fora de todos os projetos cadastrados.
    Outside,
}

/// Recorte da lista de tarefas. Campos vazios não filtram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TaskFilter {
    pub project: Option<ProjectScope>,
    pub agent: Option<AgentKind>,
    pub status: Option<TaskStatus>,
    /// Trecho do prompt ou da função, sem diferenciar maiúsculas.
    pub text: Option<String>,
    /// Esconde as tarefas que terminaram antes disso. As que não assentaram e as em revisão
    /// aparecem sempre.
    pub since: Option<DateTime<Utc>>,
    /// Só tarefas com esta etiqueta (normalizada como em [`normalize_label`]).
    pub label: Option<String>,
    /// `Some(false)`: sem os chats do painel; `Some(true)`: só eles.
    pub chat: Option<bool>,
    /// Só os chats desta origem (com `chat: Some(true)`).
    pub chat_kind: Option<ChatKind>,
    /// `Some(true)`: só as tarefas principais (sem pai); `Some(false)`: só as subtarefas.
    pub roots: Option<bool>,
    /// Só as tarefas cujo trabalho não acabou (o contrário de [`TaskStatus::is_settled`]).
    pub active: bool,
    /// Só as tarefas que saíram destes itens (issues ou work items).
    pub source: Option<SourceFilter>,
}

/// Itens de origem de um provedor (`TaskFilter.source`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFilter {
    pub provider: crate::integrations::ProviderId,
    pub ids: Vec<String>,
    /// Só os itens que moram no mesmo lugar que este endereço ([`crate::integrations::item_home`]): em outro
    /// repositório, o mesmo número é outro item.
    pub home: Option<String>,
    /// Também as tarefas que só citam o item como referência (`related`).
    pub related: bool,
}

/// Uma etiqueta em uso e quantas tarefas a têm (`GET /api/labels`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct LabelCount {
    pub label: String,
    pub count: u64,
}

/// Um modelo que a CLI aceita. `id` é o que vai para `--model`; o resto é só para exibir.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ModelInfo {
    pub id: String,
    /// Nome amigável da CLI (`Opus 5.5`, `GPT-6.2-Sol`); cai no `id` se ela não informar.
    pub name: String,
    pub description: Option<String>,
    /// Provedor, quando a CLI atende vários (Oh My Pi).
    pub provider: Option<String>,
    /// Modelo usado quando nenhum é escolhido.
    pub default: bool,
    /// Níveis de esforço que o modelo aceita, do menor ao maior. Vazio: a CLI não informou.
    #[serde(default)]
    pub efforts: Vec<String>,
    /// Esforço usado quando nenhum é escolhido, se a CLI informar.
    #[serde(default)]
    pub default_effort: Option<String>,
    /// Preço por milhão de tokens, quando a CLI informa (Oh My Pi).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<ModelPrice>,
    /// O usuário bloqueou o modelo ([`BlockedModels`]): tarefa nova não pode pedi-lo. Continua no catálogo
    /// para o custo e o histórico.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocked: bool,
}

/// Modelos que nenhuma tarefa nova pode pedir, por CLI (ids do catálogo, como vão em `--model`). Gravado na
/// tabela `settings` e conferido no envio (`Manager::prepare_spec`), qualquer que seja a origem do pedido.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct BlockedModels {
    #[serde(default)]
    #[ts(type = "Partial<Record<AgentKind, string[]>>")]
    pub models: std::collections::BTreeMap<AgentKind, Vec<String>>,
}

impl BlockedModels {
    pub fn blocks(&self, agent: AgentKind, model: &str) -> bool {
        self.models.get(&agent).is_some_and(|ids| ids.iter().any(|id| id == model))
    }
}

/// De onde vem o executável que o daemon procura: a variável `AV_*_BIN` (ou um caminho dos testes) ou o
/// nome padrão no PATH. A aba Sistema mostra junto com o que foi pedido e o que foi achado.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum BinarySource {
    /// A variável de ambiente pediu um caminho ou nome.
    Env,
    /// O nome padrão, procurado no PATH do daemon.
    #[default]
    Path,
    /// Instalação do usuário detectada fora do PATH no Windows.
    UserInstall,
}

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AgentInfo {
    pub kind: AgentKind,
    pub label: String,
    pub binary: String,
    /// O que o daemon procura: o valor de `env_var`, quando definida, ou o nome padrão (`binary`). Fica
    /// mesmo quando nada é encontrado, para mostrar o caminho configurado que falhou. O daemon sempre
    /// manda os três; `None` só de um daemon antigo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<BinarySource>,
    /// A variável que troca o executável (`AV_CLAUDE_BIN`...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_var: Option<String>,
    /// Caminho resolvido (de `requested`), se encontrado.
    pub path: Option<String>,
    pub available: bool,
    /// O que esta CLI atende neste daemon (`crate::features`): o app pergunta aqui, e não qual é a CLI.
    #[serde(default)]
    #[ts(optional, as = "Option<Vec<crate::features::Feature>>")]
    pub features: Vec<crate::features::Feature>,
    /// Contas do Claude Code que o daemon conhece (nomes das pastas de configuração), a principal
    /// primeiro; vazio nas outras CLIs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accounts: Vec<AccountInfo>,
}

/// Uma conta do Claude Code para escolher (Delegar) ou mostrar (limites).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AccountInfo {
    /// Nome da pasta de configuração sem o ponto (`claude-work`): é o que vai em `TaskSpec.account`.
    pub name: String,
    /// Apelido dado nas Configurações ("Trabalho").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Login de uma CLI, conferido a pedido do assistente de configuração (`GET /api/agents/{kind}/login`).
/// Só o estado e o tipo: e-mail, organização e chave nunca saem daqui.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AgentLogin {
    pub kind: AgentKind,
    /// `false`: a CLI não tem um comando de status local e barato; o app mostra só binário e versão.
    pub supported: bool,
    /// Uma linha por conta do Claude Code (a principal primeiro); nas outras CLIs, uma só, sem conta.
    /// Vazia quando `supported` é falso.
    pub accounts: Vec<AccountLogin>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AccountLogin {
    /// Conta do Claude Code ([`AccountInfo::name`]); ausente nas outras CLIs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub state: LoginState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<LoginMethod>,
    /// Por que não deu para conferir (`state` é `unknown`): prazo, falha ao abrir, saída inesperada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum LoginState {
    LoggedIn,
    LoggedOut,
    /// A CLI não respondeu ou respondeu algo que o adapter não reconhece.
    Unknown,
}

/// Como a CLI entrou: plano por assinatura (claude.ai, ChatGPT), chave de API ou outro jeito.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum LoginMethod {
    Subscription,
    ApiKey,
    Other,
}

/// Pastas das contas do Claude Code como o usuário configurou (chave `claude_accounts` em `settings`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ClaudeAccountsSetting {
    /// `true`: as pastas são as achadas sozinhas (`~/.claude-*` ou `AV_CLAUDE_HOMES`) e `folders` só
    /// dá apelidos; `false`: as pastas são exatamente `folders` (além da principal, sempre presente).
    #[serde(default = "yes")]
    pub automatic: bool,
    #[serde(default)]
    pub folders: Vec<ClaudeFolder>,
}

fn yes() -> bool {
    true
}

impl Default for ClaudeAccountsSetting {
    fn default() -> Self {
        Self { automatic: true, folders: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ClaudeFolder {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Contas do Claude Code em uso (`GET /api/accounts/claude`).
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ClaudeAccounts {
    pub automatic: bool,
    pub accounts: Vec<ClaudeAccount>,
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ClaudeAccount {
    pub name: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub label: Option<String>,
    /// A conta do daemon (`CLAUDE_CONFIG_DIR` ou `~/.claude`): não sai da lista.
    pub primary: bool,
    /// Achada sozinha (`~/.claude-*` ou `AV_CLAUDE_HOMES`).
    pub detected: bool,
    /// A pasta tem `projects/` (onde o Claude Code guarda as conversas).
    pub has_sessions: bool,
    /// O statusline da conta repassa os limites do plano ao av ([`crate::statusline`]).
    pub statusline: crate::statusline::StatuslineState,
    /// Última leitura de limites que o statusline gravou.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub limits_at: Option<DateTime<Utc>>,
    /// O prazo do cache de prompt escolhido para a conta (`PUT /api/accounts/claude/{account}/cache-ttl`); sem ele,
    /// o daemon não mexe e vale o padrão do Claude Code.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cache_ttl: Option<CacheTtl>,
    /// O prazo em vigor: o escolhido ou, sem escolha, o padrão do Claude Code: 1 h numa assinatura (reconhecida
    /// pelos limites do plano que a conta já registrou), 5 min senão (chave de API). É o que o app usa para avisar
    /// que trocar de modelo relê a conversa sem cache.
    pub cache_ttl_effective: CacheTtl,
    /// O que o Claude Code usaria sem escolha, haja escolha ou não: 1 h numa assinatura, 5 min senão. É o rótulo da
    /// opção "padrão do Claude Code" nas Configurações.
    pub cache_ttl_default: CacheTtl,
}

/// Prazo do cache de prompt de uma conta do Claude Code (ADR 0028), passado à CLI por
/// `CLAUDE_CODE_PROMPT_CACHE_TTL`. A gravação de uma hora custa mais que a de cinco minutos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub enum CacheTtl {
    #[serde(rename = "5m")]
    FiveMinutes,
    #[serde(rename = "1h")]
    OneHour,
}

impl CacheTtl {
    /// O valor que a CLI aceita (`5m` ou `1h`).
    pub fn as_str(self) -> &'static str {
        match self {
            CacheTtl::FiveMinutes => "5m",
            CacheTtl::OneHour => "1h",
        }
    }
}

/// O que `POST /api/tasks/{id}/warm` fez: abrir a sessão viva antes da primeira mensagem (ADR 0028).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WarmOutcome {
    /// O processo abriu e espera a mensagem, ocioso.
    Opened,
    /// Já havia um processo vivo da tarefa.
    AlreadyOpen,
    /// O teto de sessões vivas está cheio: aquecer não despeja ninguém.
    NoSlot,
    /// A tarefa tem um turno em andamento (ou a worktree sendo mesclada).
    Busy,
    /// Não há o que retomar: sem sessão da CLI, ou com a worktree encerrada.
    NoSession,
    /// Não é do Claude Code, ou a sessão viva está desligada (`AV_LIVE_SESSIONS=0`).
    Unsupported,
    /// A CLI não abriu ou recusou o `initialize` (o motivo vai para o log do daemon).
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pergunta_no_comeco_da_resposta_mesmo_com_marcas() {
        for text in ["Pergunta: qual porta?", "**Pergunta:** qual porta?", "## pergunta: qual porta?", "\n> Question: which port?"] {
            assert!(asks_question(text), "{text}");
        }
        // O modelo contou antes o que já fez: vale a linha da pergunta seguida das opções.
        for text in [
            "Criei a lista.\n\nPergunta: qual cor?\n\n- A) Azul (recomendada)\n- B) Verde\n\nDepois eu crio o arquivo.",
            "Pronto.\n**Pergunta:** qual cor\nda marca?\n**A)** Azul\n**B)** Verde",
        ] {
            assert!(asks_question(text), "{text}");
        }
        for text in ["Criei a lista.\n\nPergunta: qual cor?", "Texto\nPergunta: x?\nB) um\nC) dois", "A) um\nB) dois"] {
            assert!(!asks_question(text), "{text}");
        }
        for text in ["Feito. Pergunta: vale?", "Perguntas frequentes", "", "Pergunta"] {
            assert!(!asks_question(text), "{text}");
        }
    }

    #[test]
    fn predicados_do_estado() {
        use TaskStatus::*;
        // (estado, CLI fechada, trabalho acabou, terminou bem)
        for (status, idle, settled, succeeded) in [
            (Queued, false, false, false),
            (Running, false, false, false),
            (Waiting, true, false, false),
            (Blocked, true, false, false),
            (Review, true, true, true),
            (Completed, true, true, true),
            (Failed, true, true, false),
            (Cancelled, true, true, false),
        ] {
            assert_eq!((status.is_idle(), status.is_settled(), status.succeeded()), (idle, settled, succeeded), "{status:?}");
            assert_eq!(status.as_str().parse::<TaskStatus>(), Ok(status));
            assert_eq!(serde_json::to_value(status).unwrap(), status.as_str());
        }
    }

    #[test]
    fn etiquetas_sao_normalizadas() {
        let input = ["  Bug ", "bug", "Sprint 12", "", "v1.2_rc"].map(String::from);
        assert_eq!(normalize_labels(&input).unwrap(), vec!["bug", "sprint-12", "v1.2_rc"]);
        assert!(normalize_labels(&["a/b".into()]).is_err());
        assert!(normalize_labels(&["x".repeat(MAX_LABEL_LEN + 1)]).is_err());
        let many: Vec<String> = (0..=MAX_LABELS).map(|i| format!("e{i}")).collect();
        assert!(normalize_labels(&many).is_err());
        assert_eq!(normalize_label("Ação").unwrap().as_deref(), Some("ação"));
    }

    #[test]
    fn meta_confere_chave_valor_e_quantidade() {
        for ok in ["workflow.step", "a.b", "ci.run-1_x.y", &format!("w.{}", "x".repeat(MAX_META_KEY_LEN - 2))] {
            assert!(validate_meta_key(ok).is_ok(), "{ok}");
        }
        let long = format!("w.{}", "x".repeat(MAX_META_KEY_LEN - 1));
        for bad in ["", "semponto", ".step", "workflow.", "Workflow.step", "work flow.x", "w.\"x", "ação.x", &long] {
            assert!(validate_meta_key(bad).is_err(), "{bad}");
        }
        assert_eq!(meta_namespace("workflow.step.sub"), "workflow");
        assert!(validate_meta_value("w.x", &"v".repeat(MAX_META_VALUE_LEN)).is_ok());
        assert!(validate_meta_value("w.x", &"v".repeat(MAX_META_VALUE_LEN + 1)).is_err());
        let full: std::collections::BTreeMap<String, String> =
            (0..MAX_META_KEYS).map(|i| (format!("w.k{i}"), "v".into())).collect();
        assert!(validate_meta(&full).is_ok());
        let mut over = full.clone();
        over.insert("w.extra".into(), "v".into());
        assert!(validate_meta(&over).is_err());
    }

    #[test]
    fn client_ref_aceita_so_o_formato_combinado() {
        assert!(valid_client_ref("ci:run-42.7_a").is_ok());
        assert!(valid_client_ref(&"a".repeat(MAX_CLIENT_REF_LEN)).is_ok());
        for bad in ["", "com espaço", "a/b", "ação", &"a".repeat(MAX_CLIENT_REF_LEN + 1)] {
            assert!(valid_client_ref(bad).is_err(), "{bad}");
        }
    }

    fn server(name: &str, url: &str, token_env: Option<&str>) -> McpServerRef {
        McpServerRef { name: name.into(), url: url.into(), token_env: token_env.map(str::to_owned) }
    }

    #[test]
    fn servidores_mcp_sao_validados_e_normalizados() {
        let ok = validate_mcp_servers(&[
            server(" jira ", "https://mcp.exemplo.com/mcp/", Some(" JIRA_TOKEN ")),
            server("local-1", "http://127.0.0.1:9000/mcp", None),
            server("v6", "http://[::1]:8080", Some("")),
            server("casa", "HTTP://LocalHost:3000", None),
        ])
        .unwrap();
        assert_eq!(ok[0], server("jira", "https://mcp.exemplo.com/mcp", Some("JIRA_TOKEN")));
        assert_eq!(ok[2].token_env, None);
        assert!(validate_mcp_servers(&[]).unwrap().is_empty());

        let bad = |s: McpServerRef| validate_mcp_servers(&[s]).unwrap_err();
        for name in ["", "Jira", "a b", "a__b", "ação", &"x".repeat(33), "agent_vision", "code_index"] {
            bad(server(name, "https://x.com", None));
        }
        // http:// só em loopback; nada de usuário, query ou fragmento.
        for url in [
            "ftp://x.com",
            "http://x.com",
            "http://127.0.0.1.nip.io",
            "http://localhost.exemplo.com",
            "https://u:p@x.com",
            "https://x.com/?token=1",
            "https://x.com/#a",
            "https://",
        ] {
            assert!(bad(server("s", url, None)).contains("servidor s"), "{url}");
        }
        for var in ["jira_token", "1TOKEN", "TOKEN-X", "TOKEN X", &format!("A{}", "B".repeat(64))] {
            bad(server("s", "https://x.com", Some(var)));
        }
        assert!(validate_mcp_servers(&[server("a", "https://x.com", None), server("a", "https://y.com", None)]).is_err());
        let many: Vec<McpServerRef> =
            (0..=MAX_MCP_SERVERS).map(|i| server(&format!("s{i}"), "https://x.com", None)).collect();
        assert!(validate_mcp_servers(&many).is_err());
        assert!(validate_mcp_servers(&many[..MAX_MCP_SERVERS]).is_ok());
    }

    #[test]
    fn loopback_confere_o_host_inteiro() {
        for url in ["http://localhost", "http://127.0.0.1:80/x", "http://127.9.9.9", "http://[::1]:8080/mcp"] {
            assert!(is_loopback_url(url), "{url}");
        }
        for url in ["http://127.evil.com", "http://localhost.evil.com", "http://10.0.0.1", "https://exemplo.com"] {
            assert!(!is_loopback_url(url), "{url}");
        }
    }
}

#[cfg(test)]
mod failure_tests {
    use super::FailureKind;

    #[test]
    fn reconhece_as_causas_comuns_de_falha() {
        assert_eq!(FailureKind::classify("API Error: 429 Too Many Requests"), Some(FailureKind::RateLimit));
        assert_eq!(FailureKind::classify("Claude AI usage limit reached|1764000000"), Some(FailureKind::RateLimit));
        assert_eq!(FailureKind::classify("Invalid API key · Please run /login"), Some(FailureKind::Auth));
        assert_eq!(FailureKind::classify("Prompt is too long"), Some(FailureKind::Context));
        // A contagem de tokens tem `429` dentro: é contexto, não limite de taxa.
        assert_eq!(FailureKind::classify("prompt is too long: 214290 tokens > 200000 maximum"), Some(FailureKind::Context));
        assert_eq!(FailureKind::classify("erro no pedido req_4011abc"), None);
        assert_eq!(FailureKind::classify("HTTP 401: credenciais"), Some(FailureKind::Auth));
        assert_eq!(FailureKind::classify("stream error: connect ECONNREFUSED 1.2.3.4:443"), Some(FailureKind::Network));
        assert_eq!(FailureKind::classify("o teste falhou"), None);
    }
}

/// Grupo de projetos. Os dois vetores de vínculo vêm de workspace_projects.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct Workspace {
    pub id: Uuid,
    pub name: String,
    pub instructions: String,
    pub defaults: ProjectDefaults,
    pub connections: Vec<String>,
    pub skills: Vec<String>,
    pub paused: bool,
    pub projects: Vec<Uuid>,
    pub shared_folders: bool,
    pub primary_for: Vec<Uuid>,
    pub revision: u32,
}

/// Pedido de uma conversa no espaço de trabalho (ADR 0056). As outras pastas e o mapa do espaço saem do cadastro,
/// nunca daqui.
#[derive(Debug, Clone, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(deny_unknown_fields)]
pub struct WorkspaceChatInput {
    pub prompt: String,
    pub agent: AgentKind,
    #[serde(default)]
    #[ts(optional)]
    pub model: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub effort: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub account: Option<String>,
    #[serde(default)]
    pub autonomy: Autonomy,
    // A pasta de um dos projetos do espaço.
    pub cwd: String,
    #[serde(default)]
    pub attachments: Vec<String>,
}
