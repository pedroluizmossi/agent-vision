//! O convite: um texto só, com o endereço do central, a impressão do certificado e o código de uso único. O central guarda o SHA-256 do
//! código e a hora em que ele vence. **O texto inteiro é segredo enquanto vale**: o `Debug` não o mostra e o erro não o repete.

use std::fmt;
use std::net::{IpAddr, SocketAddr, UdpSocket};

use av_core::ManagerError;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{Machines, hash};
use crate::routes::blocking;
use crate::vault::Secret;

const PREFIX: &str = "avm1.";
const VALID_MINUTES: i64 = 10;
/// Um convite tem umas 200 letras.
const MAX_TEXT: usize = 2048;

pub(super) struct Invite {
    pub(super) addr: String,
    pub(super) fingerprint: String,
    pub(super) code: Secret,
}

impl fmt::Debug for Invite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Invite").field("addr", &self.addr).finish_non_exhaustive()
    }
}

#[derive(Serialize, Deserialize)]
struct Wire {
    addr: String,
    fp: String,
    code: String,
}

impl Invite {
    pub(super) fn encode(&self) -> String {
        let wire = Wire { addr: self.addr.clone(), fp: self.fingerprint.clone(), code: self.code.expose().to_owned() };
        format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(serde_json::to_string(&wire).unwrap_or_default()))
    }

    /// Aceita o texto quebrado em linhas, como sai de alguns terminais.
    pub(super) fn parse(text: &str) -> Result<Self, &'static str> {
        const INVALID: &str = "este texto não é um convite inteiro; copie de novo a saída de `av machine invite`";
        if text.len() > MAX_TEXT {
            return Err(INVALID);
        }
        let text: String = text.split_whitespace().collect();
        let bytes = text.strip_prefix(PREFIX).and_then(|body| URL_SAFE_NO_PAD.decode(body).ok()).ok_or(INVALID)?;
        let wire: Wire = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        let hex = |text: &str| text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit());
        if !hex(&wire.fp) || !hex(&wire.code) {
            return Err(INVALID);
        }
        let addr = endpoint(&wire.addr, None).ok_or(INVALID)?;
        Ok(Self { addr, fingerprint: wire.fp.to_ascii_lowercase(), code: Secret::new(wire.code) })
    }
}

/// `máquina:porta`, `1.2.3.4:porta` ou `[::1]:porta`, com a porta `default` se faltar.
fn endpoint(text: &str, default: Option<u16>) -> Option<String> {
    let text = text.trim();
    if let Ok(ip) = text.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>() {
        return Some(SocketAddr::new(ip, default?).to_string());
    }
    let (host, port) = match text.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok().filter(|port| *port > 0)?),
        None => (text, default?),
    };
    let name = |host: &str| !host.is_empty() && host.len() <= 253 && host.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b));
    let v6 = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).is_some_and(|h| h.parse::<std::net::Ipv6Addr>().is_ok());
    (v6 || name(host)).then(|| format!("{host}:{port}"))
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum InviteError {
    #[error("este daemon não recebe máquinas: defina AV_MACHINES_ADDR (ex.: 0.0.0.0:7318) e reinicie o daemon")]
    Off,
    #[error("a porta das máquinas não está aberta: {0}")]
    NotListening(String),
    #[error("endereço inválido: use máquina:porta, como as outras máquinas alcançam este computador")]
    BadAddr,
    #[error("o daemon ouve em todas as redes, e o convite precisa de um endereço que a máquina alcance: use --host{}", suggest(.0))]
    AddrNeeded(Vec<String>),
    #[error(transparent)]
    Manager(#[from] ManagerError),
}

fn suggest(addrs: &[String]) -> String {
    if addrs.is_empty() { " endereço:porta".into() } else { format!(" (por exemplo, --host {})", addrs.join(" ou --host ")) }
}

#[derive(Debug, Serialize)]
pub(crate) struct NewInvite {
    invite: String,
    addr: String,
    fingerprint: String,
    expires_at: DateTime<Utc>,
}

impl Machines {
    pub(crate) async fn invite(&self, addr: Option<&str>) -> Result<NewInvite, InviteError> {
        let (listening, fingerprint) = self.central.listening()?;
        let addr = match addr {
            Some(addr) => {
                let addr = endpoint(addr, Some(listening.port())).ok_or(InviteError::BadAddr)?;
                // `0.0.0.0` é onde se ouve, e não aonde se chega.
                if addr.parse::<SocketAddr>().is_ok_and(|a| a.ip().is_unspecified()) {
                    return Err(InviteError::AddrNeeded(local_addrs(listening.port())));
                }
                addr
            }
            None if listening.ip().is_unspecified() => return Err(InviteError::AddrNeeded(local_addrs(listening.port()))),
            None => listening.to_string(),
        };
        let code = av_core::secret::random_token();
        let expires_at = Utc::now() + chrono::Duration::minutes(VALID_MINUTES);
        let digest = hash(&code);
        blocking(&self.manager, move |m| m.add_machine_invite(&digest, expires_at)).await?;
        let invite = Invite { addr: addr.clone(), fingerprint: fingerprint.clone(), code: Secret::new(code) };
        Ok(NewInvite { invite: invite.encode(), addr, fingerprint, expires_at })
    }
}

/// Os endereços que este computador usa para sair para a rede, um por família. Conectar um socket UDP só escolhe a rota: nada é enviado.
fn local_addrs(port: u16) -> Vec<String> {
    let route = |bind: &str, to: &str| -> Option<IpAddr> {
        let socket = UdpSocket::bind(bind).ok()?;
        socket.connect(to).ok()?;
        Some(socket.local_addr().ok()?.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
    };
    // Endereços reservados para documentação.
    let found = [route("0.0.0.0:0", "192.0.2.1:9"), route("[::]:0", "[2001:db8::1]:9")];
    found.into_iter().flatten().map(|ip| SocketAddr::new(ip, port).to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_convite_vai_e_volta_e_nao_aparece_no_debug() {
        let code = av_core::secret::random_token();
        let invite = Invite { addr: "casa.local:7318".into(), fingerprint: "ab".repeat(32), code: Secret::new(code.clone()) };
        assert!(!format!("{invite:?}").contains(&code));
        let text = invite.encode();
        let broken = format!(" {}\n{}\r\n", &text[..40], &text[40..]);
        let back = Invite::parse(&broken).unwrap();
        assert_eq!((back.addr.as_str(), back.code.expose()), ("casa.local:7318", code.as_str()));
        for bad in ["", "avm1.", "avm2.e30", &text[..text.len() - 8], &text[1..], &"a".repeat(5000)] {
            assert!(Invite::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn enderecos() {
        let ok = |text, port| endpoint(text, port);
        assert_eq!(ok("10.0.0.2", Some(7318)).as_deref(), Some("10.0.0.2:7318"));
        assert_eq!(ok("10.0.0.2:9", Some(7318)).as_deref(), Some("10.0.0.2:9"));
        assert_eq!(ok("fd00::2", Some(7318)).as_deref(), Some("[fd00::2]:7318"));
        assert_eq!(ok("[fd00::2]:9", None).as_deref(), Some("[fd00::2]:9"));
        assert_eq!(ok("casa", Some(7318)).as_deref(), Some("casa:7318"));
        for bad in ["", ":9", "casa:0", "casa:x", "a b:9", "http://casa:9", "casa", "u@casa:9"] {
            assert_eq!(ok(bad, None), None, "{bad}");
        }
    }
}
