//! Consulta e manutenção das tarefas gravadas: leitura, anotações, exclusão e esperas.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use chrono::Utc;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::git;
use crate::model::{BusMessage, ProjectScope, PruneReport, Task, TaskChanges, TaskEvent, TaskFilter, TaskStatus, WorkItemRef, WorktreeState};
use crate::store::StoreFilter;

use super::{Manager, ManagerError, Result};

/// `days` dias atrás; um número fora da faixa das datas (o `days` vem da API) vira a menor data, sem panic.
pub(super) fn days_ago(days: u32) -> chrono::DateTime<Utc> {
    Utc::now().checked_sub_signed(chrono::Duration::days(i64::from(days))).unwrap_or(chrono::DateTime::<Utc>::MIN_UTC)
}

impl Manager {
    /// Primeiro ID e número de candidatos entre as tarefas visíveis na lista padrão.
    pub fn task_prefix_matches(&self, prefix: &str) -> Result<(Option<Uuid>, i64)> {
        Ok(self.inner.store.task_prefix_matches(prefix)?)
    }

    /// Ativas, pendências e as últimas concluídas da visão geral.
    pub fn dashboard_tasks(&self) -> Result<Vec<crate::TaskSummary>> {
        Ok(self.inner.store.dashboard_tasks()?)
    }

    /// Mais recentes primeiro. `before` é o id da última tarefa da página anterior.
    pub fn list_tasks(&self, limit: usize, before: Option<Uuid>, filter: &TaskFilter) -> Result<Vec<Task>> {
        let filter = self.store_filter(filter)?;
        let cursor = before.map(|id| self.get_task(id)).transpose()?;
        Ok(self.inner.store.list_tasks(limit, cursor.as_ref(), &filter)?)
    }

    /// Como [`Manager::list_tasks`], só com as tarefas que têm todos estes pares em `meta`
    /// (chaves conferidas por [`crate::model::validate_meta_key`]; até [`crate::model::MAX_META_KEYS`] pares)
    /// e, com `client_ref`, só a tarefa enviada com ele.
    pub fn list_tasks_with_meta(
        &self,
        limit: usize,
        before: Option<Uuid>,
        filter: &TaskFilter,
        meta: &[(String, String)],
        client_ref: Option<&str>,
    ) -> Result<Vec<Task>> {
        if meta.len() > crate::model::MAX_META_KEYS {
            return Err(ManagerError::Invalid(format!(
                "no máximo {} pares de meta no filtro",
                crate::model::MAX_META_KEYS
            )));
        }
        for (key, value) in meta {
            crate::model::validate_meta_key(key).map_err(ManagerError::Invalid)?;
            crate::model::validate_meta_value(key, value).map_err(ManagerError::Invalid)?;
        }
        if let Some(client_ref) = client_ref {
            crate::model::valid_client_ref(client_ref).map_err(ManagerError::Invalid)?;
        }
        let mut filter = self.store_filter(filter)?;
        filter.meta = meta.to_vec();
        filter.client_ref = client_ref.map(str::to_owned);
        let cursor = before.map(|id| self.get_task(id)).transpose()?;
        Ok(self.inner.store.list_tasks(limit, cursor.as_ref(), &filter)?)
    }

    /// Os últimos `n` eventos da tarefa, para mostrar o que ela está fazendo agora.
    pub fn tail_events(&self, id: Uuid, n: usize) -> Result<Vec<TaskEvent>> {
        self.get_task(id)?;
        Ok(self.inner.store.tail_events(id, n)?)
    }

    /// Mesmo recorte de pastas das tarefas para fontes locais sem consulta SQL.
    pub fn scope_matcher(&self, scope: ProjectScope) -> Result<impl Fn(&str) -> bool + Send + use<>> {
        let filter = self.store_filter(&TaskFilter { project: Some(scope), ..Default::default() })?;
        Ok(move |dir: &str| {
            let below = |root: &String| crate::paths::is_within(dir, root);
            filter.within.as_ref().is_none_or(below)
                && !filter.exclude.iter().any(below)
                && filter.members.as_ref().is_none_or(|members| {
                    members.iter().any(|(root, nested)| below(root) && !nested.iter().any(below))
                })
        })
    }

