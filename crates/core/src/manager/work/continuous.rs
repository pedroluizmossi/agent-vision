//! Trabalho contínuo por projeto (ADR 0045) no `Manager`. As decisões são de `crate::continuous`; aqui ficam a
//! política gravada, o que já foi visto e a abertura das execuções.
//!
//! - **Evento só registra** ([`Manager::continuous_kick`], chamado quando um item é criado, editado ou trazido): a
//!   versão nova entra como `observed`. Nenhuma execução abre ali.
//! - **O relógio abre** ([`Manager::continuous_run`], a cada volta do relógio dos agendamentos): sob `claims` do
//!   projeto, cada decisão `ready` troca `observed` por `started` na mesma gravação que a autoriza, e só quem
//!   trocou abre a execução. Evento repetido e relógio juntos dão um objetivo só, também pelo `client_ref`
//!   `continuous:{item}:{versão}`.
//! - **Ligar não dispara o passado**: sair de `off`, ou autorizar uma fonte, marca como `baseline` todo item
//!   daquelas fontes que já existe. A tabela fica no banco, então reiniciar o daemon também não dispara.
//! - **Vincular e desvincular** mudam a origem, e não a demanda: o que já se sabia acompanha o item ([`follow_link`]).
//! - **A execução é uma tarefa comum do item** (`submit_with` com `work_id`), sem ninguém olhando: autonomia do
//!   preset, nunca acima do teto do projeto. Abertura que falha fica `failed` e não insiste.
//! - **Desligar** (`off`) ou pausar o projeto para as novas execuções; as que já rodam seguem como qualquer tarefa.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, NaiveDateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use crate::bots::events;
use crate::integrations::ProviderId;
use crate::work::ExternalWork;

use super::{Manager, ManagerError, Result, Task, WorkItem, WorkStatus, active, db, fill_blocks, invalid};
use crate::continuous::{
    Candidate, ContinuousDecision, ContinuousMode, ContinuousOutcome, ContinuousPolicy, ContinuousReason, ContinuousRun,
    ContinuousState, LOCAL, MAX_DECISIONS, MAX_PER_HOUR, Responsible, plan, version,
};
use crate::manager::SubmitOptions;

const RUNS_SHOWN: usize = 20;

