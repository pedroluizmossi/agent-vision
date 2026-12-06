//! O bot de documentação no daemon (ADR 0033): o job da análise e a vigia dos pedidos. As regras do domínio
//! ficam em `av_core::docbot` e no `Manager` (`manager/docbot.rs`); as rotas, em `routes/docbot.rs`.
//!
//! - **A análise é um job** (decisão 0017) `docbot_analysis`, com o id do pedido como alvo: um por pedido de cada
//!   vez, cancelável. O core monta o pacote e o prompt (`Manager::docbot_prepare_analysis`); aqui só se pergunta
//!   ao analista e se entrega a resposta ao core, que a confere (`docbot_finish_analysis`).
//! - **O analista roda só leitura**, sem orquestração, pelo [`crate::agent_cli`], com a pasta do pacote como
//!   `cwd`. A CLI ainda alcança o resto do disco: o pacote reduz o alcance, não é sandbox.
//! - **Toda análise aberta termina** gravada: concluída pelo core ou, em erro e cancelamento, marcada por
//!   `docbot_fail_analysis`. O que o daemon deixou rodando ao cair vira `interrupted` na subida
//!   (`docbot_interrupt_running`, chamado pelo `serve`).
//! - **A vigia** (`AV_DOCBOT_WATCH_SECS`, padrão 300, mínimo 60, 0 desliga) relê pelo `gh` os pedidos de bots não
//!   pausados que ainda não terminaram ou têm lacunas pendentes, pelo `Manager::docbot_watch`, que decide o que
//!   reler agora (o pedido mesclado só enquanto alguma lacuna espera a release, com intervalo crescente depois de um
//!   dia, ou uma edição ou PR publicado está em andamento; `state::watch_due`); lacuna nova `open` de um
//!   vínculo com `edit = allowed` tem a edição preparada sozinha, uma vez (publicar continua sendo do usuário).
//!   Pedido com análise rodando fica para a próxima passada.
//! - **Reanalisar sozinho** (vigia e `POST /api/bot-requests/{id}/refresh`) é decidido pelo core
//!   (`Manager::docbot_needs_analysis`: o head atual sem análise rodando nem concluída), não pelo "commit novo" de
//!   uma passada: assim o head visto com um job ativo, ou cujo preparo falhou antes de abrir a análise, ainda é
//!   analisado. O daemon só não insiste ([`auto_analysis`]): a análise desse head que o usuário cancelou ou que o
//!   daemon interrompeu ao cair espera o **Reanalisar**, e depois de [`MAX_AUTO_FAILURES`] falhas também.
//! - **Gatilhos de PR** (ADR 0034): a cada passada, antes dos pedidos, a vigia chama
//!   `Manager::bot_watch_pulls` para cada bot (também o pausado, que esquece o que viu). O core lista os PRs pelo
//!   `gh`, decide o que dispara e roda a ação (`run` abre a execução do bot; `docs_review` abre o pedido do PR);
//!   aqui só se inicia a análise do pedido aberto ([`start_analysis`], idempotente pelo head). O que os gatilhos
//!   já viram fica no banco: reiniciar não dispara de novo.
//! - **Tarefa que falhou** (ADR 0034, [`spawn_task_failures`]): um seguidor do barramento, sem ler o banco de tempos
//!   em tempos, lembra as tarefas em andamento (`events::FailedTracker`, começando pelas que já estavam ativas) e, na
//!   passagem de uma delas para `failed`, chama `Manager::bot_task_failed`, que confere o resto e abre as execuções.
//!   Corre sempre (não depende de `AV_DOCBOT_WATCH_SECS`); o que passa com o barramento atrasado (`Lagged`) se perde.
//! - O que a vigia lembra (lacunas já tentadas, último erro de cada pedido) fica **só em
//!   memória**: reiniciar o daemon tenta de novo.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use av_core::docbot::events::{FailedTracker, FireOutcome, TriggerFire};
use av_core::docbot::{Analysis, AnalysisStatus, Bot, DocRequest, GapState, LinkEdit, RequestState, state};
use av_core::jobs::{Job, JobSpec, JobStatus};
use av_core::{BusMessage, Manager, ManagerError, TaskFilter};
use serde_json::json;
use uuid::Uuid;

use crate::routes::blocking;

/// `kind` do job da análise.
pub(crate) const JOB: &str = "docbot_analysis";
/// Prazo do analista: ler o pacote e responder. Um pacote grande leva minutos.
const ANALYSIS_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Falhas do analista no mesmo commit a partir das quais o daemon não reanalisa mais sozinho.
pub(crate) const MAX_AUTO_FAILURES: usize = 2;

