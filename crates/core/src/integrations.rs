//! Os itens de trabalho dos projetos: issues, work items e o que mais um provedor ([`crate::providers`]) listar.
//!
//! O core cuida do que vale para qualquer fonte: que fonte atende cada projeto, o formato do id, as listas guardadas por
//! um minuto, as imagens e o filtro do que volta. Quem fala com o serviço é o plugin do provedor, pelos pedidos
//! `work_items/*` (contrato em `docs/referencia/provedores.md`).
//!
//! # Regras
//!
//! - **Nenhum serviço tem nome aqui.** O que uma fonte tem a mais sai de [`crate::providers::ItemFeatures`].
//! - **A fonte de um projeto é o plugin que diz** (`work_items/source`), pelo remote ou pela configuração dele. A que não
//!   atende esse pedido vale para todo projeto cadastrado ([`ProjectRef::id`]).
//! - **O que volta é conteúdo não confiável** ([`untrusted`]): só os campos conhecidos, com tetos, e o provedor é sempre
//!   o de quem respondeu.
//! - **A chave da fonte** (`key`) diz o recorte: dois projetos com a mesma chave veem o mesmo board e dividem as listas.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::cache::TtlCache;
use crate::providers::{self, Capability, ProviderInfo, Providers};

/// Id da fonte de um item (`github`, `azure_devops` ou o id de uma fonte externa, como um plugin):
/// texto no formato `[a-z][a-z0-9_-]{1,31}`.
///
/// É um texto, e não um enum, para que provedores novos caibam sem mexer aqui. O JSON é o
/// mesmo de quando era um enum (`"github"`, `"azure_devops"`): tarefas e filtros antigos continuam
/// valendo. O id é do provedor, não do plugin que o atende (`azure_devops` é do plugin `azure-devops`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "IntegrationProvider")]
pub struct ProviderId(String);

// À mão (e não `#[serde(try_from)]`, que o ts-rs não entende): texto no JSON, conferido na leitura.
impl Serialize for ProviderId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ProviderId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl ProviderId {

    /// Confere o formato. Erro com a mensagem para a API.
    pub fn new(id: impl Into<String>) -> std::result::Result<Self, String> {
        let id = id.into();
        if valid_provider_id(&id) { Ok(Self(id)) } else { Err(format!("provedor inválido: {}", clip_id(&id))) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

}

/// `[a-z][a-z0-9_-]{1,31}`.
pub fn valid_provider_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (2..=32).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-')
}

fn clip_id(id: &str) -> String {
    id.chars().filter(|c| !c.is_control()).take(40).collect()
}

impl TryFrom<String> for ProviderId {
    type Error = String;
    fn try_from(value: String) -> std::result::Result<Self, String> {
        Self::new(value)
    }
}

impl From<ProviderId> for String {
    fn from(value: ProviderId) -> Self {
        value.0
    }
}


impl std::str::FromStr for ProviderId {
    type Err = String;
    fn from_str(value: &str) -> std::result::Result<Self, String> {
        Self::new(value)
    }
}

impl std::fmt::Display for ProviderId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}


impl PartialEq<&str> for ProviderId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}
/// Uma issue, um work item, um cartão: o item de trabalho de uma fonte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItem {
    pub provider: ProviderId,
    /// Número da issue ou id do work item.
    pub id: String,
    pub title: String,
    /// Tipo na fonte (`Bug`, `User Story`), se ela tem.
    pub kind: Option<String>,
    pub state: Option<String>,
    /// Página do item no navegador.
    pub url: String,
    /// Labels ou tags.
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    pub updated_at: Option<String>,
    /// Coluna do board.
    #[serde(default)]
    pub column: Option<String>,
    /// Descrição em Markdown. Só vem ao buscar um item; a lista não traz.
    pub body: Option<String>,
    /// Item pai (Feature, Epic).
    #[serde(default)]
    pub parent: Option<WorkItemRelative>,
    /// Itens filhos (as Tasks de uma User Story). Só ao buscar um item.
    #[serde(default)]
    pub children: Vec<WorkItemRelative>,
    /// Os últimos comentários, do mais antigo ao mais novo. Só ao buscar um item.
    #[serde(default)]
    pub comments: Vec<WorkItemComment>,
    /// Os arquivos anexados ao item. Só ao buscar um item.
    #[serde(default)]
    pub attachments: Vec<WorkItemAttachment>,
    /// 1 é a mais alta.
    #[serde(default)]
    pub priority: Option<u32>,
    /// Marcado como bloqueado no campo próprio da fonte (as tags são com quem mostra).
    #[serde(default)]
    pub blocked: bool,
    /// Por que está bloqueado. Só ao buscar um item.
    #[serde(default)]
    pub blocked_reason: Option<String>,
    /// Quando entrou no estado atual. `updated_at` muda com qualquer edição.
    #[serde(default)]
    pub state_changed_at: Option<String>,
    #[serde(default)]
    pub due_at: Option<String>,
    #[serde(default)]
    pub comment_count: Option<u32>,
    /// Iteração, sem o nome do projeto na frente.
    #[serde(default)]
    pub sprint: Option<String>,
    #[serde(default)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    /// Itens relacionados, sem hierarquia. Só ao buscar um item.
    #[serde(default)]
    pub related: Vec<WorkItemRelative>,
    /// Pull requests vinculados. Só ao buscar um item.
    #[serde(default)]
    pub pulls: Vec<WorkItemPull>,
}

