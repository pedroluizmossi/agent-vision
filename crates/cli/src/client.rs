//! Cliente HTTP/WebSocket da API do daemon.

use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, bail};
use av_core::{
    AgentInfo, AgentKind, BusMessage, EventKind, ModelInfo, Project, PruneReport, SearchResult, Task, TaskEvent, TaskReview, TaskSpec,
    TaskStatus, TaskTemplate, UsageRow,
};
use futures_util::{Stream, StreamExt};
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

pub struct Client {
    addr: String,
    base: String,
    /// Cliente HTTP com o token mestre como cabeçalho padrão. Refeito depois do `ensure_daemon`, que
    /// pode ter acabado de criar o arquivo do token.
    http: std::sync::RwLock<reqwest::Client>,
    token: std::sync::RwLock<Option<String>>,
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

    /// Relê o token (`AV_TOKEN` ou o arquivo `token` ao lado do banco) e refaz o cliente HTTP.
    fn reload_token(&self) {
        let token = av_daemon::token::client_token().unwrap_or_else(|e| {
            eprintln!("aviso: {e:#}");
            None
        });
        self.use_token(token);
    }

    /// Só para os testes: um cliente com este token, sem ler `AV_TOKEN` nem o arquivo.
    #[cfg(test)]
    fn with_token(addr: &str, token: &str) -> Self {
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
        let http = reqwest::Client::builder().default_headers(headers).build().unwrap_or_default();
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
        } else {
            e.into()
        }
    }

    pub async fn health(&self) -> bool {
        self.http()
            .get(format!("{}/health", self.base))
            .timeout(Duration::from_secs(1))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
    }

    /// Sobe o daemon em segundo plano se ele não estiver respondendo.
    pub async fn ensure_daemon(&self) -> anyhow::Result<()> {
        if self.health().await {
            return Ok(());
        }
        let log_path = av_daemon::default_db_path().with_file_name("daemon.log");
        if let Some(dir) = log_path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)?;
        let mut cmd = std::process::Command::new(std::env::current_exe()?);
        cmd.args(["--addr", &self.addr, "daemon"])
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        cmd.spawn().context("falha ao iniciar o daemon")?;
        eprintln!("daemon iniciado em segundo plano (log: {})", log_path.display());

        for _ in 0..30 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if self.health().await {
                // O daemon novo pode ter acabado de criar o arquivo do token.
                self.reload_token();
                return Ok(());
            }
        }
        bail!("o daemon não respondeu; veja {}", log_path.display())
    }

    pub async fn agents(&self) -> anyhow::Result<Vec<AgentInfo>> {
        self.get("/agents").await
    }

    /// Catálogo de modelos da CLI. `cached` não abre a CLI: só o que o daemon já consultou.
    pub async fn models(&self, kind: AgentKind, cached: bool, refresh: bool) -> anyhow::Result<Vec<ModelInfo>> {
        self.get(&format!("/agents/{}/models?cached={cached}&refresh={refresh}", kind.as_str())).await
    }

    pub async fn presets(&self) -> anyhow::Result<Vec<av_core::Preset>> {
        self.get("/presets").await
    }

    pub async fn tasks(&self, limit: usize) -> anyhow::Result<Vec<Task>> {
        self.get(&format!("/tasks?limit={limit}")).await
    }

    /// Tarefas com a etiqueta (filtro `?label=` do daemon).
    pub async fn tasks_labeled(&self, limit: usize, label: &str) -> anyhow::Result<Vec<Task>> {
        self.get(&format!("/tasks?limit={limit}&label={}", encode(label))).await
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

    /// Presets e modelos de tarefa num JSON portátil.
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

    pub async fn task(&self, id: Uuid) -> anyhow::Result<Task> {
        self.get(&format!("/tasks/{id}")).await
    }

    pub async fn events(&self, id: Uuid, after: Option<u64>) -> anyhow::Result<Vec<TaskEvent>> {
        match after {
            Some(a) => self.get(&format!("/tasks/{id}/events?after={a}")).await,
            None => self.get(&format!("/tasks/{id}/events")).await,
        }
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

    pub async fn patch(&self, id: Uuid) -> anyhow::Result<String> {
        let resp = self
            .http()
            .get(format!("{}/tasks/{id}/patch", self.base))
            .send()
            .await
            .map_err(|e| self.connect_error(e))?;
        Ok(check(resp).await?.text().await?)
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

    /// Mescla o trabalho da worktree na branch atual do projeto e remove a worktree.
    pub async fn set_project_paused(&self, id: Uuid, paused: bool) -> anyhow::Result<Project> {
        self.post(&format!("/projects/{id}/pause"), Some(&serde_json::json!({ "paused": paused }))).await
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

    /// Uso agregado por dia, agent, modelo e pasta. `tz_offset`: minutos do fuso local em relação
    /// ao UTC, para os dias baterem com o relógio do usuário.
    pub async fn usage(&self, days: u32, tz_offset: i32) -> anyhow::Result<Vec<UsageRow>> {
        self.get(&format!("/stats/usage?days={days}&tz_offset={tz_offset}")).await
    }

    pub async fn templates(&self) -> anyhow::Result<Vec<TaskTemplate>> {
        self.get("/templates").await
    }

    /// Roda um modelo de tarefa; sem `project`, no projeto salvo no modelo. `vars` preenche as
    /// variáveis `{{nome}}` do prompt.
    pub async fn run_template(
        &self,
        id: Uuid,
        project: Option<Uuid>,
        vars: &std::collections::HashMap<String, String>,
    ) -> anyhow::Result<Task> {
        let body = serde_json::json!({ "project_id": project, "vars": vars });
        self.post(&format!("/templates/{id}/run"), Some(&body)).await
    }

    /// Mensagens do barramento do daemon. `None` é um `resync`: o cliente ficou para trás e deve
    /// recarregar o estado pelo REST.
    pub async fn subscribe(&self) -> anyhow::Result<impl Stream<Item = anyhow::Result<Option<BusMessage>>> + use<>> {
        let (ws, _) = tokio_tungstenite::connect_async(self.ws_request("/api/ws")?)
            .await
            .map_err(|_| anyhow::anyhow!("não foi possível falar com o daemon em {} (rode `av daemon`)", self.addr))?;
        Ok(ws.filter_map(|msg| async move {
            match msg {
                Ok(Message::Text(text)) => Some(Ok(serde_json::from_str::<BusMessage>(&text).ok())),
                Ok(Message::Close(_)) => None,
                Ok(_) => None,
                Err(e) => Some(Err(e.into())),
            }
        }))
    }

    /// Tokens com escopo da API (sem o valor).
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

    /// Aceita o UUID completo ou um prefixo único (como no `docker ps`).
    pub async fn resolve(&self, id_or_prefix: &str) -> anyhow::Result<Uuid> {
        if let Ok(id) = id_or_prefix.parse() {
            return Ok(id);
        }
        let prefix = id_or_prefix.to_ascii_lowercase();
        let matches: Vec<Uuid> = self
            .tasks(1000)
            .await?
            .into_iter()
            .map(|t| t.id)
            .filter(|id| id.to_string().starts_with(&prefix))
            .collect();
        match matches.as_slice() {
            [id] => Ok(*id),
            [] => bail!("nenhuma tarefa com id começando por `{id_or_prefix}`"),
            _ => bail!("prefixo `{id_or_prefix}` é ambíguo ({} tarefas)", matches.len()),
        }
    }

    /// Entrega o histórico e depois os eventos ao vivo até o status terminal.
    pub async fn follow(
        &self,
        id: Uuid,
        mut on_event: impl FnMut(&TaskEvent),
    ) -> anyhow::Result<TaskStatus> {
        // Assina antes de ler o histórico para não perder eventos no intervalo.
        let (mut ws, _) = tokio_tungstenite::connect_async(self.ws_request("/api/ws")?)
            .await
            .context("falha ao conectar no WebSocket do daemon")?;

        let mut last_seq = 0;
        for ev in self.events(id, None).await? {
            last_seq = ev.seq;
            on_event(&ev);
        }
        let task = self.task(id).await?;
        if task.status.is_terminal() {
            return Ok(task.status);
        }

        while let Some(msg) = ws.next().await {
            let Message::Text(text) = msg? else { continue };
            let Ok(bus) = serde_json::from_str::<BusMessage>(&text) else {
                // `resync`: recupera pelo REST o que ficou para trás.
                for ev in self.events(id, Some(last_seq)).await? {
                    last_seq = ev.seq;
                    on_event(&ev);
                }
                continue;
            };
            if let BusMessage::TaskEvent(ev) = bus
                && ev.task_id == id
                && ev.seq > last_seq
            {
                last_seq = ev.seq;
                on_event(&ev);
                if let EventKind::Status { status } = ev.kind
                    && status.is_terminal()
                {
                    return Ok(status);
                }
            }
        }
        Ok(self.task(id).await?.status)
    }
}

async fn check(resp: Response) -> anyhow::Result<Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    let msg = body["error"].as_str().unwrap_or("erro desconhecido");
    match status {
        StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST | StatusCode::CONFLICT => bail!("{msg}"),
        StatusCode::FORBIDDEN => bail!("o daemon recusou o pedido: {msg}"),
        StatusCode::UNAUTHORIZED => bail!(
            "o daemon recusou a credencial: o token vem de `AV_TOKEN` ou do arquivo `token` ao lado do banco \
             (`AV_DB`); confira com `av token show` (depois de `av token rotate`, reinicie o daemon)"
        ),
        _ => bail!("daemon respondeu {status}: {msg}"),
    }
}

async fn decode<T: DeserializeOwned>(resp: Response) -> anyhow::Result<T> {
    Ok(check(resp).await?.json().await?)
}

/// Codifica um valor para a query string (tudo fora de `A-Z a-z 0-9 - _ . ~` vira `%XX`).
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codifica_a_busca_para_a_url() {
        assert_eq!(super::encode("ação & x=1"), "a%C3%A7%C3%A3o%20%26%20x%3D1");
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
        assert!(ci.tasks(10).await.unwrap().is_empty());
        let err = ci.create_token("outro", &["tasks:read".into()]).await.unwrap_err();
        assert!(err.to_string().contains("recusou o pedido"), "{err}");

        // Revoga pelo prefixo do id, como o `av token revoke`.
        let prefix = &created.id.simple().to_string()[..6];
        let found = crate::args::find_api_token(&tokens, prefix).unwrap();
        master.revoke_token(found.id).await.unwrap();
        assert!(master.tokens().await.unwrap().is_empty());
        let err = ci.tasks(10).await.unwrap_err();
        assert!(err.to_string().contains("recusou a credencial"), "{err}");

        let _ = stop.send(());
        daemon.await.unwrap().unwrap();
    }
}
