//! Exporta e importa presets, projetos e bots num JSON portátil: referências por nome
//! (presets) e por caminho (projetos), não por id, para valer em outra máquina.
//!
//! Conexões e skills (decisão 0013) vão junto, sem segredo (a credencial é só a referência). **O que vem
//! de um arquivo nunca liga sozinho:** conexão importada fica desligada (ela roda um comando ou manda uma
//! variável do daemon para uma URL) e skill importada não vale em lugar nenhum até o usuário marcar.
//!
//! O avatar do preset vai junto. Uma imagem enviada (`Avatar::Image`) vai só pelo id, sem os bytes: ao importar
//! onde o arquivo não existe, o preset fica sem avatar (o app mostra a arte padrão).
//!
//! Vínculos, bots e agendamentos (decisão 0034) também vão, com as mesmas referências portáteis: projeto pela
//! pasta, preset pelo nome, e vínculo pela `key` que só vale dentro do arquivo ([`BundleLink::key`]), nunca pelo
//! id desta máquina. Ao importar:
//!
//! - **Vínculo** com a origem ou o destino não cadastrado aqui fica de fora, com aviso, e sai dos bots que o
//!   citam. O mesmo par origem → destino com o mesmo nome é atualizado (mantém o id); sem nome, só se o resto também for igual, senão vira um vínculo novo.
//! - **Bot** de mesmo nome (sem diferenciar maiúsculas) é atualizado, mantendo id, como os
//!   presets, **menos se estiver ativo aqui** (não pausado, com gatilho ligado): aí fica como está, com aviso.
//!   Preset ou projeto da casa que não existe aqui vira aviso e fica vazio. O avatar segue a regra do preset.
//! - **Nada importado começa a agir sozinho nem amplia o que já age:** atualizar um vínculo nunca sobe a edição
//!   (`off` < `propose` < `allowed`), nem o teto de autonomia (o daqui fica, com aviso).
//!   Gatilho de PR novo chega desligado (o que já existia no bot daqui, com o mesmo evento e ação, mantém o id e o
//!   estado), e agendamento novo chega desligado. Agendamento de mesmo nome é atualizado e mantém o liga/desliga
//!   daqui, menos se estiver ligado e o pacote mudar o alvo ou a recorrência: aí fica como está, com aviso.

use serde::{Deserialize, Serialize};

use std::collections::{BTreeMap, HashMap, HashSet};

use uuid::Uuid;

use crate::connections::ConnectionInput;
use crate::bots::{BotInput, BotLinkInput, BotTriggerInput, LinkEdit, TriggerAction, TriggerEvent};
use crate::manager::{Manager, ManagerError, Result};
use crate::model::{AgentKind, Autonomy, Avatar, LabelRule, PresetInput, Project};
use crate::schedules::{Recurrence, ScheduleInput, ScheduleTarget};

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
    /// Modelos de tarefa de um arquivo da 0.42 ou anterior, que o app não tem mais: só contam para o aviso da importação.
    /// O conteúdo não é conferido, e o pacote novo sai sem a chave.
    #[serde(default, skip_serializing)]
    pub templates: Vec<serde_json::Value>,
    /// Instruções e padrões dos projetos, pelo caminho; só valem onde o projeto já existe.
    #[serde(default)]
    pub projects: Vec<BundleProject>,
    /// Regras de etiqueta automática; o projeto vai pela pasta.
    #[serde(default)]
    pub label_rules: Vec<LabelRule>,
    /// Prompts favoritos do Delegar.
    #[serde(default)]
    pub favorite_prompts: Vec<String>,
    /// As preferências do usuário ([`crate::preferences`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preferences: Vec<String>,
    /// Conexões, com a credencial só como referência.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<ConnectionInput>,
    /// Skills da biblioteca, com os arquivos de texto.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<BundleSkill>,
    /// Vínculos entre projetos, pelas pastas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<BundleLink>,
    /// Bots, com os vínculos pela `key` e os presets pelo nome.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bots: Vec<BundleBot>,
    /// Agendamentos, com o alvo pelo nome do bot ou pela pasta do projeto.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schedules: Vec<BundleSchedule>,
}

