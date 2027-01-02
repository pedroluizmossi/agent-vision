//! As conferências de plugins no diff de uma tarefa (capacidade `review_checks`, [`crate::providers::review`]).
//!
//! O mesmo diff não é mandado de novo por [`TTL`]: a tela e o agent que revisa leem a mesma resposta. Fica só na memória, e uma
//! conferência que falhou não fica.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::projects::project_of;
use super::{Manager, Result, blocking_op};
use crate::git::TaskReview;
use crate::integrations::ProjectRef;
use crate::providers::review::{self, ReviewCheck};
use crate::providers::{Capability, ProviderInfo, detect};

const TTL: Duration = Duration::from_secs(10 * 60);

/// As respostas guardadas, pela tarefa: o resumo do diff e dos plugins, e quando. Trava folha.
#[derive(Default)]
pub(super) struct Kept(HashMap<Uuid, (u64, Instant, Vec<ReviewCheck>)>);

fn fingerprint(review: &TaskReview, providers: &[ProviderInfo]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for file in &review.files {
        (&file.path, &file.patch, file.additions, file.deletions).hash(&mut hasher);
    }
    review.omitted.hash(&mut hasher);
    providers.iter().for_each(|p| p.plugin.hash(&mut hasher));
    hasher.finish()
}

impl Manager {
    /// O que os plugins acham do diff da tarefa `id`. Vazio sem plugin que confira neste projeto. `refresh`: pergunta de novo.
    pub async fn review_checks(&self, id: Uuid, refresh: bool) -> Result<Vec<ReviewCheck>> {
        if self.inner.providers.with(Capability::ReviewChecks).is_empty() {
            return Ok(Vec::new());
        }
        let found = self.task_review(id).await?;
        self.review_checks_of(id, &found, refresh).await
    }

    /// [`Manager::review_checks`] de um diff já lido.
    pub(crate) async fn review_checks_of(&self, id: Uuid, found: &TaskReview, refresh: bool) -> Result<Vec<ReviewCheck>> {
        let wanted = self.inner.providers.with(Capability::ReviewChecks);
        if wanted.is_empty() || found.files.is_empty() {
            return Ok(Vec::new());
        }
        let manager = self.clone();
        let (project, remote, commit) = blocking_op(move || {
            let task = manager.get_task(id)?;
            let project = project_of(&manager.projects()?, task.origin()).cloned();
            let remote = project.as_ref().and_then(|p| detect(Path::new(&p.path)).ok().flatten());
            let commit = task.worktree.as_ref().and_then(|wt| crate::git::head_sha(Path::new(&wt.path)));
            Ok((project.map(ProjectRef::from), remote, commit))
        })
        .await?;
        let Some(project) = project else { return Ok(Vec::new()) };
        let serving: Vec<ProviderInfo> = wanted.into_iter().filter(|p| project.id.is_some_and(|id| self.inner.providers.serves(&p.id, id))).collect();
        let print = fingerprint(found, &serving);
        if !refresh
            && let Some((known, at, checks)) = self.inner.review_checks.lock().unwrap().0.get(&id)
            && *known == print
            && at.elapsed() < TTL
        {
            return Ok(checks.clone());
        }
        let mut checks = Vec::with_capacity(serving.len());
        for info in &serving {
            checks.push(review::check(&self.inner.providers, info, &project, remote.as_ref(), id, commit.as_deref(), found).await);
        }
        let mut kept = self.inner.review_checks.lock().unwrap();
        kept.0.retain(|_, (_, at, _)| at.elapsed() < TTL);
        if checks.iter().all(|c| c.error.is_none()) {
            kept.0.insert(id, (print, Instant::now(), checks.clone()));
        }
        Ok(checks)
    }
}
