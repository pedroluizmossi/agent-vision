//! Identidades e escopos da API (decisão 0011).
//!
//! O `guard` de [`crate::router`] resolve quem chama num [`Caller`] e o põe nas extensões do pedido; a
//! camada [`enforce`] (um `route_layer`, que roda depois do roteamento, com o `MatchedPath` já
//! conhecido) confere se essa identidade alcança a rota:
//!
//! - [`Caller::Master`] (token mestre: o app e a CLI) alcança tudo.
//! - [`Caller::External`] (token com escopo, de um sistema externo) e [`Caller::Plugin`] só alcançam as
//!   rotas de [`ROUTES`] cujo escopo têm, mais as de [`PUBLIC`]. **Negar por padrão:** rota fora da
//!   tabela responde `403` com `code: "forbidden"`. Tudo o que abre shell, lê ou grava o conteúdo de arquivos, mexe
//!   em serviços, terminais, configurações do daemon, tokens, plugins, no cofre de segredos (`/api/vault*`:
//!   os valores viram credencial das conexões) ou no sistema fica de fora de propósito: só o mestre alcança.
//!
//! Dos arquivos de um projeto, os escopos dão só os nomes: `files:read` lista, e `files:write` cria vazio, renomeia e manda
//! para a lixeira (ADR 0095). O conteúdo só sai e só muda por uma pesquisa, com escopos próprios: `files:search` devolve as linhas
//! encontradas, e `files:replace` troca o texto delas (ADR 0097). Abrir ou gravar um arquivo inteiro continua só do mestre.
//!
//! Três escopos da ADR 0125 abrem parte do que era só do mestre: `changes:read` dá o diff de uma tarefa (só o que ela mudou),
//! `services:*` mostra e opera os serviços já cadastrados, **sem comando, ambiente nem log** (`routes/services.rs`), e `pulls:read` lê os
//! pull requests com o login do usuário. Cadastrar um serviço e publicar um pull request continuam só do mestre.
//!
//! Rota nova precisa de uma linha em [`ROUTES`] (ou fica só do mestre); um teste de `lib.rs` confere
//! que toda linha da tabela é uma rota de verdade e que o resto responde `403` a um token com todos
//! os escopos.

use av_core::model::{MessagePart, PartsError, PartsFrom};
use av_core::{Autonomy, MessageOrigin};
use axum::extract::{MatchedPath, Request};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use uuid::Uuid;

use crate::routes::{ApiResult, error};

/// Os escopos que existem, com a descrição que a CLI e o app mostram. A lista é fechada: um token
/// com escopo desconhecido é recusado na criação.
pub const ALL: &[(&str, &str)] = &[
    ("tasks:read", "Ler tarefas: lista, contagens, detalhes, eventos, árvore, exportação, busca, etiquetas e espera"),
    ("tasks:write", "Criar tarefas (executa código: o agent roda com a autonomia pedida), mandar mensagem, cancelar, reenviar, começar já, anotar e gravar meta"),
    ("tasks:delete", "Apagar tarefas e limpar as antigas"),
    ("worktrees:write", "Mesclar e descartar a worktree de uma tarefa"),
    ("changes:read", "Ler o diff do que uma tarefa mudou, com o conteúdo das linhas"),
    ("projects:read", "Ler os projetos cadastrados, o estado do git e os commits"),
    ("projects:write", "Cadastrar, mudar, pausar e remover projetos"),
    ("projects:clone", "Clonar projetos dos servidores de AV_CLONE_HOSTS com o login do git da máquina e buscar as novidades deles"),
    ("files:read", "Ver os nomes dos arquivos e pastas dos projetos e quais mudaram no git, sem o conteúdo"),
    ("files:write", "Criar arquivos vazios e pastas, renomear, mover e mandar para a lixeira nos projetos"),
    ("files:search", "Pesquisar no texto dos arquivos dos projetos e ler as linhas encontradas, menos nos que o git ignora"),
    ("files:replace", "Trocar texto dentro dos arquivos dos projetos, a partir de uma pesquisa"),
    ("presets:read", "Ler presets"),
    ("presets:write", "Criar, mudar, duplicar e apagar presets"),
    ("events:read", "Seguir o feed de mudanças (/api/changes), o WebSocket do barramento e ver os jobs dos escopos que o token tem"),
    ("work_items:read", "Ler as fontes, a lista e o detalhe dos work items de um projeto"),
    ("work_items:write", "Comentar na issue ou work item de origem de uma tarefa e mudar o estado de um item"),
    ("workflows:read", "Ler os workflows, os modelos e as execuções, e conferir o texto de um workflow"),
    ("workflows:run", "Rodar, cancelar e retomar workflows (executa código: cada passo roda com o acesso que o workflow pede)"),
    ("pulls:read", "Ler os pull requests dos projetos e das tarefas, com o CI, pelo login do usuário no serviço"),
    ("services:read", "Ver os serviços cadastrados e o estado deles, sem o comando, as variáveis e o log"),
    ("services:control", "Subir, parar e reiniciar os serviços já cadastrados (executa código: o comando é o do cadastro)"),
    ("stats:read", "Ler uso, estatísticas, limites das contas e as sessões locais das CLIs"),
];

