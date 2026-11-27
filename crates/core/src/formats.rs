//! Linhas de log que nenhum parser reconheceu. As CLIs mudam o formato do que gravam sem aviso, e um
//! parser que ignora em silêncio o que não conhece faz o uso só diminuir. Cada parser separa três
//! casos: o que ele lê, o que ele ignora de propósito (numa lista com o motivo de cada tipo) e o resto,
//! que é contado aqui por agent e origem e aparece em `GET /api/system` e `GET /api/health`.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::model::AgentKind;

/// Tipos distintos guardados por agent e origem; o que passar disso soma em [`OTHER_TYPES`].
const MAX_TYPES: usize = 50;
/// Tipos mais frequentes expostos na API.
pub const TOP_TYPES: usize = 10;
/// Nome usado quando a lista de tipos já está cheia.
pub const OTHER_TYPES: &str = "(outros)";
/// Nome usado para uma linha JSON sem o campo `type`.
pub const NO_TYPE: &str = "(sem tipo)";

/// De onde veio a linha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum FormatSource {
    /// Saída ao vivo da CLI numa tarefa (`adapters::parse_line`).
    Stream,
    /// Log da sessão em disco (`session_stats::parse_lines`).
    Session,
}

/// Contagem de um trecho lido: linhas JSON vistas e, por nome de tipo, as que ninguém reconheceu.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Tally {
    pub lines: u64,
    pub unknown: HashMap<String, u64>,
}

impl Tally {
    /// Conta uma linha JSON. `unhandled` é o nome do tipo quando o parser não leu a linha; ele só vira
    /// desconhecido se não estiver em `ignored`.
    pub fn line(&mut self, unhandled: Option<String>, ignored: &[&str]) {
        self.lines += 1;
        if let Some(name) = unhandled
            && !is_ignored(ignored, &name)
        {
            *self.unknown.entry(name).or_default() += 1;
        }
    }

    /// Soma outra contagem nesta.
    pub fn merge(&mut self, other: Tally) {
        self.lines += other.lines;
        for (name, count) in other.unknown {
            *self.unknown.entry(name).or_default() += count;
        }
    }

    pub fn unknown_lines(&self) -> u64 {
        self.unknown.values().sum()
    }

    pub fn is_empty(&self) -> bool {
        self.lines == 0
    }
}

/// `name` está na lista. Um item `prefixo/*` vale para todos os subtipos do prefixo.
pub fn is_ignored(list: &[&str], name: &str) -> bool {
    list.iter().any(|item| match item.strip_suffix("/*") {
        Some(prefix) => name.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('/')),
        None => *item == name,
    })
}

/// Nome de um tipo: `type` da linha, ou [`NO_TYPE`].
pub fn type_name(value: &serde_json::Value) -> String {
    value.as_str().filter(|t| !t.is_empty()).unwrap_or(NO_TYPE).to_owned()
}

/// Um tipo desconhecido e quantas linhas dele apareceram.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct UnknownType {
    pub name: String,
    pub count: u64,
}

/// Formato lido de um agent numa origem, desde que o daemon subiu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct FormatStats {
    pub agent: AgentKind,
    pub source: FormatSource,
    /// Linhas JSON lidas.
    pub lines: u64,
    /// Linhas JSON que nenhum parser reconheceu nem estão na lista de ignoradas.
    pub unknown_lines: u64,
    /// Os tipos desconhecidos mais frequentes, do maior para o menor.
    pub unknown_types: Vec<UnknownType>,
    pub last_unknown_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Default)]
struct Entry {
    lines: u64,
    unknown: HashMap<String, u64>,
    last_unknown_at: Option<DateTime<Utc>>,
}

/// Soma das contagens por agent e origem (fica no `Manager`, só em memória).
#[derive(Debug, Default)]
pub struct FormatWatch {
    entries: std::sync::Mutex<HashMap<(AgentKind, FormatSource), Entry>>,
}

impl FormatWatch {
    pub fn record(&self, agent: AgentKind, source: FormatSource, tally: Tally) {
        if tally.is_empty() {
            return;
        }
        let mut entries = self.entries.lock().unwrap();
        let entry = entries.entry((agent, source)).or_default();
        entry.lines += tally.lines;
        if !tally.unknown.is_empty() {
            entry.last_unknown_at = Some(Utc::now());
        }
        for (name, count) in tally.unknown {
            let key = if entry.unknown.contains_key(&name) || entry.unknown.len() < MAX_TYPES { name } else { OTHER_TYPES.to_owned() };
            *entry.unknown.entry(key).or_default() += count;
        }
    }

    /// Uma linha por agent e origem que já teve alguma linha lida, em ordem estável.
    pub fn report(&self) -> Vec<FormatStats> {
        let entries = self.entries.lock().unwrap();
        let mut list: Vec<FormatStats> = entries
            .iter()
            .map(|((agent, source), entry)| {
                let mut types: Vec<UnknownType> =
                    entry.unknown.iter().map(|(name, count)| UnknownType { name: name.clone(), count: *count }).collect();
                types.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
                types.truncate(TOP_TYPES);
                FormatStats {
                    agent: *agent,
                    source: *source,
                    lines: entry.lines,
                    unknown_lines: entry.unknown.values().sum(),
                    unknown_types: types,
                    last_unknown_at: entry.last_unknown_at,
                }
            })
            .collect();
        list.sort_by_key(|s| (s.agent.as_str(), s.source == FormatSource::Session));
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lista_de_ignorados_aceita_prefixo_com_curinga() {
        let list = ["turn.started", "system/*"];
        assert!(is_ignored(&list, "turn.started"));
        assert!(is_ignored(&list, "system/hook_response"));
        assert!(!is_ignored(&list, "system"));
        assert!(!is_ignored(&list, "systemx/a"));
        assert!(!is_ignored(&list, "turn.completed"));
    }

    #[test]
    fn soma_por_agent_e_guarda_os_tipos_mais_frequentes() {
        let watch = FormatWatch::default();
        let mut tally = Tally::default();
        tally.line(None, &[]);
        tally.line(Some("ruido".into()), &["ruido"]);
        for _ in 0..3 {
            tally.line(Some("novo".into()), &[]);
        }
        tally.line(Some("raro".into()), &[]);
        assert_eq!((tally.lines, tally.unknown_lines()), (6, 4));
        watch.record(AgentKind::Codex, FormatSource::Session, tally.clone());
        watch.record(AgentKind::Codex, FormatSource::Session, tally);
        watch.record(AgentKind::Codex, FormatSource::Stream, Tally::default());
        let report = watch.report();
        assert_eq!(report.len(), 1);
        assert_eq!((report[0].lines, report[0].unknown_lines), (12, 8));
        let names: Vec<_> = report[0].unknown_types.iter().map(|t| (t.name.as_str(), t.count)).collect();
        assert_eq!(names, [("novo", 6), ("raro", 2)]);
        assert!(report[0].last_unknown_at.is_some());
    }

    #[test]
    fn tipos_alem_do_maximo_somam_em_outros() {
        let watch = FormatWatch::default();
        let mut tally = Tally::default();
        for i in 0..MAX_TYPES + 5 {
            tally.line(Some(format!("t{i:03}")), &[]);
        }
        watch.record(AgentKind::Omp, FormatSource::Stream, tally);
        let report = watch.report();
        assert_eq!(report[0].unknown_lines, (MAX_TYPES + 5) as u64);
        assert_eq!(report[0].unknown_types.len(), TOP_TYPES);
        assert_eq!(report[0].unknown_types[0], UnknownType { name: OTHER_TYPES.into(), count: 5 });
    }
}
