//! As mensagens da ligação, em JSON com `type` (ADR 0121). Campo desconhecido é ignorado, e tipo desconhecido vira `Unknown`.
//!
//! **O número do protocolo se lê antes do resto** ([`protocol_of`]): uma versão futura pode mudar o `hello` inteiro, e a recusa precisa sair
//! legível mesmo assim.
//!
//! **Só métodos de uma lista** ([`answer`]). Método novo que devolva caminho, prompt ou conteúdo muda o que a máquina revela: é decisão da
//! fase dele, e não um acréscimo aqui.

use av_core::{Manager, TaskCounts};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{MAX_NAME, os_name, tidy};
use crate::routes::blocking;

pub(super) const PROTOCOL: u64 = 1;
pub(super) const SUBPROTOCOL: &str = "av.machines.v1";
/// Teto de uma mensagem da ligação, nos dois sentidos.
pub(super) const MAX_MESSAGE: usize = 1024 * 1024;

/// Por que o central recusou ou encerrou a ligação, no `code` de `refused`.
pub(super) const REVOKED: &str = "revoked";
pub(super) const REPLACED: &str = "replaced";
pub(super) const UNKNOWN_PROTOCOL: &str = "unknown_protocol";
pub(super) const WRONG_IDENTITY: &str = "wrong_identity";

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct EnrollRequest {
    /// Apagado do `Debug` por [`Code`].
    pub(super) code: Code,
    pub(super) machine_id: Uuid,
    pub(super) generation: Uuid,
    pub(super) name: String,
    pub(super) os: String,
    pub(super) version: String,
}

#[derive(Serialize, Deserialize)]
pub(super) struct EnrollReply {
    pub(super) token: Code,
    pub(super) central_id: Uuid,
    pub(super) central_name: String,
}

/// Um segredo que atravessa a rede.
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Code(pub(super) String);

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<oculto>")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Hello {
    pub(super) protocol: u64,
    pub(super) version: String,
    pub(super) machine_id: Uuid,
    pub(super) generation: Uuid,
    pub(super) name: String,
    pub(super) os: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct RpcError {
    pub(super) code: String,
    pub(super) message: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum FromMachine {
    Hello(Hello),
    Response {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<RpcError>,
    },
    /// Um aviso que ninguém pediu (ADR 0122).
    Push {
        #[serde(flatten)]
        push: av_core::remote::LinkPush,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum FromCentral {
    Welcome {
        protocol: u64,
        central_id: Uuid,
        generation: Uuid,
    },
    Refused {
        code: String,
        message: String,
    },
    Request {
        id: u64,
        method: String,
        #[serde(default)]
        params: Value,
    },
    #[serde(other)]
    Unknown,
}

pub(super) fn text(message: &impl Serialize) -> String {
    serde_json::to_string(message).unwrap_or_default()
}

/// O `protocol` de um `hello`. `None` se a mensagem não é um.
pub(super) fn protocol_of(text: &str) -> Option<u64> {
    let value: Value = serde_json::from_str(text).ok()?;
    (value["type"] == "hello").then(|| value["protocol"].as_u64())?
}

/// O que `status` responde: nenhum prompt, caminho ou conteúdo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Status {
    pub(super) version: String,
    pub(super) os: String,
    pub(super) uptime_secs: u64,
    pub(super) agents: Vec<AgentStatus>,
    pub(super) tasks: TaskCounts,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct AgentStatus {
    kind: String,
    label: String,
    installed: bool,
}

impl Status {
    /// Como chegou da máquina, pronto para mostrar.
    pub(super) fn tidied(mut self) -> Self {
        self.version = tidy(&self.version, MAX_NAME);
        self.os = tidy(&self.os, MAX_NAME);
        self.agents.truncate(32);
        for agent in &mut self.agents {
            agent.kind = tidy(&agent.kind, MAX_NAME);
            agent.label = tidy(&agent.label, MAX_NAME);
        }
        self
    }
}

/// Atende um pedido do central.
pub(super) async fn answer(manager: &Manager, uptime_secs: u64, method: &str, _params: Value) -> Result<Value, RpcError> {
    match method {
        "status" => {
            let status = blocking(manager, move |m| {
                Ok(Status {
                    version: env!("CARGO_PKG_VERSION").into(),
                    os: os_name(),
                    uptime_secs,
                    agents: m
                        .agents()
                        .into_iter()
                        .map(|agent| AgentStatus { kind: agent.kind.as_str().into(), label: agent.label, installed: agent.path.is_some() })
                        .collect(),
                    tasks: m.all_task_counts()?,
                })
            })
            .await;
            status.map(|status| serde_json::to_value(status).unwrap_or_default()).map_err(|e| {
                tracing::warn!("máquinas: o status pedido pelo central falhou: {e:#}");
                RpcError { code: "internal".into(), message: "a máquina não conseguiu ler o próprio estado".into() }
            })
        }
        _ => Err(RpcError { code: "unknown_method".into(), message: "esta versão da máquina não conhece o pedido".into() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_que_nao_se_conhece_e_ignorado_e_o_protocolo_se_le_sozinho() {
        assert!(matches!(serde_json::from_str(r#"{"type":"novidade","x":1}"#).unwrap(), FromCentral::Unknown));
        assert!(matches!(serde_json::from_str(r#"{"type":"novidade","x":1}"#).unwrap(), FromMachine::Unknown));
        let request: FromCentral = serde_json::from_str(r#"{"type":"request","id":1,"method":"status","prazo":3}"#).unwrap();
        assert!(matches!(request, FromCentral::Request { id: 1, params: Value::Null, .. }));
        let push = FromMachine::Push { push: av_core::remote::LinkPush::Tasks };
        assert!(matches!(serde_json::from_str(&text(&push)).unwrap(), FromMachine::Push { push: av_core::remote::LinkPush::Tasks }));
        assert!(matches!(serde_json::from_str(r#"{"type":"push","push":"novidade"}"#).unwrap(), FromMachine::Push { push: av_core::remote::LinkPush::Unknown }));
        assert_eq!(protocol_of(r#"{"type":"hello","protocol":9,"outro_formato":true}"#), Some(9));
        assert_eq!(protocol_of(r#"{"type":"response","protocol":1}"#), None);
        assert_eq!(protocol_of("nada"), None);
    }

    #[test]
    fn segredo_nao_aparece_no_debug() {
        let request = EnrollRequest {
            code: Code("segredo".into()),
            machine_id: Uuid::nil(),
            generation: Uuid::nil(),
            name: "a".into(),
            os: "b".into(),
            version: "c".into(),
        };
        assert!(!format!("{request:?}").contains("segredo"));
    }
}