/// Se `scope` está em [`ALL`].
pub fn is_known(scope: &str) -> bool {
    ALL.iter().any(|(name, _)| *name == scope)
}

/// Rotas que qualquer identidade alcança, sem escopo.
pub const PUBLIC: &[(&str, &str)] = &[("GET", "/api/health"), ("GET", "/api/preview-frame"), ("GET", "/api/mcp-app-frame")];

/// `(método, padrão da rota exatamente como no .route(...), escopo)`. O que não está aqui é só do
/// token mestre.
pub const ROUTES: &[(&str, &str, &str)] = &[
    // tasks:read
    ("GET", "/api/tasks", "tasks:read"),
    ("GET", "/api/tasks/resolve/prefix", "tasks:read"),
    ("GET", "/api/tasks/dashboard", "tasks:read"),
    ("GET", "/api/tasks/counts", "tasks:read"),
    ("GET", "/api/tasks/export.csv", "tasks:read"),
    ("GET", "/api/tasks/activity", "tasks:read"),
    // Tentar de novo uma entrega retida (`/deliveries/retry`) abre um turno: só o mestre.
    ("GET", "/api/tasks/{id}/brief", "tasks:read"),
    ("GET", "/api/tasks/{id}/deliveries", "tasks:read"),
    ("GET", "/api/tasks/{id}/notes", "tasks:read"),
    ("GET", "/api/tasks/{id}/watches", "tasks:read"),
    ("POST", "/api/tasks/wait", "tasks:read"),
    ("GET", "/api/search", "tasks:read"),
    ("GET", "/api/labels", "tasks:read"),
    ("GET", "/api/worktrees", "tasks:read"),
    // Traz as tarefas que falharam inteiras.
    ("GET", "/api/tasks/{id}", "tasks:read"),
    ("GET", "/api/tasks/{id}/events", "tasks:read"),
    ("GET", "/api/tasks/{id}/export", "tasks:read"),
    ("GET", "/api/tasks/{id}/tree", "tasks:read"),
    ("GET", "/api/tasks/{id}/subagents", "tasks:read"),
    ("GET", "/api/tasks/{id}/subagents/{subagent}", "tasks:read"),
    ("GET", "/api/tasks/{id}/comms", "tasks:read"),
    ("GET", "/api/tasks/{id}/tools", "tasks:read"),
    // tasks:write
    ("POST", "/api/tasks", "tasks:write"),
    ("POST", "/api/tasks/preview", "tasks:write"),
    ("GET", "/api/run-choice", "tasks:write"),
    ("POST", "/api/tasks/cancel-all", "tasks:write"),
    ("POST", "/api/tasks/{id}/messages", "tasks:write"),
    // Abre o processo da CLI de uma tarefa que já existe, sem mensagem: menos que mandar uma (linha de cima).
    ("POST", "/api/tasks/{id}/warm", "tasks:write"),
    ("DELETE", "/api/tasks/{id}/queue/{item}", "tasks:write"),
    ("POST", "/api/tasks/{id}/queue/{item}/send", "tasks:write"),
    ("POST", "/api/tasks/{id}/queue/{item}/move", "tasks:write"),
    ("POST", "/api/tasks/{id}/cancel", "tasks:write"),
    // Parar um comando em segundo plano da tarefa é menos que cancelá-la (ADR 0032).
    ("POST", "/api/tasks/{id}/background/{task_id}/stop", "tasks:write"),
    ("POST", "/api/tasks/{id}/background", "tasks:write"),
    // Retirar uma espera é menos que cancelar a tarefa.
    ("DELETE", "/api/tasks/{id}/watches/{watch}", "tasks:write"),
    ("POST", "/api/tasks/{id}/retry", "tasks:write"),
    ("POST", "/api/tasks/{id}/start-now", "tasks:write"),
    ("POST", "/api/tasks/{id}/annotate", "tasks:write"),
    ("POST", "/api/tasks/{id}/close", "tasks:write"),
    ("POST", "/api/tasks/{id}/promote", "tasks:write"),
    ("PUT", "/api/tasks/{id}/meta", "tasks:write"),
    ("POST", "/api/sessions/{agent}/{id}/continue", "tasks:write"),
    // tasks:delete
    ("DELETE", "/api/tasks/{id}", "tasks:delete"),
    ("POST", "/api/tasks/prune", "tasks:delete"),
    // worktrees:write
    ("POST", "/api/tasks/{id}/worktree/merge", "worktrees:write"),
    ("POST", "/api/tasks/{id}/worktree/discard", "worktrees:write"),
    ("GET", "/api/worktrees/triage", "worktrees:write"),
    ("POST", "/api/worktrees/triage/discard", "worktrees:write"),
    ("GET", "/api/workspaces", "projects:read"),
    ("POST", "/api/workspaces", "projects:write"),
    ("PUT", "/api/workspaces/{id}", "projects:write"),
    // projects:read
    ("GET", "/api/projects", "projects:read"),
    ("GET", "/api/projects/{id}/git", "projects:read"),
    ("GET", "/api/projects/{id}/branches", "projects:read"),
    ("GET", "/api/projects/{id}/commits", "projects:read"),
    ("GET", "/api/projects/{id}/history", "projects:read"),
    ("GET", "/api/providers", "projects:read"),
    ("GET", "/api/repos/status", "projects:read"),
    // projects:write
    ("POST", "/api/projects", "projects:write"),
    ("PUT", "/api/projects/{id}", "projects:write"),
    ("DELETE", "/api/projects/{id}", "projects:write"),
    ("POST", "/api/projects/{id}/pause", "projects:write"),
    // A pasta de destino (`into`) e os servidores fora de `AV_CLONE_HOSTS` são só do mestre (`routes/projects.rs`).
    ("POST", "/api/projects/clone", "projects:clone"),
    ("POST", "/api/projects/{id}/fetch", "projects:clone"),
    // files:read. O conteúdo (`/file`, `/base`, `/changes`) fica sem linha.
    ("GET", "/api/projects/{id}/files", "files:read"),
    ("GET", "/api/projects/{id}/file-index", "files:read"),
    ("GET", "/api/projects/{id}/file-status", "files:read"),
    // A mensagem e os nomes dos arquivos do commit, sem o diff.
    ("GET", "/api/projects/{id}/commits/{commit}", "files:read"),
    // files:write
    ("POST", "/api/projects/{id}/entries", "files:write"),
    ("PUT", "/api/projects/{id}/entries", "files:write"),
    ("POST", "/api/projects/{id}/entries/trash", "files:write"),
    // files:search e files:replace: o único caminho até o conteúdo (ADR 0097). São `POST` só pelo tamanho do pedido.
    ("POST", "/api/projects/{id}/search", "files:search"),
    ("POST", "/api/projects/{id}/replace", "files:replace"),
    // presets:read
    ("GET", "/api/presets", "presets:read"),
    // presets:write
    ("POST", "/api/presets", "presets:write"),
    ("PUT", "/api/presets/{id}", "presets:write"),
    ("DELETE", "/api/presets/{id}", "presets:write"),
    ("POST", "/api/presets/{id}/duplicate", "presets:write"),
    // events:read
    ("GET", "/api/changes", "events:read"),
    ("GET", "/api/ws", "events:read"),
    // Filtradas pelo escopo de cada job (`routes::jobs::visible`); cancelar é só do mestre.
    ("GET", "/api/jobs", "events:read"),
    ("GET", "/api/jobs/{id}", "events:read"),
    // work_items:read
    ("GET", "/api/projects/{id}/integrations", "work_items:read"),
    ("GET", "/api/projects/{id}/work-items", "work_items:read"),
    ("GET", "/api/projects/{id}/work-item-columns", "work_items:read"),
    ("GET", "/api/projects/{id}/work-items/{item}", "work_items:read"),
    ("GET", "/api/projects/{id}/work-items/{item}/states", "work_items:read"),
    ("GET", "/api/work-watch", "work_items:read"),
    // work_items:write
    ("POST", "/api/tasks/{id}/source/comment", "work_items:write"),
    ("POST", "/api/projects/{id}/work-items/{item}/state", "work_items:write"),
    ("POST", "/api/work-watch/seen", "work_items:write"),
    // workflows:read. Criar, gravar e apagar são só do mestre: o que está na biblioteca roda com o acesso que pede.
    ("GET", "/api/workflows", "workflows:read"),
    ("GET", "/api/workflows/{name}", "workflows:read"),
    ("GET", "/api/workflow-templates", "workflows:read"),
    ("POST", "/api/workflow-check", "workflows:read"),
    ("GET", "/api/workflow-runs", "workflows:read"),
    ("GET", "/api/workflow-runs/{id}", "workflows:read"),
    // workflows:run. Responder uma confirmação (`/answer`) é só da pessoa: fica sem linha.
    ("POST", "/api/workflows/{name}/run", "workflows:run"),
    ("POST", "/api/workflow-runs/{id}/cancel", "workflows:run"),
    ("POST", "/api/workflow-runs/{id}/resume", "workflows:run"),
    // changes:read
    ("GET", "/api/tasks/{id}/patch", "changes:read"),
    ("GET", "/api/tasks/{id}/review", "changes:read"),
    // pulls:read
    ("GET", "/api/tasks/{id}/pull", "pulls:read"),
    ("GET", "/api/projects/{id}/pulls", "pulls:read"),
    ("GET", "/api/projects/{id}/pulls/{number}", "pulls:read"),
    // services:read
    ("GET", "/api/services", "services:read"),
    ("GET", "/api/services/{id}", "services:read"),
    ("GET", "/api/projects/{id}/services", "services:read"),
    ("GET", "/api/tasks/{id}/services", "services:read"),
    // services:control
    ("POST", "/api/services/{id}/start", "services:control"),
    ("POST", "/api/services/{id}/stop", "services:control"),
    ("POST", "/api/services/{id}/restart", "services:control"),
    ("POST", "/api/tasks/{id}/services/{service}/start", "services:control"),
    ("POST", "/api/tasks/{id}/services/{service}/stop", "services:control"),
    ("POST", "/api/tasks/{id}/services/{service}/restart", "services:control"),
    // stats:read
    ("GET", "/api/projects/{id}/deliveries", "tasks:read"),
    ("GET", "/api/stats/usage", "stats:read"),
    ("GET", "/api/stats/context", "stats:read"),
    ("GET", "/api/stats/tools", "stats:read"),
    ("GET", "/api/stats/hours", "stats:read"),
    ("GET", "/api/stats/top-tasks", "stats:read"),
    ("GET", "/api/stats/presets", "stats:read"),
    ("GET", "/api/stats/estimate", "stats:read"),
    ("GET", "/api/limits", "stats:read"),
    ("GET", "/api/sessions", "stats:read"),
    ("GET", "/api/sessions/search", "stats:read"),
    ("GET", "/api/sessions/stats", "stats:read"),
    ("GET", "/api/sessions/active", "stats:read"),
    ("GET", "/api/sessions/{agent}/{id}", "stats:read"),
    ("GET", "/api/sessions/{agent}/{id}/stats", "stats:read"),
    ("GET", "/api/sessions/{agent}/{id}/comms", "stats:read"),
    ("GET", "/api/sessions/{agent}/{id}/info", "stats:read"),
    ("GET", "/api/comms/tree", "stats:read"),
    ("GET", "/api/comms/pending", "stats:read"),
];

