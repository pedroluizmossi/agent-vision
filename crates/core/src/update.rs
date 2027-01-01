//! Versão nova do agent-vision (ADR 0062): o manifesto da release, qual pacote serve para quem pergunta e a assinatura dele.
//! Quem busca é o daemon (`av-daemon::update`), a CLI (`av update`) e o app (`src-tauri/src/update.rs`); aqui não há rede.
//!
//! # Regras
//!
//! - **O manifesto não é confiável**: ele vem por HTTPS, mas não é assinado. O que decide é a assinatura do pacote
//!   ([`verify`]), feita com a chave de [`PUBLIC_KEY`], que cobre também a **versão** e o **nome do arquivo**. Sem isso, um
//!   manifesto trocado poderia oferecer uma versão antiga, com assinatura boa, como se fosse nova.
//! - O endereço das notas é montado aqui, a partir da versão já validada, e nunca vem do manifesto.
//! - **As notas são texto de fora** ([`parse_releases`]): rascunho, pré-lançamento e tag que não é uma versão ficam de fora, e
//!   cada texto tem teto. Elas só informam; não decidem o que é instalado.
//! - Nada é instalado sem o usuário pedir.
//! - **O canal** ([`UpdateChannel`], ADR 0078) só escolhe de qual endereço vem o manifesto; `AV_UPDATE_URL` ganha dele. A escolha é
//!   um arquivo ao lado do banco (`av_daemon::update`), que o daemon, a CLI e o app leem.

use std::collections::BTreeMap;

use base64::Engine;
use semver::Version;
use serde::{Deserialize, Serialize};

/// A chave pública das releases, no formato do Tauri (o arquivo do minisign em base64). O app usa a mesma, em
/// `tauri.conf.json`, e um teste confere. A privada fica só nos segredos do workflow de release.
pub const PUBLIC_KEY: &str = include_str!("update.pub");

/// O manifesto da release mais recente.
const MANIFEST_URL: &str = "https://github.com/pedroluizmossi/agent-vision/releases/latest/download/latest.json";
/// O manifesto do canal beta: a maior versão publicada, beta ou estável.
const BETA_MANIFEST_URL: &str = "https://github.com/pedroluizmossi/agent-vision/releases/download/beta/latest.json";
/// Os arquivos de cada release, também o manifesto dela.
const DOWNLOAD_URL: &str = "https://github.com/pedroluizmossi/agent-vision/releases/download/v";
const RELEASES_URL: &str = "https://github.com/pedroluizmossi/agent-vision/releases/tag/v";

/// As releases mais recentes, com as notas de cada uma.
const NOTES_URL: &str = "https://api.github.com/repos/pedroluizmossi/agent-vision/releases?per_page=30";

/// Maior lista de releases aceita: ela traz também os arquivos de cada uma.
pub const MAX_RELEASES_BYTES: usize = 8 << 20;
/// Maior texto de notas guardado de uma versão.
const MAX_NOTES_BYTES: usize = 64 << 10;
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

/// Quais versões são oferecidas.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum UpdateChannel {
    #[default]
    Stable,
    /// Também as versões de teste, antes da estável.
    Beta,
}

impl UpdateChannel {
    /// O beta é compilado para Linux e Windows x86_64 (`beta.yml`).
    pub const BETA_SUPPORTED: bool = cfg!(all(any(target_os = "linux", windows), target_arch = "x86_64"));

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }

    /// O texto do arquivo. O que não se reconhece, e o beta num sistema sem ele, é a estável.
    pub fn from_file(text: &str) -> Self {
        if Self::BETA_SUPPORTED && text.trim() == Self::Beta.as_str() { Self::Beta } else { Self::Stable }
    }
}

/// O que `GET` e `PUT /api/update/channel` devolvem.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UpdateChannelInfo {
    /// O canal escolhido.
    pub channel: UpdateChannel,
    /// `AV_UPDATE_URL` está definida e ganha da escolha.
    pub locked: bool,
    /// Este sistema tem versões beta.
    pub beta_supported: bool,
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

/// As notas de uma versão publicada.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ReleaseNotes {
    pub version: String,
    pub published_at: Option<chrono::DateTime<chrono::Utc>>,
    /// A página da release.
    pub url: String,
    /// As notas, em Markdown.
    pub notes: String,
}

