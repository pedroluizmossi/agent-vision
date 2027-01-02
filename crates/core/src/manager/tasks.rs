//! Ciclo de vida das tarefas: envio, reenvio, mensagens, cancelamento e filas.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use rusqlite::OptionalExtension;
use uuid::Uuid;

use crate::adapters::{self, Turn};
use crate::git;
use crate::model::{Autonomy, CancelledBy, MessageOrigin, Task, TaskSpec, TaskStatus, WaitReason, WorktreeState};

use crate::store::deliveries::TurnStart;
use super::{Manager, ManagerError, Result, RESUME_MESSAGE, SubmitOptions};
use crate::paths::expand_home;

impl Manager {
    /// Agenda a próxima ocorrência de uma tarefa que repete todo dia. `Err`: a repetição acaba aqui, com o motivo.
    pub(super) fn schedule_next(&self, task: &Task) -> Result<()> {
        let mut spec = task.spec.clone();
        let Some(at) = spec.start_at else { return Ok(()) };
        let at = crate::schedules::next_day(at, Utc::now(), &chrono::Local);
        spec.start_at = Some(at);
        if let Err(e) = self.renew_spec(&mut spec) {
            tracing::warn!(task = %task.id, "não deu para conferir a próxima repetição: {e}");
        }
        // Um reinício entre o agendamento e a abertura da CLI passa por aqui de novo: não repete a próxima. O mesmo pedido em
        // outra CLI (a comparação) é outra repetição.
        let account = |s: &TaskSpec| s.account.clone().or_else(|| self.default_account(s.agent));
        let same = |s: &TaskSpec| {
            s.repeat_daily && s.start_at == Some(at) && s.prompt == spec.prompt && s.parts == spec.parts && s.cwd == spec.cwd && s.agent == spec.agent
                && s.preset_id == spec.preset_id && s.model == spec.model && s.effort == spec.effort && account(s) == account(&spec)
                && s.isolated == spec.isolated && s.base_branch == spec.base_branch
        };
        let queued = self.inner.store.tasks_with_status(TaskStatus::Queued).unwrap_or_default();
        if queued.iter().any(|t| same(&t.spec)) {
            return Ok(());
        }
        // Sem os anexos, a repetição ainda vale: o pedido é o mesmo.
        let attachments = self.copy_first_attachments(task.id).unwrap_or_else(|e| {
            tracing::warn!(task = %task.id, "não deu para copiar os anexos para a próxima repetição: {e}");
            Vec::new()
        });
        let options = SubmitOptions { attachments, settled: true, origin: Some(MessageOrigin::Automation), ..Default::default() };
        self.submit_inner_with(spec, None, None, None, options).map(drop)
    }

    /// Com `AV_RESUME_INTERRUPTED`, continua pela sessão da CLI as tarefas do usuário que o
    /// reinício interrompeu (as subtarefas ficam a cargo de quem as delegou). Vale uma vez.
    pub fn resume_interrupted(&self) -> usize {
        if !self.limits().resume_interrupted {
            return 0;
        }
        let ids = std::mem::take(&mut *self.inner.interrupted.lock().unwrap());
        let mut resumed = 0;
        for id in ids {
            // A coordenação reconstrói o aviso específico em resume_deliveries.
            if self.inner.store.read_work(|conn| crate::store::work::resuming(conn, id)).unwrap_or(false) { continue; }
            // Continua o mesmo pedido, de quem ele for.
            let from_user = self.get_task(id).is_ok_and(|task| task.asked_by_user);
            match self.send_message_with(id, RESUME_MESSAGE.to_owned(), super::MessageOptions { from_user, ..super::MessageOptions::by_system(RESUME_MESSAGE) }) {
                Ok(_) => resumed += 1,
                Err(e) => tracing::warn!(task = %id, "não deu para continuar a tarefa interrompida: {e}"),
            }
        }
        resumed
    }

    /// Religa as tarefas agendadas e as subtarefas que esperavam na fila quando o daemon parou, na mesma ordem, e manda a
    /// mensagem que esperava o fim de um turno que a queda só fechou (o do terminal, a correção de um painel).
    pub fn resume_scheduled(&self) -> Result<usize> {
        let mut resumed = 0;
        let mut waiting = self.inner.store.tasks_with_status(TaskStatus::Queued)?;
        waiting.retain(Task::waits_again);
        waiting.sort_by_key(|t| t.created_at);
        for mut task in waiting {
            let started = self.program_for(task.spec.agent).and_then(|program| {
                let seq = self.inner.store.last_seq(task.id)?;
                let mut turn = Turn::first(&task.spec);
                turn.attachments = self.first_attachments(task.id);
                (turn.origin, turn.plugin) = (task.origin, task.origin_plugin.clone());
                let gated = task.spec.start_at.is_none();
                Ok(self.start(task.clone(), program, turn, seq, TurnStart { gated, asked_by_user: task.asked_by_user, ..TurnStart::default() })?)
            });
            // Só esta falha: as outras não esperam a CLI dela voltar.
            if let Err(e) = started {
                tracing::warn!(task = %task.id, "a tarefa que esperava não abriu depois do reinício: {e}");
                task.summary = Some(e.to_string());
                task.finished_at = Some(Utc::now());
                task.waiting = None;
                let done = self.close_turn(&mut task, TaskStatus::Failed, None, false);
                self.turn_ended(&task, done);
                continue;
            }
            resumed += 1;
        }
        let stranded = std::mem::take(&mut *self.inner.stranded.lock().unwrap());
        for id in stranded {
            self.deliver_queued(id);
        }
        Ok(resumed)
    }

    /// Delega uma nova tarefa e começa a executá-la imediatamente.
    pub fn submit(&self, spec: TaskSpec) -> Result<Task> {
        self.submit_inner_with(spec, None, None, None, SubmitOptions::default())
    }

