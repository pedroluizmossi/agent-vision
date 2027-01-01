//! Os serviços do projeto como ferramentas MCP (ADR 0032): `services`, `service_logs`, `service_start`,
//! `service_restart`, `service_stop`, `service_watch`, `service_add` e `service_propose`, da tabela `av_core::orchestration::SERVICE_TOOLS`.
//!
//! # Regras
//!
//! - **Qualquer serviço cadastrado, de qualquer projeto** (ADR 0082). O projeto do serviço é a pasta onde ele roda. Sem
//!   `project`, o nome vale primeiro no projeto de quem chama e depois nos outros, se for de um só. O de outro projeto roda
//!   sempre na pasta dele, mesmo que quem chama esteja numa worktree. `services` mostra o que o usuário escolheu para o
//!   projeto (`ServicePrefs.shown`), e com `all` mostra todos: a escolha organiza, não impede.
//! - **`service_add` cadastra um serviço novo, e nada mais.** Mudar ou apagar um que existe segue com o usuário: o comando
//!   pode ser um que ele já roda, com credencial do cofre. Só na conversa que fala com o usuário
//!   ([`ServicesSource::add_off`]), num turno que ele pediu (`Manager::check_adds_services`, conferido a cada chamada) e com
//!   `ServicePrefs.create`; quem não pode cadastrar propõe.
//! - `service_propose` só confere o rascunho pelas regras do cadastro (`Manager::normalize_service_input`) e o
//!   devolve normalizado em JSON; nada é salvo nem executado. O app lê esse resultado na conversa e abre o diálogo
//!   preenchido, e é o usuário que salva. Num serviço existente (mesmo nome), o que o agent não mandou fica como
//!   está. Vale também na tarefa só leitura e na worktree: não mexe em nada. O rascunho para outro projeto leva `project`,
//!   que é onde o app o salva. Sem `project`, o nome que só existe em outro projeto é recusado: não dá para saber se é a
//!   mudança daquele ou um novo aqui.
//! - **O valor de uma variável do cadastro nunca volta para o agent**: pode ser um segredo, de qualquer projeto. O rascunho
//!   leva só os nomes das que ficam como estão (`env_kept`), e o app completa os valores pelo cadastro.
//! - `service_watch` registra a espera pela queda (`Manager::watch_service`) e só depois confere que o serviço segue de
//!   pé: a queda entre as duas coisas não se perde. Só na conversa que fala com o usuário ([`ServicesSource::watch_off`]).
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
//! - A conversa do assistente não tem projeto e segue um nível: ela tem as ferramentas dela, que chegam aqui por [`UserServices`],
//!   em nome do usuário (ADR 0111).

use std::path::PathBuf;

use av_core::manager::{ServiceReply, ServiceRunner};
use av_core::orchestration::{SERVICE_CONTROL, SERVICE_INSTRUCTIONS, SERVICE_TOOLS, SERVICE_WATCH_INSTRUCTIONS};
use av_core::{Manager, Project, ServiceConfig};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::routes::blocking;
use crate::service::{ServiceError, ServiceState, Services, TaskPlace, WeakServices, run_id};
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
    /// Por que `service_watch` fica de fora; `None`: vale.
    pub watch_off: Option<&'static str>,
    /// Por que `service_add` fica de fora; `None`: vale, se o projeto deixar.
    pub add_off: Option<&'static str>,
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
            let mut guide = SERVICE_INSTRUCTIONS.to_owned();
            if self.off("service_watch").is_none() {
                guide = format!("{guide} {SERVICE_WATCH_INSTRUCTIONS}");
            }
            let mut catalog = SourceCatalog { instructions: Some(guide), ..Default::default() };
            for tool in SERVICE_TOOLS {
                match self.off(tool.name) {
                    Some(reason) => catalog.skipped.push((tool.name.to_owned(), reason.to_owned())),
                    None => catalog.tools.push(listed(tool)),
                }
            }
            Ok(catalog)
        })
    }

    fn call<'a>(&'a self, tool: &'a str, arguments: &'a Value) -> BoxFuture<'a, Result<Value, crate::tool_calls::CallError>> {
        Box::pin(async move {
            if self.off(tool).is_some() {
                return Err(format!("ferramenta desconhecida: {tool}").into());
            }
            let outcome = match tool {
                "services" => self.list(arguments).await,
                "service_logs" => self.logs(arguments).await,
                "service_start" | "service_restart" | "service_stop" => self.control(tool, arguments).await,
                "service_watch" => self.watch(arguments).await,
                "service_propose" => self.propose(arguments).await,
                "service_add" => self.add(arguments).await,
                other => return Err(format!("ferramenta desconhecida: {other}").into()),
            };
            let is_error = outcome.is_err();
            Ok(text_result(outcome.unwrap_or_else(|e| e), is_error))
        })
    }
}

