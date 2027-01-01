//! Conexões e skills (decisão 0013): o cadastro, as camadas no envio, a conversão dos servidores MCP
//! que os presets guardavam e a importação das CLIs. As regras de cada coisa estão em
//! [`crate::connections`] e [`crate::skills`].
//!
//! - **Renomear ou apagar** uma conexão ou skill atualiza a lista dos presets e projetos que a citam;
//!   tarefas existentes ficam como estão (decisão 0006), e um reenvio tira o que não existe mais.
//! - **Camadas** (`resolve_layers`, chamado pelo `prepare_spec`): sem lista no envio, a tarefa recebe as
//!   ligadas em toda tarefa, as do projeto mais específico da pasta e as do preset; com lista, ela vale
//!   como veio, desde que cada nome exista.
//! - **Skill importada guarda a origem** (`settings`, chave `skill_sources`): a pasta da CLI e o hash da
//!   cópia. Com isso a tela diz de onde veio cada uma, se foi editada e se a CLI tem versão nova, e a
//!   importação marca a candidata que já está na biblioteca vinda de outro provider. Renomear leva a origem
//!   junto; apagar ou criar por cima (bundle, editor) não importa: a origem só some com a skill.
//! - **As pastas de skills** são só lidas (decisão 0008): as das CLIs, `~/.agents/skills` (Codex e Oh My
//!   Pi), as dos plugins instalados no Claude Code e as dos projetos cadastrados.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::Utc;

use crate::connections::{self, Connection, ConnectionInput, ConnectionToolUsage, ToolCallRecord};
use crate::model::{McpServerRef, Project, TaskSpec};
use crate::skills::{Skill, SkillCandidate, SkillFlags, SkillLibrary, SkillPlace, SkillRoot, SkillSource, Upstream};

use super::{Manager, ManagerError, Result};

