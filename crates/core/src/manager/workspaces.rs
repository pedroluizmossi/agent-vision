//! O filtro da interface nunca decide as permissões ou a herança.
//!
//! A conversa no espaço (ADR 0056) roda na pasta de um projeto dele e recebe as dos outros e o mapa do espaço, tudo
//! tirado do cadastro: o pedido só escolhe qual das pastas do espaço é a da conversa.
use super::{Manager, ManagerError, Result, SubmitOptions};
use crate::{BusMessage, Project, Task, TaskSpec, Workspace, WorkspaceChatInput, connections, paths, skills};
use std::path::Path;
use uuid::Uuid;

/// Um projeto no mapa do espaço que vai ao agent.
#[derive(Debug, Clone, PartialEq)]
struct MapEntry {
    pub name: String,
    pub path: String,
    /// Branch atual; `None` fora do git ou com HEAD destacado.
    pub branch: Option<String>,
    /// A pasta em que a conversa roda.
    pub here: bool,
}

/// O bloco das instruções que conta ao agent o que há no espaço: os projetos, as pastas e o branch de cada um, e as
/// instruções do espaço quando elas ainda não vieram pelo projeto. Montado por código, sem modelo.
fn workspace_map(name: &str, entries: &[MapEntry], instructions: Option<&str>) -> String {
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = format!("Esta conversa foi aberta no espaço de trabalho \"{}\", que reúne estes projetos:", one_line(name));
    for entry in entries {
        let branch = entry.branch.as_deref().map_or_else(|| "sem branch (fora do git ou HEAD destacado)".to_owned(), |b| format!("branch {b}"));
        let here = if entry.here { " (pasta desta conversa)" } else { "" };
        out.push_str(&format!("\n- {}{here}: {} · {branch}", one_line(&entry.name), one_line(&entry.path)));
    }
    if let Some(text) = instructions.map(str::trim).filter(|t| !t.is_empty()) {
        out.push_str(&format!("\n\nInstruções do espaço {}:\n{text}", one_line(name)));
    }
    out
}

// Uma pasta substituída por um link não deve redirecionar a tarefa.
fn available(path: &str) -> bool {
    Path::new(path).is_dir() && paths::canonicalize(path).is_ok_and(|p| paths::same(&p.to_string_lossy(), path))
}

impl Manager {
    pub fn workspaces(&self) -> Result<Vec<Workspace>> {
        Ok(self.inner.store.workspaces()?)
    }

    pub fn share_workspace(&self, a: Uuid, b: Uuid) -> Result<bool> {
        Ok(a != b && self.inner.store.share_workspace(a, b)?)
    }

    pub fn save_workspace(&self, id: Option<Uuid>, mut w: Workspace) -> Result<Workspace> {
        w.id = id.unwrap_or_else(Uuid::new_v4);
        if id.is_none() {
            w.revision = 0;
        }
        w.name = w.name.trim().to_owned();
        w.projects.sort_unstable();
        w.projects.dedup();
        if w.name.is_empty()
            || w.name.chars().count() > 100
            || w.instructions.chars().count() > 20000
        {
            return Err(ManagerError::Invalid(
                "configuração de espaço inválida".into(),
            ));
        }
        if let Some(p) = w.defaults.preset_id
            && !self.presets()?.iter().any(|x| x.id == p)
        {
            return Err(ManagerError::PresetNotFound(p));
        }
        let before = id.map(|id| self.workspaces().map(|all| all.into_iter().find(|x| x.id == id))).transpose()?.flatten();
        if before.is_none_or(|b| b.defaults.account != w.defaults.account) {
            self.check_account(w.defaults.account.as_deref())?;
        }
        w.connections = connections::validate_names(&w.connections, "conexões do espaço")
            .map_err(ManagerError::Invalid)?;
        w.skills =
            skills::validate_names(&w.skills, "skills do espaço").map_err(ManagerError::Invalid)?;
        if !self.inner.store.save_workspace(&w, id.is_none())? {
            return Err(ManagerError::Invalid(
                "nome em uso ou cadastro alterado, atualize a lista".into(),
            ));
        }
        self.workspace_changed();
        self.workspaces()?
            .into_iter()
            .find(|x| x.id == w.id)
            .ok_or_else(|| ManagerError::Invalid("espaço removido".into()))
    }

    pub fn set_workspace_source(&self, project: Uuid, source: Option<Uuid>) -> Result<()> {
        self.project(project)?;
        if !self.inner.store.workspace_source(project, source)? {
            return Err(ManagerError::Invalid("projeto fora do espaço".into()));
        }
        self.workspace_changed();
        Ok(())
    }

    pub fn delete_workspace(&self, id: Uuid) -> Result<()> {
        self.inner.store.delete_workspace(id)?;
        self.workspace_changed();
        Ok(())
    }

    fn workspace_changed(&self) {
        self.publish(BusMessage::ProjectsChanged);
        self.resume_deliveries();
    }

    pub(super) fn origin_dir(&self, dir: &str) -> Result<Option<String>> {
        // AV_WORKTREES pode ter mudado desde a criação da worktree.
        Ok(self.inner.store.task_origin(dir)?)
    }

    /// Apenas para leitura. Não gravar padrões herdados no cadastro do projeto.
    pub fn effective_project(&self, mut project: Project) -> Result<Project> {
        for (w, inherited) in self.inner.store.workspace_policies(project.id)? {
            project.paused |= w.paused;
            if inherited {
                if !w.instructions.trim().is_empty() {
                    project.instructions =
                        format!("{}\n\n{}", w.instructions, project.instructions)
                            .trim()
                            .to_owned();
                }
                project.connections =
                    connections::resolve(std::iter::empty(), &w.connections, &project.connections);
                project.skills =
                    connections::resolve(std::iter::empty(), &w.skills, &project.skills);
                let d = &mut project.defaults;
                d.agent = d.agent.or(w.defaults.agent);
                d.autonomy = d.autonomy.or(w.defaults.autonomy);
                d.isolated = d.isolated.or(w.defaults.isolated);
                d.preset_id = d.preset_id.or(w.defaults.preset_id);
                d.account = d.account.take().or_else(|| w.defaults.account.clone());
            }
        }
        Ok(project)
    }