/// A porta do core para os serviços (`av_core::manager::ServiceRunner`): as mesmas ferramentas, como se o usuário as chamasse.
pub(crate) struct UserServices(pub WeakServices);

impl UserServices {
    fn source(&self, manager: &Manager, project: Uuid) -> Option<ServicesSource> {
        let services = self.0.upgrade()?;
        let off = Some("vale só nas conversas de um projeto");
        Some(ServicesSource { manager: manager.clone(), services, project, caller: None, control_off: None, watch_off: off, add_off: off, worktree: false })
    }
}

impl ServiceRunner for UserServices {
    fn call(&self, manager: &Manager, project: Uuid, tool: &'static str, arguments: Value) -> ServiceReply {
        let source = self.source(manager, project);
        Box::pin(async move {
            let source = source.ok_or("o daemon está parando")?;
            match tool {
                "service_logs" => source.logs(&arguments).await,
                _ => source.control(tool, &arguments).await,
            }
        })
    }

    fn state(&self, manager: &Manager, service: &ServiceConfig) -> Value {
        let Some(source) = self.source(manager, service.project_id) else { return Value::Null };
        let now = source.describe(service, &source.services.state(service.id), None);
        json!({ "status": now["status"], "port": now["port"], "url": now["url"], "exit_code": now["exit_code"] })
    }
}

/// Um serviço achado para quem chama.
struct Found {
    config: ServiceConfig,
    dir: PathBuf,
    /// A chave da execução que quem chama opera.
    key: Uuid,
    /// A tarefa e a worktree dela; `None`: roda na pasta do projeto.
    place: Option<TaskPlace>,
    /// O projeto do serviço, quando não é o de quem chama.
    other: Option<Project>,
}

