//! Agendamentos (ADR 0034): rodar um bot, uma tarefa comum ou um workflow numa hora marcada, para o app inteiro. Aqui ficam os
//! tipos e o cálculo puro das próximas datas; quem grava é o `store/schedules.rs`, quem abre a execução é o
//! `Manager` (`manager/schedules.rs`) e quem acorda na hora é o `scheduler.rs` do daemon.
//!
//! - **A hora é a do computador**: o daemon passa `chrono::Local`; o cálculo recebe o fuso para ser testado.
//!   Diário e mensal guardam `"HH:MM"` local, então a execução acompanha o horário de verão: a hora que não existe
//!   naquele dia (o relógio pulou) vira a primeira hora válida depois dela; a que acontece duas vezes (o relógio
//!   voltou) vale a primeira.
//! - **Intervalo** soma `minutes` à data de referência ([`next_after`]); depois de rodar, a próxima segue a grade da
//!   hora marcada, e não a hora em que rodou ([`following`]), para não escorregar a cada volta. De
//!   [`MIN_INTERVAL_MINUTES`] a [`MAX_INTERVAL_MINUTES`].
//! - **Mensal** só aceita os dias 1 a 28: todo mês tem.
//! - [`Recurrence::normalized`] confere e deixa a recorrência na forma guardada (hora `HH:MM`, dias da semana em
//!   ordem, sem repetição); o cálculo devolve `None` para o que não passaria por ela.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Days, Duration, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Nome de um agendamento, em caracteres.
pub const MAX_NAME: usize = 60;
/// Pedido de um agendamento, em bytes.
pub const MAX_PROMPT: usize = 32_768;
/// O menor intervalo: menos que isso vira laço de tarefas.
pub const MIN_INTERVAL_MINUTES: u32 = 15;
/// O maior intervalo: 7 dias (mais que isso é diário ou mensal).
pub const MAX_INTERVAL_MINUTES: u32 = 7 * 24 * 60;
/// Quantas datas a prévia mostra (`POST /api/schedules/preview`).
pub const PREVIEW_COUNT: usize = 5;

fn yes() -> bool {
    true
}

/// Um agendamento: quando ([`Recurrence`]) e o quê ([`ScheduleTarget`]), com o resultado da última vez.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Schedule {
    pub id: Uuid,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub recurrence: Recurrence,
    pub target: ScheduleTarget,
    /// Se a hora passou com o daemon desligado ou o computador suspenso: roda uma vez ao voltar. Sem ele, a vez
    /// atrasada (mais de 2 min) é perdida.
    #[serde(default)]
    pub catch_up: bool,
    /// Não abre outra se a anterior ainda está rodando.
    #[serde(default = "yes")]
    pub skip_if_running: bool,
    /// A próxima execução; `None` quando desligado ou sem próxima (o `once` que já rodou).
    #[serde(default)]
    pub next_run: Option<DateTime<Utc>>,
    #[serde(default)]
    pub last_run: Option<DateTime<Utc>>,
    /// A tarefa aberta da última vez (a execução do bot, no alvo `bot`).
    #[serde(default)]
    pub last_task: Option<Uuid>,
    /// O estado de `last_task` agora (`None`: sem tarefa, ou apagada). Preenchido na leitura pelo `Manager`, a partir
    /// da tarefa; nunca gravado com o agendamento.
    #[serde(default)]
    pub last_status: Option<crate::model::TaskStatus>,
    /// A execução de workflow aberta da última vez, no alvo `workflow`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_workflow: Option<Uuid>,
    /// O estado de `last_workflow` agora, preenchido na leitura como o `last_status`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_workflow_status: Option<crate::workflows::WorkflowRunStatus>,
    /// Por que a última vez não abriu a tarefa (erro do alvo, ou pulada porque a anterior ainda roda).
    #[serde(default)]
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Schedule {
    /// O que o usuário escolheu, sem o que o relógio anota (a próxima vez, a última tarefa).
    pub fn input(&self) -> ScheduleInput {
        ScheduleInput {
            name: self.name.clone(),
            enabled: Some(self.enabled),
            recurrence: self.recurrence.clone(),
            target: self.target.clone(),
            catch_up: Some(self.catch_up),
            skip_if_running: Some(self.skip_if_running),
        }
    }
}

