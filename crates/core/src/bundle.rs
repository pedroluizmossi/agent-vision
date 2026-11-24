//! Exporta e importa presets e modelos de tarefa num JSON portátil: referências por nome
//! (presets) e por caminho (projetos), não por id, para valer em outra máquina.

use serde::{Deserialize, Serialize};

use crate::manager::{Manager, ManagerError, Result};
use crate::model::{AgentKind, Autonomy, PresetInput, TemplateInput};

pub const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bundle {
    pub version: u32,
    #[serde(default)]
    pub presets: Vec<BundlePreset>,
    #[serde(default)]
    pub templates: Vec<BundleTemplate>,
    /// Instruções e padrões dos projetos, pelo caminho; só valem onde o projeto já existe.
    #[serde(default)]
    pub projects: Vec<BundleProject>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleProject {
    pub path: String,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub agent: Option<AgentKind>,
    /// Nome do preset padrão.
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default)]
    pub autonomy: Option<Autonomy>,
    #[serde(default)]
    pub isolated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_daily_cost: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundlePreset {
    #[serde(flatten)]
    pub input: PresetInput,
    /// Nomes dos presets para os quais este delega (no lugar dos ids de `input.delegates_to`).
    #[serde(default)]
    pub delegates_to_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleTemplate {
    pub name: String,
    pub agent: AgentKind,
    pub prompt: String,
    #[serde(default)]
    pub project_path: Option<String>,
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub autonomy: Autonomy,
    #[serde(default)]
    pub isolated: bool,
}

/// O que a importação fez.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportReport {
    pub presets_created: usize,
    pub presets_updated: usize,
    pub templates_created: usize,
    pub templates_updated: usize,
    #[serde(default)]
    pub projects_updated: usize,
    /// Avisos (projeto que não existe aqui, preset desconhecido...).
    pub warnings: Vec<String>,
}

pub fn export(mgr: &Manager) -> Result<Bundle> {
    let presets = mgr.presets()?;
    let name_of = |id: &uuid::Uuid| presets.iter().find(|p| p.id == *id).map(|p| p.name.clone());
    let projects = mgr.projects()?;
    Ok(Bundle {
        version: VERSION,
        presets: presets
            .iter()
            .map(|p| BundlePreset {
                input: PresetInput {
                    name: p.name.clone(),
                    description: p.description.clone(),
                    agent: p.agent,
                    model: p.model.clone(),
                    effort: p.effort.clone(),
                    autonomy: p.autonomy,
                    isolated: p.isolated,
                    instructions: p.instructions.clone(),
                    delegates_to: Vec::new(),
                    max_cost_usd: p.max_cost_usd,
                },
                delegates_to_names: p.delegates_to.iter().filter_map(name_of).collect(),
            })
            .collect(),
        templates: mgr
            .templates()?
            .into_iter()
            .map(|t| BundleTemplate {
                name: t.input.name,
                agent: t.input.agent,
                prompt: t.input.prompt,
                project_path: t.input.project_id.and_then(|id| projects.iter().find(|p| p.id == id).map(|p| p.path.clone())),
                preset: t.input.preset_id.as_ref().and_then(name_of),
                role: t.input.role,
                model: t.input.model,
                effort: t.input.effort,
                autonomy: t.input.autonomy,
                isolated: t.input.isolated,
            })
            .collect(),
        projects: projects
            .iter()
            .filter(|p| !p.instructions.is_empty() || !p.defaults.is_empty())
            .map(|p| BundleProject {
                path: p.path.clone(),
                instructions: p.instructions.clone(),
                agent: p.defaults.agent,
                preset: p.defaults.preset_id.as_ref().and_then(name_of),
                autonomy: p.defaults.autonomy,
                isolated: p.defaults.isolated,
                max_daily_cost: p.defaults.max_daily_cost,
            })
            .collect(),
    })
}

