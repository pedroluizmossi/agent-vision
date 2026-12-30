//! Pacotes da loja (ADR 0099): o que o catálogo descreve, o que está instalado e a conferência dos dois. A busca, o disco e as
//! rotas são do daemon (`av_daemon::packages`); aqui não há rede.
//!
//! - [`catalog`]: o `index.json` assinado do repositório `agent-vision-store`, com as versões e as revogadas.
//! - [`look`]: os tipos que só mudam a aparência (tema, visual do Mundo e mascote), a única classe que existe hoje.
//!
//! # Regras
//!
//! - **Só vale o que a assinatura cobre.** O índice traz a descrição inteira de cada item, e o pacote só acrescenta imagens. O
//!   SHA-256 do pacote está no índice, então nada fora dele decide algo.
//! - **O tipo do item diz o que ele pode fazer, nunca o autor.** Um tipo desconhecido tira o pacote da lista, sem derrubar as outras.
//! - **Um pacote de aparência só tem dado e imagem.** Cor é número, filtro é de uma lista fechada, e o tipo do arquivo sai dos bytes.

pub mod catalog;
pub mod look;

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
    Theme { colors: BTreeMap<String, [String; 2]> },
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
}

impl PackageItem {
    fn check(&self) -> Result<(), String> {
        if !valid_id(&self.id) {
            return Err("item sem um id válido".into());
        }
        match &self.kind {
            ItemKind::Theme { colors } => look::check_theme(colors),
            ItemKind::Skin { path, spec } => folder(path).and_then(|()| spec.check()),
            ItemKind::Mascot { path, spec } => folder(path).and_then(|()| spec.check()),
        }
        .map_err(|why| format!("{}: {why}", self.id))
    }

    /// As imagens que o item usa, pelo caminho no pacote.
    pub fn files(&self) -> Vec<String> {
        match &self.kind {
            ItemKind::Theme { .. } => Vec::new(),
            ItemKind::Skin { path, spec } => spec.arts().into_iter().map(|art| join(path, art)).collect(),
            ItemKind::Mascot { path, spec } => vec![join(path, &spec.art)],
        }
    }
}

fn join(folder: &str, file: &str) -> String {
    if folder.is_empty() { file.to_owned() } else { format!("{folder}/{file}") }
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
    /// O SHA-256 do pacote de onde ele veio.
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
}

impl InstalledPackage {
    pub fn new(package: &CatalogPackage, installed_at: DateTime<Utc>) -> Self {
        let CatalogPackage { id, name, summary, author, license, items, .. } = package.clone();
        let latest = package.latest();
        Self { id, version: latest.version.to_string(), sha256: latest.sha256.clone(), name, summary, author, license, items, installed_at, revoked: None }
    }

    /// Relido do disco, o registro passa pelas mesmas conferências do catálogo.
    pub fn check(&self) -> Result<(), String> {
        if !valid_id(&self.id) || Version::parse(&self.version).is_err() || self.items.is_empty() {
            return Err("registro inválido".into());
        }
        self.items.iter().try_for_each(PackageItem::check)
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
    /// Há uma versão maior que a instalada, e ela serve neste app.
    pub update: bool,
}

/// Qual pacote o usuário viu ao clicar. Se o catálogo mudou desde então, o daemon recusa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export, export_to = "core.ts")]
pub struct PackageRef {
    pub id: String,
    pub sha256: String,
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
        let here = installed.iter().find(|have| have.id == package.id).map(|have| have.version.clone());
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
            update: serves && here.as_deref().and_then(|here| Version::parse(here).ok()).is_some_and(|here| here < latest.version),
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
