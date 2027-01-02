//! Pacotes da loja (ADR 0099): o que o catálogo descreve, o que está instalado e a conferência dos dois. A busca, o disco e as
//! rotas são do daemon (`av_daemon::packages`); aqui não há rede.
//!
//! - [`catalog`]: o `index.json` assinado do repositório `agent-vision-store`, com as versões e as revogadas.
//! - [`look`]: os tipos que só mudam a aparência (tema, visual do Mundo, mascote e ícone).
//! - [`plugin`]: o plugin, que executa código. Vem sozinho no pacote, vai para a pasta dos plugins e entra desligado (ADR 0100).
//! - [`showcase`]: a vitrine, que só informa: a página de cada pacote, as coleções e os destaques (ADR 0102).
//! - [`library`]: o servidor MCP, a skill, o preset e o workflow, que viram algo do usuário e ficam com quem já cuida deles (ADR 0101).
//!
//! # Regras
//!
//! - **Só vale o que a assinatura cobre.** O índice traz a descrição inteira de cada item, e o pacote só acrescenta imagens. O
//!   SHA-256 do pacote está no índice, então nada fora dele decide algo.
//! - **O tipo do item diz o que ele pode fazer, nunca o autor.** Um tipo desconhecido tira o pacote da lista, sem derrubar as outras.
//! - **Um pacote tem uma classe só** ([`Class`]): o que muda a aparência nunca viaja junto com o que instrui um agent ou executa algo, porque
//!   a loja pergunta coisas diferentes de cada um.
//! - **Um pacote de aparência só tem dado e imagem.** Cor é número, filtro é de uma lista fechada, e o tipo do arquivo sai dos bytes.

pub mod catalog;
pub mod library;
pub mod look;
pub mod plugin;
pub mod showcase;

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use semver::Version;
use serde::{Deserialize, Serialize};

use catalog::{CatalogPackage, Revoked};

/// Arquivos de um pacote.
pub const MAX_FILES: usize = 200;
/// Maior pacote aceito, descompactado.
pub const MAX_BYTES: usize = 20 << 20;

#[derive(Debug, thiserror::Error)]
pub enum PackageError {
    #[error("{0}")]
    Invalid(String),
    #[error("a assinatura do catálogo não confere: {0}")]
    Signature(String),
    #[error("este catálogo é de uma versão mais nova do agent-vision: atualize o app")]
    Contract,
}

/// Um texto nos dois idiomas do app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export, export_to = "core.ts")]
pub struct Localized {
    pub pt: String,
    pub en: String,
}

/// O idioma do que a loja escreve ao instalar: o nome de um preset, a descrição de um servidor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum Language {
    #[default]
    Pt,
    En,
}

impl Localized {
    pub fn get(&self, language: Language) -> &str {
        match language {
            Language::Pt => &self.pt,
            Language::En => &self.en,
        }
    }
}

/// O que um pacote traz.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PackageItem {
    /// Único no pacote. No app, um item é `<pacote>/<item>`.
    pub id: String,
    pub name: Localized,
    #[serde(flatten)]
    pub kind: ItemKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum ItemKind {
    /// As cores de [`look::COLORS`], cada uma com a do modo claro e a do escuro.
    Theme {
        colors: look::Colors,
        /// As cores do código ([`look::CODE`]). Sem elas, o código fica com as do app.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<look::Colors>,
        /// As 16 cores do terminal ([`look::TERMINAL`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terminal: Option<look::Colors>,
        /// O estilo que o tema sugere ([`look::STYLE`]). O app oferece, sem aplicar.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<BTreeMap<String, String>>,
    },
    /// Um visual do Mundo. `path` é a pasta das imagens no pacote.
    Skin {
        path: String,
        #[ts(type = "unknown")]
        spec: Box<look::SkinSpec>,
    },
    Mascot {
        path: String,
        #[ts(type = "unknown")]
        spec: look::MascotSpec,
    },
    /// O ícone do app: a imagem `art`, quadrada, na pasta `path`.
    Icon {
        path: String,
        art: String,
        /// O tema que combina com ele, pelo `id` no mesmo pacote. O app oferece, sem aplicar.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        theme: Option<String>,
    },
    /// Um plugin. O `id` do item é o dele, e `path` é a pasta dos arquivos dele no pacote.
    Plugin {
        path: String,
        asks: plugin::PluginAsks,
        #[serde(default)]
        offers: plugin::PluginOffers,
        /// O que precisa estar instalado no computador, em palavras.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        needs: Option<Localized>,
    },
    /// Um servidor MCP. O `id` do item é o nome da conexão.
    Connection {
        server: library::ServerSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        needs: Option<Localized>,
    },
    /// Uma skill. O `id` é o nome dela, `path`, a pasta no pacote, e `files`, os arquivos dentro dela.
    Skill { path: String, files: Vec<String> },
    Preset { preset: library::PresetSpec },
    /// Um workflow. `path` é o arquivo no pacote, e `access`, o maior acesso que algum passo pede.
    Workflow { path: String, access: crate::Autonomy },
}