/// O escopo que a rota pede (`HEAD` vale como `GET`). `None`: rota só do mestre (ou pública, ver
/// [`is_public`]).
pub fn required(method: &Method, pattern: &str) -> Option<&'static str> {
    let method = if method == Method::HEAD { "GET" } else { method.as_str() };
    ROUTES.iter().find(|(m, p, _)| *m == method && *p == pattern).map(|(_, _, scope)| *scope)
}

/// Se a rota é de [`PUBLIC`].
pub fn is_public(method: &Method, pattern: &str) -> bool {
    let method = if method == Method::HEAD { "GET" } else { method.as_str() };
    PUBLIC.iter().any(|(m, p)| *m == method && *p == pattern)
}

/// Quem chama a API. O `guard` resolve a partir da credencial e põe nas extensões do pedido; os
/// handlers o recebem como argumento (`caller: Caller`) quando a regra depende de quem chama (namespace
/// do `meta`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// Token mestre (app, CLI `av`): tudo.
    Master,
    /// Token com escopo criado pelo usuário (`/api/tokens`): só as rotas dos escopos.
    External { id: Uuid, name: String, scopes: Vec<String> },
    /// Plugin, com os escopos aprovados ao ligar. Não tem credencial: o hospedeiro de plugins, dentro
    /// do processo, repassa o pedido ao roteador com esta extensão já posta (ver o `guard`). As
    /// tarefas que ele cria não passam de `max_autonomy` (aplicado pelo hospedeiro, em outra fase).
    Plugin { id: String, name: String, scopes: Vec<String>, max_autonomy: Autonomy },
}

