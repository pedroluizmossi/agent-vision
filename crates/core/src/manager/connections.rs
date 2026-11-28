//! Conexões e skills (decisão 0013): o cadastro, as camadas no envio, a conversão dos servidores MCP
//! que os presets guardavam e a importação das CLIs. As regras de cada coisa estão em
//! [`crate::connections`] e [`crate::skills`].
//!
//! - **Renomear ou apagar** uma conexão ou skill atualiza a lista dos presets e projetos que a citam;
//!   tarefas existentes ficam como estão (decisão 0006), e um reenvio tira o que não existe mais.
//! - **Camadas** (`resolve_layers`, chamado pelo `prepare_spec`): sem lista no envio, a tarefa recebe as
//!   ligadas em toda tarefa, as do projeto mais específico da pasta e as do preset; com lista, ela vale
//!   como veio, desde que cada nome exista.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::Utc;

use crate::connections::{self, Connection, ConnectionInput, ConnectionToolUsage, ToolCallRecord};
use crate::model::{McpServerRef, Project, TaskSpec};
use crate::skills::{Skill, SkillCandidate, SkillFlags, SkillLibrary};

use super::{Manager, ManagerError, Result};

/// Chave da tabela `settings` com onde cada skill vale.
const SKILL_FLAGS_KEY: &str = "skills";
/// Dias que as chamadas de ferramenta ficam na tabela de uso.
pub const TOOL_CALLS_DAYS: i64 = 30;

impl Manager {
    // ------------------------------------------------------------------ conexões

    pub fn connections(&self) -> Result<Vec<Connection>> {
        Ok(self.inner.store.list_connections()?)
    }

    pub fn connection(&self, name: &str) -> Result<Connection> {
        self.connections()?
            .into_iter()
            .find(|c| c.name == name)
            .ok_or_else(|| ManagerError::ConnectionNotFound(name.to_owned()))
    }

    /// Cria (`previous` vazio) ou muda uma conexão. Mudar o nome atualiza presets e projetos que a citam.
    pub fn save_connection(&self, previous: Option<&str>, input: ConnectionInput) -> Result<Connection> {
        let input = connections::validate(input).map_err(ManagerError::Invalid)?;
        let all = self.connections()?;
        let existing = match previous {
            Some(name) => Some(all.iter().find(|c| c.name == name).cloned().ok_or_else(|| ManagerError::ConnectionNotFound(name.to_owned()))?),
            None => None,
        };
        if all.iter().any(|c| c.name == input.name && Some(c.name.as_str()) != previous) {
            return Err(ManagerError::Conflict(format!("já existe uma conexão chamada {}", input.name)));
        }
        if existing.is_none() && all.len() >= connections::MAX_CONNECTIONS {
            return Err(ManagerError::Invalid(format!("o daemon guarda até {} conexões", connections::MAX_CONNECTIONS)));
        }
        let now = Utc::now();
        let connection = Connection {
            name: input.name,
            description: input.description,
            transport: input.transport,
            credential: input.credential,
            tools: input.tools,
            read_tools: input.read_tools,
            everywhere: input.everywhere,
            terminal: input.terminal,
            enabled: input.enabled,
            note: input.note,
            created_at: existing.as_ref().map_or(now, |c| c.created_at),
            updated_at: now,
        };
        self.inner.store.save_connection(&connection, previous)?;
        if let Some(previous) = previous.filter(|p| *p != connection.name) {
            self.rename_references(previous, Some(&connection.name), Kind::Connection)?;
        }
        Ok(connection)
    }

    /// Apaga a conexão e tira o nome dela dos presets e projetos.
    pub fn delete_connection(&self, name: &str) -> Result<()> {
        if !self.inner.store.delete_connection(name)? {
            return Err(ManagerError::ConnectionNotFound(name.to_owned()));
        }
        self.rename_references(name, None, Kind::Connection)
    }

