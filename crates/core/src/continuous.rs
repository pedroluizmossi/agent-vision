//! Trabalho contínuo por projeto (ADR 0045): a regra pura que decide, para cada tarefa planejada, se o daemon
//! a inicia sozinho e por quê. O `Manager` junta os dados e executa (`manager/work/continuous.rs`).
//!
//! - **Só o que foi autorizado.** A política diz as fontes (`local` ou o id do provedor do item trazido), os dias,
//!   o horário e o teto por hora. Fora disso, a decisão é pular, com o motivo.
//! - **Nada retroativo.** O que já existia quando a política saiu de `off` (ou quando a fonte foi autorizada) fica
//!   marcado como anterior e nunca dispara. Só uma versão nova da demanda dispara.
//! - **Uma demanda, um objetivo.** A chave é projeto + origem + versão ([`version`]: o conteúdo do pedido, não o
//!   estado do item). Uma versão que já abriu execução não abre outra, nem depois de falhar.
//! - **Simulação.** Em `simulate` as mesmas decisões são calculadas e mostradas, e nada inicia.
//! - **Um caminho por demanda externa.** Um item trazido de fora que um bot já atendeu (o gatilho
//!   `work_item_added`, pelo `client_ref` `bot:…:item:{chave}`) não abre outra execução por aqui
//!   ([`Responsible::Automation`]); o gatilho, do lado dele, pula o item que o trabalho contínuo já iniciou.
//! - **Assentar antes de iniciar.** A versão só dispara depois de `quiet_secs` sem mudar: quem ainda está
//!   escrevendo o item não tem a execução aberta no meio.