/// Um vínculo, com os projetos pela pasta.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleLink {
    /// Chave do vínculo dentro do arquivo (o nome, ou "origem → destino"), citada por [`BundleBot::links`].
    pub key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub from_path: String,
    pub to_path: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub read: Vec<String>,
    #[serde(default)]
    pub edit: LinkEdit,
    #[serde(default = "default_ceiling")]
    pub ceiling: Autonomy,
    #[serde(default)]
    pub instructions: String,
}

fn default_ceiling() -> Autonomy {
    Autonomy::Full
}

fn yes() -> bool {
    true
}

/// Um bot, sem ids desta máquina.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleBot {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<Avatar>,
    /// Nomes dos presets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// A missão.
    #[serde(default)]
    pub instructions: String,
    /// Pasta do projeto da casa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_project: Option<String>,
    #[serde(default)]
    pub paused: bool,
    /// As `key` dos vínculos do arquivo.
    #[serde(default)]
    pub links: Vec<String>,
    #[serde(default)]
    pub triggers: Vec<BundleTrigger>,
}

/// Um gatilho de PR. `enabled` diz como estava na origem; ao importar, gatilho novo chega desligado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleTrigger {
    pub event: TriggerEvent,
    /// `None`: uma ação que esta versão não tem (o `docs_review` dos arquivos antigos). O gatilho fica de fora
    /// com aviso, sem recusar o arquivo inteiro.
    #[serde(deserialize_with = "known_action")]
    pub action: Option<TriggerAction>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub prompt: String,
    /// O evento de plugin que dispara. O plugin não vai no arquivo: sem ele aqui, o gatilho espera.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<crate::bots::PluginTrigger>,
    /// O workflow que o gatilho roda, pelo nome. O arquivo dele não vai no pacote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<crate::workflows::WorkflowCall>,
}

fn known_action<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Option<TriggerAction>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

/// Um agendamento; sem `enabled`: o importado novo chega desligado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BundleSchedule {
    pub name: String,
    pub recurrence: Recurrence,
    pub target: BundleScheduleTarget,
    #[serde(default)]
    pub catch_up: bool,
    #[serde(default = "yes")]
    pub skip_if_running: bool,
}

/// O alvo de um agendamento: o bot pelo nome, ou o projeto pela pasta e o preset pelo nome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BundleScheduleTarget {
    Bot {
        bot: String,
        #[serde(default)]
        prompt: String,
    },
    Task {
        project_path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preset: Option<String>,
        prompt: String,
    },
    /// O workflow pelo nome: o arquivo dele não vai no pacote.
    Workflow {
        project_path: String,
        workflow: String,
        #[serde(default)]
        inputs: BTreeMap<String, String>,
    },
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

/// O que a importação fez.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ImportReport {
    pub presets_created: usize,
    pub presets_updated: usize,
    #[serde(default)]
    pub projects_updated: usize,
    #[serde(default)]
    pub label_rules_added: usize,
    #[serde(default)]
    pub favorites_added: usize,
    #[serde(default)]
    pub preferences_added: usize,
    #[serde(default)]
    pub connections_created: usize,
    #[serde(default)]
    pub skills_created: usize,
    #[serde(default)]
    pub links_created: usize,
    #[serde(default)]
    pub links_updated: usize,
    #[serde(default)]
    pub bots_created: usize,
    #[serde(default)]
    pub bots_updated: usize,
    /// Os novos chegam desligados.
    #[serde(default)]
    pub schedules_created: usize,
    #[serde(default)]
    pub schedules_updated: usize,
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
                    mcp_servers: p.mcp_servers.clone(),
                    plugin_tools: p.plugin_tools.clone(),
                    connections: p.connections.clone(),
                    skills: p.skills.clone(),
                    avatar: p.avatar.clone(),
                },
                delegates_to_names: p.delegates_to.iter().filter_map(name_of).collect(),
            })
            .collect(),
        templates: Vec::new(),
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
                connections: p.connections.clone(),
                skills: p.skills.clone(),
            })
            .collect(),
        label_rules: mgr.label_rules()?,
        favorite_prompts: mgr.favorite_prompts()?,
        preferences: mgr.preferences()?.into_iter().map(|p| p.text).collect(),
        connections: mgr.connections()?.iter().map(|c| ConnectionInput { note: None, ..c.input() }).collect(),
        skills: export_skills(mgr)?,
        ..export_bots(mgr, &projects, &presets)?
    })
}

