//! Os pedidos `speech/*` do contrato: transformar a fala de um ditado em texto (ADR 0117).
//!
//! - **O áudio é um só para todos**: PCM de 16 bits, mono, 16 kHz. Quem transcreve no fim recebe a gravação inteira num WAV,
//!   por referência ([`super::Files`]); quem acompanha a fala (`streaming`) recebe também cada pedaço.
//! - **Só `speech/finish` é obrigatório**, e a resposta dele é a que vale.
//! - **O texto que volta é dado**: sem caracteres de controle e com teto de tamanho.

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Capability, Files, Providers, project_value};
use crate::integrations::{IntegrationError, ProjectRef, ProviderId};

pub const SAMPLE_RATE: u32 = 16_000;
/// Um segundo de áudio, em bytes.
pub const SECOND: usize = SAMPLE_RATE as usize * 2;
/// O maior ditado. Num WAV dá 19 MB, abaixo dos 25 MB que os serviços de transcrição costumam aceitar.
pub const MAX_BYTES: usize = 10 * 60 * SECOND;
/// O maior pedaço num pedido: em base64, longe do 1 MiB de uma mensagem.
pub const MAX_CHUNK: usize = 10 * SECOND;
const MAX_TEXT: usize = 50_000;
const MAX_WORDS: usize = 200;
const MAX_WORD: usize = 100;
const MAX_BRANCH: usize = 200;

/// Um modelo que o usuário pode escolher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(deny_unknown_fields)]
pub struct SpeechModel {
    pub id: String,
    pub label: String,
}

/// O reconhecimento de fala do provedor (`[provides.speech]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default, deny_unknown_fields)]
pub struct SpeechFeatures {
    /// Atende `speech/start`, `speech/audio` e `speech/cancel`: o texto aparece enquanto o usuário fala.
    pub streaming: bool,
    /// Vazio: o provedor tem um só, e decide qual.
    pub models: Vec<SpeechModel>,
}

/// O que o app pede ao começar um ditado.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpeechRequest {
    pub provider: ProviderId,
    #[serde(default)]
    pub model: Option<String>,
    /// `pt`, `en`... `None`: o provedor descobre.
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub project: Option<Uuid>,
    #[serde(default)]
    pub branch: Option<String>,
    /// Termos que costumam aparecer na fala.
    #[serde(default)]
    pub words: Vec<String>,
}

/// Um ditado em andamento num provedor.
pub struct Session<'a> {
    providers: &'a Providers,
    provider: ProviderId,
    pub streaming: bool,
    /// O que vai em todo pedido de abrir e de fechar.
    params: Value,
}

impl<'a> Session<'a> {
    /// Confere o pedido e, se o provedor acompanha a fala, avisa que ela começou.
    pub async fn start(providers: &'a Providers, request: SpeechRequest, project: Option<&ProjectRef>) -> Result<Self, IntegrationError> {
        let invalid = |why: &str| IntegrationError::Invalid(why.to_owned());
        let id = request.provider;
        let info = providers.get(&id).ok_or_else(|| IntegrationError::NotConfigured(id.to_string()))?;
        if !info.enabled {
            return Err(IntegrationError::Off(info.label, info.plugin));
        }
        if !info.capabilities.contains(&Capability::Speech) {
            return Err(IntegrationError::Unsupported(info.label));
        }
        if !providers.host().is_some_and(|host| host.serves(&id, project.and_then(|p| p.id))) {
            return Err(IntegrationError::Invalid(format!("{} não está liberado neste projeto", info.label)));
        }
        let model = request.model.filter(|model| !model.is_empty());
        if model.as_ref().is_some_and(|model| !info.speech.models.iter().any(|m| m.id == *model)) {
            return Err(IntegrationError::Invalid(format!("{} não oferece mais o modelo escolhido", info.label)));
        }
        let tag = |tag: &String| (2..=16).contains(&tag.len()) && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if !request.language.as_ref().is_none_or(tag) {
            return Err(invalid("idioma inválido"));
        }
        let words: Vec<String> = request.words.iter().filter_map(|word| line(word, MAX_WORD)).take(MAX_WORDS).collect();
        let session = Self {
            providers,
            provider: id,
            streaming: info.speech.streaming,
            params: json!({
                "session": Uuid::new_v4(),
                "model": model,
                "language": request.language,
                "sample_rate": SAMPLE_RATE,
                "project": project.map(|p| project_value(p, None)),
                "branch": request.branch.and_then(|branch| line(&branch, MAX_BRANCH)),
                "words": words,
            }),
        };
        if session.streaming {
            session.call("speech/start", session.params.clone()).await?;
        }
        Ok(session)
    }