/// O que um item pode fazer, e por isso o que a loja pergunta antes de instalar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Só muda a aparência.
    Look,
    /// Instrui os agents.
    Guide,
    /// Liga o app a um servidor MCP.
    Connection,
    /// Executa código.
    Plugin,
}

impl ItemKind {
    pub fn class(&self) -> Class {
        match self {
            Self::Theme { .. } | Self::Skin { .. } | Self::Mascot { .. } | Self::Icon { .. } => Class::Look,
            Self::Skill { .. } | Self::Preset { .. } | Self::Workflow { .. } => Class::Guide,
            Self::Connection { .. } => Class::Connection,
            Self::Plugin { .. } => Class::Plugin,
        }
    }
}

impl PackageItem {
    fn check(&self) -> Result<(), String> {
        if !valid_id(&self.id) {
            return Err("item sem um id válido".into());
        }
        match &self.kind {
            ItemKind::Theme { colors, code, terminal, style } => look::check_theme(colors, code.as_ref(), terminal.as_ref(), style.as_ref()),
            ItemKind::Skin { path, spec } => folder(path).and_then(|()| spec.check()),
            ItemKind::Mascot { path, spec } => folder(path).and_then(|()| spec.check()),
            ItemKind::Icon { path, art, .. } => folder(path).and_then(|()| look::art(art)),
            ItemKind::Plugin { path, .. } if path.is_empty() => Err("falta a pasta do plugin".into()),
            ItemKind::Plugin { path, asks, offers, .. } => folder(path).and_then(|()| asks.check()).and_then(|()| offers.check()),
            ItemKind::Connection { server, .. } => server.check(&self.id),
            ItemKind::Skill { path, files } => folder(path).and_then(|()| library::check_skill(&self.id, files)),
            ItemKind::Preset { preset } => preset.check(&self.name),
            ItemKind::Workflow { path, .. } => library::check_workflow(path),
        }
        .map_err(|why| format!("{}: {why}", self.id))
    }

    /// As imagens que o item usa, pelo caminho no pacote. Os arquivos dos outros tipos não passam por aqui.
    pub fn files(&self) -> Vec<String> {
        match &self.kind {
            ItemKind::Skin { path, spec } => spec.arts().into_iter().map(|art| join(path, art)).collect(),
            ItemKind::Mascot { path, spec } => vec![join(path, &spec.art)],
            ItemKind::Icon { path, art, .. } => vec![join(path, art)],
            _ => Vec::new(),
        }
    }
}

/// Confere os itens de um pacote: uma classe só, e o plugin e o servidor MCP vêm sozinhos.
fn check_items(items: &[PackageItem]) -> Result<(), String> {
    let Some(class) = class_of(items) else { return Err("pacote sem itens".into()) };
    if items.iter().any(|item| item.kind.class() != class) {
        return Err("o pacote mistura itens de classes diferentes".into());
    }
    if items.len() > 1 && matches!(class, Class::Plugin | Class::Connection) || items.len() > library::MAX_ITEMS {
        return Err("itens demais: um plugin ou um servidor MCP vem sozinho no pacote".into());
    }
    items.iter().try_for_each(PackageItem::check)?;
    let has = |id: &String| items.iter().any(|item| item.id == *id && matches!(item.kind, ItemKind::Skill { .. }));
    for item in items {
        if let ItemKind::Preset { preset } = &item.kind
            && let Some(missing) = preset.skills.iter().find(|id| !has(id))
        {
            return Err(format!("{}: a skill {missing} não está no pacote", item.id));
        }
        if let ItemKind::Icon { theme: Some(theme), .. } = &item.kind
            && !items.iter().any(|other| other.id == *theme && matches!(other.kind, ItemKind::Theme { .. }))
        {
            return Err(format!("{}: o tema {theme} não está no pacote", item.id));
        }
    }
    Ok(())
}