pub(crate) const DEFAULT_WATCH_SECS: u64 = 300;
/// Menos que isso pesa na cota do GitHub (cada pedido é uma consulta ao `gh`) sem ganho para quem olha.
pub(crate) const MIN_WATCH_SECS: u64 = 60;

/// O intervalo de `AV_DOCBOT_WATCH_SECS`: 0 desliga, abaixo do mínimo sobe para ele.
pub(crate) fn watch_interval_from(value: Option<&str>) -> u64 {
    match value.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(0) => 0,
        Some(secs) => secs.max(MIN_WATCH_SECS),
        None => DEFAULT_WATCH_SECS,
    }
}

/// Há um job de análise rodando para o pedido.
pub(crate) fn analysis_running(manager: &Manager, request: Uuid) -> bool {
    let target = request.to_string();
    manager.jobs().iter().any(|job| job.kind == JOB && job.target == target && job.status == JobStatus::Running)
}

/// Inicia (ou devolve o que já roda) o job de análise do pedido. `None` quando não há o que analisar: o PR foi
/// fechado sem merge e ninguém pediu para refazer.
pub(crate) fn start_analysis(manager: &Manager, request: &DocRequest, force: bool) -> Option<Job> {
    if request.state == RequestState::ClosedUnmerged && !force {
        return None;
    }
    let id = request.id;
    let spec = JobSpec::new(JOB, id.to_string()).cancellable().subject(request.pull.label());
    let runner = manager.clone();
    Some(manager.start_job(spec, move |job| async move {
        job.progress(1, 3, Some("prepare".into()));
        let Some(prepared) = runner.docbot_prepare_analysis(id, force).await? else {
            // A análise deste commit já existia (idempotente): nada a perguntar.
            return Ok(Some(json!({ "analysis": null, "existing": true })));
        };
        let analysis = prepared.analysis.id;
        let asked = async {
            job.check_cancelled()?;
            job.progress(2, 3, Some("model".into()));
            let ask = crate::agent_cli::Ask {
                agent: prepared.agent,
                model: prepared.model.as_deref(),
                effort: prepared.effort.as_deref(),
                cwd: &prepared.bundle_dir,
                prompt: &prepared.prompt,
                timeout: ANALYSIS_TIMEOUT,
                what: "o analista de documentação",
            };
            let reply = crate::agent_cli::ask(&runner, ask, || job.is_cancelled()).await.map_err(ManagerError::Internal)?;
            job.cost(reply.cost_usd);
            job.check_cancelled()?;
            job.progress(3, 3, Some("verify".into()));
            let (agent, model) = (prepared.agent, prepared.model.clone());
            blocking(&runner, move |m| {
                m.docbot_finish_analysis(analysis, &reply.text, reply.cost_usd, reply.cost_estimated, agent, model)
            })
            .await
        };
        match asked.await {
            Ok(done) => Ok(Some(json!({ "analysis": done.id, "verdict": done.report.map(|r| r.verdict) }))),
            Err(error) => {
                let cancelled = job.is_cancelled();
                let text = error.to_string();
                let failed = blocking(&runner, move |m| m.docbot_fail_analysis(analysis, &text, cancelled)).await;
                if let Err(e) = failed {
                    tracing::warn!(%analysis, "não deu para marcar a análise como falha: {e}");
                }
                Err(error)
            }
        }
    }))
}

/// O daemon pode abrir sozinho a análise que o pedido precisa (`needs`, de `Manager::docbot_needs_analysis`)?
/// Não quando a última análise do head atual foi cancelada pelo usuário ou interrompida pela queda do daemon
/// (refazer é explícito, pelo **Reanalisar**) nem depois de [`MAX_AUTO_FAILURES`] falhas nesse head: cada
/// tentativa custa o modelo. `analyses` em qualquer ordem.
pub(crate) fn auto_analysis(needs: bool, request: &DocRequest, analyses: &[Analysis]) -> bool {
    if !needs {
        return false;
    }
    let Some(head) = request.head_sha.as_deref() else { return true };
    let same: Vec<&Analysis> = analyses.iter().filter(|a| a.head_sha.eq_ignore_ascii_case(head)).collect();
    let latest = same.iter().max_by_key(|a| a.generation);
    if latest.is_some_and(|a| matches!(a.status, AnalysisStatus::Cancelled | AnalysisStatus::Interrupted)) {
        return false;
    }
    same.iter().filter(|a| a.status == AnalysisStatus::Failed).count() < MAX_AUTO_FAILURES
}

