//! Manifesto de um plugin (`plugin.toml`) e o esquema das configurações dele.
//!
//! Tudo aqui é conteúdo **não confiável**: vem de uma pasta que qualquer um pode ter copiado para o
//! disco. Por isso a leitura é estrita (`deny_unknown_fields`, tetos de tamanho, nomes conferidos) e os
//! textos que vão para a tela (nome, descrição, rótulos) têm tamanho limitado e nenhum caractere de
//! controle. Validar não executa nada: o caminho do `command` é só resolvido e conferido.
//!
//! Regras do `command`: o primeiro item é o programa, um caminho relativo **dentro** da pasta do plugin
//! (sem `..`, e o caminho resolvido, com os links simbólicos seguidos, continua dentro da pasta) ou um
//! caminho absoluto (sem `..`) de um arquivo que existe. Os outros itens são argumentos.
//!
//! O esquema das configurações (`contributes.settings`) é um formato fechado, não JSON Schema livre:
//! `{"fields": [{"key", "label", "type", "options", "default", "description"}]}`, com `type` em
//! `text | number | boolean | select | projects | labels`. Campo secreto é recusado: a decisão 0011 proíbe segredo na
//! configuração de plugin (ela fica no banco em texto claro e aparece na tela).

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use av_core::Autonomy;
use av_core::chat_commands::{CommandText, PREFIX};
use av_core::connections::{ConnectionInput, ConnectionTransport, Credential, CredentialSource};
use av_core::integrations::ProviderId;
use av_core::workflows::MAX_COMMAND_NAME;
use av_core::providers::{Capability, ItemFeatures, ModelFeatures, ProviderInfo, PullFeatures, SpeechFeatures, SpeechModel, UrlRules, rules};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Nome do arquivo do manifesto dentro da pasta do plugin.
pub const MANIFEST_FILE: &str = "plugin.toml";
/// Teto do `plugin.toml`.
pub const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
/// Teto do arquivo do esquema de configurações.
pub const MAX_SCHEMA_BYTES: u64 = 64 * 1024;
/// Versões do protocolo entre daemon e plugin que este daemon entende.
pub const SUPPORTED_API: &[u32] = &[1];

const MAX_NAME: usize = 80;
const MAX_VERSION: usize = 32;
const MAX_DESCRIPTION: usize = 300;
const MAX_COMMAND_ITEMS: usize = 32;
const MAX_COMMAND_ITEM: usize = 1024;
const MAX_SCOPES: usize = 32;
const MAX_FIELDS: usize = 50;
const MAX_FIELD_KEY: usize = 64;
const MAX_LABEL: usize = 80;
const MAX_OPTIONS: usize = 50;
const MAX_OPTION_VALUE: usize = 200;
/// Eventos e conexões sugeridas por plugin.
const MAX_TRIGGERS: usize = 20;
const MAX_CONNECTIONS: usize = 10;
const MAX_CHAT_COMMANDS: usize = 20;
/// Itens de um campo de lista (`projects`, `labels`).
const MAX_LIST: usize = 200;
/// Teto de um valor de texto na configuração.
pub const MAX_TEXT_VALUE: usize = 4096;
/// Teto de uma mensagem de erro que vai para a tela (o erro do TOML cita trechos do arquivo).
const MAX_ERROR: usize = 600;

/// `id` válido: `^[a-z][a-z0-9-]{1,31}$` (a regra mora no core, que confere o `plugin_tools` dos presets).
pub fn valid_id(id: &str) -> bool {
    av_core::valid_plugin_id(id)
}

// ------------------------------------------------------------------ formato do arquivo

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    id: String,
    name: String,
    version: String,
    api: u32,
    #[serde(default)]
    description: Option<String>,
    command: Vec<String>,
    #[serde(default)]
    contributes: RawContributes,
    #[serde(default)]
    provides: Option<RawProvides>,
    #[serde(default)]
    rate_limit: Option<RateLimit>,
    #[serde(default)]
    permissions: RawPermissions,
    #[serde(default)]
    secrets: Vec<SecretField>,
    #[serde(default)]
    http: Vec<Site>,
}

/// `[[secrets]]`: um segredo que o plugin pede ao usuário, na tela de configuração dele. É só dele: o valor fica fora dos nomes do
/// cofre ([`crate::vault::Vault::plugin_secret`]) e chega ao processo em `AV_PLUGIN_<NOME>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretField {
    pub name: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Onde o usuário consegue o valor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Sem ele o plugin não abre.
    #[serde(default = "yes")]
    pub required: bool,
}

fn yes() -> bool {
    true
}

impl SecretField {
    pub fn env(&self) -> String {
        format!("AV_PLUGIN_{}", self.name)
    }
}

/// `[[http]]`: um site que o plugin chama por `http/request`, com um segredo dele posto pelo daemon. Ligar o plugin o libera.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
    #[serde(default)]
    pub scheme: super::http::Scheme,
}

const MAX_SECRETS: usize = 8;

fn check_secrets(mut secrets: Vec<SecretField>, sites: Vec<Site>) -> Result<(Vec<SecretField>, Vec<Site>), String> {
    if secrets.len() > MAX_SECRETS {
        return Err(format!("`secrets` aceita até {MAX_SECRETS} segredos"));
    }
    let mut names = std::collections::HashSet::new();
    for secret in &mut secrets {
        let name = secret.name.as_bytes();
        let valid = (1..=64).contains(&name.len()) && name[0].is_ascii_uppercase() && name.iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_');
        // As variáveis do próprio protocolo (`AV_PLUGIN_ID`, `AV_PLUGIN_API`).
        if !valid || matches!(secret.name.as_str(), "ID" | "API") {
            return Err("`secrets.name` usa A-Z, 0-9 e _, começando por letra, e não pode ser `ID` nem `API`".into());
        }
        if !names.insert(secret.name.clone()) {
            return Err(format!("`secrets` repete o nome {}", secret.name));
        }
        secret.label = clean_line("secrets.label", &secret.label, MAX_SOURCE_LABEL)?;
        if let Some(text) = &mut secret.description {
            *text = clean_line("secrets.description", text, MAX_SECRET_TEXT)?;
        }
        if secret.url.as_ref().is_some_and(|url| av_core::integrations::untrusted::url(&Value::String(url.clone())).is_empty()) {
            return Err("`secrets.url` só aceita endereços https://".into());
        }
    }
    super::http::validate_sites(&sites)?;
    if let Some(site) = sites.iter().find(|s| s.secret.as_ref().is_some_and(|name| !names.contains(name))) {
        return Err(format!("`http` de {} usa um segredo que o plugin não declara em `secrets`", site.host));
    }
    Ok((secrets, sites))
}

/// `[rate_limit]`: em que cabeçalhos da resposta o serviço diz o limite de uso. Quem os lê é o daemon; o plugin não os recebe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateLimit {
    pub limit: String,
    pub remaining: String,
    /// Quando renova: o instante em segundos desde 1970, ou quantos segundos faltam.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset: Option<String>,
    /// O nome do grupo de pedidos que divide o limite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
}

fn check_rate_limit(raw: RateLimit) -> Result<RateLimit, String> {
    let names = [Some(&raw.limit), Some(&raw.remaining), raw.reset.as_ref(), raw.resource.as_ref()];
    let valid = |n: &&String| !n.is_empty() && n.len() <= 64 && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    // Um cabeçalho de identidade não é um limite, e o valor dele iria para o banco.
    let private = |n: &&String| n.contains("cookie") || n.contains("auth") || n.contains("token");
    // O valor vai para o banco: só um cabeçalho que fala de limite, e nunca `location` ou `link`.
    let about = |n: &&String| n.contains("limit") || n.contains("quota");
    if names.iter().flatten().any(|n| !valid(n) || private(n) || !about(n)) {
        return Err("`rate_limit` aceita nomes de cabeçalho em minúsculas que falem de limite, como `x-ratelimit-limit`".into());
    }
    Ok(raw)
}