use chrono::{DateTime, Datelike, NaiveDateTime, Timelike, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::work::{WorkFields, WorkKind};

/// Fonte dos itens criados no próprio agent-vision.
pub const LOCAL: &str = "local";
pub const MAX_SOURCES: usize = 20;
pub const MAX_QUIET_SECS: u32 = 86_400;
/// Teto por hora quando o daemon não tem um (`AV_BOT_RUNS_PER_HOUR=0`).
pub const MAX_PER_HOUR: u32 = 60;
/// Quantas decisões a tela recebe.
pub const MAX_DECISIONS: usize = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum ContinuousMode {
    #[default]
    Off,
    /// Calcula e mostra, sem iniciar nada.
    Simulate,
    Active,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContinuousPolicy {
    #[serde(default)]
    pub mode: ContinuousMode,
    /// Quem executa. Sem preset, os padrões do projeto.
    #[serde(default)]
    pub preset_id: Option<Uuid>,
    /// Fontes autorizadas: [`LOCAL`] ou o id do provedor. Vazio não autoriza nenhuma.
    #[serde(default = "local_only")]
    pub sources: Vec<String>,
    /// Dias da semana, 0 = segunda. Vazio vale todos.
    #[serde(default)]
    pub days: Vec<u8>,
    /// Hora local em que a janela abre e fecha (a de fechar não entra). Iguais valem o dia inteiro.
    #[serde(default)]
    pub from_hour: u8,
    #[serde(default)]
    pub to_hour: u8,
    #[serde(default = "default_per_hour")]
    pub per_hour: u32,
    /// Segundos sem mudança antes de uma demanda disparar.
    #[serde(default = "default_quiet")]
    pub quiet_secs: u32,
    /// Quando a política saiu de `off`. Só o daemon grava.
    #[serde(default)]
    #[ts(optional)]
    pub since: Option<DateTime<Utc>>,
}

fn local_only() -> Vec<String> { vec![LOCAL.to_owned()] }
fn default_per_hour() -> u32 { 2 }
fn default_quiet() -> u32 { 120 }

impl Default for ContinuousPolicy {
    fn default() -> Self {
        Self {
            mode: ContinuousMode::Off, preset_id: None, sources: local_only(), days: Vec::new(),
            from_hour: 0, to_hour: 0, per_hour: default_per_hour(), quiet_secs: default_quiet(), since: None,
        }
    }
}

impl ContinuousPolicy {
    /// Confere os campos que não dependem do cadastro. `cap` é o teto por hora do daemon.
    pub fn validate(&self, cap: u32) -> Result<(), String> {
        if self.sources.len() > MAX_SOURCES
            || self.sources.iter().any(|s| s.is_empty() || s.len() > 64 || s.chars().any(char::is_control))
        {
            return Err("fontes inválidas".into());
        }
        let mut sources = self.sources.clone();
        sources.sort();
        sources.dedup();
        if sources.len() != self.sources.len() { return Err("fonte repetida".into()); }
        if self.days.iter().any(|d| *d > 6) { return Err("dia da semana inválido (0 a 6, segunda é 0)".into()); }
        if self.from_hour > 23 || self.to_hour > 23 { return Err("hora inválida (0 a 23)".into()); }
        if self.per_hour == 0 || self.per_hour > cap { return Err(format!("o teto por hora vai de 1 a {cap}")); }
        if self.quiet_secs > MAX_QUIET_SECS { return Err("a espera vai até 24 horas".into()); }
        Ok(())
    }

    /// Se `now`, na hora local, está dentro dos dias e do horário autorizados. A janela pode virar a meia-noite, e a madrugada
    /// é do dia em que ela abriu.
    pub fn open_at(&self, now: NaiveDateTime) -> bool {
        let hour = u8::try_from(now.hour()).unwrap_or(0);
        let today = u8::try_from(now.weekday().num_days_from_monday()).unwrap_or(0);
        let day = if self.from_hour > self.to_hour && hour < self.to_hour { (today + 6) % 7 } else { today };
        if !self.days.is_empty() && !self.days.contains(&day) { return false; }
        match self.from_hour.cmp(&self.to_hour) {
            std::cmp::Ordering::Equal => true,
            std::cmp::Ordering::Less => hour >= self.from_hour && hour < self.to_hour,
            std::cmp::Ordering::Greater => hour >= self.from_hour || hour < self.to_hour,
        }
    }
}

/// A versão da demanda: muda quando o pedido muda, não quando o item anda.
pub fn version(kind: WorkKind, fields: &WorkFields) -> String {
    let body = serde_json::json!([kind, fields.title, fields.description, fields.criteria, fields.dependencies, fields.diagnose_first]);
    Sha256::digest(body.to_string().as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// O que o daemon já registrou sobre uma versão.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum ContinuousOutcome {
    /// Já existia quando a política (ou a fonte) foi ligada.
    Baseline,
    /// Vista, esperando assentar ou a vez.
    Observed,
    Started,
    /// A abertura da execução falhou. Não insiste.
    Failed,
}

impl ContinuousOutcome {
    pub fn as_str(self) -> &'static str {
        match self { Self::Baseline => "baseline", Self::Observed => "observed", Self::Started => "started", Self::Failed => "failed" }
    }
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text { "baseline" => Self::Baseline, "observed" => Self::Observed, "started" => Self::Started, "failed" => Self::Failed, _ => return None })
    }
}

/// Quem responde pelo item agora.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Responsible {
    None,
    /// A execução do próprio item ainda não assentou.
    Active,
    /// A feature ou o épico acima tem uma coordenadora: delegar é com ela.
    Coordinated,
    /// Um bot já atendeu o item externo (gatilho `work_item_added`).
    Automation,
}

