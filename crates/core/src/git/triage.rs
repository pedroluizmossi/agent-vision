//! O que o git diz do trabalho de uma worktree parada, para a triagem do Coveiro (`manager/triage.rs`), e a cópia dele em patch.
//!
//! # Regras
//!
//! - **Nada é gravado no repositório**: os objetos da simulação ficam na memória (`mempack`), e o índice e as branches não mudam.
//! - **O que não dá para ler é erro**, e quem chama o mostra como duvidoso. Nunca vira "sem mudanças" nem "já entrou".
//! - "Já entrou" é prova do git: mesclar agora não mudaria a branch de destino, ou ela tem um commit com o mesmo patch. A semelhança
//!   das linhas é só um indício, e nunca passa de "provavelmente".
//! - O que a branch de destino é: a que recebe o merge e a principal do projeto, daqui e do remoto **como estão aqui**. Não há rede.
//! - **O patch só vale depois de conferido**: aplicado na base, em memória, precisa dar a mesma árvore. Ele não leva os arquivos que o git
//!   ignora, e a triagem diz os nomes deles.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::Path;

use git2::{BranchType, Delta, Diff, DiffFormat, DiffOptions, DiffPatchidOptions, Oid, Patch, Repository, Status, Tree};

use super::delivered::{self, Local};
use super::{GitError, Sparse, branch_name, conflict_paths, include, receiver, status_options, write_commit};
use crate::model::{TaskWorktree, TriageFacts, TriageReason, WorktreeFate};

/// Arquivos fora de commit que a triagem lê, e a soma dos tamanhos deles: vão para a memória.
const MAX_LOOSE: usize = 5_000;
const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// Commits da branch de destino em que um patch igual é procurado.
const MAX_HISTORY: usize = 1_500;
/// Commits da worktree comparados um a um.
const MAX_OWN: usize = 50;
/// Um arquivo maior que isto e, no total, mais linhas que isto não são comparados.
const MAX_FILE: usize = 1024 * 1024;
const MAX_LINES: usize = 200_000;
/// Linhas até este tamanho (`}`, `else {`) existem em qualquer arquivo e não dizem nada.
const SHORT_LINE: usize = 12;
/// A partir de quantos por cento das linhas a tarefa "provavelmente entrou".
const LIKELY: u8 = 95;
/// Nomes de arquivos ignorados que a tela mostra.
const MAX_IGNORED: usize = 20;

/// O que a triagem achou numa worktree.
#[derive(Debug, Clone)]
pub(crate) struct Found {
    pub fate: WorktreeFate,
    pub reason: TriageReason,
    pub facts: TriageFacts,
    /// O último commit do trabalho.
    pub head: Option<Oid>,
    /// Muda com qualquer mudança no trabalho: quem confirma um descarte confirma este conteúdo.
    pub stamp: String,
}

/// Os commits recentes das branches de destino, pelos caminhos que cada um mudou. Vale para uma triagem inteira.
#[derive(Default)]
pub(crate) struct History(HashMap<(String, Oid), HashMap<u64, Vec<Oid>>>);

/// O trabalho de uma worktree, com tudo o que se grava por `repo` na memória.
struct Work {
    repo: Repository,
    local: Local,
    /// O commit com tudo o que está na pasta. Sem nada solto, o HEAD.
    all: Oid,
    hidden: Vec<String>,
    uncommitted: usize,
    folder: bool,
    /// A branch da tarefa ainda existe.
    branch: bool,
    /// A branch aberta na worktree.
    current: Option<String>,
}

impl Work {
    fn trees(&self) -> Result<(Tree<'_>, Tree<'_>), GitError> {
        Ok((self.repo.find_commit(self.local.start)?.tree()?, self.repo.find_commit(self.all)?.tree()?))
    }

    fn stamp(&self) -> Result<String, GitError> {
        let mut names = std::hash::DefaultHasher::new();
        self.hidden.hash(&mut names);
        let tip = self.local.tip.map(|tip| tip.to_string()).unwrap_or_default();
        Ok(format!("{}:{tip}:{}:{:x}", self.local.head, self.trees()?.1.id(), names.finish()))
    }
}