    /// Pastas que a tarefa do projeto ganha além da dela: as dos outros projetos de cada espaço com
    /// `shared_folders`. Fica de fora a que já está dentro da pasta do projeto e a que não existe mais.
    pub(super) fn shared_dirs(&self, project: &Project) -> Result<Vec<String>> {
        let mut dirs = self.inner.store.shared_project_paths(project.id)?;
        dirs.retain(|path| !paths::is_within(path, &project.path) && available(path));
        Ok(dirs)
    }

    /// Abre uma conversa no espaço (ADR 0056). `input.cwd` precisa ser a pasta de um projeto do espaço; as outras
    /// entram como pastas extras, com a autonomia escolhida, e o mapa do espaço vai nas instruções.
    pub fn open_workspace_chat(&self, id: Uuid, input: WorkspaceChatInput) -> Result<Task> {
        let space = self
            .workspaces()?
            .into_iter()
            .find(|w| w.id == id)
            .ok_or_else(|| ManagerError::Invalid("espaço de trabalho não encontrado".into()))?;
        let members = workspace_members(&space, self.projects()?).into_iter().filter(|p| available(&p.path)).collect::<Vec<_>>();
        let Some(here) = members.iter().find(|p| paths::same(&p.path, &input.cwd)).cloned() else {
            return Err(ManagerError::Invalid("a conversa do espaço roda na pasta de um projeto dele".into()));
        };
        let dirs: Vec<String> = members
            .iter()
            .filter(|p| p.id != here.id && !paths::is_within(&p.path, &here.path))
            .map(|p| p.path.clone())
            .collect();
        let entries: Vec<MapEntry> = members
            .iter()
            .map(|p| MapEntry {
                name: p.name.clone(),
                path: p.path.clone(),
                branch: crate::git::inspect(Path::new(&p.path)).ok().flatten().and_then(|g| g.branch),
                here: p.id == here.id,
            })
            .collect();
        // No projeto que herda do espaço, as instruções dele já vêm pelo projeto (`effective_project`).
        let instructions = (!space.primary_for.contains(&here.id)).then_some(space.instructions.as_str());
        let context = workspace_map(&space.name, &entries, instructions);
        let spec: TaskSpec = serde_json::from_value(serde_json::json!({
            "agent": input.agent, "prompt": input.prompt, "cwd": here.path, "model": input.model, "effort": input.effort,
            "account": input.account, "autonomy": input.autonomy, "chat": true,
        }))
        .map_err(anyhow::Error::from)?;
        let options = SubmitOptions {
            meta: [("workspace.id".to_owned(), id.to_string())].into(),
            attachments: input.attachments,
            ..SubmitOptions::default()
        };
        self.submit_with_workspace(spec, None, None, None, options, Some((context, dirs)))
    }
}

/// Os projetos do espaço na ordem do mapa: os que herdam dele primeiro, depois por nome.
fn workspace_members(space: &Workspace, projects: Vec<Project>) -> Vec<Project> {
    let mut members: Vec<Project> = projects.into_iter().filter(|p| space.projects.contains(&p.id)).collect();
    members.sort_by(|a, b| {
        (!space.primary_for.contains(&a.id), a.name.to_lowercase()).cmp(&(!space.primary_for.contains(&b.id), b.name.to_lowercase()))
    });
    members
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, path: &str, branch: Option<&str>, here: bool) -> MapEntry {
        MapEntry { name: name.into(), path: path.into(), branch: branch.map(Into::into), here }
    }

    #[test]
    fn mapa_do_espaco_lista_projetos_pastas_e_branches() {
        let map = workspace_map(
            "loja",
            &[entry("api", "/dev/api", Some("main"), true), entry("web\nfalso", "/dev/web", None, false)],
            Some("  Use pnpm.  "),
        );
        assert_eq!(
            map,
            "Esta conversa foi aberta no espaço de trabalho \"loja\", que reúne estes projetos:\n\
             - api (pasta desta conversa): /dev/api · branch main\n\
             - web falso: /dev/web · sem branch (fora do git ou HEAD destacado)\n\n\
             Instruções do espaço loja:\nUse pnpm."
        );
    }

    #[test]
    fn mapa_sem_instrucoes_nao_tem_o_bloco() {
        let map = workspace_map("loja", &[entry("api", "/dev/api", Some("main"), true)], Some("   "));
        assert!(!map.contains("Instruções"), "{map}");
        assert_eq!(map, workspace_map("loja", &[entry("api", "/dev/api", Some("main"), true)], None));
    }

    #[test]
    fn membros_vem_com_o_principal_primeiro() {
        let project = |name: &str| -> Project {
            serde_json::from_value(serde_json::json!({
                "id": Uuid::new_v4(), "name": name, "path": format!("/dev/{name}"), "created_at": "2026-01-01T00:00:00Z",
            }))
            .unwrap()
        };
        let (a, b, c, fora) = (project("alfa"), project("beta"), project("gama"), project("fora"));
        let space = Workspace { projects: vec![a.id, b.id, c.id], primary_for: vec![c.id], ..Workspace::default() };
        let names: Vec<String> = workspace_members(&space, vec![fora, b, a, c]).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["gama", "alfa", "beta"]);
    }
}
