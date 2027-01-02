//! Cliente HTTP/WebSocket da API do daemon.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use av_daemon::launch;
use av_core::jobs::Job;
use av_core::remote::{RemoteAction, RemoteReview, RemoteSpec, RemoteTask};
use av_core::{
    AgentInfo, AgentKind, BusMessage, EventKind, ModelInfo, Project, PruneReport, SearchResult, Task, TaskEvent, TaskReview, TaskSpec,
    TaskStatus, UsageRow,
};
use futures_util::{SinkExt, Stream, StreamExt};
use reqwest::header::HeaderMap;
use reqwest::{Response, StatusCode};
use serde::de::DeserializeOwned;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

/// Resposta de `POST /api/tokens`: o único momento em que o valor do token aparece.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct CreatedToken {
    pub id: Uuid,
    pub name: String,
    pub scopes: Vec<String>,
    pub token: String,
}

/// Filtros de `GET /api/tasks`. Os vazios não filtram.
#[derive(Debug, Default, Clone)]
pub struct TaskQuery {
    /// Só as que o trabalho não acabou.
    pub active: bool,
    pub label: Option<String>,
    /// Tarefas da pasta do projeto, sem as de projetos cadastrados dentro dele.
    pub project: Option<Uuid>,
    pub agent: Option<AgentKind>,
    pub status: Option<TaskStatus>,
}

/// O daemon respondeu 401. É um tipo próprio para o `av watch` saber que tentar de novo com o mesmo token
/// não adianta.
#[derive(Debug)]
pub struct Unauthorized;

impl std::fmt::Display for Unauthorized {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "o daemon recusou a credencial: o token vem de `AV_TOKEN` ou do arquivo `token` ao lado do banco \
             (`AV_DB`); confira com `av token show` (depois de `av token rotate`, reinicie o daemon)",
        )
    }
}

impl std::error::Error for Unauthorized {}

pub struct Client {
    addr: String,
    base: String,
    /// Cliente HTTP com o token mestre como cabeçalho padrão. Refeito depois do `ensure_daemon`, que
    /// pode ter acabado de criar o arquivo do token.
    http: std::sync::RwLock<reqwest::Client>,
    token: std::sync::RwLock<Option<String>>,
}

/// O endereço (com ou sem porta) é desta máquina? `0.0.0.0` e `[::]` contam: o daemon ouve em todos, e a CLI o acha aqui.
fn is_local(addr: &str) -> bool {
    if let Ok(socket) = addr.parse::<std::net::SocketAddr>() {
        return socket.ip().is_loopback() || socket.ip().is_unspecified();
    }
    let host = addr.rsplit_once(':').filter(|(host, _)| !host.contains(':') || host.ends_with(']')).map_or(addr, |(host, _)| host);
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}

/// O cliente HTTP para falar com o daemon em `addr`. Um daemon desta máquina vai direto, sem o proxy do ambiente: ele não
/// alcança o endereço, e o token sairia da máquina.
pub fn http_builder(addr: &str) -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();
    if is_local(addr) { builder.no_proxy() } else { builder }
}

impl Client {
    pub fn new(addr: &str) -> Self {
        let client = Self {
            addr: addr.to_string(),
            base: format!("http://{addr}/api"),
            http: std::sync::RwLock::new(reqwest::Client::new()),
            token: std::sync::RwLock::new(None),
        };
        client.reload_token();
        client
    }

    pub fn addr(&self) -> &str {
        &self.addr
    }

    /// Relê o token (`AV_TOKEN` ou o arquivo `token` ao lado do banco) e refaz o cliente HTTP.
    pub fn reload_token(&self) {
        let token = av_daemon::token::client_token().unwrap_or_else(|e| {
            eprintln!("aviso: {e:#}");
            None
        });
        self.use_token(token);
    }

    /// Só para os testes: um cliente com este token, sem ler `AV_TOKEN` nem o arquivo.
    #[cfg(test)]
    pub(crate) fn with_token(addr: &str, token: &str) -> Self {
        let client = Self {
            addr: addr.to_string(),
            base: format!("http://{addr}/api"),
            http: std::sync::RwLock::new(reqwest::Client::new()),
            token: std::sync::RwLock::new(None),
        };
        client.use_token(Some(token.to_owned()));
        client
    }

    fn use_token(&self, token: Option<String>) {
        let mut headers = reqwest::header::HeaderMap::new();
        if let Some(value) = token.as_deref().and_then(|t| reqwest::header::HeaderValue::from_str(&format!("Bearer {t}")).ok()) {
            let mut value = value;
            value.set_sensitive(true);
            headers.insert(reqwest::header::AUTHORIZATION, value);
        }
        let http = http_builder(&self.addr).default_headers(headers).build().unwrap_or_default();
        *self.http.write().unwrap() = http;
        *self.token.write().unwrap() = token;
    }

    fn http(&self) -> reqwest::Client {
        self.http.read().unwrap().clone()
    }

    /// Pedido de WebSocket para `path`, com o token no `Authorization` (a CLI não é navegador).
    fn ws_request(&self, path: &str) -> anyhow::Result<tokio_tungstenite::tungstenite::handshake::client::Request> {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        let mut request = format!("ws://{}{path}", self.addr).into_client_request()?;
        if let Some(token) = self.token.read().unwrap().as_deref() {
            request.headers_mut().insert(reqwest::header::AUTHORIZATION, format!("Bearer {token}").parse()?);
        }
        Ok(request)
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> anyhow::Result<T> {
        let resp = self
            .http()
            .get(format!("{}{path}", self.base))
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        decode(resp).await
    }

    async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: Option<&impl serde::Serialize>,
    ) -> anyhow::Result<T> {
        let mut req = self.http().post(format!("{}{path}", self.base));
        if let Some(body) = body {
            req = req.json(body);
        }
        let resp = req.send().await.map_err(|e| self.connect_error(e))?;
        decode(resp).await
    }

    async fn put<T: DeserializeOwned>(&self, path: &str, body: &impl serde::Serialize) -> anyhow::Result<T> {
        let resp = self
            .http()
            .put(format!("{}{path}", self.base))
            .json(body)
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        decode(resp).await
    }

    fn connect_error(&self, e: reqwest::Error) -> anyhow::Error {
        if e.is_connect() {
            anyhow::anyhow!(
                "não foi possível falar com o daemon em {} (rode `av daemon`)",
                self.addr
            )
        } else if e.is_timeout() {
            anyhow::anyhow!("o daemon em {} não respondeu a tempo; confira com `av daemon status`", self.addr)
        } else if e.is_request() {
            self.dropped()
        } else {
            e.into()
        }
    }

    /// A conexão que estava aberta caiu: o daemon parou ou reiniciou.
    fn dropped(&self) -> anyhow::Error {
        anyhow::anyhow!("a conexão com o daemon em {} caiu no meio do pedido; confira com `av daemon status`", self.addr)
    }

    fn ws_error(&self, e: tokio_tungstenite::tungstenite::Error) -> anyhow::Error {
        match e {
            tokio_tungstenite::tungstenite::Error::Http(resp) if resp.status() == StatusCode::UNAUTHORIZED => Unauthorized.into(),
            _ => anyhow::anyhow!("não foi possível falar com o daemon em {} (rode `av daemon`)", self.addr),
        }
    }

    /// Com o token mestre ou um com escopo já em mãos.
    pub fn has_token(&self) -> bool {
        self.token.read().unwrap().is_some()
    }

    pub async fn health(&self) -> bool {
        self.http()
            .get(format!("{}/health", self.base))
            .timeout(Duration::from_secs(1))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
    }

    /// Resposta de `GET /api/health`, ou `None` se o daemon não responde. Com o token mestre vem o
    /// detalhe (tarefas, uptime...); com outro, só `ok` e `version`.
    pub async fn health_info(&self) -> Option<serde_json::Value> {
        let resp = self.http().get(format!("{}/health", self.base)).timeout(Duration::from_secs(1)).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.json().await.ok()
    }