/// Quando um agendamento roda.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "every", rename_all = "snake_case")]
pub enum Recurrence {
    /// Uma vez só; depois de rodar, o agendamento se desliga.
    Once { at: DateTime<Utc> },
    /// A cada N minutos (de [`MIN_INTERVAL_MINUTES`] a [`MAX_INTERVAL_MINUTES`]).
    Interval { minutes: u32 },
    /// Hora local `"HH:MM"` do computador; `weekdays` 1 = segunda … 7 = domingo; vazio = todo dia.
    Daily {
        time: String,
        #[serde(default)]
        weekdays: Vec<u8>,
    },
    /// Dia 1..=28 do mês, hora local `"HH:MM"`.
    Monthly { day: u8, time: String },
}

/// O que um agendamento abre.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleTarget {
    /// Pede ao bot (`Manager::bot_run`, origem `schedule`); o pedido pode ficar vazio se a missão bastar.
    Bot {
        bot_id: Uuid,
        #[serde(default)]
        prompt: String,
    },
    /// Tarefa comum num projeto, com um preset (ou os padrões do projeto).
    Task {
        project_id: Uuid,
        #[serde(default)]
        preset_id: Option<Uuid>,
        prompt: String,
    },
    /// Um workflow da biblioteca, num projeto, com as entradas dele.
    Workflow {
        project_id: Uuid,
        /// O `name` do workflow.
        workflow: String,
        #[serde(default)]
        inputs: BTreeMap<String, String>,
    },
}

impl ScheduleTarget {
    pub fn prompt(&self) -> &str {
        match self {
            Self::Bot { prompt, .. } | Self::Task { prompt, .. } => prompt,
            Self::Workflow { .. } => "",
        }
    }
}

/// O que o usuário manda ao criar ou editar um agendamento. Sem `enabled`, `catch_up` ou `skip_if_running`, vale o
/// que o agendamento já tinha (ou o padrão, ao criar: ligado, sem recuperar e pulando se a anterior roda).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ScheduleInput {
    pub name: String,
    #[serde(default)]
    #[ts(optional)]
    pub enabled: Option<bool>,
    pub recurrence: Recurrence,
    pub target: ScheduleTarget,
    #[serde(default)]
    #[ts(optional)]
    pub catch_up: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub skip_if_running: Option<bool>,
}

/// `"HH:MM"` (a hora pode vir com um dígito); segundos não.
pub fn parse_time(text: &str) -> Option<NaiveTime> {
    let (hour, minute) = text.trim().split_once(':')?;
    let digits = |part: &str, max: usize| (1..=max).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    if !digits(hour, 2) || minute.len() != 2 || !digits(minute, 2) {
        return None;
    }
    NaiveTime::from_hms_opt(hour.parse().ok()?, minute.parse().ok()?, 0)
}

