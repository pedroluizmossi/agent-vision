//! O `index.json` do catálogo (contrato 1), montado e assinado no repositório `agent-vision-store`.
//!
//! - **A assinatura vem antes da leitura** ([`Catalog::open`]): minisign, com qualquer uma das chaves públicas do app. São duas, a em
//!   uso e a de reserva, para uma chave perdida não deixar sem loja quem já instalou.
//! - **O número do catálogo só cresce** (`sequence`): quem guarda o último recusa um menor, para ninguém devolver um catálogo antigo sem
//!   as revogações de agora.
//! - **Campo novo não quebra app antigo.** O que esta versão não conhece no índice é ignorado, e um pacote que ela não entende fica fora
//!   da lista. Uma mudança que não caiba nisso sobe o `contract`.

use chrono::{DateTime, Utc};
use semver::{Version, VersionReq};
use serde::Deserialize;
use serde_json::Value;

use super::{Localized, PackageError, PackageItem, RevokedAction, valid_id};

/// O catálogo oficial. A assinatura fica ao lado, com `.minisig`.
pub const URL: &str = "https://pedroluizmossi.github.io/agent-vision-store/index.json";

/// As chaves públicas do catálogo, no formato do arquivo `.pub` do minisign. Vazia, a loja aparece como ainda não publicada e
/// ninguém consulta a rede. As privadas são do dono do repositório (`docs/publicacao.md`, no `agent-vision-store`).
pub const PUBLIC_KEYS: &[&str] = &[];

const CONTRACT: u64 = 1;
/// Maior índice aceito.
pub const MAX_INDEX_BYTES: usize = 8 << 20;
pub const MAX_SIGNATURE_BYTES: usize = 4 << 10;

