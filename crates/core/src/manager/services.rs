//! Configurações da janela Serviços: comandos que o usuário cadastra por projeto para o daemon rodar
//! (por exemplo `mvn spring-boot:run`).
//!
//! # Regras
//!
//! - Só a configuração ([`ServiceConfig`]) mora aqui e no banco (tabela `services`). Rodar, parar e o
//!   estado de execução são do daemon (`crates/daemon/src/service.rs`); depois de reiniciar o daemon,
//!   todo serviço volta parado.
//! - A configuração sempre vem do usuário pela API. Os arquivos do repositório só geram sugestões
//!   ([`Manager::service_suggestions`], pelos perfis de `crate::service_profiles`), que nada salvam:
//!   o usuário revisa e salva pelo diálogo.
//! - Validação: nome (1 a 60 caracteres, único no projeto sem diferenciar maiúsculas) e comando não
//!   vazios; o projeto existe; `cwd` e `env_file` são relativos à pasta do projeto, sem `..` nem caminho
//!   absoluto (o daemon ainda confere, já canonicalizado, que não escapam da pasta); nomes de variável
//!   no formato `[A-Za-z_][A-Za-z0-9_]*`; `health_url`, se houver, é `http(s)://` com host local
//!   (`service_profiles::local_health_url`; o daemon confere de novo antes de cada consulta).
//! - Preparação (`prepare`, o "Before launch" do IntelliJ): comando sem `\0` e pasta com as mesmas
//!   regras do `cwd`; comando vazio apaga a preparação. Linhas gravadas antes dela existir leem sem
//!   preparação (`#[serde(default)]`). Quem roda é o daemon.
//! - Tudo o que depende da linguagem (sugestões, porta no log, stack trace, URL de saúde sugerida)
//!   fica nos perfis de `crate::service_profiles`; este arquivo e o daemon são genéricos.
//! - O projeto de um serviço não muda depois de criado. Remover o projeto apaga os serviços dele
//!   (`Store::delete_project`).
//! - Toda mudança publica [`BusMessage::ServicesChanged`]; o daemon usa
//!   [`Manager::notify_services_changed`] para avisar das mudanças de estado de execução.
//! - Quem está no core e precisa subir um serviço ou ler a saída dele (o assistente) pede ao daemon por [`ServiceRunner`].

use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use serde_json::Value;

use crate::paths;

use chrono::Utc;
use uuid::Uuid;

use crate::model::{BusMessage, ServiceConfig, ServiceInput, ServicePrepare};
use crate::service_profiles::{self, ServiceSuggestion};

use super::{Manager, ManagerError, Result};

/// A resposta de uma ferramenta de serviço: o texto para o agent, ou o motivo de não ter dado.
pub type ServiceReply = Pin<Box<dyn Future<Output = std::result::Result<String, String>> + Send>>;

/// Quem roda os serviços: o daemon. O `manager` vem no pedido: **quem implementa não guarda um `Manager`**, que guarda a porta.
pub trait ServiceRunner: Send + Sync {
    /// `service_start`, `service_stop`, `service_restart` ou `service_logs` num serviço do `project`, como o usuário pediria.
    fn call(&self, manager: &Manager, project: Uuid, tool: &'static str, arguments: Value) -> ServiceReply;
    /// Como o serviço está agora: estado, porta e endereço.
    fn state(&self, manager: &Manager, service: &ServiceConfig) -> Value;
}

impl Manager {
    /// Liga quem roda os serviços.
    pub fn set_service_runner(&self, runner: Arc<dyn ServiceRunner>) {
        let _ = self.inner.service_runner.set(runner);
    }

    pub(super) async fn run_service_tool(&self, project: Uuid, tool: &'static str, arguments: Value) -> Result<String> {
        let runner = self.inner.service_runner.get().ok_or_else(|| ManagerError::Invalid("quem roda os serviços não está no ar".into()))?;
        runner.call(self, project, tool, arguments).await.map_err(ManagerError::Invalid)
    }

