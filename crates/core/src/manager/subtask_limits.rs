//! Os limites de orquestração que o usuário muda no app: subtarefas simultâneas (`max_active`), níveis (`max_depth`),
//! criadas por árvore (`max_tree_tasks`) e esperas abertas por conversa (`max_watches`, ADR 0079) e turnos que os achados
//! de uma subtarefa abrem (`max_finding_wakes`, ADR 0093).
//!
//! - **Precedência:** ambiente, depois o salvo (chave [`KEY`] em `settings`), depois o padrão. Só conta como ambiente a
//!   variável com valor válido ([`Limits::pinned`]). O campo dela recusa mudança, e o valor salvo antes fica guardado
//!   para quando ela sair.
//! - **Vale na hora:** `Inner.limits` tem sempre o valor em uso, e quem confere um limite o lê no momento
//!   ([`Manager::limits`]), sem guardar cópia. As subtarefas na fila são acordadas ([`super::slots`]). Baixar um limite
//!   não encerra nada.
//! - **Ferramentas de delegação:** o daemon confere o nível em cada `tools/list` e `tools/call`. A CLI de uma sessão
//!   viva já aberta pode ficar com a lista que leu ao abrir: com menos níveis, a chamada é recusada na hora; com mais,
//!   a tarefa pode só ver as ferramentas quando o processo reabrir.
//! - `Inner.saving_limits` faz uma gravação por vez (duas janelas mudando campos diferentes) e `Inner.limits` é trava
//!   folha: ninguém espera outra coisa com ela na mão.

use serde::{Deserialize, Deserializer, Serialize};

use crate::model::BusMessage;
use crate::store::Store;

use super::{Limits, Manager, ManagerError, Result};

/// Chave na tabela `settings`.
const KEY: &str = "subtask_limits";

/// Quais dos limites vêm do ambiente do daemon.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PinnedLimits {
    pub max_active: bool,
    pub max_depth: bool,
    pub max_tree_tasks: bool,
    pub max_watches: bool,
    pub max_finding_wakes: bool,
}

/// O que se aceita salvar em cada limite. O ambiente não passa por aqui.
struct Rule {
    label: &'static str,
    env_var: &'static str,
    min: u32,
    max: u32,
}

// Com 0 simultâneas nenhuma subtarefa abriria. Nos outros, 0 não deixa delegar ou esperar.
const ACTIVE: Rule = Rule { label: "subtarefas simultâneas", env_var: "AV_MAX_SUBTASKS", min: 1, max: 100 };
const DEPTH: Rule = Rule { label: "níveis de subtarefas", env_var: "AV_MAX_DEPTH", min: 0, max: 10 };
const TREE: Rule = Rule { label: "subtarefas por árvore", env_var: "AV_MAX_TREE_TASKS", min: 0, max: 1000 };
const WATCHES: Rule = Rule { label: "esperas por conversa", env_var: "AV_MAX_WATCHES", min: 0, max: 50 };
const WAKES: Rule = Rule { label: "turnos abertos por achados", env_var: "AV_MAX_FINDING_WAKES", min: 0, max: 20 };

/// Um limite como o app o mostra.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SubtaskLimit {
    /// O valor em uso.
    pub value: u32,
    /// O que está salvo no banco; `null` sem escolha. Com `locked`, está guardado mas não vale.
    pub saved: Option<u32>,
    pub default: u32,
    /// A faixa aceita ao salvar.
    pub min: u32,
    pub max: u32,
    pub env_var: String,
    /// A variável está definida com um valor válido: ela vale, e o campo não muda pela API.
    pub locked: bool,
}

/// Os limites (`subtask_limits` de `GET /api/system` e a resposta de `PUT /api/subtask-limits`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SubtaskLimits {
    pub max_active: SubtaskLimit,
    pub max_depth: SubtaskLimit,
    pub max_tree_tasks: SubtaskLimit,
    pub max_watches: SubtaskLimit,
    pub max_finding_wakes: SubtaskLimit,
}