impl WorkItem {
    /// O item como a lista mostra: sem descrição, filhos, relacionados, comentários nem anexos.
    fn summary(self) -> Self {
        WorkItem {
            body: None,
            children: Vec::new(),
            comments: Vec::new(),
            attachments: Vec::new(),
            blocked_reason: None,
            related: Vec::new(),
            pulls: Vec::new(),
            ..self
        }
    }
}

/// Pull request vinculado a um work item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemPull {
    pub number: u64,
    /// Vazio quando a fonte não diz de que repositório ele é.
    pub url: Option<String>,
}

/// Pai ou filho de um work item, com o que basta para mostrar e abrir.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemRelative {
    pub id: String,
    pub title: String,
    pub kind: Option<String>,
    pub state: Option<String>,
    pub url: String,
}

/// Comentário de uma issue ou work item, em Markdown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemComment {
    pub author: Option<String>,
    pub created_at: Option<String>,
    pub body: String,
}

/// Arquivo anexado a um work item, para abrir no navegador.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemAttachment {
    pub name: String,
    /// Em bytes, quando a fonte diz.
    pub size: Option<u64>,
    pub url: String,
}

/// Imagem do corpo ou dos comentários de um item. O tipo sai dos bytes, nunca do que a fonte diz.
#[derive(Debug, Clone)]
pub struct ItemImage {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

/// Um estado para o qual o item pode ir (`GET .../work-items/{item}/states`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemState {
    /// O que vai em `set_state` (`closed`, o nome do estado).
    pub id: String,
    pub label: String,
    /// É o estado atual do item.
    pub current: bool,
}

/// O projeto cuja fonte se consulta. `id` é `None` numa pasta fora dos projetos cadastrados (o
/// comentário de uma tarefa avulsa): só as fontes que saem do remote valem ali.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRef {
    pub id: Option<Uuid>,
    pub path: PathBuf,
    pub name: String,
}

impl From<crate::model::Project> for ProjectRef {
    fn from(project: crate::model::Project) -> Self {
        Self { id: Some(project.id), path: project.path.into(), name: project.name }
    }
}

impl From<PathBuf> for ProjectRef {
    fn from(path: PathBuf) -> Self {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Self { id: None, path, name }
    }
}
/// Quantos comentários o item traz (os mais recentes).
const COMMENT_LIMIT: usize = 10;
/// Tamanho máximo de cada comentário, em caracteres: o texto vem de outras pessoas e vai para o prompt.
const COMMENT_CHARS: usize = 4000;
/// Quantos filhos o item traz.
const CHILDREN_LIMIT: usize = 50;
const RELATED_LIMIT: usize = 30;
const PULLS_LIMIT: usize = 20;
const REASON_CHARS: usize = 200;

fn comment_of(author: Option<String>, created_at: Option<String>, body: &str) -> Option<WorkItemComment> {
    let body = body.trim();
    if body.is_empty() {
        return None;
    }
    let mut text: String = body.chars().take(COMMENT_CHARS).collect();
    if text.len() < body.len() {
        text.push('…');
    }
    Some(WorkItemComment { author, created_at, body: text })
}

/// Estado do CI no último commit da branch padrão.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum CiState {
    Success,
    Failure,
    Pending,
    #[default]
    None,
}

/// Resumo do repositório de um projeto, na hospedagem dele.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub struct RepoStatus {
    pub project_id: Uuid,
    pub repo: String,
    pub url: String,
    pub default_branch: Option<String>,
    pub ci: CiState,
    /// Link de um dos checks da branch padrão, com preferência por falhas.
    pub ci_url: Option<String>,
    pub open_prs: u64,
    pub my_prs: u64,
    pub my_prs_failing: u64,
    pub review_requested: u64,
    pub open_issues: u64,
    pub pushed_at: Option<String>,
    /// A página de cada contagem, quando o provedor diz.
    #[serde(default)]
    pub links: RepoLinks,
    pub error: Option<String>,
}

/// As páginas das contagens de [`RepoStatus`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct RepoLinks {
    pub open_prs: Option<String>,
    pub my_prs: Option<String>,
    pub my_prs_failing: Option<String>,
    pub review_requested: Option<String>,
    pub open_issues: Option<String>,
}