/// `None`: a pasta e a branch já saíram.
fn open(wt: &TaskWorktree) -> Result<Option<Work>, GitError> {
    let Some(mut local) = delivered::read(wt)? else { return Ok(None) };
    let branch = local.tip.is_some();
    let folder = Path::new(&wt.path).is_dir();
    let repo = if folder { include::open_from(&wt.path, local.start)? } else { Repository::open(&wt.repo)? };
    repo.odb()?.add_new_mempack_backend(1000)?;
    if !folder {
        let all = local.head;
        return Ok(Some(Work { repo, local, all, hidden: Vec::new(), uncommitted: 0, folder, branch, current: None }));
    }
    // A branch da tarefa sai com a worktree: o que só ela tem ficaria fora da cópia. A que nunca saiu de onde nasceu não tem nada.
    if let Some(tip) = local.tip.filter(|tip| *tip != local.head)
        && !repo.graph_descendant_of(local.head, tip)?
    {
        let entered = |into: &Target| into.main && (into.tip == tip || repo.graph_descendant_of(into.tip, tip).unwrap_or(false));
        if tip != Oid::from_str(&wt.base)? && !targets(&repo, wt, branch_name(&repo).as_deref()).iter().any(entered) {
            return Err(GitError::Invalid(format!("a branch {} tem commits que a pasta da worktree não tem", wt.branch)));
        }
        // O que está nela não é trabalho da tarefa, ou já entrou: não conta nem vai para a cópia.
        local.tip = None;
    }
    check_size(&repo)?;
    let (uncommitted, hidden) = delivered::loose_files(&repo, wt)?;
    let all = write_commit(&repo, "", None, None)?;
    let current = branch_name(&repo);
    Ok(Some(Work { repo, local, all, hidden, uncommitted, folder, branch, current }))
}

fn check_size(repo: &Repository) -> Result<(), GitError> {
    let mut options = status_options();
    options.include_untracked(true).recurse_untracked_dirs(true).include_ignored(false).no_refresh(true);
    let (sparse, root) = (Sparse::new(repo), repo.workdir().unwrap_or(Path::new("")));
    let (mut files, mut bytes) = (0, 0);
    for entry in repo.statuses(Some(&mut options))?.iter() {
        let status = sparse.status(&entry);
        if status.is_empty() || status.contains(Status::WT_DELETED) {
            continue;
        }
        files += 1;
        bytes += root.join(&*String::from_utf8_lossy(entry.path_bytes())).symlink_metadata().map_or(0, |meta| meta.len());
    }
    if files > MAX_LOOSE || bytes > MAX_BYTES {
        return Err(GitError::Invalid(format!(
            "há {files} arquivos fora de commit na worktree, com {} MB: é demais para conferir aqui", bytes / (1024 * 1024)
        )));
    }
    Ok(())
}

/// O selo do trabalho agora ([`Found::stamp`]).
pub(crate) fn stamp(wt: &TaskWorktree) -> Result<String, GitError> {
    open(wt)?.map_or_else(|| Ok(GONE.into()), |work| work.stamp())
}

const GONE: &str = "gone";

/// Se a worktree não tem nenhum trabalho: a pasta existe, sem commit próprio e sem nenhum arquivo solto, nem ignorado.
pub(crate) fn is_empty(wt: &TaskWorktree) -> Result<bool, GitError> {
    if !Path::new(&wt.path).is_dir() {
        return Err(GitError::Invalid("a pasta da worktree não existe".into()));
    }
    Ok(delivered::read(wt)?.is_some_and(|local| {
        local.files == 0 && local.head == local.start && local.tip.is_none_or(|tip| tip == local.head)
    }))
}