/// A classe do pacote. `None` sem itens.
pub fn class_of(items: &[PackageItem]) -> Option<Class> {
    items.first().map(|item| item.kind.class())
}

/// O plugin que o pacote traz.
pub fn plugin_of(items: &[PackageItem]) -> Option<&PackageItem> {
    items.iter().find(|item| matches!(item.kind, ItemKind::Plugin { .. }))
}

fn join(folder: &str, file: &str) -> String {
    if folder.is_empty() { file.to_owned() } else { format!("{folder}/{file}") }
}

/// Uma linha de texto, sem caractere de controle e até um tamanho.
fn line(text: &str, most: usize) -> bool {
    !text.is_empty() && text.chars().count() <= most && !text.chars().any(char::is_control)
}

fn folder(path: &str) -> Result<(), String> {
    if path.is_empty() || safe_path(path) { Ok(()) } else { Err(format!("pasta inválida: {path}")) }
}

/// Um pacote instalado: a cópia do que o catálogo dizia dele, gravada ao lado das imagens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct InstalledPackage {
    pub id: String,
    pub version: String,
    /// O SHA-256 do pacote de onde ele veio. Vazio num plugin que veio com o app, antes de a loja o entregar.
    pub sha256: String,
    pub name: Localized,
    pub summary: Localized,
    pub author: String,
    pub license: String,
    pub items: Vec<PackageItem>,
    pub installed_at: DateTime<Utc>,
    /// O que o catálogo diz desta versão agora. Nunca gravado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked: Option<Revocation>,
    /// Só de plugin: o resumo da pasta dele como a loja a deixou.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// Só de plugin: a pasta não está mais como a loja a deixou, e por isso ela não o atualiza. Nunca gravado.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub modified: bool,
    /// Servidor MCP, skill, preset e workflow: o que a loja criou aqui.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub placed: Vec<Placed>,
    /// Os itens de `placed` cujo texto a pessoa mudou. Nunca gravado.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edited: Vec<String>,
}

/// Um item que virou algo do usuário.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Placed {
    /// O `id` do item no pacote.
    pub item: String,
    /// O nome da conexão, da skill ou do workflow, ou o id do preset.
    pub target: String,
    /// O resumo do texto como a loja o deixou.
    pub hash: String,
}

