//! Versão nova do agent-vision (ADR 0062): o manifesto da release, qual pacote serve para quem pergunta e a assinatura dele.
//! Quem busca é o daemon (`av-daemon::update`), a CLI (`av update`) e o app (`src-tauri/src/update.rs`); aqui não há rede.
//!
//! # Regras
//!
//! - **O manifesto não é confiável**: ele vem por HTTPS, mas não é assinado. O que decide é a assinatura do pacote
//!   ([`verify`]), feita com a chave de [`PUBLIC_KEY`], que cobre também a **versão** e o **nome do arquivo**. Sem isso, um
//!   manifesto trocado poderia oferecer uma versão antiga, com assinatura boa, como se fosse nova.
//! - O endereço das notas é montado aqui, a partir da versão já validada, e nunca vem do manifesto.
//! - Nada é instalado sem o usuário pedir.

use std::collections::BTreeMap;

use base64::Engine;
use semver::Version;
use serde::{Deserialize, Serialize};

/// A chave pública das releases, no formato do Tauri (o arquivo do minisign em base64). O app usa a mesma, em
/// `tauri.conf.json`, e um teste confere. A privada fica só nos segredos do workflow de release.
pub const PUBLIC_KEY: &str = include_str!("update.pub");

/// O manifesto da release mais recente.
const MANIFEST_URL: &str = "https://github.com/pedroluizmossi/agent-vision/releases/latest/download/latest.json";
const RELEASES_URL: &str = "https://github.com/pedroluizmossi/agent-vision/releases/tag/v";

/// Maior manifesto aceito.
pub const MAX_MANIFEST_BYTES: usize = 1 << 20;
/// Maior pacote da CLI aceito.
pub const MAX_PACKAGE_BYTES: usize = 200 << 20;

/// O `latest.json`, no formato que o atualizador do Tauri lê.
#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub version: Version,
    /// Um pacote por plataforma: `linux-x86_64-deb`, `windows-x86_64-nsis`, `cli-linux-x86_64`...
    pub platforms: BTreeMap<String, Package>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Package {
    pub url: String,
    /// O arquivo `.sig` do `tauri signer`: a assinatura do minisign em base64.
    pub signature: String,
}

/// O que `GET /api/update` devolve.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UpdateStatus {
    /// Falso com `AV_UPDATE_URL=0`: ninguém procura versão nova.
    pub enabled: bool,
    /// A versão deste daemon.
    pub current: String,
    /// A versão mais recente publicada; nula se ainda não deu para saber.
    pub latest: Option<String>,
    /// `latest` é mais nova que `current`.
    pub available: bool,
    /// As notas de `latest`.
    pub notes_url: Option<String>,
    pub checked_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Por que a última consulta não deu certo.
    pub error: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("o manifesto da versão nova é inválido: {0}")]
    Manifest(String),
    #[error("a versão {0} não tem um pacote para este sistema")]
    NoPackage(String),
    #[error("a assinatura do pacote não confere: {0}")]
    Signature(String),
}

/// De onde sai o manifesto: `AV_UPDATE_URL`, ou o da release no GitHub. `None` com `0`.
pub fn manifest_url() -> Option<String> {
    manifest_url_from(std::env::var("AV_UPDATE_URL").ok())
}

fn manifest_url_from(var: Option<String>) -> Option<String> {
    match var.as_deref().map(str::trim) {
        None | Some("") => Some(MANIFEST_URL.to_owned()),
        Some("0") => None,
        Some(url) => Some(url.to_owned()),
    }
}

/// Só HTTPS, menos numa máquina local (testes e espelhos locais).
pub fn is_allowed_url(url: &str) -> bool {
    let local = |host: &str| ["127.0.0.1", "localhost", "[::1]"].iter().any(|l| host == *l || host.strip_prefix(l).is_some_and(|r| r.starts_with(':')));
    match url.split_once("://") {
        Some(("https", rest)) => !rest.is_empty(),
        Some(("http", rest)) => rest.split('/').next().is_some_and(local),
        _ => false,
    }
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, UpdateError> {
        serde_json::from_slice(bytes).map_err(|e| UpdateError::Manifest(e.to_string()))
    }

    /// O pacote da CLI para este sistema.
    pub fn cli_package(&self) -> Result<&Package, UpdateError> {
        self.platforms
            .get(&format!("cli-{}-{}", std::env::consts::OS, std::env::consts::ARCH))
            .ok_or_else(|| UpdateError::NoPackage(self.version.to_string()))
    }

    /// Mais nova que `current`. Uma versão que não dá para ler conta como atual: não se oferece nada.
    pub fn is_newer_than(&self, current: &str) -> bool {
        Version::parse(current).is_ok_and(|current| self.version > current)
    }

    pub fn notes_url(&self) -> String {
        format!("{RELEASES_URL}{}", self.version)
    }
}

/// Confere que `bytes` é o arquivo assinado para `version`, com um nome que começa por `file_prefix`.
pub fn verify(bytes: &[u8], signature: &str, version: &Version, file_prefix: &str) -> Result<(), UpdateError> {
    verify_with(PUBLIC_KEY, bytes, signature, version, file_prefix)
}