impl Caller {
    /// Os escopos; `None` para o mestre, que alcança tudo.
    pub fn scopes(&self) -> Option<&[String]> {
        match self {
            Caller::Master => None,
            Caller::External { scopes, .. } | Caller::Plugin { scopes, .. } => Some(scopes),
        }
    }

    pub fn is_master(&self) -> bool {
        matches!(self, Caller::Master)
    }

    /// Se tem o escopo (o mestre tem todos).
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes().is_none_or(|scopes| scopes.iter().any(|s| s == scope))
    }

    /// Se alcança a rota `pattern` (como no `.route(...)`) com `method`.
    pub fn allows(&self, method: &Method, pattern: &str) -> bool {
        self.is_master() || is_public(method, pattern) || required(method, pattern).is_some_and(|scope| self.has_scope(scope))
    }

    /// Quem pediu o que este pedido abre ou manda. O token de API não diz quem está por trás dele.
    pub fn origin(&self) -> Option<MessageOrigin> {
        match self {
            Caller::Master => Some(MessageOrigin::User),
            Caller::Plugin { .. } => Some(MessageOrigin::Plugin),
            Caller::External { .. } => None,
        }
    }

    /// O id do plugin que chama.
    pub fn plugin(&self) -> Option<String> {
        self.meta_namespace().map(str::to_owned)
    }

    /// As partes de uma mensagem que este pedido manda, conferidas pela regra do core.
    pub(crate) fn accept_parts(&self, parts: Vec<MessagePart>) -> ApiResult<Vec<MessagePart>> {
        let from = match self {
            Caller::Master => PartsFrom::User,
            Caller::Plugin { id, name, .. } => PartsFrom::Plugin { id, name },
            Caller::External { .. } => PartsFrom::Scoped,
        };
        av_core::model::accept(parts, from).map_err(|e| match e {
            PartsError::Forbidden(why) => forbidden(&why).into(),
            PartsError::Invalid(why) => error(StatusCode::BAD_REQUEST, &why).into(),
        })
    }

    /// Se este pedido pode repetir uma mensagem com estas partes: as que ele mesmo mandaria. A de outro plugin não, para não sair com o nome deste.
    pub(crate) fn may_repeat(&self, parts: &[MessagePart]) -> bool {
        match self {
            Caller::Master => true,
            Caller::Plugin { id, .. } => parts.iter().all(|part| matches!(part, MessagePart::Plugin(part) if part.plugin == *id)),
            Caller::External { .. } => parts.is_empty(),
        }
    }

    /// O único namespace de `meta` em que esta identidade grava, se for restrita a um: o plugin grava
    /// só em `<id>.*`. `None`: o mestre e os tokens externos (que ainda não gravam no namespace de
    /// um plugin instalado; ver `routes::tasks::guards::reserved_namespace`).
    pub fn meta_namespace(&self) -> Option<&str> {
        match self {
            Caller::Plugin { id, .. } => Some(id),
            _ => None,
        }
    }
}