/// Abre a análise do head atual se o pedido precisa e o daemon pode abri-la sozinho ([`auto_analysis`]).
pub(crate) async fn analyze_if_needed(manager: &Manager, request: Uuid) -> Result<Option<Job>, ManagerError> {
    let (needs, detail) = blocking(manager, move |m| Ok((m.docbot_needs_analysis(request)?, m.docbot_request(request)?))).await?;
    if !auto_analysis(needs, &detail.request, &detail.analyses) {
        return Ok(None);
    }
    Ok(start_analysis(manager, &detail.request, false))
}

/// O que a vigia lembra entre as passadas.
#[derive(Default)]
struct Memory {
    /// Lacunas que a vigia já tentou preparar sozinha.
    prepared: HashSet<Uuid>,
    /// Último erro de cada pedido, para avisar no log só quando muda.
    errors: HashMap<Uuid, String>,
}

impl Memory {
    fn note_error(&mut self, request: Uuid, error: String) {
        if self.errors.get(&request) != Some(&error) {
            tracing::warn!(%request, "vigia do bot de documentação: {error}");
            self.errors.insert(request, error);
        }
    }
}

/// Os gatilhos de PR de cada bot: o core dispara as ações; o pedido de documentação aberto ganha a análise.
async fn watch_triggers(manager: &Manager, bots: &[Bot]) {
    for bot in bots {
        let fires = match manager.bot_watch_pulls(bot.id).await {
            Ok(fires) => fires,
            Err(e) => {
                tracing::warn!(bot = %bot.id, "gatilhos de PR: {e}");
                continue;
            }
        };
        for fire in fires {
            match fire.outcome {
                Ok(FireOutcome::Request(request)) => {
                    start_analysis(manager, &request, false);
                }
                Ok(FireOutcome::Task(task)) => tracing::info!(bot = %bot.id, task = %task.id, "gatilho {:?} de {}", fire.event, fire.pull.label()),
                Err(e) => tracing::warn!(bot = %bot.id, "gatilho {:?} de {}: {e}", fire.event, fire.pull.label()),
            }
        }
    }
}

/// Uma passada: os gatilhos de PR, depois relê os pedidos de cada bot ativo e prepara as lacunas novas dos
/// vínculos `allowed`.
async fn watch_once(manager: &Manager, memory: &mut Memory) {
    let bots = match blocking(manager, |m| m.bots()).await {
        Ok(bots) => bots,
        Err(e) => return tracing::warn!("vigia do bot de documentação: não deu para ler os bots: {e}"),
    };
    watch_triggers(manager, &bots).await;
    for bot in bots.into_iter().filter(|bot| !bot.paused) {
        let id = bot.id;
        let read = blocking(manager, move |m| Ok((m.docbot_requests(id)?, m.docbot_pending(id)?))).await;
        let (requests, pending) = match read {
            Ok(read) => read,
            Err(e) => {
                tracing::warn!(bot = %id, "vigia do bot de documentação: {e}");
                continue;
            }
        };
        // Os que ainda mudam, e os terminados com lacuna pendente (a edição publicada ainda pode ser mesclada).
        let mut watched: Vec<&DocRequest> = requests.iter().filter(|r| !state::is_terminal(r.state)).collect();
        for item in &pending {
            if !watched.iter().any(|r| r.id == item.request.id) {
                watched.push(&item.request);
            }
        }
        for request in watched {
            let rid = request.id;
            if analysis_running(manager, rid) {
                continue;
            }
            // Só o que o core manda reler agora (`docbot_watch`: o pedido mesclado espera com intervalo crescente).
            if let Err(e) = manager.docbot_watch(rid).await {
                memory.note_error(rid, e.to_string());
                continue;
            }
            memory.errors.remove(&rid);
            if let Err(e) = analyze_if_needed(manager, rid).await {
                memory.note_error(rid, e.to_string());
            }
        }
        // A edição que o vínculo deixa o daemon iniciar sozinho: lacunas novas, abertas, de vínculo `allowed`.
        let allowed: HashSet<Uuid> = bot.links.iter().filter(|l| l.edit == LinkEdit::Allowed).map(|l| l.id).collect();
        if allowed.is_empty() {
            continue;
        }
        let gaps = match blocking(manager, move |m| m.docbot_bot_gaps(id, true)).await {
            Ok(gaps) => gaps,
            Err(e) => {
                tracing::warn!(bot = %id, "vigia do bot de documentação: {e}");
                continue;
            }
        };
        for gap in gaps.into_iter().filter(|g| g.state == GapState::Open && allowed.contains(&g.link.id)) {
            if !memory.prepared.insert(gap.id) {
                continue;
            }
            let gap_id = gap.id;
            if let Err(e) = blocking(manager, move |m| m.docbot_prepare_gap(gap_id)).await {
                tracing::warn!(gap = %gap_id, "vigia do bot de documentação: não deu para preparar a edição: {e}");
            }
        }
    }
}