pub(crate) fn examine(wt: &TaskWorktree, history: &mut History) -> Result<Found, GitError> {
    let Some(work) = open(wt)? else {
        let facts = TriageFacts::default();
        return Ok(Found { fate: WorktreeFate::Gone, reason: TriageReason::NothingLeft, facts, head: None, stamp: GONE.into() });
    };
    let (start, all) = work.trees()?;
    let diff = work.repo.diff_tree_to_tree(Some(&start), Some(&all), None)?;
    let stats = diff.stats()?;
    let count = |status| diff.deltas().filter(|delta| delta.status() == status).count();
    let mut facts = TriageFacts {
        folder: work.folder,
        branch: work.branch,
        commits: delivered::outside(wt, &work.local, &[])?,
        uncommitted: work.uncommitted,
        files: diff.deltas().len(),
        new_files: count(Delta::Added),
        removed_files: count(Delta::Deleted),
        additions: stats.insertions(),
        deletions: stats.deletions(),
        ignored: work.hidden.iter().take(MAX_IGNORED).cloned().collect(),
        ignored_more: work.hidden.len().saturating_sub(MAX_IGNORED),
        ..TriageFacts::default()
    };
    let done = |fate, reason, facts| Ok(Found { fate, reason, facts, head: Some(work.local.head), stamp: work.stamp()? });
    let same = start.id() == all.id();
    if work.folder && same && facts.commits == 0 {
        return done(WorktreeFate::Unchanged, TriageReason::NoChanges, facts);
    }

    let project = Repository::open(&wt.repo)?;
    let targets = targets(&project, wt, work.current.as_deref());
    let mut entered = None;
    if !same {
        for into in &targets {
            if adds_nothing(&work, into.tip)? {
                entered = Some((into, TriageReason::MergeChangesNothing, None));
            } else if let Some(commit) = same_patch(&work, wt, &diff, into.tip, history)? {
                entered = Some((into, TriageReason::SamePatch, Some(commit)));
            }
            if entered.is_some() {
                break;
            }
        }
    }
    if let Some((into, _, commit)) = &entered {
        facts.into = Some(into.name.clone());
        facts.in_main = into.main;
        facts.proof = commit.map(|commit: Oid| commit.to_string());
    }
    if !work.folder {
        return done(WorktreeFate::Lost, TriageReason::FolderMissing, facts);
    }
    if let Some((_, reason, _)) = entered {
        return done(WorktreeFate::Merged, reason, facts);
    }
    if same {
        // Os commits se anulam, e o diff não mostra o que houve neles.
        return done(WorktreeFate::Doubtful, TriageReason::NetsToNothing, facts);
    }

    let mut best: Option<(Likeness, &String)> = None;
    for Target { name, tip, .. } in &targets {
        let Some(found) = likeness(&work, &diff, &work.repo.find_commit(*tip)?.tree()?)? else { continue };
        if best.as_ref().is_none_or(|(known, _)| (found.complete, found.percent) > (known.complete, known.percent)) {
            best = Some((found, name));
        }
    }
    let Some((found, name)) = best else { return done(WorktreeFate::Doubtful, TriageReason::NothingToCompare, facts) };
    facts.similarity = Some(found.percent);
    facts.into = Some(name.clone());
    if found.percent < LIKELY {
        done(WorktreeFate::Doubtful, TriageReason::DifferentLines, facts)
    } else if found.complete {
        done(WorktreeFate::Likely, TriageReason::SimilarLines, facts)
    } else {
        done(WorktreeFate::Doubtful, TriageReason::PartlyCompared, facts)
    }
}

/// Uma branch em que o trabalho pode ter entrado.
struct Target {
    name: String,
    tip: Oid,
    /// É a principal do projeto ou a escolhida no envio. Senão, só a que a pasta do projeto tem aberta agora.
    main: bool,
}

/// As branches em que o trabalho pode ter entrado, sem repetir o commit: a escolhida no envio, a principal daqui, a do remoto e a aberta
/// no projeto. A da própria tarefa nunca conta.
fn targets(project: &Repository, wt: &TaskWorktree, current: Option<&str>) -> Vec<Target> {
    let mut found: Vec<Target> = Vec::new();
    let mut add = |name: &str, tip: Option<Oid>, main: bool| {
        if let Some(tip) = tip.filter(|tip| name != wt.branch && Some(name) != current && found.iter().all(|known| known.tip != *tip)) {
            found.push(Target { name: name.to_owned(), tip, main });
        }
    };
    let into = receiver(project, wt).ok().filter(|into| into.head.is_branch())
        .map(|into| (into.name(), into.head.peel_to_commit().ok().map(|commit| commit.id())));
    if let Some((name, tip)) = into.as_ref().filter(|_| wt.target.is_some()) {
        add(name, *tip, true);
    }
    let main = project.find_reference("refs/remotes/origin/HEAD").ok()
        .and_then(|head| head.symbolic_target().ok().flatten().and_then(|full| full.strip_prefix("refs/remotes/origin/")).map(str::to_owned));
    let names: Vec<String> = main.map_or_else(|| vec!["main".into(), "master".into()], |name| vec![name]);
    for name in &names {
        for (full, kind) in [(name.clone(), BranchType::Local), (format!("origin/{name}"), BranchType::Remote)] {
            let tip = project.find_branch(&full, kind).ok().and_then(|branch| branch.get().peel_to_commit().ok()).map(|commit| commit.id());
            add(&full, tip, true);
        }
    }
    if let Some((name, tip)) = &into {
        add(name, *tip, false);
    }
    found
}