    /// Traduz o projeto do filtro em pastas, do mesmo jeito que o app atribui uma tarefa
    /// ao projeto mais específico que contém o `cwd`.
    pub(super) fn store_filter(&self, filter: &TaskFilter) -> Result<StoreFilter> {
        let mut members = None;
        let (within, exclude) = match filter.project {
            None => (None, Vec::new()),
            Some(scope) => {
                let projects = self.projects()?;
                match scope {
                    ProjectScope::Workspace(_) | ProjectScope::Unassigned => {
                        let id = if let ProjectScope::Workspace(id) = scope { Some(id) } else { None };
                        let linked = self.inner.store.workspace_members(id)?;
                        let roots = projects.iter().filter(|p| linked.contains(&p.id) == id.is_some());
                        members = Some(roots.map(|root| {
                            let nested = projects.iter()
                                .filter(|child| child.id != root.id && crate::paths::is_within(&child.path, &root.path))
                                .map(|p| p.path.clone())
                                .collect();
                            (root.path.clone(), nested)
                        }).collect());
                        (None, Vec::new())
                    }
                    ProjectScope::Outside => (None, projects.into_iter().map(|p| p.path).collect()),
                    ProjectScope::Project(id) => {
                        let root = projects
                            .iter()
                            .find(|p| p.id == id)
                            .ok_or(ManagerError::ProjectNotFound(id))?
                            .path
                            .clone();
                        let nested = projects
                            .into_iter()
                            .map(|p| p.path)
                            .filter(|path| path != &root && crate::paths::is_within(path, &root))
                            .collect();
                        (Some(root), nested)
                    }
                }
            }
        };
        Ok(StoreFilter {
            within,
            members,
            exclude,
            agent: filter.agent,
            status: filter.status,
            text: filter.text.clone(),
            since: filter.since,
            label: filter
                .label
                .as_deref()
                .map(crate::model::normalize_label)
                .transpose()
                .map_err(ManagerError::Invalid)?
                .flatten(),
            chat: filter.chat,
            chat_kind: filter.chat_kind,
            roots: filter.roots,
            active: filter.active,
            source: filter
                .source
                .as_ref()
                .map(|s| {
                    let homes = match &s.home {
                        None => Vec::new(),
                        Some(url) => crate::providers::rules::item_home(&s.provider, url)
                            .ok_or_else(|| ManagerError::Invalid(format!("endereço que a fonte não reconhece: {url}")))?,
                    };
                    let (provider, ids) = (s.provider.as_str().to_owned(), s.ids.clone());
                    Ok::<_, ManagerError>(crate::store::StoreSource { provider, ids, homes, related: s.related })
                })
                .transpose()?,
            meta: Vec::new(),
            client_ref: None,
        })
    }

    /// Apaga uma tarefa parada, as subtarefas dela e todo o histórico.
    pub fn delete_task(&self, id: Uuid) -> Result<()> {
        self.delete_task_if(id, &|_| Ok(()))
    }

    /// [`Manager::delete_task`], se `allowed` deixar. Ele recebe se há uma worktree aberta, que sai com o trabalho que só existe nela: é
    /// perguntado pela árvore inteira antes de qualquer perda, e de novo em cada tarefa.
    pub(super) fn delete_task_if(&self, id: Uuid, allowed: &dyn Fn(bool) -> Result<()>) -> Result<()> {
        let task = self.get_task(id)?;
        let mut doomed = self.descendants(&task)?;
        doomed.push(task);
        allowed(doomed.iter().any(Task::has_open_worktree))?;
        {
            if let Some(busy) = doomed.iter().find(|t| !t.status.is_idle() || self.engaged(t.id)) {
                return Err(ManagerError::Busy(busy.id));
            }
            for task in &doomed {
                self.check_no_reviewer(task)?;
            }
        }
        let parent = doomed.last().and_then(|t| t.parent_id);
        let mut deleted = Vec::with_capacity(doomed.len());
        for task in doomed {
            // Uma entrega pode ter aberto um turno entre a conferência e aqui.
            let _claim = self.inner.claims.lock(task.id);
            if self.get_task(task.id).is_ok_and(|t| !t.status.is_idle()) || self.engaged(task.id) {
                return Err(ManagerError::Busy(task.id));
            }
            self.check_no_reviewer(&task)?;
            allowed(task.has_open_worktree())?;
            self.close_live(task.id, super::live::Close::Deleted);
            // O que não foi mesclado vai embora junto com a tarefa.
            if let Some(wt) = task.worktree.as_ref().filter(|w| w.state == WorktreeState::Active || w.cleanup_pending) {
                self.close_live_within(&wt.path);
                git::remove_worktree(wt)?;
            }
            if !self.inner.store.delete_task(task.id)? && task.id == id {
                return Err(ManagerError::NotFound(id));
            }
            self.drop_attachments(task.id);
            self.publish(BusMessage::TaskDeleted(task.id));
            deleted.push(task);
        }
        // Sem a trava das tarefas: o workflow pega a da execução, que vem antes.
        for task in &deleted {
            self.workflow_task_deleted(task);
        }
        if let Some(parent) = parent {
            self.deliver(parent);
        }
        Ok(())
    }