/// Handlers recebem quem chama como argumento (`caller: Caller`). O `guard` sempre põe a extensão antes
/// de uma rota com credencial; se faltar, o pedido é recusado (`401`), nunca tratado como do mestre.
/// A única rota sem credencial (`GET /api/health`) continua lendo `Option<Extension<Caller>>`.
impl<S: Send + Sync> axum::extract::FromRequestParts<S> for Caller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts.extensions.get::<Caller>().cloned().ok_or_else(crate::unauthorized)
    }
}

/// `route_layer` que aplica a tabela: roda depois do roteamento (com o `MatchedPath`) e depois do
/// `guard` (com o [`Caller`]). Sem `Caller` só chegam aqui o `GET /api/health` sem credencial e o MCP
/// de cada tarefa (o `guard` já conferiu o token da tarefa); qualquer outra rota sem identidade é
/// recusada, por garantia.
pub(crate) async fn enforce(req: Request, next: Next) -> Response {
    let pattern = req.extensions().get::<MatchedPath>().map(|p| p.as_str().to_owned());
    let Some(pattern) = pattern else {
        return forbidden("rota sem padrão conhecido");
    };
    match req.extensions().get::<Caller>() {
        Some(caller) if caller.allows(req.method(), &pattern) => next.run(req).await,
        Some(caller) => match required(req.method(), &pattern) {
            Some(scope) => {
                let who = match caller {
                    Caller::Plugin { .. } => "o plugin",
                    _ => "o token",
                };
                forbidden(&format!("{who} não tem o escopo {scope}, que esta rota pede"))
            }
            None => forbidden("esta rota é só do token mestre"),
        },
        None if pattern.starts_with("/mcp/") || is_public(req.method(), &pattern) => next.run(req).await,
        None => crate::unauthorized(),
    }
}