/// Mesclar o trabalho em `tip` daria a mesma árvore que já está lá.
fn adds_nothing(work: &Work, tip: Oid) -> Result<bool, GitError> {
    let (ours, theirs) = (work.repo.find_commit(tip)?, work.repo.find_commit(work.all)?);
    if work.repo.merge_base(tip, work.all).is_err() {
        return Ok(false);
    }
    let mut merged = work.repo.merge_commits(&ours, &theirs, None)?;
    Ok(conflict_paths(&merged)?.is_empty() && merged.write_tree_to(&work.repo)? == ours.tree_id())
}

/// O conjunto dos caminhos de `diff`, para só comparar o conteúdo de quem mexeu nos mesmos arquivos.
fn paths_of(diff: &Diff<'_>) -> u64 {
    let paths: BTreeSet<Vec<u8>> = diff.deltas()
        .flat_map(|delta| [delta.old_file().path_bytes().map(<[u8]>::to_vec), delta.new_file().path_bytes().map(<[u8]>::to_vec)])
        .flatten().collect();
    let mut hash = std::hash::DefaultHasher::new();
    paths.hash(&mut hash);
    hash.finish()
}

/// O que `commit` mudou diante do pai. `None` num merge.
fn diff_of(repo: &Repository, commit: Oid) -> Result<Option<Diff<'_>>, GitError> {
    let commit = repo.find_commit(commit)?;
    if commit.parent_count() > 1 {
        return Ok(None);
    }
    let before = commit.parents().next().map(|parent| parent.tree()).transpose()?;
    Ok(Some(repo.diff_tree_to_tree(before.as_ref(), Some(&commit.tree()?), None)?))
}

/// O `git patch-id` de `diff`. `None` com um binário, que ele não distingue.
fn patch_id(diff: &Diff<'_>) -> Result<Option<Oid>, GitError> {
    for index in 0..diff.deltas().len() {
        if Patch::from_diff(diff, index)?.is_none_or(|patch| patch.delta().flags().is_binary()) {
            return Ok(None);
        }
    }
    Ok(Some(diff.patchid(Some(&mut DiffPatchidOptions::new()))?))
}

/// O commit de `tip` com o mesmo patch do trabalho: o todo num só (squash), ou cada commit da tarefa no seu.
fn same_patch(work: &Work, wt: &TaskWorktree, whole: &Diff<'_>, tip: Oid, history: &mut History) -> Result<Option<Oid>, GitError> {
    let repo = &work.repo;
    let recent = match history.0.entry((wt.repo.clone(), tip)) {
        std::collections::hash_map::Entry::Occupied(known) => known.into_mut(),
        std::collections::hash_map::Entry::Vacant(new) => new.insert(recent(repo, tip)?),
    };
    let find = |diff: &Diff<'_>| -> Result<Option<Oid>, GitError> {
        let Some(same_files) = recent.get(&paths_of(diff)) else { return Ok(None) };
        let Some(id) = patch_id(diff)? else { return Ok(None) };
        for commit in same_files {
            // O de antes de a tarefa partir não é o trabalho dela.
            if *commit == work.local.start || repo.graph_descendant_of(work.local.start, *commit)? {
                continue;
            }
            if let Some(theirs) = diff_of(repo, *commit)? && patch_id(&theirs)? == Some(id) {
                return Ok(Some(*commit));
            }
        }
        Ok(None)
    };
    if let Some(commit) = find(whole)? {
        return Ok(Some(commit));
    }
    if work.all != work.local.head {
        return Ok(None);
    }
    let mut walk = repo.revwalk()?;
    walk.push(work.local.head)?;
    walk.hide(work.local.start)?;
    let own = walk.take(MAX_OWN + 1).collect::<Result<Vec<_>, _>>()?;
    if own.is_empty() || own.len() > MAX_OWN {
        return Ok(None);
    }
    let mut last = None;
    for commit in own {
        let Some(diff) = diff_of(repo, commit)? else { return Ok(None) };
        let Some(found) = find(&diff)? else { return Ok(None) };
        last = last.or(Some(found));
    }
    Ok(last)
}