impl ServicesSource {
    /// Por que `tool` não vale para quem chama.
    fn off(&self, tool: &str) -> Option<&'static str> {
        match tool {
            "service_watch" => self.watch_off,
            "service_add" => self.control_off.or(self.add_off),
            _ => self.control_off.filter(|_| SERVICE_CONTROL.contains(&tool)),
        }
    }

    /// O outro projeto que `project` nomeia; `None`: o de quem chama.
    async fn other(&self, arguments: &Value) -> Result<Option<Project>, String> {
        let Some(wanted) = arguments["project"].as_str().map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned) else {
            return Ok(None);
        };
        let found = blocking(&self.manager, move |m| m.service_project(&wanted)).await.map_err(|e| e.to_string())?;
        Ok((found.id != self.project).then_some(found))
    }

    /// Os projetos de fora que têm um serviço com este nome; nenhum, se o de quem chama tem.
    async fn owners(&self, name: &str) -> Result<Vec<Project>, String> {
        let project = self.project;
        let all = blocking(&self.manager, move |m| m.services_from(project)).await.map_err(|e| e.to_string())?;
        let found: Vec<Project> = all.into_iter().filter(|(c, _)| c.input.name.eq_ignore_ascii_case(name)).map(|(_, p)| p).collect();
        Ok(if found.iter().any(|p| p.id == project) { Vec::new() } else { found })
    }

    /// O projeto de fora que tem um serviço com este nome, quando o de quem chama não tem.
    async fn elsewhere(&self, name: &str) -> Result<Option<Project>, String> {
        let mut found = self.owners(name).await?;
        match found.len() {
            0 | 1 => Ok(found.pop()),
            _ => {
                let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
                Err(format!("mais de um projeto tem o serviço {name}: diga em `project` qual ({})", names.join(", ")))
            }
        }
    }

    /// A tarefa cuja execução as ferramentas operam; `None`: a do projeto.
    fn task(&self) -> Option<Uuid> {
        self.caller.filter(|_| self.worktree)
    }

    /// Os serviços do projeto e a pasta onde rodam para quem chama: a do projeto (sempre, se é `other`), ou a dele na
    /// worktree.
    async fn configs(&self, other: Option<&Project>) -> Result<(Vec<ServiceConfig>, PathBuf), String> {
        let (project, task) = other.map_or((self.project, self.task()), |p| (p.id, None));
        blocking(&self.manager, move |m| match task {
            Some(task) => m.task_services(task).map(|found| (found.services, found.root)),
            None => Ok((m.services(Some(project))?, m.project_path(project)?)),
        })
        .await
        .map_err(|e| e.to_string())
    }

    async fn find(&self, arguments: &Value) -> Result<Found, String> {
        let name = arguments["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or("o argumento `name` é obrigatório")?;
        let other = match arguments["project"].as_str().map(str::trim).filter(|p| !p.is_empty()) {
            Some(_) => self.other(arguments).await?,
            None => self.elsewhere(name).await?,
        };
        let (configs, dir) = self.configs(other.as_ref()).await?;
        let task = self.task().filter(|_| other.is_none());
        let names: Vec<String> = configs.iter().map(|c| c.input.name.clone()).collect();
        let place = task.map(|task| TaskPlace { task, siblings: configs.iter().map(|c| (c.input.name.clone(), c.id)).collect() });
        match configs.into_iter().find(|c| c.input.name.eq_ignore_ascii_case(name)) {
            Some(config) => Ok(Found { key: run_id(config.id, task), config, dir, place, other }),
            None if names.is_empty() => Err(format!("o projeto não tem o serviço {name}: nenhum serviço cadastrado")),
            None => Err(format!("o projeto não tem o serviço {name}; os cadastrados são: {}", names.join(", "))),
        }
    }

    async fn list(&self, arguments: &Value) -> Result<String, String> {
        let project = self.project;
        let (configs, _) = self.configs(None).await?;
        let (all, shown) = blocking(&self.manager, move |m| Ok((m.services_from(project)?, m.service_prefs()?.remove(&project).and_then(|p| p.shown))))
            .await
            .map_err(|e: av_core::ManagerError| e.to_string())?;
        let shown = shown.filter(|_| arguments["all"].as_bool() != Some(true));
        let visible = |id: &Uuid| shown.as_ref().is_none_or(|ids| ids.contains(id));
        let total = all.len();
        let mut list: Vec<Value> =
            configs.iter().filter(|c| visible(&c.id)).map(|c| self.describe(c, &self.services.state(run_id(c.id, self.task())), None)).collect();
        let others = all.iter().filter(|(c, p)| p.id != project && visible(&c.id));
        list.extend(others.map(|(c, p)| self.describe(c, &self.services.state(c.id), Some(p))));
        if list.is_empty() {
            return Ok(match total {
                0 => "Nenhum serviço cadastrado. Cadastre um com `service_add` ou, sem essa ferramenta, proponha com `service_propose`.".into(),
                n => format!("O usuário escolheu não mostrar nenhum serviço neste projeto. Há {n} cadastrados: use `all` para ver todos."),
            });
        }
        let hidden = total - list.len();
        let list = Value::Array(list).to_string();
        Ok(if hidden == 0 { list } else { format!("{list}\nMais {hidden} fora da escolha do usuário para este projeto: use `all` para ver todos.") })
    }

    async fn logs(&self, arguments: &Value) -> Result<String, String> {
        let Found { config, key, .. } = self.find(arguments).await?;
        let lines = arguments["lines"].as_u64().map_or(DEFAULT_LINES, |n| (n as usize).clamp(1, MAX_LINES));
        let Some(text) = self.services.tail(key, lines) else {
            return Ok(format!("o serviço {} ainda não rodou desde que o agent-vision subiu", config.input.name));
        };
        let state = self.services.state(key);
        let head = format!("serviço {} ({}), últimas linhas:\n", config.input.name, status_text(&state));
        if text.is_empty() {
            return Ok(format!("{head}(sem saída ainda)"));
        }
        // As últimas linhas podem começar no meio de uma chave.
        let redacted = av_core::redaction::redact(crate::terminal::capture::without_cut_key(&text));
        Ok(format!("{head}{}", tail_bytes(&redacted, MAX_LOG_BYTES)))
    }

    async fn control(&self, tool: &str, arguments: &Value) -> Result<String, String> {
        let Found { config, dir, key, place, other } = self.find(arguments).await?;
        if config.input.vault_env.is_some() && tool != "service_stop" {
            return Err("só o usuário pode iniciar serviços com credenciais do cofre".into());
        }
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
            return Ok(format!("já estava de pé: {}", self.describe(&config, &state, other.as_ref())));
        }
        Ok(self.describe(&config, &state, other.as_ref()).to_string())
    }

    async fn watch(&self, arguments: &Value) -> Result<String, String> {
        let caller = self.caller.ok_or("só uma conversa do agent-vision acompanha serviços")?;
        let minutes = match &arguments["timeout_minutes"] {
            Value::Null => None,
            value => Some(value.as_f64().ok_or("`timeout_minutes` é um número")?),
        };
        let Found { config, key, other, .. } = self.find(arguments).await?;
        let down = |state: &ServiceState| {
            format!(
                "o serviço não está de pé, e nenhuma espera foi registrada: {}. Veja o motivo com `service_logs`",
                self.describe(&config, state, other.as_ref())
            )
        };
        let state = self.services.state(key);
        if !state.alive() {
            return Ok(down(&state));
        }
        let title = match &other {
            Some(project) => format!("{} ({})", config.input.name, project.name),
            None => config.input.name.clone(),
        };
        let watch = blocking(&self.manager, move |m| m.watch_service(caller, key, &title, minutes)).await.map_err(|e| e.to_string())?;
        let state = self.services.state(key);
        if !state.alive() {
            // Caiu enquanto a espera era gravada: a resposta já conta, e o aviso repetiria.
            let _ = blocking(&self.manager, move |m| m.cancel_watch(caller, watch.id)).await;
            return Ok(down(&state));
        }
        Ok(json!({
            "id": watch.id,
            "service": watch.title,
            "deadline": watch.deadline,
            "note": "Espera registrada. Pode encerrar o turno: o agent-vision abre outro em você se o serviço cair.",
        })
        .to_string())
    }

    async fn propose(&self, arguments: &Value) -> Result<String, String> {
        let text = |field: &str| arguments[field].as_str().map(str::to_owned);
        let name = text("name").map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).ok_or("o argumento `name` é obrigatório")?;
        if text("project").is_none_or(|p| p.trim().is_empty()) {
            self.refuse_ambiguous(&name).await?;
        }
        let other = self.other(arguments).await?;
        let (configs, _) = self.configs(other.as_ref()).await?;
        let existing = configs.into_iter().find(|c| c.input.name.eq_ignore_ascii_case(&name));
        let (mut service, kept) = draft(arguments, name, existing.as_ref())?;
        // Os valores são do usuário, e podem ser segredos: o app os lê do cadastro.
        service.env.retain(|key, _| !kept.contains(key));
        let notes: Option<String> = text("notes").map(|n| n.trim().chars().take(MAX_NOTES).collect()).filter(|n: &String| !n.is_empty());
        Ok(json!({
            "message": "Rascunho mostrado ao usuário na conversa; nada foi salvo nem executado. Ele revisa e salva.",
            "service": service,
            "existing": existing.is_some(),
            "env_kept": kept,
            "project": other.map(|p| json!({ "id": p.id, "name": p.name })),
            "notes": notes,
        })
        .to_string())
    }

    /// Um rascunho sem `project`, com o nome de um serviço que só existe em outro projeto, tanto pode ser a mudança dele quanto
    /// um novo aqui: quem chama diz qual, em vez de o usuário salvar no lugar errado.
    async fn refuse_ambiguous(&self, name: &str) -> Result<(), String> {
        let owners = self.owners(name).await?;
        if owners.is_empty() {
            return Ok(());
        }
        let project = self.project;
        let own = blocking(&self.manager, move |m| m.project(project)).await.map_err(|e| e.to_string())?.name;
        let names: Vec<&str> = owners.iter().map(|p| p.name.as_str()).collect();
        Err(format!(
            "o serviço {name} não existe neste projeto, e existe em: {}. Para mudar o que existe, diga em `project` o projeto dele; \
             para propor um novo aqui, mande `project` com {own}",
            names.join(", ")
        ))
    }

    /// Cadastra um serviço novo. A resposta tem o formato da de `propose`, e o app mostra o mesmo cartão.
    async fn add(&self, arguments: &Value) -> Result<String, String> {
        let name = arguments["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or("o argumento `name` é obrigatório")?;
        let other = self.other(arguments).await?;
        let (input, _) = draft(arguments, name.to_owned(), None)?;
        let (home, target) = (self.project, other.as_ref().map_or(self.project, |p| p.id));
        let caller = self.caller;
        let service = blocking(&self.manager, move |m| {
            // Na sessão do terminal não há turno: quem aprova é a CLI do usuário.
            if let Some(caller) = caller {
                m.check_adds_services(caller)?;
            }
            // Lido agora, e não na abertura da conversa: desligar vale na hora.
            if !m.service_prefs()?.get(&home).is_none_or(|p| p.create) {
                return Err(av_core::ManagerError::Invalid(
                    "o usuário desligou o cadastro pelas conversas neste projeto: proponha com `service_propose`".into(),
                ));
            }
            if m.services(Some(target))?.iter().any(|s| s.input.name.eq_ignore_ascii_case(&input.name)) {
                return Err(av_core::ManagerError::Invalid(format!(
                    "já existe o serviço {}: `service_add` só cadastra. Para mudar o que existe, proponha com `service_propose`",
                    input.name
                )));
            }
            let service = m.create_service(target, input)?;
            m.show_service(home, service.id)?;
            Ok(service)
        })
        .await
        .map_err(|e| e.to_string())?;
        tracing::info!(service = %service.id, project = %target, caller = ?self.caller, "serviço cadastrado por uma conversa");
        Ok(json!({
            "message": "Serviço cadastrado e à vista do usuário na conversa; nada foi executado. Suba com `service_start`.",
            "service": service.input,
            "existing": false,
            "created": true,
            "project": other.map(|p| json!({ "id": p.id, "name": p.name })),
            "notes": null,
        })
        .to_string())
    }

    fn describe(&self, config: &ServiceConfig, state: &ServiceState, other: Option<&Project>) -> Value {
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
        let mut out = json!({
            "name": config.input.name,
            "status": status_text(state),
            "port": state.port,
            "url": url,
            "exit_code": state.exit_code,
            "started_by": started_by,
            "where": if self.worktree && other.is_none() { "worktree desta tarefa" } else { "pasta do projeto" },
        });
        if let Some(project) = other {
            out["project"] = project.name.clone().into();
        }
        out
    }
}