pub(crate) fn forbidden(message: &str) -> Response {
    (StatusCode::FORBIDDEN, axum::Json(json!({ "error": message, "code": "forbidden" }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parte_de_um_plugin_leva_o_id_e_o_nome_do_manifesto() {
        let part = |kind: &str| -> Vec<MessagePart> {
            serde_json::from_value(serde_json::json!([{ "type": kind, "plugin": "outro", "name": "agent-vision", "title": "Erro", "kind": "git", "label": "", "text": "x" }])).unwrap()
        };
        let plugin = Caller::Plugin { id: "sentry".into(), name: "Sentry".into(), scopes: vec!["tasks:write".into()], max_autonomy: Autonomy::Full };
        let Ok(parts) = plugin.accept_parts(part("plugin")) else { panic!("o plugin manda a parte dele") };
        assert!(matches!(&parts[..], [MessagePart::Plugin(p)] if p.plugin == "sentry" && p.name == "Sentry"), "{parts:?}");
        assert!(plugin.accept_parts(part("reference")).is_err() && Caller::Master.accept_parts(part("reference")).is_ok());
        let external = Caller::External { id: Uuid::nil(), name: "x".into(), scopes: vec!["tasks:write".into()] };
        assert!(external.accept_parts(part("plugin")).is_err() && external.accept_parts(Vec::new()).is_ok());
        // Repetir a mensagem de outro plugin a faria sair com o nome deste.
        assert!(plugin.may_repeat(&parts) && !plugin.may_repeat(&part("plugin")) && !plugin.may_repeat(&part("reference")) && plugin.may_repeat(&[]));
        assert!(!external.may_repeat(&parts) && external.may_repeat(&[]) && Caller::Master.may_repeat(&part("reference")));
    }

    #[test]
    fn tabela_so_usa_escopos_conhecidos_e_nao_repete_rota() {
        for (method, pattern, scope) in ROUTES {
            assert!(is_known(scope), "{method} {pattern}: escopo desconhecido {scope}");
            assert!(["GET", "POST", "PUT", "DELETE"].contains(method), "{method} {pattern}");
            let n = ROUTES.iter().filter(|(m, p, _)| m == method && p == pattern).count();
            assert_eq!(n, 1, "{method} {pattern} aparece {n} vezes");
        }
        for (scope, _) in ALL {
            assert!(ROUTES.iter().any(|(_, _, s)| s == scope), "escopo {scope} sem nenhuma rota");
        }
        assert!(!is_known("admin"));
    }

    #[test]
    fn identidades_alcancam_so_o_que_devem() {
        let get = Method::GET;
        let leitor = Caller::External { id: Uuid::nil(), name: "ci".into(), scopes: vec!["tasks:read".into()] };
        assert!(leitor.allows(&get, "/api/tasks"));
        assert!(leitor.allows(&Method::HEAD, "/api/tasks"));
        assert!(!leitor.allows(&Method::POST, "/api/tasks"));
        assert!(!leitor.allows(&get, "/api/terminals"));
        assert!(leitor.allows(&get, "/api/health"));
        assert!(Caller::Master.allows(&get, "/api/terminals"));
        let plugin = Caller::Plugin { id: "workflow".into(), name: "Workflow".into(), scopes: vec!["events:read".into()], max_autonomy: Autonomy::Full };
        assert!(plugin.allows(&get, "/api/changes"));
        assert!(!plugin.allows(&get, "/api/tasks"));
        assert_eq!(plugin.meta_namespace(), Some("workflow"));
        assert_eq!(leitor.meta_namespace(), None);
    }

    #[test]
    fn terminais_sao_so_do_mestre() {
        // Abrem um shell e podem rodar um comando nele: nem com todos os escopos.
        assert!(ROUTES.iter().all(|(_, pattern, _)| !pattern.starts_with("/api/terminals")));
        let scopes: Vec<String> = ALL.iter().map(|(s, _)| (*s).to_owned()).collect();
        assert!(!Caller::External { id: Uuid::nil(), name: "x".into(), scopes: scopes.clone() }.allows(&Method::POST, "/api/terminals"));
        assert!(!Caller::Plugin { id: "x".into(), name: "X".into(), scopes, max_autonomy: Autonomy::Full }.allows(&Method::POST, "/api/terminals"));
    }

    #[test]
    fn cofre_e_so_do_mestre() {
        assert!(ROUTES.iter().all(|(_, pattern, _)| !pattern.starts_with("/api/vault")));
        let todos = Caller::External { id: Uuid::nil(), name: "x".into(), scopes: ALL.iter().map(|(s, _)| (*s).to_owned()).collect() };
        for method in [Method::GET, Method::PUT, Method::DELETE] {
            assert!(!todos.allows(&method, "/api/vault"), "{method}");
            assert!(!todos.allows(&method, "/api/vault/{name}"), "{method}");
            assert!(!todos.allows(&method, "/api/vault/{name}/history"), "{method}");
        }
        assert!(Caller::Master.allows(&Method::PUT, "/api/vault/{name}"));
    }
}