/// O corpo de `PUT /api/subtask-limits`: campo ausente não muda, `null` volta ao padrão.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SubtaskLimitsPatch {
    #[serde(deserialize_with = "present")]
    pub max_active: Option<Option<i64>>,
    #[serde(deserialize_with = "present")]
    pub max_depth: Option<Option<i64>>,
    #[serde(deserialize_with = "present")]
    pub max_tree_tasks: Option<Option<i64>>,
    #[serde(deserialize_with = "present")]
    pub max_watches: Option<Option<i64>>,
    #[serde(deserialize_with = "present")]
    pub max_finding_wakes: Option<Option<i64>>,
}

/// Distingue o `null` do campo ausente.
fn present<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<i64>>, D::Error> {
    Option::deserialize(d).map(Some)
}

/// O que o usuário escolheu, como fica no banco.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    #[serde(skip_serializing_if = "Option::is_none")]
    max_active: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_depth: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tree_tasks: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_watches: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_finding_wakes: Option<u32>,
}

impl Rule {
    fn accepts(&self, value: u32) -> bool {
        (self.min..=self.max).contains(&value)
    }

    fn change(&self, saved: &mut Option<u32>, asked: Option<Option<i64>>, locked: bool) -> Result<()> {
        let Some(asked) = asked else { return Ok(()) };
        if locked {
            return Err(ManagerError::Conflict(format!(
                "o limite de {} vem da variável {} do ambiente do daemon; para mudá-lo aqui, tire a variável e reinicie o daemon",
                self.label, self.env_var
            )));
        }
        *saved = match asked {
            None => None,
            Some(n) => Some(u32::try_from(n).ok().filter(|n| self.accepts(*n)).ok_or_else(|| {
                ManagerError::Invalid(format!("o limite de {} vai de {} a {}", self.label, self.min, self.max))
            })?),
        };
        Ok(())
    }

    fn describe(&self, value: u32, saved: Option<u32>, default: u32, locked: bool) -> SubtaskLimit {
        SubtaskLimit { value, saved, default, min: self.min, max: self.max, env_var: self.env_var.into(), locked }
    }
}

impl Saved {
    /// Sem um valor fora da faixa (de outra versão ou editado à mão): vale como não escolhido.
    fn read(store: &Store) -> anyhow::Result<Self> {
        let saved: Self = store.setting(KEY)?.and_then(|data| serde_json::from_str(&data).ok()).unwrap_or_default();
        Ok(Self {
            max_active: saved.max_active.filter(|n| ACTIVE.accepts(*n)),
            max_depth: saved.max_depth.filter(|n| DEPTH.accepts(*n)),
            max_tree_tasks: saved.max_tree_tasks.filter(|n| TREE.accepts(*n)),
            max_watches: saved.max_watches.filter(|n| WATCHES.accepts(*n)),
            max_finding_wakes: saved.max_finding_wakes.filter(|n| WAKES.accepts(*n)),
        })
    }

    /// Os limites da subida com o que foi salvo por cima, menos no que o ambiente define.
    fn over(self, startup: Limits) -> Limits {
        let pinned = startup.pinned;
        Limits {
            max_active: self.max_active.filter(|_| !pinned.max_active).map_or(startup.max_active, |n| n as usize),
            max_depth: self.max_depth.filter(|_| !pinned.max_depth).unwrap_or(startup.max_depth),
            max_tree_tasks: self.max_tree_tasks.filter(|_| !pinned.max_tree_tasks).map_or(startup.max_tree_tasks, |n| n as usize),
            max_watches: self.max_watches.filter(|_| !pinned.max_watches).unwrap_or(startup.max_watches),
            max_finding_wakes: self.max_finding_wakes.filter(|_| !pinned.max_finding_wakes).unwrap_or(startup.max_finding_wakes),
            ..startup
        }
    }
}

/// Os limites em uso na subida do daemon.
pub(super) fn at_startup(store: &Store, startup: Limits) -> anyhow::Result<Limits> {
    Ok(Saved::read(store)?.over(startup))
}