/// `[provides]`: o provedor que o plugin é, e o que ele atende (`docs/referencia/provedores.md`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProvides {
    #[serde(default)]
    provider: Option<String>,
    label: String,
    capabilities: Vec<Capability>,
    /// A chave da configuração com os hosts do usuário, separados por vírgula.
    #[serde(default)]
    extra_hosts: Option<String>,
    #[serde(default)]
    work_items: ItemFeatures,
    #[serde(default)]
    pulls: PullFeatures,
    #[serde(default)]
    models: ModelFeatures,
    #[serde(default)]
    speech: SpeechFeatures,
    #[serde(default)]
    remotes: Vec<rules::RemoteRule>,
    #[serde(default)]
    links: Vec<rules::LinkRule>,
    #[serde(default)]
    places: Vec<rules::PlaceRule>,
    #[serde(default)]
    creators: Vec<rules::CreatorRule>,
    #[serde(default)]
    separate_numbers: bool,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawContributes {
    #[serde(default)]
    actions: Vec<super::extensions::Action>,
    #[serde(default)]
    events: bool,
    #[serde(default)]
    waiting: bool,
    #[serde(default)]
    tools: bool,
    #[serde(default)]
    settings: Option<String>,
    #[serde(default)]
    work_items: Option<RawWorkItems>,
    #[serde(default)]
    triggers: Vec<TriggerContribution>,
    #[serde(default)]
    connections: Vec<SuggestedConnection>,
    #[serde(default)]
    chat_commands: Vec<ChatCommandContribution>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWorkItems {
    label: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawPermissions {
    #[serde(default)]
    network: bool,
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    max_autonomy: Option<Autonomy>,
}

// ------------------------------------------------------------------ manifesto validado

/// Manifesto lido e conferido. Os textos já estão limpos e dentro dos tetos.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Como está no manifesto (o que o usuário aprova e vê na tela).
    pub command: Vec<String>,
    pub contributes: Contributes,
    /// O provedor que o plugin é, também quando o manifesto só tem o `contributes.work_items` antigo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provides: Option<Provides>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate_limit: Option<RateLimit>,
    pub permissions: Permissions,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<SecretField>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub http: Vec<Site>,
    /// Programa do `command[0]` resolvido (links seguidos): o que o hospedeiro executa.
    #[serde(skip)]
    pub program: PathBuf,
    /// Esquema das configurações, se o plugin tem um.
    #[serde(skip)]
    pub settings_schema: Option<SettingsSchema>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Contributes {
    /// Propostas do autor. O usuário precisa aplicá-las na política do plugin.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<super::extensions::Action>,
    /// Recebe as mudanças das tarefas.
    pub events: bool,
    /// Junto com `events`: recebe também as linhas `waiting`, de quando uma tarefa passa a esperar o usuário.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub waiting: bool,
    /// Oferece ferramentas MCP aos agents.
    pub tools: bool,
    /// Arquivo do esquema das configurações, relativo à pasta do plugin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<String>,
    /// É uma fonte de work items (`work_items/*`); o id da fonte é o do plugin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_items: Option<WorkItemsContribution>,
    /// Os eventos que ele avisa (`triggers/fire`), para os gatilhos dos bots.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<TriggerContribution>,
    /// Servidores MCP que ele sugere ao criar uma conexão.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<SuggestedConnection>,
    /// Os comandos da conversa que ele oferece, `/<id do plugin>:<id>`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub chat_commands: Vec<ChatCommandContribution>,
}

/// `[[contributes.triggers]]`: um evento que pode disparar um bot. Só dispara o bot em que o usuário o escolheu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TriggerContribution {
    /// `^[a-z][a-z0-9_-]{0,63}$`.
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// `[[contributes.connections]]`: o rascunho de uma conexão. Nada é criado: o diálogo começa preenchido, e o usuário salva.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuggestedConnection {
    pub label: String,
    /// O nome da conexão, que vira o prefixo das ferramentas.
    pub name: String,
    pub transport: ConnectionTransport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<Credential>,
}

fn check_triggers(mut triggers: Vec<TriggerContribution>) -> Result<Vec<TriggerContribution>, String> {
    let mut ids = std::collections::HashSet::new();
    if triggers.len() > MAX_TRIGGERS {
        return Err(format!("`contributes.triggers` aceita até {MAX_TRIGGERS} eventos"));
    }
    for trigger in &mut triggers {
        let source = av_core::bots::PluginTrigger { plugin: "x".into(), trigger: trigger.id.clone() };
        if !source.valid() || !ids.insert(trigger.id.clone()) {
            return Err("`contributes.triggers`: id inválido ou repetido (use ^[a-z][a-z0-9_-]{0,63}$)".into());
        }
        trigger.label = clean_line("contributes.triggers.label", &trigger.label, MAX_LABEL)?;
        trigger.description = match trigger.description.take() {
            Some(d) if !d.trim().is_empty() => Some(clean_text("contributes.triggers.description", d.trim(), MAX_DESCRIPTION)?),
            _ => None,
        };
    }
    Ok(triggers)
}

/// `[[contributes.chat_commands]]`: um comando da conversa (ADR 0125). Só o usuário o roda. Com `workflow`, ele roda um da biblioteca do
/// usuário; sem, o plugin o atende (`chat/command`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatCommandContribution {
    /// `^[a-z0-9][a-z0-9-]{0,31}$`: o que vem depois do id do plugin.
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// O texto depois do comando: `none`, `optional` ou `required`.
    #[serde(default)]
    pub text: CommandText,
    /// O que escrever depois dele.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// As entradas do workflow que recebem o texto e o fim da conversa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<String>,
}

fn check_chat_commands(plugin: &str, mut commands: Vec<ChatCommandContribution>, permissions: &Permissions) -> Result<Vec<ChatCommandContribution>, String> {
    const AT: &str = "contributes.chat_commands";
    if commands.len() > MAX_CHAT_COMMANDS {
        return Err(format!("`{AT}` aceita até {MAX_CHAT_COMMANDS} comandos"));
    }
    if !commands.is_empty() && plugin == PREFIX {
        return Err(format!("o prefixo `/{PREFIX}:` é dos comandos do agent-vision: um plugin com este id não oferece comandos"));
    }
    let mut ids = std::collections::HashSet::new();
    for command in &mut commands {
        let b = command.id.as_bytes();
        let valid = (1..=MAX_COMMAND_NAME).contains(&b.len()) && b[0] != b'-' && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-');
        if !valid || !ids.insert(command.id.clone()) {
            return Err(format!("`{AT}`: id inválido ou repetido (use ^[a-z0-9][a-z0-9-]{{0,31}}$)"));
        }
        command.label = clean_line(&format!("{AT}.label"), &command.label, MAX_LABEL)?;
        for (key, text) in [("description", &mut command.description), ("hint", &mut command.hint)] {
            *text = match text.take() {
                Some(t) if !t.trim().is_empty() => Some(clean_text(&format!("{AT}.{key}"), t.trim(), MAX_DESCRIPTION)?),
                _ => None,
            };
        }
        if command.workflow.is_none() && (command.input.is_some() || command.conversation.is_some()) {
            return Err(format!("`{AT}`: `input` e `conversation` só valem com `workflow`"));
        }
        // Sem a entrada, o texto do usuário sumiria.
        if command.workflow.is_some() && command.input.is_none() && command.text != CommandText::None {
            return Err(format!("`{AT}`: com `workflow`, diga em `input` a entrada que recebe o texto, ou use `text = \"none\"`"));
        }
        // Apontar para um workflow é rodá-lo: vale o escopo e o teto de quem roda pela API.
        if command.workflow.is_some() && !permissions.scopes.iter().any(|s| s == "workflows:run") {
            return Err(format!("`{AT}` com `workflow` pede o escopo `workflows:run`"));
        }
    }
    Ok(commands)
}

/// Um plugin de fora só sugere um servidor HTTP, sem comando: uma conexão por comando roda como o usuário, fora do sandbox, e
/// não pode vir pronta de quem está preso nele.
fn check_connections(connections: Vec<SuggestedConnection>, official: bool) -> Result<Vec<SuggestedConnection>, String> {
    if connections.len() > MAX_CONNECTIONS {
        return Err(format!("`contributes.connections` aceita até {MAX_CONNECTIONS} conexões"));
    }
    connections.into_iter().map(|c| {
        let runs = matches!(c.transport, ConnectionTransport::Stdio { .. })
            || c.credential.as_ref().is_some_and(|c| matches!(c.source, CredentialSource::Command { .. }));
        if runs && !official {
            return Err("`contributes.connections` só aceita servidores HTTP, com a credencial numa variável ou no cofre".to_owned());
        }
        let label = clean_line("contributes.connections.label", &c.label, MAX_SOURCE_LABEL)?;
        let checked = av_core::connections::validate(ConnectionInput {
            name: c.name,
            description: String::new(),
            transport: c.transport,
            credential: c.credential,
            tools: Vec::new(),
            read_tools: None,
            everywhere: false,
            terminal: true,
            enabled: true,
            note: None,
        }).map_err(|e| format!("`contributes.connections`: {e}"))?;
        Ok(SuggestedConnection { label, name: checked.name, transport: checked.transport, credential: checked.credential })
    }).collect()
}

/// `[contributes] work_items = { label = "Jira" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkItemsContribution {
    /// Nome da fonte na tela (até [`MAX_SOURCE_LABEL`] caracteres).
    pub label: String,
}