fn load(conn: &Connection, project: Uuid) -> anyhow::Result<ContinuousPolicy> {
    let data = conn.query_row("SELECT data FROM work_continuous WHERE project_id=?1", [project.to_string()], |r| r.get::<_, String>(0)).optional()?;
    Ok(data.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
}

/// As datas vão como RFC 3339 em UTC, que compara como texto.
fn stamp(at: DateTime<Utc>) -> String { at.to_rfc3339_opts(chrono::SecondsFormat::Micros, true) }
fn parsed(text: &str) -> Option<DateTime<Utc>> { DateTime::parse_from_rfc3339(text).ok().map(|d| d.with_timezone(&Utc)) }

type Seen = HashMap<(String, String), (ContinuousOutcome, DateTime<Utc>)>;

fn seen(conn: &Connection, project: Uuid) -> anyhow::Result<Seen> {
    let mut stmt = conn.prepare("SELECT origin, version, outcome, at FROM work_continuous_seen WHERE project_id=?1")?;
    let rows = stmt.query_map([project.to_string()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?;
    let mut out = Seen::new();
    for row in rows {
        let (origin, version, outcome, at) = row?;
        if let (Some(outcome), Some(at)) = (ContinuousOutcome::parse(&outcome), parsed(&at)) { out.insert((origin, version), (outcome, at)); }
    }
    Ok(out)
}

/// A origem de uma demanda externa: `{provedor}:{id}@{lugar}`. O mesmo número em dois repositórios são duas demandas.
fn external_origin(provider: &ProviderId, id: &str, url: &str) -> String {
    let old = old_origin(provider, id);
    match crate::integrations::place_key(provider, url) {
        Some(place) => format!("{old}@{place}"),
        None => old,
    }
}

/// A origem de antes de o lugar entrar nela. As linhas gravadas assim continuam valendo.
fn old_origin(provider: &ProviderId, id: &str) -> String { format!("{provider}:{id}") }

/// De onde vem a demanda de um item.
struct Source {
    source: String,
    origin: String,
    /// A forma antiga da origem, se for outra.
    old: Option<String>,
}

impl Source {
    fn of(item: Uuid, link: Option<&ExternalWork>) -> Self {
        match link {
            Some(link) => {
                let origin = external_origin(&link.provider, &link.item, &link.url);
                let old = Some(old_origin(&link.provider, &link.item)).filter(|old| *old != origin);
                Self { source: link.provider.to_string(), origin, old }
            }
            None => Self { source: LOCAL.to_owned(), origin: format!("{LOCAL}:{item}"), old: None },
        }
    }

    fn is(&self, origin: &str) -> bool { self.origin == origin || self.old.as_deref() == Some(origin) }

    /// A origem com que `version` está gravada, na forma nova ou na antiga: atualizar o agent-vision não faz do que já
    /// foi visto uma demanda nova. Sem registro, a nova.
    fn recorded(&self, seen: &Seen, version: &str) -> String {
        let known = |origin: &String| seen.contains_key(&(origin.clone(), version.to_owned()));
        self.old.as_ref().filter(|old| !known(&self.origin) && known(old)).unwrap_or(&self.origin).clone()
    }
}

/// O vínculo de `item` mudou de `before` para `after`: a demanda é a mesma, vinda de outro lugar. O que já se sabia dela
/// vale para a origem nova, senão um item antigo pareceria novo e abriria uma execução. De uma fonte que a política não
/// autoriza, o que só tinha sido visto entra como anterior.
pub(super) fn follow_link(conn: &Connection, item: &WorkItem, before: Option<&ExternalWork>, after: Option<&ExternalWork>) -> anyhow::Result<()> {
    let (from, to) = (Source::of(item.id, before), Source::of(item.id, after));
    if from.origin == to.origin { return Ok(()); }
    let allowed = load(conn, item.project_id)?.sources.contains(&from.source);
    conn.execute(
        "INSERT OR IGNORE INTO work_continuous_seen(project_id,origin,version,title,at,outcome,task,detail)
         SELECT project_id, ?2, version, title, at, CASE WHEN outcome='observed' AND NOT ?5 THEN 'baseline' ELSE outcome END, task, detail
         FROM work_continuous_seen WHERE project_id=?1 AND origin IN (?3, ?4)",
        params![item.project_id.to_string(), to.origin, from.origin, from.old.as_ref().unwrap_or(&from.origin), allowed],
    )?;
    Ok(())
}

/// Os itens externos que um bot já atendeu pelo gatilho `work_item_added`: a chave depois de `:item:` no `client_ref` da
/// tarefa (`bots::events::item_ref`), com o endereço do item, que confere as chaves antigas, sem o lugar. O filtro por
/// `bot.id` usa o índice `tasks_bot`: isto roda a cada volta do relógio, e a maioria das tarefas não é de bot.
struct Automated(HashMap<String, Vec<Option<String>>>);

impl Automated {
    fn read(conn: &Connection) -> anyhow::Result<Self> {
        let mut stmt = conn.prepare(
            "SELECT json_extract(data, '$.client_ref'), json_extract(data, '$.meta.\"bot.item_url\"') FROM tasks
             WHERE json_extract(data, '$.meta.\"bot.id\"') IS NOT NULL AND json_extract(data, '$.client_ref') LIKE 'bot:%:item:%'",
        )?;
        let mut out: HashMap<String, Vec<Option<String>>> = HashMap::new();
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))? {
            let (reference, url) = row?;
            if let Some((_, key)) = reference.split_once(":item:") {
                out.entry(key.to_owned()).or_default().push(url);
            }
        }
        Ok(Self(out))
    }

    fn served(&self, link: &ExternalWork) -> bool {
        self.0.contains_key(&events::item_key(&link.provider, &link.item, &link.url))
            || self.0.get(&events::old_item_key(&link.provider, &link.item)).into_iter().flatten()
                .any(|url| events::served(&link.provider, url.as_deref(), &link.url))
    }
}

/// O trabalho contínuo de algum projeto já iniciou esta demanda externa.
pub(in crate::manager) fn continuous_started(conn: &Connection, provider: &ProviderId, id: &str, url: &str) -> anyhow::Result<bool> {
    let mut stmt = conn.prepare("SELECT DISTINCT project_id FROM work_continuous_seen WHERE origin=?1 AND outcome=?2")?;
    let mut projects = |origin: &str| -> anyhow::Result<Vec<String>> {
        Ok(stmt.query_map(params![origin, ContinuousOutcome::Started.as_str()], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    };
    let origin = external_origin(provider, id, url);
    if !projects(&origin)?.is_empty() { return Ok(true); }
    let old = old_origin(provider, id);
    if old == origin { return Ok(false); }
    // A linha antiga não diz o lugar; o vínculo do item que ela iniciou diz. Sem vínculo, vale que é esta.
    for project in projects(&old)? {
        let mut links = conn.prepare("SELECT e.data FROM work_external e JOIN work_items w ON w.id=e.item_id WHERE w.project_id=?1")?;
        let places: Vec<bool> = links.query_map([project], |r| r.get::<_, String>(0))?
            .filter_map(|data| serde_json::from_str::<ExternalWork>(&data.ok()?).ok())
            .filter(|link| link.provider == *provider && link.item == id)
            .map(|link| crate::integrations::same_place(provider, &link.url, url))
            .collect();
        if places.is_empty() || places.contains(&true) { return Ok(true); }
    }
    Ok(false)
}

/// Os itens em aberto do projeto com o que a decisão precisa. Item em andamento só entra quando a demanda mudou
/// com alguém trabalhando nela, para a sobreposição aparecer.
fn candidates(conn: &Connection, project: Uuid) -> anyhow::Result<Vec<Candidate>> {
    let mut items = db::list(conn, project)?;
    fill_blocks(conn, &mut items)?;
    let seen = seen(conn, project)?;
    let automated = Automated::read(conn)?;
    let mut out = Vec::new();
    for item in &items {
        if !matches!(item.status, WorkStatus::Open | WorkStatus::InProgress | WorkStatus::Waiting) { continue; }
        let link = db::external(conn, item.id)?;
        let place = Source::of(item.id, link.as_ref());
        let version = version(item.kind, &item.fields);
        let origin = place.recorded(&seen, &version);
        let known = seen.get(&(origin.clone(), version.clone())).copied();
        let busy = match item.execution_id { Some(id) => active(conn, id)?, None => false };
        if item.status != WorkStatus::Open || busy {
            let changed = known.is_none() && seen.keys().any(|(o, _)| place.is(o));
            if !(busy && changed) { continue; }
        }
        let mut responsible = if busy {
            Responsible::Active
        } else if link.as_ref().is_some_and(|link| automated.served(link)) {
            Responsible::Automation
        } else {
            Responsible::None
        };
        let mut parent = item.fields.parent_id;
        while let (Responsible::None, Some(id)) = (responsible, parent) {
            let Some(above) = items.iter().find(|i| i.id == id) else { break };
            if let Some(execution) = above.execution_id && active(conn, execution)? { responsible = Responsible::Coordinated; }
            parent = above.fields.parent_id;
        }
        out.push(Candidate {
            item: item.id, title: item.fields.title.clone(), kind: item.kind, source: place.source, origin, version, responsible,
            blocked: item.blocked.is_some(), seen: known,
        });
    }
    Ok(out)
}

fn record(conn: &Connection, project: Uuid, c: &Candidate, outcome: ContinuousOutcome, at: DateTime<Utc>) -> anyhow::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO work_continuous_seen(project_id,origin,version,title,at,outcome) VALUES (?1,?2,?3,?4,?5,?6)",
        params![project.to_string(), c.origin, c.version, c.title, stamp(at), outcome.as_str()],
    )?;
    Ok(())
}

/// Marca a versão como anterior à política. Uma versão que só tinha sido vista (numa simulação, antes de desligar)
/// também passa a anterior; a que já abriu ou falhou guarda o histórico.
fn baseline(conn: &Connection, project: Uuid, c: &Candidate, at: DateTime<Utc>) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO work_continuous_seen(project_id,origin,version,title,at,outcome) VALUES (?1,?2,?3,?4,?5,'baseline')
         ON CONFLICT(project_id,origin,version) DO UPDATE SET outcome='baseline', at=excluded.at WHERE outcome='observed'",
        params![project.to_string(), c.origin, c.version, c.title, stamp(at)],
    )?;
    Ok(())
}