/// Uma fonte de itens disponível para um projeto, para a UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct IntegrationInfo {
    pub provider: ProviderId,
    /// Nome da fonte para a tela (`GitHub`, `Azure DevOps`, `Jira`).
    pub name: String,
    /// O recorte do projeto (`dono/repo`, `org/projeto/time`), ou o nome da fonte.
    pub label: String,
    /// Repositório ou board no navegador; vazio numa fonte sem página.
    pub url: String,
    /// A fonte pode ser consultada: a CLI que guarda o login, se ela usa uma, foi encontrada.
    pub available: bool,
    /// A CLI que guarda o login; vazio quando a fonte não usa uma.
    pub binary: String,
    /// Dá para filtrar pela sprint atual.
    #[serde(default)]
    pub sprint: bool,
    /// Dá para filtrar pelos itens de quem está logado.
    #[serde(default)]
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IntegrationError {
    #[error("nenhuma integração de {0} vale para este projeto; confira as configurações")]
    NotConfigured(String),
    /// O plugin que atende o provedor está desligado: nome e id dele.
    #[error("a integração {0} está desligada; ligue o plugin {1} em Configurações → Plugins")]
    Off(String, String),
    #[error("{0} não oferece isso")]
    Unsupported(String),
    /// Falta o servidor, o programa ou o login nesta máquina.
    #[error("{0}")]
    NotReady(String),
    #[error("item não encontrado: {0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    /// O repositório existe, mas as issues dele estão desligadas no serviço: a fonte deixa de valer.
    #[error("{0}")]
    IssuesDisabled(String),
    /// O destino mudou desde que a operação começou.
    #[error("{0}")]
    Conflict(String),
    /// O serviço falhou (sem login, sem acesso, rede) ou respondeu fora do formato.
    #[error("{0}")]
    Service(String),
    #[error("{0}")]
    Other(String),
}

impl From<anyhow::Error> for IntegrationError {
    fn from(e: anyhow::Error) -> Self {
        IntegrationError::Other(format!("{e:#}"))
    }
}

type Result<T> = std::result::Result<T, IntegrationError>;

/// Id só de dígitos, com `#` opcional na frente.
pub fn numeric_item_id(raw: &str) -> Option<String> {
    let id = raw.trim().trim_start_matches('#');
    (!id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_owned())
}

/// Id de uma fonte qualquer: `[A-Za-z0-9._:#/-]{1,128}`.
pub fn text_item_id(raw: &str) -> Option<String> {
    let id = raw.trim();
    (!id.is_empty()
        && id.len() <= 128
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'#' | b'/' | b'-')))
    .then(|| id.to_owned())
}

/// Teto do nome de um estado pedido.
const STATE_CHARS: usize = 128;

/// Quantos itens a lista devolve.
pub const LIST_LIMIT: usize = 50;
/// Páginas de uma lista.
const PAGES: usize = 5;
const CURSOR_BYTES: usize = 512;
/// Prazo de uma lista inteira, com as páginas dela.
const TIMEOUT: Duration = Duration::from_secs(30);

/// Por quanto tempo o texto de um item aberto serve para conferir as imagens dele.
const TEXTS_TTL: Duration = Duration::from_secs(300);
const TEXTS_LIMIT: usize = 32;
const IMAGE_DOWNLOADS: usize = 3;
const IMAGE_BYTES: usize = 10 * 1024 * 1024;
/// Tamanho máximo do endereço de uma imagem pedida.
const IMAGE_URL_CHARS: usize = 4096;
const ATTACHMENTS_LIMIT: usize = 50;

/// Por quanto tempo um repositório com as issues desligadas fica fora das fontes sem perguntar de novo.
const ISSUES_OFF_TTL: Duration = Duration::from_secs(6 * 3600);

/// As colunas do board mudam pouco.
const COLUMNS_TTL: Duration = Duration::from_secs(300);
const COLUMNS_LIMIT: usize = 50;
const COLUMN_CHARS: usize = 128;

/// Filtros que valem só para uma consulta, no lugar dos da configuração. `None`: o que a configuração disser.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Filters {
    pub mine: Option<bool>,
    pub sprint: Option<bool>,
}

impl Filters {
    fn value(self) -> Value {
        let mut out = json!({});
        for (name, on) in [("mine", self.mine), ("sprint", self.sprint)] {
            if let Some(on) = on {
                out[name] = json!(on);
            }
        }
        out
    }
}

/// A fonte de um provedor num projeto, já com o recorte.
struct Source {
    info: ProviderInfo,
    /// O projeto como o plugin o recebe.
    project: Value,
    filters: Value,
    key: String,
    label: String,
    url: String,
    sprint: bool,
}

/// Os itens dos projetos, com as listas guardadas por um minuto.
pub struct Integrations {
    providers: Arc<Providers>,
    /// Chave: (fonte, recorte, busca).
    lists: TtlCache<(ProviderId, String, String), Vec<WorkItem>>,
    /// Corpo e comentários dos itens abertos há pouco, para conferir as imagens pedidas. Chave: (fonte, recorte, item).
    texts: TtlCache<(ProviderId, String, String), Arc<str>>,
    /// Um item pode ter dezenas de imagens.
    downloads: tokio::sync::Semaphore,
    /// Colunas do board. Chave: (fonte, recorte).
    columns: TtlCache<(ProviderId, String), Vec<String>>,
    /// Recortes que responderam que as issues estão desligadas, e quando.
    issues_off: std::sync::Mutex<HashMap<(ProviderId, String), Instant>>,
}