fn verify_with(key: &str, bytes: &[u8], signature: &str, version: &Version, file_prefix: &str) -> Result<(), UpdateError> {
    let bad = |reason: String| UpdateError::Signature(reason);
    let text = |encoded: &str| -> Result<String, UpdateError> {
        let raw = base64::engine::general_purpose::STANDARD.decode(encoded.trim()).map_err(|e| bad(e.to_string()))?;
        String::from_utf8(raw).map_err(|e| bad(e.to_string()))
    };
    let key = minisign_verify::PublicKey::decode(&text(key)?).map_err(|e| bad(e.to_string()))?;
    let signature = minisign_verify::Signature::decode(&text(signature)?).map_err(|e| bad(e.to_string()))?;
    key.verify(bytes, &signature, true).map_err(|e| bad(e.to_string()))?;
    // Só depois de conferir: a assinatura cobre este comentário (`timestamp:…\tfile:…\tversion:…`).
    let field = |name: &str| signature.trusted_comment().split('\t').find_map(|part| part.trim().strip_prefix(name)?.strip_prefix(':'));
    match field("version").map(|v| v.trim_start_matches('v')) {
        Some(signed) if Version::parse(signed).is_ok_and(|signed| signed == *version) => {}
        Some(signed) => return Err(bad(format!("ele foi assinado para a versão {signed}, e não {version}"))),
        None => return Err(bad("ela não diz a versão".into())),
    }
    match field("file") {
        Some(file) if file.starts_with(file_prefix) => Ok(()),
        file => Err(bad(format!("é de outro arquivo ({})", file.unwrap_or("sem nome")))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uma chave só dos testes, e o arquivo `av-v1.2.3-teste.tar.gz` assinado por ela com o `tauri signer`.
    const KEY: &str = include_str!("fixtures/update/test.pub");
    const SIGNATURE: &str = include_str!("fixtures/update/av-v1.2.3-teste.tar.gz.sig");
    const FILE: &[u8] = b"pacote de teste\n";

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn so_passa_o_arquivo_certo_na_versao_certa() {
        let ok = |bytes: &[u8], v: &str, prefix: &str| verify_with(KEY, bytes, SIGNATURE, &version(v), prefix);
        ok(FILE, "1.2.3", "av-v1.2.3-").unwrap();
        assert!(ok(b"outro conteudo\n", "1.2.3", "av-v1.2.3-").is_err(), "conteúdo trocado");
        let old = ok(FILE, "9.9.9", "av-v").unwrap_err().to_string();
        assert!(old.contains("1.2.3") && old.contains("9.9.9"), "versão antiga oferecida como nova: {old}");
        assert!(ok(FILE, "1.2.3", "agent-vision_").is_err(), "o pacote de outra coisa");
        assert!(verify(FILE, SIGNATURE, &version("1.2.3"), "av-").is_err(), "assinado por outra chave");
        assert!(verify_with(KEY, FILE, "lixo", &version("1.2.3"), "av-").is_err());
    }

    #[test]
    fn o_app_confere_com_a_mesma_chave_e_exige_a_versao_assinada() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../../../app/src-tauri/tauri.conf.json")).unwrap();
        let updater = &conf["plugins"]["updater"];
        assert_eq!(updater["pubkey"], PUBLIC_KEY.trim());
        assert_eq!(updater["requireSignedVersion"], true);
        assert_eq!(updater["endpoints"], serde_json::json!([MANIFEST_URL]));
        for insecure in ["dangerousInsecureTransportProtocol", "dangerousAcceptInvalidCerts", "dangerousAcceptInvalidHostnames", "allowDowngrades"] {
            assert!(updater[insecure].is_null(), "{insecure}");
        }
    }

    #[test]
    fn manifesto_diz_se_ha_versao_nova() {
        let manifest = Manifest::parse(br#"{"version":"0.28.0","notes":"","pub_date":"2026-12-24T00:00:00Z","platforms":{"linux-x86_64-deb":{"url":"https://x/a.deb","signature":"s"}}}"#).unwrap();
        assert!(manifest.is_newer_than("0.27.0"));
        assert!(!manifest.is_newer_than("0.28.0") && !manifest.is_newer_than("0.29.0") && !manifest.is_newer_than("lixo"));
        assert!(manifest.notes_url().ends_with("/releases/tag/v0.28.0"));
        assert!(matches!(manifest.cli_package(), Err(UpdateError::NoPackage(_))));
        assert!(Manifest::parse(br#"{"version":"../../x","platforms":{}}"#).is_err());
    }

    #[test]
    fn endereco_vem_do_ambiente_e_so_vale_https_fora_da_maquina() {
        assert_eq!(manifest_url_from(None).as_deref(), Some(MANIFEST_URL));
        assert_eq!(manifest_url_from(Some(" ".into())).as_deref(), Some(MANIFEST_URL));
        assert_eq!(manifest_url_from(Some("0".into())), None);
        assert_eq!(manifest_url_from(Some("https://espelho/latest.json".into())).as_deref(), Some("https://espelho/latest.json"));
        assert!(is_allowed_url("https://github.com/x") && is_allowed_url("http://127.0.0.1:8000/a") && is_allowed_url("http://localhost/a"));
        assert!(!is_allowed_url("http://exemplo.com/a") && !is_allowed_url("http://127.0.0.1.exemplo.com/a") && !is_allowed_url("file:///etc/passwd"));
        assert!(!is_allowed_url("http://localhost@exemplo.com/a"));
    }
}
