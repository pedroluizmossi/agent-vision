//! Os serviços do projeto como ferramentas MCP (ADR 0032): `services`, `service_logs`, `service_start`,
//! `service_restart`, `service_stop` e `service_propose`, da tabela `av_core::orchestration::SERVICE_TOOLS`.
//!
//! # Regras
//!
//! - **Só os serviços que o usuário cadastrou, no projeto de quem chama.** Nada aqui cria, edita ou apaga um
//!   serviço: o comando roda como o usuário, fora de sandbox, e só muda pelo diálogo, com o token mestre.
//! - `service_propose` só confere o rascunho pelas regras do cadastro (`Manager::normalize_service_input`) e o
//!   devolve normalizado em JSON; nada é salvo nem executado. O app lê esse resultado na conversa e abre o diálogo
//!   preenchido, e é o usuário que salva. Num serviço existente (mesmo nome), o que o agent não mandou fica como
//!   está. Vale também na tarefa só leitura e na worktree: não mexe em nada.
//! - O serviço é achado pelo nome, sem diferenciar maiúsculas. Nome que não existe responde com os que existem.
//! - Subir, reiniciar e parar ficam de fora (com o motivo em `skipped`) na tarefa só leitura e na revisão, que
//!   roda na worktree de outra tarefa.
//! - **Tarefa isolada numa worktree aberta** ([`ServicesSource::worktree`], ADR 0037): todas as ferramentas valem
//!   para a execução da tarefa, que roda o código da worktree dela com porta e pasta de dados próprias
//!   (`crate::service`). A execução do projeto, que o usuário usa, não é listada nem tocada por ela.
//! - Subir um serviço que já está de pé devolve o estado, sem reiniciar.
//! - Quem sobe ou reinicia pela ferramenta fica em `ServiceState.started_by`; o daemon para o serviço quando essa
//!   tarefa é encerrada ou apagada ([`crate::service::Services::follow_tasks`]).
//! - O log passa por `av_core::redaction::redact` antes de ir para a CLI: ele entra no contexto do modelo e no log
//!   da tarefa. No máximo [`MAX_LINES`] linhas e [`MAX_LOG_BYTES`] bytes (mantendo o fim do log).
//! - As operações seguem as travas das rotas (`Services::lifecycle`, um start/stop por serviço).

use std::path::PathBuf;

use av_core::orchestration::{SERVICE_CONTROL, SERVICE_INSTRUCTIONS, SERVICE_TOOLS};
use av_core::{Manager, ServiceConfig};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::routes::blocking;
use crate::service::{ServiceError, ServiceState, Services, TaskPlace, run_id};
use crate::tool_sources::{SourceCatalog, ToolSource, listed, text_result};

/// Linhas de `service_logs` sem o argumento.
const DEFAULT_LINES: usize = 200;
/// Teto de linhas de `service_logs`.
pub(crate) const MAX_LINES: usize = 1000;
/// Teto de bytes do texto devolvido por `service_logs` (mantém o fim do log).
pub(crate) const MAX_LOG_BYTES: usize = 24 * 1024;
/// Caracteres das notas de um rascunho de `service_propose`.
const MAX_NOTES: usize = 1000;

pub(crate) struct ServicesSource {
    pub manager: Manager,
    pub services: Services,
    pub project: Uuid,
    /// A tarefa que chama, para `started_by`; `None` na sessão do terminal.
    pub caller: Option<Uuid>,
    /// Por que subir, reiniciar e parar ficam de fora; `None`: valem.
    pub control_off: Option<&'static str>,
    /// Quem chama é uma tarefa isolada com a worktree aberta: as ferramentas valem para a execução dela.
    pub worktree: bool,
}

impl ToolSource for ServicesSource {
    fn id(&self) -> String {
        "services".into()
    }

    fn trusted(&self) -> bool {
        true
    }