    /// Manda um pedaço e devolve o texto reconhecido até aqui, se o provedor já tem um.
    pub async fn audio(&self, pcm: &[u8]) -> Result<Option<String>, IntegrationError> {
        let audio = base64::engine::general_purpose::STANDARD.encode(pcm);
        let reply = self.call("speech/audio", self.short(json!({ "audio": audio }))).await?;
        Ok(reply["text"].as_str().map(text))
    }

    /// Fecha o ditado e devolve o texto inteiro.
    pub async fn finish(&self, pcm: &[u8]) -> Result<String, IntegrationError> {
        let host = self.providers.host().ok_or_else(|| IntegrationError::NotConfigured(self.provider.to_string()))?;
        let mut files = Files::new(host, self.provider.clone());
        let mut params = self.params.clone();
        params["file"] = json!(files.put(wav(pcm)));
        params["seconds"] = json!(pcm.len() as f64 / SECOND as f64);
        let reply = self.call("speech/finish", params).await?;
        reply["text"].as_str().map(text).ok_or_else(|| IntegrationError::Service("o provedor respondeu sem o texto do ditado".into()))
    }

    /// O usuário desistiu. A falha não muda nada para ele.
    pub async fn cancel(&self) {
        if self.streaming {
            let _ = self.call("speech/cancel", self.short(json!({}))).await;
        }
    }

    /// Um pedido no meio da sessão. O projeto vai junto: é ele que escolhe a configuração.
    fn short(&self, mut params: Value) -> Value {
        params["session"] = self.params["session"].clone();
        params["project"] = self.params["project"].clone();
        params
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, IntegrationError> {
        self.providers.call(&self.provider, Capability::Speech, method, params).await
    }
}

fn line(value: &str, max: usize) -> Option<String> {
    let value: String = value.trim().chars().filter(|c| !c.is_control()).take(max).collect();
    (!value.is_empty()).then_some(value)
}

fn text(value: &str) -> String {
    let clean: String = value.chars().map(|c| if c.is_control() && c != '\n' { ' ' } else { c }).take(MAX_TEXT).collect();
    clean.trim().to_owned()
}

/// O PCM com o cabeçalho de um WAV.
fn wav(pcm: &[u8]) -> Vec<u8> {
    let size = pcm.len() as u32;
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + size).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    // PCM, um canal.
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::super::{ItemFeatures, ModelFeatures, ProviderHost, ProviderInfo, PullFeatures, Reply, UrlRules};
    use super::*;

    /// Um provedor que anota os pedidos e os arquivos que recebeu.
    #[derive(Default)]
    struct Host {
        list: Arc<Vec<ProviderInfo>>,
        calls: Mutex<Vec<(String, Value)>>,
        files: Mutex<Vec<Option<Vec<u8>>>>,
    }

