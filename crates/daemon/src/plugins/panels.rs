//! Blocos de dados, sem código, URLs de ação, HTML ou chamadas arbitrárias.
//! Uma interação volta ao mesmo plugin, ação e tarefa após nova autorização.
use super::extensions::valid_id;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Block {
    Markdown {
        text: String,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Chart {
        label: String,
        points: Vec<Point>,
    },
    Progress {
        label: String,
        value: u32,
        max: u32,
    },
    Tabs {
        id: String,
        label: String,
        value: String,
        options: Vec<Tab>,
    },
    Search {
        id: String,
        label: String,
        #[serde(default)]
        value: String,
    },
    Compose {
        id: String,
        prompt: String,
        #[serde(default)]
        delegate: bool,
    },
    Delegate {
        id: String,
        prompt: String,
        project: Option<uuid::Uuid>,
    },
    Form {
        #[serde(default)]
        inline: bool,
        id: String,
        label: String,
        inputs: Vec<Input>,
    },
    List {
        group: Option<String>,
        tone: Option<Tone>,
        id: String,
        items: Vec<Row>,
        #[serde(default)]
        menu: Vec<Choice>,
    },
    Button {
        id: String,
        label: String,
    },
    McpApp {
        uri: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<u32>,
        #[serde(default)]
        full_bleed: bool,
    },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Tab {
    #[serde(skip_serializing_if = "Option::is_none")]
    tone: Option<Tone>,
    id: String,
    label: String,
    count: Option<u32>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Tone {
    Info,
    Accent,
    Danger,
    Warning,
    Success,
    Muted,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Point {
    label: String,
    value: f64,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    id: String,
    label: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    task: Option<uuid::Uuid>,
    project: Option<uuid::Uuid>,
    id: String,
    label: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    checked: Option<bool>,
}

#[derive(Deserialize, Serialize, Default)]
#[serde(rename_all = "snake_case")]
enum Kind {
    #[default]
    Text,
    Textarea,
    Time,
    Project,
    Task,
    Date,
    Select,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Input {
    #[serde(default)]
    kind: Kind,
    #[serde(default)]
    value: String,
    #[serde(default)]
    options: Vec<Choice>,
    id: String,
    label: String,
    #[serde(default)]
    required: bool,
}

/// Teto do HTML de um recurso `ui://`, de um plugin ou de uma conexão.
pub(crate) const MAX_UI_BYTES: usize = 16 * 1024 * 1024;

pub(crate) fn valid_ui_uri(uri: &str) -> bool {
    let Some(rest) = uri.strip_prefix("ui://") else {
        return false;
    };
    !rest.is_empty()
        && uri.len() <= 512
        && !uri.chars().any(|c| c.is_control() || c.is_whitespace())
        && !rest.contains("..")
}

fn label(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 128 && !s.chars().any(char::is_control)
}
fn choices(items: &[Choice], max: usize) -> bool {
    let mut ids = HashSet::new();
    items.len() <= max
        && items
            .iter()
            .all(|i| valid_id(&i.id) && ids.insert(&i.id) && label(&i.label))
}

impl Input {
    fn valid(&self) -> bool {
        match self.kind {
            Kind::Text => self.options.is_empty() && self.value.chars().count() <= 1024,
            Kind::Textarea => self.options.is_empty() && self.value.len() <= 4096,
            Kind::Time => {
                self.options.is_empty()
                    && (self.value.is_empty()
                        || (self.value.len() == 5
                            && chrono::NaiveTime::parse_from_str(&self.value, "%H:%M").is_ok()))
            }
            Kind::Project | Kind::Task => {
                self.options.is_empty()
                    && (self.value.is_empty() || self.value.parse::<uuid::Uuid>().is_ok())
            }
            Kind::Date => {
                self.options.is_empty()
                    && (self.value.is_empty()
                        || (self.value.len() == 10
                            && chrono::NaiveDate::parse_from_str(&self.value, "%Y-%m-%d").is_ok()))
            }
            Kind::Select => {
                !self.options.is_empty()
                    && choices(&self.options, 32)
                    && (self.value.is_empty() || self.options.iter().any(|o| o.id == self.value))
            }
        }
    }
}

fn valid(b: &Block) -> bool {
    match b {
        Block::Markdown { text } => text.len() <= 16384,
        Block::Table { columns, rows } => {
            (1..=12).contains(&columns.len())
                && columns.iter().all(|c| label(c))
                && rows.len() <= 100
                && rows
                    .iter()
                    .all(|r| r.len() == columns.len() && r.iter().all(|s| s.len() <= 512))
        }
        Block::Chart { label: l, points } => {
            label(l)
                && (1..=50).contains(&points.len())
                && points
                    .iter()
                    .all(|p| label(&p.label) && p.value.is_finite() && p.value >= 0.0)
        }
        Block::Progress {
            label: l,
            value,
            max,
        } => label(l) && *max > 0 && value <= max,
        Block::Tabs {
            id,
            label: l,
            options,
            value,
        } => {
            let mut ids = HashSet::new();
            valid_id(id)
                && label(l)
                && (1..=12).contains(&options.len())
                && options.iter().any(|o| o.id == *value)
                && options
                    .iter()
                    .all(|o| valid_id(&o.id) && ids.insert(&o.id) && label(&o.label))
        }
        Block::Search {
            id,
            label: l,
            value,
        } => valid_id(id) && label(l) && value.len() <= 1024,
        Block::Compose { id, prompt, .. } | Block::Delegate { id, prompt, .. } => {
            valid_id(id) && !prompt.trim().is_empty() && prompt.len() <= 8192
        }
        Block::Form {
            inline,
            id,
            label: l,
            inputs,
        } => {
            let mut ids = HashSet::new();
            valid_id(id)
                && label(l)
                && (1..=16).contains(&inputs.len())
                && (!inline || (inputs.len() == 1 && matches!(inputs[0].kind, Kind::Text)))
                && inputs
                    .iter()
                    .all(|i| valid_id(&i.id) && ids.insert(&i.id) && label(&i.label) && i.valid())
        }
        Block::List {
            id,
            items,
            menu,
            group,
            ..
        } => {
            let mut ids = HashSet::new();
            valid_id(id)
                && group.as_ref().is_none_or(|s| label(s))
                && items.len() <= 100
                && choices(menu, 12)
                && items.iter().all(|row| {
                    valid_id(&row.id)
                        && ids.insert(&row.id)
                        && label(&row.label)
                        && row.detail.len() <= 512
                })
        }
        Block::Button { id, label: l } => valid_id(id) && label(l),
        Block::McpApp {
            uri,
            title,
            height,
            ..
        } => {
            valid_ui_uri(uri)
                && title.as_ref().is_none_or(|t| label(t))
                && height.is_none_or(|h| (120..=2400).contains(&h))
        }
    }
}

/// Os blocos que cabem nos tetos, na ordem.
fn within_limits(value: &Value) -> impl Iterator<Item = &Value> {
    let mut size = 0;
    value.as_array().into_iter().flatten().take(24).take_while(move |v| {
        size += v.to_string().len();
        size <= 65536
    })
}

fn accepted(value: &Value) -> Option<Block> {
    serde_json::from_value::<Block>(value.clone()).ok().filter(valid)
}

/// O que [`blocks`] deixa de fora, para o log do plugin: sem isto, o autor só veria a tela vazia. `None`: nada.
pub fn rejected(value: &Value) -> Option<String> {
    let kept = within_limits(value).count();
    let extra = value.as_array().map_or(0, Vec::len) - kept;
    let mut out: Vec<String> = within_limits(value)
        .enumerate()
        .filter(|(_, v)| accepted(v).is_none())
        .map(|(at, v)| format!("{}º ({})", at + 1, super::logs_safe(v["type"].as_str().unwrap_or("sem `type`"))))
        .collect();
    if extra > 0 {
        out.push(format!("{extra} além de 24 blocos ou de 64 KiB"));
    }
    (!out.is_empty()).then(|| out.join(", "))
}

pub fn blocks(value: &Value) -> Option<Value> {
    let blocks: Vec<_> = within_limits(value).filter_map(accepted).collect();
    if blocks.is_empty() {
        None
    } else {
        serde_json::to_value(blocks).ok()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interaction {
    id: String,
    #[serde(default)]
    values: BTreeMap<String, String>,
}
impl Interaction {
    pub fn valid(&self) -> bool {
        valid_id(&self.id)
            && self.values.len() <= 16
            && self
                .values
                .iter()
                .all(|(key, value)| valid_id(key) && value.len() <= 4096)
    }
}

#[test]
fn filtra_blocos_externos_e_recusa_acoes_arbitrarias() {
    use serde_json::json;
    let data = json!([{"type":"button","id":"ok","label":"OK","url":"file:///x"},
        {"type":"table","columns":["a"],"rows":[["a","b"]]},
        {"type":"form","id":"f","label":"OK","inputs":[{"id":"a","label":"A"},{"id":"a","label":"B"}]},
        {"type":"chart","label":"Uso","points":[{"label":"a","value":12.0}]}]);
    assert_eq!(blocks(&data), Some(json!([data[3]])));
    assert_eq!(rejected(&data).unwrap(), "1º (button), 2º (table), 3º (form)");
    assert_eq!((rejected(&json!([data[3]])), rejected(&Value::Null)), (None, None));
    assert!(rejected(&json!(vec![data[3].clone(); 26])).unwrap().starts_with("2 além"));
    assert!(
        !serde_json::from_value::<Interaction>(json!({"id":"../x"}))
            .unwrap()
            .valid()
    );
}

#[test]
fn valida_listas_datas_e_seletores() {
    use serde_json::json;
    let values = json!([
        {"type":"list","id":"l","items":[{"id":"a","label":"A","checked":false}],"menu":[{"id":"open","label":"Abrir"}]},
        {"type":"form","id":"f","label":"Enviar","inputs":[{"id":"day","kind":"date","value":"2026-02-28","label":"Dia"},
          {"id":"level","kind":"select","label":"Nível","options":[{"id":"a","label":"A"}],"value":"a"}]},
        {"type":"form","id":"f","label":"Enviar","inputs":[{"id":"day","kind":"date","value":"2026-02-30","label":"Dia"}]},
        {"type":"list","id":"l","items":[{"id":"a","label":"A"},{"id":"a","label":"B"}]}
    ]);
    let filtered = blocks(&values).unwrap();
    assert_eq!(filtered.as_array().unwrap().len(), 2);
    assert_eq!(filtered[0]["items"][0]["checked"], false);
    assert_eq!(filtered[1]["inputs"][1]["value"], "a");
}

#[test]
fn valida_controles_de_painel_e_recusa_navegacao_arbitraria() {
    use serde_json::json;
    let data = json!([
        {"type":"progress","label":"A","value":2,"max":1},
        {"type":"tabs","id":"abc","label":"A","value":"bb","options":[{"id":"aa","label":"A"}]},
        {"type":"delegate","id":"abc","prompt":"A","project":"../b"},
        {"type":"list","id":"a","items":[{"id":"a","label":"A","task":"file:///etc"}]},
        {"type":"form","id":"a","label":"A","inputs":[{"id":"a","label":"A","kind":"time","value":"25:01"}]},
        {"type":"progress","label":"A","value":2,"max":3},
        {"type":"tabs","id":"abc","label":"A","value":"aa","options":[{"id":"aa","label":"A","count":0,"tone":"info"}]},
        {"type":"delegate","id":"abc","prompt":"A"},
        {"type":"search","id":"abc","label":"A"},
        {"type":"form","id":"a","label":"A","inputs":[{"id":"a","label":"A","kind":"textarea","value":"A\nB"}]}
    ]);
    let result = blocks(&data).unwrap();
    assert_eq!(result.as_array().unwrap().len(), 5);
    assert_eq!(result[0]["max"], 3);
    assert_eq!(result[1]["options"][0]["tone"], "info");
}

use super::extensions::Location;

/// O alvo é só um identificador para o plugin. Nunca abre o arquivo ou a sessão.
#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum MenuResource {
    File { path: String },
    Session { agent: av_core::model::AgentKind, id: String },
}

#[derive(Deserialize)]
pub(crate) struct ActionInput {
    pub task_id: Option<uuid::Uuid>,
    pub project_id: Option<uuid::Uuid>,
    #[serde(default)]
    pub screen: bool,
    pub interaction: Option<Interaction>,
    pub surface: Option<Location>,
    pub resource: Option<MenuResource>,
}

impl ActionInput {
    pub fn location(&self) -> Result<Location, String> {
        use Location::*;
        let context = (&self.surface, self.screen, self.task_id, self.project_id);
        if let Some(resource) = &self.resource {
            return match (context, resource) {
                ((Some(File), false, Some(_), None) | (Some(File), false, None, Some(_)), MenuResource::File { path })
                    if relative_path(path) => Ok(File),
                ((Some(Session), false, None, Some(_)), MenuResource::Session { id, .. })
                    if !id.is_empty() && id.len() <= 512 && !id.chars().any(char::is_control) => Ok(Session),
                _ => Err("recurso de menu inválido".into()),
            };
        }
        match context {
            (Some(Project), false, None, Some(_)) => Ok(Project),
            (None, false, None, None) => Ok(Palette),
            (None, false, Some(_), None) => Ok(Task),
            (None, true, None, None) => Ok(Screen),
            (Some(Dashboard), true, None, None) => Ok(Dashboard),
            (Some(Chat), true, None, _) | (Some(Chat), true, Some(_), None) => Ok(Chat),
            (Some(Message), false, Some(_), None) if self.interaction.is_some() => Ok(Message),
            _ => Err("contexto de ação inválido".into()),
        }
    }
}

/// Caminho relativo à pasta, com `/`. O `:` é válido no nome de um arquivo, menos como unidade (`C:`) no começo.
fn relative_path(path: &str) -> bool {
    let drive = matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    path.len() <= 4096 && !drive && !path.chars().any(char::is_control) && !path.contains('\\')
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

#[test]
fn contexto_nao_permite_trocar_o_projeto_da_conversa() {
    use serde_json::json;
    let id = uuid::Uuid::new_v4();
    let location = |v| serde_json::from_value::<ActionInput>(v).unwrap().location();
    assert_eq!(location(json!({"screen":true})), Ok(Location::Screen));
    assert_eq!(location(json!({"screen":true,"surface":"chat","task_id":id})), Ok(Location::Chat));
    assert!(location(json!({"screen":true,"surface":"chat","task_id":id,"project_id":id})).is_err());
    assert!(location(json!({"surface":"message","task_id":id})).is_err());
    assert!(location(json!({"surface":"dashboard","screen":true,"task_id":id})).is_err());
}

#[test]
fn contexto_de_menu_exige_um_unico_alvo_compativel() {
    use serde_json::json;
    let id = uuid::Uuid::new_v4();
    let location = |v| serde_json::from_value::<ActionInput>(v).unwrap().location();
    assert_eq!(location(json!({"surface":"project","project_id":id})), Ok(Location::Project));
    let mut file = json!({"surface":"file","task_id":id,"resource":{"kind":"file","path":"src/main.rs"}});
    assert_eq!(location(file.clone()), Ok(Location::File));
    file["project_id"] = json!(id);
    assert!(location(file.clone()).is_err());
    file["task_id"] = json!(null);
    assert_eq!(location(file.clone()), Ok(Location::File));
    for path in ["../a", "/a", "C:/a", "c:a", "a\\b", "a/./b", "a//b", ""] {
        file["resource"]["path"] = json!(path);
        assert!(location(file.clone()).is_err());
    }
    for path in ["docs/12:30.md", "ab:c", "src/x:y/z.rs"] {
        file["resource"]["path"] = json!(path);
        assert_eq!(location(file.clone()), Ok(Location::File));
    }
    let mut session = json!({"surface":"session","project_id":id,"resource":{"kind":"session","agent":"codex","id":"abc"}});
    assert_eq!(location(session.clone()), Ok(Location::Session));
    session["surface"] = json!("project");
    assert!(location(session).is_err());
}
