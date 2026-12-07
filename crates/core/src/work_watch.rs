//! Vigia dos work items: o que mudou entre duas leituras da lista de uma fonte.
//!
//! Puro. Quem lê a fonte de tempos em tempos (o daemon, `crates/daemon/src/work_watch.rs`) guarda a
//! leitura anterior só em memória e chama [`diff`] e [`new_mentions`]; a primeira leitura serve só de
//! referência e não vira aviso.
//!
//! Regras:
//! - **A comparação olha os campos que o usuário acompanha** (estado, coluna, responsável, prazo,
//!   bloqueio e comentários), não a revisão: regras do processo e bots também mudam a revisão.
//! - **Item que sumiu só conta como saído quando dá para saber.** A lista tem teto
//!   ([`crate::integrations::LIST_LIMIT`]) e vem do mais recente ao mais antigo: com a lista cheia, um
//!   item parado é empurrado para fora por outros que mudaram. Ele só conta como saído se a lista não
//!   estiver cheia ou se ele for mais recente que o mais antigo que ficou.
//! - Comentário conta pelo número, que só sobe: editado não muda, e um apagado com um novo no mesmo
//!   intervalo se anulam. Também conta o que o próprio usuário fez.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::integrations::{ProviderId, WorkItem};

/// O que mudou num item entre duas leituras.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum WorkItemChangeKind {
    /// Entrou na lista: novo no board, atribuído ao usuário ou de volta depois de mudar.
    Added,
    /// Saiu da lista: fechado, reatribuído, movido de área ou apagado.
    Removed,
    Commented,
    State,
    Column,
    Assignee,
    Due,
    Blocked,
    /// O usuário foi mencionado no item.
    Mentioned,
}

/// Uma mudança vista pela vigia.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemChange {
    pub provider: ProviderId,
    pub id: String,
    pub title: String,
    pub url: String,
    pub kind: WorkItemChangeKind,
    /// Valor anterior (estado, coluna, responsáveis, prazo, `"true"`/`"false"` no bloqueio).
    pub from: Option<String>,
    /// Valor novo; em `commented`, quantos comentários chegaram.
    pub to: Option<String>,
    /// Quando a vigia viu.
    pub at: DateTime<Utc>,
    /// Projetos cadastrados que veem o board.
    pub projects: Vec<Uuid>,
    /// O usuário já abriu o item depois da mudança.
    pub seen: bool,
}

/// Um board vigiado: a fonte, os projetos que o usam e a última leitura.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkWatchBoard {
    pub provider: ProviderId,
    /// O recorte como as configurações mostram (organização/projeto, repositório).
    pub label: String,
    pub projects: Vec<Uuid>,
    /// Última leitura que deu certo.
    pub checked_at: Option<DateTime<Utc>>,
    /// Erro da última tentativa; o resultado anterior continua valendo.
    pub error: Option<String>,
}

/// Item em que o usuário foi mencionado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkItemMention {
    pub provider: ProviderId,
    pub id: String,
    pub title: String,
    pub url: String,
    pub kind: Option<String>,
    pub state: Option<String>,
    pub updated_at: Option<String>,
    pub projects: Vec<Uuid>,
}

impl WorkItemMention {
    pub fn new(item: &WorkItem, projects: Vec<Uuid>) -> Self {
        Self {
            provider: item.provider.clone(),
            id: item.id.clone(),
            title: item.title.clone(),
            url: item.url.clone(),
            kind: item.kind.clone(),
            state: item.state.clone(),
            updated_at: item.updated_at.clone(),
            projects,
        }
    }
}

/// O estado da vigia (`GET /api/work-watch`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WorkWatchStatus {
    /// Intervalo entre as leituras, em segundos; 0 quando a vigia está desligada.
    #[ts(type = "number")]
    pub interval_secs: u64,
    pub boards: Vec<WorkWatchBoard>,
    /// Mudanças recentes, da mais nova à mais antiga.
    pub changes: Vec<WorkItemChange>,
    /// Menções dos últimos dias, da mais recente à mais antiga.
    pub mentions: Vec<WorkItemMention>,
}

fn change(item: &WorkItem, kind: WorkItemChangeKind, from: Option<String>, to: Option<String>, at: DateTime<Utc>) -> WorkItemChange {
    WorkItemChange {
        provider: item.provider.clone(),
        id: item.id.clone(),
        title: item.title.clone(),
        url: item.url.clone(),
        kind,
        from,
        to,
        at,
        projects: Vec::new(),
        seen: false,
    }
}

fn people(item: &WorkItem) -> Option<String> {
    (!item.assignees.is_empty()).then(|| item.assignees.join(", "))
}

