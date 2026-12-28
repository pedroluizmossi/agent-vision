//! Os campos `code_index` e `ai_memory` de antes de as duas integrações virarem plugins (ADR 0074): só a leitura.
//!
//! Um preset, uma tarefa, um agendamento ou um bundle gravados antes ligavam a integração por um booleano. Aqui ele vira o id do
//! plugin em `plugin_tools`, em qualquer lugar de onde o JSON venha, e o campo nunca mais é gravado.

use std::borrow::Cow;
use std::cell::Cell;
use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, Error, IntoDeserializer, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, forward_to_deserialize_any};

/// O campo antigo e o plugin que o substitui.
const FIELDS: [(&str, &str); 2] = [("code_index", "code-index"), ("ai_memory", "ai-memory")];

type Found = Cell<[bool; FIELDS.len()]>;

/// Lê com `read` e acrescenta à lista de `plugins` o que os campos antigos ligavam.
pub(crate) fn read<'de, D: Deserializer<'de>, T>(
    deserializer: D,
    read: impl FnOnce(Without<'_, D>) -> Result<T, D::Error>,
    plugins: impl FnOnce(&mut T) -> &mut Vec<String>,
) -> Result<T, D::Error> {
    let found = Found::default();
    let mut out = read(Without { inner: deserializer, found: &found })?;
    let list = plugins(&mut out);
    for ((_, plugin), on) in FIELDS.iter().zip(found.get()) {
        if on && !list.iter().any(|id| id == plugin) {
            list.push((*plugin).to_owned());
        }
    }
    Ok(out)
}

/// O mesmo conteúdo, sem os campos antigos.
pub(crate) struct Without<'a, T> {
    inner: T,
    found: &'a Found,
}

impl<'de, D: Deserializer<'de>> Deserializer<'de> for Without<'_, D> {
    type Error = D::Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, D::Error> {
        self.inner.deserialize_map(Without { inner: visitor, found: self.found })
    }

    fn deserialize_struct<V: Visitor<'de>>(self, name: &'static str, fields: &'static [&'static str], visitor: V) -> Result<V::Value, D::Error> {
        self.inner.deserialize_struct(name, fields, Without { inner: visitor, found: self.found })
    }

    forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit unit_struct
        newtype_struct seq tuple tuple_struct map enum identifier ignored_any
    }
}

impl<'de, V: Visitor<'de>> Visitor<'de> for Without<'_, V> {
    type Value = V::Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.inner.expecting(f)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<V::Value, A::Error> {
        self.inner.visit_map(Without { inner: map, found: self.found })
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<V::Value, A::Error> {
        self.inner.visit_seq(seq)
    }
}

#[derive(Deserialize)]
struct Key<'a>(#[serde(borrow)] Cow<'a, str>);

impl<'de, A: MapAccess<'de>> MapAccess<'de> for Without<'_, A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, A::Error> {
        while let Some(Key(key)) = self.inner.next_key()? {
            let Some(at) = FIELDS.iter().position(|(field, _)| *field == key) else {
                return seed.deserialize(IntoDeserializer::<A::Error>::into_deserializer(key)).map(Some);
            };
            let mut found = self.found.get();
            found[at] = self.inner.next_value::<Option<bool>>().map_err(|e| A::Error::custom(format!("{key}: {e}")))?.unwrap_or_default();
            self.found.set(found);
        }
        Ok(None)
    }

    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<S::Value, A::Error> {
        self.inner.next_value_seed(seed)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::model::{Preset, PresetInput, TaskSpec};

    #[test]
    fn os_campos_antigos_viram_plugins_e_nao_voltam_a_ser_gravados() {
        let input = json!({ "name": "P", "agent": "codex", "code_index": true, "ai_memory": true, "plugin_tools": ["todo", "ai-memory"] });
        let read: PresetInput = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(read.plugin_tools, ["todo", "ai-memory", "code-index"]);
        assert_eq!(serde_json::from_str::<PresetInput>(&input.to_string()).unwrap(), read, "do texto e do valor já lido");
        let saved = serde_json::to_value(&read).unwrap();
        assert!(saved.get("code_index").is_none() && saved.get("ai_memory").is_none(), "{saved}");

        let old = json!({ "id": uuid::Uuid::nil(), "name": "P", "agent": "codex", "code_index": false, "ai_memory": null,
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z" });
        assert!(serde_json::from_value::<Preset>(old).unwrap().plugin_tools.is_empty());
        let task: TaskSpec = serde_json::from_value(json!({ "agent": "codex", "prompt": "oi", "cwd": "/tmp", "code_index": true })).unwrap();
        assert_eq!((task.plugin_tools, task.prompt.as_str()), (vec!["code-index".to_owned()], "oi"));
    }
}