    /// Como [`Manager::submit`], com o que um cliente da API manda junto: `meta` inicial e
    /// `client_ref`. Com um `client_ref` que já existe, devolve a tarefa que o usou, sem criar outra
    /// (o `bool` diz se criou). Dois envios iguais ao mesmo tempo criam uma tarefa só: a checagem e a
    /// gravação acontecem sob `Inner.claims` (chave tirada do `client_ref`), e o índice único
    /// `tasks_client_ref` garante o mesmo no banco.
    pub fn submit_with(&self, spec: TaskSpec, options: SubmitOptions) -> Result<(Task, bool)> {
        crate::model::validate_meta(&options.meta).map_err(ManagerError::Invalid)?;
        let Some(client_ref) = options.client_ref.clone() else {
            return Ok((self.submit_inner_with(spec, None, None, None, options)?, true));
        };
        crate::model::valid_client_ref(&client_ref).map_err(ManagerError::Invalid)?;
        let _claim = self.inner.claims.lock(client_ref_key(&client_ref));
        if let Some(existing) = self.inner.store.task_by_client_ref(&client_ref)? {
            return Ok((existing, false));
        }
        match self.submit_inner_with(spec, None, None, None, options) {
            Ok(task) => Ok((task, true)),
            // Só o índice único pararia aqui (outra gravação com o mesmo `client_ref`): vale a dela.
            Err(e) => match self.inner.store.task_by_client_ref(&client_ref)? {
                Some(existing) => Ok((existing, false)),
                None => Err(e),
            },
        }
    }

    /// Nova tarefa que retoma uma sessão local da CLI (feita fora do daemon): o primeiro turno
    /// já roda com `--resume`/`resume`. Fica na pasta da sessão, sem worktree.
    pub fn continue_session(&self, spec: TaskSpec, session_id: String) -> Result<Task> {
        self.continue_session_with(spec, session_id, SubmitOptions::default())
    }

    /// Como [`Manager::continue_session`], com o `meta` inicial de `options`.
    pub fn continue_session_with(&self, mut spec: TaskSpec, session_id: String, options: SubmitOptions) -> Result<Task> {
        if session_id.trim().is_empty() {
            return Err(ManagerError::Invalid("sessão sem id".into()));
        }
        crate::model::validate_meta(&options.meta).map_err(ManagerError::Invalid)?;
        let held = |t: &Task| t.waiting == Some(WaitReason::Background) && t.spec.agent == spec.agent && t.session_id.as_deref() == Some(session_id.trim());
        if self.inner.store.tasks_with_status(TaskStatus::Running)?.iter().any(held) {
            return Err(ManagerError::Conflict("esta sessão está aberta numa conversa com algo em segundo plano; continue por ela, ou pare o comando antes".into()));
        }
        // A sessão pode ser a de uma tarefa com o processo vivo aberto (ADR 0028): ele fecha antes.
        self.close_live_session(spec.agent, session_id.trim());
        spec.isolated = false;
        self.submit_inner_with(spec, None, None, Some(session_id), SubmitOptions { client_ref: None, settled: true, ..options })
    }

    /// Reenvia uma tarefa com a mesma especificação, como uma nova tarefa.
    pub fn retry(&self, id: Uuid) -> Result<Task> {
        self.retry_with(id, BTreeMap::new(), false)
    }

    /// Como [`Manager::retry`], acrescentando `extra` ao `meta` copiado da original (o daemon marca ali
    /// o reenvio pedido por um plugin). `from_user`: quem reenvia é o usuário; o pedido só conta como dele se já era.
    pub fn retry_with(&self, id: Uuid, extra: BTreeMap<String, String>, from_user: bool) -> Result<Task> {
        self.retry_asked(id, extra, false, from_user)
    }

    /// O reenvio que alguém pediu. `invoked`: quem pediu foi a tarefa mãe, e o resultado volta a ela.
    pub(super) fn retry_asked(&self, id: Uuid, extra: BTreeMap<String, String>, invoked: bool, from_user: bool) -> Result<Task> {
        // O reenvio pedido toma o lugar do automático que ainda ia sair, também para quem acompanha a tarefa.
        let pending = self.inner.retrying.lock().unwrap().remove(&id);
        let retried = self.retry_inner(id, false, extra, None, invoked, from_user);
        if pending {
            self.retry_settled(id, retried.as_ref().ok().map(|task| task.id));
        }
        retried
    }

    /// Deixa a especificação de uma tarefa que já existe pronta para um envio novo (reenvio, repetição, ramo).
    pub(super) fn renew_spec(&self, spec: &mut TaskSpec) -> Result<()> {
        // Se o preset foi apagado, vale o que a tarefa copiou dele.
        if spec.preset_id.is_some_and(|id| !self.presets().is_ok_and(|all| all.iter().any(|p| p.id == id))) {
            spec.preset_id = None;
        }
        // Sem preset, quem escolhe os plugins é o padrão de agora, e não o do envio original.
        if spec.preset_id.is_none() {
            spec.plugin_tools.clear();
        }
        self.forget_missing_tools(spec)
    }

    /// Reenvio automático de uma tarefa que falhou: gasta uma das tentativas que ela tinha. `prompt`
    /// troca as instruções (a nova tentativa de um item devolvido pela coordenadora); `invoked`: o resultado é
    /// entregue à tarefa mãe.
    pub(super) fn retry_inner(&self, id: Uuid, automatic: bool, extra: BTreeMap<String, String>, prompt: Option<String>, invoked: bool, from_user: bool) -> Result<Task> {
        let mut original = self.get_task(id)?;
        // O reenvio repete o primeiro pedido: depois de outro turno, a marca da tarefa já não é a dele.
        let from_user = from_user && prompt.is_none() && original.turns == 1 && original.asked_by_user;
        if let Some(prompt) = prompt {
            // O que foi junto do pedido original já está no texto novo.
            (original.spec.prompt, original.spec.parts) = (prompt, Vec::new());
        }
        if automatic {
            original.spec.auto_retry = original.spec.auto_retry.saturating_sub(1);
        }
        let shared_dirs = self.space_dirs(&original)?;
        self.renew_spec(&mut original.spec)?;
        // O reenvio de uma subtarefa continua no mesmo lugar da árvore.
        let parent = original.parent_id.and_then(|p| self.inner.store.get_task(p).ok().flatten());
        // A espera e o horário já foram cumpridos (ou falharam) na tarefa original.
        original.spec.after = None;
        original.spec.start_at = None;
        original.spec.repeat_daily = false;
        // `meta` acompanha o reenvio, como as etiquetas; o `client_ref` fica só na original.
        let mut meta = original.meta;
        meta.extend(extra);
        // A sessão do terminal que pediu a execução do bot não alcança o reenvio, que é de quem reenviou.
        meta.remove(super::hub::BOT_TERMINAL_META);
        // O reenvio não retoma a sessão da mesma CLI; o de outra CLI leva o histórico nas instruções e continua marcado.
        if meta.get("handoff.agent").is_some_and(|from| from == original.spec.agent.as_str()) {
            meta.remove("handoff.agent");
            meta.remove("handoff.session");
        }
        crate::model::validate_meta(&meta).map_err(ManagerError::Invalid)?;
        let attachments = self.copy_first_attachments(id)?;
        let (origin, plugin) = (original.origin, original.origin_plugin.clone());
        let options = SubmitOptions { meta, attachments, invoked, shared_dirs, settled: true, from_user, origin, plugin, ..Default::default() };
        let retried = self.submit_inner_with(original.spec, Some(id), parent.as_ref(), None, options)?;
        // O reenvio toma o lugar da original: ela não volta sozinha quando o limite renovar.
        if original.limit_resume.is_some() {
            self.cancel_limit_resume(id)?;
        }
        Ok(retried)
    }