/// O provedor de um plugin, já conferido.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Provides {
    pub provider: ProviderId,
    pub label: String,
    pub capabilities: Vec<Capability>,
    #[serde(skip)]
    pub extra_hosts: Option<String>,
    #[serde(skip)]
    pub work_items: ItemFeatures,
    #[serde(skip)]
    pub pulls: PullFeatures,
    #[serde(skip)]
    pub models: ModelFeatures,
    #[serde(skip)]
    pub speech: SpeechFeatures,
    #[serde(skip)]
    pub rules: UrlRules,
    /// `account/test` diz a conta sem depender da configuração.
    #[serde(skip)]
    pub reports_account: bool,
}

impl Provides {
    /// Como o core o vê, com os hosts que o usuário acrescentou na configuração.
    pub fn info(&self, plugin: &str, config: &Map<String, Value>, enabled: bool) -> ProviderInfo {
        let hosts = self.extra_hosts.as_ref().and_then(|key| config.get(key)).and_then(Value::as_str).unwrap_or_default();
        let hosts = av_official_plugins::hosts_in(hosts);
        ProviderInfo {
            id: self.provider.clone(),
            plugin: plugin.to_owned(),
            label: self.label.clone(),
            capabilities: self.capabilities.clone(),
            enabled,
            official: false,
            auto_pulls: false,
            cli: None,
            work_items: self.work_items.clone(),
            pulls: self.pulls.clone(),
            models: self.models.clone(),
            speech: self.speech.clone(),
            rules: self.rules.clone().with_hosts(&hosts),
        }
    }

    /// O domínio em que o login é conferido.
    pub fn login_host(&self) -> String {
        let host = self.rules.remotes.first().map(|r| r.host.clone()).unwrap_or_default();
        if self.reports_account { format!("api.{host}") } else { host }
    }
}

/// Lugares em que um provedor procura o modelo de pull request.
const MAX_TEMPLATES: usize = 10;
const MAX_SECRET_TEXT: usize = 200;
/// Modelos de reconhecimento de fala de um provedor, e o tamanho do id de um.
const MAX_SPEECH_MODELS: usize = 30;
const MAX_SPEECH_MODEL: usize = 100;
/// Teto do rótulo da fonte de work items.
pub const MAX_SOURCE_LABEL: usize = 40;

/// O que o plugin pede. Os escopos ficam em ordem e sem repetição, para comparar com o aprovado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permissions {
    #[serde(default)]
    pub network: bool,
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Teto da autonomia das tarefas que ele cria; só existe com `tasks:write` ou `workflows:run` (padrão `read_only`).
    #[serde(default)]
    pub max_autonomy: Option<Autonomy>,
}

impl Permissions {
    /// Escopos em ordem e sem repetição.
    pub fn normalized(mut self) -> Self {
        self.scopes.sort();
        self.scopes.dedup();
        self
    }
}

/// Só a versão do manifesto. Não depende de o programa do plugin existir nesta máquina, como [`load`].
pub(crate) fn version(dir: &Path) -> Option<String> {
    #[derive(Deserialize)]
    struct Versioned {
        version: String,
    }
    let text = read_limited(&dir.join(MANIFEST_FILE), MAX_MANIFEST_BYTES).ok()?;
    toml::from_str::<Versioned>(&text).ok().map(|found| found.version).filter(|version| version.len() <= MAX_VERSION)
}

/// Lê e confere `<dir>/plugin.toml`. `is_known_scope` diz quais escopos da API existem.
pub fn load(dir: &Path, is_known_scope: &dyn Fn(&str) -> bool) -> Result<Manifest, String> {
    let folder = dir
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("nome de pasta inválido")?;
    load_as(dir, Some(folder), is_known_scope)
}

/// Como [`load`], mas o `id` precisa ser igual a `folder` só quando ele vem. Sem `folder`, é a leitura de uma
/// pasta de origem (`av plugin validate`), que pode ter outro nome: instalada, ela vira `plugins/<id>`.
pub fn load_as(dir: &Path, folder: Option<&str>, is_known_scope: &dyn Fn(&str) -> bool) -> Result<Manifest, String> {
    let root = dir
        .canonicalize()
        .map_err(|e| format!("não deu para abrir a pasta do plugin: {e}"))?;
    let text = read_limited(&dir.join(MANIFEST_FILE), MAX_MANIFEST_BYTES)?;
    let raw: RawManifest = toml::from_str(&text).map_err(|e| clip_error(&format!("{MANIFEST_FILE} inválido: {e}")))?;

    if !valid_id(&raw.id) {
        return Err("`id` precisa seguir ^[a-z][a-z0-9-]{1,31}$".into());
    }
    if let Some(folder) = folder
        && raw.id != folder
    {
        return Err(format!("`id` ({}) precisa ser igual ao nome da pasta ({})", raw.id, clip(folder, 64)));
    }
    let name = clean_line("name", &raw.name, MAX_NAME)?;
    if raw.version.is_empty()
        || raw.version.len() > MAX_VERSION
        || !raw.version.chars().all(|c| c.is_ascii_alphanumeric() || ".+-".contains(c))
    {
        return Err(format!("`version` precisa ter de 1 a {MAX_VERSION} caracteres entre letras, números, `.`, `+` e `-`"));
    }
    if !SUPPORTED_API.contains(&raw.api) {
        return Err(format!("`api` = {} não é suportada (este daemon entende {:?})", raw.api, SUPPORTED_API));
    }
    let description = match raw.description {
        Some(d) if !d.trim().is_empty() => Some(clean_text("description", d.trim(), MAX_DESCRIPTION)?),
        _ => None,
    };
    super::extensions::validate_actions(&raw.contributes.actions).map_err(|e|e.to_string())?;
    if raw.contributes.actions.iter().any(|a| a.native_browser) {
        return Err("`native_browser` é só dos plugins que já vêm com o app".into());
    }
    let program = check_command(&root, &raw.command)?;

    let permissions = check_permissions(raw.permissions, is_known_scope)?;
    let chat_commands = check_chat_commands(&raw.id, raw.contributes.chat_commands, &permissions)?;

    if super::embedded::get(&raw.id).is_some() {
        return Err(format!("o id `{}` é de um plugin que já vem com o app", raw.id));
    }
    let work_items = match raw.contributes.work_items {
        Some(w) => {
            Some(WorkItemsContribution { label: clean_line("contributes.work_items.label", &w.label, MAX_SOURCE_LABEL)? })
        }
        None => None,
    };

    let settings_schema = match &raw.contributes.settings {
        Some(file) => {
            let path = inside(&root, file, "contributes.settings")?;
            let text = read_limited(&path, MAX_SCHEMA_BYTES)?;
            Some(SettingsSchema::parse(&text)?)
        }
        None => None,
    };

    if raw.contributes.waiting && !raw.contributes.events {
        return Err("`contributes.waiting` só vale com `contributes.events`".into());
    }
    let provides = match (raw.provides, &work_items) {
        (Some(_), Some(_)) => return Err("use `[provides]` ou `contributes.work_items`, não os dois".into()),
        (Some(p), None) => Some(check_provides(&raw.id, p, false)?),
        // A forma antiga: só a capacidade de itens, para todo projeto.
        (None, Some(w)) => Some(Provides {
            provider: ProviderId::new(raw.id.clone())?,
            label: w.label.clone(),
            capabilities: vec![Capability::WorkItems],
            extra_hosts: None,
            work_items: ItemFeatures::default(),
            pulls: PullFeatures::default(),
            models: ModelFeatures::default(),
            speech: SpeechFeatures::default(),
            rules: UrlRules::default(),
            reports_account: false,
        }),
        (None, None) => None,
    };

    let (secrets, http) = check_secrets(raw.secrets, raw.http)?;
    Ok(Manifest {
        id: raw.id,
        name,
        version: raw.version,
        api: raw.api,
        description,
        command: raw.command,
        contributes: Contributes {
            actions: raw.contributes.actions,
            events: raw.contributes.events,
            waiting: raw.contributes.waiting,
            tools: raw.contributes.tools,
            settings: raw.contributes.settings,
            work_items,
            triggers: check_triggers(raw.contributes.triggers)?,
            connections: check_connections(raw.contributes.connections, false)?,
            chat_commands,
        },
        provides,
        rate_limit: raw.rate_limit.map(check_rate_limit).transpose()?,
        permissions,
        secrets,
        http,
        program,
        settings_schema,
    })
}