    /// Nulo sem quem os rode.
    pub(super) fn service_state(&self, service: &ServiceConfig) -> Value {
        self.inner.service_runner.get().map_or(Value::Null, |runner| runner.state(self, service))
    }

    /// Serviços de um projeto, por nome; com `None`, de todos os projetos.
    pub fn services(&self, project_id: Option<Uuid>) -> Result<Vec<ServiceConfig>> {
        if let Some(id) = project_id {
            self.project_path(id)?;
        }
        Ok(self.inner.store.list_services(project_id)?)
    }

    pub fn service(&self, id: Uuid) -> Result<ServiceConfig> {
        self.inner.store.get_service(id)?.ok_or(ManagerError::ServiceNotFound(id))
    }

    pub fn create_service(&self, project_id: Uuid, input: ServiceInput) -> Result<ServiceConfig> {
        self.project_path(project_id)?;
        let now = Utc::now();
        self.store_service(ServiceConfig {
            id: Uuid::new_v4(),
            project_id,
            input: normalize_service(input)?,
            created_at: now,
            updated_at: now,
        })
    }

    /// Substitui o que o usuário edita; o projeto e a data de criação ficam.
    pub fn update_service(&self, id: Uuid, input: ServiceInput) -> Result<ServiceConfig> {
        let existing = self.service(id)?;
        self.store_service(ServiceConfig {
            input: normalize_service(input)?,
            updated_at: Utc::now(),
            ..existing
        })
    }

    pub fn delete_service(&self, id: Uuid) -> Result<()> {
        if !self.inner.store.delete_service(id)? {
            return Err(ManagerError::ServiceNotFound(id));
        }
        self.service_deleted(id);
        self.publish(BusMessage::ServicesChanged);
        Ok(())
    }

    /// Os serviços do projeto de uma tarefa isolada e a pasta do projeto **dentro da worktree dela**, que é onde
    /// eles rodam para a tarefa (ADR 0037). Recusa a tarefa sem worktree aberta ou fora de um projeto.
    pub fn task_services(&self, task: Uuid) -> Result<TaskServices> {
        let task = self.get_task(task)?;
        let wt = task
            .worktree
            .as_ref()
            .filter(|wt| wt.state == crate::model::WorktreeState::Active)
            .ok_or_else(|| ManagerError::Invalid("a tarefa não tem uma worktree aberta: o serviço roda na pasta do projeto".into()))?;
        let project = self
            .project_for(&task.spec.cwd)?
            .ok_or_else(|| ManagerError::Invalid("a tarefa não é de um projeto cadastrado".into()))?;
        let root = project_in_worktree(Path::new(&wt.repo), Path::new(&wt.path), Path::new(&project.path))
            .ok_or_else(|| ManagerError::Invalid("a pasta do projeto fica fora do repositório da worktree".into()))?;
        Ok(TaskServices { project: project.id, root, services: self.inner.store.list_services(Some(project.id))? })
    }

    /// Serviços que os perfis de linguagem reconhecem na pasta do projeto, menos os já cadastrados
    /// (mesmo comando e pasta). Só sugere: nada é salvo nem executado.
    pub fn service_suggestions(&self, project_id: Uuid) -> Result<Vec<ServiceSuggestion>> {
        let root = self.project_path(project_id)?;
        let existing: Vec<(String, String)> = self
            .inner
            .store
            .list_services(Some(project_id))?
            .into_iter()
            .map(|s| (s.input.command, s.input.cwd))
            .collect();
        let inner: Vec<PathBuf> = self.projects()?.into_iter().map(|p| PathBuf::from(p.path))
            .filter(|p| paths::path_within(p, &root) && !paths::path_within(&root, p)).collect();
        Ok(service_profiles::suggestions(&root)
            .into_iter()
            .filter(|s| !inner.iter().any(|p| paths::path_within(&root.join(&s.input.cwd), p)))
            .filter(|s| !existing.contains(&(s.input.command.clone(), s.input.cwd.clone())))
            .collect())
    }