/// Vínculos, bots e agendamentos, sem ids desta máquina. O que cita um projeto ou bot que não existe mais fica de
/// fora.
fn export_bots(mgr: &Manager, projects: &[Project], presets: &[crate::model::Preset]) -> Result<Bundle> {
    let path_of = |id: Uuid| projects.iter().find(|p| p.id == id).map(|p| p.path.clone());
    let preset_name = |id: Option<Uuid>| id.and_then(|id| presets.iter().find(|p| p.id == id).map(|p| p.name.clone()));
    let mut keys: HashMap<Uuid, String> = HashMap::new();
    let mut taken: HashSet<String> = HashSet::new();
    let mut links = Vec::new();
    for link in mgr.links()?.into_iter().map(|s| s.link) {
        let (Some(from_path), Some(to_path)) = (path_of(link.from_project), path_of(link.to_project)) else { continue };
        let base = if link.name.is_empty() { format!("{from_path} → {to_path}") } else { link.name.clone() };
        let mut key = base.clone();
        let mut n = 2;
        while !taken.insert(key.to_lowercase()) {
            key = format!("{base} ({n})");
            n += 1;
        }
        keys.insert(link.id, key.clone());
        links.push(BundleLink {
            key,
            name: link.name,
            from_path,
            to_path,
            role: link.role,
            read: link.read,
            edit: link.edit,
            ceiling: link.ceiling,
            instructions: link.instructions,
        });
    }
    let bots = mgr.bots()?;
    let schedules = mgr
        .schedules()?
        .into_iter()
        .filter_map(|s| {
            let target = match s.target {
                ScheduleTarget::Bot { bot_id, prompt } => {
                    BundleScheduleTarget::Bot { bot: bots.iter().find(|b| b.id == bot_id)?.name.clone(), prompt }
                }
                ScheduleTarget::Task { project_id, preset_id, prompt } => {
                    BundleScheduleTarget::Task { project_path: path_of(project_id)?, preset: preset_name(preset_id), prompt }
                }
                ScheduleTarget::Workflow { project_id, workflow, inputs } => {
                    BundleScheduleTarget::Workflow { project_path: path_of(project_id)?, workflow, inputs }
                }
            };
            Some(BundleSchedule {
                name: s.name,
                recurrence: s.recurrence,
                target,
                catch_up: s.catch_up,
                skip_if_running: s.skip_if_running,
            })
        })
        .collect();
    let bots = bots
        .into_iter()
        .map(|b| BundleBot {
            name: b.name,
            description: b.description,
            avatar: b.avatar,
            preset: preset_name(b.preset_id),
            instructions: b.instructions,
            home_project: b.home_project.and_then(path_of),
            paused: b.paused,
            links: b.link_ids.iter().filter_map(|id| keys.get(id).cloned()).collect(),
            triggers: b
                .triggers
                .into_iter()
                .map(|t| BundleTrigger { event: t.event, action: Some(t.action), enabled: t.enabled, prompt: t.prompt, source: t.source, workflow: t.workflow })
                .collect(),
        })
        .collect();
    Ok(Bundle { links, bots, schedules, ..Bundle::empty() })
}