fn check_provides(id: &str, mut raw: RawProvides, official: bool) -> Result<Provides, String> {
    let provider = raw.provider.unwrap_or_else(|| id.to_owned());
    // Um provedor com o id de outro receberia as tarefas e os vínculos dele.
    if !official && provider != id {
        return Err("`provides.provider` precisa ser o id do plugin".into());
    }
    if raw.capabilities.is_empty() {
        return Err("`provides.capabilities` precisa ter pelo menos uma capacidade".into());
    }
    let mut capabilities: Vec<Capability> = Vec::with_capacity(raw.capabilities.len());
    for capability in raw.capabilities {
        if !capabilities.contains(&capability) {
            capabilities.push(capability);
        }
    }
    // O login do git é um comando que roda como o usuário, fora do sandbox.
    if !official && capabilities.contains(&Capability::GitAuth) {
        return Err("`git_auth` só vale para os plugins que vêm com o app".into());
    }
    if raw.work_items.filters.iter().any(|f| !matches!(f.as_str(), "mine" | "sprint")) || raw.work_items.closed_states.len() > MAX_OPTIONS {
        return Err("`provides.work_items` tem um filtro desconhecido ou estados demais".into());
    }
    let labels = &mut raw.work_items.appearance.labels;
    for (language, texts) in [("en", &mut labels.en), ("pt", &mut labels.pt)] {
        for (key, text) in [("item", &mut texts.item), ("comment", &mut texts.comment), ("board", &mut texts.board)] {
            if let Some(value) = text {
                *value = clean_line(&format!("provides.work_items.appearance.labels.{language}.{key}"), value, MAX_SOURCE_LABEL)?;
            }
        }
    }
    let relative = |path: &String| path.len() <= 200 && !path.contains(['\\', ':']) && path.split('/').all(|part| !matches!(part, "" | "." | ".."));
    if raw.pulls.templates.len() > MAX_TEMPLATES || !raw.pulls.templates.iter().all(relative) {
        return Err(format!("`provides.pulls.templates` aceita até {MAX_TEMPLATES} caminhos relativos, com `/`"));
    }
    // O app abre estes endereços no navegador.
    let https = |url: &Option<String>| url.as_ref().is_none_or(|u| !av_core::integrations::untrusted::url(&Value::String(u.clone())).is_empty());
    if !https(&raw.models.site) || !https(&raw.models.keys) {
        return Err("`provides.models` só aceita endereços https://".into());
    }
    let models = &mut raw.speech.models;
    if models.len() > MAX_SPEECH_MODELS {
        return Err(format!("`provides.speech.models` aceita até {MAX_SPEECH_MODELS} modelos"));
    }
    for at in 0..models.len() {
        let id = clean_line("provides.speech.models.id", &models[at].id, MAX_SPEECH_MODEL)?;
        if models[..at].iter().any(|other| other.id == id) {
            return Err("`provides.speech.models` tem dois modelos com o mesmo `id`".into());
        }
        models[at] = SpeechModel { label: clean_line("provides.speech.models.label", &models[at].label, MAX_SOURCE_LABEL)?, id };
    }
    let rules = UrlRules { remotes: raw.remotes, links: raw.links, places: raw.places, creators: raw.creators, separate_numbers: raw.separate_numbers };
    if !official {
        rules.validate()?;
    }
    // Sem um endereço a que o login pertença, só o próprio plugin sabe se ele serve.
    let reports_account = capabilities.contains(&Capability::Account) && (capabilities.contains(&Capability::GitAuth) || rules.remotes.is_empty());
    Ok(Provides {
        provider: ProviderId::new(provider)?,
        label: clean_line("provides.label", &raw.label, MAX_SOURCE_LABEL)?,
        capabilities,
        extra_hosts: raw.extra_hosts,
        work_items: raw.work_items,
        pulls: raw.pulls,
        models: raw.models,
        speech: raw.speech,
        rules,
        reports_account,
    })
}

/// O manifesto de um plugin compilado com o daemon: mesmo formato, sem pasta nem programa.
pub(crate) fn embedded(text: &str, schema: &str) -> Result<Manifest, String> {
    let raw: RawManifest = toml::from_str(text).map_err(|e| e.to_string())?;
    super::extensions::validate_actions(&raw.contributes.actions).map_err(|e| e.to_string())?;
    let provides = raw.provides.map(|p| check_provides(&raw.id, p, true)).transpose()?;
    let permissions = check_permissions(raw.permissions, &super::is_known_scope)?;
    Ok(Manifest {
        name: raw.name,
        version: raw.version,
        api: raw.api,
        description: raw.description,
        command: raw.command,
        contributes: Contributes {
            actions: raw.contributes.actions,
            events: raw.contributes.events,
            waiting: raw.contributes.waiting,
            tools: raw.contributes.tools,
            settings: raw.contributes.settings,
            work_items: None,
            triggers: check_triggers(raw.contributes.triggers)?,
            connections: check_connections(raw.contributes.connections, true)?,
            chat_commands: check_chat_commands(&raw.id, raw.contributes.chat_commands, &permissions)?,
        },
        provides,
        rate_limit: raw.rate_limit.map(check_rate_limit).transpose()?,
        permissions,
        // O login de um oficial é do daemon (`embedded.rs`).
        secrets: Vec::new(),
        http: Vec::new(),
        program: PathBuf::new(),
        settings_schema: Some(SettingsSchema::parse(schema)?),
        id: raw.id,
    })
}

fn check_permissions(raw: RawPermissions, is_known_scope: &dyn Fn(&str) -> bool) -> Result<Permissions, String> {
    if raw.scopes.len() > MAX_SCOPES {
        return Err(format!("`permissions.scopes` aceita até {MAX_SCOPES} escopos"));
    }
    if let Some(unknown) = raw.scopes.iter().find(|s| !is_known_scope(s)) {
        return Err(format!("escopo desconhecido em `permissions.scopes`: {}", clip(unknown, 64)));
    }
    let permissions = Permissions { network: raw.network, scopes: raw.scopes, max_autonomy: raw.max_autonomy }.normalized();
    let creates_tasks = permissions.scopes.iter().any(|s| matches!(s.as_str(), "tasks:write" | "workflows:run"));
    match (creates_tasks, permissions.max_autonomy) {
        (false, Some(_)) => Err("`permissions.max_autonomy` só vale com os escopos `tasks:write` ou `workflows:run`".into()),
        (true, None) => Ok(Permissions { max_autonomy: Some(Autonomy::ReadOnly), ..permissions }),
        _ => Ok(permissions),
    }
}

/// Confere o `command` e devolve o programa resolvido.
fn check_command(root: &Path, command: &[String]) -> Result<PathBuf, String> {
    let Some(program) = command.first() else {
        return Err("`command` precisa ter pelo menos o programa".into());
    };
    if command.len() > MAX_COMMAND_ITEMS {
        return Err(format!("`command` aceita até {MAX_COMMAND_ITEMS} itens"));
    }
    if command.iter().any(|item| item.len() > MAX_COMMAND_ITEM || item.chars().any(char::is_control)) {
        return Err(format!("os itens de `command` têm até {MAX_COMMAND_ITEM} bytes e nenhum caractere de controle"));
    }
    if program.trim().is_empty() {
        return Err("o programa de `command` está vazio".into());
    }
    // Os pacotes oficiais usam estes nomes absolutos do Linux. Não passe por um shell
    // nem aceite comandos arbitrários do PATH indicados pelo manifesto.
    #[cfg(windows)]
    if let Some(name) = match program.as_str() {
        "/usr/bin/python3" => Some("python.exe"),
        "/usr/bin/node" => Some("node.exe"),
        _ => None,
    } {
        return which::which(name).ok().and_then(|p| p.canonicalize().ok())
            .ok_or_else(|| format!("instale {name} no PATH do daemon"));
    }
    let path = Path::new(program);
    if path.components().any(|c| c == Component::ParentDir) {
        return Err("o programa de `command` não pode ter `..`".into());
    }
    if path.is_absolute() {
        let resolved = path
            .canonicalize()
            .map_err(|_| format!("o programa {} não existe", clip(program, 200)))?;
        if !resolved.is_file() {
            return Err(format!("o programa {} não é um arquivo", clip(program, 200)));
        }
        return Ok(resolved);
    }
    // O mesmo pacote serve aos dois sistemas: `bin/nome` é o programa do Linux, e `bin/nome.exe`, o do Windows.
    #[cfg(windows)]
    if let Ok(windows) = inside(root, &format!("{program}.exe"), "command") {
        return Ok(windows);
    }
    inside(root, program, "command")
}

/// Resolve `relative` dentro de `root` (já canônico) e confere que continua lá depois de seguir os
/// links simbólicos. O arquivo precisa existir.
fn inside(root: &Path, relative: &str, field: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    if relative.is_empty()
        || path.is_absolute()
        || path.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(format!("`{field}` precisa ser um caminho relativo dentro da pasta do plugin, sem `..`"));
    }
    let resolved = root
        .join(path)
        .canonicalize()
        .map_err(|_| format!("`{field}`: {} não existe na pasta do plugin", clip(relative, 200)))?;
    if !resolved.starts_with(root) {
        return Err(format!("`{field}`: {} aponta para fora da pasta do plugin", clip(relative, 200)));
    }
    // `data/` é a pasta gravável do plugin e fica fora do resumo da aprovação: código ou esquema dali
    // mudaria sem pedir aprovação de novo.
    if resolved.starts_with(root.join("data")) {
        return Err(format!("`{field}`: {} não pode ficar em `data/`", clip(relative, 200)));
    }
    if !resolved.is_file() {
        return Err(format!("`{field}`: {} não é um arquivo", clip(relative, 200)));
    }
    Ok(resolved)
}