impl Manager {
    /// Os limites, com o que está salvo e o que o ambiente trava.
    pub fn subtask_limits(&self) -> Result<SubtaskLimits> {
        Ok(self.describe_subtask_limits(Saved::read(&self.inner.store)?))
    }

    /// Salva os campos do pedido e aplica na hora. Um campo recusado não deixa nenhum mudar.
    pub fn set_subtask_limits(&self, patch: SubtaskLimitsPatch) -> Result<SubtaskLimits> {
        let _one = self.inner.saving_limits.lock().unwrap_or_else(|p| p.into_inner());
        let pinned = self.inner.startup_limits.pinned;
        let before = Saved::read(&self.inner.store)?;
        let mut saved = before;
        ACTIVE.change(&mut saved.max_active, patch.max_active, pinned.max_active)?;
        DEPTH.change(&mut saved.max_depth, patch.max_depth, pinned.max_depth)?;
        TREE.change(&mut saved.max_tree_tasks, patch.max_tree_tasks, pinned.max_tree_tasks)?;
        WATCHES.change(&mut saved.max_watches, patch.max_watches, pinned.max_watches)?;
        WAKES.change(&mut saved.max_finding_wakes, patch.max_finding_wakes, pinned.max_finding_wakes)?;
        if saved != before {
            self.save_setting(KEY, &saved)?;
            *self.inner.limits.write().unwrap_or_else(|p| p.into_inner()) = saved.over(self.inner.startup_limits);
            // Depois de gravar: quem acorda já lê o limite novo.
            self.inner.subtask_slots.limit_changed();
            self.publish(BusMessage::SubtaskLimitsChanged);
        }
        Ok(self.describe_subtask_limits(saved))
    }