impl Integrations {
    pub fn new(providers: Arc<Providers>) -> Self {
        Self {
            providers,
            lists: TtlCache::new(Duration::from_secs(60)),
            texts: TtlCache::new(TEXTS_TTL),
            downloads: tokio::sync::Semaphore::new(IMAGE_DOWNLOADS),
            columns: TtlCache::new(COLUMNS_TTL),
            issues_off: std::sync::Mutex::new(HashMap::new()),
        }
    }

    /// Esquece o que foi guardado: a configuração de um provedor mudou, ou ele foi ligado ou desligado.
    pub fn forget(&self) {
        self.issues_off.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.lists.retain(|_| false);
        self.columns.retain(|_| false);
        self.texts.retain(|_| false);
    }

    /// O usuário pode restringir um plugin a alguns projetos.
    fn serves(&self, provider: &ProviderId, project: &ProjectRef) -> bool {
        self.providers.host().is_some_and(|host| host.serves(provider, project.id))
    }

    async fn call(&self, source: &Source, method: &str, mut params: Value) -> Result<Value> {
        params["project"] = source.project.clone();
        params["filters"] = source.filters.clone();
        self.providers.call(&source.info.id, Capability::WorkItems, method, params).await
    }

    fn malformed(&self, source: &Source, method: &str, why: &str) -> IntegrationError {
        if let Some(host) = self.providers.host() {
            host.warn(&source.info.id, &format!("resposta de {method} fora do formato: {why}"));
        }
        IntegrationError::Service(format!("{}: resposta de {method} fora do formato ({why})", source.info.label))
    }

    /// A fonte do provedor no projeto, ou `None` se ele não vale ali.
    async fn source(&self, info: ProviderInfo, project: &ProjectRef, remote: Option<&providers::Remote>, filters: Filters) -> Result<Option<Source>> {
        let mut source = Source {
            key: format!("{}:{}", info.id, project.id.unwrap_or_default()),
            label: info.label.clone(),
            url: String::new(),
            sprint: false,
            project: providers::project_value(project, remote),
            filters: filters.value(),
            info,
        };
        if !source.info.work_items.source {
            return Ok(project.id.is_some().then_some(source));
        }
        let reply = self.call(&source, "work_items/source", json!({})).await?;
        let found = &reply["source"];
        if found.is_null() {
            return Ok(None);
        }
        source.key = found["key"].as_str().filter(|k| !k.is_empty() && k.len() <= 1024).map(str::to_owned)
            .ok_or_else(|| self.malformed(&source, "work_items/source", "falta `key`"))?;
        source.label = untrusted::label(&found["label"]).unwrap_or(source.label);
        source.url = untrusted::url(&found["url"]);
        source.sprint = source.info.work_items.filters.iter().any(|f| f == "sprint")
            && found["filters"].as_array().is_none_or(|list| list.iter().any(|f| f == "sprint"));
        Ok(Some(source))
    }

    fn issues_off(&self, source: &Source) -> bool {
        let mut off = self.issues_off.lock().unwrap_or_else(|e| e.into_inner());
        off.retain(|_, at| at.elapsed() < ISSUES_OFF_TTL);
        off.contains_key(&(source.info.id.clone(), source.key.clone()))
    }