/// Lê um arquivo de texto com teto de tamanho. Link simbólico é recusado.
fn read_limited(path: &Path, max: u64) -> Result<String, String> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("arquivo");
    let meta = std::fs::symlink_metadata(path).map_err(|_| format!("{name} não encontrado"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("{name} precisa ser um arquivo comum (sem link simbólico)"));
    }
    if meta.len() > max {
        return Err(format!("{name} passa do limite de {} KiB", max / 1024));
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(max + 1).read_to_string(&mut text))
        .map_err(|e| format!("não deu para ler {name}: {e}"))?;
    if text.len() as u64 > max {
        return Err(format!("{name} passa do limite de {} KiB", max / 1024));
    }
    Ok(text)
}

// ------------------------------------------------------------------ esquema das configurações

/// Esquema das configurações de um plugin: uma lista fechada de campos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsSchema {
    pub fields: Vec<SettingField>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingField {
    /// `^[a-z][a-z0-9_]{0,63}$`.
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: FieldKind,
    /// Só em `select`: as escolhas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<SelectOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Só faz sentido num projeto (o nome dele no serviço): fica fora da configuração geral.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number,
    Boolean,
    Select,
    /// Uma lista de projetos cadastrados, pelo id. A tela mostra os projetos para marcar.
    Projects,
    /// Uma lista de etiquetas de tarefa.
    Labels,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}

/// Marcas de campo secreto que o esquema recusa com mensagem clara (em vez de "campo desconhecido").
const SECRET_MARKERS: &[&str] = &["secret", "password", "sensitive", "writeOnly"];
const SECRET_TYPES: &[&str] = &["secret", "password"];

impl SettingsSchema {
    pub fn parse(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text).map_err(|e| clip_error(&format!("esquema de configurações inválido: {e}")))?;
        if let Some(fields) = value.get("fields").and_then(Value::as_array) {
            for field in fields {
                let key = field.get("key").and_then(Value::as_str).unwrap_or("?");
                let marked = SECRET_MARKERS.iter().any(|m| field.get(*m).is_some_and(|v| v != &Value::Bool(false)))
                    || field.get("type").and_then(Value::as_str).is_some_and(|t| SECRET_TYPES.contains(&t));
                if marked {
                    return Err(format!(
                        "o campo `{}` é secreto: configuração de plugin não aceita segredo",
                        clip(key, MAX_FIELD_KEY)
                    ));
                }
            }
        }
        let schema: SettingsSchema =
            serde_json::from_value(value).map_err(|e| clip_error(&format!("esquema de configurações inválido: {e}")))?;
        schema.validate()
    }

    fn validate(mut self) -> Result<Self, String> {
        if self.fields.len() > MAX_FIELDS {
            return Err(format!("o esquema aceita até {MAX_FIELDS} campos"));
        }
        let mut keys = std::collections::HashSet::new();
        for field in &mut self.fields {
            let key_ok = field.key.len() <= MAX_FIELD_KEY
                && field.key.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                && field.key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            if !key_ok {
                return Err(format!("a chave `{}` precisa seguir ^[a-z][a-z0-9_]{{0,63}}$", clip(&field.key, MAX_FIELD_KEY)));
            }
            if !keys.insert(field.key.clone()) {
                return Err(format!("a chave `{}` se repete no esquema", field.key));
            }
            field.label = clean_line("label", &field.label, MAX_LABEL)?;
            field.description = match field.description.take() {
                Some(d) if !d.trim().is_empty() => Some(clean_text("description", d.trim(), MAX_DESCRIPTION)?),
                _ => None,
            };
            match field.kind {
                FieldKind::Select => {
                    if field.options.is_empty() || field.options.len() > MAX_OPTIONS {
                        return Err(format!("o campo `{}` precisa de 1 a {MAX_OPTIONS} opções", field.key));
                    }
                    let mut values = std::collections::HashSet::new();
                    for option in &mut field.options {
                        if option.value.is_empty() || option.value.len() > MAX_OPTION_VALUE || option.value.chars().any(char::is_control) {
                            return Err(format!("opção inválida no campo `{}`", field.key));
                        }
                        if !values.insert(option.value.clone()) {
                            return Err(format!("a opção `{}` se repete no campo `{}`", clip(&option.value, 64), field.key));
                        }
                        option.label = clean_line("label", &option.label, MAX_LABEL)?;
                    }
                }
                _ if !field.options.is_empty() => {
                    return Err(format!("o campo `{}` só pode ter `options` se for `select`", field.key));
                }
                _ => {}
            }
            if let Some(default) = &field.default {
                field.check(default).map_err(|e| format!("`default` do campo `{}`: {e}", field.key))?;
            }
        }
        Ok(self)
    }

    /// Confere os valores contra o esquema e devolve o objeto completo: os campos que faltam ganham o
    /// `default` (sem `default`, ficam de fora). Chave desconhecida é erro.
    pub fn validate_values(&self, values: &Map<String, Value>) -> Result<Map<String, Value>, String> {
        if let Some(unknown) = values.keys().find(|k| !self.fields.iter().any(|f| &f.key == *k)) {
            return Err(format!("configuração desconhecida: {}", clip(unknown, MAX_FIELD_KEY)));
        }
        let mut out = Map::new();
        for field in &self.fields {
            match values.get(&field.key).filter(|v| !v.is_null()) {
                Some(value) => {
                    field.check(value).map_err(|e| format!("{}: {e}", field.key))?;
                    out.insert(field.key.clone(), value.clone());
                }
                None => {
                    if let Some(default) = &field.default {
                        out.insert(field.key.clone(), default.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    /// Confere só as chaves presentes (sem preencher `default`): um ajuste parcial, como o de um
    /// projeto, que se sobrepõe a outro conjunto de valores. Chave desconhecida é erro; `null` sai.
    pub fn check_values(&self, values: &Map<String, Value>) -> Result<Map<String, Value>, String> {
        let mut out = Map::new();
        for (key, value) in values.iter().filter(|(_, v)| !v.is_null()) {
            let field = self
                .fields
                .iter()
                .find(|f| &f.key == key)
                .ok_or_else(|| format!("configuração desconhecida: {}", clip(key, MAX_FIELD_KEY)))?;
            field.check(value).map_err(|e| format!("{}: {e}", field.key))?;
            out.insert(key.clone(), value.clone());
        }
        Ok(out)
    }

    /// O que vale guardar das configurações: as chaves conferidas que diferem do `default`. Assim um
    /// `default` novo de uma versão seguinte do plugin chega aos campos que o usuário não mudou.
    pub fn to_store(&self, values: &Map<String, Value>) -> Result<Map<String, Value>, String> {
        let mut out = self.check_values(values)?;
        out.retain(|key, value| {
            let field = self.fields.iter().find(|f| &f.key == key);
            field.is_some_and(|f| !f.project_only && f.default.as_ref() != Some(value))
        });
        Ok(out)
    }

    /// Os valores guardados que ainda valem pelo esquema atual (o manifesto pode ter mudado), com o
    /// `default` no lugar dos que faltam ou deixaram de valer.
    pub fn effective(&self, stored: &Map<String, Value>) -> Map<String, Value> {
        self.fields
            .iter()
            .filter(|field| !field.project_only)
            .filter_map(|field| {
                let value = stored
                    .get(&field.key)
                    .filter(|v| field.check(v).is_ok())
                    .or(field.default.as_ref())?;
                Some((field.key.clone(), value.clone()))
            })
            .collect()
    }
}

impl SettingField {
    fn check(&self, value: &Value) -> Result<(), String> {
        match (self.kind, value) {
            (FieldKind::Text, Value::String(s)) if s.chars().count() <= MAX_TEXT_VALUE => Ok(()),
            (FieldKind::Text, Value::String(_)) => Err(format!("texto com mais de {MAX_TEXT_VALUE} caracteres")),
            (FieldKind::Number, Value::Number(n)) if n.as_f64().is_some_and(f64::is_finite) => Ok(()),
            (FieldKind::Boolean, Value::Bool(_)) => Ok(()),
            (FieldKind::Select, Value::String(s)) if self.options.iter().any(|o| &o.value == s) => Ok(()),
            (FieldKind::Select, Value::String(_)) => Err("valor fora das opções".into()),
            // O projeto apagado fica na lista: tirá-lo faria um filtro de um projeto só passar a valer para todos.
            (FieldKind::Projects | FieldKind::Labels, Value::Array(items)) => {
                let valid = |v: &Value| v.as_str().is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= MAX_OPTION_VALUE && !s.chars().any(char::is_control));
                if items.len() <= MAX_LIST && items.iter().all(valid) { Ok(()) } else { Err(format!("lista com mais de {MAX_LIST} itens, ou com um item vazio ou longo demais")) }
            }
            _ => Err(format!("valor do tipo errado (esperado {})", self.kind.as_str())),
        }
    }
}

impl FieldKind {
    fn as_str(self) -> &'static str {
        match self {
            FieldKind::Text => "text",
            FieldKind::Number => "number",
            FieldKind::Boolean => "boolean",
            FieldKind::Select => "select",
            FieldKind::Projects => "projects",
            FieldKind::Labels => "labels",
        }
    }
}

// ------------------------------------------------------------------ textos

/// Uma linha de texto para a tela: sem caracteres de controle, de 1 a `max` caracteres.
fn clean_line(field: &str, text: &str, max: usize) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > max || text.chars().any(char::is_control) {
        return Err(format!("`{field}` precisa ter de 1 a {max} caracteres, sem caracteres de controle"));
    }
    Ok(text.to_owned())
}

/// Texto de várias linhas: só a quebra de linha passa entre os caracteres de controle.
fn clean_text(field: &str, text: &str, max: usize) -> Result<String, String> {
    if text.chars().count() > max || text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(format!("`{field}` aceita até {max} caracteres, sem caracteres de controle"));
    }
    Ok(text.to_owned())
}

/// Corta um texto vindo do plugin para caber numa mensagem.
pub(crate) fn clip(text: &str, max: usize) -> String {
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    match clean.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &clean[..i]),
        None => clean,
    }
}

