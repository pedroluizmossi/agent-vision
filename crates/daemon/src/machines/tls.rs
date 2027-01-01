//! O TLS da ligação: a chave e o certificado do central, e a conferência pela impressão do lado da máquina. Só TLS 1.3, com o mesmo
//! provedor criptográfico do resto do daemon (`aws-lc-rs`), passado por extenso para não depender do padrão do processo.
//!
//! A impressão é o SHA-256 do certificado inteiro. **Ela não basta**: o certificado é público, então a máquina confere também a
//! assinatura do aperto de mão, que só quem tem a chave faz ([`Pinned`]).

use std::sync::Arc;

use rcgen::{CertificateParams, KeyPair};
use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, aws_lc_rs, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, Error, ServerConfig, SignatureScheme};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_rustls::{TlsAcceptor, TlsConnector};

use super::STEP;

/// Quem atende não precisa de nome: a impressão diz quem é.
const SERVER_NAME: &str = "agent-vision";

fn provider() -> Arc<CryptoProvider> {
    Arc::new(aws_lc_rs::default_provider())
}

pub(super) struct Generated {
    pub(super) cert: Vec<u8>,
    /// PKCS#8 em DER.
    pub(super) key: Vec<u8>,
}

/// Uma chave P-256 e o certificado dela, sem dado nenhum do computador dentro.
pub(super) fn generate() -> anyhow::Result<Generated> {
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::new(vec![SERVER_NAME.to_owned()])?;
    params.distinguished_name = rcgen::DistinguishedName::new();
    let cert = params.self_signed(&key)?;
    Ok(Generated { cert: cert.der().to_vec(), key: key.serialize_der() })
}

pub(super) fn acceptor(cert: Vec<u8>, key: Vec<u8>) -> Result<TlsAcceptor, Error> {
    let config = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(vec![CertificateDer::from(cert)], PrivatePkcs8KeyDer::from(key).into())?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}

pub(super) fn fingerprint(cert: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(cert).iter().map(|b| format!("{b:02x}")).collect()
}

/// Só aceita o certificado com esta impressão.
#[derive(Debug)]
struct Pinned {
    fingerprint: String,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if av_core::secret::constant_time_eq(&fingerprint(end_entity), &self.fingerprint) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure))
        }
    }

    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("só TLS 1.3".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// Abre a conexão com o central e confere a impressão. Até ela voltar, nada nosso foi mandado além do aperto de mão.
pub(super) async fn connect(addr: &str, fingerprint: &str) -> Result<TlsStream<TcpStream>, String> {
    let provider = provider();
    let mut config = ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned { fingerprint: fingerprint.to_owned(), provider }))
        .with_no_client_auth();
    // Uma sessão retomada pularia a conferência do certificado.
    config.resumption = Resumption::disabled();
    let tcp = match tokio::time::timeout(STEP, TcpStream::connect(addr)).await {
        Ok(Ok(tcp)) => tcp,
        Ok(Err(e)) => return Err(format!("não deu para alcançar {addr}: {e}")),
        Err(_) => return Err(format!("{addr} não respondeu a tempo")),
    };
    let _ = tcp.set_nodelay(true);
    let name = ServerName::try_from(SERVER_NAME).map_err(|e| e.to_string())?;
    match tokio::time::timeout(STEP, TlsConnector::from(Arc::new(config)).connect(name, tcp)).await {
        Ok(Ok(tls)) => Ok(tls),
        Ok(Err(e)) if refused(&e) => {
            Err(format!("quem atende em {addr} não tem o certificado do convite; nada foi enviado. Confira o endereço e peça um convite novo"))
        }
        Ok(Err(e)) => Err(format!("a conexão segura com {addr} falhou: {e}")),
        Err(_) => Err(format!("{addr} não concluiu a conexão segura a tempo")),
    }
}

/// A recusa foi da [`Pinned`].
fn refused(error: &std::io::Error) -> bool {
    let inner = error.get_ref().and_then(|e| e.downcast_ref::<Error>());
    matches!(inner, Some(Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure)))
}