/// Tarefas ativas lidas na partida do seguidor de falhas.
const ACTIVE_SEED: usize = 5000;

/// O que os gatilhos `task_failed` e `work_item_added` abriram, no log.
pub(crate) fn log_fires(fires: &[TriggerFire]) {
    for fire in fires {
        match &fire.outcome {
            Ok(task) => tracing::info!(bot = %fire.bot, task = %task.id, "gatilho {:?} de {}", fire.event, fire.subject),
            Err(e) => tracing::warn!(bot = %fire.bot, "gatilho {:?} de {}: {e}", fire.event, fire.subject),
        }
    }
}

/// Segue o barramento e dispara os gatilhos `task_failed` na passagem de uma tarefa em andamento para `failed`.
pub(crate) fn spawn_task_failures(manager: Manager) -> tokio::task::JoinHandle<()> {
    // Assina já, antes de ler as ativas: nada que mude entre as duas coisas (ou antes de a task começar) fica de fora.
    let mut bus = manager.subscribe();
    tokio::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        let mut tracker = FailedTracker::default();
        let filter = TaskFilter { active: true, ..TaskFilter::default() };
        match blocking(&manager, move |m| m.list_tasks(ACTIVE_SEED, None, &filter)).await {
            Ok(tasks) => tracker.seed(tasks.into_iter().map(|t| t.id)),
            Err(e) => tracing::warn!("gatilhos de tarefa que falhou: não deu para ler as tarefas ativas: {e}"),
        }
        loop {
            match bus.recv().await {
                Ok(BusMessage::TaskUpdated(task)) => {
                    if !tracker.observe(&task) {
                        continue;
                    }
                    // Fora do laço: abrir a execução não segura o barramento.
                    let runner = manager.clone();
                    tokio::spawn(async move {
                        match blocking(&runner, move |m| m.bot_task_failed(&task)).await {
                            Ok(fires) => log_fires(&fires),
                            Err(e) => tracing::warn!("gatilhos de tarefa que falhou: {e}"),
                        }
                    });
                }
                Ok(BusMessage::TaskDeleted(id)) => tracker.forget(id),
                Ok(_) => {}
                Err(RecvError::Lagged(missed)) => manager.note_bus_lag(missed),
                Err(RecvError::Closed) => break,
            }
        }
    })
}