    /// Arquivo do projeto para um símbolo de stack trace, pelo perfil (caminho relativo ao projeto).
    /// `None` quando não acha, como numa classe de biblioteca.
    pub fn resolve_source(&self, project_id: Uuid, cwd: &str, profile: &str, symbol: &str, file: &str) -> Result<Option<String>> {
        let root = self.project_path(project_id)?;
        Ok(service_profiles::resolve_source(&root, cwd, profile, symbol, file))
    }

    /// Avisa os clientes que o estado de execução de algum serviço mudou (o daemon chama).
    pub fn notify_services_changed(&self) {
        self.publish(BusMessage::ServicesChanged);
    }

    /// Avisa que um comando executado pela conversa mudou. O daemon é o dono dos terminais.
    pub fn notify_task_commands(&self, task_id: Uuid) {
        self.publish(BusMessage::TaskCommands { task_id });
    }

    /// Avisa que as sugestões precisam reler os arquivos de um projeto após uma preparação.
    pub fn notify_service_suggestions_changed(&self, project_id: Uuid) {
        self.publish(BusMessage::ServiceSuggestionsChanged { project_id });
    }

    /// Avisa pelo barramento que o estado dos plugins mudou (o hospedeiro de plugins, no daemon, chama
    /// quando um plugin sobe, cai ou para).
    pub fn notify_plugins_changed(&self) {
        self.publish(BusMessage::PluginsChanged);
    }

    /// Avisa que os pacotes instalados mudaram (o daemon chama, `packages`).
    pub fn notify_packages_changed(&self) {
        self.publish(BusMessage::PackagesChanged);
    }

    /// Avisa que a vigia dos work items leu as fontes ou que um item foi visto (o daemon chama,
    /// `work_watch.rs`). `changes` é só o que mudou agora.
    pub fn notify_work_watch(&self, changes: Vec<crate::work_watch::WorkItemChange>) {
        self.publish(BusMessage::WorkWatchChanged { changes });
    }