    /// Apagar leva a worktree junto: recusa enquanto um revisor de fora da árvore apagada (o pedido por `review`,
    /// irmão da revisada) está na fila ou rodando nela. O revisor que é subtarefa já barra o apagar por não estar
    /// parado.
    fn check_no_reviewer(&self, task: &Task) -> Result<()> {
        if !task.has_open_worktree() {
            return Ok(());
        }
        if self.inner.store.has_open_review_of(task.id)? {
            return Err(ManagerError::Invalid(
                "um revisor ainda roda na worktree desta tarefa; espere ele terminar ou cancele-o antes de apagar".into(),
            ));
        }
        // O passo de um workflow que trabalha nesta worktree, aberta por outro passo.
        self.check_no_step(task.id)
    }

    /// Apaga as tarefas do usuário encerradas há mais de `days` dias, com subtarefas, eventos e
    /// worktrees. Com `dry_run`, só conta.
    pub fn prune(&self, days: u32, include_review: bool, dry_run: bool) -> Result<PruneReport> {
        if days == 0 {
            return Err(ManagerError::Invalid("informe pelo menos 1 dia".into()));
        }
        let before = days_ago(days);
        let mut report = PruneReport { dry_run, ..PruneReport::default() };
        for task in self.inner.store.prune_candidates(before, include_review)? {
            let below = self.descendants(&task)?;
            // Uma subtarefa por revisar segura a árvore: apagar levaria o que ela ainda não mesclou.
            if !include_review && below.iter().any(|t| t.status == TaskStatus::Review) {
                continue;
            }
            if dry_run {
                report.tasks += 1;
                report.subtasks += below.len();
                continue;
            }
            match self.delete_task(task.id) {
                Ok(()) => {
                    report.tasks += 1;
                    report.subtasks += below.len();
                }
                // Uma que não sai (worktree com arquivo de outro dono, revisor aberto) não segura as outras.
                Err(e) => {
                    tracing::warn!(task = %task.id, "a limpeza pulou a tarefa: {e}");
                    report.skipped += 1;
                }
            }
        }
        if !dry_run && let Err(e) = self.trim_changes() {
            tracing::warn!("a limpeza não conseguiu podar o feed de mudanças: {e}");
        }
        // Sem isto o arquivo do banco nunca encolhe: o SQLite só reaproveita o espaço.
        if report.tasks > 0 {
            match self.inner.store.compact() {
                Ok(freed) => {
                    report.freed_bytes = freed;
                    tracing::info!("limpeza: o banco devolveu {freed} bytes ao disco");
                }
                Err(e) => tracing::warn!("a limpeza apagou as tarefas, mas não deu para compactar o banco: {e:#}"),
            }
        }
        Ok(report)
    }

    /// Último `seq` gravado de cada tarefa com `Runner` vivo, para um cliente que perdeu mensagens
    /// do barramento buscar só os eventos que faltam.
    pub fn active_seqs(&self) -> HashMap<Uuid, u64> {
        let ids: Vec<Uuid> = self.inner.running.lock().unwrap().keys().copied().collect();
        ids.into_iter()
            .filter_map(|id| Some((id, self.inner.store.last_seq(id).ok()?)))
            .collect()
    }