fn started_last_hour(conn: &Connection, project: Uuid, now: DateTime<Utc>) -> anyhow::Result<usize> {
    let count: i64 = conn.query_row(
        "SELECT count(DISTINCT coalesce(task, version || at)) FROM work_continuous_seen WHERE project_id=?1 AND outcome IN ('started','failed') AND at>=?2",
        params![project.to_string(), stamp(now - chrono::Duration::hours(1))], |r| r.get(0))?;
    Ok(usize::try_from(count).unwrap_or(0))
}

/// Registra as versões que ninguém tinha visto. Uma que já tinha sido vista, mas não era a atual da demanda (o texto mudou
/// e voltou), recomeça a assentar.
fn observe(conn: &Connection, project: Uuid, list: &mut [Candidate], now: DateTime<Utc>) -> anyhow::Result<()> {
    for c in list {
        match c.seen {
            None => record(conn, project, c, ContinuousOutcome::Observed, now)?,
            Some((ContinuousOutcome::Observed, _)) => {
                let renewed = conn.execute(
                    "UPDATE work_continuous_seen SET at=?4 WHERE project_id=?1 AND origin=?2 AND version=?3 AND outcome='observed'
                     AND EXISTS (SELECT 1 FROM work_continuous_seen o WHERE o.project_id=?1 AND o.origin=?2 AND o.version<>?3 AND o.at>work_continuous_seen.at)",
                    params![project.to_string(), c.origin, c.version, stamp(now)],
                )?;
                if renewed == 0 { continue; }
            }
            Some(_) => continue,
        }
        c.seen = Some((ContinuousOutcome::Observed, now));
    }
    Ok(())
}