fn recent(repo: &Repository, tip: Oid) -> Result<HashMap<u64, Vec<Oid>>, GitError> {
    let mut walk = repo.revwalk()?;
    walk.push(tip)?;
    let mut found: HashMap<u64, Vec<Oid>> = HashMap::new();
    for commit in walk.take(MAX_HISTORY) {
        let commit = commit?;
        if let Some(diff) = diff_of(repo, commit)? {
            found.entry(paths_of(&diff)).or_default().push(commit);
        }
    }
    Ok(found)
}

struct Likeness {
    percent: u8,
    /// Tudo o que mudou pôde ser comparado, e nada do que não é linha discorda.
    complete: bool,
}

/// Quantas das linhas que o trabalho acrescentou estão no mesmo arquivo de `target`. Não olha as linhas removidas. `None`: nenhuma
/// linha serve de comparação.
fn likeness(work: &Work, diff: &Diff<'_>, target: &Tree<'_>) -> Result<Option<Likeness>, GitError> {
    let (mut total, mut present, mut complete) = (0usize, 0usize, true);
    for (index, delta) in diff.deltas().enumerate() {
        let (old, new) = (delta.old_file(), delta.new_file());
        if delta.status() == Delta::Deleted {
            complete &= old.path().is_none_or(|path| target.get_path(path).is_err());
            continue;
        }
        let theirs = new.path().and_then(|path| target.get_path(path).ok());
        if theirs.as_ref().is_some_and(|entry| entry.id() == new.id()) && new.size() > MAX_FILE as u64 {
            continue;
        }
        let blob = |id| work.repo.find_blob(id).ok().filter(|blob| blob.size() <= MAX_FILE && !blob.is_binary());
        let patch = Patch::from_diff(diff, index)?.filter(|patch| !patch.delta().flags().is_binary());
        let (Some(patch), Some(ours)) = (patch, blob(new.id())) else {
            complete &= theirs.is_some_and(|entry| entry.id() == new.id());
            continue;
        };
        let mut added: HashMap<Vec<u8>, usize> = HashMap::new();
        for hunk in 0..patch.num_hunks() {
            for line in 0..patch.num_lines_in_hunk(hunk)? {
                let line = patch.line_in_hunk(hunk, line)?;
                if line.origin() == '+' && let Some(text) = telling(line.content()) {
                    *added.entry(text.to_vec()).or_default() += 1;
                }
            }
        }
        if total > MAX_LINES {
            return Ok(Some(Likeness { percent: percent(present, total), complete: false }));
        }
        let theirs = theirs.and_then(|entry| blob(entry.id()));
        let count = |text: &[u8]| {
            let mut counts: HashMap<Vec<u8>, usize> = HashMap::new();
            for line in text.split(|byte| *byte == b'\n').filter_map(telling).filter(|line| added.contains_key(*line)) {
                *counts.entry(line.to_vec()).or_default() += 1;
            }
            counts
        };
        let (mine, other) = (count(ours.content()), theirs.map(|blob| count(blob.content())).unwrap_or_default());
        for (line, times) in &added {
            // A linha que já existia antes não prova nada: lá precisa haver tantas quantas há aqui.
            let missing = mine.get(line).copied().unwrap_or(*times).saturating_sub(other.get(line).copied().unwrap_or(0)).min(*times);
            total += times;
            present += times - missing;
        }
    }
    Ok((total > 0).then(|| Likeness { percent: percent(present, total), complete }))
}

fn percent(present: usize, total: usize) -> u8 {
    u8::try_from(present * 100 / total.max(1)).unwrap_or(100)
}

fn telling(line: &[u8]) -> Option<&[u8]> {
    let line = line.trim_ascii();
    (line.len() > SHORT_LINE).then_some(line)
}