    fn store_service(&self, service: ServiceConfig) -> Result<ServiceConfig> {
        if !self.inner.store.save_service(&service)? {
            return Err(ManagerError::Conflict(format!(
                "o projeto já tem um serviço chamado {}",
                service.input.name
            )));
        }
        self.publish(BusMessage::ServicesChanged);
        Ok(service)
    }
}

/// O que uma tarefa isolada precisa para rodar os serviços do projeto na worktree dela.
#[derive(Debug, Clone)]
pub struct TaskServices {
    pub project: Uuid,
    /// A pasta do projeto dentro da worktree.
    pub root: std::path::PathBuf,
    pub services: Vec<ServiceConfig>,
}

/// A pasta `project` (dentro do repositório `repo`) na worktree `worktree`. `None` se o projeto não fica no
/// repositório (um projeto que contém o repositório, por exemplo).
fn project_in_worktree(repo: &Path, worktree: &Path, project: &Path) -> Option<std::path::PathBuf> {
    let rel = project.strip_prefix(repo).ok()?;
    Some(if rel.as_os_str().is_empty() { worktree.to_path_buf() } else { worktree.join(rel) })
}

impl Manager {
    /// As regras de [`Manager::create_service`] num serviço que ainda não vai ser salvo (o rascunho da IA,
    /// `crate::service_assist`): o mesmo serviço normalizado, ou o motivo da recusa.
    pub fn normalize_service_input(input: ServiceInput) -> Result<ServiceInput> {
        normalize_service(input)
    }
}

fn normalize_service(input: ServiceInput) -> Result<ServiceInput> {
    let invalid = |msg: &str| Err(ManagerError::Invalid(msg.into()));
    let name = input.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 60 {
        return invalid("o nome do serviço precisa ter de 1 a 60 caracteres");
    }
    let command = input.command.trim().to_owned();
    if command.is_empty() {
        return invalid("o serviço precisa de um comando");
    }
    if command.contains('\0') {
        return invalid("o comando tem um caractere inválido");
    }
    let cwd = relative_path(&input.cwd, "a pasta do serviço")?;
    let env_file = match input.env_file.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        Some(file) => Some(relative_path(file, "o arquivo de ambiente")?).filter(|f| !f.is_empty()),
        None => None,
    };
    if input.env_file.as_deref().is_some_and(|f| !f.trim().is_empty()) && env_file.is_none() {
        return invalid("o arquivo de ambiente precisa ser um arquivo dentro do projeto");
    }
    for (key, value) in &input.env {
        if !valid_env_name(key) {
            return Err(ManagerError::Invalid(format!("nome de variável inválido: {key}")));
        }
        if value.contains('\0') {
            return Err(ManagerError::Invalid(format!("valor inválido na variável {key}")));
        }
    }
    let health_url = match input.health_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        // Com marcas (`service_vars`), confere o endereço como ele fica na pasta do projeto (ou com uma porta
        // qualquer, se a marca só vale na tarefa) e guarda o texto com as marcas.
        Some(url) if crate::service_vars::has_vars(url) => {
            let sample = crate::service_vars::expand(url, &mut |var| {
                Ok(match var {
                    crate::service_vars::Var::Port { default, .. } => default.unwrap_or(1).to_string(),
                    crate::service_vars::Var::Data => "dados".into(),
                })
            })
            .map_err(ManagerError::Invalid)?;
            service_profiles::local_health_url(&sample).map_err(ManagerError::Invalid)?;
            Some(url.to_owned())
        }
        Some(url) => Some(service_profiles::local_health_url(url).map_err(ManagerError::Invalid)?),
        None => None,
    };
    // Preparação sem comando é o mesmo que nenhuma (o diálogo manda a seção vazia).
    let prepare = match input.prepare {
        Some(prepare) if !prepare.command.trim().is_empty() => {
            let command = prepare.command.trim().to_owned();
            if command.contains('\0') {
                return invalid("o comando de preparação tem um caractere inválido");
            }
            let cwd = relative_path(&prepare.cwd, "a pasta da preparação")?;
            Some(ServicePrepare { command, cwd, every_start: prepare.every_start })
        }
        _ => None,
    };
    let vault_env = input.vault_env.filter(|vars| !vars.is_empty());
    if let Some(vars) = &vault_env {
        let mut keys = std::collections::HashSet::new();
        if vars.len() > 16 { return invalid("no máximo 16 credenciais por serviço"); }
        for (key, secret) in vars {
            let upper = key.to_ascii_uppercase();
            if !valid_env_name(key) || upper.starts_with("AV_") || !crate::connections::valid_vault_name(secret)
                || input.env.keys().any(|k| k.eq_ignore_ascii_case(key)) || !keys.insert(upper) {
                return invalid("variável do cofre inválida, reservada ou repetida");
            }
        }
    }
    Ok(ServiceInput { vault_env, name, command, cwd, env: input.env, env_file, health_url, prepare })
}

/// Caminho relativo à pasta do projeto, normalizado (sem `./` nem barras sobrando). Vazio é a raiz.
fn relative_path(value: &str, what: &str) -> Result<String> {
    let path = Path::new(value.trim());
    if path.is_absolute() {
        return Err(ManagerError::Invalid(format!("{what} precisa ser relativa ao projeto")));
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => return Err(ManagerError::Invalid(format!("{what} não pode sair da pasta do projeto"))),
        }
    }
    Ok(parts.join("/"))
}

fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caminho_relativo_normaliza_e_recusa_o_que_sai_do_projeto() {
        assert_eq!(relative_path("", "x").unwrap(), "");
        assert_eq!(relative_path(" ./api//sub/ ", "x").unwrap(), "api/sub");
        assert!(relative_path("/etc", "x").is_err());
        assert!(relative_path("api/../..", "x").is_err());
        assert!(relative_path("..", "x").is_err());
    }

    #[test]
    fn servico_gravado_antes_da_preparacao_continua_lendo() {
        // Linha antiga do SQLite, sem `prepare`.
        let old = r#"{"id":"6f9619ff-8b86-d011-b42d-00c04fc964ff","project_id":"6f9619ff-8b86-d011-b42d-00c04fc964fe",
            "name":"API","command":"mvn spring-boot:run","cwd":"api","env":{},
            "created_at":"2026-11-27T10:00:00Z","updated_at":"2026-11-27T10:00:00Z"}"#;
        let config: ServiceConfig = serde_json::from_str(old).unwrap();
        assert_eq!((config.input.name.as_str(), &config.input.prepare), ("API", &None));
        // Sem `every_start`, roda a cada início.
        let input: ServiceInput =
            serde_json::from_str(r#"{"name":"x","command":"y","prepare":{"command":"mvn -q generate-sources"}}"#).unwrap();
        assert_eq!(input.prepare, Some(ServicePrepare { command: "mvn -q generate-sources".into(), cwd: String::new(), every_start: true }));
        // E quem não tem preparação continua sem o campo no JSON.
        assert!(!serde_json::to_string(&ServiceInput::default()).unwrap().contains("prepare"));
    }

    #[test]
    fn preparacao_normalizada_e_validada() {
        let base = ServiceInput { name: "API".into(), command: "run".into(), ..ServiceInput::default() };
        let with = |command: &str, cwd: &str| ServiceInput {
            prepare: Some(ServicePrepare { command: command.into(), cwd: cwd.into(), every_start: false }),
            ..base.clone()
        };
        let ok = normalize_service(with(" mvn -q generate-sources ", "./gerador/")).unwrap();
        assert_eq!(
            ok.prepare,
            Some(ServicePrepare { command: "mvn -q generate-sources".into(), cwd: "gerador".into(), every_start: false })
        );
        assert_eq!(normalize_service(with("  ", "../fora")).unwrap().prepare, None, "comando vazio apaga a preparação");
        assert!(normalize_service(with("x", "../fora")).is_err());
        assert!(normalize_service(with("x", "/tmp")).is_err());
        assert!(normalize_service(with("a\0b", "")).is_err());
    }

    #[test]
    fn saude_com_marca_de_porta_e_conferida_e_guardada_como_escrita() {
        let with = |url: &str| ServiceInput { name: "API".into(), command: "run".into(), health_url: Some(url.into()), ..ServiceInput::default() };
        let ok = normalize_service(with(" http://localhost:{port:7400}/api/health ")).unwrap();
        assert_eq!(ok.health_url.as_deref(), Some("http://localhost:{port:7400}/api/health"));
        assert!(normalize_service(with("http://127.0.0.1:{port}/")).is_ok());
        assert!(normalize_service(with("http://exemplo.com:{port:80}/")).is_err());
        assert!(normalize_service(with("ftp://localhost:{port:80}/")).is_err());
    }

    #[test]
    fn pasta_do_projeto_dentro_da_worktree() {
        let (repo, wt) = (Path::new("/r/repo"), Path::new("/w/av-1"));
        assert_eq!(project_in_worktree(repo, wt, Path::new("/r/repo")), Some("/w/av-1".into()));
        assert_eq!(project_in_worktree(repo, wt, Path::new("/r/repo/app/web")), Some("/w/av-1/app/web".into()));
        assert_eq!(project_in_worktree(repo, wt, Path::new("/r")), None);
        assert_eq!(project_in_worktree(repo, wt, Path::new("/r/repo2")), None);
    }

    #[test]
    fn nomes_de_variavel() {
        assert!(valid_env_name("JAVA_HOME") && valid_env_name("_x1"));
        assert!(!valid_env_name("") && !valid_env_name("1A") && !valid_env_name("A-B") && !valid_env_name("A=B"));
    }
}