    /// As fontes de itens do projeto. A que já respondeu que as issues estão desligadas fica de fora, e o projeto usa a
    /// outra fonte dele; a que não respondeu também, com o motivo no log.
    pub async fn sources(&self, project: impl Into<ProjectRef>) -> Result<Vec<IntegrationInfo>> {
        let project = project.into();
        let remote = detect_blocking(project.path.clone()).await?;
        let mut out = Vec::new();
        for info in self.providers.with(Capability::WorkItems) {
            if !self.serves(&info.id, &project) {
                continue;
            }
            let id = info.id.clone();
            match self.source(info, &project, remote.as_ref(), Filters::default()).await {
                Ok(Some(source)) if !self.issues_off(&source) => {
                    let cli = source.info.cli.as_ref();
                    out.push(IntegrationInfo {
                        provider: id,
                        name: source.info.label.clone(),
                        available: cli.is_none_or(|cli| cli.found),
                        binary: cli.map(|cli| cli.binary.clone()).unwrap_or_default(),
                        mine: source.info.work_items.filters.iter().any(|f| f == "mine"),
                        sprint: source.sprint,
                        label: source.label,
                        url: source.url,
                    });
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(provider = %id, projeto = %project.name, "fonte de itens fora: {e}"),
            }
        }
        Ok(out)
    }

    async fn resolve(&self, project: ProjectRef, provider: &ProviderId, filters: Filters) -> Result<Source> {
        let info = self.providers.get(provider).ok_or_else(|| IntegrationError::NotConfigured(provider.to_string()))?;
        if !info.enabled {
            return Err(IntegrationError::Off(info.label, info.plugin));
        }
        let label = info.label.clone();
        if !self.serves(provider, &project) {
            return Err(IntegrationError::NotConfigured(label));
        }
        let remote = detect_blocking(project.path.clone()).await?;
        self.source(info, &project, remote.as_ref(), filters).await?.ok_or(IntegrationError::NotConfigured(label))
    }

    /// A fonte e o id do item já no formato dela (`NotFound` se o id não serve à fonte).
    async fn resolve_item(&self, project: ProjectRef, provider: &ProviderId, id: &str) -> Result<(Source, String)> {
        let source = self.resolve(project, provider, Filters::default()).await?;
        let clean = if source.info.work_items.numeric_ids { numeric_item_id(id) } else { text_item_id(id) };
        Ok((source, clean.ok_or_else(|| IntegrationError::NotFound(clip_id(id)))?))
    }

    async fn fetch_list(&self, source: &Source, query: Option<&str>) -> Result<Vec<WorkItem>> {
        const METHOD: &str = "work_items/list";
        let mut params = json!({ "query": query });
        let (mut items, mut cursors) = (Vec::<WorkItem>::new(), HashSet::new());
        for _ in 0..PAGES {
            let reply = self.call(source, METHOD, params.clone()).await?;
            let (page, warnings) = untrusted::items(&source.info.id, &reply["items"]).map_err(|why| self.malformed(source, METHOD, &why))?;
            for warning in warnings {
                if let Some(host) = self.providers.host() {
                    host.warn(&source.info.id, &format!("{METHOD}: {warning}"));
                }
            }
            for item in page {
                if items.len() < LIST_LIMIT && !items.iter().any(|seen| seen.id == item.id) {
                    items.push(item);
                }
            }
            let Some(cursor) = reply["next_cursor"].as_str().filter(|c| !c.is_empty() && items.len() < LIST_LIMIT) else { break };
            if cursor.len() > CURSOR_BYTES || !cursors.insert(cursor.to_owned()) {
                return Err(self.malformed(source, METHOD, "cursor inválido ou repetido"));
            }
            params["cursor"] = json!(cursor);
        }
        Ok(items)
    }

    pub async fn list(
        &self,
        project: impl Into<ProjectRef>,
        provider: impl Into<ProviderId>,
        filters: Filters,
        query: Option<&str>,
        refresh: bool,
    ) -> Result<Vec<WorkItem>> {
        let source = self.resolve(project.into(), &provider.into(), filters).await?;
        let query = query.map(str::trim).filter(|q| !q.is_empty());
        let key = (source.info.id.clone(), format!("{}{}", source.key, source.filters), query.unwrap_or_default().to_owned());
        let load = async || {
            tokio::time::timeout(TIMEOUT, self.fetch_list(&source, query))
                .await
                .map_err(|_| IntegrationError::Service(format!("{} não respondeu em {} s", source.info.label, TIMEOUT.as_secs())))?
        };
        let result = self.lists.get(key, refresh, load).await;
        if let Err(IntegrationError::IssuesDisabled(_)) = &result {
            let mut off = self.issues_off.lock().unwrap_or_else(|e| e.into_inner());
            off.insert((source.info.id.clone(), source.key.clone()), Instant::now());
        }
        result
    }

    async fn fetch_item(&self, source: &Source, id: &str) -> Result<WorkItem> {
        const METHOD: &str = "work_items/get";
        let reply = self.call(source, METHOD, json!({ "id": id })).await?;
        match &reply["item"] {
            Value::Null => Err(IntegrationError::NotFound(id.to_owned())),
            item => untrusted::item(&source.info.id, item).map_err(|why| self.malformed(source, METHOD, &why)),
        }
    }

    pub async fn get(&self, project: impl Into<ProjectRef>, provider: impl Into<ProviderId>, id: &str) -> Result<WorkItem> {
        let (source, id) = self.resolve_item(project.into(), &provider.into(), id).await?;
        let item = self.fetch_item(&source, &id).await?;
        // O que a tela acabou de ler é o que vale para as imagens que ela vai pedir.
        let key = (source.info.id.clone(), source.key.clone(), id);
        let text = async { Ok::<_, IntegrationError>(item_text(&item)) };
        self.forget_old_texts();
        let _ = self.texts.get(key, true, || text).await;
        Ok(item)
    }

    /// O texto do item (corpo e comentários), para conferir que uma imagem pedida está nele.
    pub async fn item_text(&self, project: impl Into<ProjectRef>, provider: impl Into<ProviderId>, id: &str) -> Result<Arc<str>> {
        let (source, id) = self.resolve_item(project.into(), &provider.into(), id).await?;
        let key = (source.info.id.clone(), source.key.clone(), id.clone());
        self.forget_old_texts();
        self.texts.get(key, false, || async { self.fetch_item(&source, &id).await.map(|item| item_text(&item)) }).await
    }

    /// Uma imagem que só sai com o login da fonte (até 10 MB; png, jpeg, gif, webp ou avif; SVG não, que é conteúdo de
    /// terceiros). `None`: o endereço não é da fonte. Quem chama já conferiu que ele está no item.
    pub async fn image(&self, project: impl Into<ProjectRef>, provider: impl Into<ProviderId>, id: &str, url: &str) -> Result<Option<ItemImage>> {
        if url.len() > IMAGE_URL_CHARS {
            return Err(IntegrationError::Invalid("o endereço da imagem passa do limite".into()));
        }
        let (source, id) = self.resolve_item(project.into(), &provider.into(), id).await?;
        if !source.info.work_items.images {
            return Ok(None);
        }
        let _permit = self.downloads.acquire().await.map_err(|e| IntegrationError::Other(e.to_string()))?;
        let reply = self.call(&source, "work_items/image", json!({ "id": id, "url": url })).await?;
        let Some(file) = reply["file"].as_str() else { return Ok(None) };
        let bytes = self.providers.host().and_then(|host| host.take_file(&source.info.id, file))
            .ok_or_else(|| self.malformed(&source, "work_items/image", "arquivo desconhecido"))?;
        if bytes.len() > IMAGE_BYTES {
            return Err(IntegrationError::Invalid(format!("a imagem passa de {} MB", IMAGE_BYTES >> 20)));
        }
        let mime = crate::images::mime(&bytes, crate::images::Svg::Refuse)
            .ok_or_else(|| IntegrationError::Invalid("o anexo não é uma imagem png, jpeg, gif, webp ou avif".into()))?;
        Ok(Some(ItemImage { mime, bytes }))
    }

    fn forget_old_texts(&self) {
        let mut count = 0;
        self.texts.retain(|_| {
            count += 1;
            count < TEXTS_LIMIT
        });
    }

    /// Comenta `body` no item `id`, pela mesma fonte que o projeto usa para listar.
    pub async fn comment(&self, project: impl Into<ProjectRef>, provider: impl Into<ProviderId>, id: &str, body: &str) -> Result<()> {
        let (source, id) = self.resolve_item(project.into(), &provider.into(), id).await?;
        if body.trim().is_empty() {
            return Err(IntegrationError::Invalid("o comentário está vazio".into()));
        }
        self.call(&source, "work_items/comment", json!({ "id": id, "body": body })).await.map(|_| ())
    }

    /// Os estados para os quais o item pode ir, com o atual marcado.
    pub async fn states(&self, project: impl Into<ProjectRef>, provider: impl Into<ProviderId>, id: &str) -> Result<Vec<WorkItemState>> {
        const METHOD: &str = "work_items/states";
        let (source, id) = self.resolve_item(project.into(), &provider.into(), id).await?;
        let reply = self.call(&source, METHOD, json!({ "id": id })).await?;
        untrusted::states(&reply["states"]).map_err(|why| self.malformed(&source, METHOD, &why))
    }

    /// As colunas do board da fonte, guardadas por alguns minutos. Vazio: a fonte não tem board.
    pub async fn columns(&self, project: impl Into<ProjectRef>, provider: impl Into<ProviderId>) -> Result<Vec<String>> {
        let source = self.resolve(project.into(), &provider.into(), Filters::default()).await?;
        if !source.info.work_items.columns {
            return Ok(Vec::new());
        }
        let key = (source.info.id.clone(), source.key.clone());
        let load = || async {
            let reply = self.call(&source, "work_items/columns", json!({})).await?;
            let mut seen = HashSet::new();
            let names = reply["columns"].as_array().into_iter().flatten().filter_map(Value::as_str);
            // Um nome fora do teto é descartado: cortado, não casaria com o dos itens.
            let valid = |name: &&str| !name.trim().is_empty() && name.chars().count() <= COLUMN_CHARS && !name.chars().any(char::is_control);
            Ok(names.filter(valid).filter(|name| seen.insert(name.to_owned())).take(COLUMNS_LIMIT).map(str::to_owned).collect())
        };
        self.columns.get(key, false, load).await
    }

    /// Identifica o recorte que a lista padrão do projeto consulta. Projetos com a mesma chave veem o mesmo
    /// board, e a vigia (`work_watch`) consulta uma vez só por eles.
    pub async fn board_key(&self, project: impl Into<ProjectRef>, provider: impl Into<ProviderId>) -> Result<String> {
        let provider = provider.into();
        let source = self.resolve(project.into(), &provider, Filters::default()).await?;
        Ok(format!("{provider}|{}", source.key))
    }

    /// Itens em que o usuário foi mencionado há pouco, sem guardar. Vazio quando a fonte não sabe dizer.
    pub async fn mentions(&self, project: impl Into<ProjectRef>, provider: impl Into<ProviderId>) -> Result<Vec<WorkItem>> {
        const METHOD: &str = "work_items/mentions";
        let source = self.resolve(project.into(), &provider.into(), Filters::default()).await?;
        if !source.info.work_items.mentions {
            return Ok(Vec::new());
        }
        let reply = self.call(&source, METHOD, json!({})).await?;
        let (items, _) = untrusted::items(&source.info.id, &reply["items"]).map_err(|why| self.malformed(&source, METHOD, &why))?;
        Ok(items)
    }

    /// Muda o estado do item e descarta as listas guardadas da fonte (o item muda de coluna ou sai dela).
    pub async fn set_state(&self, project: impl Into<ProjectRef>, provider: impl Into<ProviderId>, id: &str, state: &str) -> Result<()> {
        let (source, id) = self.resolve_item(project.into(), &provider.into(), id).await?;
        let state = state.trim();
        if state.is_empty() || state.chars().count() > STATE_CHARS || state.chars().any(char::is_control) {
            return Err(IntegrationError::Invalid(format!(
                "estado inválido: informe de 1 a {STATE_CHARS} caracteres, sem caracteres de controle"
            )));
        }
        let result = self.call(&source, "work_items/set_state", json!({ "id": id, "state": state })).await;
        // Mesmo com erro: a fonte pode ter mudado o item antes de falhar.
        self.lists.retain(|(provider, _, _)| *provider != source.info.id);
        result.map(|_| ())
    }
}

/// Tudo o que o item mostra em Markdown.
fn item_text(item: &WorkItem) -> Arc<str> {
    let body = item.body.as_deref().unwrap_or_default();
    let parts: Vec<&str> = std::iter::once(body).chain(item.comments.iter().map(|c| c.body.as_str())).collect();
    parts.join("\n\n").into()
}

async fn detect_blocking(path: PathBuf) -> Result<Option<providers::Remote>> {
    tokio::task::spawn_blocking(move || providers::detect(&path))
        .await
        .map_err(|e| IntegrationError::Other(e.to_string()))?
        .map_err(IntegrationError::from)
}

// ------------------------------------------------- conteúdo de uma fonte externa

/// Tetos do que uma fonte externa (um plugin) devolve: o conteúdo não é confiável e vai para a tela e
/// para o prompt dos agents.
pub mod untrusted {
    use super::*;

