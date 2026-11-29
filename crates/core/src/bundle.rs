//! Exporta e importa presets e modelos de tarefa num JSON portátil: referências por nome
//! (presets) e por caminho (projetos), não por id, para valer em outra máquina.
//!
//! Conexões e skills (decisão 0013) vão junto, sem segredo (a credencial é só a referência). **O que vem
//! de um arquivo nunca liga sozinho:** conexão importada fica desligada (ela roda um comando ou manda uma
//! variável do daemon para uma URL) e skill importada não vale em lugar nenhum até o usuário marcar.

use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;

use crate::connections::ConnectionInput;
use crate::manager::{Manager, ManagerError, Result};
use crate::model::{AgentKind, Autonomy, LabelRule, PresetInput, TemplateInput};

/// Limites que o `Manager` aplica às listas guardadas em `settings`.
const MAX_LABEL_RULES: usize = 50;
const MAX_FAVORITES: usize = 50;
const MAX_FAVORITE_CHARS: usize = 20_000;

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
    /// Regras de etiqueta automática; o projeto vai pela pasta.
    #[serde(default)]
    pub label_rules: Vec<LabelRule>,
    /// Prompts favoritos do Delegar.
    #[serde(default)]
    pub favorite_prompts: Vec<String>,
    /// Conexões, com a credencial só como referência.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<ConnectionInput>,
    /// Skills da biblioteca, com os arquivos de texto.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<BundleSkill>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleSkill {
    pub name: String,
    /// O `SKILL.md`.
    pub content: String,
    /// Os outros arquivos de texto, pelo caminho relativo.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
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
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ImportReport {
    pub presets_created: usize,
    pub presets_updated: usize,
    pub templates_created: usize,
    pub templates_updated: usize,
    #[serde(default)]
    pub projects_updated: usize,
    #[serde(default)]
    pub label_rules_added: usize,
    #[serde(default)]
    pub favorites_added: usize,
    #[serde(default)]
    pub connections_created: usize,
    #[serde(default)]
    pub skills_created: usize,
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
                    // Ids não valem em outro banco: no arquivo, a referência a outro preset vai pelo nome.
                    instructions: crate::presets::swap_refs(&p.instructions, &presets, false),
                    delegates_to: Vec::new(),
                    max_cost_usd: p.max_cost_usd,
                    code_index: p.code_index,
                    ai_memory: p.ai_memory,
                    mcp_servers: p.mcp_servers.clone(),
                    plugin_tools: p.plugin_tools.clone(),
                    connections: p.connections.clone(),
                    skills: p.skills.clone(),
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
            .filter(|p| !p.instructions.is_empty() || !p.defaults.is_empty() || !p.connections.is_empty() || !p.skills.is_empty())
            .map(|p| BundleProject {
                path: p.path.clone(),
                instructions: p.instructions.clone(),
                agent: p.defaults.agent,
                preset: p.defaults.preset_id.as_ref().and_then(name_of),
                autonomy: p.defaults.autonomy,
                isolated: p.defaults.isolated,
                max_daily_cost: p.defaults.max_daily_cost,
                connections: p.connections.clone(),
                skills: p.skills.clone(),
            })
            .collect(),
        label_rules: mgr.label_rules()?,
        favorite_prompts: mgr.favorite_prompts()?,
        connections: mgr.connections()?.iter().map(|c| ConnectionInput { note: None, ..c.input() }).collect(),
        skills: export_skills(mgr)?,
    })
}

/// As skills com os arquivos de texto (o que não é texto ou passa do teto fica de fora).
fn export_skills(mgr: &Manager) -> Result<Vec<BundleSkill>> {
    let library = mgr.skill_library();
    let mut out = Vec::new();
    for skill in mgr.skills()? {
        let Ok(content) = library.read(&skill.name) else { continue };
        let files = skill.files.iter().filter_map(|f| library.read_file(&skill.name, f).ok().map(|text| (f.clone(), text))).collect();
        out.push(BundleSkill { name: skill.name, content, files });
    }
    Ok(out)
}