/// Chave da tabela `settings` com onde cada skill vale.
const SKILL_FLAGS_KEY: &str = "skills";
/// Chave da tabela `settings` com de onde veio cada skill importada.
const SKILL_SOURCES_KEY: &str = "skill_sources";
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
        self.save_connection_from(previous, input, None)
    }

    /// Como [`Self::save_connection`]; `package` é o item da loja de onde a conexão vem agora.
    pub(super) fn save_connection_from(&self, previous: Option<&str>, input: ConnectionInput, package: Option<String>) -> Result<Connection> {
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
        // O bloqueio é do servidor que a loja entregou: quem escreve outro no lugar dele, ou recebe a versão corrigida, segue livre.
        let blocked = existing.as_ref().filter(|c| package.is_none() && c.transport == input.transport).and_then(|c| c.blocked.clone());
        if let Some(reason) = blocked.as_ref().filter(|_| input.enabled) {
            return Err(ManagerError::Conflict(format!("a loja tirou este servidor do ar: {reason}")));
        }
        let now = Utc::now();
        let connection = Connection {
            package: package.or_else(|| existing.as_ref().and_then(|c| c.package.clone())),
            blocked,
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
    /// `from_file` (bundle importado): a conexão nova fica desligada, como toda conexão que vem de arquivo.
    pub(crate) fn adopt_legacy_servers(&self, servers: &[McpServerRef], from_file: bool) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for server in servers {
            let mut input = connections::from_legacy(server);
            if from_file {
                input.enabled = false;
                input.note = Some(connections::IMPORTED_NOTE.into());
            }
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

    /// Na subida: presets que ainda guardam `mcp_servers` passam a citar conexões. Um preset que não
    /// converte fica como está (com aviso no log) e não impede os outros.
    pub(super) fn migrate_legacy_presets(&self) -> Result<usize> {
        let mut migrated = 0;
        for mut preset in self.inner.store.list_presets()? {
            if preset.mcp_servers.is_empty() {
                continue;
            }
            let names = match self.adopt_legacy_servers(&preset.mcp_servers, false) {
                Ok(names) => names,
                Err(e) => {
                    tracing::warn!("preset {}: não deu para converter os servidores MCP em conexões: {e}", preset.name);
                    continue;
                }
            };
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
        for mut w in self.workspaces()? {
            let list = match kind {
                Kind::Connection => &mut w.connections,
                Kind::Skill => &mut w.skills,
            };
            if swap(list) && !self.inner.store.save_workspace(&w, false)? {
                return Err(ManagerError::Invalid("espaço alterado durante a atualização".into()));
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
        let Some(home) = crate::paths::home() else {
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

    /// Os caminhos das CLIs, um por conta do Claude Code: a principal primeiro.
    pub(super) fn all_link_places(&self) -> Result<Vec<crate::cli_link::Places>> {
        let home = crate::paths::home();
        let (Some(home), Some(homes)) = (home, self.homes()) else {
            return Err(ManagerError::Invalid("o daemon não sabe onde ficam as configurações das CLIs".into()));
        };
        let mut claude: Vec<Option<&std::path::Path>> = homes.claude.iter().map(|d| Some(d.as_path())).collect();
        if claude.is_empty() {
            claude.push(None);
        }
        let mut all: Vec<_> = claude.into_iter().map(|dir| crate::cli_link::Places::new(&home, dir, &homes.codex, &homes.omp)).collect();
        // O nome da conta é a pasta (`~/.claude-work` → `claude-work`) e identifica a conta nos pedidos: duas pastas
        // com o mesmo nome em lugares diferentes ficam com o caminho inteiro na segunda.
        let mut seen = std::collections::HashSet::new();
        for places in &mut all {
            if !seen.insert(places.claude_account.clone())
                && let Some(dir) = places.claude_skills.parent()
            {
                places.claude_account = dir.display().to_string();
            }
        }
        Ok(all)
    }

    /// Os caminhos para mexer na CLI `agent`. `account` escolhe a conta do Claude Code (sem ela, a
    /// principal); nas outras CLIs, não vale.
    pub(super) fn link_places(&self, agent: crate::model::AgentKind, account: Option<&str>) -> Result<crate::cli_link::Places> {
        let mut all = self.all_link_places()?;
        match account {
            None => Ok(all.swap_remove(0)),
            Some(_) if agent != crate::model::AgentKind::ClaudeCode => {
                Err(ManagerError::Invalid(format!("{} não tem contas", agent.label())))
            }
            Some(name) => all
                .into_iter()
                .find(|p| p.claude_account == name)
                .ok_or_else(|| ManagerError::Invalid(format!("conta do Claude Code desconhecida: {name}"))),
        }
    }

    /// Se cada CLI está ligada ao agent-vision (`av mcp`): o Claude Code uma vez por conta.
    pub fn cli_links(&self) -> Result<Vec<crate::cli_link::CliLink>> {
        let all = self.all_link_places()?;
        let programs = |kind| self.resolve_binary(kind);
        let mut links = crate::cli_link::status(&all[0], &programs);
        // Com uma conta só, ela é a principal e não precisa de nome; com mais, cada uma leva o seu.
        if all.len() == 1 {
            links.iter_mut().for_each(|link| link.account = None);
        }
        let extra: Vec<_> = all[1..].iter().map(|places| crate::cli_link::claude_status(places, &programs)).collect();
        let after = links.iter().position(|l| l.agent != crate::model::AgentKind::ClaudeCode).unwrap_or(links.len());
        links.splice(after..after, extra);
        Ok(links)
    }

    /// Liga (ou desliga) a CLI `agent` ao agent-vision, na conta `account` do Claude Code. `av` é o
    /// binário do `av` que a CLI vai abrir.
    pub fn set_cli_link(
        &self,
        agent: crate::model::AgentKind,
        account: Option<&str>,
        on: bool,
        av: &std::path::Path,
    ) -> Result<Vec<crate::cli_link::CliLink>> {
        let places = self.link_places(agent, account)?;
        let program = self.resolve_binary(agent);
        let done = if on {
            crate::cli_link::link(agent, &places, program.as_deref(), av)
        } else {
            crate::cli_link::unlink(agent, &places, program.as_deref())
        };
        done.map_err(|e| ManagerError::Invalid(format!("{e:#}")))?;
        // A skill acompanha a ligação. Uma editada pelo usuário fica, e o estado devolvido mostra isso.
        if let Err(e) = Self::apply_cli_skill(&places, agent, on) {
            tracing::warn!("skill do agent-vision em {}: {e:#}", agent.label());
        }
        self.cli_links()
    }

    fn apply_cli_skill(places: &crate::cli_link::Places, agent: crate::model::AgentKind, on: bool) -> anyhow::Result<()> {
        let dir = places.skills(agent);
        if on { crate::cli_skill::install(dir) } else { crate::cli_skill::uninstall(dir) }
    }

    /// Instala (ou atualiza) ou tira só a skill, sem mexer no MCP da CLI.
    pub fn set_cli_skill(&self, agent: crate::model::AgentKind, account: Option<&str>, on: bool) -> Result<Vec<crate::cli_link::CliLink>> {
        Self::apply_cli_skill(&self.link_places(agent, account)?, agent, on).map_err(|e| ManagerError::Invalid(format!("{e:#}")))?;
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

    pub(super) fn skill_sources(&self) -> Result<BTreeMap<String, SkillSource>> {
        self.load_setting(SKILL_SOURCES_KEY)
    }

    /// As skills que podem chegar a um agent, com onde cada uma vale e de onde veio. Barato: é o que as tarefas e o
    /// terminal usam; o resto da tela de configurações está em [`Manager::skills_detailed`], com as que a loja tirou do ar.
    pub fn skills(&self) -> Result<Vec<Skill>> {
        let mut list = self.all_skills()?;
        list.retain(|skill| skill.source.as_ref().is_none_or(|source| source.blocked.is_none()));
        Ok(list)
    }

    fn all_skills(&self) -> Result<Vec<Skill>> {
        let flags = self.skill_flags()?;
        let sources = self.skill_sources()?;
        let mut list = self.skill_library().list()?;
        for skill in &mut list {
            let f = flags.get(&skill.name).copied().unwrap_or_default();
            skill.everywhere = f.everywhere;
            skill.terminal = f.terminal;
            skill.source = sources.get(&skill.name).cloned();
        }
        Ok(list)
    }

    /// As skills com o que a tela de configurações mostra: se a cópia foi editada depois de importada, como
    /// está a pasta da CLI de onde veio e quais presets, projetos e espaços a citam. Lê as pastas e calcula hashes.
    pub fn skills_detailed(&self) -> Result<Vec<Skill>> {
        let mut list = self.all_skills()?;
        let presets = self.inner.store.list_presets()?;
        let projects = self.inner.store.list_projects()?;
        let workspaces = self.workspaces()?;
        let library = self.skill_library();
        for skill in &mut list {
            skill.presets = presets.iter().filter(|p| p.skills.contains(&skill.name)).map(|p| p.name.clone()).collect();
            skill.projects = projects.iter().filter(|p| p.skills.contains(&skill.name)).map(|p| p.name.clone()).collect();
            skill.workspaces = workspaces.iter().filter(|w| w.skills.contains(&skill.name)).map(|w| w.name.clone()).collect();
            let Some(source) = &skill.source else { continue };
            skill.edited = library.hash(&skill.name).is_ok_and(|h| h != source.hash);
            // Quem diz se há versão nova é a loja.
            if source.origin == crate::skills::STORE_ORIGIN {
                continue;
            }
            let upstream = std::path::Path::new(&source.path);
            skill.upstream = Some(match upstream.join("SKILL.md").is_file().then(|| crate::skills::tree_hash(upstream).ok()).flatten() {
                None => Upstream::Missing,
                Some(hash) if hash == source.hash => Upstream::Same,
                Some(_) => Upstream::Changed,
            });
        }
        Ok(list)
    }

    pub fn skill(&self, name: &str) -> Result<Skill> {
        self.skills_detailed()?
            .into_iter()
            .find(|s| s.name == name)
            .ok_or_else(|| ManagerError::SkillNotFound(name.to_owned()))
    }

    /// O `SKILL.md` de uma skill.
    pub fn skill_content(&self, name: &str) -> Result<String> {
        if !self.skill_library().exists(name) {
            return Err(ManagerError::SkillNotFound(name.to_owned()));
        }
        self.skill_library().read(name).map_err(|e| ManagerError::Invalid(e.to_string()))
    }

    /// Um arquivo da skill (texto, confinado à pasta dela).
    pub fn skill_file(&self, name: &str, path: &str) -> Result<String> {
        if !self.skill_library().exists(name) {
            return Err(ManagerError::SkillNotFound(name.to_owned()));
        }
        self.skill_library().read_file(name, path).map_err(|e| ManagerError::Invalid(e.to_string()))
    }

    /// Grava um arquivo da skill (texto, confinado à pasta dela; o `SKILL.md` vai por [`Manager::save_skill`]).
    pub fn save_skill_file(&self, name: &str, path: &str, content: &str) -> Result<()> {
        if !self.skill_library().exists(name) {
            return Err(ManagerError::SkillNotFound(name.to_owned()));
        }
        self.skill_library().write_file(name, path, content).map_err(|e| ManagerError::Invalid(e.to_string()))
    }

    /// Cria ou troca o conteúdo de uma skill e, se vier, onde ela vale.
    pub fn save_skill(&self, name: &str, content: Option<&str>, flags: Option<SkillFlags>) -> Result<Skill> {
        let name = name.trim();
        check_skill_name(name)?;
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

    /// Troca o nome de uma skill: a pasta, onde ela vale, a origem e os presets e projetos que a citam.
    pub fn rename_skill(&self, from: &str, to: &str) -> Result<Skill> {
        let to = to.trim();
        check_skill_name(to)?;
        if from == to {
            return self.skill(from);
        }
        let library = self.skill_library();
        if !library.exists(from) {
            return Err(ManagerError::SkillNotFound(from.to_owned()));
        }
        if library.exists(to) {
            return Err(ManagerError::Conflict(format!("já existe uma skill chamada {to}")));
        }
        library.rename(from, to).map_err(|e| ManagerError::Invalid(e.to_string()))?;
        let mut flags = self.skill_flags()?;
        if let Some(f) = flags.remove(from) {
            flags.insert(to.to_owned(), f);
            self.save_setting(SKILL_FLAGS_KEY, &flags)?;
        }
        let mut sources = self.skill_sources()?;
        if let Some(source) = sources.remove(from) {
            sources.insert(to.to_owned(), source);
            self.save_setting(SKILL_SOURCES_KEY, &sources)?;
        }
        self.rename_references(from, Some(to), Kind::Skill)?;
        self.skill(to)
    }

    pub fn delete_skill(&self, name: &str) -> Result<()> {
        if !self.skill_library().delete(name).map_err(|e| ManagerError::Invalid(e.to_string()))? {
            return Err(ManagerError::SkillNotFound(name.to_owned()));
        }
        let mut all = self.skill_flags()?;
        if all.remove(name).is_some() {
            self.save_setting(SKILL_FLAGS_KEY, &all)?;
        }
        let mut sources = self.skill_sources()?;
        if sources.remove(name).is_some() {
            self.save_setting(SKILL_SOURCES_KEY, &sources)?;
        }
        self.rename_references(name, None, Kind::Skill)
    }

    /// As pastas de skills das CLIs (só leitura), sem repetir pasta.
    fn skill_roots(&self) -> Result<Vec<SkillRoot>> {
        let Some(homes) = self.homes() else { return Ok(Vec::new()) };
        let mut roots = Vec::new();
        for dir in &homes.claude {
            roots.push(SkillRoot::user("claude", dir.join("skills")));
            roots.extend(crate::skills::claude_plugin_roots(dir));
        }
        roots.push(SkillRoot::user("codex", homes.codex.join("skills")));
        if let Some(home) = crate::paths::home() {
            roots.push(SkillRoot::user("agents", home.join(".agents").join("skills")));
            roots.push(SkillRoot::user("agy", home.join(".gemini").join("config").join("skills")));
        }
        roots.push(SkillRoot::user("omp", homes.omp.join("skills")));
        for project in self.projects()? {
            let base = PathBuf::from(&project.path);
            for (origin, dot) in [("claude", ".claude"), ("agents", ".agents")] {
                roots.push(SkillRoot { origin, place: SkillPlace::Project, place_name: Some(project.name.clone()), dir: base.join(dot).join("skills") });
            }
        }
        let mut seen = std::collections::HashSet::new();
        roots.retain(|r| seen.insert(r.dir.canonicalize().unwrap_or_else(|_| r.dir.clone())));
        Ok(roots)
    }

    /// Skills das CLIs que podem ser importadas, comparadas com a biblioteca.
    pub fn skill_candidates(&self) -> Result<Vec<SkillCandidate>> {
        let sources = self.skill_sources()?;
        Ok(self.skill_library().candidates(&self.skill_roots()?, &sources))
    }

    /// Copia a skill `name` da CLI `origin` para a biblioteca, como `target` (ou com o mesmo nome),
    /// trocando a que existir. `path` escolhe a pasta quando o nome aparece em mais de uma da mesma CLI.
    pub fn import_skill(&self, origin: &str, name: &str, path: Option<&str>, target: Option<&str>) -> Result<Skill> {
        let candidate = self
            .skill_candidates()?
            .into_iter()
            .find(|c| c.origin == origin && c.name == name && path.is_none_or(|p| c.path == p))
            .ok_or_else(|| ManagerError::SkillNotFound(format!("{origin}:{name}")))?;
        let target = target.map(str::trim).filter(|t| !t.is_empty()).unwrap_or(name);
        check_skill_name(target)?;
        let library = self.skill_library();
        library
            .import_dir(std::path::Path::new(&candidate.path), target)
            .map_err(|e| ManagerError::Invalid(e.to_string()))?;
        let hash = library.hash(target).map_err(|e| ManagerError::Invalid(e.to_string()))?;
        let mut sources = self.skill_sources()?;
        sources.insert(
            target.to_owned(),
            SkillSource {
                origin: candidate.origin,
                place: candidate.place,
                place_name: candidate.place_name,
                path: candidate.path,
                hash,
                imported_at: Utc::now(),
                blocked: None,
            },
        );
        self.save_setting(SKILL_SOURCES_KEY, &sources)?;
        self.skill(target)
    }

    /// A skill `name` passa a ser só do usuário.
    pub(super) fn forget_skill_source(&self, name: &str) -> Result<()> {
        let mut sources = self.skill_sources()?;
        sources.remove(name);
        self.save_setting(SKILL_SOURCES_KEY, &sources)
    }

    /// Guarda de onde a skill `name` veio.
    pub(super) fn save_skill_source(&self, name: &str, source: SkillSource) -> Result<()> {
        let mut sources = self.skill_sources()?;
        sources.insert(name.to_owned(), source);
        self.save_setting(SKILL_SOURCES_KEY, &sources)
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
        self.project_for(dir)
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

pub(super) fn check_skill_name(name: &str) -> Result<()> {
    if crate::skills::valid_name(name) {
        return Ok(());
    }
    Err(ManagerError::Invalid(format!(
        "nome de skill inválido: {name:?} (letras minúsculas, números, ., - ou _, começando por letra ou número)"
    )))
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
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            connections: Vec::new(),
            skills: Vec::new(),
            avatar: None,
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
        let temp = tempfile::tempdir().unwrap();
        // No Windows a pasta temporária pode vir com nome curto (`RUNNER~1`), e o projeto é gravado com o longo.
        let dir = crate::paths::canonicalize(temp.path()).unwrap();
        let project = m.add_project(&dir.display().to_string(), None).unwrap();
        m.set_project_tools(project.id, Some(vec!["proj".into(), "sumiu".into()]), None).unwrap();
        let preset = m.create_preset(PresetInput { connections: vec!["do-preset".into()], ..preset_input("P") }).unwrap();

        let spec = |connections: Option<Vec<String>>| TaskSpec {
            preset_id: Some(preset.id),
            connections,
            ..serde_json::from_value(serde_json::json!({ "agent": "claude_code", "prompt": "x", "cwd": &dir })).unwrap()
        };
        let preview = m.prepare_spec_for_tests(spec(None)).unwrap();
        assert_eq!(preview.connections.unwrap(), ["sempre", "proj", "do-preset"]);
        let explicit = m.prepare_spec_for_tests(spec(Some(vec!["proj".into()]))).unwrap();
        assert_eq!(explicit.connections.unwrap(), ["proj"]);
        assert!(matches!(m.prepare_spec_for_tests(spec(Some(vec!["nao-existe".into()]))), Err(ManagerError::ConnectionNotFound(_))));

        let (terminal, _, found) = m.terminal_tools(Some(&format!("{}/sub", dir.display()))).unwrap();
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
        let space = m.save_workspace(None, crate::Workspace { name: "Loja".into(), skills: vec!["revisar".into()], ..Default::default() }).unwrap();
        assert_eq!(m.skill("revisar").unwrap().workspaces, ["Loja"]);
        m.delete_skill("revisar").unwrap();
        assert!(m.workspaces().unwrap().iter().find(|w| w.id == space.id).unwrap().skills.is_empty());
        assert!(m.presets().unwrap().iter().find(|p| p.id == preset.id).unwrap().skills.is_empty());
        assert!(m.skills().unwrap().is_empty());
    }

    #[test]
    fn importa_guarda_a_origem_e_renomeia() {
        let m = manager();
        let dir = tempfile::tempdir().unwrap();
        m.set_skills_dir(dir.path().join("skills"));
        let claude = dir.path().join("claude");
        std::fs::create_dir_all(claude.join("skills/deploy")).unwrap();
        std::fs::write(claude.join("skills/deploy/SKILL.md"), "---\ndescription: Faz o deploy.\n---\n").unwrap();
        m.set_session_homes(crate::sessions::Homes { claude: vec![claude.clone()], codex: dir.path().join("codex"), omp: dir.path().join("omp"), agy: dir.path().join("agy") });

        let skill = m.import_skill("claude", "deploy", None, None).unwrap();
        let source = skill.source.clone().unwrap();
        assert_eq!((source.origin.as_str(), skill.edited, skill.upstream), ("claude", false, Some(Upstream::Same)));
        let candidate = |m: &Manager| m.skill_candidates().unwrap().into_iter().find(|c| c.origin == "claude" && c.name == "deploy").unwrap();
        assert_eq!(candidate(&m).status, crate::skills::CandidateStatus::Same);

        // A CLI ganhou versão nova: a skill e a candidata mostram.
        std::fs::write(claude.join("skills/deploy/SKILL.md"), "---\ndescription: Faz o deploy v2.\n---\n").unwrap();
        assert_eq!(m.skill("deploy").unwrap().upstream, Some(Upstream::Changed));
        assert_eq!(candidate(&m).status, crate::skills::CandidateStatus::Updated);

        // Importar com outro nome deixa as duas; renomear leva a origem e as referências.
        m.import_skill("claude", "deploy", None, Some("deploy-v2")).unwrap();
        let preset = m.create_preset(PresetInput { skills: vec!["deploy".into()], ..preset_input("R") }).unwrap();
        assert_eq!(m.skill("deploy").unwrap().presets, ["R"]);
        assert!(matches!(m.rename_skill("deploy", "deploy-v2"), Err(ManagerError::Conflict(_))));
        let renamed = m.rename_skill("deploy", "publicar").unwrap();
        assert_eq!(renamed.source.map(|s| s.path), Some(source.path));
        assert_eq!(m.presets().unwrap().iter().find(|p| p.id == preset.id).unwrap().skills, ["publicar"]);
        assert!(matches!(m.import_skill("claude", "deploy", None, Some("Nome Ruim")), Err(ManagerError::Invalid(_))));
    }
}
