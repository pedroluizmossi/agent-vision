//! O que o usuário cadastra: presets, modelos de tarefa, serviços, projetos e espaços de trabalho.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{AgentKind, Autonomy, McpServerRef, Task};
#[cfg(doc)]
use super::TaskSpec;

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

/// O que o usuário edita num preset; o daemon cuida de id e datas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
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

/// O que um projeto escolheu sobre os serviços (ADR 0082).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(deny_unknown_fields)]
pub struct ServicePrefs {
    /// Os serviços que aparecem no projeto, de qualquer projeto. `null`: todos.
    pub shown: Option<Vec<Uuid>>,
    /// As conversas do projeto cadastram serviços sem o clique do usuário.
    pub create: bool,
}

impl Default for ServicePrefs {
    fn default() -> Self {
        Self { shown: None, create: true }
    }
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

impl ServiceConfig {
    /// A chave de uma execução: a do projeto é o id do serviço; a de uma tarefa, na worktree dela (ADR 0037), deriva do par.
    pub fn run_id(service: Uuid, task: Option<Uuid>) -> Uuid {
        match task {
            None => service,
            // Dois ids aleatórios misturados: não repete o id de um serviço nem o de outro par.
            Some(task) => Uuid::from_u128(service.as_u128() ^ task.as_u128().rotate_left(17)),
        }
    }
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

/// Commit da branch do projeto e, se veio do merge de uma tarefa, qual (`GET /api/projects/{id}/commits`).
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProjectCommit {
    #[serde(flatten)]
    pub commit: crate::git::GitCommit,
    pub task: Option<Task>,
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