    /// Pede ao daemon para parar (`POST /api/shutdown`) e espera ele sair. `false` se ele não estava no
    /// ar. O daemon responde na hora e continua atendendo enquanto para serviços, plugins e CLIs das
    /// tarefas; a CLI espera até a porta fechar.
    pub async fn stop_daemon(&self) -> anyhow::Result<bool> {
        if !self.health().await {
            return Ok(false);
        }
        // Sem o aviso de versão do `check`: parar é justamente o que ele sugere.
        let resp = self.http().post(format!("{}/shutdown", self.base)).send().await.map_err(|e| self.connect_error(e))?;
        check_status(resp).await?;
        let wait = stop_wait();
        let deadline = Instant::now() + wait;
        while Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if !self.health().await {
                // A porta fecha um instante antes de o processo sair e soltar a trava do banco; sem
                // essa folga, o `restart` podia subir o daemon novo e esbarrar nela.
                tokio::time::sleep(Duration::from_millis(300)).await;
                return Ok(true);
            }
        }
        bail!(
            "o daemon em {} aceitou o pedido mas não parou em {} s; veja o log dele ({})",
            self.addr,
            wait.as_secs(),
            launch::log_path().display()
        )
    }

    /// Sobe o daemon em segundo plano se ele não estiver respondendo.
    pub async fn ensure_daemon(&self) -> anyhow::Result<()> {
        if self.health().await {
            return Ok(());
        }
        let stderr = launch::Stderr::open()?;
        launch::start(&self.addr, &stderr, launch::START_WAIT, || {
            let mut cmd = std::process::Command::new(std::env::current_exe()?);
            cmd.args(["--addr", &self.addr, "daemon"]);
            launch::detached(&mut cmd, &stderr).context("falha ao iniciar o daemon").inspect(|_| {
                eprintln!("daemon iniciado em segundo plano (log: {})", launch::log_path().display());
            })
        })
        .await?;
        // O daemon novo pode ter acabado de criar o arquivo do token.
        self.reload_token();
        Ok(())
    }

    pub async fn agents(&self) -> anyhow::Result<Vec<AgentInfo>> {
        self.get("/agents").await
    }

    /// Catálogo de modelos da CLI. `cached` não abre a CLI: só o que o daemon já consultou.
    pub async fn models(&self, kind: AgentKind, account: Option<&str>, cached: bool, refresh: bool) -> anyhow::Result<Vec<ModelInfo>> {
        let account = account.map(|a| format!("&account={}", encode(a))).unwrap_or_default();
        self.get(&format!("/agents/{}/models?cached={cached}&refresh={refresh}{account}", kind.as_str())).await
    }

    pub async fn presets(&self) -> anyhow::Result<Vec<av_core::Preset>> {
        self.get("/presets").await
    }

    /// As tarefas mais recentes que passam nos filtros (o daemon devolve até 1000).
    pub async fn tasks(&self, limit: usize, query: &TaskQuery) -> anyhow::Result<Vec<Task>> {
        let mut path = format!("/tasks?limit={limit}");
        if query.active {
            path.push_str("&active=true");
        }
        if let Some(label) = &query.label {
            path.push_str(&format!("&label={}", encode(label)));
        }
        if let Some(project) = query.project {
            path.push_str(&format!("&project={project}"));
        }
        if let Some(agent) = query.agent {
            path.push_str(&format!("&agent={}", agent.as_str()));
        }
        if let Some(status) = query.status {
            path.push_str(&format!("&status={}", status.as_str()));
        }
        self.get(&path).await
    }

    /// Fixa, anota ou troca as etiquetas da tarefa; campos `None` ficam como estão.
    pub async fn annotate(
        &self,
        id: Uuid,
        pinned: Option<bool>,
        notes: Option<&str>,
        labels: Option<&[String]>,
    ) -> anyhow::Result<Task> {
        let mut body = serde_json::Map::new();
        if let Some(pinned) = pinned {
            body.insert("pinned".into(), pinned.into());
        }
        if let Some(notes) = notes {
            body.insert("notes".into(), notes.into());
        }
        if let Some(labels) = labels {
            body.insert("labels".into(), labels.into());
        }
        self.post(&format!("/tasks/{id}/annotate"), Some(&body)).await
    }

    /// Comenta na issue ou work item de onde a tarefa saiu. Devolve `{ok, url}`.
    pub async fn comment_on_source(&self, id: Uuid, body: &str) -> anyhow::Result<serde_json::Value> {
        self.post(&format!("/tasks/{id}/source/comment"), Some(&serde_json::json!({ "body": body }))).await
    }

    /// Estados para os quais o item pode ir (`GET /api/projects/{id}/work-items/{item}/states`).
    pub async fn work_item_states(
        &self,
        project: Uuid,
        provider: &str,
        item: &str,
    ) -> anyhow::Result<Vec<av_core::integrations::WorkItemState>> {
        self.get(&format!("/projects/{project}/work-items/{}/states?provider={}", encode(item), encode(provider))).await
    }

    /// Muda o estado do item na origem.
    pub async fn set_work_item_state(
        &self,
        project: Uuid,
        provider: &str,
        item: &str,
        state: &str,
    ) -> anyhow::Result<serde_json::Value> {
        let body = serde_json::json!({ "provider": provider, "state": state });
        self.post(&format!("/projects/{project}/work-items/{}/state", encode(item)), Some(&body)).await
    }

    /// Presets, projetos, bots e outras configurações num JSON portátil.
    pub async fn config_export(&self) -> anyhow::Result<serde_json::Value> {
        self.get("/config/export").await
    }

    pub async fn config_import(&self, bundle: &serde_json::Value) -> anyhow::Result<av_core::bundle::ImportReport> {
        self.post("/config/import", Some(bundle)).await
    }

    pub async fn favorite_prompts(&self) -> anyhow::Result<Vec<String>> {
        self.get("/prompts/favorites").await
    }

    /// Troca a lista inteira de favoritos; devolve a lista normalizada pelo daemon.
    pub async fn set_favorite_prompts(&self, list: &[String]) -> anyhow::Result<Vec<String>> {
        self.put("/prompts/favorites", &list).await
    }

    pub async fn preferences(&self) -> anyhow::Result<Vec<av_core::preferences::Preference>> {
        self.get("/preferences").await
    }

    pub async fn add_preference(&self, text: &str) -> anyhow::Result<av_core::preferences::Preference> {
        self.post("/preferences", Some(&serde_json::json!({ "text": text }))).await
    }

    pub async fn remove_preference(&self, id: Uuid) -> anyhow::Result<()> {
        let request = self.http().delete(format!("{}/preferences/{id}", self.base));
        let resp = request.send().await.map_err(|e| self.connect_error(e))?;
        check(resp).await.map(|_| ())
    }

    pub async fn task(&self, id: Uuid) -> anyhow::Result<Task> {
        self.get(&format!("/tasks/{id}")).await
    }

    /// Como `task`, com `None` para a que não existe (foi apagada).
    pub async fn find_task(&self, id: Uuid) -> anyhow::Result<Option<Task>> {
        let resp = self.http().get(format!("{}/tasks/{id}", self.base)).send().await.map_err(|e| self.connect_error(e))?;
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        decode(resp).await.map(Some)
    }

    pub async fn events(&self, id: Uuid, after: Option<u64>) -> anyhow::Result<Vec<TaskEvent>> {
        match after {
            Some(a) => self.get(&format!("/tasks/{id}/events?after={a}")).await,
            None => self.get(&format!("/tasks/{id}/events")).await,
        }
    }

    pub async fn tail_events(&self, id: Uuid, limit: usize) -> anyhow::Result<Vec<TaskEvent>> {
        self.get(&format!("/tasks/{id}/events?tail={limit}")).await
    }

    pub async fn submit(&self, spec: &TaskSpec) -> anyhow::Result<Task> {
        self.post("/tasks", Some(spec)).await
    }

    /// Segura até `timeout_secs` esperando as tarefas pararem; devolve o estado delas.
    pub async fn wait(&self, ids: &[Uuid], timeout_secs: u64) -> anyhow::Result<Vec<Task>> {
        let resp = self
            .http()
            .post(format!("{}/tasks/wait", self.base))
            .timeout(std::time::Duration::from_secs(timeout_secs + 30))
            .json(&serde_json::json!({ "ids": ids, "timeout_secs": timeout_secs }))
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        Ok(check(resp).await?.json().await?)
    }

    /// Em bytes: um arquivo da tarefa pode não ser UTF-8.
    pub async fn patch(&self, id: Uuid) -> anyhow::Result<Vec<u8>> {
        let resp = self
            .http()
            .get(format!("{}/tasks/{id}/patch", self.base))
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        Ok(check(resp).await?.bytes().await?.to_vec())
    }

    pub async fn start_now(&self, id: Uuid) -> anyhow::Result<()> {
        let resp = self
            .http()
            .post(format!("{}/tasks/{id}/start-now", self.base))
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        check(resp).await.map(|_| ())
    }

    pub async fn cancel(&self, id: Uuid) -> anyhow::Result<()> {
        let resp = self
            .http()
            .post(format!("{}/tasks/{id}/cancel", self.base))
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        check(resp).await.map(|_| ())
    }

    pub async fn delete(&self, id: Uuid) -> anyhow::Result<()> {
        let resp = self
            .http()
            .delete(format!("{}/tasks/{id}", self.base))
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        check(resp).await.map(|_| ())
    }

    pub async fn send_message(&self, id: Uuid, text: &str) -> anyhow::Result<Task> {
        self.post(
            &format!("/tasks/{id}/messages"),
            Some(&serde_json::json!({ "text": text })),
        )
        .await
    }

    /// Responde a uma pergunta que o agent deixou.
    pub async fn answer_question(&self, id: Uuid, number: u32, answer: &av_core::questions::QuestionAnswer) -> anyhow::Result<Task> {
        let body = serde_json::json!({ "option": answer.option, "text": answer.text });
        self.post(&format!("/tasks/{id}/questions/{number}/answer"), Some(&body)).await
    }

    pub async fn retry(&self, id: Uuid) -> anyhow::Result<Task> {
        self.post(&format!("/tasks/{id}/retry"), None::<&()>).await
    }

    /// Árvore de delegação inteira a que a tarefa pertence (da raiz para baixo).
    pub async fn tree(&self, id: Uuid) -> anyhow::Result<Vec<Task>> {
        self.get(&format!("/tasks/{id}/tree")).await
    }

    /// O que a tarefa mudou na worktree em relação ao commit de onde partiu.
    pub async fn review(&self, id: Uuid) -> anyhow::Result<TaskReview> {
        self.get(&format!("/tasks/{id}/review")).await
    }

    /// Mescla o trabalho da worktree na branch de partida (ou na atual do projeto) e remove a worktree.
    pub async fn set_project_paused(&self, id: Uuid, paused: bool) -> anyhow::Result<Project> {
        self.post(&format!("/projects/{id}/pause"), Some(&serde_json::json!({ "paused": paused }))).await
    }

    /// Pede o clone; o job que volta termina com `project_id` em `result`.
    pub async fn clone_project(&self, body: &serde_json::Value) -> anyhow::Result<Job> {
        self.post("/projects/clone", Some(body)).await
    }

    pub async fn fetch_project(&self, id: Uuid) -> anyhow::Result<Job> {
        self.post(&format!("/projects/{id}/fetch"), None::<&()>).await
    }

    pub async fn job(&self, id: Uuid) -> anyhow::Result<Job> {
        self.get(&format!("/jobs/{id}")).await
    }

    pub async fn cancel_job(&self, id: Uuid) -> anyhow::Result<Job> {
        self.post(&format!("/jobs/{id}/cancel"), None::<&()>).await
    }

    pub async fn merge_worktree(&self, id: Uuid) -> anyhow::Result<Task> {
        self.post(&format!("/tasks/{id}/worktree/merge"), None::<&()>).await
    }

    /// Joga fora a worktree e a branch da tarefa.
    pub async fn discard_worktree(&self, id: Uuid) -> anyhow::Result<Task> {
        self.post(&format!("/tasks/{id}/worktree/discard"), None::<&()>).await
    }

    /// A conversa da tarefa em Markdown.
    pub async fn export(&self, id: Uuid, tools: bool, thinking: bool) -> anyhow::Result<String> {
        let resp = self
            .http()
            .get(format!("{}/tasks/{id}/export?tools={tools}&thinking={thinking}", self.base))
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        Ok(check(resp).await?.text().await?)
    }

    /// Apaga (ou, com `dry_run`, conta) as tarefas encerradas há mais de `days` dias.
    pub async fn prune(&self, days: u32, include_review: bool, dry_run: bool) -> anyhow::Result<PruneReport> {
        let body = serde_json::json!({ "days": days, "include_review": include_review, "dry_run": dry_run });
        self.post("/tasks/prune", Some(&body)).await
    }

    /// Busca de texto em tarefas e conversas.
    pub async fn search(&self, text: &str, limit: usize) -> anyhow::Result<Vec<SearchResult>> {
        self.get(&format!("/search?q={}&limit={limit}", encode(text))).await
    }

    pub async fn projects(&self) -> anyhow::Result<Vec<Project>> {
        self.get("/projects").await
    }

    /// Cadastra uma pasta que existe no computador do daemon (`POST /api/projects`).
    pub async fn add_project(&self, path: &str) -> anyhow::Result<Project> {
        self.post("/projects", Some(&serde_json::json!({ "path": path }))).await
    }

    /// O desfecho das entregas planejadas do projeto no período (parte de `GET /api/projects/{id}/deliveries`).
    pub async fn project_deliveries(&self, id: uuid::Uuid, days: u32, tz_offset: i32) -> anyhow::Result<Vec<av_core::model::DeliveryGroup>> {
        self.get(&format!("/projects/{id}/deliveries?days={days}&tz_offset={tz_offset}")).await
    }

    /// Uso agregado por dia, agent, modelo e pasta. `tz_offset`: minutos do fuso local em relação
    /// ao UTC, para os dias baterem com o relógio do usuário.
    pub async fn usage(&self, days: u32, tz_offset: i32, source: &str) -> anyhow::Result<Vec<UsageRow>> {
        self.get(&format!("/stats/usage?days={days}&tz_offset={tz_offset}&source={source}&subjects=true")).await
    }

    pub async fn usage_csv(&self, days: u32, tz_offset: i32, source: &str, sep: char) -> anyhow::Result<String> {
        let tz = chrono::Duration::minutes(i64::from(tz_offset));
        let start = (chrono::Utc::now() + tz).date_naive() - chrono::Days::new(u64::from(days - 1));
        let from = start.and_hms_opt(0, 0, 0).expect("meia-noite existe").and_utc() - tz;
        let mut url = reqwest::Url::parse(&format!("{}/stats/usage/export", self.base))?;
        url.query_pairs_mut().append_pair("from", &from.to_rfc3339())
            .append_pair("tz_offset", &tz_offset.to_string()).append_pair("source", source).append_pair("sep", &sep.to_string());
        let resp = self.http().get(url).send().await.map_err(|e| self.connect_error(e))?;
        Ok(check(resp).await?.text().await?)
    }

    /// Os bots com o estado para a lista (execuções rodando, última execução, próximo agendamento).
    pub async fn bot_summaries(&self) -> anyhow::Result<Vec<av_core::bots::BotSummary>> {
        self.get("/bots/summary").await
    }

    /// Pede ao bot (`POST /api/bots/{id}/run`, origem `manual`); sem `project`, o projeto da casa do bot.
    pub async fn bot_run(&self, id: Uuid, prompt: &str, project: Option<Uuid>) -> anyhow::Result<Task> {
        let body = av_core::bots::BotRunInput {
            prompt: prompt.to_owned(),
            project_id: project,
            source: av_core::bots::RunSource::Manual,
            schedule_id: None,
            client_ref: None,
            pull: None,
            parent_id: None,
            context: false,
            continue_id: None,
        };
        self.post(&format!("/bots/{id}/run"), Some(&body)).await
    }

    /// As execuções do bot, das mais recentes para as mais antigas.
    pub async fn bot_runs(&self, id: Uuid, limit: usize) -> anyhow::Result<Vec<Task>> {
        self.get(&format!("/bots/{id}/runs?limit={limit}")).await
    }

    pub async fn schedules(&self) -> anyhow::Result<Vec<av_core::schedules::Schedule>> {
        self.get("/schedules").await
    }

    /// "Rodar agora": abre a execução do agendamento já e devolve a tarefa.
    pub async fn run_schedule(&self, id: Uuid) -> anyhow::Result<Task> {
        self.post(&format!("/schedules/{id}/run"), None::<&()>).await
    }

    /// O mesmo num agendamento de workflow: devolve a execução.
    pub async fn run_schedule_workflow(&self, id: Uuid) -> anyhow::Result<av_core::workflows::WorkflowRun> {
        self.post(&format!("/schedules/{id}/run"), None::<&()>).await
    }

    /// A biblioteca de workflows, como o daemon a mostra.
    pub async fn workflows(&self) -> anyhow::Result<serde_json::Value> {
        self.get("/workflows").await
    }

    pub async fn run_workflow(&self, name: &str, project: Uuid, inputs: std::collections::BTreeMap<String, String>) -> anyhow::Result<av_core::workflows::WorkflowRun> {
        let body = serde_json::json!({ "project": project, "inputs": inputs });
        self.post(&format!("/workflows/{}/run", encode(name)), Some(&body)).await
    }

    /// As execuções mais recentes.
    pub async fn workflow_runs(&self, project: Option<Uuid>, open: bool, limit: u32) -> anyhow::Result<Vec<av_core::workflows::WorkflowRun>> {
        let project = project.map(|id| format!("&project={id}")).unwrap_or_default();
        self.get(&format!("/workflow-runs?limit={limit}&open={open}{project}")).await
    }

    /// A execução com os passos, como o daemon a mostra.
    pub async fn workflow_detail(&self, id: Uuid) -> anyhow::Result<serde_json::Value> {
        self.get(&format!("/workflow-runs/{id}")).await
    }

    pub async fn cancel_workflow(&self, id: Uuid) -> anyhow::Result<av_core::workflows::WorkflowRun> {
        self.post(&format!("/workflow-runs/{id}/cancel"), None::<&()>).await
    }

    pub async fn resume_workflow(&self, id: Uuid) -> anyhow::Result<av_core::workflows::WorkflowRun> {
        self.post(&format!("/workflow-runs/{id}/resume"), None::<&()>).await
    }

    pub async fn workflow_run(&self, id: Uuid) -> anyhow::Result<av_core::workflows::WorkflowRun> {
        #[derive(serde::Deserialize)]
        struct Detail {
            run: av_core::workflows::WorkflowRun,
        }
        Ok(self.get::<Detail>(&format!("/workflow-runs/{id}")).await?.run)
    }

    /// Liga ou desliga o agendamento, mantendo o resto como está.
    pub async fn set_schedule_enabled(
        &self,
        schedule: &av_core::schedules::Schedule,
        enabled: bool,
    ) -> anyhow::Result<av_core::schedules::Schedule> {
        let input = av_core::schedules::ScheduleInput {
            name: schedule.name.clone(),
            enabled: Some(enabled),
            recurrence: schedule.recurrence.clone(),
            target: schedule.target.clone(),
            catch_up: Some(schedule.catch_up),
            skip_if_running: Some(schedule.skip_if_running),
        };
        self.put(&format!("/schedules/{}", schedule.id), &input).await
    }

    /// Mensagens do barramento do daemon. `None` é um `resync`: o cliente ficou para trás e deve
    /// recarregar o estado pelo REST.
    pub async fn subscribe(&self) -> anyhow::Result<impl Stream<Item = anyhow::Result<Option<BusMessage>>> + use<>> {
        let (ws, _) = tokio_tungstenite::connect_async(self.ws_request("/api/ws")?)
            .await
            .map_err(|e| self.ws_error(e))?;
        Ok(ws.filter_map(|msg| async move {
            match msg {
                // Só o `resync` vira `None` (recarregar tudo). Uma mensagem que esta CLI não conhece (daemon mais
                // novo) é ignorada: tratada como `resync`, cada uma recarregaria até 1000 tarefas.
                Ok(Message::Text(text)) => match serde_json::from_str::<BusMessage>(&text) {
                    Ok(bus) => Some(Ok(Some(bus))),
                    Err(_) if serde_json::from_str::<serde_json::Value>(&text).is_ok_and(|v| v["kind"] == "resync") => Some(Ok(None)),
                    Err(_) => None,
                },
                Ok(Message::Close(_)) => None,
                Ok(_) => None,
                Err(e) => Some(Err(e.into())),
            }
        }))
    }

    /// Tokens com escopo da API (sem o valor).
    pub async fn connections(&self) -> anyhow::Result<Vec<av_core::connections::Connection>> {
        self.get("/connections").await
    }

    pub async fn connection_candidates(&self) -> anyhow::Result<Vec<av_core::cli_config::ConnectionCandidate>> {
        self.get("/connections/import").await
    }

    pub async fn create_connection(&self, input: &av_core::connections::ConnectionInput) -> anyhow::Result<av_core::connections::Connection> {
        self.post("/connections", Some(input)).await
    }

    pub async fn test_connection(&self, input: &av_core::connections::ConnectionInput) -> anyhow::Result<serde_json::Value> {
        self.post("/connections/test", Some(input)).await
    }

    pub async fn skills(&self) -> anyhow::Result<Vec<av_core::skills::Skill>> {
        self.get("/skills").await
    }

    pub async fn skill_candidates(&self) -> anyhow::Result<Vec<av_core::skills::SkillCandidate>> {
        self.get("/skills/import").await
    }

    pub async fn import_skill(&self, origin: &str, name: &str) -> anyhow::Result<av_core::skills::Skill> {
        self.post("/skills/import", Some(&serde_json::json!({ "origin": origin, "name": name }))).await
    }

    /// O que não está bem agora. `check` confere antes as CLIs e os logins.
    pub async fn problems(&self, check: bool) -> anyhow::Result<av_core::problems::ProblemReport> {
        self.get(&format!("/problems?check={check}")).await
    }

    /// `GET /api/diagnostics`.
    pub async fn diagnostics(&self) -> anyhow::Result<av_core::diagnostics::Diagnostics> {
        self.get("/diagnostics").await
    }

    /// O que uma sessão do terminal na pasta `cwd` recebe.
    pub async fn hub_status(&self, cwd: &str) -> anyhow::Result<serde_json::Value> {
        let resp = self
            .http()
            .get(reqwest::Url::parse_with_params(&format!("{}/hub/status", self.base), [("cwd", cwd)])?)
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        decode(resp).await
    }

    /// Repassa uma mensagem JSON-RPC ao MCP do terminal. `None`: o daemon não tinha o que responder
    /// (notificação).
    pub async fn hub_message(&self, cwd: &str, session: &str, client: &str, message: &str) -> anyhow::Result<Option<String>> {
        let resp = self
            .http()
            .post(reqwest::Url::parse_with_params(&format!("{}/hub/mcp", self.base), [("cwd", cwd), ("session", session), ("client", client)])?)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(message.to_owned())
            .timeout(std::time::Duration::from_secs(660))
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        if resp.status() == reqwest::StatusCode::ACCEPTED {
            return Ok(None);
        }
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            anyhow::bail!("o daemon respondeu {status}: {}", text.chars().take(300).collect::<String>());
        }
        Ok(Some(resp.text().await?))
    }

    pub async fn cli_links(&self) -> anyhow::Result<serde_json::Value> {
        self.get("/hub/clis").await
    }

    /// Liga (`on`) ou desliga a CLI do agent ao agent-vision; `account` é a conta do Claude Code.
    pub async fn set_cli_link(&self, agent: av_core::AgentKind, account: Option<&str>, on: bool) -> anyhow::Result<serde_json::Value> {
        let url = format!("{}/hub/clis/{}{}", self.base, agent.as_str(), account_query(account));
        let req = if on { self.http().post(url) } else { self.http().delete(url) };
        let resp = req.send().await.map_err(|e| self.connect_error(e))?;
        decode(resp).await
    }

    pub async fn install_cli_skill(&self, agent: av_core::AgentKind, account: Option<&str>) -> anyhow::Result<serde_json::Value> {
        let url = format!("{}/hub/clis/{}/skill{}", self.base, agent.as_str(), account_query(account));
        decode(self.http().post(url).send().await.map_err(|e| self.connect_error(e))?).await
    }

    pub async fn tokens(&self) -> anyhow::Result<Vec<av_core::store::ApiToken>> {
        self.get("/tokens").await
    }

    /// Cria um token com escopo; a resposta traz o valor, uma única vez.
    pub async fn create_token(&self, name: &str, scopes: &[String]) -> anyhow::Result<CreatedToken> {
        self.post("/tokens", Some(&serde_json::json!({ "name": name, "scopes": scopes }))).await
    }

    pub async fn revoke_token(&self, id: Uuid) -> anyhow::Result<()> {
        let resp = self
            .http()
            .delete(format!("{}/tokens/{id}", self.base))
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        check(resp).await.map(|_| ())
    }

    pub async fn machines(&self) -> anyhow::Result<serde_json::Value> {
        self.get("/machines").await
    }

    pub async fn machine_invite(&self, addr: Option<&str>) -> anyhow::Result<serde_json::Value> {
        self.post("/machines/invites", Some(&serde_json::json!({ "addr": addr }))).await
    }

    pub async fn machine_join(&self, invite: &str) -> anyhow::Result<serde_json::Value> {
        self.post("/machines/central", Some(&serde_json::json!({ "invite": invite }))).await
    }

    pub async fn machine_status(&self, id: Uuid) -> anyhow::Result<serde_json::Value> {
        self.get(&format!("/machines/{id}/status")).await
    }

    pub async fn machine_remove(&self, id: Uuid) -> anyhow::Result<()> {
        let request = self.http().delete(format!("{}/machines/{id}", self.base));
        check(request.send().await.map_err(|e| self.connect_error(e))?).await.map(|_| ())
    }

    pub async fn machine_leave(&self) -> anyhow::Result<()> {
        let request = self.http().delete(format!("{}/machines/central", self.base));
        check(request.send().await.map_err(|e| self.connect_error(e))?).await.map(|_| ())
    }

    pub async fn machine_catalog(&self, id: Uuid) -> anyhow::Result<av_core::remote::MachineCatalog> {
        self.get(&format!("/machines/{id}/catalog")).await
    }

    pub async fn remote_tasks(&self) -> anyhow::Result<Vec<RemoteTask>> {
        self.get("/remote-tasks").await
    }

    pub async fn remote_task(&self, id: Uuid) -> anyhow::Result<RemoteTask> {
        self.get(&format!("/remote-tasks/{id}")).await
    }

    pub async fn remote_submit(&self, machine: Uuid, spec: &RemoteSpec) -> anyhow::Result<RemoteTask> {
        self.post("/remote-tasks", Some(&serde_json::json!({ "id": Uuid::new_v4(), "machine_id": machine, "spec": spec }))).await
    }

    pub async fn remote_events(&self, id: Uuid, after: u64) -> anyhow::Result<Vec<TaskEvent>> {
        self.get(&format!("/remote-tasks/{id}/events?after={after}")).await
    }

    pub async fn remote_act(&self, id: Uuid, action: &RemoteAction) -> anyhow::Result<RemoteTask> {
        self.post(&format!("/remote-tasks/{id}/actions"), Some(&serde_json::json!({ "id": Uuid::new_v4(), "action": action }))).await
    }

    pub async fn remote_dismiss(&self, id: Uuid, action: Uuid) -> anyhow::Result<RemoteTask> {
        let request = self.http().delete(format!("{}/remote-tasks/{id}/actions/{action}", self.base));
        decode(request.send().await.map_err(|e| self.connect_error(e))?).await
    }

    pub async fn remote_resolve(&self, id: Uuid, resend: bool) -> anyhow::Result<RemoteTask> {
        self.post(&format!("/remote-tasks/{id}/resolve"), Some(&serde_json::json!({ "resend": resend }))).await
    }

    pub async fn remote_review(&self, id: Uuid) -> anyhow::Result<RemoteReview> {
        self.get(&format!("/remote-tasks/{id}/review")).await
    }

    pub async fn remote_delete(&self, id: Uuid, force: bool) -> anyhow::Result<()> {
        let request = self.http().delete(format!("{}/remote-tasks/{id}?force={force}", self.base));
        check(request.send().await.map_err(|e| self.connect_error(e))?).await.map(|_| ())
    }

    pub async fn machine_grants(&self) -> anyhow::Result<serde_json::Value> {
        self.get("/machine-grants").await
    }

    pub async fn machine_share(&self, project: Uuid, permissions: &[av_core::remote::RemotePermission], full: bool) -> anyhow::Result<serde_json::Value> {
        let request = self.http().put(format!("{}/machine-grants/{project}", self.base)).json(&serde_json::json!({ "permissions": permissions, "full": full }));
        Ok(check(request.send().await.map_err(|e| self.connect_error(e))?).await?.json().await?)
    }

    pub async fn machine_unshare(&self, project: Uuid) -> anyhow::Result<()> {
        let request = self.http().delete(format!("{}/machine-grants/{project}", self.base));
        check(request.send().await.map_err(|e| self.connect_error(e))?).await.map(|_| ())
    }

    /// `GET /api/system`, só com o que a CLI usa (a pasta dos plugins e o sandbox).
    pub async fn system_info(&self) -> anyhow::Result<serde_json::Value> {
        self.get("/system").await
    }

    /// O catálogo da loja, buscado agora.
    pub async fn store(&self) -> anyhow::Result<av_core::packages::StoreView> {
        self.get("/store?refresh=true").await
    }

    /// Instala ou atualiza o pacote que a pessoa viu (o daemon recusa se a loja já tem outro).
    pub async fn install_package(&self, package: &av_core::packages::PackageRef) -> anyhow::Result<av_core::packages::InstalledPackage> {
        self.post("/store/install", Some(package)).await
    }

    pub async fn plugins(&self) -> anyhow::Result<Vec<crate::plugin::PluginEntry>> {
        self.get("/plugins").await
    }

    /// Liga o plugin com as permissões que o usuário viu (o daemon recusa se não forem as do manifesto atual).
    pub async fn enable_plugin(&self, id: &str, approval: &serde_json::Value) -> anyhow::Result<crate::plugin::PluginEntry> {
        self.post(&format!("/plugins/{}/enable", encode(id)), Some(approval)).await
    }

    pub async fn disable_plugin(&self, id: &str) -> anyhow::Result<crate::plugin::PluginEntry> {
        self.post(&format!("/plugins/{}/disable", encode(id)), None::<&()>).await
    }

    /// Reinicia o processo de um plugin ligado (o daemon responde depois de encerrar o antigo).
    pub async fn restart_plugin(&self, id: &str) -> anyhow::Result<crate::plugin::PluginEntry> {
        self.post(&format!("/plugins/{}/restart", encode(id)), None::<&()>).await
    }

    pub async fn plugin_extensions(&self, id: &str, update: Option<&serde_json::Value>) -> anyhow::Result<serde_json::Value> {
        let path = format!("/plugins/{}/extensions", encode(id));
        match update {
            Some(policy) => self.put(&path, policy).await,
            None => self.get(&path).await,
        }
    }

    pub async fn plugin_config(&self, id: &str) -> anyhow::Result<crate::plugin::PluginConfig> {
        self.get(&format!("/plugins/{}/config", encode(id))).await
    }

    pub async fn set_plugin_config(
        &self,
        id: &str,
        values: &serde_json::Map<String, serde_json::Value>,
    ) -> anyhow::Result<crate::plugin::PluginConfig> {
        self.put(&format!("/plugins/{}/config", encode(id)), values).await
    }

    pub async fn plugin_logs(&self, id: &str) -> anyhow::Result<Vec<crate::plugin::PluginLogLine>> {
        self.get(&format!("/plugins/{}/logs", encode(id))).await
    }

    /// Apaga do chaveiro os segredos que um plugin removido tinha.
    pub async fn forget_plugin_secrets(&self, id: &str) -> anyhow::Result<()> {
        let request = self.http().delete(format!("{}/plugins/{}/secrets", self.base, encode(id)));
        check(request.send().await.map_err(|e| self.connect_error(e))?).await.map(|_| ())
    }

    /// Aceita o UUID completo ou um prefixo único (como no `docker ps`).
    pub async fn resolve(&self, id_or_prefix: &str) -> anyhow::Result<Uuid> {
        if let Ok(id) = id_or_prefix.parse() {
            return Ok(id);
        }
        self.get(&format!("/tasks/resolve/prefix?prefix={}", encode(&with_hyphens(id_or_prefix)))).await
    }

    /// Entrega o histórico (com `tail`, só os últimos N eventos dele) e depois os eventos ao vivo até o
    /// status terminal.
    pub async fn follow(
        &self,
        id: Uuid,
        tail: Option<usize>,
        on_event: impl FnMut(&TaskEvent),
    ) -> anyhow::Result<TaskStatus> {
        let (mut ws, _) = tokio_tungstenite::connect_async(self.ws_request("/api/ws")?)
            .await
            .map_err(|e| self.ws_error(e))?;
        ws.send(Message::Text(serde_json::json!({"kind": "watch", "tasks": [id]}).to_string().into())).await?;

        let mut log = FollowLog { last_seq: 0, on_event };
        if let Some(n) = tail {
            // O que vem antes da cauda fica para trás: a leitura seguinte parte do último evento dela.
            for event in self.tail_events(id, n).await? {
                log.emit(&event);
            }
        }
        let status = self.sync_follow(id, &mut log).await?;
        if status.is_settled() {
            return Ok(status);
        }

        while let Some(msg) = ws.next().await {
            let Message::Text(text) = msg.map_err(|_| self.follow_dropped(id))? else { continue };
            let recover = match serde_json::from_str::<BusMessage>(&text) {
                Ok(BusMessage::TaskEvent(ev)) if ev.task_id == id && ev.seq > log.last_seq => {
                    if ev.seq != log.last_seq + 1 {
                        true
                    } else {
                        log.emit(&ev);
                        matches!(ev.kind, EventKind::Status { status, .. } if status.is_settled())
                    }
                }
                Ok(BusMessage::TaskUpdated(task)) if task.id == id => task.status.is_settled(),
                Err(_) => match serde_json::from_str::<FollowControl>(&text) {
                    Ok(FollowControl::Watching { data }) => data.seqs.get(&id).is_some_and(|seq| *seq > log.last_seq),
                    Ok(FollowControl::Resync) => true,
                    Err(_) => false,
                },
                _ => false,
            };
            if recover {
                let status = self.sync_follow(id, &mut log).await?;
                if status.is_settled() {
                    return Ok(status);
                }
            }
        }
        // O daemon fechou a conexão: a tarefa pode ter terminado no último instante.
        match self.sync_follow(id, &mut log).await {
            Ok(status) if status.is_settled() => Ok(status),
            _ => Err(self.follow_dropped(id)),
        }
    }

    fn follow_dropped(&self, id: Uuid) -> anyhow::Error {
        anyhow::anyhow!("a conexão com o daemon em {} caiu; acompanhe de novo com `av logs {} -f`", self.addr, crate::render::short(id))
    }

    async fn sync_follow(
        &self,
        id: Uuid,
        log: &mut FollowLog<impl FnMut(&TaskEvent)>,
    ) -> anyhow::Result<TaskStatus> {
        log.read(self, id).await?;
        let status = self.task(id).await?.status;
        // O fim pode ter sido gravado entre o snapshot do log e a consulta de status.
        if status.is_settled() {
            log.read(self, id).await?;
        }
        Ok(status)
    }
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum FollowControl {
    Watching { data: WatchWatermarks },
    Resync,
}