    fn describe_subtask_limits(&self, saved: Saved) -> SubtaskLimits {
        // O ambiente não tem teto: um valor enorme aparece como o maior que cabe.
        let small = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let startup = self.inner.startup_limits;
        let (now, default, pinned) = (saved.over(startup), Limits::default(), startup.pinned);
        SubtaskLimits {
            max_active: ACTIVE.describe(small(now.max_active), saved.max_active, small(default.max_active), pinned.max_active),
            max_depth: DEPTH.describe(now.max_depth, saved.max_depth, default.max_depth, pinned.max_depth),
            max_tree_tasks: TREE.describe(
                small(now.max_tree_tasks), saved.max_tree_tasks, small(default.max_tree_tasks), pinned.max_tree_tasks,
            ),
            max_watches: WATCHES.describe(now.max_watches, saved.max_watches, default.max_watches, pinned.max_watches),
            max_finding_wakes: WAKES.describe(
                now.max_finding_wakes, saved.max_finding_wakes, default.max_finding_wakes, pinned.max_finding_wakes,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn env(vars: &[(&str, &str)]) -> Limits {
        let vars: HashMap<String, String> = vars.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        Limits::from_vars(|name| vars.get(name).cloned())
    }

    fn open(path: &std::path::Path, limits: Limits) -> Manager {
        Manager::with_limits(Store::open(path).unwrap(), HashMap::new(), limits).unwrap()
    }

    fn three(m: &Manager) -> (usize, u32, usize) {
        let l = m.limits();
        (l.max_active, l.max_depth, l.max_tree_tasks)
    }

    fn patch(value: serde_json::Value) -> SubtaskLimitsPatch {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn ambiente_vale_mais_que_o_banco_que_vale_mais_que_o_padrao() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("av.db");
        let m = open(&db, env(&[]));
        assert_eq!(three(&m), (10, 2, 50));
        m.set_subtask_limits(patch(serde_json::json!({ "max_active": 7, "max_depth": 3, "max_tree_tasks": 80 }))).unwrap();
        assert_eq!(three(&m), (7, 3, 80));
        drop(m);

        // O salvo sobrevive a reabrir, menos no que o ambiente define; ali ele fica guardado.
        let m = open(&db, env(&[("AV_MAX_SUBTASKS", " 5 "), ("AV_MAX_DEPTH", "abc"), ("AV_MAX_TREE_TASKS", "")]));
        assert_eq!(three(&m), (5, 3, 80));
        let shown = m.subtask_limits().unwrap();
        assert_eq!((shown.max_active.value, shown.max_active.saved, shown.max_active.locked), (5, Some(7), true));
        assert!(!shown.max_depth.locked && !shown.max_tree_tasks.locked, "variável inválida ou vazia não trava");
        for refused in [serde_json::json!({ "max_active": 9 }), serde_json::json!({ "max_active": null, "max_depth": 1 })] {
            let err = m.set_subtask_limits(patch(refused)).unwrap_err();
            assert!(matches!(&err, ManagerError::Conflict(why) if why.contains("AV_MAX_SUBTASKS")), "{err}");
        }
        assert_eq!(three(&m), (5, 3, 80), "o pedido recusado não muda nem o campo livre");
        drop(m);

        // Sem a variável, o salvo volta a valer; `null` volta ao padrão só no campo pedido.
        let m = open(&db, env(&[]));
        assert_eq!(three(&m), (7, 3, 80));
        m.set_subtask_limits(patch(serde_json::json!({ "max_active": null }))).unwrap();
        assert_eq!(three(&m), (10, 3, 80));
    }

    #[test]
    fn validade_do_estado_dos_repositorios_le_a_variavel() {
        let secs = |vars: &[(&str, &str)]| env(vars).repo_status_secs;
        assert_eq!(secs(&[]), 180);
        assert_eq!(secs(&[("AV_REPO_STATUS_SECS", "0")]), 0);
        assert_eq!(secs(&[("AV_REPO_STATUS_SECS", " 30 ")]), 30);
        assert_eq!(secs(&[("AV_REPO_STATUS_SECS", "")]), 180);
    }

    #[test]
    fn zero_no_ambiente_segue_valendo_como_antes() {
        let l = env(&[("AV_MAX_SUBTASKS", "0"), ("AV_MAX_DEPTH", "0"), ("AV_MAX_TREE_TASKS", "0")]);
        assert_eq!((l.max_active, l.max_depth, l.max_tree_tasks), (1, 0, 0));
        assert_eq!(l.pinned, PinnedLimits { max_active: true, max_depth: true, max_tree_tasks: true, max_watches: false, max_finding_wakes: false });
    }

    #[test]
    fn valores_fora_da_faixa_sao_recusados_sem_salvar_nada() {
        let m = Manager::with_limits(Store::in_memory().unwrap(), HashMap::new(), env(&[])).unwrap();
        let mut bus = m.subscribe();
        for bad in [
            serde_json::json!({ "max_active": 0 }),
            serde_json::json!({ "max_active": 101 }),
            serde_json::json!({ "max_depth": -1 }),
            serde_json::json!({ "max_depth": 11 }),
            serde_json::json!({ "max_active": 3, "max_tree_tasks": 1001 }),
        ] {
            let err = m.set_subtask_limits(patch(bad.clone())).unwrap_err();
            assert!(matches!(err, ManagerError::Invalid(_)), "{bad}: {err}");
        }
        for bad in [serde_json::json!({ "max_active": 2.5 }), serde_json::json!({ "max_active": "3" }), serde_json::json!({ "outro": 1 })] {
            assert!(serde_json::from_value::<SubtaskLimitsPatch>(bad).is_err());
        }
        assert_eq!(three(&m), (10, 2, 50));
        assert!(bus.try_recv().is_err());
        m.set_subtask_limits(patch(serde_json::json!({ "max_depth": 0, "max_tree_tasks": 0 }))).unwrap();
        assert_eq!(three(&m), (10, 0, 0));
        assert!(matches!(bus.try_recv(), Ok(BusMessage::SubtaskLimitsChanged)));
        // Um valor gravado fora da faixa vale como não escolhido.
        m.inner.store.set_setting(KEY, r#"{"max_active":0,"max_depth":1}"#).unwrap();
        let shown = m.subtask_limits().unwrap();
        assert_eq!((shown.max_active.value, shown.max_active.saved, shown.max_depth.value), (10, None, 1));
    }
}