/// O que `GET /api/update/releases` devolve.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ReleaseList {
    /// Falso com `AV_UPDATE_URL=0`: ninguém consulta o GitHub.
    pub enabled: bool,
    /// Da mais nova para a mais antiga.
    pub releases: Vec<ReleaseNotes>,
    /// Por que a última consulta não deu certo. As notas lidas antes continuam em `releases`.
    pub error: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("a lista de versões é inválida: {0}")]
    Releases(String),
    #[error("o manifesto da versão nova é inválido: {0}")]
    Manifest(String),
    #[error("a versão {0} não tem um pacote para este sistema")]
    NoPackage(String),
    #[error("a assinatura do pacote não confere: {0}")]
    Signature(String),
}

/// O `AV_UPDATE_URL` do ambiente; `None` sem ele ou vazio.
pub fn url_override() -> Option<String> {
    std::env::var("AV_UPDATE_URL").ok().map(|url| url.trim().to_owned()).filter(|url| !url.is_empty())
}

/// De onde sai o manifesto: `AV_UPDATE_URL`, ou o do canal no GitHub. `None` com `0`.
pub fn manifest_url(channel: UpdateChannel) -> Option<String> {
    manifest_url_from(url_override().as_deref(), channel)
}

/// Como [`manifest_url`], com o valor do [`url_override`] já lido.
pub fn manifest_url_from(url_override: Option<&str>, channel: UpdateChannel) -> Option<String> {
    match (url_override, channel) {
        (Some("0"), _) => None,
        (Some(url), _) => Some(url.to_owned()),
        (None, UpdateChannel::Stable) => Some(MANIFEST_URL.to_owned()),
        (None, UpdateChannel::Beta) => Some(BETA_MANIFEST_URL.to_owned()),
    }
}

/// O manifesto da release `version`, e não o da mais recente: é de onde sai o `av` da mesma versão do daemon (ADR 0119). `AV_UPDATE_URL`
/// ganha, e `0` desliga.
pub fn own_manifest_url(url_override: Option<&str>, version: &str) -> Option<String> {
    match url_override {
        Some("0") => None,
        Some(url) => Some(url.to_owned()),
        None => Some(format!("{DOWNLOAD_URL}{version}/latest.json")),
    }
}

/// De onde saem as notas. `None` com `AV_UPDATE_URL=0`; um espelho do manifesto não muda este endereço.
pub fn releases_url() -> Option<String> {
    (url_override().as_deref() != Some("0")).then(|| NOTES_URL.to_owned())
}

/// As releases publicadas, da mais nova para a mais antiga, a partir da resposta da API do GitHub.
pub fn parse_releases(bytes: &[u8]) -> Result<Vec<ReleaseNotes>, UpdateError> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        prerelease: bool,
        published_at: Option<chrono::DateTime<chrono::Utc>>,
        body: Option<String>,
    }
    let list: Vec<Release> = serde_json::from_slice(bytes).map_err(|e| UpdateError::Releases(e.to_string()))?;
    let mut found: Vec<(Version, Release)> = list
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| Some((Version::parse(r.tag_name.strip_prefix('v')?).ok()?, r)))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(found
        .into_iter()
        .map(|(version, r)| {
            let mut notes = r.body.unwrap_or_default().replace('\r', "");
            notes.truncate(notes.floor_char_boundary(MAX_NOTES_BYTES));
            ReleaseNotes { url: format!("{RELEASES_URL}{version}"), version: version.to_string(), published_at: r.published_at, notes }
        })
        .collect())
}