/// Mensagem de erro para a tela: sem controle (fora a quebra de linha) e com teto.
pub(crate) fn clip_error(text: &str) -> String {
    let clean: String = text.chars().filter(|c| !c.is_control() || *c == '\n').collect();
    match clean.char_indices().nth(MAX_ERROR) {
        Some((i, _)) => format!("{}…", &clean[..i]),
        None => clean,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use av_core::providers::{ItemAppearance, ItemColor, ItemIcon, ItemTexts};
    use serde_json::json;

    fn known(scope: &str) -> bool {
        super::super::is_known_scope(scope)
    }

    const VALIDO: &str = r#"
id = "workflow"
name = "Gerenciador de workflow"
version = "0.1.0"
api = 1
description = "Move as tarefas pelo quadro."
command = ["bin/plugin", "--modo", "stdio"]

[contributes]
events = true
tools = true
settings = "settings.schema.json"

[permissions]
network = false
scopes = ["tasks:write", "tasks:read", "events:read", "tasks:read"]
max_autonomy = "full"
"#;

    const ESQUEMA: &str = r#"{"fields": [
        {"key": "board", "label": "Quadro", "type": "select", "options": [{"value": "a", "label": "A"}, {"value": "b", "label": "B"}], "default": "a"},
        {"key": "limit", "label": "Limite", "type": "number", "default": 3, "description": "Quantas por vez"},
        {"key": "dry", "label": "Simular", "type": "boolean"},
        {"key": "prefix", "label": "Prefixo", "type": "text"}
    ]}"#;

    /// Pasta `<tmp>/<id>` com o manifesto, o programa e o esquema.
    fn plugin_dir(base: &Path, id: &str, manifest: &str) -> PathBuf {
        let dir = base.join(id);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin/plugin"), "#!/bin/sh\n").unwrap();
        std::fs::write(dir.join("settings.schema.json"), ESQUEMA).unwrap();
        std::fs::write(dir.join(MANIFEST_FILE), manifest).unwrap();
        dir
    }

    fn erro(manifest: &str) -> String {
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", manifest);
        load(&dir, &known).unwrap_err()
    }

    #[test]
    fn manifesto_valido_normaliza_os_escopos_e_resolve_o_programa() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", VALIDO);
        let m = load(&dir, &known).unwrap();
        assert_eq!(m.id, "workflow");
        assert_eq!(m.name, "Gerenciador de workflow");
        assert_eq!(m.command, ["bin/plugin", "--modo", "stdio"]);
        assert_eq!(m.permissions.scopes, ["events:read", "tasks:read", "tasks:write"]);
        assert_eq!(m.permissions.max_autonomy, Some(Autonomy::Full));
        assert_eq!(m.program, dir.canonicalize().unwrap().join("bin/plugin"));
        assert!(m.contributes.events && m.contributes.tools);
        assert_eq!(m.settings_schema.unwrap().fields.len(), 4);
    }

    #[test]
    fn sugere_telas_e_recusa_contador_fora_delas() {
        let com = VALIDO.replace("tools = true", r#"tools = true
actions = [{id="painel",label="Painel",location="screen",sidebar=true,badge=true,window=true}]"#);
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", &com);
        let m = load(&dir, &known).unwrap();
        assert!(m.contributes.actions[0].window);
        // O contador fica no botão da faixa: não depende mais do link lateral, que saiu do app.
        let dir = plugin_dir(tmp.path(), "sem-link", &com.replace("sidebar=true,", "").replace("id = \"workflow\"", "id = \"sem-link\""));
        assert!(load(&dir, &known).unwrap().contributes.actions[0].badge);
        assert!(erro(&com.replace("screen", "palette")).contains("ação inválida"));
        assert!(erro(&com.replace("window=true", "window=true,native_browser=true")).contains("já vêm com o app"));
    }

    #[test]
    fn aparencia_da_fonte_de_itens() {
        let com = |appearance: &str| format!("{VALIDO}\n[provides]\nlabel = \"Jira\"\ncapabilities = [\"work_items\"]\n{appearance}");
        let of = |manifest: &str| {
            let tmp = tempfile::tempdir().unwrap();
            let dir = plugin_dir(tmp.path(), "workflow", manifest);
            load(&dir, &known).unwrap().provides.unwrap().work_items.appearance
        };
        assert_eq!(of(&com("")), ItemAppearance::default(), "sem declarar, a genérica");
        let own = of(&com("[provides.work_items.appearance]\nicon = \"board\"\ncolor = \"cyan\"\nlabels.pt.item = \" Item do Jira \""));
        assert_eq!((own.icon, own.color), (ItemIcon::Board, ItemColor::Cyan));
        assert_eq!(own.labels.pt.item.as_deref(), Some("Item do Jira"));
        assert_eq!(own.labels.en, ItemTexts::default());

        let ruim = |line: &str| erro(&com(&format!("[provides.work_items.appearance]\n{line}")));
        assert!(ruim("color = \"#ff0000\"").contains("#ff0000"));
        assert!(ruim("icon = \"foguete\"").contains("foguete"));
        assert!(ruim("labels.fr.item = \"Ticket\"").contains("fr"));
        assert!(ruim("labels.en.board = \"\"").contains("labels.en.board"));
        assert!(ruim(&format!("labels.pt.comment = \"{}\"", "x".repeat(MAX_SOURCE_LABEL + 1))).contains("labels.pt.comment"));
    }

    #[test]
    fn modelos_de_fala_com_nome_e_sem_repetir() {
        let com = |speech: &str| format!("{VALIDO}\n[provides]\nlabel = \"Whisper\"\ncapabilities = [\"speech\"]\n[provides.speech]\n{speech}");
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", &com("streaming = true\nmodels = [{ id = \"v3\", label = \" Large v3 \" }]"));
        let speech = load(&dir, &known).unwrap().provides.unwrap().speech;
        assert_eq!(speech, SpeechFeatures { streaming: true, models: vec![SpeechModel { id: "v3".into(), label: "Large v3".into() }] });
        assert!(erro(&com("models = [{ id = \"a\", label = \"A\" }, { id = \"a\", label = \"B\" }]")).contains("mesmo `id`"));
        assert!(erro(&com("models = [{ id = \"\", label = \"A\" }]")).contains("models.id"));
        assert!(erro(&com("url = \"x\"")).contains("url"));
    }

    #[test]
    fn segredos_e_sites_so_os_do_proprio_plugin() {
        let com = |text: &str| format!("{VALIDO}\n{text}");
        let key = "[[secrets]]\nname = \"API_KEY\"\nlabel = \" Chave \"\nurl = \"https://x.com/chaves\"\n";
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", &com(&format!("{key}[[http]]\nhost = \"api.x.com\"\nsecret = \"API_KEY\"\nscheme = {{ header = \"x-api-key\" }}")));
        let manifest = load(&dir, &known).unwrap();
        let secret = &manifest.secrets[0];
        assert_eq!((secret.env().as_str(), secret.label.as_str(), secret.required), ("AV_PLUGIN_API_KEY", "Chave", true));
        assert_eq!(manifest.http[0].scheme, super::super::http::Scheme::Header("x-api-key".into()));
        // Um nome só: nada de caminho do cofre, de outro plugin ou de variável do daemon.
        for name in ["ID", "API", "api_key", "1KEY", "outro/API_KEY", "outro.API_KEY", "A-B", ""] {
            assert!(erro(&com(&format!("[[secrets]]\nname = \"{name}\"\nlabel = \"x\""))).contains("secrets.name"), "{name}");
        }
        assert!(erro(&com(&format!("{key}{key}"))).contains("repete"));
        assert!(erro(&com("[[secrets]]\nname = \"A\"\nlabel = \"x\"\nurl = \"http://x.com\"")).contains("https://"));
        assert!(erro(&com("[[secrets]]\nname = \"A\"\nlabel = \"x\"\nsource = { from = \"vault\", name = \"jira\" }")).contains("source"));
        assert!(erro(&com("[[http]]\nhost = \"api.x.com\"\nsecret = \"DE_OUTRO\"")).contains("não declara"));
        for host in ["http://127.0.0.1:7317", "localhost", "10.0.0.1", "*.x.com", "API.x.com"] {
            assert!(erro(&com(&format!("[[http]]\nhost = \"{host}\""))).contains("http"), "{host}");
        }
        assert!(erro(&com("[[http]]\nhost = \"api.x.com\"\nscheme = { header = \"host\" }")).contains("cabeçalho"));
    }

    #[test]
    fn capacidade_repetida_vale_uma_vez_na_ordem_do_manifesto() {
        let manifest = format!("{VALIDO}\n[provides]\nlabel = \"Jira\"\ncapabilities = [\"work_items\", \"pulls\", \"work_items\"]\n");
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", &manifest);
        assert_eq!(load(&dir, &known).unwrap().provides.unwrap().capabilities, [Capability::WorkItems, Capability::Pulls]);
    }

    #[test]
    fn contribuicao_de_work_items_com_rotulo() {
        let com = VALIDO.replace("tools = true", "tools = true\nwork_items = { label = \"Jira\" }");
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", &com);
        assert_eq!(load(&dir, &known).unwrap().contributes.work_items, Some(WorkItemsContribution { label: "Jira".into() }));
        assert!(erro(&VALIDO.replace("tools = true", "tools = true\nwork_items = { label = \"\" }")).contains("work_items.label"));
        let longo = format!("tools = true\nwork_items = {{ label = \"{}\" }}", "x".repeat(MAX_SOURCE_LABEL + 1));
        assert!(erro(&VALIDO.replace("tools = true", &longo)).contains("work_items.label"));
        assert!(erro(&VALIDO.replace("tools = true", "tools = true\nwork_items = { label = \"J\", extra = 1 }")).contains("extra"));
        // `github` é o id da embutida.
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "github", &com.replace("id = \"workflow\"", "id = \"github\""));
        assert!(load(&dir, &known).unwrap_err().contains("github"));
    }

    #[test]
    fn tasks_write_sem_autonomia_fica_em_so_leitura() {
        let manifesto = VALIDO.replace("max_autonomy = \"full\"\n", "");
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", &manifesto);
        assert_eq!(load(&dir, &known).unwrap().permissions.max_autonomy, Some(Autonomy::ReadOnly));
    }

    #[test]
    fn autonomia_sem_tasks_write_e_recusada() {
        let manifesto = VALIDO.replace("\"tasks:write\", ", "");
        assert!(erro(&manifesto).contains("max_autonomy"));
    }

    #[test]
    fn comandos_da_conversa_so_com_id_curto_e_o_escopo_de_quem_roda_workflow() {
        let t = tempfile::tempdir().unwrap();
        let parse = |extra: &str| load(&plugin_dir(&t.path().join(uuid::Uuid::new_v4().to_string()), "workflow", &format!("{VALIDO}\n{extra}")), &known);
        let base = "[[contributes.chat_commands]]\nid = \"sync\"\nlabel = \"Sincronizar\"\n";
        let ok = parse(base).unwrap().contributes.chat_commands;
        assert_eq!((ok[0].id.as_str(), ok[0].text, ok[0].workflow.as_ref()), ("sync", CommandText::Optional, None));
        for (extra, wanted) in [
            (format!("{base}{base}"), "repetido"),
            (base.replace("sync", "Sync"), "id inválido"),
            (base.replace("sync", &"x".repeat(33)), "id inválido"),
            (format!("{base}input = \"a\"\n"), "só valem com `workflow`"),
            (format!("{base}workflow = \"w\"\n"), "diga em `input`"),
            (format!("{base}workflow = \"w\"\ninput = \"a\"\n"), "workflows:run"),
            (format!("{base}atalho = true\n"), "atalho"),
        ] {
            let why = parse(&extra).unwrap_err();
            assert!(why.contains(wanted), "{extra}: {why}");
        }
    }

    #[test]
    fn workflows_run_aceita_max_autonomy_e_cai_para_so_leitura_sem_ela() {
        let com = VALIDO.replace("\"tasks:write\", ", "\"workflows:run\", ");
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", &com);
        assert_eq!(load(&dir, &known).unwrap().permissions.max_autonomy, Some(Autonomy::Full));

        let sem = com.replace("max_autonomy = \"full\"\n", "");
        let tmp2 = tempfile::tempdir().unwrap();
        let dir2 = plugin_dir(tmp2.path(), "workflow", &sem);
        assert_eq!(load(&dir2, &known).unwrap().permissions.max_autonomy, Some(Autonomy::ReadOnly));
    }

    #[test]
    fn campo_desconhecido_e_recusado() {
        assert!(erro(&format!("extra = 1\n{VALIDO}")).contains("extra"));
        let em_permissoes = VALIDO.replace("network = false", "network = false\ndomains = [\"x.com\"]");
        assert!(erro(&em_permissoes).contains("domains"));
    }

    #[test]
    fn id_diferente_da_pasta_e_recusado() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "outro", VALIDO);
        assert!(load(&dir, &known).unwrap_err().contains("nome da pasta"));
    }

    #[test]
    fn id_fora_do_padrao_e_recusado() {
        for id in ["W", "1abc", "a", "com_sublinhado", &"a".repeat(33)] {
            assert!(!valid_id(id), "{id}");
        }
        assert!(valid_id("ab") && valid_id("meu-plugin-2"));
        assert!(erro(&VALIDO.replace("id = \"workflow\"", "id = \"Workflow\"")).contains("`id`"));
    }

    #[test]
    fn api_desconhecida_e_recusada() {
        assert!(erro(&VALIDO.replace("api = 1", "api = 2")).contains("api"));
    }

    #[test]
    fn command_saindo_da_pasta_por_ponto_ponto_e_recusado() {
        assert!(erro(&VALIDO.replace("\"bin/plugin\"", "\"../fora\"")).contains(".."));
        assert!(erro(&VALIDO.replace("\"bin/plugin\"", "\"bin/../../fora\"")).contains(".."));
        assert!(erro(&VALIDO.replace("\"bin/plugin\"", "\"/usr/../bin/sh\"")).contains(".."));
    }

    #[test]
    fn command_saindo_da_pasta_por_link_simbolico_e_recusado() {
        let tmp = tempfile::tempdir().unwrap();
        let fora = tmp.path().join("fora.sh");
        std::fs::write(&fora, "#!/bin/sh\n").unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", &VALIDO.replace("bin/plugin", "bin/link"));
        if !av_fake_cli::symlink(&fora, &dir.join("bin/link")) {
            return;
        }
        assert!(load(&dir, &known).unwrap_err().contains("fora da pasta"));
        // Link que fica dentro da pasta vale.
        std::fs::remove_file(dir.join("bin/link")).unwrap();
        av_fake_cli::symlink(&dir.join("bin/plugin"), &dir.join("bin/link"));
        assert!(load(&dir, &known).is_ok());
    }

    #[test]
    fn command_absoluto_precisa_existir() {
        let tmp = tempfile::tempdir().unwrap();
        // Absoluto nos dois sistemas (`/nao/existe` no Windows não tem unidade, e não é absoluto ali).
        let ausente = format!("{:?}", tmp.path().join("nao/existe/plugin").display().to_string());
        assert!(erro(&VALIDO.replace("\"bin/plugin\"", &ausente)).contains("não existe"));
        let programa = tmp.path().join("programa");
        std::fs::write(&programa, "").unwrap();
        let manifesto = VALIDO.replace("\"bin/plugin\"", &format!("{:?}", programa.display().to_string()));
        let dir = plugin_dir(tmp.path(), "workflow", &manifesto);
        assert_eq!(load(&dir, &known).unwrap().program, programa.canonicalize().unwrap());
    }

    #[test]
    fn command_vazio_e_recusado() {
        assert!(erro(&VALIDO.replace("[\"bin/plugin\", \"--modo\", \"stdio\"]", "[]")).contains("command"));
    }

    #[test]
    fn as_esperas_so_valem_para_quem_recebe_as_mudancas() {
        let com = |events: &str| VALIDO.replace("events = true", events);
        let waiting = |manifest: &str| {
            let tmp = tempfile::tempdir().unwrap();
            load(&plugin_dir(tmp.path(), "workflow", manifest), &known).unwrap().contributes.waiting
        };
        assert!(!waiting(VALIDO) && waiting(&com("events = true\nwaiting = true")));
        assert!(erro(&com("waiting = true")).contains("contributes.events"));
    }

    #[test]
    fn escopo_desconhecido_e_recusado() {
        assert!(erro(&VALIDO.replace("\"events:read\"", "\"tudo:root\"")).contains("tudo:root"));
    }

    #[test]
    fn descricao_longa_e_recusada() {
        let longa = "x".repeat(301);
        assert!(erro(&VALIDO.replace("Move as tarefas pelo quadro.", &longa)).contains("description"));
    }

    #[test]
    fn manifesto_grande_demais_e_recusado() {
        let grande = format!("{VALIDO}\n# {}\n", "x".repeat(MAX_MANIFEST_BYTES as usize));
        assert!(erro(&grande).contains("limite"));
    }

    #[test]
    fn esquema_com_campo_secreto_e_recusado() {
        for campo in [
            r#"{"key": "token", "label": "Token", "type": "text", "secret": true}"#,
            r#"{"key": "token", "label": "Token", "type": "password"}"#,
        ] {
            let err = SettingsSchema::parse(&format!(r#"{{"fields": [{campo}]}}"#)).unwrap_err();
            assert!(err.contains("secreto"), "{err}");
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", VALIDO);
        std::fs::write(dir.join("settings.schema.json"), r#"{"fields": [{"key": "k", "label": "K", "type": "text", "secret": true}]}"#).unwrap();
        assert!(load(&dir, &known).unwrap_err().contains("secreto"));
    }

    #[test]
    fn esquema_grande_demais_ou_fora_da_pasta_e_recusado() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", VALIDO);
        std::fs::write(dir.join("settings.schema.json"), " ".repeat(MAX_SCHEMA_BYTES as usize + 1)).unwrap();
        assert!(load(&dir, &known).unwrap_err().contains("limite"));
        assert!(erro(&VALIDO.replace("settings.schema.json", "../x.json")).contains(".."));
    }

    #[test]
    fn esquema_confere_tipos_opcoes_e_padroes() {
        let erro = |s: &str| SettingsSchema::parse(s).unwrap_err();
        assert!(erro(r#"{"fields": [{"key": "a", "label": "A", "type": "select"}]}"#).contains("opções"));
        assert!(erro(r#"{"fields": [{"key": "a", "label": "A", "type": "text", "options": [{"value": "x", "label": "X"}]}]}"#).contains("select"));
        assert!(erro(r#"{"fields": [{"key": "a", "label": "A", "type": "number", "default": "3"}]}"#).contains("default"));
        assert!(erro(r#"{"fields": [{"key": "a", "label": "A", "type": "text"}, {"key": "a", "label": "B", "type": "text"}]}"#).contains("repete"));
        assert!(erro(r#"{"fields": [{"key": "A", "label": "A", "type": "text"}]}"#).contains("chave"));
        assert!(erro(r#"{"fields": [{"key": "a", "label": "A", "type": "json"}]}"#).contains("inválido"));
        assert!(erro(r#"{"fields": [], "extra": 1}"#).contains("extra"));
    }

    #[test]
    fn campos_de_lista_guardam_o_que_ja_nao_existe_e_recusam_o_vazio() {
        let schema = SettingsSchema::parse(r#"{"fields": [{"key": "projects", "label": "P", "type": "projects", "default": []}, {"key": "labels", "label": "E", "type": "labels"}]}"#).unwrap();
        let obj = |v: Value| v.as_object().unwrap().clone();
        let ok = json!({ "projects": ["/apagado"], "labels": ["urgente", "infra"] });
        assert_eq!(Value::Object(schema.effective(&obj(ok.clone()))), ok);
        for bad in [json!({ "labels": [" "] }), json!({ "labels": "urgente" }), json!({ "projects": [1] })] {
            assert!(schema.validate_values(&obj(bad)).is_err());
        }
    }

    #[test]
    fn plugin_declara_eventos_e_sugere_so_servidor_http() {
        let tmp = tempfile::tempdir().unwrap();
        let with = |extra: &str| {
            let dir = plugin_dir(tmp.path(), "workflow", &format!("{VALIDO}\n{extra}"));
            load(&dir, &known)
        };
        let ok = with(r#"
[[contributes.triggers]]
id = "alerta_novo"
label = "Alerta novo"
[[contributes.connections]]
label = "Sentry"
name = "sentry"
transport = { kind = "http", url = "https://mcp.sentry.dev/mcp" }
credential = { source = { from = "env", var = "SENTRY_TOKEN" }, target = { to = "bearer" } }
"#).unwrap();
        assert_eq!((ok.contributes.triggers[0].id.as_str(), ok.contributes.connections[0].name.as_str()), ("alerta_novo", "sentry"));
        let refused = [
            ("[[contributes.triggers]]\nid = \"A\"\nlabel = \"x\"", "id inválido"),
            ("[[contributes.triggers]]\nid = \"a\"\nlabel = \"x\"\n[[contributes.triggers]]\nid = \"a\"\nlabel = \"y\"", "repetido"),
            ("[[contributes.connections]]\nlabel = \"X\"\nname = \"x\"\ntransport = { kind = \"stdio\", command = [\"sh\"] }", "só aceita servidores HTTP"),
            ("[[contributes.connections]]\nlabel = \"X\"\nname = \"x\"\ntransport = { kind = \"http\", url = \"https://x.com/mcp\" }\ncredential = { source = { from = \"command\", command = [\"sh\"] }, target = { to = \"bearer\" } }", "só aceita servidores HTTP"),
        ];
        for (extra, why) in refused {
            let error = with(extra).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }

    #[test]
    fn valores_sao_conferidos_contra_o_esquema() {
        let schema = SettingsSchema::parse(ESQUEMA).unwrap();
        let obj = |v: Value| v.as_object().unwrap().clone();
        let ok = schema.validate_values(&obj(json!({ "limit": 5, "dry": true }))).unwrap();
        assert_eq!(Value::Object(ok), json!({ "board": "a", "limit": 5, "dry": true }));
        assert!(schema.validate_values(&obj(json!({ "board": "z" }))).unwrap_err().contains("opções"));
        assert!(schema.validate_values(&obj(json!({ "limit": "5" }))).unwrap_err().contains("tipo"));
        assert!(schema.validate_values(&obj(json!({ "outra": 1 }))).unwrap_err().contains("desconhecida"));
        let longo = "x".repeat(MAX_TEXT_VALUE + 1);
        assert!(schema.validate_values(&obj(json!({ "prefix": longo }))).is_err());
    }

    #[test]
    fn ajuste_parcial_nao_preenche_default_e_guardar_tira_o_default() {
        let schema = SettingsSchema::parse(ESQUEMA).unwrap();
        let obj = |v: Value| v.as_object().unwrap().clone();
        let parcial = schema.check_values(&obj(json!({ "dry": true, "prefix": null }))).unwrap();
        assert_eq!(Value::Object(parcial), json!({ "dry": true }));
        assert!(schema.check_values(&obj(json!({ "outra": 1 }))).unwrap_err().contains("desconhecida"));
        let guardar = schema.to_store(&obj(json!({ "board": "a", "limit": 5, "dry": false }))).unwrap();
        assert_eq!(Value::Object(guardar), json!({ "limit": 5, "dry": false }));
    }

    #[test]
    fn host_proprio_colado_como_endereco_ganha_as_regras() {
        let github = super::super::embedded::get("github").unwrap().manifest.provides.as_ref().unwrap();
        let config = json!({ "hosts": "https://Git.Empresa.com/, outro.com" }).as_object().unwrap().clone();
        let info = github.info("github", &config, true);
        let hosts: Vec<&str> = info.rules.remotes.iter().map(|r| r.host.as_str()).collect();
        assert!(hosts.contains(&"git.empresa.com") && hosts.contains(&"outro.com"), "{hosts:?}");
    }

    #[test]
    fn programa_ou_esquema_em_data_e_recusado() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = plugin_dir(tmp.path(), "workflow", &VALIDO.replace("bin/plugin", "data/run"));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data/run"), "#!/bin/sh\n").unwrap();
        assert!(load(&dir, &known).unwrap_err().contains("data/"));
    }

    #[test]
    fn erro_do_toml_vem_cortado_e_sem_controle() {
        let err = erro(&format!("id = \"workflow\"\nname = \"\u{1b}[31m{}", "x".repeat(2000)));
        assert!(err.chars().count() <= MAX_ERROR + 1);
        assert!(!err.contains('\u{1b}'));
    }
}