impl Recurrence {
    /// A recorrência em frase: `todo dia às 09:00`, `dias úteis às 09:00`, `a cada 30 min`...
    pub fn text(&self) -> String {
        const DAYS: [&str; 7] = ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"];
        match self {
            Self::Once { at } => format!("uma vez, {}", at.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M")),
            Self::Interval { minutes } => match minutes {
                m if m % (24 * 60) == 0 => format!("a cada {} d", m / (24 * 60)),
                m if m % 60 == 0 => format!("a cada {} h", m / 60),
                m => format!("a cada {m} min"),
            },
            Self::Daily { time, weekdays } => {
                let mut days = weekdays.clone();
                days.sort_unstable();
                days.dedup();
                let when = match days.as_slice() {
                    [] | [1, 2, 3, 4, 5, 6, 7] => "todo dia".to_owned(),
                    [1, 2, 3, 4, 5] => "dias úteis".to_owned(),
                    [6, 7] => "fins de semana".to_owned(),
                    list => list.iter().filter_map(|d| DAYS.get(usize::from(*d).wrapping_sub(1))).copied().collect::<Vec<_>>().join(", "),
                };
                format!("{when} às {time}")
            }
            Self::Monthly { day, time } => format!("todo dia {day} às {time}"),
        }
    }

    /// Confere e devolve a forma guardada: hora `HH:MM`, dias da semana em ordem e sem repetição. O erro é a frase
    /// para o usuário.
    pub fn normalized(&self) -> Result<Recurrence, String> {
        let time = |text: &str| {
            parse_time(text)
                .map(|t| t.format("%H:%M").to_string())
                .ok_or_else(|| format!("hora inválida: \"{}\" (use HH:MM)", text.trim()))
        };
        match self {
            Self::Once { at } => Ok(Self::Once { at: *at }),
            Self::Interval { minutes } => {
                if (MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES).contains(minutes) {
                    Ok(Self::Interval { minutes: *minutes })
                } else {
                    Err(format!(
                        "o intervalo precisa ser de {MIN_INTERVAL_MINUTES} minutos a {} dias",
                        MAX_INTERVAL_MINUTES / (24 * 60)
                    ))
                }
            }
            Self::Daily { time: text, weekdays } => {
                if let Some(day) = weekdays.iter().find(|d| !(1..=7).contains(*d)) {
                    return Err(format!("dia da semana inválido: {day} (1 = segunda … 7 = domingo)"));
                }
                let mut weekdays = weekdays.clone();
                weekdays.sort_unstable();
                weekdays.dedup();
                Ok(Self::Daily { time: time(text)?, weekdays })
            }
            Self::Monthly { day, time: text } => {
                if !(1..=28).contains(day) {
                    return Err(format!("dia do mês inválido: {day} (de 1 a 28)"));
                }
                Ok(Self::Monthly { day: *day, time: time(text)? })
            }
        }
    }
}

/// O instante da hora local `local` no fuso: a que não existe (o relógio pulou) anda até a primeira válida; a que
/// acontece duas vezes vale a primeira.
fn resolve<Tz: TimeZone>(tz: &Tz, local: NaiveDateTime) -> Option<DateTime<Utc>> {
    // Um pulo de relógio passa de minutos a poucas horas; um dia inteiro é só o limite do laço.
    for step in 0..=24 * 60 {
        match tz.from_local_datetime(&(local + Duration::minutes(step))) {
            LocalResult::Single(at) => return Some(at.with_timezone(&Utc)),
            LocalResult::Ambiguous(a, b) => return Some(a.with_timezone(&Utc).min(b.with_timezone(&Utc))),
            LocalResult::None => {}
        }
    }
    None
}

/// O mesmo horário de `at`, na hora de `tz`, no primeiro dia seguinte que ainda não passou. Pelo menos um dia: "começar agora"
/// antes do horário já é a ocorrência de hoje.
pub(crate) fn next_day<Tz: TimeZone>(at: DateTime<Utc>, now: DateTime<Utc>, tz: &Tz) -> DateTime<Utc> {
    let local = at.with_timezone(tz).naive_local();
    let days = u64::try_from((now - at).num_days()).unwrap_or(0);
    // A partir de um dia antes do que falta, porque a mudança de horário encurta ou alonga um dia.
    (days.max(1)..=days + 2)
        .filter_map(|day| resolve(tz, local.checked_add_days(Days::new(day))?))
        .find(|next| *next > now)
        .unwrap_or(at + Duration::days(1))
}

/// A primeira execução depois de `after` (estritamente), no fuso `tz`. `None`: não há (o `once` que passou) ou a
/// recorrência não passaria por [`Recurrence::normalized`].
pub fn next_after(r: &Recurrence, after: DateTime<Utc>, tz: &impl TimeZone) -> Option<DateTime<Utc>> {
    match r {
        Recurrence::Once { at } => (*at > after).then_some(*at),
        Recurrence::Interval { minutes } => {
            if !(MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES).contains(minutes) {
                return None;
            }
            after.checked_add_signed(Duration::minutes(i64::from(*minutes)))
        }
        Recurrence::Daily { time, weekdays } => {
            let time = parse_time(time)?;
            let start = after.with_timezone(tz).date_naive();
            // Hoje e os próximos 7 dias cobrem qualquer escolha de dias da semana.
            (0..=8).find_map(|offset| {
                let date = start.checked_add_days(Days::new(offset))?;
                let weekday = u8::try_from(date.weekday().number_from_monday()).ok()?;
                if !weekdays.is_empty() && !weekdays.contains(&weekday) {
                    return None;
                }
                resolve(tz, date.and_time(time)).filter(|at| *at > after)
            })
        }
        Recurrence::Monthly { day, time } => {
            if !(1..=28).contains(day) {
                return None;
            }
            let time = parse_time(time)?;
            let start = after.with_timezone(tz).date_naive();
            (0..=13).find_map(|offset| {
                let months = start.year() * 12 + i32::try_from(start.month0()).ok()? + offset;
                let date = NaiveDate::from_ymd_opt(months.div_euclid(12), u32::try_from(months.rem_euclid(12)).ok()? + 1, u32::from(*day))?;
                resolve(tz, date.and_time(time)).filter(|at| *at > after)
            })
        }
    }
}

/// As próximas `n` execuções depois de `after`, em ordem.
pub fn upcoming(r: &Recurrence, after: DateTime<Utc>, tz: &impl TimeZone, n: usize) -> Vec<DateTime<Utc>> {
    let mut out = Vec::with_capacity(n);
    let mut cursor = after;
    while out.len() < n {
        let Some(next) = next_after(r, cursor, tz) else { break };
        out.push(next);
        cursor = next;
    }
    out
}

/// Quantos dias a agenda alcança (`GET /api/schedules/agenda`).
pub const MAX_AGENDA_DAYS: u32 = 31;

/// Uma execução marcada na agenda (`GET /api/schedules/agenda`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AgendaEntry {
    pub schedule_id: Uuid,
    pub at: DateTime<Utc>,
}