/// Só HTTPS, menos numa máquina local (testes e espelhos locais).
pub fn is_allowed_url(url: &str) -> bool {
    let local = |host: &str| ["127.0.0.1", "localhost", "[::1]"].iter().any(|l| host == *l || host.strip_prefix(l).and_then(|r| r.strip_prefix(':')).is_some_and(|port| port.bytes().all(|b| b.is_ascii_digit())));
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

/// `version` é mais nova que `than`? Uma que não dá para ler não é.
pub fn is_newer(version: &str, than: &str) -> bool {
    Version::parse(version).ok().zip(Version::parse(than).ok()).is_some_and(|(version, than)| version > than)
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
    fn canal_beta_segue_ate_a_estavel_e_nao_alcanca_quem_esta_nela() {
        let manifest = |version: &str| Manifest::parse(format!(r#"{{"version":"{version}","platforms":{{}}}}"#).as_bytes()).unwrap();
        // Quem segue o canal: entra, recebe os betas seguintes (10 depois de 9) e depois a estável.
        assert!(manifest("0.34.2-beta.9").is_newer_than("0.34.1"));
        assert!(manifest("0.34.2-beta.10").is_newer_than("0.34.2-beta.9"));
        assert!(manifest("0.34.2").is_newer_than("0.34.2-beta.10") && manifest("0.35.0").is_newer_than("0.34.2-beta.10"));
        // Nada volta: nem para um beta antigo, nem da estável para um beta dela, nem do beta para a estável anterior.
        assert!(!manifest("0.34.2-beta.9").is_newer_than("0.34.2-beta.10"));
        assert!(!manifest("0.34.2-beta.10").is_newer_than("0.34.2") && !manifest("0.34.1").is_newer_than("0.34.2-beta.1"));
        // Na estável, o endereço é o da última release, que no GitHub nunca é um pré-lançamento.
        assert!(manifest_url_from(None, UpdateChannel::Stable).unwrap().contains("/releases/latest/download/"));
        assert!(manifest_url_from(None, UpdateChannel::Beta).unwrap().ends_with("/releases/download/beta/latest.json"));
        assert!(manifest("0.34.2-beta.9").notes_url().ends_with("/releases/tag/v0.34.2-beta.9"));
    }

    #[test]
    fn canal_do_arquivo_na_duvida_e_a_estavel() {
        for text in ["", "stable\n", "Beta", "https://exemplo.com", "beta x"] {
            assert_eq!(UpdateChannel::from_file(text), UpdateChannel::Stable, "{text}");
        }
        assert_eq!(UpdateChannel::from_file("beta\n") == UpdateChannel::Beta, UpdateChannel::BETA_SUPPORTED);
    }

    #[test]
    fn notas_so_das_versoes_publicadas_da_mais_nova_para_a_mais_antiga() {
        let long = "é".repeat(MAX_NOTES_BYTES);
        let body = serde_json::json!([
            { "tag_name": "v0.9.0", "published_at": "2026-12-01T10:00:00Z", "body": "antiga\r\nlinha" },
            { "tag_name": "v0.10.0", "published_at": null, "body": long, "html_url": "https://exemplo.com/falso" },
            { "tag_name": "v0.11.0", "draft": true, "body": "rascunho" },
            { "tag_name": "v0.12.0-beta.1", "prerelease": true, "body": "beta" },
            { "tag_name": "beta", "prerelease": true, "body": "o canal" },
            { "tag_name": "../../x", "body": "tag estranha" },
            { "tag_name": "v0.8.0", "body": null },
        ]);
        let list = parse_releases(body.to_string().as_bytes()).unwrap();
        assert_eq!(list.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(), ["0.10.0", "0.9.0", "0.8.0"]);
        assert!(list[0].notes.len() <= MAX_NOTES_BYTES && list[0].url.ends_with("/releases/tag/v0.10.0") && !list[0].url.contains("exemplo"));
        assert_eq!((list[1].notes.as_str(), list[2].notes.as_str()), ("antiga\nlinha", ""));
        assert!(parse_releases(b"{}").is_err());
    }

    #[test]
    fn endereco_vem_do_ambiente_e_so_vale_https_fora_da_maquina() {
        // A variável ganha do canal.
        for channel in [UpdateChannel::Stable, UpdateChannel::Beta] {
            assert_eq!(manifest_url_from(Some("0"), channel), None);
            assert_eq!(manifest_url_from(Some("https://espelho/latest.json"), channel).as_deref(), Some("https://espelho/latest.json"));
        }
        assert!(own_manifest_url(None, "1.2.3").unwrap().ends_with("/releases/download/v1.2.3/latest.json"));
        assert_eq!(own_manifest_url(Some("0"), "1.2.3"), None);
        assert_eq!(own_manifest_url(Some("https://espelho/latest.json"), "1.2.3").as_deref(), Some("https://espelho/latest.json"));
        assert!(is_allowed_url("https://github.com/x") && is_allowed_url("http://127.0.0.1:8000/a") && is_allowed_url("http://localhost/a"));
        assert!(!is_allowed_url("http://exemplo.com/a") && !is_allowed_url("http://127.0.0.1.exemplo.com/a") && !is_allowed_url("file:///etc/passwd"));
        assert!(!is_allowed_url("http://localhost@exemplo.com/a") && !is_allowed_url("http://localhost:80@exemplo.com/a"));
    }
}