/// O serviço dos argumentos de `service_propose` e `service_add`, pelas regras do cadastro. Sobre um `existing`, o que não
/// veio fica como está. Devolve também os nomes das variáveis de `existing` que quem chama não mandou.
fn draft(arguments: &Value, name: String, existing: Option<&ServiceConfig>) -> Result<(av_core::ServiceInput, Vec<String>), String> {
    let text = |field: &str| arguments[field].as_str().map(str::to_owned);
    let mut input = existing.map(|c| c.input.clone()).unwrap_or_default();
    input.vault_env = None;
    input.name = existing.map_or(name, |c| c.input.name.clone());
    if let Some(command) = text("command") {
        input.command = command;
    }
    if let Some(cwd) = text("cwd") {
        input.cwd = cwd;
    }
    let mut kept: Vec<String> = input.env.keys().cloned().collect();
    if let Some(list) = arguments["env"].as_array() {
        let sent = list
            .iter()
            .map(|item| {
                let pair = item.as_str().ok_or("cada item de `env` é um texto `NOME=valor`")?;
                let (key, value) = pair.split_once('=').ok_or_else(|| format!("variável sem `=`: {pair}"))?;
                Ok((key.trim().to_owned(), value.to_owned()))
            })
            .collect::<Result<std::collections::BTreeMap<_, _>, String>>()?;
        kept.retain(|key| !sent.contains_key(key));
        // As outras ficam: quem chama não vê os valores e não teria como mandá-las de volta.
        input.env.extend(sent);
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
    Ok((Manager::normalize_service_input(input).map_err(|e| e.to_string())?, kept))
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
        ServicesSource { manager: s.manager.clone(), services: s.services.clone(), project: s.project, caller, control_off, watch_off: None, add_off: None, worktree: false }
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
        assert_eq!(names, ["services", "service_logs", "service_watch", "service_propose"]);
        assert_eq!(catalog.skipped.len(), 4);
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
    async fn a_porta_do_core_opera_em_nome_do_usuario_e_o_log_sai_sem_segredo() {
        let s = setup();
        s.manager.set_service_runner(std::sync::Arc::new(UserServices(s.services.downgrade())));
        let runner = UserServices(s.services.downgrade());
        let api = s.manager.services(Some(s.project)).unwrap().remove(0);
        assert_eq!(runner.state(&s.manager, &api)["status"], "stopped");
        let started = runner.call(&s.manager, s.project, "service_start", json!({ "name": "API" })).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&started).unwrap()["started_by"], "usuário", "encerrar a conversa não o derruba");
        assert_eq!(runner.state(&s.manager, &api)["exit_code"], Value::Null);
        let mut log = String::new();
        for _ in 0..100 {
            log = runner.call(&s.manager, s.project, "service_logs", json!({ "name": "API", "lines": Value::Null })).await.unwrap();
            if log.contains("api_key") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(log.contains("pronto") && !log.contains("abc123segredo"), "{log}");
        assert!(runner.call(&s.manager, s.project, "service_stop", json!({ "name": "API" })).await.is_ok());
        // Sem quem os rode (o daemon parando), a recusa é um texto, e nada trava.
        let gone = UserServices(s.services.downgrade());
        drop(s.services);
        assert!(gone.call(&s.manager, s.project, "service_start", json!({ "name": "API" })).await.unwrap_err().contains("parando"));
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

    async fn other_project(s: &Setup, name: &str) -> (tempfile::TempDir, PathBuf, Uuid) {
        let dir = tempfile::tempdir().unwrap();
        let path = av_core::paths::canonicalize(dir.path()).unwrap();
        let id = s.manager.add_project(path.to_str().unwrap(), Some(name.into())).unwrap().id;
        (dir, path, id)
    }

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[tokio::test]
    async fn o_servico_de_outro_projeto_sobe_pelo_nome_e_na_pasta_dele() {
        let s = setup();
        let (_dir, path, there) = other_project(&s, "Outro").await;
        let input = |command: &str| ServiceInput { name: "Web".into(), command: command.into(), ..Default::default() };
        let id = s.manager.create_service(there, input("pwd; sleep 30")).unwrap().id;
        // Quem chama está numa worktree: o serviço do outro projeto roda na pasta dele do mesmo jeito.
        let tools = ServicesSource { worktree: true, ..source(&s, Some(Uuid::new_v4()), None) };
        let web = json!({ "name": "web" });
        let (started, is_error) = call(&tools, "service_start", web.clone()).await;
        assert!(!is_error, "{started}");
        let started = parsed(&started);
        assert_eq!((&started["project"], &started["where"]), (&json!("Outro"), &json!("pasta do projeto")));
        assert!(s.services.state(id).alive());
        for _ in 0..100 {
            if call(&tools, "service_logs", web.clone()).await.0.contains(path.to_str().unwrap()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(call(&tools, "service_logs", web.clone()).await.0.contains(path.to_str().unwrap()));

        // Com o nome em dois projetos, só `project` decide; no de quem chama, o dele vence.
        let (_third, _, third) = other_project(&s, "Terceiro").await;
        s.manager.create_service(third, input("x")).unwrap();
        let (which, is_error) = call(&tools, "service_stop", web.clone()).await;
        assert!(is_error && which.contains("Outro") && which.contains("Terceiro"), "{which}");
        assert!(s.services.state(id).alive());
        let own = source(&s, None, None);
        s.manager.create_service(s.project, input("x")).unwrap();
        assert_eq!(own.find(&web).await.unwrap().config.project_id, s.project);
        let (stopped, is_error) = call(&own, "service_stop", json!({ "name": "Web", "project": path.join("src") })).await;
        assert!(!is_error, "{stopped}");
        assert!(!s.services.state(id).alive());
        assert!(call(&own, "service_stop", json!({ "name": "Web", "project": "nenhum" })).await.1);
    }

    #[tokio::test]
    async fn o_rascunho_nao_mostra_valores_do_cadastro_nem_adivinha_o_projeto() {
        let s = setup();
        let (_dir, _, there) = other_project(&s, "Outro").await;
        let env = [("SENHA", "hunter2"), ("PORTA", "1")].map(|(k, v)| (k.to_owned(), v.to_owned()));
        let web = |env| ServiceInput { name: "Web".into(), command: "velho".into(), env, ..Default::default() };
        s.manager.create_service(there, web(env.clone().into())).unwrap();
        let reader = source(&s, Some(Uuid::new_v4()), Some("a tarefa só lê"));

        // Sem `project`, pode ser a mudança daquele ou um novo aqui: a ferramenta pergunta.
        let (which, is_error) = call(&reader, "service_propose", json!({ "name": "web", "command": "novo" })).await;
        let own = s.manager.project(s.project).unwrap().name;
        assert!(is_error && which.contains("Outro") && which.contains(&own), "{which}");
        let (new, is_error) = call(&reader, "service_propose", json!({ "name": "web", "command": "novo", "project": s.project })).await;
        assert!(!is_error, "{new}");
        assert_eq!((&parsed(&new)["existing"], &parsed(&new)["project"]), (&json!(false), &Value::Null));

        // Do que está no cadastro, só os nomes; do que o agent mandou, o que ele mandou.
        let (change, _) = call(&reader, "service_propose", json!({ "name": "web", "command": "novo", "project": "Outro" })).await;
        assert!(!change.contains("hunter2"), "{change}");
        let change = parsed(&change);
        assert_eq!((&change["existing"], &change["project"]["id"]), (&json!(true), &json!(there)));
        assert_eq!((&change["service"]["env"], &change["env_kept"]), (&json!({}), &json!(["PORTA", "SENHA"])));
        let args = json!({ "name": "web", "command": "novo", "project": "Outro", "env": ["PORTA=2", "NOVA=3"] });
        let (change, _) = call(&reader, "service_propose", args).await;
        assert!(!change.contains("hunter2"), "{change}");
        let change = parsed(&change);
        assert_eq!((&change["service"]["env"], &change["env_kept"]), (&json!({ "NOVA": "3", "PORTA": "2" }), &json!(["SENHA"])));

        // No projeto de quem chama vale o mesmo, sem precisar dizer `project`.
        s.manager.create_service(s.project, web(env.into())).unwrap();
        let (mine, is_error) = call(&reader, "service_propose", json!({ "name": "Web", "command": "novo" })).await;
        assert!(!is_error && !mine.contains("hunter2"), "{mine}");
        assert_eq!(parsed(&mine)["existing"], true);
    }

    #[tokio::test]
    async fn a_lista_segue_a_escolha_do_usuario_e_all_mostra_todos() {
        let s = setup();
        let (_dir, _, there) = other_project(&s, "Outro").await;
        let web = s.manager.create_service(there, ServiceInput { name: "Web".into(), command: "x".into(), ..Default::default() }).unwrap().id;
        let tools = source(&s, None, None);
        let (all, _) = call(&tools, "services", json!({})).await;
        let all = parsed(&all);
        assert_eq!((&all[0]["name"], &all[0]["project"], &all[1]["project"]), (&json!("API"), &Value::Null, &json!("Outro")));

        s.manager.set_service_prefs(s.project, av_core::ServicePrefs { shown: Some(vec![web]), create: true }).unwrap();
        let (some, _) = call(&tools, "services", json!({})).await;
        assert!(some.contains("Web") && !some.contains("API") && some.contains("Mais 1 fora"), "{some}");
        let (again, _) = call(&tools, "services", json!({ "all": true })).await;
        assert_eq!(parsed(&again).as_array().unwrap().len(), 2);
        // A escolha organiza, e não impede.
        assert!(!call(&tools, "service_logs", json!({ "name": "api" })).await.1);
    }

    #[tokio::test]
    async fn a_conversa_cadastra_mas_nao_muda_e_o_usuario_pode_desligar() {
        let s = setup();
        let (_dir, _, there) = other_project(&s, "Outro").await;
        s.manager.set_service_prefs(s.project, av_core::ServicePrefs { shown: Some(vec![]), create: true }).unwrap();
        let spec = json!({ "agent": "claude_code", "prompt": "x", "cwd": s.manager.project_path(s.project).unwrap() });
        let submit = |from_user| {
            let options = av_core::SubmitOptions { from_user, ..Default::default() };
            s.manager.submit_with(serde_json::from_value(spec.clone()).unwrap(), options).unwrap().0.id
        };
        // A ferramenta aparece, porque a lista da CLI fica aberta entre os turnos, mas o turno que o usuário não pediu só propõe.
        let unasked = source(&s, Some(submit(false)), None);
        let (refused, is_error) = call(&unasked, "service_add", json!({ "name": "Web", "command": "x" })).await;
        assert!(is_error && refused.contains("service_propose"), "{refused}");
        assert_eq!(s.manager.services(None).unwrap().len(), 1);
        let tools = source(&s, Some(submit(true)), None);
        let input = json!({ "name": "Web", "command": "pnpm dev", "project": "outro", "env_file": ".env.arq", "prepare": "pnpm install" });
        let (added, is_error) = call(&tools, "service_add", input.clone()).await;
        assert!(!is_error, "{added}");
        let added = parsed(&added);
        assert_eq!((&added["created"], &added["project"]["id"]), (&json!(true), &json!(there)));
        let saved = s.manager.services(Some(there)).unwrap().remove(0);
        assert_eq!((saved.input.command.as_str(), saved.input.env_file.as_deref()), ("pnpm dev", Some(".env.arq")));
        assert!(!s.services.state(saved.id).alive(), "cadastrar não executa");
        // Entra na escolha do projeto da conversa, para o usuário ver.
        assert_eq!(s.manager.service_prefs().unwrap()[&s.project].shown, Some(vec![saved.id]));

        // O que existe não muda por aqui, e as regras do cadastro valem.
        let (again, is_error) = call(&tools, "service_add", json!({ "name": "web", "command": "outro", "project": "Outro" })).await;
        assert!(is_error && again.contains("service_propose"), "{again}");
        assert!(call(&tools, "service_add", json!({ "name": "x", "command": "a", "cwd": "../fora" })).await.1);
        assert_eq!(s.manager.services(Some(there)).unwrap()[0].input.command, "pnpm dev");

        s.manager.set_service_prefs(s.project, av_core::ServicePrefs { shown: None, create: false }).unwrap();
        let (refused, is_error) = call(&tools, "service_add", json!({ "name": "Novo", "command": "x" })).await;
        assert!(is_error && refused.contains("desligou"), "{refused}");
        // Só leitura e quem não fala com o usuário nem recebem a ferramenta.
        let bot = ServicesSource { add_off: Some("bot"), ..source(&s, None, None) };
        assert!(bot.call("service_add", &input).await.is_err());
        assert!(source(&s, None, Some("só lê")).call("service_add", &input).await.is_err());
        assert_eq!(s.manager.services(None).unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_queda_avisa_quem_pediu_e_a_parada_nao() {
        let s = setup();
        let path = s.manager.project_path(s.project).unwrap();
        s.manager
            .create_service(s.project, ServiceInput {
                name: "Cai".into(),
                command: "while [ ! -f cair ]; do sleep 0.05; done; exit 3".into(),
                ..Default::default()
            })
            .unwrap();
        let task = s
            .manager
            .submit(TaskSpec {
                start_at: Some(chrono::Utc::now() + chrono::Duration::days(1)),
                ..serde_json::from_value(json!({ "agent": "claude_code", "prompt": "x", "cwd": path })).unwrap()
            })
            .unwrap();
        let tools = source(&s, Some(task.id), None);
        let name = json!({ "name": "cai" });
        let (down, is_error) = call(&tools, "service_watch", name.clone()).await;
        assert!(!is_error && down.contains("não está de pé"), "{down}");
        assert!(s.manager.watches(task.id).unwrap().is_empty());

        call(&tools, "service_start", name.clone()).await;
        let (waiting, is_error) = call(&tools, "service_watch", name.clone()).await;
        assert!(!is_error && waiting.contains("Espera registrada"), "{waiting}");
        // Reiniciar não é queda, e pedir de novo não duplica.
        call(&tools, "service_restart", name.clone()).await;
        call(&tools, "service_watch", name.clone()).await;
        let open = s.manager.watches(task.id).unwrap();
        assert_eq!((open.len(), open[0].service, open[0].outcome), (1, true, None));

        std::fs::write(path.join("cair"), "").unwrap();
        for _ in 0..100 {
            if s.manager.watches(task.id).unwrap()[0].outcome.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let fell = s.manager.watches(task.id).unwrap().remove(0);
        assert_eq!(fell.outcome, Some(av_core::WatchOutcome::Exited));
        assert_eq!(fell.reason.as_deref(), Some("código de saída 3"));

        // Fora da conversa que fala com o usuário, a ferramenta nem aparece.
        let off = ServicesSource { watch_off: Some("não fala com o usuário"), ..source(&s, Some(task.id), None) };
        assert!(off.call("service_watch", &name).await.is_err());
        let catalog = off.catalog().await.unwrap();
        assert!(catalog.skipped.iter().any(|(tool, _)| tool == "service_watch"));
        // O texto não cita a ferramenta que não vem.
        assert!(!catalog.instructions.unwrap().contains("service_watch"));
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