/// As execuções dos agendamentos ligados até `until`, em ordem de data. A primeira de cada um é a `next_run` que a
/// leitura já preencheu (com a grade do intervalo e o `once` que ainda não rodou); as seguintes saem da recorrência.
/// O intervalo mínimo de 15 min dá no máximo 96 por dia, então a lista é finita sem teto à parte.
pub fn agenda(schedules: &[Schedule], until: DateTime<Utc>, tz: &impl TimeZone) -> Vec<AgendaEntry> {
    let mut out = Vec::new();
    for schedule in schedules.iter().filter(|s| s.enabled) {
        let mut next = schedule.next_run;
        while let Some(at) = next.filter(|at| *at < until) {
            out.push(AgendaEntry { schedule_id: schedule.id, at });
            next = next_after(&schedule.recurrence, at, tz);
        }
    }
    out.sort_by_key(|entry| entry.at);
    out
}

/// A próxima execução depois de `now` para quem rodou (ou perdeu) a marcada em `due`: o intervalo segue a grade de
/// `due` (`due + k × minutos`), as outras recorrências contam a partir de `now`.
pub fn following(r: &Recurrence, due: Option<DateTime<Utc>>, now: DateTime<Utc>, tz: &impl TimeZone) -> Option<DateTime<Utc>> {
    if let (Recurrence::Interval { minutes }, Some(due)) = (r, due)
        && (MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES).contains(minutes)
        && due <= now
    {
        let step = i64::from(*minutes) * 60;
        let steps = (now - due).num_seconds() / step + 1;
        return due.checked_add_signed(Duration::seconds(steps * step));
    }
    next_after(r, now, tz)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().with_timezone(&Utc)
    }

    /// São Paulo sem horário de verão (-03:00).
    fn sp() -> FixedOffset {
        FixedOffset::west_opt(3 * 3600).unwrap()
    }

    #[test]
    fn recorrencia_em_frase() {
        let daily = |days: Vec<u8>| Recurrence::Daily { time: "09:00".into(), weekdays: days };
        assert_eq!(daily(vec![]).text(), "todo dia às 09:00");
        assert_eq!(daily(vec![5, 4, 3, 2, 1]).text(), "dias úteis às 09:00");
        assert_eq!(daily(vec![6, 7]).text(), "fins de semana às 09:00");
        assert_eq!(daily(vec![1, 3, 5]).text(), "seg, qua, sex às 09:00");
        assert_eq!(Recurrence::Interval { minutes: 30 }.text(), "a cada 30 min");
        assert_eq!(Recurrence::Interval { minutes: 120 }.text(), "a cada 2 h");
        assert_eq!(Recurrence::Interval { minutes: 2 * 24 * 60 }.text(), "a cada 2 d");
        assert_eq!(Recurrence::Monthly { day: 5, time: "18:30".into() }.text(), "todo dia 5 às 18:30");
        let at = utc("2026-12-07T12:00:00Z");
        assert_eq!(Recurrence::Once { at }.text(), format!("uma vez, {}", at.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M")));
    }

    #[test]
    fn agenda_junta_os_ligados_em_ordem_ate_o_limite() {
        let now = utc("2026-12-07T12:00:00Z");
        let schedule = |name: &str, recurrence: Recurrence, next: Option<&str>, enabled: bool| Schedule {
            id: Uuid::new_v4(),
            name: name.into(),
            enabled,
            recurrence,
            target: ScheduleTarget::Bot { bot_id: Uuid::new_v4(), prompt: String::new() },
            catch_up: false,
            skip_if_running: true,
            next_run: next.map(utc),
            last_run: None,
            last_task: None,
            last_status: None,
            last_workflow: None,
            last_workflow_status: None,
            last_error: None,
            created_at: now,
            updated_at: now,
        };
        let report = schedule("Relatório", daily("09:00", &[]), Some("2026-12-08T12:00:00Z"), true);
        let poll = schedule("Vigia", Recurrence::Interval { minutes: 360 }, Some("2026-12-07T13:00:00Z"), true);
        let off = schedule("Desligado", daily("10:00", &[]), Some("2026-12-07T13:00:00Z"), false);
        let gone = schedule("Já rodou", Recurrence::Once { at: utc("2026-12-01T00:00:00Z") }, None, true);
        let until = now + Duration::days(2);
        let entries = agenda(&[report.clone(), poll.clone(), off, gone], until, &sp());
        let of = |id: Uuid| entries.iter().filter(|e| e.schedule_id == id).count();
        // Diário: amanhã às 09:00 (12:00 UTC); o depois de amanhã cai no limite e fica de fora.
        assert_eq!(of(report.id), 1);
        // A cada 6 h desde 13:00 UTC até 12:00 de daqui a dois dias: 13, 19, 1, 7, 13, 19, 1, 7.
        assert_eq!(of(poll.id), 8);
        assert_eq!(entries.len(), 9);
        assert!(entries.windows(2).all(|w| w[0].at <= w[1].at));
        assert!(entries.iter().all(|e| e.at < until));
    }

    fn daily(time: &str, weekdays: &[u8]) -> Recurrence {
        Recurrence::Daily { time: time.into(), weekdays: weekdays.to_vec() }
    }

    /// Um fuso com horário de verão como o da Europa Central em 2026: +01:00, e +02:00 de 29/03 às 02:00 locais
    /// (01:00 UTC) até 25/10 às 03:00 locais (01:00 UTC).
    #[derive(Debug, Clone, Copy)]
    struct Verao;

    impl Verao {
        fn offset_at(utc: &NaiveDateTime) -> FixedOffset {
            let begin = NaiveDate::from_ymd_opt(2026, 3, 29).unwrap().and_hms_opt(1, 0, 0).unwrap();
            let end = NaiveDate::from_ymd_opt(2026, 10, 25).unwrap().and_hms_opt(1, 0, 0).unwrap();
            let hours = if (begin..end).contains(utc) { 2 } else { 1 };
            FixedOffset::east_opt(hours * 3600).unwrap()
        }
    }

    impl TimeZone for Verao {
        type Offset = FixedOffset;

        fn from_offset(_: &FixedOffset) -> Self {
            Verao
        }

        fn offset_from_local_date(&self, local: &NaiveDate) -> LocalResult<FixedOffset> {
            self.offset_from_local_datetime(&local.and_hms_opt(12, 0, 0).unwrap())
        }

        fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> LocalResult<FixedOffset> {
            let mut valid: Vec<(NaiveDateTime, FixedOffset)> = [1, 2]
                .into_iter()
                .map(|h| FixedOffset::east_opt(h * 3600).unwrap())
                .filter_map(|o| {
                    let utc = *local - Duration::seconds(i64::from(o.local_minus_utc()));
                    (Self::offset_at(&utc) == o).then_some((utc, o))
                })
                .collect();
            valid.sort_by_key(|(utc, _)| *utc);
            match valid.as_slice() {
                [] => LocalResult::None,
                [(_, o)] => LocalResult::Single(*o),
                [(_, a), (_, b)] => LocalResult::Ambiguous(*a, *b),
                _ => unreachable!(),
            }
        }

        fn offset_from_utc_date(&self, utc: &NaiveDate) -> FixedOffset {
            Self::offset_at(&utc.and_hms_opt(0, 0, 0).unwrap())
        }

        fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> FixedOffset {
            Self::offset_at(utc)
        }
    }

    #[test]
    fn a_tarefa_que_repete_guarda_a_hora_local_e_pula_os_dias_que_passaram() {
        // 09:00 locais na véspera da mudança; no dia seguinte, 09:00 já é +02:00.
        let start = utc("2026-03-28T08:00:00Z");
        assert_eq!(next_day(start, start + Duration::seconds(1), &Verao), utc("2026-03-29T07:00:00Z"));
        // Começada antes da hora, a próxima ainda é a de amanhã.
        assert_eq!(next_day(start, start - Duration::hours(5), &Verao), utc("2026-03-29T07:00:00Z"));
        // O computador ficou dias desligado, e acordou exatamente na hora.
        assert_eq!(next_day(start, utc("2026-04-02T07:00:00Z"), &Verao), utc("2026-04-03T07:00:00Z"));
        assert_eq!(next_day(start, utc("2026-04-02T06:59:00Z"), &Verao), utc("2026-04-02T07:00:00Z"));
    }

    #[test]
    fn diario_roda_hoje_se_a_hora_ainda_nao_passou_e_amanha_se_passou() {
        let r = daily("09:00", &[]);
        // 08:00 em São Paulo (11:00 UTC) de quarta, 2 de dezembro de 2026.
        assert_eq!(next_after(&r, utc("2026-12-02T11:00:00Z"), &sp()), Some(utc("2026-12-02T12:00:00Z")));
        // Exatamente na hora: a próxima é amanhã (estritamente depois).
        assert_eq!(next_after(&r, utc("2026-12-02T12:00:00Z"), &sp()), Some(utc("2026-12-03T12:00:00Z")));
        // 23:30 locais já é o dia seguinte em UTC: a data local é que manda.
        assert_eq!(next_after(&r, utc("2026-12-03T02:30:00Z"), &sp()), Some(utc("2026-12-03T12:00:00Z")));
    }

    #[test]
    fn diario_com_dias_uteis_pula_o_fim_de_semana() {
        let r = daily("09:00", &[1, 2, 3, 4, 5]);
        // Sexta, 4 de dezembro, depois das 09:00: a próxima é segunda, dia 7.
        assert_eq!(next_after(&r, utc("2026-12-04T13:00:00Z"), &sp()), Some(utc("2026-12-07T12:00:00Z")));
        let fim = upcoming(&daily("18:30", &[6, 7]), utc("2026-12-02T00:00:00Z"), &sp(), 3);
        assert_eq!(fim, [utc("2026-12-05T21:30:00Z"), utc("2026-12-06T21:30:00Z"), utc("2026-12-12T21:30:00Z")]);
    }

    #[test]
    fn mensal_vai_para_o_mes_seguinte_e_vira_o_ano() {
        let r = Recurrence::Monthly { day: 28, time: "07:15".into() };
        assert_eq!(next_after(&r, utc("2026-12-02T00:00:00Z"), &sp()), Some(utc("2026-12-28T10:15:00Z")));
        assert_eq!(next_after(&r, utc("2026-12-29T00:00:00Z"), &sp()), Some(utc("2027-01-28T10:15:00Z")));
        assert_eq!(upcoming(&r, utc("2027-01-29T00:00:00Z"), &sp(), 2), [utc("2027-02-28T10:15:00Z"), utc("2027-03-28T10:15:00Z")]);
    }

    #[test]
    fn uma_vez_so_vale_no_futuro() {
        let at = utc("2026-12-10T15:00:00Z");
        let r = Recurrence::Once { at };
        assert_eq!(next_after(&r, utc("2026-12-01T00:00:00Z"), &sp()), Some(at));
        assert_eq!(next_after(&r, at, &sp()), None);
        assert_eq!(upcoming(&r, utc("2026-12-01T00:00:00Z"), &sp(), 5), [at]);
    }

    #[test]
    fn intervalo_soma_os_minutos_e_segue_a_grade_depois_de_rodar() {
        let r = Recurrence::Interval { minutes: 30 };
        let start = utc("2026-12-02T10:00:00Z");
        assert_eq!(upcoming(&r, start, &sp(), 3), [utc("2026-12-02T10:30:00Z"), utc("2026-12-02T11:00:00Z"), utc("2026-12-02T11:30:00Z")]);
        // Marcada às 10:30 e rodada 12 s depois: a próxima continua às 11:00, sem escorregar.
        assert_eq!(following(&r, Some(utc("2026-12-02T10:30:00Z")), utc("2026-12-02T10:30:12Z"), &sp()), Some(utc("2026-12-02T11:00:00Z")));
        // O daemon ficou desligado por horas: a próxima é a primeira da grade depois de agora.
        assert_eq!(following(&r, Some(utc("2026-12-02T10:30:00Z")), utc("2026-12-02T13:10:00Z"), &sp()), Some(utc("2026-12-02T13:30:00Z")));
        // Fora dos limites não há próxima (nem laço infinito na prévia).
        assert!(upcoming(&Recurrence::Interval { minutes: 0 }, start, &sp(), 5).is_empty());
    }

    #[test]
    fn horario_de_verao_pula_a_hora_que_nao_existe_e_usa_a_primeira_da_repetida() {
        // 29/03/2026: o relógio pula de 02:00 para 03:00. 02:30 não existe: vale 03:00 locais (+02:00 = 01:00 UTC).
        let r = daily("02:30", &[]);
        assert_eq!(next_after(&r, utc("2026-03-28T12:00:00Z"), &Verao), Some(utc("2026-03-29T01:00:00Z")));
        // No dia seguinte volta às 02:30 (+02:00).
        assert_eq!(next_after(&r, utc("2026-03-29T01:00:00Z"), &Verao), Some(utc("2026-03-30T00:30:00Z")));
        // 25/10/2026: o relógio volta de 03:00 para 02:00. 02:30 acontece duas vezes: vale a primeira (+02:00).
        assert_eq!(next_after(&r, utc("2026-10-24T12:00:00Z"), &Verao), Some(utc("2026-10-25T00:30:00Z")));
        // E a segunda passagem por 02:30 não conta de novo: a próxima é no dia 26 (+01:00).
        assert_eq!(next_after(&r, utc("2026-10-25T00:30:00Z"), &Verao), Some(utc("2026-10-26T01:30:00Z")));
    }

    #[test]
    fn normaliza_e_recusa_o_que_nao_vale() {
        assert_eq!(daily("9:05", &[5, 1, 5, 3]).normalized().unwrap(), daily("09:05", &[1, 3, 5]));
        assert!(daily("24:00", &[]).normalized().is_err());
        assert!(daily("09:5", &[]).normalized().is_err());
        assert!(daily("09:00:00", &[]).normalized().is_err());
        assert!(daily("09:00", &[0]).normalized().is_err());
        assert!(daily("09:00", &[8]).normalized().is_err());
        assert!(Recurrence::Interval { minutes: 14 }.normalized().is_err());
        assert!(Recurrence::Interval { minutes: MAX_INTERVAL_MINUTES + 1 }.normalized().is_err());
        assert!(Recurrence::Interval { minutes: 15 }.normalized().is_ok());
        assert!(Recurrence::Monthly { day: 0, time: "10:00".into() }.normalized().is_err());
        assert_eq!(parse_time(" 7:30 "), NaiveTime::from_hms_opt(7, 30, 0));
    }

    #[test]
    fn formato_json_da_recorrencia_e_do_alvo() {
        let r: Recurrence = serde_json::from_str(r#"{"every":"daily","time":"09:00"}"#).unwrap();
        assert_eq!(r, daily("09:00", &[]));
        let json = serde_json::to_value(Recurrence::Monthly { day: 1, time: "08:00".into() }).unwrap();
        assert_eq!(json, serde_json::json!({ "every": "monthly", "day": 1, "time": "08:00" }));
        let bot = Uuid::new_v4();
        let target: ScheduleTarget = serde_json::from_value(serde_json::json!({ "kind": "bot", "bot_id": bot })).unwrap();
        assert_eq!(target, ScheduleTarget::Bot { bot_id: bot, prompt: String::new() });
        let schedule: Schedule = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "name": "Relatório", "recurrence": { "every": "interval", "minutes": 60 },
            "target": { "kind": "task", "project_id": Uuid::new_v4(), "prompt": "resuma" },
            "created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T00:00:00Z"
        }))
        .unwrap();
        // Os padrões do banco: ligado e pulando se a anterior ainda roda, sem recuperar.
        assert!(schedule.enabled && schedule.skip_if_running && !schedule.catch_up);
    }
}
