//! As CLIs instaladas: modelos, contas, login e o cache da sessão.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{AgentKind, ModelPrice};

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
    /// Esforço usado quando nenhum é escolhido, se der para saber. `None`: desconhecido.
    #[serde(default)]
    pub default_effort: Option<String>,
    /// No modelo padrão, o esforço quando nem o modelo é escolhido, se for outro: a configuração da CLI pode prender um
    /// esforço ao modelo padrão dela (Oh My Pi e Antigravity).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub effort_without_model: Option<String>,
    /// Preço por milhão de tokens, quando a CLI informa (Oh My Pi).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<ModelPrice>,
    /// O usuário bloqueou o modelo ([`BlockedModels`]): tarefa nova não pode pedi-lo. Continua no catálogo
    /// para o custo e o histórico.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocked: bool,
}

/// O Code Mode (experimental) do Claude Code nas sessões novas (`Manager::code_mode`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct CodeModeSetting {
    pub enabled: bool,
    /// Os `settings.json` do Claude Code com o modo desligado: nas contas deles a CLI ignora a opção.
    pub blocked_by: Vec<String>,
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
    /// `effort` conta no Antigravity, em que o esforço é uma variante do modelo: bloquear a família vale para as variantes, e
    /// uma variante bloqueada (`gemini-4-neon-high`) vale para a família pedida com aquele esforço.
    pub fn blocks(&self, agent: AgentKind, model: &str, effort: Option<&str>) -> bool {
        let Some(ids) = self.models.get(&agent) else { return false };
        let has = |model: &str| ids.iter().any(|id| id == model);
        if agent != AgentKind::Agy {
            return has(model);
        }
        let (family, own) = crate::adapters::agy::split_variant(model).map_or((model, None), |(family, effort)| (family, Some(effort)));
        has(family) || effort.filter(|e| !e.is_empty()).or(own).map_or_else(|| has(model), |effort| has(&format!("{family}-{effort}")))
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
    /// O comando que entra nesta conta, para um terminal desta máquina.
    pub login: String,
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