    fn catalog(&self) -> BoxFuture<'_, Result<SourceCatalog, String>> {
        Box::pin(async {
            let mut catalog = SourceCatalog { instructions: Some(SERVICE_INSTRUCTIONS.to_owned()), ..Default::default() };
            for tool in SERVICE_TOOLS {
                match self.control_off.filter(|_| SERVICE_CONTROL.contains(&tool.name)) {
                    Some(reason) => catalog.skipped.push((tool.name.to_owned(), reason.to_owned())),
                    None => catalog.tools.push(listed(tool)),
                }
            }
            Ok(catalog)
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, crate::tool_calls::CallError>> {
        Box::pin(async move {
            if self.control_off.is_some() && SERVICE_CONTROL.contains(&tool) {
                return Err(format!("ferramenta desconhecida: {tool}").into());
            }
            let outcome = match tool {
                "services" => self.list().await,
                "service_logs" => self.logs(arguments).await,
                "service_start" | "service_restart" | "service_stop" => self.control(tool, arguments).await,
                "service_propose" => self.propose(arguments).await,
                other => return Err(format!("ferramenta desconhecida: {other}").into()),
            };
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

impl ServicesSource {
    /// A tarefa cuja execução as ferramentas operam; `None`: a do projeto.
    fn task(&self) -> Option<Uuid> {
        self.caller.filter(|_| self.worktree)
    }

    /// A chave da execução do serviço para quem chama.
    fn key(&self, config: &ServiceConfig) -> Uuid {
        run_id(config.id, self.task())
    }

    /// Os serviços do projeto e a pasta onde rodam para quem chama: a do projeto, ou a dele na worktree.
    async fn configs(&self) -> Result<(Vec<ServiceConfig>, PathBuf), String> {
        let (project, task) = (self.project, self.task());
        blocking(&self.manager, move |m| match task {
            Some(task) => m.task_services(task).map(|found| (found.services, found.root)),
            None => Ok((m.services(Some(project))?, m.project_path(project)?)),
        })
        .await
        .map_err(|e| e.to_string())
    }

    async fn find(&self, arguments: &Value) -> Result<(ServiceConfig, PathBuf, Option<TaskPlace>), String> {
        let name = arguments["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or("o argumento `name` é obrigatório")?;
        let (configs, dir) = self.configs().await?;
        let names: Vec<String> = configs.iter().map(|c| c.input.name.clone()).collect();
        let place = self.task().map(|task| TaskPlace { task, siblings: configs.iter().map(|c| (c.input.name.clone(), c.id)).collect() });
        match configs.into_iter().find(|c| c.input.name.eq_ignore_ascii_case(name)) {
            Some(config) => Ok((config, dir, place)),
            None if names.is_empty() => Err(format!("o projeto não tem o serviço {name}: nenhum serviço cadastrado")),
            None => Err(format!("o projeto não tem o serviço {name}; os cadastrados são: {}", names.join(", "))),
        }
    }

    async fn list(&self) -> Result<String, String> {
        let (configs, _) = self.configs().await?;
        if configs.is_empty() {
            return Ok("Nenhum serviço cadastrado neste projeto. Proponha um com `service_propose`: o usuário revisa e \
                       salva o rascunho na conversa."
                .into());
        }
        let list: Vec<Value> = configs.iter().map(|c| self.describe(c, &self.services.state(self.key(c)))).collect();
        Ok(Value::Array(list).to_string())
    }

    async fn logs(&self, arguments: &Value) -> Result<String, String> {
        let (config, ..) = self.find(arguments).await?;
        let lines = arguments["lines"].as_u64().map_or(DEFAULT_LINES, |n| (n as usize).clamp(1, MAX_LINES));
        let Some(text) = self.services.tail(self.key(&config), lines) else {
            return Ok(format!("o serviço {} ainda não rodou desde que o agent-vision subiu", config.input.name));
        };
        let state = self.services.state(self.key(&config));
        let head = format!("serviço {} ({}), últimas linhas:\n", config.input.name, status_text(&state));
        if text.is_empty() {
            return Ok(format!("{head}(sem saída ainda)"));
        }
        // As últimas linhas podem começar no meio de uma chave.
        let redacted = av_core::redaction::redact(crate::terminal::capture::without_cut_key(&text));
        Ok(format!("{head}{}", tail_bytes(&redacted, MAX_LOG_BYTES)))
    }

    async fn control(&self, tool: &str, arguments: &Value) -> Result<String, String> {
        let (config, dir, place) = self.find(arguments).await?;
        if config.input.vault_env.is_some() && tool != "service_stop" {
            return Err("só o usuário pode iniciar serviços com credenciais do cofre".into());
        }
        let key = self.key(&config);
        // Numa task própria, como nas rotas (`routes::services::lifecycle`): se a CLI desiste do pedido no meio,
        // subir, reiniciar ou parar termina do mesmo jeito (senão o processo sobe sem entrar nos `runs`, ou fica em
        // `Stopping` sem o SIGKILL).
        let (services, caller, tool, run_config) = (self.services.clone(), self.caller, tool.to_owned(), config.clone());
        let outcome = tokio::spawn(async move {
            let _guard = services.lifecycle().read().await;
            match tool.as_str() {
                "service_start" => {
                    let state = services.state(key);
                    if state.alive() {
                        return Ok((state, true));
                    }
                    match &place {
                        Some(place) => services.start_for_task(&run_config, &dir, place, caller).await,
                        None => services.start(&run_config, &dir, caller).await,
                    }
                    .map(|s| (s, false))
                }
                "service_restart" => match &place {
                    Some(place) => services.restart_for_task(&run_config, &dir, place, caller).await,
                    None => services.restart(&run_config, &dir, caller).await,
                }
                .map(|s| (s, false)),
                _ => Ok((services.stop(key).await, false)),
            }
        })
        .await
        .map_err(|e| format!("falha no serviço: {e}"))?;
        let (state, already) = outcome.map_err(|e| match e {
            ServiceError::Invalid(msg) | ServiceError::Conflict(msg) => msg,
            ServiceError::Internal(err) => format!("falha no serviço: {err}"),
        })?;
        if already {
            return Ok(format!("já estava de pé: {}", self.describe(&config, &state)));
        }
        Ok(self.describe(&config, &state).to_string())
    }

    async fn propose(&self, arguments: &Value) -> Result<String, String> {
        let text = |field: &str| arguments[field].as_str().map(str::to_owned);
        let name = text("name").map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).ok_or("o argumento `name` é obrigatório")?;
        let (configs, _) = self.configs().await?;
        let existing = configs.into_iter().find(|c| c.input.name.eq_ignore_ascii_case(&name));
        let mut input = existing.as_ref().map(|c| c.input.clone()).unwrap_or_default();
        input.vault_env = None;
        input.name = existing.as_ref().map_or(name, |c| c.input.name.clone());
        if let Some(command) = text("command") {
            input.command = command;
        }
        if let Some(cwd) = text("cwd") {
            input.cwd = cwd;
        }
        if let Some(list) = arguments["env"].as_array() {
            input.env = list
                .iter()
                .map(|item| {
                    let pair = item.as_str().ok_or("cada item de `env` é um texto `NOME=valor`")?;
                    let (key, value) = pair.split_once('=').ok_or_else(|| format!("variável sem `=`: {pair}"))?;
                    Ok((key.trim().to_owned(), value.to_owned()))
                })
                .collect::<Result<_, String>>()?;
        }
        if let Some(file) = text("env_file") {
            input.env_file = Some(file);
        }
        if let Some(url) = text("health_url") {
            input.health_url = Some(url);
        }
        if let Some(command) = text("prepare") {
            // O agent não manda `every_start`: o de um serviço existente fica como o usuário deixou.
            let (cwd, every_start) = input.prepare.as_ref().map_or((String::new(), true), |p| (p.cwd.clone(), p.every_start));
            input.prepare = Some(av_core::ServicePrepare { command, cwd, every_start });
        }
        let service = Manager::normalize_service_input(input).map_err(|e| e.to_string())?;
        let notes: Option<String> = text("notes").map(|n| n.trim().chars().take(MAX_NOTES).collect()).filter(|n: &String| !n.is_empty());
        Ok(json!({
            "message": "Rascunho mostrado ao usuário na conversa; nada foi salvo nem executado. Ele revisa e salva.",
            "service": service,
            "existing": existing.is_some(),
            "notes": notes,
        })
        .to_string())
    }

    fn describe(&self, config: &ServiceConfig, state: &ServiceState) -> Value {
        // Com marcas (`av_core::service_vars`), o endereço de saúde do cadastro não é o desta execução: vale a porta.
        let url = config
            .input
            .health_url
            .clone()
            .filter(|url| !av_core::service_vars::has_vars(url))
            .or_else(|| state.port.map(|port| format!("http://localhost:{port}")));
        let started_by = match state.started_by {
            None if state.started_at.is_some() => Some("usuário".to_owned()),
            None => None,
            Some(id) if Some(id) == self.caller => Some("você".to_owned()),
            Some(id) => Some(format!("tarefa {id}")),
        };
        json!({
            "name": config.input.name,
            "status": status_text(state),
            "port": state.port,
            "url": url,
            "exit_code": state.exit_code,
            "started_by": started_by,
            "where": if self.worktree { "worktree desta tarefa" } else { "pasta do projeto" },
        })
    }
}

fn status_text(state: &ServiceState) -> String {
    serde_json::to_value(state.status).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

/// Mantém no máximo `max` bytes do fim de `text` (em fronteira UTF-8), avisando quando cortou o começo.
fn tail_bytes(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    av_core::cuts::note();
    let mut start = text.len().saturating_sub(max);
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    // Só alinha na próxima quebra de linha se ela estiver perto do corte (até 1 KB),
    // para uma linha gigante não descartar quase todo o orçamento de saída.
    let slice = &text[start..];
    let body = match slice.find('\n') {
        Some(nl) if nl < 1024 && nl + 1 < slice.len() => &slice[nl + 1..],
        _ => slice,
    };
    format!("[log cortado: mostrando os últimos {} KB]\n{body}", max / 1024)
}

// Só no Unix: o comando do serviço é sh POSIX, como nos testes dos serviços em `lib.rs`.
#[cfg(all(test, unix))]
mod tests {
    use std::time::Duration;

    use av_core::{ServiceInput, TaskSpec};
    use serde_json::json;

    use super::*;

    struct Setup {
        _dir: tempfile::TempDir,
        _bin: tempfile::TempDir,
        manager: Manager,
        services: Services,
        project: Uuid,
    }

    fn setup() -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let path = av_core::paths::canonicalize(dir.path()).unwrap();
        // A CLI falsa só existe para o envio aceitar a tarefa onde o `claude` não está instalado (o CI); a tarefa
        // dos testes fica agendada e nunca roda.
        let bin = tempfile::tempdir().unwrap();
        let claude = av_fake_cli::sh(&bin.path().join("claude"), "exit 0");
        let manager =
            Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, claude)].into()).unwrap();
        let project = manager.add_project(path.to_str().unwrap(), None).unwrap().id;
        manager
            .create_service(project, ServiceInput {
                name: "API".into(),
                command: "echo pronto; echo api_key=abc123segredo; sleep 30".into(),
                ..Default::default()
            })
            .unwrap();
        let services = Services::new(manager.clone(), Duration::from_secs(1), Duration::from_secs(1));
        Setup { _dir: dir, _bin: bin, manager, services, project }
    }

    fn source(s: &Setup, caller: Option<Uuid>, control_off: Option<&'static str>) -> ServicesSource {
        ServicesSource { manager: s.manager.clone(), services: s.services.clone(), project: s.project, caller, control_off, worktree: false }
    }

    async fn call(source: &ServicesSource, tool: &str, args: Value) -> (String, bool) {
        let result = source.call(tool, &args).await.unwrap();
        (result["content"][0]["text"].as_str().unwrap().to_owned(), result["isError"] == true)
    }

    async fn wait_log(source: &ServicesSource, text: &str) -> String {
        for _ in 0..100 {
            let (log, _) = call(source, "service_logs", json!({ "name": "api" })).await;
            if log.contains(text) {
                return log;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("o log não chegou a {text}");
    }

    #[tokio::test]
    async fn log_que_comeca_no_meio_de_uma_chave_nao_a_mostra() {
        let s = setup();
        s.manager
            .create_service(s.project, ServiceInput {
                name: "Chave".into(),
                command: "echo '-----BEGIN PRIVATE KEY-----'; echo MIIEmiolo; echo '-----END PRIVATE KEY-----'; echo no ar; sleep 30".into(),
                ..Default::default()
            })
            .unwrap();
        let source = source(&s, None, None);
        call(&source, "service_start", json!({ "name": "Chave" })).await;
        let mut log = String::new();
        for _ in 0..100 {
            log = call(&source, "service_logs", json!({ "name": "Chave", "lines": 3 })).await.0;
            if log.contains("no ar") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(log.contains("no ar") && !log.contains("miolo"), "{log}");
        call(&source, "service_stop", json!({ "name": "Chave" })).await;
    }

    #[tokio::test]
    async fn so_leitura_lista_e_le_o_log_mas_nao_mexe_no_processo() {
        let s = setup();
        let reader = source(&s, Some(Uuid::new_v4()), Some("a tarefa só lê"));
        let catalog = reader.catalog().await.unwrap();
        let names: Vec<&str> = catalog.tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["services", "service_logs", "service_propose"]);
        assert_eq!(catalog.skipped.len(), 3);
        assert!(catalog.skipped.iter().all(|(_, why)| why == "a tarefa só lê"));
        assert!(reader.call("service_start", &json!({ "name": "API" })).await.is_err());
        let (log, _) = call(&reader, "service_logs", json!({ "name": "API" })).await;
        assert!(log.contains("ainda não rodou"), "{log}");
        assert_eq!(s.services.state(s.manager.services(Some(s.project)).unwrap()[0].id).status, crate::service::ServiceStatus::Stopped);
    }

    #[tokio::test]
    async fn rascunho_volta_normalizado_e_nada_e_salvo() {
        let s = setup();
        let reader = source(&s, Some(Uuid::new_v4()), Some("a tarefa só lê"));
        let (out, is_error) = call(&reader, "service_propose", json!({
            "name": "  Front ", "command": " pnpm dev ", "cwd": "web", "env": ["PORT=5173", "MODO=a=b"],
            "health_url": "http://localhost:5173", "prepare": "pnpm install", "notes": "o front do projeto",
        }))
        .await;
        assert!(!is_error, "{out}");
        let out: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(out["existing"], false);
        assert_eq!(out["notes"], "o front do projeto");
        assert_eq!(out["service"]["name"], "Front");
        assert_eq!(out["service"]["command"], "pnpm dev");
        assert_eq!(out["service"]["env"], json!({ "MODO": "a=b", "PORT": "5173" }));
        assert_eq!(out["service"]["prepare"]["command"], "pnpm install");
        assert!(out["message"].as_str().unwrap().contains("nada foi salvo"));
        assert_eq!(s.manager.services(Some(s.project)).unwrap().len(), 1, "o rascunho não cadastra");

        // As regras do cadastro valem: pasta fora do projeto, variável inválida, URL de fora.
        for bad in [
            json!({ "name": "x", "command": "a", "cwd": "../fora" }),
            json!({ "name": "x", "command": "a", "env": ["1X=a"] }),
            json!({ "name": "x", "command": "a", "env": ["SEM_IGUAL"] }),
            json!({ "name": "x", "command": "a", "health_url": "https://exemplo.com" }),
            json!({ "name": "x" }),
        ] {
            let (out, is_error) = call(&reader, "service_propose", bad.clone()).await;
            assert!(is_error, "{bad} → {out}");
        }

        // O nome de um serviço existente propõe a mudança; o que não veio fica como está.
        let (out, _) = call(&reader, "service_propose", json!({ "name": "api", "command": "pnpm start" })).await;
        let out: Value = serde_json::from_str(&out).unwrap();
        assert_eq!((out["existing"].clone(), out["service"]["name"].clone()), (json!(true), json!("API")));
        assert_eq!(out["service"]["command"], "pnpm start");
        assert_eq!(s.manager.services(Some(s.project)).unwrap()[0].input.command, "echo pronto; echo api_key=abc123segredo; sleep 30");
    }

    #[tokio::test]
    async fn agent_sobe_le_o_log_sem_segredo_reinicia_e_para_pelo_nome() {
        let s = setup();
        let me = Uuid::new_v4();
        let tools = source(&s, Some(me), None);
        // Subir pelo agent-vision não pode custar uma busca a mais que subir pelo `Bash`.
        let catalog = tools.catalog().await.unwrap().tools;
        let loaded: Vec<&str> = catalog.iter().filter(|t| t["_meta"]["anthropic/alwaysLoad"] == true).filter_map(|t| t["name"].as_str()).collect();
        assert_eq!(loaded, ["services", "service_start"]);
        let (wrong, is_error) = call(&tools, "service_start", json!({ "name": "web" })).await;
        assert!(is_error && wrong.contains("os cadastrados são: API"), "{wrong}");

        let (started, is_error) = call(&tools, "service_start", json!({ "name": "api" })).await;
        assert!(!is_error, "{started}");
        let started: Value = serde_json::from_str(&started).unwrap();
        assert_eq!(started["started_by"], "você");
        let (again, _) = call(&tools, "service_start", json!({ "name": "API" })).await;
        assert!(again.starts_with("já estava de pé"), "{again}");

        let log = wait_log(&tools, "pronto").await;
        assert!(!log.contains("abc123segredo"), "{log}");
        let (listed, _) = call(&source(&s, None, None), "services", json!({})).await;
        let listed: Value = serde_json::from_str(&listed).unwrap();
        assert_eq!(listed[0]["started_by"], format!("tarefa {me}"));

        let (restarted, is_error) = call(&tools, "service_restart", json!({ "name": "API" })).await;
        assert!(!is_error, "{restarted}");
        let (stopped, is_error) = call(&tools, "service_stop", json!({ "name": "API" })).await;
        assert!(!is_error, "{stopped}");
        assert_eq!(serde_json::from_str::<Value>(&stopped).unwrap()["status"], "stopped");
    }

    #[test]
    fn tail_bytes_corta_comeco_mantendo_fim_e_utf8() {
        assert_eq!(tail_bytes("curto", 100), "curto");
        // Linha gigante (sem quebras próximas do corte) seguida de linha curta: não deve descartar o orçamento.
        let text = format!("{}\nlinha final é válida", "á".repeat(5_000));
        let cut = tail_bytes(&text, 2_048);
        assert!(cut.starts_with("[log cortado: mostrando os últimos 2 KB]\n"), "{cut}");
        assert!(cut.ends_with("linha final é válida"), "{cut}");
        assert!(cut.len() >= 1_500 && cut.len() <= 2_048 + 64, "len={}", cut.len());
    }

    #[tokio::test]
    async fn encerrar_a_conversa_para_o_servico_que_ela_subiu_e_avisa_no_log() {
        let s = setup();
        let path = s.manager.project_path(s.project).unwrap();
        let task = s
            .manager
            .submit(TaskSpec {
                start_at: Some(chrono::Utc::now() + chrono::Duration::days(1)),
                ..serde_json::from_value(json!({ "agent": "claude_code", "prompt": "x", "cwd": path })).unwrap()
            })
            .unwrap();
        let follow = s.services.follow_tasks();
        let (_, is_error) = call(&source(&s, Some(task.id), None), "service_start", json!({ "name": "API" })).await;
        assert!(!is_error);
        let id = s.manager.services(Some(s.project)).unwrap()[0].id;
        assert!(s.services.state(id).alive());

        // Agendada, a tarefa não tem turno: cancelar e encerrar deixam o aviso no log dela.
        let _ = s.manager.cancel(task.id);
        s.manager.set_closed(task.id, true).unwrap();
        for _ in 0..100 {
            if !s.services.state(id).alive() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(!s.services.state(id).alive(), "o serviço continuou de pé");
        let mut noticed = false;
        for _ in 0..50 {
            let events = s.manager.events(task.id, None).unwrap();
            noticed = events.iter().any(|e| matches!(&e.kind, av_core::EventKind::Notice { text } if text.contains("API")));
            if noticed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(noticed, "o log da tarefa não ganhou o aviso");
        follow.abort();
    }
}