    pub const TITLE_CHARS: usize = 300;
    /// Folgado: a última parte de um item do Azure DevOps é a dos critérios de aceite, a primeira a sumir num corte.
    pub const BODY_CHARS: usize = 200_000;
    /// `kind`, `state`, `column`, rótulos e pessoas.
    pub const SHORT_CHARS: usize = 100;
    pub const LABELS: usize = 20;
    pub const URL_CHARS: usize = 2048;
    pub const STATES: usize = 50;

    /// Uma linha: sem caracteres de controle, espaços nas pontas tirados, cortada em `max` caracteres.
    fn line(value: &Value, max: usize) -> Option<String> {
        let text: String = value.as_str()?.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let text = text.trim();
        (!text.is_empty()).then(|| text.chars().take(max).collect())
    }

    /// Texto de várias linhas: só `\n` e `\t` passam entre os caracteres de controle.
    fn text(value: &Value, max: usize) -> Option<String> {
        let text: String =
            value.as_str()?.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).take(max + 1).collect();
        let mut text = text.trim().to_owned();
        if text.chars().count() > max {
            text = text.chars().take(max).collect();
            text.push('…');
        }
        (!text.is_empty()).then_some(text)
    }

    /// Só `https://`, sem espaço nem controle; o resto vira vazio.
    pub fn url(value: &Value) -> String {
        match value.as_str() {
            Some(url)
                if url.len() <= URL_CHARS
                    && url.strip_prefix("https://").is_some_and(|rest| !rest.is_empty())
                    && !url.chars().any(|c| c.is_whitespace() || c.is_control()) =>
            {
                url.to_owned()
            }
            _ => String::new(),
        }
    }