/// Cria as conexões e skills do pacote que ainda não existem aqui, desligadas. Devolve os nomes das
/// skills criadas, que os presets e projetos do pacote não podem ligar sozinhos.
fn import_tools(
    mgr: &Manager,
    connections: Vec<ConnectionInput>,
    skills: Vec<BundleSkill>,
    report: &mut ImportReport,
) -> Result<Vec<String>> {
    let existing = mgr.connections()?;
    for input in connections {
        if let Some(same) = existing.iter().find(|c| c.name == input.name.trim()) {
            if !crate::connections::same_server(&same.input(), &input) {
                report.warnings.push(format!("conexão {}: já existe aqui com outra configuração; ficou a daqui", same.name));
            }
            continue;
        }
        let name = input.name.clone();
        let input = ConnectionInput {
            enabled: false,
            note: Some(crate::connections::IMPORTED_NOTE.into()),
            ..input
        };
        match mgr.save_connection(None, input) {
            Ok(_) => report.connections_created += 1,
            Err(e) => report.warnings.push(format!("conexão {name}: {e}")),
        }
    }
    let library = mgr.skill_library();
    let mut created = Vec::new();
    for skill in skills {
        if library.exists(&skill.name) {
            report.warnings.push(format!("skill {}: já existe aqui; ficou a daqui", skill.name));
            continue;
        }
        let written = library.write(&skill.name, &skill.content).and_then(|()| {
            skill.files.iter().try_for_each(|(path, text)| library.write_file(&skill.name, path, text))
        });
        match written {
            Ok(()) => {
                report.skills_created += 1;
                created.push(skill.name);
            }
            Err(e) => {
                let _ = library.delete(&skill.name);
                report.warnings.push(format!("skill {}: {e}", skill.name));
            }
        }
    }
    Ok(created)
}

/// Tira de `list` as skills que o pacote acabou de criar, com um aviso: skill importada só passa a valer
/// num preset ou projeto quando o usuário marca.
fn drop_new_skills(list: &mut Vec<String>, new_skills: &[String], owner: &str, report: &mut ImportReport) {
    list.retain(|name| {
        let new = new_skills.contains(name);
        if new {
            report.warnings.push(format!("{owner}: a skill {name} veio no arquivo e ficou de fora; marque onde ela vale"));
        }
        !new
    });
}

