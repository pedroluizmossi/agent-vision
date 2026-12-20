//! O filtro da interface nunca decide as permissões ou a herança.
use super::{Manager, ManagerError, Result};
use crate::{Autonomy, BusMessage, Project, Workspace, connections, skills};
use uuid::Uuid;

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
            || w.defaults.autonomy == Some(Autonomy::Full)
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
            }
        }
        Ok(project)
    }
}