/// Uma tarefa em aberto, com o que a decisão precisa.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub item: Uuid,
    pub title: String,
    pub kind: WorkKind,
    pub source: String,
    pub origin: String,
    pub version: String,
    pub responsible: Responsible,
    /// Dependência sem aceite, ou outro bloqueio do planejamento.
    pub blocked: bool,
    pub seen: Option<(ContinuousOutcome, DateTime<Utc>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum ContinuousReason {
    /// Dentro da política: inicia (ou iniciaria, em simulação).
    Ready,
    /// Anterior à política: nada dispara pelo passado.
    Baseline,
    /// Esta versão já abriu uma execução.
    Done,
    /// A abertura falhou e não se repete.
    Failed,
    /// Só tarefas: feature e épico seguem pelo assistente.
    Kind,
    /// Fonte não autorizada.
    Source,
    /// Dependência sem aceite.
    Blocked,
    /// O item já tem responsável ativo.
    Overlap,
    /// A feature acima tem coordenadora.
    Coordinated,
    /// Um bot já atendeu a demanda externa.
    Automation,
    Paused,
    /// Fora dos dias ou do horário.
    Window,
    /// A demanda mudou há pouco.
    Settling,
    /// Teto por hora.
    Cap,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContinuousDecision {
    pub item: Uuid,
    pub title: String,
    pub source: String,
    pub origin: String,
    pub version: String,
    pub start: bool,
    pub reason: ContinuousReason,
}

/// O que a tela recebe: a política, o teto do daemon, as decisões de agora e o que já foi aberto.
#[derive(Clone, Debug, Deserialize, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContinuousState {
    pub policy: ContinuousPolicy,
    pub cap: u32,
    /// O projeto está pausado.
    pub paused: bool,
    /// O relógio do daemon está ligado (`AV_SCHEDULES`).
    pub clock: bool,
    pub decisions: Vec<ContinuousDecision>,
    pub runs: Vec<ContinuousRun>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ContinuousRun {
    pub origin: String,
    pub version: String,
    pub title: String,
    pub at: DateTime<Utc>,
    pub outcome: ContinuousOutcome,
    #[ts(optional)]
    pub task: Option<Uuid>,
    #[ts(optional)]
    pub detail: Option<String>,
}

/// As decisões, na ordem dos candidatos. `started` são as execuções abertas na última hora.
pub fn plan(
    policy: &ContinuousPolicy, paused: bool, local: NaiveDateTime, now: DateTime<Utc>, started: usize, candidates: &[Candidate],
) -> Vec<ContinuousDecision> {
    let open = policy.open_at(local);
    let mut room = (policy.per_hour as usize).saturating_sub(started);
    candidates.iter().map(|c| {
        let reason = match (c.seen, c.responsible) {
            (Some((ContinuousOutcome::Baseline, _)), _) => ContinuousReason::Baseline,
            (Some((ContinuousOutcome::Started, _)), _) => ContinuousReason::Done,
            (Some((ContinuousOutcome::Failed, _)), _) => ContinuousReason::Failed,
            (_, Responsible::Active) => ContinuousReason::Overlap,
            (_, Responsible::Coordinated) => ContinuousReason::Coordinated,
            (_, Responsible::Automation) => ContinuousReason::Automation,
            _ if c.kind != WorkKind::Task => ContinuousReason::Kind,
            _ if !policy.sources.contains(&c.source) => ContinuousReason::Source,
            _ if c.blocked => ContinuousReason::Blocked,
            _ if paused => ContinuousReason::Paused,
            _ if !open => ContinuousReason::Window,
            (seen, _) if seen.is_none_or(|(_, at)| (now - at).num_seconds() < i64::from(policy.quiet_secs)) && policy.quiet_secs > 0 => {
                ContinuousReason::Settling
            }
            _ if room == 0 => ContinuousReason::Cap,
            _ => {
                room -= 1;
                ContinuousReason::Ready
            }
        };
        ContinuousDecision {
            item: c.item, title: c.title.clone(), source: c.source.clone(), origin: c.origin.clone(),
            version: c.version.clone(), start: reason == ContinuousReason::Ready, reason,
        }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn candidate(title: &str) -> Candidate {
        Candidate {
            item: Uuid::new_v4(), title: title.into(), kind: WorkKind::Task, source: LOCAL.into(),
            origin: format!("local:{title}"), version: "v1".into(), responsible: Responsible::None, blocked: false,
            seen: None,
        }
    }

    fn at(day: u32, hour: u32) -> NaiveDateTime {
        // 2026-12-14 é uma segunda.
        NaiveDate::from_ymd_opt(2026, 12, 14 + day).unwrap().and_hms_opt(hour, 0, 0).unwrap()
    }

    #[test]
    fn a_janela_respeita_dias_e_vira_a_meia_noite() {
        let mut p = ContinuousPolicy { from_hour: 22, to_hour: 6, ..Default::default() };
        assert!(p.open_at(at(0, 23)) && p.open_at(at(0, 5)) && !p.open_at(at(0, 6)) && !p.open_at(at(0, 12)));
        p = ContinuousPolicy { from_hour: 9, to_hour: 18, days: vec![0, 1], ..Default::default() };
        assert!(p.open_at(at(0, 9)) && !p.open_at(at(0, 18)) && !p.open_at(at(2, 10)));
        assert!(ContinuousPolicy::default().open_at(at(6, 3)), "sem janela vale sempre");
        // De segunda a sexta, das 22h às 6h: a madrugada é da noite em que a janela abriu.
        p = ContinuousPolicy { from_hour: 22, to_hour: 6, days: vec![0, 1, 2, 3, 4], ..Default::default() };
        assert!(p.open_at(at(4, 23)) && p.open_at(at(5, 2)), "a noite de sexta vai até sábado cedo");
        assert!(!p.open_at(at(0, 2)) && !p.open_at(at(5, 23)), "a noite de domingo não foi marcada");
    }

    #[test]
    fn cada_motivo_de_pular_tem_precedencia_e_o_teto_conta_as_ja_abertas() {
        let now = Utc::now();
        let old = Some((ContinuousOutcome::Observed, now - chrono::Duration::hours(1)));
        let policy = ContinuousPolicy { mode: ContinuousMode::Active, per_hour: 2, ..Default::default() };
        let mut list = vec![candidate("a"), candidate("b"), candidate("c"), candidate("d"), candidate("e"), candidate("f"), candidate("g"), candidate("h")];
        for c in &mut list { c.seen = old; }
        list[1].seen = Some((ContinuousOutcome::Baseline, now));
        list[2].source = "github".into();
        list[3].blocked = true;
        list[4].seen = None;
        list[5].responsible = Responsible::Active;
        list[6].kind = WorkKind::Feature;
        let reasons = |started| plan(&policy, false, at(0, 10), now, started, &list).into_iter().map(|d| d.reason).collect::<Vec<_>>();
        use ContinuousReason::*;
        assert_eq!(reasons(0), [Ready, Baseline, Source, Blocked, Settling, Overlap, Kind, Ready]);
        assert_eq!(reasons(1), [Ready, Baseline, Source, Blocked, Settling, Overlap, Kind, Cap]);
        assert_eq!(reasons(2)[0], Cap);
        let paused = plan(&policy, true, at(0, 10), now, 0, &list);
        assert_eq!(paused[0].reason, Paused);
        assert!(!paused.iter().any(|d| d.start));
        let closed = ContinuousPolicy { from_hour: 1, to_hour: 2, ..policy.clone() };
        assert_eq!(plan(&closed, false, at(0, 10), now, 0, &list)[0].reason, Window);
    }

    #[test]
    fn a_versao_segue_o_pedido_e_a_validacao_recusa_fora_dos_limites() {
        let fields = WorkFields { title: "A".into(), ..Default::default() };
        let same = version(WorkKind::Task, &fields);
        assert_eq!(same, version(WorkKind::Task, &fields.clone()));
        assert_ne!(same, version(WorkKind::Task, &WorkFields { description: "mais".into(), ..fields.clone() }));
        assert_eq!(same.len(), 16);
        let ok = ContinuousPolicy::default();
        assert!(ok.validate(10).is_ok());
        for bad in [
            ContinuousPolicy { per_hour: 0, ..ok.clone() }, ContinuousPolicy { per_hour: 11, ..ok.clone() },
            ContinuousPolicy { days: vec![7], ..ok.clone() }, ContinuousPolicy { to_hour: 24, ..ok.clone() },
            ContinuousPolicy { sources: vec![LOCAL.into(), LOCAL.into()], ..ok.clone() },
        ] {
            assert!(bad.validate(10).is_err(), "{bad:?}");
        }
    }
}