    /// Data RFC 3339 válida, normalizada; o resto vira `None`.
    fn date(value: &Value) -> Option<String> {
        let parsed = chrono::DateTime::parse_from_rfc3339(value.as_str()?.trim()).ok()?;
        Some(parsed.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
    }

    fn list(value: &Value, max_items: usize) -> Vec<String> {
        value
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|v| line(v, SHORT_CHARS))
            .take(max_items)
            .collect()
    }

    fn relative(value: &Value) -> Option<WorkItemRelative> {
        Some(WorkItemRelative {
            id: value["id"].as_str().and_then(text_item_id)?,
            title: line(&value["title"], TITLE_CHARS)?,
            kind: line(&value["kind"], SHORT_CHARS),
            state: line(&value["state"], SHORT_CHARS),
            url: url(&value["url"]),
        })
    }

    /// Um nome curto para a tela.
    pub fn label(value: &Value) -> Option<String> {
        line(value, SHORT_CHARS)
    }

    fn attachments(value: &Value) -> Vec<WorkItemAttachment> {
        let list = value.as_array().into_iter().flatten();
        list.filter_map(|a| {
            let url = url(&a["url"]);
            (!url.is_empty()).then_some(())?;
            Some(WorkItemAttachment { name: line(&a["name"], 200)?, size: a["size"].as_u64(), url })
        })
        .take(ATTACHMENTS_LIMIT)
        .collect()
    }

    fn pulls(value: &Value) -> Vec<WorkItemPull> {
        let list = value.as_array().into_iter().flatten();
        list.filter_map(|p| Some(WorkItemPull { number: p["number"].as_u64()?, url: Some(url(&p["url"])).filter(|u| !u.is_empty()) }))
            .take(PULLS_LIMIT)
            .collect()
    }

    fn relatives(value: &Value) -> Vec<WorkItemRelative> {
        let list = value.as_array().map(Vec::as_slice).unwrap_or_default();
        list.iter().filter_map(relative).take(CHILDREN_LIMIT).collect()
    }