/// O laço da vigia (nada com o intervalo 0).
pub(crate) fn spawn_watch(manager: Manager, secs: u64) -> Option<tokio::task::JoinHandle<()>> {
    if secs == 0 {
        return None;
    }
    Some(tokio::spawn(async move {
        let mut memory = Memory::default();
        let mut tick = tokio::time::interval(Duration::from_secs(secs));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            watch_once(&manager, &mut memory).await;
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use av_core::docbot::PullRef;
    use chrono::{DateTime, Utc};

    fn pedido(state: RequestState, head: &str, updated_at: DateTime<Utc>) -> DocRequest {
        DocRequest {
            id: Uuid::new_v4(),
            bot_id: Uuid::new_v4(),
            pull: PullRef { owner: "acme".into(), repo: "api".into(), number: 42 },
            title: String::new(),
            source_project: Uuid::new_v4(),
            state,
            head_sha: Some(head.into()),
            merge_sha: None,
            release_tag: None,
            verdict: None,
            created_at: updated_at,
            updated_at,
            version: 1,
        }
    }

    /// Pelo JSON, como o banco guarda: campo novo com padrão não quebra o teste.
    fn analise(request: &DocRequest, head: &str, generation: u32, status: &str) -> Analysis {
        serde_json::from_value(json!({
            "id": Uuid::new_v4(), "request_id": request.id, "bot_id": request.bot_id, "head_sha": head,
            "base_sha": null, "generation": generation, "status": status, "targets": [], "report": null,
            "rejected": [], "error": null, "agent": null, "model": null, "cost_usd": null, "cost_estimated": false,
            "started_at": Utc::now(), "finished_at": null, "superseded_by": null,
        }))
        .unwrap()
    }

    #[test]
    fn reanalisa_sozinho_so_o_que_o_core_pede_e_sem_insistir() {
        let r = pedido(RequestState::Open, "bbbbbbb", Utc::now());
        // O core decide se o head atual precisa de análise; sem isso, nada.
        assert!(!auto_analysis(false, &r, &[]));
        // Head novo (a análise antiga é de outro commit) ou preparo que falhou antes de abrir a análise: abre.
        assert!(auto_analysis(true, &r, &[analise(&r, "aaaaaaa", 0, "done")]));
        assert!(auto_analysis(true, &r, &[]));
        // Uma falha no head: tenta de novo; duas, espera o usuário.
        let falhou = analise(&r, "bbbbbbb", 0, "failed");
        assert!(auto_analysis(true, &r, std::slice::from_ref(&falhou)));
        assert!(!auto_analysis(true, &r, &[falhou.clone(), analise(&r, "bbbbbbb", 1, "failed")]));
        // Cancelada pelo usuário ou interrompida pela queda do daemon: refazer é explícito.
        assert!(!auto_analysis(true, &r, &[analise(&r, "bbbbbbb", 0, "cancelled")]));
        assert!(!auto_analysis(true, &r, &[falhou, analise(&r, "bbbbbbb", 1, "interrupted")]));
        // A cancelada de outro commit não conta.
        assert!(auto_analysis(true, &r, &[analise(&r, "aaaaaaa", 0, "cancelled")]));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn tarefa_que_falha_abre_a_execucao_do_bot_uma_vez_e_a_execucao_que_falha_nao_abre_outra() {
        use av_core::docbot::{BotInput, BotTriggerInput, TriggerAction, TriggerEvent};
        let dir = tempfile::tempdir().unwrap();
        let project = av_core::paths::canonicalize(dir.path()).unwrap();
        // Toda tarefa falha, também a execução do bot: ela não pode abrir outra (seria um laço).
        let bin = av_fake_cli::sh(
            &dir.path().join("claude"),
            "cat > /dev/null\necho '{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,\"result\":\"boom\"}'\nexit 1",
        );
        let manager = Manager::with_binaries(av_core::Store::in_memory().unwrap(), [(av_core::AgentKind::ClaudeCode, bin)].into()).unwrap();
        let project = manager.add_project(project.to_str().unwrap(), Some("loja".into())).unwrap();
        let trigger = BotTriggerInput { id: None, event: TriggerEvent::TaskFailed, enabled: None, action: TriggerAction::Run, prompt: "Investigue".into() };
        let bot = manager
            .save_bot(None, BotInput { name: "Investigador".into(), home_project: Some(project.id), triggers: vec![trigger], ..BotInput::default() })
            .unwrap();
        let follower = spawn_task_failures(manager.clone());
        let spec: av_core::TaskSpec = serde_json::from_value(json!({
            "agent": "claude_code", "prompt": "oi", "cwd": project.path, "autonomy": "edit", "isolated": false
        }))
        .unwrap();
        let mut bus = manager.subscribe();
        let task = manager.submit(spec).unwrap();
        let run = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(run) = manager.bot_runs(bot.id, 10).unwrap().into_iter().next() {
                    return run;
                }
                let _ = bus.recv().await;
            }
        })
        .await
        .expect("a falha não abriu a execução do bot");
        assert_eq!(manager.get_task(task.id).unwrap().status, av_core::TaskStatus::Failed);
        assert_eq!(run.meta.get("bot.task"), Some(&task.id.to_string()));
        tokio::time::timeout(Duration::from_secs(10), async {
            while !manager.get_task(run.id).unwrap().status.is_settled() {
                let _ = bus.recv().await;
            }
        })
        .await
        .expect("a execução não terminou");
        assert_eq!(manager.get_task(run.id).unwrap().status, av_core::TaskStatus::Failed);
        // Mexer na tarefa que já falhou (fixar) não dispara de novo, e a execução que falhou não abriu outra.
        manager.annotate(task.id, Some(true), None, None).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(manager.bot_runs(bot.id, 10).unwrap().len(), 1);
        follower.abort();
    }

    #[test]
    fn intervalo_da_vigia_padrao_minimo_e_desligado() {
        assert_eq!(watch_interval_from(None), DEFAULT_WATCH_SECS);
        assert_eq!(watch_interval_from(Some("0")), 0);
        assert_eq!(watch_interval_from(Some("10")), MIN_WATCH_SECS);
        assert_eq!(watch_interval_from(Some(" 900 ")), 900);
        assert_eq!(watch_interval_from(Some("x")), DEFAULT_WATCH_SECS);
    }
}