#[derive(serde::Deserialize)]
struct WatchWatermarks {
    seqs: std::collections::HashMap<Uuid, u64>,
}

struct FollowLog<F> {
    last_seq: u64,
    on_event: F,
}

impl<F: FnMut(&TaskEvent)> FollowLog<F> {
    fn emit(&mut self, event: &TaskEvent) {
        if event.seq > self.last_seq {
            self.last_seq = event.seq;
            (self.on_event)(event);
        }
    }

    async fn read(&mut self, client: &Client, id: Uuid) -> anyhow::Result<()> {
        for event in client.events(id, Some(self.last_seq)).await? {
            self.emit(&event);
        }
        Ok(())
    }
}

/// O começo de um id como o daemon o procura: `813b14d7dd5` vira `813b14d7-dd5`.
fn with_hyphens(prefix: &str) -> String {
    let prefix = prefix.trim();
    if prefix.len() <= 8 || !prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
        return prefix.to_owned();
    }
    let mut out = String::with_capacity(prefix.len() + 4);
    for (i, c) in prefix.chars().enumerate() {
        if matches!(i, 8 | 12 | 16 | 20) {
            out.push('-');
        }
        out.push(c);
    }
    out
}

/// Quanto `stop_daemon` espera o daemon sair: o prazo de parada dos serviços (`AV_SERVICE_STOP_SECS`,
/// o mesmo que o daemon usa, padrão 10) e o das CLIs das tarefas (5 s), mais folga para as conexões.
fn stop_wait() -> Duration {
    let services: u64 = std::env::var("AV_SERVICE_STOP_SECS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(10);
    Duration::from_secs(services.max(5) + 15)
}

/// Avisa, uma vez por processo, quando o daemon responde de outra versão: o `av` foi atualizado e o
/// daemon antigo continua no ar, com uma API que pode não ser a que esta CLI espera.
fn warn_version(headers: &HeaderMap) {
    static WARNED: AtomicBool = AtomicBool::new(false);
    let daemon = headers.get(av_daemon::VERSION_HEADER).and_then(|v| v.to_str().ok());
    if let Some(warning) = crate::render::version_warning(daemon, env!("CARGO_PKG_VERSION"))
        && !WARNED.swap(true, Ordering::Relaxed)
    {
        eprintln!("aviso: {warning}");
    }
}

async fn check(resp: Response) -> anyhow::Result<Response> {
    warn_version(resp.headers());
    check_status(resp).await
}

async fn check_status(resp: Response) -> anyhow::Result<Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let msg = body["error"].as_str().unwrap_or("erro desconhecido");
    match status {
        StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST | StatusCode::CONFLICT => bail!("{msg}"),
        StatusCode::FORBIDDEN => bail!("o daemon recusou o pedido: {msg}"),
        StatusCode::UNAUTHORIZED => Err(Unauthorized.into()),
        _ => bail!("daemon respondeu {status}: {msg}"),
    }
}