    /// Um item no formato de [`WorkItem`], só com os campos conhecidos e dentro dos tetos. `provider` é o da
    /// fonte, nunca o que veio no JSON. Erro (com o motivo) quando falta `id` ou `title`, ou o `id` está
    /// fora do formato de [`text_item_id`].
    pub fn item(provider: &ProviderId, value: &Value) -> std::result::Result<WorkItem, String> {
        if !value.is_object() {
            return Err("o item não é um objeto".into());
        }
        let id = value["id"].as_str().ok_or("item sem `id` de texto")?;
        let id = text_item_id(id).ok_or("`id` fora do formato [A-Za-z0-9._:#/-]{1,128}")?;
        let title = line(&value["title"], TITLE_CHARS).ok_or("item sem `title`")?;
        let comments = value["comments"].as_array().map(Vec::as_slice).unwrap_or_default();
        let comments = comments[comments.len().saturating_sub(COMMENT_LIMIT)..]
            .iter()
            .filter_map(|c| {
                comment_of(line(&c["author"], SHORT_CHARS), date(&c["created_at"]), &text(&c["body"], COMMENT_CHARS)?)
            })
            .collect();
        Ok(WorkItem {
            provider: provider.clone(),
            id,
            title,
            kind: line(&value["kind"], SHORT_CHARS),
            state: line(&value["state"], SHORT_CHARS),
            url: url(&value["url"]),
            labels: list(&value["labels"], LABELS),
            assignees: list(&value["assignees"], LABELS),
            updated_at: date(&value["updated_at"]),
            column: line(&value["column"], SHORT_CHARS),
            body: text(&value["body"], BODY_CHARS),
            parent: relative(&value["parent"]),
            children: relatives(&value["children"]),
            comments,
            attachments: attachments(&value["attachments"]),
            priority: value["priority"].as_u64().and_then(|n| u32::try_from(n).ok()),
            blocked: value["blocked"].as_bool().unwrap_or(false),
            blocked_reason: line(&value["blocked_reason"], REASON_CHARS),
            state_changed_at: date(&value["state_changed_at"]),
            due_at: date(&value["due_at"]),
            comment_count: value["comment_count"].as_u64().and_then(|n| u32::try_from(n).ok()),
            sprint: line(&value["sprint"], SHORT_CHARS),
            created_by: line(&value["created_by"], SHORT_CHARS),
            created_at: date(&value["created_at"]),
            related: relatives(&value["related"]).into_iter().take(RELATED_LIMIT).collect(),
            pulls: pulls(&value["pulls"]),
        })
    }

    /// A lista: até [`LIST_LIMIT`] itens, como a lista mostra (sem descrição, filhos nem comentários).
    /// Devolve também os avisos (item descartado, lista cortada) para o log de quem mandou.
    pub fn items(provider: &ProviderId, value: &Value) -> std::result::Result<(Vec<WorkItem>, Vec<String>), String> {
        let list = value.as_array().ok_or("`items` não é uma lista")?;
        let mut warnings = Vec::new();
        let mut out = Vec::new();
        for (index, raw) in list.iter().enumerate() {
            if out.len() == LIST_LIMIT {
                warnings.push(format!("a lista passou de {LIST_LIMIT} itens: o resto foi descartado"));
                break;
            }
            match item(provider, raw) {
                Ok(item) => out.push(item.summary()),
                Err(why) => warnings.push(format!("item {index} descartado: {why}")),
            }
        }
        Ok((out, warnings))
    }

    /// Os estados (`[{id, label, current}]`), só os bem formados e até [`STATES`].
    pub fn states(value: &Value) -> std::result::Result<Vec<WorkItemState>, String> {
        let list = value.as_array().ok_or("`states` não é uma lista")?;
        Ok(list
            .iter()
            .filter_map(|s| {
                let id = line(&s["id"], STATE_CHARS)?;
                Some(WorkItemState {
                    label: line(&s["label"], SHORT_CHARS).unwrap_or_else(|| id.clone()),
                    id,
                    current: s["current"].as_bool().unwrap_or(false),
                })
            })
            .take(STATES)
            .collect())
    }
}
/// A referência guardada numa tarefa é este item: o mesmo provedor e id, e o mesmo lugar quando os dois endereços o
/// dizem (em outro repositório, o mesmo número é outro item).
pub fn same_remote(reference: &crate::model::WorkItemRef, item: &WorkItem) -> bool {
    reference.provider == item.provider && reference.id == item.id && same_place(&item.provider, &reference.url, &item.url)
}

/// Os dois endereços do mesmo provedor moram no mesmo lugar ([`providers::rules::item_home`]).
pub fn same_place(provider: &ProviderId, a: &str, b: &str) -> bool {
    match (providers::rules::item_home(provider, a), providers::rules::item_home(provider, b)) {
        (Some(a), Some(b)) => a == b,
        // Provedor sem regra de lugar, vale o endereço.
        _ => a == b,
    }
}

/// O lugar de um item numa chave curta, para distinguir o mesmo número em dois repositórios. `None` sem endereço.
pub fn place_key(provider: &ProviderId, url: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    let place = providers::rules::item_home(provider, url).and_then(|homes| homes.into_iter().next()).unwrap_or_else(|| url.to_owned());
    let digest = Sha256::digest(place.as_bytes());
    (!place.is_empty()).then(|| digest.iter().take(8).map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests;
