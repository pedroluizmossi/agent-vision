//! O que era fixo no daemon e virou plugin oficial: na primeira subida, a configuração antiga passa para a do plugin.
//!
//! Só escreve onde ainda não há nada: depois da primeira vez, vale o que o usuário mudou no plugin. A configuração antiga do
//! webhook fica no banco, para quem voltar de versão.

use av_core::benchmarks::{BenchmarkCache, CACHE_KEY};
use av_core::{Manager, ManagerError};
use serde_json::{Map, Value, json};

use super::host::CURSOR_KEY;

const OLD_WEBHOOK: &str = "webhook";
const OLD_WEBHOOK_CURSOR: &str = "webhook_cursor";
const OLD_BENCHMARKS: &str = "model_benchmarks_settings";
const OLD_BENCHMARKS_CACHE: &str = "model_benchmarks_cache";
const MODELS_PLUGIN: &str = "artificial-analysis";

/// O id do plugin e a configuração dele.
type Adopted = (&'static str, Map<String, Value>);

/// As configurações a gravar, pelo id do plugin. `has`: o plugin já tem a dele.
pub(super) fn configs(manager: &Manager, has: impl Fn(&str) -> Result<bool, ManagerError>) -> Result<Vec<Adopted>, ManagerError> {
    let mut out = Vec::new();
    if !has("webhook")?
        && let Some(old) = manager.load_setting::<Option<Map<String, Value>>>(OLD_WEBHOOK)?
    {
        out.push(("webhook", webhook(manager, old)?));
        let cursor = format!("{CURSOR_KEY}webhook");
        if manager.load_setting::<Option<u64>>(&cursor)?.is_none()
            && let Some(at) = manager.load_setting::<Option<u64>>(OLD_WEBHOOK_CURSOR)?
        {
            manager.save_setting(&cursor, &at)?;
        }
    }
    let tier = manager.load_setting::<Option<Value>>(OLD_BENCHMARKS)?.and_then(|old| old["tier"].as_str().map(str::to_owned));
    if let Some(tier) = tier.as_ref().filter(|tier| *tier == "pro")
        && !has(MODELS_PLUGIN)?
    {
        out.push((MODELS_PLUGIN, Map::from_iter([("tier".to_owned(), json!(tier))])));
    }
    Ok(out)
}

/// A lista de projetos guardava pastas, e agora guarda ids. A pasta que não é mais de um projeto fica como está: ela não casa com
/// nada, e tirá-la poderia deixar a lista vazia, que quer dizer todos.
fn webhook(manager: &Manager, mut old: Map<String, Value>) -> Result<Map<String, Value>, ManagerError> {
    let projects = manager.projects()?;
    if let Some(paths) = old.get_mut("projects").and_then(Value::as_array_mut) {
        for path in paths {
            let id = path.as_str().and_then(|path| projects.iter().find(|p| p.path == path)).map(|p| p.id);
            if let Some(id) = id {
                *path = json!(id);
            }
        }
    }
    Ok(old)
}

/// O cache de antes ganha a fonte e a configuração com que foi buscado.
pub(super) fn benchmarks(manager: &Manager) -> Result<(), ManagerError> {
    let Some(mut old) = manager.load_setting::<Option<Value>>(OLD_BENCHMARKS_CACHE)?.filter(Value::is_object) else { return Ok(()) };
    if manager.load_setting::<Option<Value>>(CACHE_KEY)?.is_none() {
        old["provider"] = json!(MODELS_PLUGIN);
        old["config"] = json!(json!({ "tier": old["tier"] }).to_string());
        match serde_json::from_value::<BenchmarkCache>(old) {
            Ok(cache) => manager.save_setting(CACHE_KEY, &cache)?,
            Err(e) => tracing::warn!("o cache antigo dos benchmarks não serve mais: {e}"),
        }
    }
    manager.save_setting(OLD_BENCHMARKS_CACHE, &None::<Value>)
}