/// O que a tela mostra primeiro: o que inicia, depois o que espera, e o que nunca dispara no fim.
fn rank(reason: ContinuousReason) -> u8 {
    use ContinuousReason::*;
    match reason {
        Ready => 0, Settling => 1, Cap => 2, Window => 3, Paused => 4, Overlap => 5, Blocked => 6, Coordinated => 7, Automation => 7,
        Source => 8, Kind => 9, Failed => 10, Done => 11, Baseline => 12,
    }
}

impl Manager {
    fn continuous_cap(&self) -> u32 {
        match self.inner.limits.bot_runs_per_hour { 0 => MAX_PER_HOUR, cap => cap.min(MAX_PER_HOUR) }
    }

    pub fn continuous_policy(&self, project: Uuid) -> Result<ContinuousPolicy> {
        self.project(project)?;
        Ok(self.inner.store.read_work(|conn| load(conn, project))?)
    }

    /// A política, as decisões de agora (sem gravar nada) e as últimas execuções abertas.
    pub fn continuous_state(&self, project: Uuid, local: NaiveDateTime) -> Result<ContinuousState> {
        let paused = self.project(project)?.paused;
        let now = Utc::now();
        let cap = self.continuous_cap();
        Ok(self.inner.store.read_work(|conn| {
            let policy = load(conn, project)?;
            let mut decisions = plan(&policy, paused, local, now, started_last_hour(conn, project, now)?, &candidates(conn, project)?);
            decisions.sort_by_key(|d| rank(d.reason));
            decisions.truncate(MAX_DECISIONS);
            let mut stmt = conn.prepare(
                "SELECT origin, version, title, at, outcome, task, detail FROM work_continuous_seen
                 WHERE project_id=?1 AND outcome IN ('started','failed') GROUP BY coalesce(task, version || at) ORDER BY at DESC LIMIT ?2")?;
            let runs = stmt.query_map(params![project.to_string(), RUNS_SHOWN as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, Option<String>>(5)?, r.get(6)?))
            })?.filter_map(|row| {
                let (origin, version, title, at, outcome, task, detail) = row.ok()?;
                Some(ContinuousRun {
                    origin, version, title, at: parsed(&at)?, outcome: ContinuousOutcome::parse(&outcome)?,
                    task: task.and_then(|id| Uuid::parse_str(&id).ok()), detail,
                })
            }).collect();
            Ok(ContinuousState { policy, cap, paused, clock: true, decisions, runs })
        })?)
    }

    /// Grava a política. Sair de `off`, ou autorizar uma fonte, marca como anterior o que já existe ali: nada
    /// dispara pelo passado. `since` é do daemon, o que vier do cliente é ignorado.
    pub fn set_continuous_policy(&self, project: Uuid, mut policy: ContinuousPolicy, local: NaiveDateTime) -> Result<ContinuousState> {
        self.project(project)?;
        policy.validate(self.continuous_cap()).map_err(|e| invalid(&e))?;
        if let Some(id) = policy.preset_id && !self.presets()?.iter().any(|p| p.id == id) {
            return Err(ManagerError::PresetNotFound(id));
        }
        let _claim = self.inner.claims.lock(project);
        let now = Utc::now();
        self.inner.store.write_work(|conn| {
            let before = load(conn, project)?;
            let was_off = before.mode == ContinuousMode::Off;
            policy.since = match (policy.mode, was_off) {
                (ContinuousMode::Off, _) => None,
                (_, true) => Some(now),
                (_, false) => before.since.or(Some(now)),
            };
            if policy.mode != ContinuousMode::Off {
                let added: Vec<&String> = policy.sources.iter().filter(|s| was_off || !before.sources.contains(s)).collect();
                if !added.is_empty() {
                    let seen = seen(conn, project)?;
                    for item in db::list(conn, project)? {
                        let place = Source::of(item.id, db::external(conn, item.id)?.as_ref());
                        if !added.contains(&&place.source) { continue; }
                        let version = version(item.kind, &item.fields);
                        let c = Candidate {
                            item: item.id, title: item.fields.title.clone(), kind: item.kind,
                            origin: place.recorded(&seen, &version), source: place.source, version, responsible: Responsible::None, blocked: false, seen: None,
                        };
                        baseline(conn, project, &c, now)?;
                    }
                }
            }
            let data = serde_json::to_string(&policy).map_err(anyhow::Error::from)?;
            conn.execute("INSERT INTO work_continuous VALUES (?1,?2) ON CONFLICT(project_id) DO UPDATE SET data=excluded.data",
                params![project.to_string(), data]).map_err(anyhow::Error::from)?;
            Ok(())
        })?;
        drop(_claim);
        self.continuous_state(project, local)
    }

    /// Um item mudou: registra a versão nova, para ela começar a assentar. Não abre nada.
    pub(in crate::manager) fn continuous_kick(&self, project: Uuid) {
        let result = self.inner.store.write_work(|conn| {
            if load(conn, project)?.mode == ContinuousMode::Off { return Ok(()); }
            let now = Utc::now();
            Ok(observe(conn, project, &mut candidates(conn, project)?, now)?)
        });
        if let Err(e) = result { tracing::warn!(project = %project, "trabalho contínuo: não deu para registrar a demanda: {e}"); }
    }

    /// Uma volta do projeto: registra o que é novo e, com a política ativa, abre as execuções que a decisão
    /// autoriza. Devolve as tarefas abertas.
    pub fn continuous_run(&self, project: Uuid, local: NaiveDateTime) -> Result<Vec<Task>> {
        if self.stopping() { return Ok(Vec::new()); }
        let entry = self.project(project)?;
        let _claim = self.inner.claims.lock(project);
        let now = Utc::now();
        let (policy, decisions) = self.inner.store.write_work(|conn| {
            let policy = load(conn, project)?;
            if policy.mode == ContinuousMode::Off { return Ok((policy, Vec::new())); }
            let mut list = candidates(conn, project)?;
            observe(conn, project, &mut list, now)?;
            let decisions = plan(&policy, entry.paused, local, now, started_last_hour(conn, project, now)?, &list);
            Ok((policy, decisions))
        })?;
        if policy.mode != ContinuousMode::Active { return Ok(Vec::new()); }
        let mut opened = Vec::new();
        for d in decisions.iter().filter(|d| d.start) {
            // Só quem troca `observed` por `started` abre: a autorização e o registro são a mesma gravação.
            let claimed = self.inner.store.write_work(|conn| Ok(conn.execute(
                "UPDATE work_continuous_seen SET outcome='started', at=?4 WHERE project_id=?1 AND origin=?2 AND version=?3 AND outcome='observed'",
                params![project.to_string(), d.origin, d.version, stamp(now)]).map_err(anyhow::Error::from)? == 1))?;
            if !claimed { continue; }
            match self.continuous_start(&entry, &policy, d) {
                Ok(task) => {
                    self.inner.store.write_work(|conn| {
                        conn.execute("UPDATE work_continuous_seen SET task=?4 WHERE project_id=?1 AND origin=?2 AND version=?3",
                            params![project.to_string(), d.origin, d.version, task.id.to_string()]).map_err(anyhow::Error::from)?;
                        Ok(())
                    })?;
                    tracing::info!(project = %project, item = %d.item, task = %task.id, "trabalho contínuo abriu a execução");
                    opened.push(task);
                }
                Err(e) => {
                    let detail: String = e.to_string().chars().take(500).collect();
                    tracing::warn!(project = %project, item = %d.item, "trabalho contínuo: a execução não abriu: {detail}");
                    self.inner.store.write_work(|conn| {
                        conn.execute("UPDATE work_continuous_seen SET outcome='failed', detail=?4 WHERE project_id=?1 AND origin=?2 AND version=?3",
                            params![project.to_string(), d.origin, d.version, detail]).map_err(anyhow::Error::from)?;
                        Ok(())
                    })?;
                }
            }
        }
        Ok(opened)
    }

    fn continuous_start(&self, project: &crate::Project, policy: &ContinuousPolicy, d: &ContinuousDecision) -> Result<Task> {
        let presets = self.presets()?;
        // O preset que sumiu vale como "sem preset", como nos agendamentos.
        let preset = policy.preset_id.or(project.defaults.preset_id).and_then(|id| presets.iter().find(|p| p.id == id));
        let defaults = &project.defaults;
        let mut autonomy = preset.map(|p| p.autonomy).or(defaults.autonomy).unwrap_or_default();
        if let Some(ceiling) = self.terminal_delegation()?.get(&project.id).copied().flatten() {
            autonomy = autonomy.min(ceiling);
        }
        let spec: crate::TaskSpec = serde_json::from_value(serde_json::json!({
            "agent": preset.map(|p| p.agent).or(defaults.agent).unwrap_or_else(|| self.default_agent()),
            "prompt": "",
            "cwd": project.path,
            "model": preset.and_then(|p| p.model.clone()),
            "effort": preset.and_then(|p| p.effort.clone()),
            "autonomy": autonomy,
            "isolated": preset.map(|p| p.isolated).or(defaults.isolated).unwrap_or(false),
            "preset_id": preset.map(|p| p.id),
        })).map_err(anyhow::Error::from)?;
        let meta = BTreeMap::from([
            ("continuous.project".to_owned(), project.id.to_string()),
            ("continuous.origin".to_owned(), d.origin.chars().take(200).collect()),
            ("continuous.version".to_owned(), d.version.clone()),
        ]);
        let options = SubmitOptions {
            meta, client_ref: Some(format!("continuous:{}:{}", d.item, d.version)), work_id: Some(d.item), ..SubmitOptions::default()
        };
        self.submit_with(spec, options).map(|(task, _)| task)
    }

    /// Uma volta de todos os projetos com a política ligada. Devolve quantas execuções abriu.
    pub fn continuous_tick(&self, local: NaiveDateTime) -> usize {
        let projects = self.inner.store.read_work(|conn| {
            let mut stmt = conn.prepare("SELECT project_id FROM work_continuous WHERE json_extract(data,'$.mode') IN ('simulate','active')")?;
            Ok(stmt.query_map([], |r| r.get::<_, String>(0))?.filter_map(|id| Uuid::parse_str(&id.ok()?).ok()).collect::<Vec<_>>())
        });
        let projects = match projects {
            Ok(projects) => projects,
            Err(e) => {
                tracing::warn!("trabalho contínuo: não deu para ler as políticas: {e}");
                return 0;
            }
        };
        let mut opened = 0;
        for project in projects {
            match self.continuous_run(project, local) {
                Ok(tasks) => opened += tasks.len(),
                // O projeto foi apagado: a política vai junto.
                Err(ManagerError::ProjectNotFound(_)) => {
                    let _ = self.inner.store.write_work(|conn| {
                        conn.execute("DELETE FROM work_continuous WHERE project_id=?1", [project.to_string()]).map_err(anyhow::Error::from)?;
                        conn.execute("DELETE FROM work_continuous_seen WHERE project_id=?1", [project.to_string()]).map_err(anyhow::Error::from)?;
                        Ok(())
                    });
                }
                Err(e) => tracing::warn!(project = %project, "trabalho contínuo: a volta falhou: {e}"),
            }
        }
        opened
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::{WorkFields, WorkKind};

    fn issue(repo: &str) -> crate::integrations::WorkItem {
        serde_json::from_value(serde_json::json!({
            "provider": "github", "id": "7", "title": "Item 7", "kind": null, "state": "open", "url": format!("https://github.com/{repo}/issues/7"),
            "labels": [], "assignees": [], "updated_at": null, "body": null, "created_at": null,
        }))
        .unwrap()
    }

    /// As linhas gravadas antes de o repositório entrar na origem continuam valendo depois de atualizar.
    #[test]
    fn origem_antiga_continua_reconhecida() {
        let dir = tempfile::tempdir().unwrap();
        let mgr = Manager::with_limits(crate::store::Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let project = mgr.add_project(dir.path().to_str().unwrap(), None).unwrap().id;
        let item = mgr.import_work_item(project, WorkKind::Task, None, &issue("acme/api"), None).unwrap();
        let (content, now) = (version(item.kind, &item.fields), stamp(Utc::now()));
        let old = |outcome: &str| mgr.inner.store.write_work(|conn| {
            conn.execute("INSERT OR REPLACE INTO work_continuous_seen VALUES (?1,'github:7',?2,'Item 7',?3,?4,NULL,NULL)",
                params![project.to_string(), content, now, outcome]).map_err(anyhow::Error::from)?;
            Ok(())
        }).unwrap();
        let state = |mgr: &Manager| mgr.inner.store.read_work(|conn| Ok(candidates(conn, project)?.remove(0))).unwrap();
        for outcome in ["baseline", "started", "failed", "observed"] {
            old(outcome);
            let c = state(&mgr);
            assert_eq!((c.origin.as_str(), c.seen.map(|(o, _)| o.as_str())), ("github:7", Some(outcome)));
        }
        old("started");
        let github: ProviderId = "github".parse().unwrap();
        let started = |repo: &str| mgr.inner.store.read_work(|conn| continuous_started(conn, &github, "7", &issue(repo).url)).unwrap();
        assert!(started("acme/api"));
        assert!(!started("acme/docs"), "a 7 de outro repositório é outra issue");
        // Uma versão nova da mesma demanda entra na forma nova; desvincular leva o que se sabia da antiga.
        mgr.set_work_external(project, item.id, None).unwrap();
        assert_eq!(state(&mgr).seen.map(|(o, _)| o), Some(ContinuousOutcome::Started));
        let item = mgr.update_work_item(project, item.id, WorkFields { title: "Outro".into(), ..Default::default() }).unwrap();
        assert!(state(&mgr).seen.is_none() && item.status == WorkStatus::Open);
    }
}