/// O que instalar ou atualizar um pacote faz aqui, para a pessoa ler antes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PackagePlan {
    pub id: String,
    pub version: String,
    pub items: Vec<PlannedItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PlannedItem {
    pub id: String,
    /// O nome que ele tem, ou vai ter, aqui. Um nome já usado ganha um número.
    pub target: String,
    pub change: PlannedChange,
    /// O que a pessoa fez com ele. Só troca se ela pedir (`PackageInstall::replace`).
    pub mine: Option<Mine>,
    /// Os textos, com o que está aqui e o que a loja traz.
    pub files: Vec<PlannedFile>,
    /// Uma conexão que já fala com o mesmo servidor.
    pub twin: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum PlannedChange {
    Create,
    Update,
    /// A loja não mudou nada nele.
    Same,
    /// Não vem mais no pacote.
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum Mine {
    Edited,
    /// Ela o apagou.
    Gone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PlannedFile {
    /// O arquivo da skill. Vazio nos outros, que têm um texto só.
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

impl InstalledPackage {
    pub fn new(package: &CatalogPackage, installed_at: DateTime<Utc>) -> Self {
        let CatalogPackage { id, name, summary, author, license, items, .. } = package.clone();
        let latest = package.latest();
        Self { id, version: latest.version.to_string(), sha256: latest.sha256.clone(), name, summary, author, license, items, installed_at, revoked: None, digest: None, modified: false, placed: Vec::new(), edited: Vec::new() }
    }

    /// Relido do disco, o registro passa pelas mesmas conferências do catálogo.
    pub fn check(&self) -> Result<(), String> {
        if !valid_id(&self.id) || Version::parse(&self.version).is_err() {
            return Err("registro inválido".into());
        }
        check_items(&self.items)
    }
}

/// Por que uma versão não deve mais ser usada.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Revocation {
    pub action: RevokedAction,
    pub reason: Localized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum RevokedAction {
    /// O app deixa de usar o pacote.
    Disable,
    Warn,
}

/// O que `GET /api/store` devolve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct StoreView {
    pub state: StoreState,
    pub packages: Vec<StorePackage>,
    /// Só com pacotes de `packages`. Falta na resposta de um daemon anterior à vitrine, que o `av` mais novo também lê.
    #[serde(default)]
    pub collections: Vec<showcase::Collection>,
    /// O primeiro é o maior.
    #[serde(default)]
    pub featured: Vec<showcase::Featured>,
    /// Quando o catálogo em uso foi publicado.
    pub generated_at: Option<DateTime<Utc>>,
    pub checked_at: Option<DateTime<Utc>>,
    /// Por que a última busca falhou. O catálogo anterior continua valendo.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum StoreState {
    Ready,
    /// `AV_STORE_URL=0`.
    Off,
    /// O app ainda não traz a chave pública do catálogo.
    Unpublished,
}

/// Um pacote do catálogo, visto por este app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct StorePackage {
    pub id: String,
    pub version: String,
    pub sha256: String,
    #[ts(type = "number")]
    pub size: u64,
    pub name: Localized,
    pub summary: Localized,
    pub author: String,
    pub license: String,
    pub items: Vec<PackageItem>,
    /// A versão do agent-vision que ele pede, quando esta não serve.
    pub needs_app: Option<String>,
    /// A versão instalada aqui.
    pub installed: Option<String>,
    /// Há uma versão maior que a instalada, ela serve neste app e a loja pode trocar a daqui.
    pub update: bool,
    pub page: Option<showcase::PackagePage>,
}

/// Qual pacote o usuário viu ao clicar. Se o catálogo mudou desde então, o daemon recusa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export, export_to = "core.ts")]
pub struct PackageRef {
    pub id: String,
    pub sha256: String,
}

/// Instalar um pacote, ou atualizar o que está aqui.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export, export_to = "core.ts")]
pub struct PackageInstall {
    pub id: String,
    pub sha256: String,
    /// O idioma do que a loja escreve aqui.
    #[serde(default)]
    pub language: Language,
    /// Os itens que a pessoa mudou ou apagou e quer como a loja os traz.
    #[serde(default)]
    pub replace: Vec<String>,
}

impl PackageInstall {
    pub fn package(&self) -> PackageRef {
        PackageRef { id: self.id.clone(), sha256: self.sha256.clone() }
    }
}

/// O que o app precisa para usar um pacote, instalado ou só em prévia.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PackageContent {
    pub id: String,
    pub version: String,
    pub items: Vec<PackageItem>,
    /// As imagens, pelo caminho no pacote.
    pub files: BTreeMap<String, PackageFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct PackageFile {
    pub mime: String,
    /// Em base64.
    pub data: String,
}

/// Os pacotes do catálogo como este app os vê. `app` é a versão dele.
pub fn store_packages(packages: &[CatalogPackage], revoked: &[Revoked], installed: &[InstalledPackage], app: &Version) -> Vec<StorePackage> {
    let mut out = Vec::new();
    for package in packages {
        let latest = package.latest();
        if revocation(revoked, &package.id, &latest.version).is_some_and(|found| found.action == RevokedAction::Disable) {
            continue;
        }
        let have = installed.iter().find(|have| have.id == package.id);
        let here = have.map(|have| have.version.clone());
        // Um beta da versão pedida já traz o que o pacote usa.
        let serves = (app.major, app.minor, app.patch) >= (latest.min_app.major, latest.min_app.minor, latest.min_app.patch);
        out.push(StorePackage {
            id: package.id.clone(),
            version: latest.version.to_string(),
            sha256: latest.sha256.clone(),
            size: latest.size,
            name: package.name.clone(),
            summary: package.summary.clone(),
            author: package.author.clone(),
            license: package.license.clone(),
            items: package.items.clone(),
            needs_app: (!serves).then(|| latest.min_app.to_string()),
            update: serves && !have.is_some_and(|have| have.modified) && here.as_deref().and_then(|here| Version::parse(here).ok()).is_some_and(|here| here < latest.version),
            page: package.page.clone(),
            installed: here,
        });
    }
    out
}

/// O que o catálogo diz de uma versão que não deve mais ser usada. Desligar ganha de avisar.
pub fn revocation(revoked: &[Revoked], id: &str, version: &Version) -> Option<Revocation> {
    let mut found: Vec<_> = revoked.iter().filter(|entry| entry.id == id && entry.versions.matches(version)).collect();
    found.sort_by_key(|entry| entry.action != RevokedAction::Disable);
    found.first().map(|entry| Revocation { action: entry.action, reason: entry.reason.clone() })
}

/// Minúsculas, números e hífens, começando por letra, até 40.
pub fn valid_id(id: &str) -> bool {
    id.len() <= 40
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.split('-').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// Um caminho relativo dentro do pacote: partes com letras sem acento, números, `.`, `_` e `-`, sem começar por ponto.
pub fn safe_path(path: &str) -> bool {
    path.len() <= 90
        && path.split('/').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        })
}

/// Confere as imagens de um pacote contra os itens dele e devolve só as que algum item usa, com o tipo pelos bytes.
pub fn images(items: &[PackageItem], files: &BTreeMap<String, Vec<u8>>) -> Result<BTreeMap<String, &'static str>, PackageError> {
    let mut out = BTreeMap::new();
    for path in items.iter().flat_map(PackageItem::files) {
        let bytes = files.get(&path).ok_or_else(|| PackageError::Invalid(format!("falta a imagem {path}")))?;
        // O SVG da loja só aparece como fundo de CSS com URL `blob:`, onde o navegador não roda script nem busca nada.
        let mime = crate::images::mime(bytes, crate::images::Svg::Accept).ok_or_else(|| PackageError::Invalid(format!("{path} não é uma imagem")))?;
        out.insert(path, mime);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_e_caminhos() {
        for good in ["snow-theme", "a", "a1-b2"] {
            assert!(valid_id(good), "{good}");
        }
        for bad in ["", "Snow", "1a", "a--b", "a-", "a/b", "ação", &"a".repeat(41)] {
            assert!(!valid_id(bad), "{bad}");
        }
        for good in ["skin/a.png", "a", "_x/y-z.svg"] {
            assert!(safe_path(good), "{good}");
        }
        for bad in ["", "/a", "a//b", "../a", "a/../b", ".a", "a/.b", "a\\b", "a b", "c:x"] {
            assert!(!safe_path(bad), "{bad}");
        }
    }

    #[test]
    fn o_icone_so_aponta_um_tema_do_mesmo_pacote() {
        let name = serde_json::json!({ "pt": "Origami", "en": "Origami" });
        let icon = |art: &str, theme: Option<&str>| -> PackageItem {
            serde_json::from_value(serde_json::json!({ "id": "owl", "name": name, "type": "icon", "path": "", "art": art, "theme": theme })).unwrap()
        };
        let colors: BTreeMap<_, _> = look::COLORS.iter().map(|color| (*color, ["oklch(0.9 0.01 180)", "oklch(0.2 0.01 180)"])).collect();
        let theme: PackageItem = serde_json::from_value(serde_json::json!({ "id": "origami", "name": name, "type": "theme", "colors": colors })).unwrap();
        check_items(&[icon("owl.svg", None)]).unwrap();
        check_items(&[theme, icon("owl.svg", Some("origami"))]).unwrap();
        assert!(check_items(&[icon("owl.svg", Some("origami"))]).unwrap_err().contains("não está no pacote"));
        assert!(check_items(&[icon("../owl.svg", None)]).is_err());
        assert_eq!(icon("owl.svg", None).files(), ["owl.svg"]);
    }

    #[test]
    fn a_imagem_vale_pelos_bytes_e_o_que_ninguem_usa_fica_fora() {
        let item: PackageItem = serde_json::from_value(serde_json::json!({
            "id": "axo", "name": { "pt": "Axo", "en": "Axo" }, "type": "mascot", "path": "",
            "spec": { "art": "axo.png", "size": [10, 10], "moods": ["resting"] },
        }))
        .unwrap();
        item.check().unwrap();
        let png = b"\x89PNG\r\n\x1a\n....".to_vec();
        let mut files = BTreeMap::from([("axo.png".to_owned(), png), ("LICENSE".to_owned(), b"MIT".to_vec())]);
        assert_eq!(images(std::slice::from_ref(&item), &files).unwrap(), BTreeMap::from([("axo.png".to_owned(), "image/png")]));
        files.insert("axo.png".into(), b"<html>".to_vec());
        assert!(images(std::slice::from_ref(&item), &files).unwrap_err().to_string().contains("não é uma imagem"));
        files.remove("axo.png");
        assert!(images(&[item], &files).unwrap_err().to_string().contains("falta a imagem"));
    }
}