    /// Cria a subtarefa de revisão: o preset `review_with`, com a autonomia dele, na worktree da tarefa,
    /// com o diff no prompt. A resposta fica na árvore da tarefa.
    pub(super) fn start_review(&self, task: &Task) {
        let (Some(preset_id), Some(wt)) = (task.spec.review_with, task.worktree.clone()) else { return };
        if self.awaiting_plan(task) { return; }
        let Ok(Some(preset)) = self.presets().map(|all| all.into_iter().find(|p| p.id == preset_id)) else {
            tracing::warn!(task = %task.id, "preset de revisão {preset_id} não existe mais");
            return;
        };
        let diff = match git::review(&wt) {
            Ok(review) => review
                .files
                .iter()
                .map(|f| format!("--- {} (+{} -{})\n{}", f.path, f.additions, f.deletions, f.patch))
                .collect::<Vec<_>>()
                .join("\n"),
            // O revisor roda na worktree e pode ver o histórico por conta própria.
            Err(e @ git::GitError::StartUnknown) => format!("(diff indisponível: {e})"),
            Err(e) => {
                tracing::warn!(task = %task.id, "sem diff para revisar: {e}");
                return;
            }
        };
        let diff: String = diff.chars().take(40_000).collect();
        let criteria = if task.spec.criteria.is_empty() {
            String::new()
        } else {
            let list: Vec<String> = task.spec.criteria.iter().map(|c| format!("- {c}")).collect();
            format!("\n\nConfira cada critério de aceite (cumprido ou não, e por quê):\n{}", list.join("\n"))
        };
        let prompt = format!(
            "Revise as mudanças que a tarefa anterior fez nesta worktree (branch {}). O pedido era:\n\n{}\n\nDiff:\n```diff\n{}\n```\n\nAponte bugs, riscos e o que falta; {}não edite arquivos.{}\n\n{}",
            wt.branch, task.spec.full_prompt(), diff,
            if preset.autonomy == Autonomy::ReadOnly { "" } else { "rode os testes e os comandos que ajudarem a confirmar, mas " },
            criteria,
            crate::review_form::how_to_finish()
        );
        let spec = TaskSpec {
            base_branch: None,
            shared_dirs: Vec::new(),
            panels: false,
            agent: preset.agent,
            prompt,
            cwd: task.run_dir().to_owned(),
            role: None,
            model: preset.model.clone(),
            effort: preset.effort.clone(),
            autonomy: preset.autonomy,
            isolated: false,
            source: task.spec.source.clone(),
            related: Vec::new(),
            preset_id: Some(preset.id),
            instructions: None,
            delegates_to: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            review_of: Some(task.id),
            criteria: Vec::new(),
            timeout_secs: None,
            chat: false,
            chat_kind: Default::default(),
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            connections: None,
            skills: None,
            account: None,
            chosen_by: None,
            parts: Vec::new(),
        };
        let options = SubmitOptions { origin: Some(MessageOrigin::System), ..Default::default() };
        if let Err(e) = self.submit_inner_with(spec, None, Some(task), None, options) {
            tracing::warn!(task = %task.id, "a revisão automática não começou: {e}");
        }
    }

    /// Revisão de uma worktree (`TaskSpec::review_of`): só da própria tarefa mãe (a revisão automática)
    /// ou de uma irmã (o `review` do `delegate`), com a worktree aberta e parada. A revisão roda
    /// na pasta da worktree, e é dali que a ferramenta `changes` tira o diff.
    fn bind_review(&self, spec: &mut TaskSpec, target: Uuid, parent: Option<&Task>, terminal: Option<&crate::model::TerminalOrigin>) -> Result<()> {
        let invalid = |message: &str| Err(ManagerError::Invalid(message.into()));
        let target = match (parent, terminal) {
            (Some(parent), _) if target == parent.id => parent.clone(),
            (None, None) => return invalid("só uma subtarefa revisa a worktree de outra tarefa"),
            _ => self.get_task(target)?,
        };
        let owned = match parent {
            Some(parent) => target.id == parent.id || target.parent_id == Some(parent.id),
            None => target.terminal.as_ref() == terminal,
        };
        if !owned {
            return invalid("a revisão só alcança uma subtarefa de quem delega");
        }
        let is_parent = parent.is_some_and(|p| p.id == target.id);
        self.check_review(&target, is_parent)?;
        target.run_dir().clone_into(&mut spec.cwd);
        spec.isolated = false;
        Ok(())
    }

    /// A worktree de `target` está aberta e parada. A revisão na fila confere de novo ao abrir.
    pub(super) fn check_review(&self, target: &Task, is_parent: bool) -> Result<()> {
        let invalid = |message: &str| Err(ManagerError::Invalid(message.into()));
        if !target.worktree.as_ref().is_some_and(|w| w.state == WorktreeState::Active) {
            return invalid("a subtarefa a revisar não tem uma worktree aberta");
        }
        if !is_parent && self.inner.running.lock().unwrap().contains_key(&target.id) {
            return invalid("a subtarefa a revisar ainda está rodando; espere ela parar");
        }
        // Mesclar e descartar conferem os revisores já com `merging` ocupado (`claim_worktree`): o que chega
        // depois disso para aqui, e a pasta não some debaixo da CLI dele.
        if self.inner.merging.lock().unwrap().contains(&target.id) {
            return invalid("a worktree da subtarefa a revisar está sendo mesclada, descartada ou publicada; tente de novo em seguida");
        }
        Ok(())
    }