/// O que mudou de `before` para `after`, duas leituras da mesma lista com teto `limit`.
pub fn diff(before: &[WorkItem], after: &[WorkItem], limit: usize, at: DateTime<Utc>) -> Vec<WorkItemChange> {
    use WorkItemChangeKind as K;
    let old: HashMap<&str, &WorkItem> = before.iter().map(|item| (item.id.as_str(), item)).collect();
    // Com a lista anterior cheia, um item mais antigo que o último dela já existia: só entrou na janela
    // porque outro saiu.
    let floor = if before.len() >= limit { before.iter().filter_map(updated).min() } else { None };
    let mut out = Vec::new();
    for item in after {
        let Some(prev) = old.get(item.id.as_str()) else {
            if !floor.is_some_and(|floor| updated(item).is_some_and(|when| when < floor)) {
                out.push(change(item, K::Added, None, None, at));
            }
            continue;
        };
        let mut field = |kind, from: Option<String>, to: Option<String>| {
            if from != to {
                out.push(change(item, kind, from, to, at));
            }
        };
        field(K::State, prev.state.clone(), item.state.clone());
        field(K::Column, prev.column.clone(), item.column.clone());
        field(K::Assignee, people(prev), people(item));
        field(K::Due, prev.due_at.clone(), item.due_at.clone());
        field(K::Blocked, Some(prev.blocked.to_string()), Some(item.blocked.to_string()));
        if let (Some(was), Some(now)) = (prev.comment_count, item.comment_count)
            && now > was
        {
            out.push(change(item, K::Commented, None, Some((now - was).to_string()), at));
        }
    }
    let current: HashSet<&str> = after.iter().map(|item| item.id.as_str()).collect();
    // Com a lista cheia, só o que é mais recente que o último que ficou saiu de verdade.
    let oldest = after.iter().filter_map(updated).min();
    for prev in before.iter().filter(|item| !current.contains(item.id.as_str())) {
        let left = after.len() < limit || matches!((updated(prev), oldest), (Some(when), Some(oldest)) if when > oldest);
        if left {
            out.push(change(prev, K::Removed, None, None, at));
        }
    }
    out
}

/// `updated_at` como data: o texto não compara direito (o Azure DevOps corta os zeros das frações,
/// `…:08.97Z` contra `…:08.971Z`).
fn updated(item: &WorkItem) -> Option<DateTime<chrono::FixedOffset>> {
    DateTime::parse_from_rfc3339(item.updated_at.as_deref()?).ok()
}

