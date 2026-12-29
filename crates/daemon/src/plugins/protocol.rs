//! Negociação por sessão. Uma resposta antiga sem protocolo mantém a API 1.0.
use serde_json::{Value, json};

pub fn offer() -> Value {
    json!({"version":"1.1","capabilities":["event_ack","schedule_ack","ui_blocks","mcp_apps"]})
}

pub fn negotiate(reply: &Value) -> Result<Value, String> {
    if !reply.is_object() {
        return Err("o initialize devolveu algo que não é um objeto".into());
    }
    let Some(protocol) = reply.get("protocol") else {
        return Ok(json!({"version":"1.0","capabilities":[]}));
    };
    let offered = offer();
    let Some(caps) = protocol["capabilities"].as_array() else {
        return Err("capacidades inválidas".into());
    };
    if caps.len() > 4
        || !matches!(protocol["version"].as_str(), Some("1.0" | "1.1"))
        || (!caps.is_empty() && protocol["version"] != "1.1")
        || caps
            .iter()
            .any(|c| !offered["capabilities"].as_array().unwrap().contains(c))
    {
        return Err("versão ou capacidade incompatível no initialize".into());
    }
    Ok(json!({"version":protocol["version"],"capabilities":caps}))
}

/// Soma do supervisor do sandbox e dos descendentes ainda vivos, sem ler argv.
#[cfg(target_os = "linux")]
pub fn usage(pid: u32) -> Option<Value> {
    let mut pending = vec![pid];
    let mut seen = std::collections::HashSet::new();
    let (mut ticks, mut pages) = (0u64, 0u64);
    while let Some(id) = pending.pop() {
        if seen.len() >= 256 || !seen.insert(id) {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(format!("/proc/{id}/stat")) else {
            continue;
        };
        let fields: Vec<_> = raw.rsplit_once(')')?.1.split_whitespace().collect();
        let number = |i: usize| fields.get(i)?.parse::<u64>().ok();
        ticks += number(11)? + number(12)?;
        pages += number(21)?;
        if let Ok(children) = std::fs::read_to_string(format!("/proc/{id}/task/{id}/children")) {
            pending.extend(
                children
                    .split_whitespace()
                    .take(256)
                    .filter_map(|c| c.parse::<u32>().ok()),
            );
        }
    }
    // SAFETY: sysconf recebe apenas os identificadores constantes de consulta.
    let (hz, page) = unsafe {
        (
            libc::sysconf(libc::_SC_CLK_TCK),
            libc::sysconf(libc::_SC_PAGESIZE),
        )
    };
    if hz <= 0 || page <= 0 {
        return None;
    }
    Some(json!({"rss_bytes":pages*page as u64,"cpu_ms":ticks*1000/hz as u64}))
}
#[cfg(not(target_os = "linux"))]
pub fn usage(_: u32) -> Option<Value> {
    None
}

#[test]
fn negocia_subconjunto_e_preserva_legado() {
    assert_eq!(negotiate(&json!({})).unwrap()["version"], "1.0");
    assert_eq!(negotiate(&json!({"protocol":offer()})).unwrap(), offer());
    for version in ["1.0", "1.1", "2.0"] {
        assert!(
            negotiate(&json!({"protocol":{"version":version,"capabilities":["shell"]}})).is_err()
        );
    }
}