    impl ProviderHost for Host {
        fn providers(&self) -> Arc<Vec<ProviderInfo>> {
            self.list.clone()
        }
        fn serves(&self, _: &ProviderId, project: Option<Uuid>) -> bool {
            project != Some(Uuid::nil())
        }
        fn call<'a>(&'a self, _: &'a ProviderId, method: &'a str, params: Value) -> Reply<'a> {
            self.calls.lock().unwrap().push((method.to_owned(), params));
            Box::pin(async move {
                Ok(match method {
                    "speech/audio" => json!({ "text": "abra o" }),
                    "speech/finish" => json!({ "text": " abra o \u{1b}[31mCargo.toml\n" }),
                    _ => json!({}),
                })
            })
        }
        fn put_file(&self, _: &ProviderId, bytes: Vec<u8>) -> String {
            let mut files = self.files.lock().unwrap();
            files.push(Some(bytes));
            (files.len() - 1).to_string()
        }
        fn take_file(&self, _: &ProviderId, id: &str) -> Option<Vec<u8>> {
            self.files.lock().unwrap()[id.parse::<usize>().unwrap()].take()
        }
        fn warn(&self, _: &ProviderId, _: &str) {}
        fn git_helper(&self, _: &str) -> Option<String> {
            None
        }
    }

    fn providers(streaming: bool, enabled: bool) -> (Providers, Arc<Host>) {
        let info = ProviderInfo {
            id: "whisper".parse().unwrap(),
            plugin: "whisper".into(),
            label: "Whisper".into(),
            capabilities: vec![Capability::Speech],
            enabled,
            official: false,
            auto_pulls: false,
            cli: None,
            work_items: ItemFeatures::default(),
            pulls: PullFeatures::default(),
            models: ModelFeatures::default(),
            speech: SpeechFeatures { streaming, models: vec![SpeechModel { id: "large".into(), label: "Large".into() }] },
            rules: UrlRules::default(),
        };
        let host = Arc::new(Host { list: Arc::new(vec![info]), ..Host::default() });
        let providers = Providers::default();
        providers.set_host(host.clone());
        (providers, host)
    }

    fn request(value: Value) -> SpeechRequest {
        let mut base = json!({ "provider": "whisper" });
        base.as_object_mut().unwrap().extend(value.as_object().unwrap().clone());
        serde_json::from_value(base).unwrap()
    }

    #[tokio::test]
    async fn quem_transcreve_no_fim_recebe_so_a_gravacao_inteira() {
        let (providers, host) = providers(false, true);
        let session = Session::start(&providers, request(json!({ "model": "large", "language": "pt", "words": ["Cargo.toml", " "] })), None).await.unwrap();
        assert!(host.calls.lock().unwrap().is_empty());
        assert_eq!(session.finish(&[0; SECOND]).await.unwrap(), "abra o  [31mCargo.toml");
        let calls = host.calls.lock().unwrap();
        let (method, params) = &calls[0];
        assert_eq!((method.as_str(), &params["model"], &params["language"], &params["words"], &params["seconds"]),
            ("speech/finish", &json!("large"), &json!("pt"), &json!(["Cargo.toml"]), &json!(1.0)));
        // O arquivo só existe enquanto o pedido roda.
        assert_eq!(*host.files.lock().unwrap(), [None]);
    }

    #[tokio::test]
    async fn quem_acompanha_recebe_os_pedacos_da_mesma_sessao() {
        let (providers, host) = providers(true, true);
        let session = Session::start(&providers, request(json!({})), None).await.unwrap();
        assert_eq!(session.audio(&[1, 0]).await.unwrap().as_deref(), Some("abra o"));
        session.cancel().await;
        let calls = host.calls.lock().unwrap();
        assert_eq!(calls.iter().map(|(method, _)| method.as_str()).collect::<Vec<_>>(), ["speech/start", "speech/audio", "speech/cancel"]);
        assert!(calls.iter().all(|(_, params)| params["session"] == calls[0].1["session"]));
        assert_eq!(calls[1].1["audio"], "AQA=");
    }

    #[tokio::test]
    async fn recusa_o_que_o_provedor_nao_oferece() {
        let refused = async |on: bool, value: Value, project: Option<ProjectRef>| {
            let (providers, host) = providers(true, on);
            let error = Session::start(&providers, request(value), project.as_ref()).await.err().unwrap();
            assert!(host.calls.lock().unwrap().is_empty());
            error
        };
        assert!(matches!(refused(false, json!({}), None).await, IntegrationError::Off(..)));
        assert!(matches!(refused(true, json!({ "model": "outro" }), None).await, IntegrationError::Invalid(_)));
        assert!(matches!(refused(true, json!({ "language": "pt; rm" }), None).await, IntegrationError::Invalid(_)));
        let project = ProjectRef { id: Some(Uuid::nil()), path: "/p".into(), name: "p".into() };
        assert!(matches!(refused(true, json!({}), Some(project)).await, IntegrationError::Invalid(_)));
    }

    #[test]
    fn o_wav_diz_o_tamanho_e_o_formato() {
        let file = wav(&[1, 2, 3, 4]);
        assert_eq!((&file[..4], &file[8..16], &file[36..40], file.len()), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..], 48));
        assert_eq!((u32::from_le_bytes(file[4..8].try_into().unwrap()), u32::from_le_bytes(file[24..28].try_into().unwrap())), (40, SAMPLE_RATE));
    }
}