/// Menções que não estavam na leitura anterior.
pub fn new_mentions(before: &[WorkItem], after: &[WorkItem], at: DateTime<Utc>) -> Vec<WorkItemChange> {
    let old: HashSet<&str> = before.iter().map(|item| item.id.as_str()).collect();
    after
        .iter()
        .filter(|item| !old.contains(item.id.as_str()))
        .map(|item| change(item, WorkItemChangeKind::Mentioned, None, None, at))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use WorkItemChangeKind as K;

    fn item(id: &str, updated: &str) -> WorkItem {
        WorkItem {
            provider: ProviderId::new("azure_devops").unwrap(),
            id: id.into(),
            title: format!("item {id}"),
            kind: Some("Bug".into()),
            state: Some("Active".into()),
            url: format!("https://dev.azure.com/o/p/_workitems/edit/{id}"),
            labels: Vec::new(),
            assignees: vec!["Ana".into()],
            updated_at: Some(updated.into()),
            column: Some("Doing".into()),
            body: None,
            parent: None,
            children: Vec::new(),
            comments: Vec::new(),
            attachments: Vec::new(),
            priority: None,
            blocked: false,
            blocked_reason: None,
            state_changed_at: None,
            due_at: None,
            comment_count: Some(1),
            sprint: None,
            created_by: None,
            created_at: None,
            related: Vec::new(),
            pulls: Vec::new(),
        }
    }

    fn kinds(changes: &[WorkItemChange]) -> Vec<(String, K)> {
        changes.iter().map(|c| (c.id.clone(), c.kind)).collect()
    }

    #[test]
    fn item_antigo_que_entra_na_janela_cheia_nao_e_novo() {
        // Teto 2: o 1 saiu, e o 3 (mais antigo que tudo o que estava na lista) só entrou na janela.
        let before = [item("1", "2026-01-03T00:00:00Z"), item("2", "2026-01-02T00:00:00Z")];
        let after = [item("2", "2026-01-02T00:00:00Z"), item("3", "2026-01-01T00:00:00Z")];
        assert_eq!(kinds(&diff(&before, &after, 2, Utc::now())), [("1".to_owned(), K::Removed)]);
        // Um item de verdade novo (mais recente) entra.
        let after = [item("4", "2026-01-04T00:00:00Z"), item("2", "2026-01-02T00:00:00Z")];
        assert!(kinds(&diff(&before, &after, 2, Utc::now())).contains(&("4".to_owned(), K::Added)));
    }

    #[test]
    fn datas_com_fracoes_diferentes_comparam_como_datas() {
        // Em texto, `.97Z` > `.971Z`; como data, .970 < .971.
        let before = [item("1", "2026-01-01T00:00:08.97Z"), item("2", "2026-01-01T00:00:09Z")];
        let after = [item("2", "2026-01-01T00:00:09Z"), item("3", "2026-01-01T00:00:08.971Z")];
        let changes = kinds(&diff(&before, &after, 2, Utc::now()));
        assert!(!changes.contains(&("1".to_owned(), K::Removed)), "{changes:?}");
    }

    #[test]
    fn aponta_campos_que_mudaram_e_ignora_a_revisao() {
        let before = [item("1", "2026-12-01T10:00:00Z"), item("2", "2026-12-01T09:00:00Z")];
        let mut moved = item("1", "2026-12-01T11:00:00Z");
        moved.state = Some("Resolved".into());
        moved.column = Some("Done".into());
        moved.comment_count = Some(3);
        moved.blocked = true;
        // Só a data mudou (um bot, uma regra): nada a avisar.
        let touched = item("2", "2026-12-01T11:30:00Z");
        let changes = diff(&before, &[moved, touched], 50, Utc::now());
        assert_eq!(
            kinds(&changes),
            [("1".into(), K::State), ("1".into(), K::Column), ("1".into(), K::Blocked), ("1".into(), K::Commented)]
        );
        assert_eq!((changes[0].from.as_deref(), changes[0].to.as_deref()), (Some("Active"), Some("Resolved")));
        assert_eq!(changes[3].to.as_deref(), Some("2"));
    }

    #[test]
    fn item_novo_e_item_que_saiu_da_lista() {
        let before = [item("1", "2026-12-01T10:00:00Z"), item("2", "2026-12-01T09:00:00Z")];
        let after = [item("3", "2026-12-01T12:00:00Z"), item("1", "2026-12-01T10:00:00Z")];
        assert_eq!(kinds(&diff(&before, &after, 50, Utc::now())), [("3".into(), K::Added), ("2".into(), K::Removed)]);
    }

    #[test]
    fn com_a_lista_cheia_item_empurrado_para_fora_nao_saiu() {
        let before = [item("1", "2026-12-01T10:00:00Z"), item("2", "2026-12-01T08:00:00Z")];
        // Teto 2: o 3 mudou e empurrou o 2, que é mais antigo que o último da lista.
        let after = [item("3", "2026-12-01T12:00:00Z"), item("1", "2026-12-01T10:00:00Z")];
        assert_eq!(kinds(&diff(&before, &after, 2, Utc::now())), [("3".into(), K::Added)]);
        // O 1 é mais recente que o último que ficou: saiu de verdade (fechado, por exemplo). O 4, mais antigo
        // que tudo o que a lista cheia mostrava, já existia: só entrou na janela.
        let after = [item("3", "2026-12-01T12:00:00Z"), item("4", "2026-12-01T07:00:00Z")];
        assert_eq!(
            kinds(&diff(&before, &after, 2, Utc::now())),
            [("3".into(), K::Added), ("1".into(), K::Removed), ("2".into(), K::Removed)]
        );
    }

    #[test]
    fn comentario_conta_so_quando_o_numero_sobe() {
        let before = [item("1", "2026-12-01T10:00:00Z")];
        let mut fewer = item("1", "2026-12-01T11:00:00Z");
        fewer.comment_count = Some(0);
        assert!(diff(&before, &[fewer], 50, Utc::now()).is_empty());
        let mut unknown = item("1", "2026-12-01T11:00:00Z");
        unknown.comment_count = None;
        assert!(diff(&before, &[unknown], 50, Utc::now()).is_empty());
    }

    #[test]
    fn responsavel_e_prazo_mudam_com_o_valor_antigo() {
        let before = [item("1", "2026-12-01T10:00:00Z")];
        let mut after = item("1", "2026-12-01T11:00:00Z");
        after.assignees = vec!["Bia".into()];
        after.due_at = Some("2026-12-10T00:00:00Z".into());
        let changes = diff(&before, &[after], 50, Utc::now());
        assert_eq!(kinds(&changes), [("1".into(), K::Assignee), ("1".into(), K::Due)]);
        assert_eq!((changes[0].from.as_deref(), changes[0].to.as_deref()), (Some("Ana"), Some("Bia")));
        assert_eq!((changes[1].from.as_deref(), changes[1].to.as_deref()), (None, Some("2026-12-10T00:00:00Z")));
    }

    #[test]
    fn mencao_nova_e_so_a_que_nao_estava_antes() {
        let before = [item("1", "2026-12-01T10:00:00Z")];
        let after = [item("2", "2026-12-01T12:00:00Z"), item("1", "2026-12-01T10:00:00Z")];
        assert_eq!(kinds(&new_mentions(&before, &after, Utc::now())), [("2".into(), K::Mentioned)]);
    }
}