impl Bundle {
    /// Um pacote sem nada, na versão atual.
    pub fn empty() -> Self {
        Self {
            version: VERSION,
            presets: Vec::new(),
            templates: Vec::new(),
            projects: Vec::new(),
            label_rules: Vec::new(),
            favorite_prompts: Vec::new(),
            preferences: Vec::new(),
            connections: Vec::new(),
            skills: Vec::new(),
            links: Vec::new(),
            bots: Vec::new(),
            schedules: Vec::new(),
        }
    }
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
    for mut input in connections {
        let here = existing.iter().find(|c| c.name == input.name.trim());
        // Reimportar onde o arquivo saiu: a daqui já usa essa credencial do cofre, não há o que escolher nem avisar.
        if here.is_some_and(|c| crate::connections::same_server(&c.input(), &input)) {
            continue;
        }
        if matches!(input.credential.as_ref().map(|c| &c.source), Some(crate::connections::CredentialSource::Vault { .. })) {
            input.credential = None;
            report.warnings.push(format!("conexão {}: escolha a credencial do cofre local antes de ativar", input.name));
        }
        if let Some(same) = here {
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

/// Cria ou atualiza (pelo nome, sem diferenciar maiúsculas) os presets, bots e agendamentos do pacote.
pub fn import(mgr: &Manager, bundle: Bundle) -> Result<ImportReport> {
    if bundle.version != VERSION {
        return Err(ManagerError::Invalid(format!("versão do arquivo não suportada: {}", bundle.version)));
    }
    let mut report = ImportReport::default();
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    // Antes dos presets e projetos, que citam conexões e skills pelo nome.
    let new_skills = import_tools(mgr, bundle.connections, bundle.skills, &mut report)?;
    // Primeiro sem delegação (os alvos podem vir depois no arquivo), depois liga os nomes.
    let mut refused: Vec<String> = Vec::new();
    for preset in &bundle.presets {
        let existing = mgr.presets()?.into_iter().find(|p| same(&p.name, &preset.input.name));
        let mut input = PresetInput { delegates_to: Vec::new(), ..preset.input.clone() };
        // Servidores no formato antigo viram conexões aqui, desligadas como as outras do arquivo. Um por vez: o que
        // esta versão recusa vira aviso, sem levar os outros nem parar o resto do arquivo.
        for server in std::mem::take(&mut input.mcp_servers) {
            match mgr.adopt_legacy_servers(std::slice::from_ref(&server), true) {
                Ok(names) => {
                    for name in names {
                        if !input.connections.contains(&name) {
                            input.connections.push(name);
                        }
                    }
                }
                Err(e) => report.warnings.push(format!("preset {}: o servidor MCP {} ficou de fora: {e}", input.name, server.name)),
            }
        }
        drop_new_skills(&mut input.skills, &new_skills, &format!("preset {}", input.name), &mut report);
        // A imagem enviada não viaja no arquivo, só o id: em outra máquina ela não existe, e o preset fica com
        // a arte padrão.
        if let Some(Avatar::Image { id }) = &input.avatar
            && mgr.avatar_file(*id).is_none()
        {
            input.avatar = None;
        }
        // Um preset que esta versão recusa (nome longo, esforço inválido) fica de fora: o que veio antes já foi gravado, e
        // parar aqui deixaria o resto sem importar e sem dizer nada.
        let name = input.name.clone();
        let (saved, count) = match existing {
            Some(p) => (mgr.update_preset(p.id, PresetInput { delegates_to: p.delegates_to.clone(), ..input }), &mut report.presets_updated),
            None => (mgr.create_preset(input), &mut report.presets_created),
        };
        match saved {
            Ok(_) => *count += 1,
            Err(e) => {
                report.warnings.push(format!("preset {name}: {e}"));
                refused.push(name);
            }
        }
    }
    let all = mgr.presets()?;
    for preset in bundle.presets.iter().filter(|p| !refused.contains(&p.input.name)) {
        let Some(target) = all.iter().find(|p| same(&p.name, &preset.input.name)) else { continue };
        // As referências a outros presets nas instruções voltam a ser por id, agora que todos existem.
        let instructions = crate::presets::swap_refs(&target.instructions, &all, true);
        if preset.delegates_to_names.is_empty() && instructions == target.instructions {
            continue;
        }
        let mut ids = if preset.delegates_to_names.is_empty() { target.delegates_to.clone() } else { Vec::new() };
        for name in &preset.delegates_to_names {
            match all.iter().find(|p| same(&p.name, name)) {
                Some(p) if p.id == target.id => {
                    report.warnings.push(format!("preset {}: um preset não delega para si mesmo", target.name));
                }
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
            mcp_servers: target.mcp_servers.clone(),
            plugin_tools: target.plugin_tools.clone(),
            connections: target.connections.clone(),
            skills: target.skills.clone(),
            avatar: target.avatar.clone(),
        };
        // O preset já foi gravado: o que falhar aqui não pode deixar o resto do arquivo sem importar.
        if let Err(e) = mgr.update_preset(target.id, input) {
            report.warnings.push(format!("preset {}: a delegação ficou de fora: {e}", target.name));
        }
    }
    let projects = mgr.projects()?;
    if !bundle.templates.is_empty() {
        report.warnings.push(format!(
            "{} modelo(s) de tarefa do arquivo ficaram de fora: eles não existem mais no agent-vision; para um envio que se repete, use um workflow",
            bundle.templates.len()
        ));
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
        // O projeto pode estar no arquivo só pelas conexões: o que veio vazio não apaga o daqui.
        let here = &project.defaults;
        let defaults = crate::model::ProjectDefaults {
            agent: item.agent.or(here.agent),
            preset_id: preset_id.or(here.preset_id),
            autonomy: item.autonomy.or(here.autonomy),
            isolated: item.isolated.or(here.isolated),
            // A conta é desta máquina: o arquivo não a traz, e importar não a apaga.
            account: project.defaults.account.clone(),
        };
        let instructions = Some(item.instructions).filter(|text| !text.trim().is_empty());
        if let Err(e) = mgr.update_project(project.id, None, instructions, Some(defaults)) {
            report.warnings.push(format!("projeto {}: {e}", item.path));
            continue;
        }
        drop_new_skills(&mut item.skills, &new_skills, &format!("projeto {}", item.path), &mut report);
        // Lista vazia no arquivo não apaga a daqui: só troca a lista que veio.
        let connections = (!item.connections.is_empty()).then_some(item.connections);
        let skills = (!item.skills.is_empty()).then_some(item.skills);
        // Uma lista por vez: um nome inválido numa não segura a outra, nem o resto do arquivo.
        for (connections, skills) in [(connections, None), (None, skills)] {
            if (connections.is_some() || skills.is_some())
                && let Err(e) = mgr.set_project_tools(project.id, connections, skills)
            {
                report.warnings.push(format!("projeto {}: {e}", item.path));
            }
        }
        report.projects_updated += 1;
    }
    let links = import_links(mgr, bundle.links, &projects, &mut report)?;
    import_bots(mgr, bundle.bots, &links, &projects, &all, &mut report)?;
    import_schedules(mgr, bundle.schedules, &projects, &all, &mut report)?;
    import_label_rules(mgr, bundle.label_rules, &projects, &mut report)?;
    import_favorites(mgr, bundle.favorite_prompts, &mut report)?;
    import_preferences(mgr, bundle.preferences, &mut report)?;
    Ok(report)
}

/// A mesma regra de quem grava bots e vínculos: `REVISÃO` e `Revisão` são o mesmo nome.
fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// O id do preset pelo nome; o que não existe aqui vira aviso e fica vazio.
fn preset_by_name(presets: &[crate::model::Preset], name: Option<&str>, owner: &str, report: &mut ImportReport) -> Option<Uuid> {
    let name = name?;
    let found = presets.iter().find(|p| same_name(&p.name, name)).map(|p| p.id);
    if found.is_none() {
        report.warnings.push(format!("{owner}: preset {name} desconhecido; ficou sem"));
    }
    found
}

/// Cria ou atualiza os vínculos do pacote; devolve o id daqui de cada `key` importada.
fn import_links(
    mgr: &Manager,
    links: Vec<BundleLink>,
    projects: &[Project],
    report: &mut ImportReport,
) -> Result<HashMap<String, Uuid>> {
    let mut ids = HashMap::new();
    if links.is_empty() {
        return Ok(ids);
    }
    let existing: Vec<_> = mgr.links()?.into_iter().map(|s| s.link).collect();
    for item in links {
        let project = |path: &str| projects.iter().find(|p| p.path == path).map(|p| p.id);
        let (Some(from), Some(to)) = (project(&item.from_path), project(&item.to_path)) else {
            let missing = if project(&item.from_path).is_none() { &item.from_path } else { &item.to_path };
            report.warnings.push(format!("vínculo {}: o projeto {missing} não está cadastrado aqui; ficou de fora", item.key));
            continue;
        };
        // O mesmo par com o mesmo nome é o mesmo vínculo: atualizar mantém o id. Sem nome, só se o resto também for
        // igual; senão, um vínculo novo (o daqui pode estar em uso por bots ligados).
        let found = existing.iter().find(|l| {
            l.from_project == from
                && l.to_project == to
                && same_name(&l.name, &item.name)
                && (!item.name.trim().is_empty() || same_link_body(l, &item))
        });
        let here = found.map(|l| l.id);
        let (mut edit, mut ceiling) = (item.edit, item.ceiling);
        // Atualizar nunca amplia o que o vínculo daqui já permite: edição e teto só descem.
        if let Some(l) = found {
            if edit.min(l.edit) != edit {
                report.warnings.push(format!("vínculo {}: a edição ficou a daqui, mais restrita que a do arquivo", item.key));
                edit = l.edit;
            }
            if ceiling > l.ceiling {
                report.warnings.push(format!("vínculo {}: o teto de autonomia ficou o daqui, menor que o do arquivo", item.key));
                ceiling = l.ceiling;
            }
        }
        let input = BotLinkInput {
            id: None,
            name: item.name,
            from_project: from,
            to_project: to,
            role: item.role,
            read: item.read,
            edit,
            ceiling,
            instructions: item.instructions,
        };
        match mgr.save_link(here, input) {
            Ok(link) => {
                if here.is_some() {
                    report.links_updated += 1;
                } else {
                    report.links_created += 1;
                }
                ids.insert(item.key, link.id);
            }
            Err(e) => report.warnings.push(format!("vínculo {}: {e}", item.key)),
        }
    }
    Ok(ids)
}

/// O vínculo daqui tem o mesmo conteúdo que o do arquivo (fora o nome e os projetos), com a normalização do
/// `save_link` (pontas sem espaço).
fn same_link_body(here: &crate::bots::BotLink, item: &BundleLink) -> bool {
    let list = |v: &[String]| v.iter().map(|g| g.trim().to_owned()).collect::<Vec<_>>();
    here.role == item.role.trim()
        && here.instructions == item.instructions.trim()
        && list(&here.read) == list(&item.read)
        && here.edit == item.edit
        && here.ceiling == item.ceiling
}

/// Cria ou atualiza (pelo nome) os bots do pacote. Gatilho novo chega desligado; o que já existia aqui, com o mesmo
/// evento e ação, mantém o id (e o que a vigia já viu) e o liga/desliga daqui.
fn import_bots(
    mgr: &Manager,
    bots: Vec<BundleBot>,
    links: &HashMap<String, Uuid>,
    projects: &[Project],
    presets: &[crate::model::Preset],
    report: &mut ImportReport,
) -> Result<()> {
    if bots.is_empty() {
        return Ok(());
    }
    let here = mgr.bots()?;
    for item in bots {
        let owner = format!("bot {}", item.name);
        let existing = here.iter().find(|b| same_name(&b.name, &item.name));
        // Bot ligado aqui (não pausado, com gatilho ligado): o arquivo não troca missão, preset, vínculos nem casa.
        if let Some(b) = existing
            && !b.paused
            && b.triggers.iter().any(|t| t.enabled)
        {
            report.warnings.push(format!(
                "o bot {} está ativo aqui; desligue os gatilhos ou pause para importar por cima",
                b.name
            ));
            continue;
        }
        let preset_id = preset_by_name(presets, item.preset.as_deref(), &owner, report);
        let home_project = item.home_project.as_deref().and_then(|path| {
            let found = projects.iter().find(|p| p.path == path).map(|p| p.id);
            if found.is_none() {
                report.warnings.push(format!("{owner}: o projeto da casa {path} não está cadastrado aqui; ficou sem"));
            }
            found
        });
        let mut link_ids = Vec::new();
        for key in &item.links {
            match links.get(key) {
                Some(id) if !link_ids.contains(id) => link_ids.push(*id),
                Some(_) => {}
                None => report.warnings.push(format!("{owner}: o vínculo {key} não foi importado e ficou de fora")),
            }
        }
        let unknown = item.triggers.iter().filter(|t| t.action.is_none()).count();
        if unknown > 0 {
            report.warnings.push(format!("{owner}: {unknown} gatilho(s) com uma ação que esta versão não tem ficaram de fora"));
        }
        let mut used = HashSet::new();
        let mut switched_off = false;
        let triggers = item
            .triggers
            .iter()
            .filter_map(|t| t.action.map(|action| (t, action)))
            .map(|(t, action)| {
                let same = existing.and_then(|b| {
                    b.triggers.iter().find(|h| h.event == t.event && h.source == t.source && h.action == action && h.workflow == t.workflow && !used.contains(&h.id))
                });
                let (id, enabled) = match same {
                    Some(h) => {
                        used.insert(h.id);
                        (Some(h.id), h.enabled)
                    }
                    None => {
                        switched_off |= t.enabled;
                        (None, false)
                    }
                };
                BotTriggerInput { id, event: t.event, enabled: Some(enabled), action, prompt: t.prompt.clone(), source: t.source.clone(), workflow: t.workflow.clone() }
            })
            .collect();
        let mut avatar = item.avatar;
        if let Some(Avatar::Image { id }) = &avatar
            && mgr.avatar_file(*id).is_none()
        {
            avatar = None;
        }
        let input = BotInput {
            name: item.name.clone(),
            description: item.description,
            avatar,
            preset_id,
            instructions: item.instructions,
            home_project,
            triggers,
            // O bot daqui mantém o pausado daqui.
            paused: existing.is_none().then_some(item.paused),
            link_ids,
        };
        match mgr.save_bot(existing.map(|b| b.id), input) {
            Ok(_) => {
                if existing.is_some() {
                    report.bots_updated += 1;
                } else {
                    report.bots_created += 1;
                }
                if switched_off {
                    report.warnings.push(format!("{owner}: os gatilhos de PR chegaram desligados; ligue na tela do bot"));
                }
            }
            Err(e) => report.warnings.push(format!("{owner}: {e}")),
        }
    }
    Ok(())
}

/// Cria ou atualiza (pelo nome) os agendamentos do pacote. O novo chega desligado; o daqui mantém o liga/desliga.
fn import_schedules(
    mgr: &Manager,
    schedules: Vec<BundleSchedule>,
    projects: &[Project],
    presets: &[crate::model::Preset],
    report: &mut ImportReport,
) -> Result<()> {
    if schedules.is_empty() {
        return Ok(());
    }
    let bots = mgr.bots()?;
    let here = mgr.schedules()?;
    for item in schedules {
        let owner = format!("agendamento {}", item.name);
        let target = match item.target {
            BundleScheduleTarget::Bot { bot, prompt } => match bots.iter().find(|b| same_name(&b.name, &bot)) {
                Some(b) => ScheduleTarget::Bot { bot_id: b.id, prompt },
                None => {
                    report.warnings.push(format!("{owner}: o bot {bot} não existe aqui; ficou de fora"));
                    continue;
                }
            },
            BundleScheduleTarget::Task { project_path, preset, prompt } => {
                let Some(project) = projects.iter().find(|p| p.path == project_path) else {
                    report.warnings.push(format!("{owner}: o projeto {project_path} não está cadastrado aqui; ficou de fora"));
                    continue;
                };
                let preset_id = preset_by_name(presets, preset.as_deref(), &owner, report);
                ScheduleTarget::Task { project_id: project.id, preset_id, prompt }
            }
            BundleScheduleTarget::Workflow { project_path, workflow, inputs } => {
                let Some(project) = projects.iter().find(|p| p.path == project_path) else {
                    report.warnings.push(format!("{owner}: o projeto {project_path} não está cadastrado aqui; ficou de fora"));
                    continue;
                };
                if mgr.workflow_file(&workflow).is_err() {
                    report.warnings.push(format!("{owner}: o workflow {workflow} não existe aqui; crie-o antes de ligar"));
                }
                ScheduleTarget::Workflow { project_id: project.id, workflow, inputs }
            }
        };
        let current = here.iter().find(|s| same_name(&s.name, &item.name));
        // Ligado aqui, o agendamento já age: trocar o que ele roda ou quando ampliaria isso sem o usuário ligar
        // nada. Fica como está, com aviso, como o bot ativo.
        if let Some(current) = current.filter(|s| s.enabled && (s.target != target || s.recurrence != item.recurrence)) {
            report.warnings.push(format!(
                "o agendamento {} está ligado aqui; desligue para importar por cima",
                current.name
            ));
            continue;
        }
        let existing = current.map(|s| s.id);
        let input = ScheduleInput {
            name: item.name.clone(),
            enabled: existing.is_none().then_some(false),
            recurrence: item.recurrence,
            target,
            catch_up: Some(item.catch_up),
            skip_if_running: Some(item.skip_if_running),
        };
        match mgr.save_schedule(existing, input) {
            Ok(_) if existing.is_some() => report.schedules_updated += 1,
            Ok(_) => {
                report.schedules_created += 1;
                report.warnings.push(format!("{owner}: chegou desligado; ligue em Agendamentos"));
            }
            Err(e) => report.warnings.push(format!("{owner}: {e}")),
        }
    }
    Ok(())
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
        if let Some(path) = rule.project.as_deref().map(|p| crate::paths::trim_end(p.trim())).filter(|p| !p.is_empty()) {
            let known = projects.iter().any(|p| crate::paths::is_within(path, &p.path));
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
    let project = rule.project.map(|p| crate::paths::trim_end(p.trim()).to_owned()).filter(|p| !p.is_empty());
    if prompt_contains.is_none() && project.is_none() && rule.agent.is_none() {
        return Err("a regra precisa de pelo menos uma condição".into());
    }
    Ok(LabelRule { label, prompt_contains, project, agent: rule.agent })
}

/// Junta as preferências do pacote às daqui. A que não cabe ou não passa na conferência vira aviso.
fn import_preferences(mgr: &Manager, texts: Vec<String>, report: &mut ImportReport) -> Result<()> {
    let known = mgr.preferences()?;
    for text in texts.iter().filter(|text| !known.iter().any(|p| crate::preferences::same(&p.text, text))) {
        match mgr.add_preference(text, crate::preferences::PreferenceSource::User) {
            Ok(_) => report.preferences_added += 1,
            Err(ManagerError::Invalid(why)) => report.warnings.push(format!("a preferência “{}” ficou de fora: {why}", crate::redaction::clip(&crate::redaction::redact(text), 60))),
            Err(e) => return Err(e),
        }
    }
    Ok(())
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