    /// Converte servidores MCP de preset (antes das conexões) em conexões e devolve os nomes. Um servidor
    /// igual a uma conexão existente usa a existente; nome já usado por outro servidor ganha sufixo.
    pub(super) fn adopt_legacy_servers(&self, servers: &[McpServerRef]) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for server in servers {
            let input = connections::from_legacy(server);
            let all = self.connections()?;
            if let Some(same) = all.iter().find(|c| connections::same_server(&c.input(), &input)) {
                names.push(same.name.clone());
                continue;
            }
            let mut name = input.name.clone();
            let mut n = 2;
            while all.iter().any(|c| c.name == name) {
                name = format!("{}-{n}", input.name.chars().take(28).collect::<String>());
                n += 1;
            }
            let saved = self.save_connection(None, ConnectionInput { name, ..input })?;
            names.push(saved.name);
        }
        Ok(names)
    }

    /// Na subida: presets que ainda guardam `mcp_servers` passam a citar conexões.
    pub(super) fn migrate_legacy_presets(&self) -> Result<usize> {
        let mut migrated = 0;
        for mut preset in self.inner.store.list_presets()? {
            if preset.mcp_servers.is_empty() {
                continue;
            }
            let names = self.adopt_legacy_servers(&preset.mcp_servers)?;
            for name in names {
                if !preset.connections.contains(&name) {
                    preset.connections.push(name);
                }
            }
            preset.mcp_servers.clear();
            self.inner.store.save_preset(&preset)?;
            migrated += 1;
        }
        Ok(migrated)
    }

    /// Troca (ou tira, com `to` vazio) um nome nas listas dos presets e projetos.
    fn rename_references(&self, from: &str, to: Option<&str>, kind: Kind) -> Result<()> {
        let swap = |list: &mut Vec<String>| -> bool {
            let Some(pos) = list.iter().position(|n| n == from) else { return false };
            match to {
                Some(to) if !list.iter().any(|n| n == to) => list[pos] = to.to_owned(),
                _ => {
                    list.remove(pos);
                }
            }
            true
        };
        for mut preset in self.inner.store.list_presets()? {
            let list = match kind {
                Kind::Connection => &mut preset.connections,
                Kind::Skill => &mut preset.skills,
            };
            if swap(list) {
                self.inner.store.save_preset(&preset)?;
            }
        }
        for mut project in self.inner.store.list_projects()? {
            let list = match kind {
                Kind::Connection => &mut project.connections,
                Kind::Skill => &mut project.skills,
            };
            if swap(list) {
                self.inner.store.update_project(&project)?;
            }
        }
        self.publish(crate::model::BusMessage::ProjectsChanged);
        Ok(())
    }

    /// Troca as conexões e skills que um projeto entrega às tarefas e ao terminal.
    pub fn set_project_tools(&self, id: uuid::Uuid, connections: Option<Vec<String>>, skills: Option<Vec<String>>) -> Result<Project> {
        let mut project = self
            .projects()?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(ManagerError::ProjectNotFound(id))?;
        if let Some(list) = connections {
            project.connections = connections::validate_names(&list, "conexões do projeto").map_err(ManagerError::Invalid)?;
        }
        if let Some(list) = skills {
            project.skills = crate::skills::validate_names(&list, "skills do projeto").map_err(ManagerError::Invalid)?;
        }
        self.inner.store.update_project(&project)?;
        self.publish(crate::model::BusMessage::ProjectsChanged);
        Ok(project)
    }

    /// Os candidatos a conexão nas configurações das CLIs, marcados com o que já existe.
    pub fn connection_candidates(&self) -> Result<Vec<crate::cli_config::ConnectionCandidate>> {
        let Some(home) = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from) else {
            return Ok(Vec::new());
        };
        let claude_homes = self.homes().map(|h| h.claude).unwrap_or_default();
        let projects = self.projects()?.into_iter().map(|p| p.path).collect();
        let sources = crate::cli_config::Sources::from_home(&home, &claude_homes, projects);
        let existing = self.connections()?;
        let mut found = crate::cli_config::discover(&sources);
        for candidate in &mut found {
            candidate.exists = existing.iter().any(|c| c.name == candidate.connection.name);
            candidate.duplicate_of = existing
                .iter()
                .find(|c| connections::same_server(&c.input(), &candidate.connection))
                .map(|c| c.name.clone());
        }
        Ok(found)
    }

    // -------------------------------------------------------- CLIs ligadas

    fn link_places(&self) -> Result<crate::cli_link::Places> {
        let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
        let (Some(home), Some(homes)) = (home, self.homes()) else {
            return Err(ManagerError::Invalid("o daemon não sabe onde ficam as configurações das CLIs".into()));
        };
        Ok(crate::cli_link::Places::new(&home, homes.claude.first().map(PathBuf::as_path), &homes.codex, &homes.omp))
    }

    /// Se cada CLI está ligada ao agent-vision (`av mcp`).
    pub fn cli_links(&self) -> Result<Vec<crate::cli_link::CliLink>> {
        let places = self.link_places()?;
        Ok(crate::cli_link::status(&places, &|kind| self.resolve_binary(kind)))
    }

    /// Liga (ou desliga) a CLI `agent` ao agent-vision. `av` é o binário do `av` que a CLI vai abrir.
    pub fn set_cli_link(&self, agent: crate::model::AgentKind, on: bool, av: &std::path::Path) -> Result<Vec<crate::cli_link::CliLink>> {
        let places = self.link_places()?;
        let program = self.resolve_binary(agent);
        let done = if on {
            crate::cli_link::link(agent, &places, program.as_deref(), av)
        } else {
            crate::cli_link::unlink(agent, &places, program.as_deref())
        };
        done.map_err(|e| ManagerError::Invalid(format!("{e:#}")))?;
        self.cli_links()
    }

    // ---------------------------------------------------------------- uso

    /// Guarda uma chamada de ferramenta (fora do runtime assíncrono: grava no banco).
    pub fn record_tool_call(&self, call: &ToolCallRecord) {
        if let Err(e) = self.inner.store.record_tool_call(call, TOOL_CALLS_DAYS) {
            tracing::warn!("não deu para guardar o uso da ferramenta: {e}");
        }
    }

    /// Uso das ferramentas nos últimos `days` dias.
    pub fn connection_tool_usage(&self, days: u32) -> Result<Vec<ConnectionToolUsage>> {
        let days = i64::from(days.clamp(1, TOOL_CALLS_DAYS as u32));
        Ok(self.inner.store.connection_tool_usage(Utc::now() - chrono::Duration::days(days))?)
    }

    // --------------------------------------------------------------- skills

    /// A biblioteca de skills: `AV_SKILLS_DIR`, a pasta `skills` ao lado do banco ou, sem banco em disco,
    /// uma pasta temporária.
    pub fn skill_library(&self) -> SkillLibrary {
        SkillLibrary::new(self.skills_dir())
    }

    fn skill_flags(&self) -> Result<BTreeMap<String, SkillFlags>> {
        self.load_setting(SKILL_FLAGS_KEY)
    }

    /// As skills da biblioteca, com onde cada uma vale.
    pub fn skills(&self) -> Result<Vec<Skill>> {
        let flags = self.skill_flags()?;
        let mut list = self.skill_library().list()?;
        for skill in &mut list {
            let f = flags.get(&skill.name).copied().unwrap_or_default();
            skill.everywhere = f.everywhere;
            skill.terminal = f.terminal;
        }
        Ok(list)
    }

    pub fn skill(&self, name: &str) -> Result<Skill> {
        self.skills()?.into_iter().find(|s| s.name == name).ok_or_else(|| ManagerError::SkillNotFound(name.to_owned()))
    }

    /// O `SKILL.md` de uma skill.
    pub fn skill_content(&self, name: &str) -> Result<String> {
        if !self.skill_library().exists(name) {
            return Err(ManagerError::SkillNotFound(name.to_owned()));
        }
        self.skill_library().read(name).map_err(|e| ManagerError::Invalid(e.to_string()))
    }

    /// Cria ou troca o conteúdo de uma skill e, se vier, onde ela vale.
    pub fn save_skill(&self, name: &str, content: Option<&str>, flags: Option<SkillFlags>) -> Result<Skill> {
        let name = name.trim();
        if !crate::skills::valid_name(name) {
            return Err(ManagerError::Invalid(format!(
                "nome de skill inválido: {name:?} (letras minúsculas, números, ., - ou _, começando por letra ou número)"
            )));
        }
        match content {
            Some(text) => self.skill_library().write(name, text).map_err(|e| ManagerError::Invalid(e.to_string()))?,
            None if !self.skill_library().exists(name) => return Err(ManagerError::SkillNotFound(name.to_owned())),
            None => {}
        }
        if let Some(flags) = flags {
            let mut all = self.skill_flags()?;
            all.insert(name.to_owned(), flags);
            self.save_setting(SKILL_FLAGS_KEY, &all)?;
        }
        self.skill(name)
    }

    pub fn delete_skill(&self, name: &str) -> Result<()> {
        if !self.skill_library().delete(name).map_err(|e| ManagerError::Invalid(e.to_string()))? {
            return Err(ManagerError::SkillNotFound(name.to_owned()));
        }
        let mut all = self.skill_flags()?;
        if all.remove(name).is_some() {
            self.save_setting(SKILL_FLAGS_KEY, &all)?;
        }
        self.rename_references(name, None, Kind::Skill)
    }

    /// As pastas de skills das CLIs (só leitura).
    fn skill_roots(&self) -> Vec<(&'static str, PathBuf)> {
        let Some(homes) = self.homes() else { return Vec::new() };
        let mut roots: Vec<(&'static str, PathBuf)> = homes.claude.iter().map(|dir| ("claude", dir.join("skills"))).collect();
        roots.push(("codex", homes.codex.join("skills")));
        roots.push(("omp", homes.omp.join("skills")));
        roots
    }

    /// Skills das CLIs que podem ser importadas.
    pub fn skill_candidates(&self) -> Vec<SkillCandidate> {
        self.skill_library().candidates(&self.skill_roots())
    }

    /// Copia a skill `name` da CLI `origin` para a biblioteca.
    pub fn import_skill(&self, origin: &str, name: &str) -> Result<Skill> {
        let candidate = self
            .skill_candidates()
            .into_iter()
            .find(|c| c.origin == origin && c.name == name)
            .ok_or_else(|| ManagerError::SkillNotFound(format!("{origin}:{name}")))?;
        self.skill_library()
            .import_dir(std::path::Path::new(&candidate.path), name)
            .map_err(|e| ManagerError::Invalid(e.to_string()))?;
        self.skill(name)
    }

    // ------------------------------------------------------------ camadas

    /// Resolve `spec.connections` e `spec.skills` (ver o `//!`). `preset` traz as listas do preset.
    pub(super) fn resolve_layers(
        &self,
        spec: &mut TaskSpec,
        project: Option<&Project>,
        preset: (&[String], &[String]),
    ) -> Result<()> {
        let all = self.connections()?;
        spec.connections = Some(match spec.connections.take() {
            Some(list) => {
                let list = connections::validate_names(&list, "conexões da tarefa").map_err(ManagerError::Invalid)?;
                if let Some(missing) = list.iter().find(|n| !all.iter().any(|c| &c.name == *n)) {
                    return Err(ManagerError::ConnectionNotFound(missing.clone()));
                }
                list
            }
            None => connections::resolve(
                all.iter().filter(|c| c.enabled && c.everywhere).map(|c| c.name.as_str()),
                project.map_or(&[][..], |p| &p.connections),
                preset.0,
            )
            .into_iter()
            .filter(|n| all.iter().any(|c| &c.name == n))
            .collect(),
        });
        let skills = self.skills()?;
        spec.skills = Some(match spec.skills.take() {
            Some(list) => {
                let list = crate::skills::validate_names(&list, "skills da tarefa").map_err(ManagerError::Invalid)?;
                if let Some(missing) = list.iter().find(|n| !skills.iter().any(|s| &s.name == *n)) {
                    return Err(ManagerError::SkillNotFound(missing.clone()));
                }
                list
            }
            None => connections::resolve(
                skills.iter().filter(|s| s.everywhere).map(|s| s.name.as_str()),
                project.map_or(&[][..], |p| &p.skills),
                preset.1,
            )
            .into_iter()
            .filter(|n| skills.iter().any(|s| &s.name == n))
            .collect(),
        });
        Ok(())
    }

    /// Tira de uma tarefa reenviada as conexões e skills que não existem mais.
    pub(super) fn forget_missing_tools(&self, spec: &mut TaskSpec) -> Result<()> {
        if let Some(list) = &mut spec.connections {
            let all = self.connections()?;
            list.retain(|n| all.iter().any(|c| &c.name == n));
        }
        if let Some(list) = &mut spec.skills {
            let library = self.skill_library();
            list.retain(|n| library.exists(n));
        }
        Ok(())
    }

    /// O projeto mais específico que contém `dir` (a pasta de uma sessão do terminal).
    pub fn project_for_dir(&self, dir: &str) -> Result<Option<Project>> {
        let dir = dir.trim_end_matches('/');
        Ok(self
            .projects()?
            .into_iter()
            .filter(|p| {
                let root = p.path.trim_end_matches('/');
                dir == root || dir.starts_with(&format!("{root}/"))
            })
            .max_by_key(|p| p.path.len()))
    }

    /// O que uma sessão do terminal na pasta `dir` recebe: conexões e skills marcadas para o terminal mais
    /// as do projeto da pasta.
    pub fn terminal_tools(&self, dir: Option<&str>) -> Result<(Vec<String>, Vec<String>, Option<Project>)> {
        let project = match dir {
            Some(dir) => self.project_for_dir(dir)?,
            None => None,
        };
        let all = self.connections()?;
        let connections = connections::resolve(
            all.iter().filter(|c| c.enabled && c.terminal).map(|c| c.name.as_str()),
            project.as_ref().map_or(&[][..], |p| &p.connections),
            &[],
        );
        let skills = self.skills()?;
        let skill_names = connections::resolve(
            skills.iter().filter(|s| s.terminal).map(|s| s.name.as_str()),
            project.as_ref().map_or(&[][..], |p| &p.skills),
            &[],
        )
        .into_iter()
        .filter(|n| skills.iter().any(|s| &s.name == n))
        .collect();
        Ok((connections, skill_names, project))
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Connection,
    Skill,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::{ConnectionTransport, Credential, CredentialSource, CredentialTarget};
    use crate::model::{AgentKind, Autonomy, PresetInput};

    fn manager() -> Manager {
        Manager::new(crate::Store::in_memory().unwrap()).unwrap()
    }

    fn http(name: &str, url: &str) -> ConnectionInput {
        ConnectionInput {
            name: name.into(),
            description: String::new(),
            transport: ConnectionTransport::Http { url: url.into() },
            credential: None,
            tools: Vec::new(),
            read_tools: None,
            everywhere: false,
            terminal: false,
            enabled: true,
            note: None,
        }
    }

    fn preset_input(name: &str) -> PresetInput {
        PresetInput {
            name: name.into(),
            description: String::new(),
            agent: AgentKind::ClaudeCode,
            model: None,
            effort: None,
            autonomy: Autonomy::ReadOnly,
            isolated: false,
            instructions: String::new(),
            delegates_to: Vec::new(),
            max_cost_usd: None,
            code_index: false,
            ai_memory: false,
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            connections: Vec::new(),
            skills: Vec::new(),
        }
    }

    #[test]
    fn cria_renomeia_e_apaga_atualizando_os_presets() {
        let m = manager();
        m.save_connection(None, http("docs", "https://docs.com/mcp")).unwrap();
        assert!(matches!(m.save_connection(None, http("docs", "https://x.com")), Err(ManagerError::Conflict(_))));
        let preset = m.create_preset(PresetInput { connections: vec!["docs".into()], ..preset_input("Leitor") }).unwrap();
        assert_eq!(preset.connections, ["docs"]);

        m.save_connection(Some("docs"), http("manual", "https://docs.com/mcp")).unwrap();
        assert_eq!(m.connections().unwrap().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["manual"]);
        assert_eq!(m.presets().unwrap()[0..].iter().find(|p| p.id == preset.id).unwrap().connections, ["manual"]);

        m.delete_connection("manual").unwrap();
        assert!(m.presets().unwrap().iter().find(|p| p.id == preset.id).unwrap().connections.is_empty());
        assert!(matches!(m.delete_connection("manual"), Err(ManagerError::ConnectionNotFound(_))));
    }

    #[test]
    fn servidores_antigos_do_preset_viram_conexoes() {
        let m = manager();
        m.save_connection(None, http("docs", "https://outro.com/mcp")).unwrap();
        let legacy = |name: &str, url: &str| McpServerRef { name: name.into(), url: url.into(), token_env: Some("TOK".into()) };
        let preset = m
            .create_preset(PresetInput {
                mcp_servers: vec![legacy("docs", "https://docs.com/mcp"), legacy("jira", "https://jira.com/mcp")],
                ..preset_input("Antigo")
            })
            .unwrap();
        assert!(preset.mcp_servers.is_empty());
        assert_eq!(preset.connections, ["docs-2", "jira"], "nome usado por outro servidor ganha sufixo");
        let jira = m.connection("jira").unwrap();
        assert_eq!(
            jira.credential,
            Some(Credential { source: CredentialSource::Env { var: "TOK".into() }, target: CredentialTarget::Bearer })
        );
        // O mesmo servidor de novo reaproveita a conexão.
        let again = m.create_preset(PresetInput { mcp_servers: vec![legacy("jira", "https://jira.com/mcp")], ..preset_input("Outro") }).unwrap();
        assert_eq!(again.connections, ["jira"]);
        assert_eq!(m.connections().unwrap().len(), 3);
    }

    #[test]
    fn camadas_no_envio() {
        let m = manager();
        m.save_connection(None, ConnectionInput { everywhere: true, ..http("sempre", "https://s.com/mcp") }).unwrap();
        m.save_connection(None, ConnectionInput { everywhere: true, enabled: false, ..http("desligada", "https://d.com/mcp") }).unwrap();
        m.save_connection(None, http("proj", "https://p.com/mcp")).unwrap();
        m.save_connection(None, http("do-preset", "https://r.com/mcp")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let project = m.add_project(&dir.path().display().to_string(), None).unwrap();
        m.set_project_tools(project.id, Some(vec!["proj".into(), "sumiu".into()]), None).unwrap();
        let preset = m.create_preset(PresetInput { connections: vec!["do-preset".into()], ..preset_input("P") }).unwrap();

        let spec = |connections: Option<Vec<String>>| TaskSpec {
            preset_id: Some(preset.id),
            connections,
            ..serde_json::from_value(serde_json::json!({ "agent": "claude_code", "prompt": "x", "cwd": dir.path() })).unwrap()
        };
        let preview = m.prepare_spec_for_tests(spec(None)).unwrap();
        assert_eq!(preview.connections.unwrap(), ["sempre", "proj", "do-preset"]);
        let explicit = m.prepare_spec_for_tests(spec(Some(vec!["proj".into()]))).unwrap();
        assert_eq!(explicit.connections.unwrap(), ["proj"]);
        assert!(matches!(m.prepare_spec_for_tests(spec(Some(vec!["nao-existe".into()]))), Err(ManagerError::ConnectionNotFound(_))));

        let (terminal, _, found) = m.terminal_tools(Some(&format!("{}/sub", dir.path().display()))).unwrap();
        assert_eq!(found.unwrap().id, project.id);
        assert_eq!(terminal, ["proj", "sumiu"], "o terminal recebe as do projeto; quem confere se existem é o daemon");
    }

    #[test]
    fn skills_com_flags_e_referencias() {
        let m = manager();
        let dir = tempfile::tempdir().unwrap();
        m.set_skills_dir(dir.path().join("skills"));
        let skill = m
            .save_skill("revisar", Some("---\ndescription: Revisa.\n---\nPasso"), Some(SkillFlags { everywhere: true, terminal: false }))
            .unwrap();
        assert!(skill.everywhere && skill.description == "Revisa.");
        assert!(matches!(m.save_skill("nao-existe", None, None), Err(ManagerError::SkillNotFound(_))));
        let preset = m.create_preset(PresetInput { skills: vec!["revisar".into()], ..preset_input("R") }).unwrap();
        m.delete_skill("revisar").unwrap();
        assert!(m.presets().unwrap().iter().find(|p| p.id == preset.id).unwrap().skills.is_empty());
        assert!(m.skills().unwrap().is_empty());
    }
}