/// A cópia do trabalho: um texto que diz de onde ele saiu e o patch inteiro, com os commits, o que não foi commitado, os arquivos novos
/// e os binários. Devolve também o selo do que foi copiado.
pub(crate) fn backup(wt: &TaskWorktree, title: &str) -> Result<(Vec<u8>, String), GitError> {
    let work = open(wt)?.ok_or_else(|| GitError::Invalid("a pasta e a branch já saíram: não há o que copiar".into()))?;
    let (start, all) = work.trees()?;
    let mut head = vec![
        title.to_owned(),
        format!("Branch {}, a partir do commit {}", wt.branch, work.local.start),
        format!("Repositório {}", wt.repo),
        "Para trazer de volta, num checkout desse commit: git apply --binary <este arquivo>".into(),
    ];
    let commits = commits(&work, usize::MAX)?;
    if !commits.is_empty() {
        head.push("Commits que este patch junta, do mais novo ao mais antigo:".into());
        head.extend(commits.into_iter().map(|line| format!("  {line}")));
    }
    // `git apply` pula o que vem antes do primeiro "diff --git".
    let mut out: Vec<u8> = head.iter().flat_map(|line| line.lines()).flat_map(|line| format!("# {line}\n").into_bytes()).collect();
    out.push(b'\n');
    if start.id() != all.id() {
        let mut options = DiffOptions::new();
        options.show_binary(true).id_abbrev(40);
        let diff = work.repo.diff_tree_to_tree(Some(&start), Some(&all), Some(&mut options))?;
        diff.print(DiffFormat::Patch, |_, _, line| {
            if matches!(line.origin(), '+' | '-' | ' ') {
                out.push(line.origin() as u8);
            }
            out.extend_from_slice(line.content());
            true
        })?;
        let again = work.repo.apply_to_tree(&start, &Diff::from_buffer(&out)?, None)
            .and_then(|mut index| index.write_tree_to(&work.repo))
            .map_err(|e| GitError::Invalid(format!("a cópia não reproduz o trabalho: {}", e.message())))?;
        if again != all.id() {
            return Err(GitError::Invalid("a cópia não reproduz o trabalho".into()));
        }
    }
    Ok((out, work.stamp()?))
}

/// "1a2b3c4d assunto" de cada commit da tarefa.
fn commits(work: &Work, limit: usize) -> Result<Vec<String>, GitError> {
    let mut walk = work.repo.revwalk()?;
    walk.push(work.local.head)?;
    walk.hide(work.local.start)?;
    walk.take(limit).map(|id| line_of(&work.repo, id?)).collect()
}

fn line_of(repo: &Repository, id: Oid) -> Result<String, GitError> {
    let commit = repo.find_commit(id)?;
    Ok(format!("{} {}", &id.to_string()[..10], commit.summary().ok().flatten().unwrap_or_default()))
}

/// O que um agent lê para dar o laudo de uma worktree, sem precisar entrar nela.
pub(crate) struct Case {
    pub diff: String,
    pub cut: bool,
    pub commits: Vec<String>,
    /// A branch de destino e os commits dela, depois da partida, que mexeram nos mesmos arquivos.
    pub target: Option<(String, Vec<String>)>,
}

pub(crate) fn case(wt: &TaskWorktree, max_chars: usize) -> Result<Case, GitError> {
    const MAX_COMMITS: usize = 40;
    let work = open(wt)?.ok_or_else(|| GitError::Invalid("a pasta e a branch já saíram: não há o que examinar".into()))?;
    let (start, all) = work.trees()?;
    let diff = work.repo.diff_tree_to_tree(Some(&start), Some(&all), None)?;
    let (mut text, mut cut) = (Vec::new(), false);
    // Parar no meio também volta como erro.
    let printed = diff.print(DiffFormat::Patch, |_, _, line| {
        if text.len() > max_chars {
            cut = true;
            return false;
        }
        if matches!(line.origin(), '+' | '-' | ' ') {
            text.push(line.origin() as u8);
        }
        text.extend_from_slice(line.content());
        true
    });
    if !cut {
        printed?;
    }
    let files: HashSet<Vec<u8>> = diff.deltas().filter_map(|delta| delta.new_file().path_bytes().map(<[u8]>::to_vec)).collect();
    let target = match targets(&Repository::open(&wt.repo)?, wt, work.current.as_deref()).into_iter().next() {
        None => None,
        Some(Target { name, tip, .. }) => {
            let mut walk = work.repo.revwalk()?;
            walk.push(tip)?;
            walk.hide(work.local.start)?;
            let mut lines = Vec::new();
            for commit in walk.take(MAX_HISTORY) {
                let commit = commit?;
                let touches = diff_of(&work.repo, commit)?
                    .is_some_and(|diff| diff.deltas().any(|delta| delta.new_file().path_bytes().is_some_and(|path| files.contains(path))));
                if touches {
                    lines.push(line_of(&work.repo, commit)?);
                }
                if lines.len() == MAX_COMMITS {
                    break;
                }
            }
            Some((name, lines))
        }
    };
    let text: String = String::from_utf8_lossy(&text).chars().take(max_chars).collect();
    Ok(Case { diff: text, cut, commits: commits(&work, MAX_COMMITS)?, target })
}

#[cfg(test)]
mod tests;