    /// Último `seq` gravado de cada uma destas tarefas (as que não existem ficam em 0).
    pub fn last_seqs(&self, ids: &[Uuid]) -> HashMap<Uuid, u64> {
        ids.iter().filter_map(|id| Some((*id, self.inner.store.last_seq(*id).ok()?))).collect()
    }

    /// Confere notas e etiquetas sem gravar: quem grava outra coisa junto (a rota que também renomeia) chama antes,
    /// para um pedido inválido não deixar metade gravada.
    pub fn check_annotation(notes: Option<&str>, labels: Option<&[String]>) -> Result<()> {
        if notes.is_some_and(|notes| notes.chars().count() > 20_000) {
            return Err(ManagerError::Invalid("as anotações passam de 20 000 caracteres".into()));
        }
        if let Some(labels) = labels {
            crate::model::normalize_labels(labels).map_err(ManagerError::Invalid)?;
        }
        Ok(())
    }

    /// Fixa/desafixa, anota e etiqueta a tarefa. Vale com ela rodando ou parada. `labels`
    /// substitui a lista inteira, normalizada por [`crate::model::normalize_labels`].
    pub fn annotate(
        &self,
        id: Uuid,
        pinned: Option<bool>,
        notes: Option<String>,
        labels: Option<Vec<String>>,
    ) -> Result<Task> {
        Self::check_annotation(notes.as_deref(), labels.as_deref())?;
        let labels = labels
            .map(|labels| crate::model::normalize_labels(&labels).map_err(ManagerError::Invalid))
            .transpose()?;
        // Lê e grava na mesma transação: o `Runner` pode estar gravando o andamento desta tarefa.
        let (task, _) = self
            .inner
            .store
            .update_task(id, |task| {
                if let Some(labels) = labels {
                    task.labels = labels;
                }
                if let Some(pinned) = pinned {
                    task.pinned = pinned;
                }
                if let Some(notes) = notes {
                    task.notes = notes.trim_end().to_owned();
                }
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    /// Dispensa um plano do agent na conversa, pelo id que o app dá a ele; vazio volta a mostrar. O agent não fica sabendo.
    pub fn dismiss_plan(&self, id: Uuid, plan: &str) -> Result<Task> {
        Self::check_dismissed_plan(plan)?;
        let plan = Some(plan.trim().to_owned()).filter(|plan| !plan.is_empty());
        let (task, changed) = self
            .inner
            .store
            .update_task(id, |task| {
                let changed = task.dismissed_plan != plan;
                task.dismissed_plan = plan;
                changed
            })?
            .ok_or(ManagerError::NotFound(id))?;
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        Ok(task)
    }

    /// Confere o id sem gravar, como [`Self::check_annotation`].
    pub fn check_dismissed_plan(plan: &str) -> Result<()> {
        if plan.chars().count() > 100 {
            return Err(ManagerError::Invalid("o id do plano passa de 100 caracteres".into()));
        }
        Ok(())
    }

    /// Vincula a tarefa a um item de origem, ou desvincula. Só muda a ligação: o texto do item não vai ao
    /// agent e as subtarefas existentes ficam como estão. Numa execução planejada, a origem é a do item.
    pub fn set_source(&self, id: Uuid, source: Option<WorkItemRef>) -> Result<Task> {
        if self.inner.store.read_work(|conn| crate::store::work::execution_item_id(conn, id))?.is_some() {
            return Err(ManagerError::Conflict("a origem desta execução vem do item de trabalho; mude o vínculo nele".into()));
        }
        let (task, changed) = self
            .inner
            .store
            .update_task(id, |task| {
                if task.spec.source == source {
                    return false;
                }
                let previous = std::mem::replace(&mut task.spec.source, source);
                if let Some(now) = &task.spec.source {
                    let before = task.spec.related.len();
                    task.spec.related.retain(|item| !item.same_item(now));
                    // A referência virou a origem: a origem anterior fica como referência.
                    if task.spec.related.len() < before {
                        task.spec.related.extend(previous.filter(|item| !item.same_item(now)));
                    }
                }
                task.commented_at = None;
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        Ok(task)
    }

    /// Acrescenta (`add`) ou tira um item de referência. O de origem nunca entra na lista.
    pub fn set_related(&self, id: Uuid, item: WorkItemRef, add: bool) -> Result<Task> {
        let mut invalid = None;
        let (task, changed) = self
            .inner
            .store
            .update_task(id, |task| {
                let mut items = task.spec.related.clone();
                items.retain(|other| !other.same_item(&item));
                if add {
                    items.push(item);
                }
                match crate::model::normalize_related(task.spec.source.as_ref(), items) {
                    Ok(items) if items != task.spec.related => task.spec.related = items,
                    Ok(_) => return false,
                    Err(e) => {
                        invalid = Some(e);
                        return false;
                    }
                }
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        if let Some(e) = invalid {
            return Err(ManagerError::Invalid(e));
        }
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        Ok(task)
    }

    /// Registra que o comentário saiu em `source`; se a origem mudou no meio, não vale para a nova.
    pub fn mark_commented(&self, id: Uuid, source: &WorkItemRef) -> Result<()> {
        let saved = self.inner.store.update_task(id, |task| {
            let same = task.spec.source.as_ref().is_some_and(|now| now.same_item(source));
            if same {
                task.commented_at = Some(Utc::now());
            }
            same
        })?;
        if let Some((task, true)) = saved {
            self.publish(BusMessage::TaskUpdated(task));
        }
        Ok(())
    }

    /// Dá o assunto por encerrado, ou reabre. Com o trabalho em andamento, fica pedido para o fim dele.
    /// Com a worktree aberta é preciso mesclar ou descartar antes.
    pub fn set_closed(&self, id: Uuid, closed: bool) -> Result<Task> {
        let mut in_review = false;
        let (task, changed) = self
            .inner
            .store
            .update_task(id, |task| {
                in_review = closed && task.status == TaskStatus::Review;
                if in_review || task.closed_at.is_some() == closed {
                    return false;
                }
                task.closed_at = closed.then(Utc::now);
                if closed {
                    task.limit_resume = None;
                }
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        if in_review {
            return Err(ManagerError::Conflict("mescle ou descarte a worktree antes de concluir".into()));
        }
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
            if closed {
                self.drop_watches(id);
            }
        }
        Ok(task)
    }

    /// Muda `meta` da tarefa: `Some(valor)` grava a chave, `None` apaga. Com `namespace`
    /// (`Some("workflow")`, um plugin ou cliente), só as chaves `workflow.*` podem mudar; `None` (o
    /// usuário) mexe em todas. Vale com a tarefa rodando: lê e grava na mesma transação, e o
    /// `Runner` mantém o que está gravado.
    pub fn set_meta(
        &self,
        id: Uuid,
        changes: BTreeMap<String, Option<String>>,
        namespace: Option<&str>,
    ) -> Result<Task> {
        for (key, value) in &changes {
            crate::model::validate_meta_key(key).map_err(ManagerError::Invalid)?;
            if let Some(namespace) = namespace
                && crate::model::meta_namespace(key) != namespace
            {
                return Err(ManagerError::Invalid(format!(
                    "a chave de meta \"{key}\" está fora do namespace {namespace}"
                )));
            }
            if let Some(value) = value {
                crate::model::validate_meta_value(key, value).map_err(ManagerError::Invalid)?;
            }
        }
        let mut invalid = None;
        let (task, changed) = self
            .inner
            .store
            .update_task(id, |task| {
                let mut meta = task.meta.clone();
                for (key, value) in changes {
                    match value {
                        Some(value) => meta.insert(key, value),
                        None => meta.remove(&key),
                    };
                }
                if meta == task.meta {
                    return false;
                }
                if let Err(e) = crate::model::validate_meta(&meta) {
                    invalid = Some(e);
                    return false;
                }
                task.meta = meta;
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        if let Some(e) = invalid {
            return Err(ManagerError::Invalid(e));
        }
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        Ok(task)
    }

    /// Mudanças das tarefas depois do cursor `after` (0: do começo do que está guardado), até
    /// `limit`. `reset` avisa que o cursor ficou para trás da retenção, ou não é deste banco: o
    /// cliente perdeu mudanças e precisa reler as listas, seguindo depois por `next`.
    pub fn changes(&self, after: u64, limit: usize) -> Result<TaskChanges> {
        self.changes_page(after, limit, false)
    }

    /// [`Self::changes`] com as linhas `waiting`: a tarefa passou a esperar o usuário. Elas têm o próprio `seq`, e quem segue o feed sem
    /// elas só vê o número pular.
    pub fn changes_with_waits(&self, after: u64, limit: usize) -> Result<TaskChanges> {
        self.changes_page(after, limit, true)
    }

    fn changes_page(&self, after: u64, limit: usize, waits: bool) -> Result<TaskChanges> {
        let limit = limit.clamp(1, 1000);
        let (mut changes, oldest, mut last) = self.inner.store.changes_page(after, limit, waits)?;
        let reset = after > last || (after > 0 && after + 1 < oldest);
        // Cursor de outro banco (maior que tudo que já foi gravado): recomeça do que existe.
        if after > last {
            (changes, _, last) = self.inner.store.changes_page(0, limit, waits)?;
        }
        // Página que não encheu chegou ao fim, também se as últimas linhas são esperas que não saíram.
        let next = changes.last().filter(|_| changes.len() == limit).map_or(last, |c| c.seq);
        Ok(TaskChanges { changes, next, reset })
    }

    /// O último `seq` do feed (0 sem nenhuma mudança): o cursor de quem só quer o que vier depois.
    pub fn last_change_seq(&self) -> Result<u64> {
        Ok(self.inner.store.last_change_seq()?)
    }

    /// Retenção do feed de mudanças: [`crate::store::CHANGES_KEEP_DAYS`] dias e no máximo
    /// [`crate::store::CHANGES_MAX_ROWS`] linhas. Roda junto do `prune` e pode ser chamada sozinha
    /// (não depende de `AV_PRUNE_DAYS`). Devolve quantas linhas apagou.
    pub fn trim_changes(&self) -> Result<usize> {
        let before = Utc::now() - chrono::Duration::days(crate::store::CHANGES_KEEP_DAYS);
        Ok(self.inner.store.trim_changes(before, crate::store::CHANGES_MAX_ROWS)?)
    }

    /// Tira a conversa do painel e a põe no quadro e nas listas como uma tarefa comum, com as subtarefas que ela
    /// delegou (que nasceram chat junto com ela).
    pub fn promote_chat(&self, id: Uuid) -> Result<Task> {
        let below = self.descendants(&self.get_task(id)?)?;
        let (task, changed) = self
            .inner
            .store
            .update_task(id, |task| std::mem::take(&mut task.spec.chat))?
            .ok_or(ManagerError::NotFound(id))?;
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        for child in below.into_iter().filter(|t| t.spec.chat) {
            if let Some((child, true)) = self.inner.store.update_task(child.id, |t| std::mem::take(&mut t.spec.chat))? {
                self.publish(BusMessage::TaskUpdated(child));
            }
        }
        Ok(task)
    }

    /// Espera o trabalho das tarefas acabar, até `timeout`. Devolve o estado delas no fim da espera.
    pub async fn wait_tasks(&self, ids: &[Uuid], timeout: Duration) -> Result<Vec<Task>> {
        // Assina antes de ler para não perder a mudança de status no intervalo.
        let mut bus = self.subscribe();
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let read = || ids.iter().map(|id| self.get_task(*id)).collect::<Result<Vec<_>>>();
            let tasks = read()?;
            if tasks.iter().all(|t| t.status.is_settled()) {
                return Ok(tasks);
            }
            loop {
                match tokio::time::timeout_at(deadline, bus.recv()).await {
                    // Relê: quem estava na fila pode ter começado durante a espera.
                    Err(_) | Ok(Err(broadcast::error::RecvError::Closed)) => return read(),
                    Ok(Ok(BusMessage::TaskUpdated(t))) if ids.contains(&t.id) && t.status.is_settled() => break,
                    Ok(Ok(BusMessage::TaskDeleted(id))) if ids.contains(&id) => break,
                    // Ficou para trás no barramento: relê tudo.
                    Ok(Err(broadcast::error::RecvError::Lagged(_))) => break,
                    Ok(Ok(_)) => {}
                }
            }
        }
    }

    pub fn get_task(&self, id: Uuid) -> Result<Task> {
        self.inner
            .store
            .get_task(id)?
            .ok_or(ManagerError::NotFound(id))
    }

    pub fn events(&self, id: Uuid, after: Option<u64>) -> Result<Vec<TaskEvent>> {
        let task = self.get_task(id)?;
        let mut events = self.inner.store.events(id, after)?;
        if task.spec.agent == crate::AgentKind::Codex
            && crate::sessions::has_codex_edits(&events)
            && let (Some(session), Some(homes)) = (task.session_id.as_deref(), self.homes())
        {
            let projects = self.projects()?.into_iter().map(|project| project.path).collect::<Vec<_>>();
            crate::sessions::annotate_codex_edits(&homes, session, &projects, &mut events);
        }
        Ok(events)
    }

    /// Os textos das respostas do agent que citam um endereço `https`.
    pub fn replies_with_urls(&self, id: Uuid) -> Result<Vec<String>> {
        self.get_task(id)?;
        Ok(self.inner.store.replies_with_urls(id)?)
    }

    /// Hora do último evento de cada tarefa com a CLI aberta agora.
    pub fn activity(&self) -> Vec<crate::model::TaskActivity> {
        let mut list: Vec<_> = self
            .inner
            .activity
            .lock()
            .unwrap()
            .iter()
            .map(|(id, at)| crate::model::TaskActivity { id: *id, last_event_at: *at })
            .collect();
        list.sort_by_key(|a| a.last_event_at);
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{TaskChangeKind, TaskStatus};
    use crate::store::Store;

    fn task() -> Task {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": "/p", "status": "queued",
            "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": null, "cost_usd": null, "summary": null, "retry_of": null,
        }))
        .unwrap()
    }

    #[test]
    fn o_cursor_passa_pelas_esperas_que_nao_saem() {
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let task = task();
        mgr.inner.store.save_task(&task).unwrap();
        for n in 1..=3 {
            mgr.create_question(task.id, crate::questions::QuestionInput { text: format!("Pergunta {n}?"), ..Default::default() }).unwrap();
        }
        let plain = mgr.changes(0, 10).unwrap();
        assert_eq!((plain.changes.len(), plain.next), (1, 4));
        assert_eq!(mgr.changes(1, 10).unwrap(), crate::model::TaskChanges { changes: vec![], next: 4, reset: false });
        // A página cheia segue de onde parou.
        let first = mgr.changes_with_waits(0, 2).unwrap();
        assert_eq!((first.changes.len(), first.next), (2, 2));
        assert_eq!(mgr.changes_with_waits(first.next, 10).unwrap().changes.len(), 2);
        // Com as esperas de fora podadas, quem parou antes delas não perdeu nada que visse, e o cursor já as passou.
        mgr.inner.store.trim_changes(Utc::now() + chrono::Duration::minutes(1), 100).unwrap();
        assert!(!mgr.changes(plain.next, 10).unwrap().reset);
    }

    #[test]
    fn feed_pagina_pelo_cursor_e_avisa_quando_o_cursor_ficou_para_tras() {
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let store = &mgr.inner.store;
        for _ in 0..6 {
            store.save_task(&task()).unwrap();
        }
        // Do começo, em páginas: sem reset, `next` é o último `seq` devolvido.
        let first = mgr.changes(0, 4).unwrap();
        assert_eq!((first.changes.len(), first.next, first.reset), (4, 4, false));
        let rest = mgr.changes(first.next, 4).unwrap();
        assert_eq!((rest.changes.len(), rest.next, rest.reset), (2, 6, false));
        assert!(rest.changes.iter().all(|c| c.kind == TaskChangeKind::Created));
        // Nada novo: o mesmo cursor volta.
        let idle = mgr.changes(6, 4).unwrap();
        assert_eq!((idle.changes.len(), idle.next, idle.reset), (0, 6, false));

        // A retenção levou 1..=4: quem parou no 2 perdeu o 3 e o 4.
        store.trim_changes(Utc::now() - chrono::Duration::days(1), 2).unwrap();
        let behind = mgr.changes(2, 10).unwrap();
        assert!(behind.reset);
        assert_eq!(behind.changes.iter().map(|c| c.seq).collect::<Vec<_>>(), vec![5, 6]);
        assert_eq!(behind.next, 6);
        // Quem parou no 4 não perdeu nada; cursor 0 é "do começo do que existe".
        assert!(!mgr.changes(4, 10).unwrap().reset);
        assert!(!mgr.changes(0, 10).unwrap().reset);

        // Feed todo podado: quem estava atrás recebe reset e o cursor do fim.
        store.trim_changes(Utc::now() + chrono::Duration::minutes(1), 100).unwrap();
        let empty = mgr.changes(3, 10).unwrap();
        assert_eq!((empty.changes.len(), empty.next, empty.reset), (0, 6, true));
        assert!(!mgr.changes(6, 10).unwrap().reset);

        // Cursor maior que tudo já gravado (outro banco): reset, recomeçando do que existe.
        let mut t = task();
        store.save_task(&t).unwrap();
        t.status = TaskStatus::Running;
        store.save_task_state(&mut t).unwrap();
        let foreign = mgr.changes(500, 10).unwrap();
        assert!(foreign.reset);
        assert_eq!(foreign.changes.iter().map(|c| c.seq).collect::<Vec<_>>(), vec![7, 8]);
        assert_eq!(foreign.next, 8);
    }

    #[tokio::test]
    async fn a_espera_devolve_o_estado_do_fim_dela() {
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let mut t = task();
        mgr.inner.store.save_task(&t).unwrap();
        let start = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            t.status = TaskStatus::Running;
            mgr.inner.store.save_task_state(&mut t).unwrap();
        };
        let ids = [mgr.changes(0, 1).unwrap().changes[0].task_id];
        let (waited, ()) = tokio::join!(mgr.wait_tasks(&ids, Duration::from_millis(200)), start);
        assert_eq!(waited.unwrap()[0].status, TaskStatus::Running);
    }

    #[test]
    fn a_limpeza_diz_quanto_o_banco_encolheu() {
        let dir = tempfile::tempdir().unwrap();
        let mgr = Manager::with_limits(Store::open(&dir.path().join("av.db")).unwrap(), Default::default(), Default::default()).unwrap();
        let mut old = task();
        old.status = TaskStatus::Completed;
        old.finished_at = Some(Utc::now() - chrono::Duration::days(60));
        old.spec.prompt = "palavra ".repeat(100_000);
        mgr.inner.store.save_task(&old).unwrap();
        assert_eq!(mgr.prune(30, false, true).unwrap().freed_bytes, 0, "contar não apaga");
        let report = mgr.prune(30, false, false).unwrap();
        assert!(report.tasks == 1 && report.freed_bytes > 500_000, "{report:?}");
    }

    #[test]
    fn so_as_respostas_com_endereco_sao_lidas() {
        use crate::model::EventKind;
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let t = task();
        mgr.inner.store.save_task(&t).unwrap();
        let text = |s: &str| s.to_owned();
        let kinds = [
            EventKind::UserMessage { text: text("https://x/pedido.png"), attachments: Vec::new(), message_id: None, from: None, author: None, by_tool: false },
            EventKind::Message { text: text("sem endereço") },
            EventKind::Message { text: text("![a](https://x/a.png)\n\"fim\"") },
        ];
        for (seq, kind) in kinds.into_iter().enumerate() {
            mgr.inner.store.append_event(&TaskEvent { task_id: t.id, seq: seq as u64, ts: Utc::now(), kind }).unwrap();
        }
        let result = serde_json::json!({ "task_id": t.id, "seq": 3, "ts": Utc::now(), "type": "result", "text": "veja https://x/b.png", "is_error": false });
        mgr.inner.store.append_event(&serde_json::from_value(result).unwrap()).unwrap();
        assert_eq!(mgr.replies_with_urls(t.id).unwrap(), ["![a](https://x/a.png)\n\"fim\"", "veja https://x/b.png"]);
        assert!(matches!(mgr.replies_with_urls(Uuid::new_v4()), Err(ManagerError::NotFound(_))));
    }

    #[test]
    fn podar_o_feed_nao_depende_da_limpeza_de_tarefas() {
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        assert_eq!(mgr.limits().prune_days, None);
        mgr.inner.store.save_task(&task()).unwrap();
        // Tudo é de agora: dentro dos 7 dias e bem abaixo do teto de linhas.
        assert_eq!(mgr.trim_changes().unwrap(), 0);
        assert_eq!(mgr.changes(0, 10).unwrap().changes.len(), 1);
    }
}