async fn decode<T: DeserializeOwned>(resp: Response) -> anyhow::Result<T> {
    Ok(check(resp).await?.json().await?)
}

/// Codifica um valor para a query string (tudo fora de `A-Z a-z 0-9 - _ . ~` vira `%XX`).
/// `?account=<conta>` das rotas das CLIs, ou nada.
fn account_query(account: Option<&str>) -> String {
    account.map(|a| format!("?account={}", encode(a))).unwrap_or_default()
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use axum::extract::{Query, WebSocketUpgrade, ws};
    use axum::routing::get;
    use axum::{Json, Router};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    pub(crate) async fn mock_client(app: Router) -> (Client, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = Client::with_token(&listener.local_addr().unwrap().to_string(), av_daemon::TEST_TOKEN);
        let server = tokio::spawn(async { axum::serve(listener, app).await.unwrap() });
        (client, server)
    }

    pub(crate) fn task_fixture(id: Uuid, status: &str) -> Task {
        serde_json::from_value(serde_json::json!({
            "id": id, "agent": "codex", "prompt": "p", "cwd": "/p", "status": status,
            "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null,
            "exit_code": null, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
        })).unwrap()
    }

    pub(crate) fn event_fixture(id: Uuid, seq: u64, kind: EventKind) -> TaskEvent {
        TaskEvent { task_id: id, seq, ts: chrono::Utc::now(), kind }
    }

    fn message(id: Uuid, seq: u64) -> TaskEvent {
        event_fixture(id, seq, EventKind::Message { text: format!("linha {seq}") })
    }

    async fn check_watch(socket: &mut ws::WebSocket, id: Uuid) {
        let Some(Ok(ws::Message::Text(msg))) = socket.recv().await else { panic!("faltou watch") };
        assert_eq!(serde_json::from_str::<serde_json::Value>(&msg).unwrap(),
            serde_json::json!({"kind": "watch", "tasks": [id]}));
    }

    #[tokio::test]
    async fn follow_entrega_saida_gravada_entre_historico_e_status() {
        let id = Uuid::new_v4();
        let cursors = Arc::new(Mutex::new(Vec::new()));
        let app = Router::new()
            .route("/api/ws", get(move |upgrade: WebSocketUpgrade| async move {
                upgrade.protocols(["av.v1"]).on_upgrade(move |mut socket| async move {
                    check_watch(&mut socket, id).await;
                    let _ = socket.recv().await;
                })
            }))
            .route("/api/tasks/{id}", get(move || async move { Json(task_fixture(id, "completed")) }))
            .route("/api/tasks/{id}/events", get({
                let cursors = cursors.clone();
                move |Query(query): Query<HashMap<String, u64>>| {
                    let cursors = cursors.clone();
                    async move {
                        let after = query["after"];
                        cursors.lock().unwrap().push(after);
                        Json(if after == 0 {
                            vec![message(id, 1)]
                        } else {
                            vec![message(id, 2), event_fixture(id, 3, EventKind::Status { status: TaskStatus::Completed, cancelled_by: None })]
                        })
                    }
                }
            }));
        let (client, server) = mock_client(app).await;
        let mut seen = Vec::new();
        let status = tokio::time::timeout(Duration::from_secs(5), client.follow(id, None, |event| seen.push(event.seq)))
            .await.unwrap().unwrap();
        assert_eq!(status, TaskStatus::Completed);
        assert_eq!(seen, [1, 2, 3]);
        assert_eq!(*cursors.lock().unwrap(), [0, 1]);
        server.abort();
    }

    #[tokio::test]
    async fn follow_com_cauda_mostra_so_o_fim_do_historico() {
        let id = Uuid::new_v4();
        let queries = Arc::new(Mutex::new(Vec::new()));
        let app = Router::new()
            .route("/api/ws", get(move |upgrade: WebSocketUpgrade| async move {
                upgrade.protocols(["av.v1"]).on_upgrade(move |mut socket| async move {
                    check_watch(&mut socket, id).await;
                    let _ = socket.recv().await;
                })
            }))
            .route("/api/tasks/{id}", get(move || async move { Json(task_fixture(id, "completed")) }))
            .route("/api/tasks/{id}/events", get({
                let queries = queries.clone();
                move |Query(query): Query<HashMap<String, u64>>| {
                    let queries = queries.clone();
                    async move {
                        queries.lock().unwrap().push(query.clone());
                        Json(match (query.get("tail"), query.get("after")) {
                            (Some(2), None) => vec![message(id, 8), message(id, 9)],
                            (None, Some(9)) => vec![message(id, 10)],
                            _ => vec![],
                        })
                    }
                }
            }));
        let (client, server) = mock_client(app).await;
        let mut seen = Vec::new();
        let status = tokio::time::timeout(Duration::from_secs(5), client.follow(id, Some(2), |event| seen.push(event.seq)))
            .await.unwrap().unwrap();
        assert_eq!(status, TaskStatus::Completed);
        assert_eq!(seen, [8, 9, 10]);
        assert_eq!(queries.lock().unwrap()[0], HashMap::from([("tail".to_owned(), 2)]));
        server.abort();
    }

    #[tokio::test]
    async fn follow_distingue_watching_de_resync_e_termina_sem_duplicar() {
        use std::sync::atomic::AtomicUsize;
        let id = Uuid::new_v4();
        let cursors = Arc::new(Mutex::new(Vec::new()));
        let statuses = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route("/api/ws", get(move |upgrade: WebSocketUpgrade| async move {
                upgrade.protocols(["av.v1"]).on_upgrade(move |mut socket| async move {
                    check_watch(&mut socket, id).await;
                    let watching = serde_json::json!({"kind": "watching", "data": {"seqs": {(id.to_string()): 1}}});
                    let duplicate = serde_json::to_value(BusMessage::TaskEvent(message(id, 1))).unwrap();
                    let live = serde_json::to_value(BusMessage::TaskEvent(message(id, 2))).unwrap();
                    let other = serde_json::to_value(BusMessage::TaskEvent(message(Uuid::new_v4(), 3))).unwrap();
                    let gap = serde_json::to_value(BusMessage::TaskEvent(message(id, 4))).unwrap();
                    let resync = serde_json::json!({"kind": "resync", "data": {"seqs": {}}});
                    for frame in [watching, duplicate, live.clone(), live, other, gap, resync] {
                        socket.send(ws::Message::Text(frame.to_string().into())).await.unwrap();
                    }
                    // Só o resync informa o fim. A conexão permanece aberta.
                    let _ = socket.recv().await;
                })
            }))
            .route("/api/tasks/{id}", get(move || {
                let status = if statuses.fetch_add(1, Ordering::Relaxed) < 2 { "running" } else { "completed" };
                async move { Json(task_fixture(id, status)) }
            }))
            .route("/api/tasks/{id}/events", get({
                let cursors = cursors.clone();
                move |Query(query): Query<HashMap<String, u64>>| {
                    let cursors = cursors.clone();
                    async move {
                        let after = query["after"];
                        cursors.lock().unwrap().push(after);
                        Json(match after {
                            0 => vec![message(id, 1)],
                            2 => vec![message(id, 3), message(id, 4)],
                            4 => vec![message(id, 5), event_fixture(id, 6, EventKind::Status { status: TaskStatus::Completed, cancelled_by: None })],
                            _ => vec![],
                        })
                    }
                }
            }));
        let (client, server) = mock_client(app).await;
        let mut seen = Vec::new();
        let status = tokio::time::timeout(Duration::from_secs(5), client.follow(id, None, |event| seen.push(event.seq)))
            .await.unwrap().unwrap();
        assert_eq!(status, TaskStatus::Completed);
        assert_eq!(seen, [1, 2, 3, 4, 5, 6]);
        assert_eq!(*cursors.lock().unwrap(), [0, 2, 4, 6]);
        server.abort();
    }

    #[test]
    fn follow_le_controles_e_ignora_sequencias_ja_entregues() {
        let id = Uuid::new_v4();
        let watching = serde_json::json!({"kind": "watching", "data": {"seqs": {(id.to_string()): 3}}});
        match serde_json::from_value::<FollowControl>(watching).unwrap() {
            FollowControl::Watching { data } => assert_eq!(data.seqs[&id], 3),
            FollowControl::Resync => panic!("watching lido como resync"),
        }
        assert!(matches!(
            serde_json::from_value::<FollowControl>(serde_json::json!({"kind": "resync", "data": {"seqs": {}}})).unwrap(),
            FollowControl::Resync,
        ));

        let mut seen = Vec::new();
        let mut log = FollowLog { last_seq: 0, on_event: |event: &TaskEvent| seen.push(event.seq) };
        for seq in [1, 2, 1, 2, 3] {
            log.emit(&message(id, seq));
        }
        assert_eq!(seen, [1, 2, 3]);
    }

    #[tokio::test]
    async fn resolve_uuid_completo_sem_consulta() {
        let id = Uuid::parse_str("deadbeef-0000-4000-8000-000000000001").unwrap();
        let (client, server) = mock_client(Router::new()).await;
        server.abort();
        assert_eq!(client.resolve(&id.to_string()).await.unwrap(), id);
    }


    #[test]
    fn prefixo_sem_hifens_ganha_os_do_uuid() {
        let id = "813b14d7-dd55-4004-b0fa-edd0d271d6a2";
        let plain = id.replace('-', "");
        assert_eq!(super::with_hyphens(&plain[..11]), id[..12]);
        assert_eq!(super::with_hyphens(&plain[..31]), id[..35]);
        for same in ["813b14d7", "813b14d7-dd5", "nada-disso-aqui"] {
            assert_eq!(super::with_hyphens(same), same);
        }
    }

    #[test]
    fn endereco_desta_maquina_nao_passa_por_proxy() {
        for local in ["127.0.0.1:7317", "localhost:7317", "[::1]:7317", "0.0.0.0:7317", "[::]:7317", "127.0.0.1", "[::1]", "::1"] {
            assert!(super::is_local(local), "{local}");
        }
        for remote in ["10.0.0.5:7317", "servidor:7317", "localhost.exemplo.com:7317", "[2001:db8::1]:7317"] {
            assert!(!super::is_local(remote), "{remote}");
        }
    }

    #[tokio::test]
    async fn follow_diz_que_a_conexao_caiu_com_a_tarefa_rodando() {
        let id = Uuid::new_v4();
        let app = Router::new()
            .route("/api/ws", get(move |upgrade: WebSocketUpgrade| async move {
                upgrade.on_upgrade(move |mut socket| async move { check_watch(&mut socket, id).await })
            }))
            .route("/api/tasks/{id}", get(move || async move { Json(task_fixture(id, "running")) }))
            .route("/api/tasks/{id}/events", get(|| async { Json(Vec::<TaskEvent>::new()) }));
        let (client, server) = mock_client(app).await;
        let err = tokio::time::timeout(Duration::from_secs(5), client.follow(id, None, |_| {})).await.unwrap().unwrap_err();
        assert!(err.to_string().contains(&format!("av logs {} -f", crate::render::short(id))), "{err}");
        server.abort();
    }

    #[test]
    fn codifica_a_busca_para_a_url() {
        assert_eq!(super::encode("ação & x=1"), "a%C3%A7%C3%A3o%20%26%20x%3D1");
    }

    /// Sobe um `serve` de teste numa porta livre e espera ele responder.
    pub(crate) async fn test_daemon(
        config: av_daemon::Config,
    ) -> (Client, tokio::task::JoinHandle<anyhow::Result<()>>, tokio::sync::oneshot::Sender<()>) {
        let addr = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let daemon = tokio::spawn(av_daemon::serve(av_daemon::Config { addr, ..config }, async move {
            let _ = stopped.await;
        }));
        let client = Client::with_token(&addr.to_string(), av_daemon::TEST_TOKEN);
        for _ in 0..100 {
            if client.health().await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        (client, daemon, stop)
    }

    #[tokio::test]
    async fn daemon_stop_para_o_daemon_e_o_do_app_recusa() {
        let dir = tempfile::tempdir().unwrap();
        let config = av_daemon::Config { db_path: dir.path().join("agent-vision.db"), ..av_daemon::Config::for_tests() };
        let (client, daemon, _stop) = test_daemon(config.clone()).await;
        let health = client.health_info().await.expect("no ar");
        assert_eq!(health["version"], env!("CARGO_PKG_VERSION"));
        assert!(health["tasks"].is_object(), "com o token mestre vem o detalhe: {health}");
        assert!(client.stop_daemon().await.unwrap());
        tokio::time::timeout(Duration::from_secs(5), daemon).await.expect("o serve terminou").unwrap().unwrap();
        assert!(client.health_info().await.is_none());
        assert!(!client.stop_daemon().await.unwrap(), "parado: nada a fazer");

        let owned = av_daemon::Config { api_shutdown: false, db_path: dir.path().join("app.db"), ..config };
        let (client, daemon, stop) = test_daemon(owned).await;
        let err = client.stop_daemon().await.unwrap_err();
        assert!(err.to_string().contains("app"), "{err}");
        assert!(client.health().await, "continua no ar");
        let _ = stop.send(());
        daemon.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn o_daemon_que_para_a_pedido_se_despede_de_quem_ouve() {
        let dir = tempfile::tempdir().unwrap();
        let config = av_daemon::Config { db_path: dir.path().join("agent-vision.db"), ..av_daemon::Config::for_tests() };
        let (client, daemon, _stop) = test_daemon(config).await;
        let (mut ws, _) = tokio_tungstenite::connect_async(client.ws_request("/api/ws").unwrap()).await.unwrap();
        assert!(client.stop_daemon().await.unwrap());
        let code = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match ws.next().await {
                    Some(Ok(Message::Close(frame))) => break frame.map(|frame| u16::from(frame.code)),
                    Some(Ok(_)) => {}
                    other => panic!("caiu sem se despedir: {other:?}"),
                }
            }
        })
        .await
        .expect("fechou a conexão");
        assert_eq!(code, Some(1001), "o app não o abre de novo sozinho");
        tokio::time::timeout(Duration::from_secs(5), daemon).await.expect("o serve terminou").unwrap().unwrap();
    }

    #[tokio::test]
    async fn token_create_list_e_revoke_no_daemon() {
        let dir = tempfile::tempdir().unwrap();
        // Uma porta livre para o daemon de teste (o `serve` não devolve a que o sistema escolheu).
        let addr = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let config = av_daemon::Config { addr, db_path: dir.path().join("agent-vision.db"), ..av_daemon::Config::for_tests() };
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let daemon = tokio::spawn(av_daemon::serve(config, async move {
            let _ = stopped.await;
        }));
        let master = Client::with_token(&addr.to_string(), av_daemon::TEST_TOKEN);
        for _ in 0..100 {
            if master.health().await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        let created = master.create_token("ci", &["tasks:read".into()]).await.unwrap();
        assert!(created.token.starts_with("avt_"));
        let tokens = master.tokens().await.unwrap();
        assert_eq!(tokens.len(), 1);
        assert_eq!((tokens[0].id, tokens[0].name.as_str()), (created.id, "ci"));
        let err = master.create_token("x", &["admin".into()]).await.unwrap_err();
        assert!(err.to_string().contains("escopo desconhecido"), "{err}");

        // O token criado lê tarefas e não cria token nenhum.
        let ci = Client::with_token(&addr.to_string(), &created.token);
        assert!(ci.tasks(10, &TaskQuery::default()).await.unwrap().is_empty());
        let err = ci.create_token("outro", &["tasks:read".into()]).await.unwrap_err();
        assert!(err.to_string().contains("recusou o pedido"), "{err}");

        // Revoga pelo prefixo do id, como o `av token revoke`.
        let prefix = &created.id.simple().to_string()[..6];
        let found = crate::args::find_api_token(&tokens, prefix).unwrap();
        master.revoke_token(found.id).await.unwrap();
        assert!(master.tokens().await.unwrap().is_empty());
        let err = ci.tasks(10, &TaskQuery::default()).await.unwrap_err();
        assert!(err.to_string().contains("recusou a credencial"), "{err}");

        let _ = stop.send(());
        daemon.await.unwrap().unwrap();
    }
}