    /// Agenda o reenvio automático depois da espera configurada. Quem age antes (reenvia, manda mensagem, encerra ou para
    /// tudo) passa na frente, e ele não sai.
    pub(super) fn schedule_auto_retry(&self, task: &Task) {
        // A cadeia de `retry_of`, da tarefa que falhou para trás, com as tentativas de cada uma.
        let store = &self.inner.store;
        let chain = std::iter::successors(Some(task.clone()), |t| {
            t.retry_of.and_then(|id| store.get_task(id).ok().flatten())
        })
        .map(|t| t.spec.auto_retry);
        let attempt = retry_attempt(chain);
        let delay = Duration::from_secs(self.limits().retry_delay_secs.saturating_mul(attempt));
        let mgr = self.clone();
        let id = task.id;
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let retry = move || {
                let wanted = mgr.inner.retrying.lock().unwrap().contains(&id);
                let untouched = |t: Task| t.status == TaskStatus::Failed && t.turns == 1 && t.closed_at.is_none();
                if !wanted || !mgr.get_task(id).is_ok_and(untouched) {
                    mgr.retry_settled(id, None);
                    return Ok(None);
                }
                let retried = mgr.retry_inner(id, true, BTreeMap::new(), None, false, true);
                mgr.retry_settled(id, retried.as_ref().ok().map(|t| t.id));
                retried.map(Some)
            };
            if let Err(e) = super::blocking_op(retry).await {
                tracing::warn!(task = %id, "a tentativa automática não começou: {e}");
            }
        });
    }

    /// O reenvio que tomou o lugar de uma tarefa que falhou com tentativas automáticas sobrando.
    pub(super) fn retried_as(&self, failed: &Task) -> Option<Uuid> {
        if failed.status != TaskStatus::Failed || failed.spec.auto_retry == 0 || failed.turns != 1 {
            return None;
        }
        // A mesma expressão do índice `tasks_retry`.
        const NEWEST: &str = "SELECT id FROM tasks WHERE json_extract(data, '$.retry_of') = ?1 ORDER BY created_at DESC LIMIT 1";
        let found = self.inner.store.read_work(|conn| Ok(conn.query_row(NEWEST, [failed.id.to_string()], |r| r.get::<_, String>(0)).optional()?));
        found.ok().flatten()?.parse().ok()
    }

    /// Continua a conversa de uma tarefa parada, retomando a sessão da CLI.
    pub fn send_message(&self, id: Uuid, text: String) -> Result<Task> {
        // Da checagem até o `start` pôr a tarefa em `running`, só um pedido por tarefa: dois envios
        // juntos abririam duas CLIs na mesma sessão, gravando eventos com o mesmo `seq`.
        self.send_message_with(id, text, super::MessageOptions::default())
    }

    /// Cancela tudo o que não assentou, de um projeto ou de todos, inclusive as subtarefas de quem já assentou,
    /// que fica como está. O projeto de uma subtarefa é o da raiz: a pasta dela pode ser uma worktree. Devolve
    /// em quantas árvores algo parou.
    pub fn cancel_all(&self, project: Option<Uuid>) -> Result<usize> {
        let dir = match project {
            Some(id) => Some(self.project(id)?.path),
            None => None,
        };
        let inside = |cwd: &str| dir.as_deref().is_none_or(|d| crate::paths::is_within(cwd, d));
        let mut pending = std::collections::HashSet::new();
        // As que esperam o plano renovar também param. Antes de ler o que está ativo: uma volta que saiu neste meio
        // tempo já aparece rodando (a volta e o cancelamento dividem a trava da tarefa).
        for task in self.inner.store.tasks_with_limit_resume()? {
            if inside(task.origin()) {
                self.cancel_limit_resume(task.id)?;
                pending.insert(task.root());
            }
        }
        let mut roots = std::collections::HashSet::new();
        for status in [TaskStatus::Queued, TaskStatus::Running, TaskStatus::Waiting, TaskStatus::Blocked] {
            roots.extend(self.inner.store.tasks_with_status(status)?.iter().map(Task::root));
        }
        let mut targets = Vec::new();
        for root in roots {
            let tree = self.inner.store.tree(root)?;
            // Se a raiz foi apagada, vale a pasta da mais antiga que sobrou.
            let Some(first) = tree.iter().find(|t| t.id == root).or(tree.first()) else { continue };
            if !inside(&first.spec.cwd) {
                continue;
            }
            for top in tree.iter().filter(|t| t.parent_id.is_none_or(|p| !tree.iter().any(|o| o.id == p))) {
                targets.extend(with_descendants(&tree, top));
            }
        }
        // As que falharam e ainda iam sair de novo sozinhas também param.
        let retrying: Vec<Uuid> = self.inner.retrying.lock().unwrap().iter().copied().collect();
        for id in retrying {
            if let Some(task) = self.inner.store.get_task(id)?.filter(|t| inside(t.origin()))
                && self.inner.retrying.lock().unwrap().remove(&id)
            {
                pending.insert(task.root());
            }
        }
        // Antes de parar os alvos: o fim deles acordaria quem os acompanha.
        self.drop_watches_of(|t| inside(t.origin()))?;
        // Todas as árvores numa passada: a vaga que uma solta não abre a fila de outra.
        let stopped = self.cancel_targets(&targets, CancelledBy::User)?;
        pending.extend(targets.iter().filter(|t| stopped.contains(&t.id)).map(Task::root));
        Ok(pending.len())
    }

    /// Faz uma tarefa na fila começar já: ignora o horário, a tarefa anterior, a pausa do projeto e a
    /// vaga da fila.
    pub fn start_now(&self, id: Uuid) -> Result<()> {
        let task = self.get_task(id)?;
        if task.status != TaskStatus::Queued || !self.inner.running.lock().unwrap().contains_key(&id) {
            return Err(ManagerError::NotRunning(id));
        }
        // A dependência do item planejado não é da fila: começar agora não a fura.
        if task.waiting == Some(WaitReason::Dependency) && task.spec.after.is_none() && !self.work_dependencies_ready(id)? {
            return Err(ManagerError::Conflict(
                "esta execução espera as dependências do item planejado serem aceitas; aceite-as no planejamento para ela começar".into(),
            ));
        }
        self.inner.forced.lock().unwrap().insert(id);
        self.inner.force_wake.notify_waiters();
        Ok(())
    }

    /// Cancela a tarefa e, junto, tudo o que ainda não terminou abaixo dela.
    pub fn cancel(&self, id: Uuid) -> Result<()> {
        self.cancel_by(id, CancelledBy::User)
    }

    /// [`Manager::cancel`] a pedido de `by`, que fica no log.
    pub(crate) fn cancel_by(&self, id: Uuid, by: CancelledBy) -> Result<()> {
        let task = self.get_task(id)?;
        if self.cancel_targets(&self.with_descendants(&task)?, by)?.is_empty() {
            return Err(ManagerError::NotRunning(id));
        }
        Ok(())
    }

    /// A tarefa e tudo abaixo dela, de cima para baixo.
    fn with_descendants(&self, task: &Task) -> Result<Vec<Task>> {
        Ok(with_descendants(&self.inner.store.tree(task.root())?, task))
    }

    /// Cancela, das tarefas em `targets`, as que não assentaram, e devolve quais. As paradas (`waiting` e
    /// `blocked`) são gravadas aqui, e tudo vai de cima para baixo: as entregas de uma tarefa caem, sob a trava
    /// dela, antes de qualquer filha parar, então o fim de uma filha não acorda um pai já cancelado. De um pai já
    /// assentado caem só as das filhas que param agora: o resultado das que terminaram continua com ele.
    fn cancel_targets(&self, targets: &[Task], by: CancelledBy) -> Result<std::collections::HashSet<Uuid>> {
        let ids: std::collections::HashSet<Uuid> = targets.iter().map(|t| t.id).collect();
        let mut stopped = std::collections::HashSet::new();
        let mut parked = Vec::new();
        let mut senders = Vec::new();
        for target in targets.iter().map(|t| t.id) {
            let _claim = self.inner.claims.lock(target);
            if self.inner.store.write_work(|conn| Ok(crate::store::work::stop_coordination(conn, target)?))? {
                stopped.insert(target);
            }
            if self.inner.store.get_task(target)?.is_some_and(|t| !t.status.is_settled()) {
                self.inner.store.mark_cancelled_by_user(target)?;
            }
            if let Some(task) = self.cancel_parked(target, by)? {
                stopped.insert(target);
                parked.push(task);
            } else if let Some(sender) = self.inner.running.lock().unwrap().remove(&target) {
                self.inner.cancelled_by.lock().unwrap().insert(target, by);
                self.inner.store.drop_deliveries(target)?;
                stopped.insert(target);
                senders.push(sender);
            } else {
                for delivery in self.inner.store.deliveries(target)?.iter().filter(|d| ids.contains(&d.child)) {
                    self.inner.store.drop_stopped_child(target, delivery.child)?;
                }
            }
        }
        for tx in senders {
            let _ = tx.send(());
        }
        // As que rodavam avisam quem as delegou no fim do turno delas.
        for task in parked {
            self.settled(&task, false);
        }
        Ok(stopped)
    }

    /// Cancela uma tarefa parada que ainda não terminou: não há CLI a encerrar, então o fim é gravado aqui.
    /// `None` se ela não está em `waiting` nem `blocked`. Chamado com `claims` dela seguro, como quem abre um
    /// turno: ou o turno já aparece aqui, ou encontra a tarefa cancelada.
    fn cancel_parked(&self, id: Uuid, by: CancelledBy) -> Result<Option<Task>> {
        // Apagada entre a listagem e aqui: não há o que cancelar.
        let Some(mut task) = self.inner.store.get_task(id)? else { return Ok(None) };
        if !task.status.is_idle() || task.status.is_settled() {
            return Ok(None);
        }
        task.finished_at = Some(Utc::now());
        // Cancelada, ninguém mais responde à pergunta.
        task.asking = false;
        let seq = self.inner.store.last_seq(id)? + 1;
        self.inner.cancelled_by.lock().unwrap().insert(id, by);
        self.close_locked(&mut task, TaskStatus::Cancelled, Some(seq));
        Ok(Some(task))
    }

    /// O que o envio faz com o pedido antes de abrir a CLI: copia o preset, acrescenta critérios
    /// e instruções do projeto, normaliza a pasta. Usado no envio e na prévia.
    fn prepare_spec(&self, mut spec: TaskSpec, workspace: Option<(String, Vec<String>)>, parent: Option<&Task>, settled: bool) -> Result<TaskSpec> {
        if crate::model::is_blank(&spec.prompt, &spec.parts) {
            return Err(ManagerError::Invalid("o prompt não pode ser vazio".into()));
        }
        spec.related = crate::model::normalize_related(spec.source.as_ref(), std::mem::take(&mut spec.related))
            .map_err(ManagerError::Invalid)?;
        spec.criteria = spec.criteria.iter().map(|c| c.trim().to_owned()).filter(|c| !c.is_empty()).collect();
        let mut preset_tools: (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        let mut chosen_preset = None;
        if let Some(id) = spec.preset_id {
            let presets = self.presets()?;
            let preset = presets.iter().find(|p| p.id == id).cloned().ok_or(ManagerError::PresetNotFound(id))?;
            preset_tools = (preset.connections.clone(), preset.skills.clone());
            chosen_preset = Some(preset.clone());
            spec.role = Some(preset.name);
            // A missão e os vínculos de um bot (`Manager::bot_run`) ficam depois das instruções do preset, também
            // no reenvio, que recompõe as instruções a partir do preset.
            let bot = spec.instructions.as_deref().and_then(crate::bots::bot_block).map(str::to_owned);
            // Outro preset citado por id (`{{preset:<id>}}`) vai com o nome que tem agora.
            spec.instructions = Some(crate::presets::expand_refs(&preset.instructions, &presets)).filter(|text| !text.is_empty());
            if let Some(bot) = bot {
                spec.instructions = Some(match spec.instructions.take() {
                    Some(own) => format!("{own}\n\n{bot}"),
                    None => bot,
                });
            }
            spec.delegates_to = Some(preset.delegates_to);
            spec.mcp_servers = preset.mcp_servers;
            spec.plugin_tools = preset.plugin_tools;
        } else if spec.mcp_servers.iter().any(|s| s.token_env.is_some()) {
            // Sem preset, quem envia escolheria qual variável do daemon vai para qual servidor.
            return Err(ManagerError::Invalid("o token de um servidor MCP só vale num preset".into()));
        } else if !spec.plugin_tools.is_empty() {
            // Sem preset, só a política do hospedeiro escolhe os plugins, nunca o envio.
            return Err(ManagerError::Invalid("o envio sem preset não pode escolher ferramentas de plugin".into()));
        }
        spec.plugin_tools = crate::model::validate_plugin_tools(&spec.plugin_tools).map_err(ManagerError::Invalid)?;
        spec.mcp_servers = crate::model::validate_mcp_servers(&spec.mcp_servers).map_err(ManagerError::Invalid)?;
        if !spec.criteria.is_empty() {
            let list: Vec<String> = spec.criteria.iter().map(|c| format!("- {c}")).collect();
            let block = format!(
                "Critérios de aceite (a tarefa só está pronta quando todos forem cumpridos; termine dizendo como cada um foi atendido):\n{}",
                list.join("\n")
            );
            spec.instructions = Some(match spec.instructions.take().filter(|i| !i.trim().is_empty()) {
                Some(own) if own.contains(&block) => own,
                Some(own) => format!("{own}\n\n{block}"),
                None => block,
            });
        }
        if spec.timeout_secs.is_some_and(|s| s == 0 || s > 86_400) {
            return Err(ManagerError::Invalid("o tempo máximo precisa ficar entre 1 segundo e 24 horas".into()));
        }
        let cwd = expand_home(&spec.cwd);
        if !cwd.is_dir() {
            return Err(ManagerError::Invalid(format!(
                "diretório de trabalho não existe: {}",
                cwd.display()
            )));
        }
        spec.cwd = crate::paths::canonicalize(&cwd)
            .map_err(anyhow::Error::from)?
            .display()
            .to_string();
        // Instruções do projeto (o mais específico que contém a pasta) vão junto, copiadas no envio.
        let project = self.project_for_dir(&spec.cwd)?;
        self.settle_choice(&mut spec, chosen_preset.as_ref(), project.as_ref(), parent, settled)?;
        if let Some(effort) = spec.effort.as_deref().filter(|e| !crate::model::valid_effort(e)) {
            return Err(ManagerError::Invalid(format!("esforço inválido: {effort}")));
        }
        // Vale para toda origem: app, `av`, MCP `delegate`, bots e agendamentos.
        self.check_model(spec.agent, spec.model.as_deref(), spec.effort.as_deref())?;
        if spec.preset_id.is_none() && let Some(select) = self.inner.default_plugins.get() {
            spec.plugin_tools = crate::model::validate_plugin_tools(&select(project.as_ref().map(|p| p.id)))
                .map_err(ManagerError::Invalid)?;
        }
        if let Some(project) = project.as_ref().filter(|p| !p.instructions.is_empty()) {
            let block = format!("Instruções do projeto {}:\n{}", project.name, project.instructions);
            spec.instructions = Some(match spec.instructions.take().filter(|i| !i.trim().is_empty()) {
                Some(own) if own.contains(&block) => own,
                Some(own) => format!("{own}\n\n{block}"),
                None => block,
            });
        }
        // As preferências de agora (ADR 0108): o reenvio e a repetição trazem as de quando foram enviados.
        let own = spec.instructions.take().map(|text| crate::preferences::without_block(&text)).filter(|text| !text.trim().is_empty());
        spec.instructions = match (own, crate::preferences::block(&self.preferences()?)) {
            (Some(own), Some(block)) => Some(format!("{own}\n\n{block}")),
            (own, block) => own.or(block),
        };
        self.resolve_layers(&mut spec, project.as_ref(), (&preset_tools.0, &preset_tools.1))?;
        // Só o cadastro do espaço decide as pastas, nunca o pedido.
        // A conversa explícita usa só o espaço escolhido, mesmo se o projeto pertence a vários.
        if let Some((context, dirs)) = workspace {
            spec.shared_dirs = dirs;
            spec.instructions = Some(match spec.instructions {
                Some(base) => format!("{base}\n\n{context}"),
                None => context,
            });
        } else if let Some(project) = &project {
            spec.shared_dirs = self.shared_dirs(project)?;
        } else {
            spec.shared_dirs.clear();
        }
        let isolated = spec.isolated;
        spec.base_branch = spec.base_branch.map(|name| name.trim().to_owned()).filter(|name| isolated && !name.is_empty());
        Ok(spec)
    }

    /// Só para os testes: o que o envio faria com o pedido.
    #[doc(hidden)]
    pub fn prepare_spec_for_tests(&self, spec: TaskSpec) -> Result<TaskSpec> {
        self.prepare_spec(spec, None, None, false)
    }

    /// Como a tarefa seria enviada, sem criar nada: as instruções finais e o comando da CLI.
    pub fn preview(&self, spec: TaskSpec) -> Result<crate::model::TaskPreview> {
        let spec = self.prepare_spec(spec, None, None, false)?;
        let program = self
            .resolve_binary(spec.agent)
            .unwrap_or_else(|| PathBuf::from(spec.agent.binary()));
        let spec = TaskSpec { panels: self.teaches_panels(None, &spec, &Default::default()), ..spec };
        let mut turn = Turn {
            asks_user: Self::speaks_to_user(None, &spec), code_mode: self.new_session_code_mode(spec.agent),
            // O id da tarefa ainda não existe, e nada é gravado.
            rules_dir: (spec.agent == crate::AgentKind::Agy).then(|| self.inner.attachments_dir.read().unwrap().join("<id>").display().to_string()),
            ..Turn::first(&spec)
        };
        turn.compose();
        let invocation = adapters::build_invocation(&spec, program, &turn);
        Ok(crate::model::TaskPreview {
            instructions: spec.instructions.clone(),
            role: spec.role.clone(),
            cwd: spec.cwd.clone(),
            program: invocation.program.display().to_string(),
            args: invocation.args,
            stdin: invocation.stdin,
            labels: self.apply_label_rules(&spec, Vec::new()),
        })
    }

    /// O envio, com `meta` e `client_ref` de `options` já validados por quem chama. Só o envio
    /// do cliente, o reenvio, a repetição diária (só os anexos) e a delegação de um item planejado passam
    /// algo aqui: revisão e as outras subtarefas nascem sem.
    pub(super) fn submit_inner_with(
        &self,
        spec: TaskSpec,
        retry_of: Option<Uuid>,
        parent: Option<&Task>,
        resume: Option<String>,
        options: SubmitOptions,
    ) -> Result<Task> {
        self.submit_with_workspace(spec, retry_of, parent, resume, options, None)
    }

    pub(super) fn submit_with_workspace(
        &self,
        spec: TaskSpec,
        retry_of: Option<Uuid>,
        parent: Option<&Task>,
        resume: Option<String>,
        options: SubmitOptions,
        workspace: Option<(String, Vec<String>)>,
    ) -> Result<Task> {
        let mut spec = spec;
        if let Some(target) = spec.review_of {
            self.bind_review(&mut spec, target, parent, options.terminal.as_ref())?;
        }
        let work_id = match (options.work_id, retry_of) {
            (Some(work), _) => Some(work),
            (None, Some(execution)) => self.work_for_execution(execution)?,
            (None, None) => None,
        };
        let work = if let Some(id) = work_id {
            if spec.repeat_daily || spec.after.is_some() {
                return Err(ManagerError::Invalid("execuções planejadas usam as dependências do item e não podem ser recorrentes".into()));
            }
            // Subtarefa: o projeto é o do item que o pai coordena (o pai pode estar numa worktree).
            let project = match parent {
                Some(parent) if !crate::assistant::is_conversation(parent) => self.work_coordinated(parent.id)?
                    .ok_or_else(|| ManagerError::Invalid("só a execução que coordena uma feature ou um épico delega itens planejados".into()))?
                    .project_id,
                _ => {
                    let cwd = expand_home(&spec.cwd);
                    let path = crate::paths::canonicalize(&cwd).map_err(anyhow::Error::from)?;
                    self.project_for(&path.to_string_lossy())?
                        .ok_or_else(|| ManagerError::Invalid("o item exige uma pasta de projeto cadastrada".into()))?.id
                }
            };
            let work = self.work_item(project, id)?;
            spec.criteria.clone_from(&work.fields.criteria);
            if spec.prompt.trim().is_empty() {
                spec.prompt = self.work_prompt(project, id, crate::work::PromptLang::default())?;
            }
            // A origem vem do vínculo do item. A subtarefa herda a do pai, mas a do próprio item vale mais.
            if spec.source.is_none() || parent.is_some() {
                let link = self.work_external(project, id).unwrap_or_else(|e| {
                    tracing::warn!(item = %id, "vínculo externo ilegível: {e}");
                    None
                });
                if let Some(link) = link {
                    spec.source = Some(crate::model::WorkItemRef {
                        provider: link.provider, id: link.item, title: work.fields.title.clone(), url: link.url,
                    });
                }
            }
            Some((project, work))
        } else { None };
        let mut spec = self.prepare_spec(spec, workspace, parent, options.settled)?;
        if let Some(dirs) = &options.shared_dirs {
            spec.shared_dirs.clone_from(dirs);
        }
        // A conversa do assistente roda com a autonomia do nível dela (ADR 0039), venha o que vier do cliente.
        if let Some(autonomy) = self.assistant_spec_autonomy(&options.meta, parent)? {
            spec.autonomy = autonomy;
        }
        // E a orquestração direta, com a do momento dela: planejando ou coordenando (ADR 0076).
        self.prepare_direct(&mut spec, &options, parent, work.is_some(), retry_of.is_some())?;
        self.check_gate(&spec, parent.map(|p| p.id), None)?;
        if let Some(id) = spec.review_with
            && !self.presets()?.iter().any(|p| p.id == id)
        {
            return Err(ManagerError::PresetNotFound(id));
        }
        if spec.criteria.len() > 20 {
            return Err(ManagerError::Invalid("no máximo 20 critérios de aceite".into()));
        }
        if spec.auto_retry > 3 {
            return Err(ManagerError::Invalid("no máximo 3 tentativas automáticas".into()));
        }
        if spec.repeat_daily && spec.start_at.is_none() {
            return Err(ManagerError::Invalid("repetir todo dia precisa de um horário".into()));
        }
        if let Some(at) = spec.start_at {
            let now = Utc::now();
            if at < now - chrono::Duration::minutes(1) || at > now + chrono::Duration::days(31) {
                return Err(ManagerError::Invalid("o horário precisa estar nos próximos 31 dias".into()));
            }
        }
        if let Some(dep) = spec.after {
            let before = self.get_task(dep)?;
            if matches!(before.status, TaskStatus::Failed | TaskStatus::Cancelled) {
                return Err(ManagerError::Invalid(
                    "a tarefa anterior não terminou com sucesso; escolha outra ou envie sem esperar".into(),
                ));
            }
        }
        let program = self.program_for(spec.agent)?;
        let mut turn = Turn::first(&spec);
        turn.resume = resume.clone();
        turn.fork = options.fork;
        // Sem dizer quem foi, a subtarefa e a tarefa de uma sessão do terminal são do agent que as delegou.
        let origin = options.origin
            .or(options.from_user.then_some(MessageOrigin::User))
            .or((parent.is_some() || options.terminal.is_some()).then_some(MessageOrigin::Agent));
        (turn.origin, turn.plugin) = (origin, options.plugin.clone());
        // Confere os anexos antes de criar a worktree; eles só mudam de pasta com a tarefa pronta.
        self.check_pending_attachments(&options.attachments)?;
        // Item que recusaria a execução não chega a ganhar worktree nem anexos.
        if let Some((project, work)) = &work {
            self.check_work_execution(*project, work.id, work.revision, retry_of)?;
        }

        let id = Uuid::new_v4();
        // Subtarefa e tarefa de terminal esperam na fila: a worktree nasce quando elas abrem (`open_subtask`).
        let gated = options.invoked || options.terminal.is_some();
        let mut included = None;
        let worktree = if spec.isolated && gated {
            git::check_worktree_from(Path::new(&spec.cwd), spec.base_branch.as_deref())?;
            None
        } else if spec.isolated {
            let wt;
            (wt, included) = self.create_worktree(id, &spec)?;
            if let Err(e) = self.carry_work(&options.carry, &wt) {
                // A worktree que não serviu não fica para trás.
                if let Err(err) = git::remove_worktree(&wt) {
                    tracing::warn!(worktree = %wt.path, "falha ao remover a worktree da tarefa recusada: {err:#}");
                }
                return Err(e);
            }
            Some(wt)
        } else {
            None
        };

        spec.panels = self.teaches_panels(parent.map(|p| p.id), &spec, &options.meta);

        // As etiquetas são do usuário e acompanham o reenvio; nas tarefas do usuário (não nas
        // subtarefas), as regras de etiqueta automática acrescentam as delas.
        let inherited = retry_of
            .and_then(|id| self.inner.store.get_task(id).ok().flatten())
            .map(|original| original.labels)
            .unwrap_or_default();
        let labels = if parent.is_none() { self.apply_label_rules(&spec, inherited) } else { inherited };
        let task = Task {
            origin_dir: self.origin_dir(&spec.cwd)?,
            id,
            spec,
            status: TaskStatus::Queued,
            created_at: Utc::now(),
            started_at: None,
            finished_at: None,
            exit_code: None,
            // A cópia ainda não tem id: com o da original, uma mensagem mandada antes de ela abrir cairia lá.
            session_id: resume.filter(|_| !options.fork),
            cost_usd: None,
            cost_estimated: false,
            api_equivalent_usd: None,
            model_used: None,
            effort_used: None,
            summary: None,
            retry_of,
            turns: 1,
            worktree,
            pull: None,
            parent_id: parent.map(|p| p.id),
            root_id: parent.map(Task::root),
            tokens: None,
            usage_by_model: Vec::new(),
            context: None,
            retry: None,
            meter: None,
            marks: Default::default(),
            agent_folder: None,
            limit_resume: None,
            suggestions: Vec::new(),
            wrap_up: None,
            interrupted: false,
            failure: None,
            asking: false,
            waiting: None,
            pinned: false,
            notes: String::new(),
            labels,
            meta: options.meta,
            client_ref: options.client_ref,
            title: None,
            queue: Vec::new(),
            questions: Vec::new(),
            panel_answers: Vec::new(),
            links: Vec::new(),
            closed_at: None,
            commented_at: None,
            dismissed_plan: None,
            // Gravada pelo começo do turno, abaixo.
            asked_by_user: false,
            origin,
            origin_plugin: options.plugin,
            terminal: options.terminal,
        };
        turn.attachments = self.claim_pending_attachments(id, &options.attachments)?;
        // O que tem hora marcada ou espera outra tarefa roda sem o usuário por perto.
        let deferred = task.spec.start_at.is_some() || task.spec.after.is_some() || task.spec.repeat_daily;
        let mut start = TurnStart {
            asked_by_user: options.from_user && parent.is_none() && !deferred,
            invoked_by: parent.map(|p| p.id).filter(|_| options.invoked),
            gated, included, fallback: retry_of.is_some() && options.work_id.is_some(), ..TurnStart::default()
        };
        if let Some((project, work)) = &work
            && let Err(e) = self.bind_work_execution(*project, work.id, work.revision, &task, &start)
        {
            // O item mudou entre a conferência e o vínculo: a worktree criada para a tarefa não fica órfã.
            if let Some(wt) = &task.worktree
                && let Err(err) = git::remove_worktree(wt)
            {
                tracing::warn!(task = %task.id, "falha ao remover a worktree da execução recusada: {err:#}");
            }
            return Err(e);
        }
        if work.is_some() {
            // Já gravada junto com a atribuição.
            start.invoked_by = None;
        }
        Ok(self.start(task, program, turn, 0, start)?)
    }

    pub(super) fn create_worktree(&self, id: Uuid, spec: &TaskSpec) -> Result<NewWorktree> {
        let short = &id.simple().to_string()[..8];
        let wt = git::create_worktree_from(
            Path::new(&spec.cwd), &self.inner.worktrees.join(format!("av-{short}")), short, spec.base_branch.as_deref(),
        )?;
        // A subpasta do projeto pode não ter nada rastreado e não existir na worktree.
        std::fs::create_dir_all(&wt.dir).map_err(anyhow::Error::from)?;
        let included = self.include_files(&wt);
        Ok((wt, included))
    }

    /// Vaga que a tarefa precisa esperar antes de rodar: só tarefas do usuário, com limite
    /// configurado. Subtarefas não entram na fila (quem as espera ocupa uma vaga).
    pub(super) fn slot_for(&self, task: &Task) -> Option<Arc<tokio::sync::Semaphore>> {
        let limit = self.limits().max_running?;
        if task.parent_id.is_some() {
            return None;
        }
        let key = self
            .project_for(&task.spec.cwd)
            .ok()
            .flatten()
            .map_or_else(|| task.spec.cwd.clone(), |p| p.path);
        let mut slots = self.inner.slots.lock().unwrap();
        Some(slots.entry(key).or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(limit))).clone())
    }
}