#[derive(Debug, Clone)]
pub struct Catalog {
    pub sequence: u64,
    pub generated_at: DateTime<Utc>,
    pub packages: Vec<CatalogPackage>,
    pub revoked: Vec<Revoked>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogPackage {
    pub id: String,
    pub name: Localized,
    pub summary: Localized,
    pub author: String,
    pub license: String,
    latest: Version,
    versions: Vec<CatalogVersion>,
    #[serde(default, skip_deserializing)]
    pub items: Vec<PackageItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogVersion {
    pub version: Version,
    pub min_app: Version,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Revoked {
    pub id: String,
    pub versions: VersionReq,
    pub action: RevokedAction,
    pub reason: Localized,
}

impl CatalogPackage {
    /// A versão que se instala. O índice só descreve os itens dela.
    pub fn latest(&self) -> &CatalogVersion {
        self.versions.iter().find(|version| version.version == self.latest).expect("conferida na leitura")
    }

    fn read(value: &Value) -> Result<Self, String> {
        let mut package: Self = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
        let latest = package.versions.iter().find(|version| version.version == package.latest).ok_or("a versão atual não está na lista")?;
        if !valid_id(&package.id) || !crate::update::is_allowed_url(&latest.url) || latest.size > super::MAX_BYTES as u64 * 2 {
            return Err("id, endereço ou tamanho inválido".into());
        }
        if latest.sha256.len() != 64 || !latest.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err("SHA-256 inválido".into());
        }
        for item in value["items"].as_array().into_iter().flatten() {
            let mut item = item.clone();
            // O item sem nome próprio usa o do pacote.
            if let Some(fields) = item.as_object_mut()
                && !fields.contains_key("name")
            {
                fields.insert("name".into(), value["name"].clone());
            }
            let item: PackageItem = serde_json::from_value(item).map_err(|e| e.to_string())?;
            item.check()?;
            if package.items.iter().any(|other| other.id == item.id) {
                return Err(format!("item repetido: {}", item.id));
            }
            package.items.push(item);
        }
        if package.items.is_empty() { Err("pacote sem itens".into()) } else { Ok(package) }
    }
}

impl Catalog {
    /// Confere a assinatura e lê o índice.
    pub fn open(bytes: &[u8], signature: &str, keys: &[&str]) -> Result<Self, PackageError> {
        verify(bytes, signature, keys)?;
        Self::parse(bytes)
    }

    fn parse(bytes: &[u8]) -> Result<Self, PackageError> {
        #[derive(Deserialize)]
        struct Index {
            contract: u64,
            sequence: u64,
            generated_at: DateTime<Utc>,
            #[serde(default)]
            packages: Vec<Value>,
            #[serde(default)]
            revoked: Vec<Value>,
        }
        #[derive(Deserialize)]
        struct Contract {
            contract: u64,
        }
        let invalid = |e: serde_json::Error| PackageError::Invalid(format!("o catálogo não abre: {e}"));
        // Antes do resto: num contrato novo os outros campos podem ter mudado.
        if serde_json::from_slice::<Contract>(bytes).map_err(invalid)?.contract > CONTRACT {
            return Err(PackageError::Contract);
        }
        let index: Index = serde_json::from_slice(bytes).map_err(invalid)?;
        debug_assert!(index.contract <= CONTRACT);
        let packages = index
            .packages
            .iter()
            .filter_map(|value| {
                CatalogPackage::read(value).inspect_err(|why| tracing::info!("loja: {} fora da lista: {why}", value["id"].as_str().unwrap_or("?"))).ok()
            })
            .collect();
        // Uma revogação que esta versão não lê não pode sumir em silêncio.
        let revoked = index.revoked.into_iter().map(serde_json::from_value).collect::<Result<_, _>>().map_err(invalid)?;
        Ok(Self { sequence: index.sequence, generated_at: index.generated_at, packages, revoked })
    }

    pub fn package(&self, id: &str) -> Option<&CatalogPackage> {
        self.packages.iter().find(|package| package.id == id)
    }
}

fn verify(bytes: &[u8], signature: &str, keys: &[&str]) -> Result<(), PackageError> {
    let signature = minisign_verify::Signature::decode(signature).map_err(|e| PackageError::Signature(e.to_string()))?;
    let mut last = "nenhuma chave configurada".to_owned();
    for key in keys {
        // O arquivo `.pub` tem uma linha de comentário antes da chave; `AV_STORE_KEY` traz só a chave.
        let read = if key.trim().contains('\n') { minisign_verify::PublicKey::decode(key) } else { minisign_verify::PublicKey::from_base64(key.trim()) };
        let checked = read.and_then(|key| key.verify(bytes, &signature, false));
        match checked {
            Ok(()) => return Ok(()),
            Err(e) => last = e.to_string(),
        }
    }
    Err(PackageError::Signature(last))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::{InstalledPackage, revocation, store_packages};
    use super::*;

    const INDEX: &[u8] = include_bytes!("fixtures/index.json");
    const SIGNATURE: &str = include_str!("fixtures/index.json.minisig");
    const KEY: &str = include_str!("fixtures/teste.pub");
    const OTHER_KEY: &str = include_str!("fixtures/outra.pub");

    fn index() -> Value {
        serde_json::from_slice(INDEX).unwrap()
    }

    fn parse(value: &Value) -> Result<Catalog, PackageError> {
        Catalog::parse(&serde_json::to_vec(value).unwrap())
    }

    /// Um índice de verdade, montado e assinado pelo `agent-vision-store` com uma chave de teste.
    #[test]
    fn le_o_catalogo_assinado() {
        let catalog = Catalog::open(INDEX, SIGNATURE, &[KEY]).unwrap();
        assert_eq!(catalog.packages.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["desert-theme", "pines-theme", "snow-theme"]);
        let snow = catalog.package("snow-theme").unwrap();
        assert_eq!((snow.latest().version.to_string().as_str(), snow.items[0].name.pt.as_str()), ("1.0.0", "Neve"));
    }

    #[test]
    fn so_uma_das_chaves_do_app_abre_o_catalogo() {
        assert!(Catalog::open(INDEX, SIGNATURE, &[OTHER_KEY, KEY]).is_ok(), "a reserva também vale");
        for keys in [&[OTHER_KEY][..], &[]] {
            assert!(matches!(Catalog::open(INDEX, SIGNATURE, keys), Err(PackageError::Signature(_))));
        }
        let mut changed = INDEX.to_vec();
        let at = changed.iter().position(|b| *b == b'4').unwrap();
        changed[at] = b'5';
        assert!(matches!(Catalog::open(&changed, SIGNATURE, &[KEY]), Err(PackageError::Signature(_))));
        assert!(matches!(Catalog::open(INDEX, "nada", &[KEY]), Err(PackageError::Signature(_))));
    }

    #[test]
    fn campo_novo_passa_e_pacote_que_nao_entende_fica_fora() {
        let mut value = index();
        value["novidade"] = json!(1);
        value["packages"][0]["selo"] = json!("oficial");
        value["packages"][1]["items"][0]["type"] = json!("hologram");
        let ids: Vec<_> = parse(&value).unwrap().packages.into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["desert-theme", "snow-theme"]);
        value["contract"] = json!(2);
        assert!(matches!(parse(&value), Err(PackageError::Contract)));
    }

    #[test]
    fn pacote_estranho_nao_entra() {
        for (path, wrong) in [
            ("/packages/0/id", json!("../x")),
            ("/packages/0/latest", json!("9.0.0")),
            ("/packages/0/versions/0/url", json!("http://exemplo.com/a.tar.gz")),
            ("/packages/0/versions/0/sha256", json!("abc")),
            ("/packages/0/items/0/id", json!("a b")),
            ("/packages/0/items/0/colors/background/0", json!("red;} body{display:none")),
            ("/packages/0/items", json!([])),
        ] {
            let mut value = index();
            *value.pointer_mut(path).unwrap() = wrong;
            assert_eq!(parse(&value).unwrap().packages.len(), 2, "{path}");
        }
    }

    #[test]
    fn revogacao_desliga_a_versao_e_uma_ilegivel_para_tudo() {
        let mut value = index();
        let reason = json!({ "pt": "Teste", "en": "Test" });
        value["revoked"] = json!([
            { "id": "snow-theme", "versions": "<1.1.0", "action": "warn", "reason": reason },
            { "id": "snow-theme", "versions": "=1.0.0", "action": "disable", "reason": reason },
        ]);
        let catalog = parse(&value).unwrap();
        let version = |text: &str| Version::parse(text).unwrap();
        assert_eq!(revocation(&catalog.revoked, "snow-theme", &version("1.0.0")).unwrap().action, RevokedAction::Disable);
        assert_eq!(revocation(&catalog.revoked, "snow-theme", &version("1.0.1")).unwrap().action, RevokedAction::Warn);
        assert_eq!(revocation(&catalog.revoked, "snow-theme", &version("1.1.0")), None);
        let shown = store_packages(&catalog.packages, &catalog.revoked, &[], &version("9.0.0"));
        assert!(shown.iter().all(|p| p.id != "snow-theme"), "o que foi desligado sai da vitrine");
        value["revoked"][0]["versions"] = json!("qualquer");
        assert!(parse(&value).is_err());
    }

    #[test]
    fn a_vitrine_diz_o_que_da_para_instalar_e_atualizar() {
        let catalog = parse(&index()).unwrap();
        let version = |text: &str| Version::parse(text).unwrap();
        let mut old = InstalledPackage::new(catalog.package("snow-theme").unwrap(), Utc::now());
        let see = |installed: &[InstalledPackage], app: &str| {
            let shown = store_packages(&catalog.packages, &[], installed, &version(app)).into_iter().find(|p| p.id == "snow-theme").unwrap();
            (shown.needs_app, shown.installed, shown.update)
        };
        assert_eq!(see(&[], "0.41.0"), (None, None, false));
        assert_eq!(see(&[], "0.41.0-beta.3"), (None, None, false), "o beta da versão pedida serve");
        assert_eq!(see(&[], "0.40.0"), (Some("0.41.0".into()), None, false));
        assert_eq!(see(&[old.clone()], "0.41.0"), (None, Some("1.0.0".into()), false));
        old.version = "0.9.0".into();
        assert_eq!(see(&[old.clone()], "0.41.0"), (None, Some("0.9.0".into()), true));
        assert_eq!(see(&[old], "0.40.0"), (Some("0.41.0".into()), Some("0.9.0".into()), false), "não oferece o que não serve");
    }
}