/// Cria ou atualiza (pelo nome, sem diferenciar maiúsculas) os presets e modelos do pacote.
pub fn import(mgr: &Manager, bundle: Bundle) -> Result<ImportReport> {
    if bundle.version != VERSION {
        return Err(ManagerError::Invalid(format!("versão do arquivo não suportada: {}", bundle.version)));
    }
    let mut report = ImportReport::default();
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    // Primeiro sem delegação (os alvos podem vir depois no arquivo), depois liga os nomes.
    for preset in &bundle.presets {
        let existing = mgr.presets()?.into_iter().find(|p| same(&p.name, &preset.input.name));
        let input = PresetInput { delegates_to: Vec::new(), ..preset.input.clone() };
        match existing {
            Some(p) => {
                let keep = PresetInput { delegates_to: p.delegates_to.clone(), ..input };
                mgr.update_preset(p.id, keep)?;
                report.presets_updated += 1;
            }
            None => {
                mgr.create_preset(input)?;
                report.presets_created += 1;
            }
        }
    }
    let all = mgr.presets()?;
    for preset in &bundle.presets {
        if preset.delegates_to_names.is_empty() {
            continue;
        }
        let Some(target) = all.iter().find(|p| same(&p.name, &preset.input.name)) else { continue };
        let mut ids = Vec::new();
        for name in &preset.delegates_to_names {
            match all.iter().find(|p| same(&p.name, name)) {
                Some(p) => ids.push(p.id),
                None => report.warnings.push(format!("preset {}: não existe o preset {name} para delegar", target.name)),
            }
        }
        let input = PresetInput {
            name: target.name.clone(),
            description: target.description.clone(),
            agent: target.agent,
            model: target.model.clone(),
            effort: target.effort.clone(),
            autonomy: target.autonomy,
            isolated: target.isolated,
            instructions: target.instructions.clone(),
            delegates_to: ids,
            max_cost_usd: target.max_cost_usd,
        };
        mgr.update_preset(target.id, input)?;
    }
    let projects = mgr.projects()?;
    for template in bundle.templates {
        let project_id = match &template.project_path {
            Some(path) => match projects.iter().find(|p| p.path == *path) {
                Some(p) => Some(p.id),
                None => {
                    report.warnings.push(format!("modelo {}: o projeto {path} não está cadastrado aqui", template.name));
                    None
                }
            },
            None => None,
        };
        let preset_id = match &template.preset {
            Some(name) => match all.iter().find(|p| same(&p.name, name)) {
                Some(p) => Some(p.id),
                None => {
                    report.warnings.push(format!("modelo {}: preset {name} desconhecido", template.name));
                    None
                }
            },
            None => None,
        };
        let input = TemplateInput {
            name: template.name.clone(),
            agent: template.agent,
            prompt: template.prompt,
            project_id,
            preset_id,
            role: template.role,
            model: template.model,
            effort: template.effort,
            autonomy: template.autonomy,
            isolated: template.isolated,
        };
        let existing = mgr.templates()?.into_iter().find(|t| same(&t.input.name, &template.name));
        mgr.save_template(existing.as_ref().map(|t| t.id), input)?;
        if existing.is_some() {
            report.templates_updated += 1;
        } else {
            report.templates_created += 1;
        }
    }
    for item in bundle.projects {
        let Some(project) = projects.iter().find(|p| p.path == item.path) else {
            report.warnings.push(format!("projeto {}: não está cadastrado aqui", item.path));
            continue;
        };
        let preset_id = match &item.preset {
            Some(name) => match all.iter().find(|p| same(&p.name, name)) {
                Some(p) => Some(p.id),
                None => {
                    report.warnings.push(format!("projeto {}: preset {name} desconhecido", item.path));
                    None
                }
            },
            None => None,
        };
        let defaults = crate::model::ProjectDefaults {
            agent: item.agent,
            preset_id,
            autonomy: item.autonomy.filter(|a| *a != Autonomy::Full),
            isolated: item.isolated,
            max_daily_cost: item.max_daily_cost.filter(|m| m.is_finite() && *m > 0.0),
        };
        mgr.update_project(project.id, None, Some(item.instructions), Some(defaults))?;
        report.projects_updated += 1;
    }
    Ok(report)
}