/// A worktree de uma tarefa, já com os arquivos do `.worktreeinclude`, e o aviso do que foi copiado.
pub(super) type NewWorktree = (crate::model::TaskWorktree, Option<String>);

/// `task` e tudo abaixo dela na árvore `tree` (já lida), de cima para baixo.
fn with_descendants(tree: &[Task], task: &Task) -> Vec<Task> {
    let mut out = super::delegation::descendants_in(tree, task.id);
    out.push(task.clone());
    out.reverse();
    out
}

/// Chave de `Inner.claims` para um `client_ref`: o mesmo texto cai sempre na mesma trava.
fn client_ref_key(client_ref: &str) -> Uuid {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    ("client_ref", client_ref).hash(&mut hasher);
    Uuid::from_u128(u128::from(hasher.finish()))
}

/// Número da tentativa automática que está para começar (1, 2 ou 3), a partir das tentativas restantes
/// de cada tarefa da cadeia de reenvios, começando pela que acabou de falhar. Cada reenvio automático
/// tem uma tentativa a menos que a tarefa de origem; um reenvio manual mantém o número e interrompe a
/// contagem, então a cadeia só conta os reenvios automáticos seguidos.
fn retry_attempt(chain: impl IntoIterator<Item = u8>) -> u64 {
    let mut chain = chain.into_iter();
    let Some(mut current) = chain.next() else { return 1 };
    let mut attempt = 1;
    for previous in chain.take(3) {
        if previous != current.saturating_add(1) {
            break;
        }
        attempt += 1;
        current = previous;
    }
    attempt
}

#[cfg(test)]
mod tests {
    use super::retry_attempt;

    #[test]
    fn tentativa_automatica_conta_os_reenvios_automaticos_da_cadeia() {
        // A original falhou: primeira tentativa, qualquer que seja o total pedido.
        assert_eq!(retry_attempt([1]), 1);
        assert_eq!(retry_attempt([3]), 1);
        // Com 3 tentativas: o primeiro reenvio (2 restantes) falhou, vem a segunda; depois a terceira.
        assert_eq!(retry_attempt([2, 3]), 2);
        assert_eq!(retry_attempt([1, 2, 3]), 3);
        // Reenvio manual no meio (mesmo número): só contam os automáticos depois dele.
        assert_eq!(retry_attempt([2, 3, 3]), 2);
        assert_eq!(retry_attempt([1, 1]), 1);
        // Cadeia vazia (não acontece, mas não pode quebrar).
        assert_eq!(retry_attempt([]), 1);
    }
}