/// Cria ou atualiza (pelo nome, sem diferenciar maiúsculas) os presets e modelos do pacote.
pub fn import(mgr: &Manager, bundle: Bundle) -> Result<ImportReport> {
    if bundle.version != VERSION {
        return Err(ManagerError::Invalid(format!("versão do arquivo não suportada: {}", bundle.version)));
    }
    let mut report = ImportReport::default();
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    // Antes dos presets e projetos, que citam conexões e skills pelo nome.
    let new_skills = import_tools(mgr, bundle.connections, bundle.skills, &mut report)?;
    // Primeiro sem delegação (os alvos podem vir depois no arquivo), depois liga os nomes.
    for preset in &bundle.presets {
        let existing = mgr.presets()?.into_iter().find(|p| same(&p.name, &preset.input.name));
        let mut input = PresetInput { delegates_to: Vec::new(), ..preset.input.clone() };
        // Servidores no formato antigo viram conexões aqui, desligadas como as outras do arquivo.
        for name in mgr.adopt_legacy_servers(&std::mem::take(&mut input.mcp_servers), true)? {
            if !input.connections.contains(&name) {
                input.connections.push(name);
            }
        }
        drop_new_skills(&mut input.skills, &new_skills, &format!("preset {}", input.name), &mut report);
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
        let Some(target) = all.iter().find(|p| same(&p.name, &preset.input.name)) else { continue };
        // As referências a outros presets nas instruções voltam a ser por id, agora que todos existem.
        let instructions = crate::presets::swap_refs(&target.instructions, &all, true);
        if preset.delegates_to_names.is_empty() && instructions == target.instructions {
            continue;
        }
        let mut ids = if preset.delegates_to_names.is_empty() { target.delegates_to.clone() } else { Vec::new() };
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
            instructions,
            delegates_to: ids,
            max_cost_usd: target.max_cost_usd,
            code_index: target.code_index,
            ai_memory: target.ai_memory,
            mcp_servers: target.mcp_servers.clone(),
            plugin_tools: target.plugin_tools.clone(),
            connections: target.connections.clone(),
            skills: target.skills.clone(),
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
    for mut item in bundle.projects {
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
        drop_new_skills(&mut item.skills, &new_skills, &format!("projeto {}", item.path), &mut report);
        // Lista vazia no arquivo não apaga a daqui: só troca a lista que veio.
        let connections = (!item.connections.is_empty()).then_some(item.connections);
        let skills = (!item.skills.is_empty()).then_some(item.skills);
        if connections.is_some() || skills.is_some() {
            mgr.set_project_tools(project.id, connections, skills)?;
        }
        report.projects_updated += 1;
    }
    import_label_rules(mgr, bundle.label_rules, &projects, &mut report)?;
    import_favorites(mgr, bundle.favorite_prompts, &mut report)?;
    Ok(report)
}

/// Junta as regras do pacote às daqui, sem repetir. Regra de um projeto que não está cadastrado
/// (a pasta não é a de um projeto nem fica dentro dele) ou inválida vira aviso e fica de fora.
fn import_label_rules(
    mgr: &Manager,
    rules: Vec<LabelRule>,
    projects: &[crate::model::Project],
    report: &mut ImportReport,
) -> Result<()> {
    if rules.is_empty() {
        return Ok(());
    }
    let mut list = mgr.label_rules()?;
    for rule in rules {
        if let Some(path) = rule.project.as_deref().map(|p| p.trim().trim_end_matches('/')).filter(|p| !p.is_empty()) {
            let known = projects.iter().any(|p| {
                let root = p.path.trim_end_matches('/');
                path == root || path.starts_with(&format!("{root}/"))
            });
            if !known {
                report.warnings.push(format!("regra da etiqueta {}: o projeto {path} não está cadastrado aqui", rule.label));
                continue;
            }
        }
        // Valida sozinha, para uma regra ruim não barrar as outras.
        let rule = match normalize_rule(rule.clone()) {
            Ok(rule) => rule,
            Err(e) => {
                report.warnings.push(format!("regra da etiqueta {}: {e}", rule.label));
                continue;
            }
        };
        if list.contains(&rule) {
            continue;
        }
        if list.len() >= MAX_LABEL_RULES {
            report.warnings.push(format!("regra da etiqueta {}: já há {MAX_LABEL_RULES} regras", rule.label));
            continue;
        }
        list.push(rule);
        report.label_rules_added += 1;
    }
    if report.label_rules_added > 0 {
        mgr.set_label_rules(list)?;
    }
    Ok(())
}

/// Mesma normalização de `Manager::set_label_rules`, para comparar com as regras já salvas.
fn normalize_rule(rule: LabelRule) -> std::result::Result<LabelRule, String> {
    let label = crate::model::normalize_label(&rule.label)?.ok_or("toda regra precisa de uma etiqueta")?;
    let prompt_contains = rule.prompt_contains.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    if prompt_contains.as_ref().is_some_and(|t| t.chars().count() > 200) {
        return Err("o texto da regra passa de 200 caracteres".into());
    }
    let project = rule.project.map(|p| p.trim().trim_end_matches('/').to_owned()).filter(|p| !p.is_empty());
    if prompt_contains.is_none() && project.is_none() && rule.agent.is_none() {
        return Err("a regra precisa de pelo menos uma condição".into());
    }
    Ok(LabelRule { label, prompt_contains, project, agent: rule.agent })
}

/// Junta os favoritos do pacote aos daqui, sem repetir (ignorando espaços e maiúsculas).
fn import_favorites(mgr: &Manager, prompts: Vec<String>, report: &mut ImportReport) -> Result<()> {
    if prompts.is_empty() {
        return Ok(());
    }
    let key = |p: &str| p.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let mut list = mgr.favorite_prompts()?;
    let mut seen: std::collections::HashSet<String> = list.iter().map(|p| key(p)).collect();
    let mut skipped = 0;
    for prompt in prompts {
        let prompt = prompt.trim().to_owned();
        if prompt.is_empty() || !seen.insert(key(&prompt)) {
            continue;
        }
        if prompt.chars().count() > MAX_FAVORITE_CHARS || list.len() >= MAX_FAVORITES {
            skipped += 1;
            continue;
        }
        list.push(prompt);
        report.favorites_added += 1;
    }
    if skipped > 0 {
        report.warnings.push(format!(
            "{skipped} prompt(s) favorito(s) ficaram de fora (até {MAX_FAVORITES}, com até {MAX_FAVORITE_CHARS} caracteres)"
        ));
    }
    if report.favorites_added > 0 {
        mgr.set_favorite_prompts(list)?;
    }
    Ok(())
}
