//! O que um commit alcança: a lista do que mandar e a conferência do que chegou (ADR 0130).
//!
//! # Regras
//!
//! - **Cada objeto é lido uma vez, sem recursão.** A forma do histórico e das pastas é de quem mandou: aninhar, repetir ou abrir em leque não pode
//!   custar mais do que os objetos que existem. Por isso a conferência não usa o `revwalk`, que guarda os commits à espera numa lista em ordem de
//!   data: o que já foi aceito está aqui, e um histórico em leque deixaria lenta toda troca seguinte ([`Local`]).
//! - **A pasta de trabalho também tem teto.** Poucas árvores que se repetem umas às outras viram bilhões de arquivos numa worktree: o tamanho de cada
//!   árvore aberta sai da soma das de dentro, sem abri-la.
//! - **Tudo o que chegou é alcançado pelo commit anunciado.** O que sobra no pacote entraria no projeto sem ser conferido, e uma entrega seguinte
//!   poderia usá-lo.
//! - **O formato só se cobra do que chegou.** Uma árvore estranha que já era do projeto não impede a troca.

use std::collections::{BinaryHeap, HashMap, HashSet};

use git2::{ObjectType, Odb, Oid, Repository};

use super::wire::{Arrived, Limits};
use super::{CORRUPT, invalid, missing};
use crate::git::GitError;

const SUBMODULE: i32 = 0o160000;
const TREE: i32 = 0o040000;
/// Pais de um commit.
const PARENTS: usize = 1000;
/// Arquivos e pastas de uma worktree.
const FILES: u64 = 1_000_000;
/// Bytes do maior caminho: o `PATH_MAX` do Linux.
const PATH: usize = 4096;

/// O commit, as árvores e os arquivos novos de `tip` para quem tem `theirs`.
pub(super) fn gather(repo: &Repository, tip: Oid, theirs: &[Oid], limits: &Limits) -> Result<Vec<Oid>, GitError> {
    let mut commits = Fresh::new(repo);
    for id in theirs {
        commits.mark(*id, true)?;
    }
    commits.mark(tip, false)?;
    let commits = commits.list(limits)?;
    let mut found = commits.clone();
    let fresh: HashSet<Oid> = commits.iter().copied().collect();
    // O que os commits de lá têm não vai de novo, nem em outra pasta.
    let (mut seen, mut ignored) = (HashSet::new(), Vec::new());
    for id in &commits {
        for parent in repo.find_commit(*id)?.parents().filter(|parent| !fresh.contains(&parent.id())) {
            unseen(repo, parent.tree_id(), &mut seen, &mut ignored, None)?;
            ignored.clear();
        }
    }
    for id in &commits {
        unseen(repo, repo.find_commit(*id)?.tree_id(), &mut seen, &mut found, Some(limits))?;
    }
    Ok(found)
}

/// Os commits de um lado que o outro não tem, do mais novo para o mais velho. Uma data fora de ordem pode mandar um commit que já está lá, e nunca
/// deixa um de fora.
struct Fresh<'a> {
    repo: &'a Repository,
    waiting: BinaryHeap<(i64, Oid)>,
    /// Os já vistos, e se o outro lado os tem.
    seen: HashMap<Oid, bool>,
    found: Vec<Oid>,
    read: HashSet<Oid>,
    /// Os que esperam e o outro lado não tem.
    open: usize,
}

impl<'a> Fresh<'a> {
    fn new(repo: &'a Repository) -> Self {
        Self { repo, waiting: BinaryHeap::new(), seen: HashMap::new(), found: Vec::new(), read: HashSet::new(), open: 0 }
    }

    fn mark(&mut self, id: Oid, theirs: bool) -> Result<(), GitError> {
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            match self.seen.get(&id) {
                None => {
                    self.waiting.push((self.repo.find_commit(id)?.time().seconds(), id));
                    self.open += usize::from(!theirs);
                }
                Some(false) if theirs => {
                    // Já lido: os de trás dele também são de lá.
                    if self.read.contains(&id) { pending.extend(self.repo.find_commit(id)?.parent_ids()) } else { self.open -= 1 }
                }
                Some(_) => continue,
            }
            self.seen.insert(id, theirs);
        }
        Ok(())
    }

    fn list(mut self, limits: &Limits) -> Result<Vec<Oid>, GitError> {
        let mut oldest = i64::MAX;
        // Os do mesmo segundo não têm ordem: um de lá ainda pode alcançar o que já entrou.
        while self.open > 0 || self.waiting.peek().is_some_and(|(time, _)| *time >= oldest) {
            limits.on_time()?;
            let Some((time, id)) = self.waiting.pop() else { break };
            let theirs = self.seen[&id];
            self.read.insert(id);
            if !theirs {
                self.open -= 1;
                oldest = oldest.min(time);
                self.found.push(id);
                limits.count(0, self.found.len())?;
            }
            for parent in self.repo.find_commit(id)?.parent_ids() {
                self.mark(parent, theirs)?;
            }
        }
        let Self { mut found, seen, .. } = self;
        found.retain(|id| !seen[id]);
        Ok(found)
    }
}

/// Junta a `found` o que há em `root` e ainda não foi visto.
fn unseen(repo: &Repository, root: Oid, seen: &mut HashSet<Oid>, found: &mut Vec<Oid>, limits: Option<&Limits>) -> Result<(), GitError> {
    if !seen.insert(root) {
        return Ok(());
    }
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        found.push(id);
        for entry in repo.find_tree(id)?.iter() {
            if entry.filemode() == SUBMODULE || !seen.insert(entry.id()) {
                continue;
            }
            if entry.filemode() == TREE { pending.push(entry.id()) } else { found.push(entry.id()) }
        }
        if let Some(limits) = limits {
            limits.count(found.len() + pending.len(), 0)?;
            limits.on_time()?;
        }
    }
    Ok(())
}

/// O histórico do projeto, do mais novo para o mais velho, lido só até onde for preciso.
struct Local<'a> {
    repo: &'a Repository,
    /// Os que esperam, pela data.
    waiting: BinaryHeap<(i64, Oid)>,
    /// Os que esperam e os já lidos.
    queued: HashSet<Oid>,
    reached: HashSet<Oid>,
}

impl<'a> Local<'a> {
    fn new(repo: &'a Repository) -> Self {
        Self { repo, waiting: BinaryHeap::new(), queued: HashSet::new(), reached: HashSet::new() }
    }

    fn push(&mut self, id: Oid) -> Result<(), GitError> {
        if self.queued.insert(id) {
            self.waiting.push((self.repo.find_commit(id)?.time().seconds(), id));
        }
        Ok(())
    }

    fn next(&mut self) -> Result<Option<Oid>, GitError> {
        let Some((_, id)) = self.waiting.pop() else { return Ok(None) };
        for parent in self.repo.find_commit(id)?.parent_ids() {
            self.push(parent)?;
        }
        Ok(Some(id))
    }

    /// Uma referência do projeto alcança `id`.
    fn reaches(&mut self, id: Oid, limits: &Limits) -> Result<bool, GitError> {
        while !self.reached.contains(&id) {
            limits.on_time()?;
            let Some(next) = self.next()? else { return Ok(false) };
            self.reached.insert(next);
        }
        Ok(true)
    }
}

/// Não está aqui, ou está e não é o que dizem que é.
fn unusable(odb: &Odb<'_>, id: Oid) -> GitError {
    if odb.exists(id) { invalid(format!("{CORRUPT}: o objeto {id} não serve")) } else { missing(id) }
}

/// Uma referência do projeto já alcança `tip`: não há o que guardar.
pub(super) fn here(repo: &Repository, tip: Oid, limits: &Limits) -> Result<bool, GitError> {
    Ok(repo.find_commit(tip).is_ok() && project(repo)?.reaches(tip, limits)?)
}

/// O histórico a partir de todas as referências do projeto.
fn project(repo: &Repository) -> Result<Local<'_>, GitError> {
    let mut local = Local::new(repo);
    for reference in repo.references()?.flatten() {
        if let Ok(commit) = reference.peel_to_commit() {
            local.push(commit.id())?;
        }
    }
    Ok(local)
}

/// Tudo o que `tip` alcança está no repositório, cabe numa worktree e parte de `base`. Para no que uma referência do projeto já alcança.
pub(super) fn check(repo: &Repository, tip: Oid, arrived: &Arrived, base: Option<Oid>, limits: &Limits) -> Result<(), GitError> {
    let odb = repo.odb()?;
    let mut local = project(repo)?;
    let mut trees = Trees { repo, odb: &odb, arrived, limits, trees: HashMap::new(), blobs: HashMap::new(), distinct: 0, open: 0 };
    let (mut pending, mut seen, mut edge, mut largest) = (vec![tip], HashSet::from([tip]), Vec::new(), 0);
    while let Some(id) = pending.pop() {
        limits.on_time()?;
        let commit = repo.find_commit(id).map_err(|_| unusable(&odb, id))?;
        if !arrived.commits.contains(&id) && local.reaches(id, limits)? {
            edge.push(id);
            continue;
        }
        if commit.parent_count() > PARENTS {
            return Err(invalid(format!("o pacote tem um commit com pais demais (o máximo é {PARENTS})")));
        }
        for parent in commit.parent_ids() {
            if seen.insert(parent) {
                // Antes de guardar: a lista do que falta visitar só cresce com o que existe.
                if !odb.exists(parent) {
                    return Err(missing(parent));
                }
                pending.push(parent);
            }
        }
        largest = largest.max(trees.measure(commit.tree_id())?.bytes);
    }
    let stray = |id: &&Oid| !seen.contains(id) && !trees.trees.contains_key(id) && !trees.blobs.contains_key(id);
    if let Some(id) = arrived.objects.iter().find(stray) {
        return Err(invalid(format!("{CORRUPT}: o objeto {id} não é do commit anunciado")));
    }
    // Um projeto grande é grande pelo que tem de diferente. O que passa muito disso é o mesmo arquivo repetido.
    if largest > trees.distinct.saturating_mul(2).saturating_add(limits.repeated) {
        return Err(invalid("o pacote repete os mesmos arquivos até ocupar espaço demais numa pasta de trabalho"));
    }
    let Some(base) = base.filter(|base| !seen.contains(base)) else { return Ok(()) };
    // Daqui para trás o histórico é do projeto: uma passada só, a partir de todos os pontos em que o que chegou se liga a ele.
    let mut before = Local::new(repo);
    for id in edge {
        before.push(id)?;
    }
    if before.reaches(base, limits)? { Ok(()) } else { Err(invalid("o trabalho que chegou não parte do commit enviado")) }
}

/// Uma árvore aberta numa pasta.
#[derive(Clone, Copy, Default)]
struct Whole {
    files: u64,
    bytes: u64,
    /// O maior caminho, em bytes.
    path: usize,
}

impl Whole {
    fn add(&mut self, name: usize, inside: Whole) {
        self.files = self.files.saturating_add(1).saturating_add(inside.files);
        self.bytes = self.bytes.saturating_add(inside.bytes);
        self.path = self.path.max(name.saturating_add(1).saturating_add(inside.path));
    }
}

struct Trees<'a> {
    repo: &'a Repository,
    odb: &'a Odb<'a>,
    arrived: &'a Arrived,
    limits: &'a Limits,
    trees: HashMap<Oid, Whole>,
    blobs: HashMap<Oid, u64>,
    /// A soma dos arquivos diferentes.
    distinct: u64,
    /// As entradas das árvores que estão abertas, da raiz até a atual.
    open: u64,
}

/// Uma árvore que espera as de dentro.
struct Frame {
    id: Oid,
    whole: Whole,
    entries: u64,
    /// As que faltam, com o tamanho do nome.
    inside: Vec<(Oid, usize)>,
}

impl Trees<'_> {
    fn measure(&mut self, root: Oid) -> Result<Whole, GitError> {
        if let Some(whole) = self.trees.get(&root) {
            return Ok(*whole);
        }
        let mut stack = vec![self.open(root)?];
        loop {
            let frame = stack.last_mut().expect("a raiz só sai no fim");
            if let Some((id, name)) = frame.inside.last().copied() {
                if let Some(whole) = self.trees.get(&id) {
                    frame.whole.add(name, *whole);
                    frame.inside.pop();
                    fits(frame.whole)?;
                } else {
                    let next = self.open(id)?;
                    stack.push(next);
                }
                continue;
            }
            let (id, whole) = (frame.id, frame.whole);
            fits(whole)?;
            self.open -= frame.entries;
            self.trees.insert(id, whole);
            stack.pop();
            if stack.is_empty() {
                return Ok(whole);
            }
        }
    }

    fn open(&mut self, id: Oid) -> Result<Frame, GitError> {
        self.limits.on_time()?;
        let tree = self.repo.find_tree(id).map_err(|_| unusable(self.odb, id))?;
        let entries = tree.len() as u64;
        self.open += entries;
        // Todas elas cabem na raiz: o que espera na memória tem o mesmo teto.
        fits(Whole { files: self.open, ..Whole::default() })?;
        if self.arrived.objects.contains(&id) {
            well_formed(&tree)?;
        }
        let mut frame = Frame { id, whole: Whole::default(), entries, inside: Vec::new() };
        for entry in tree.iter() {
            let name = entry.name_bytes().len();
            match entry.filemode() {
                SUBMODULE => frame.whole.add(name, Whole::default()),
                TREE => frame.inside.push((entry.id(), name)),
                _ => frame.whole.add(name, Whole { bytes: self.blob(entry.id())?, ..Whole::default() }),
            }
        }
        Ok(frame)
    }

    fn blob(&mut self, id: Oid) -> Result<u64, GitError> {
        if let Some(size) = self.blobs.get(&id) {
            return Ok(*size);
        }
        let (size, kind) = self.odb.read_header(id).map_err(|_| unusable(self.odb, id))?;
        if kind != ObjectType::Blob {
            return Err(invalid(format!("{CORRUPT}: o objeto {id} não é um arquivo")));
        }
        self.distinct = self.distinct.saturating_add(size as u64);
        self.blobs.insert(id, size as u64);
        Ok(size as u64)
    }
}

fn fits(whole: Whole) -> Result<(), GitError> {
    if whole.files > FILES {
        return Err(invalid(format!("o pacote tem um commit com arquivos demais (o máximo é {FILES})")));
    }
    if whole.path > PATH {
        return Err(invalid("o pacote tem um caminho de arquivo longo demais"));
    }
    Ok(())
}

/// Os nomes, os modos e a ordem que o git escreve. O nome repetido, que levaria a escrita para fora por um link e uma pasta iguais, a própria
/// libgit2 recusa ao ler a árvore.
fn well_formed(tree: &git2::Tree<'_>) -> Result<(), GitError> {
    let mut before = Vec::new();
    for entry in tree.iter() {
        let name = entry.name_bytes();
        if matches!(name, b"" | b"." | b"..") || name.contains(&b'/') || is_git_folder(name) {
            return Err(invalid("o pacote tem um nome de arquivo que o git não aceita"));
        }
        // Versões antigas do git e outros programas gravaram 0664, 0600 e 0775: a libgit2 os lê como 0644 ou 0755.
        let raw = entry.filemode_raw();
        if !matches!(raw, TREE | SUBMODULE | 0o120000) && raw & !0o777 != 0o100000 {
            return Err(invalid("o pacote tem um arquivo de tipo que o git não aceita"));
        }
        let mut key = name.to_vec();
        if entry.filemode() == TREE {
            key.push(b'/');
        }
        if key <= before {
            return Err(invalid("o pacote tem uma pasta fora de ordem"));
        }
        before = key;
    }
    Ok(())
}

/// `.git`, também como o Windows o lê: sem caixa, sem pontos e espaços no fim, com um fluxo depois de `:` ou pelo nome curto.
fn is_git_folder(name: &[u8]) -> bool {
    let name = name.split(|b| *b == b':').next().unwrap_or_default();
    let end = name.iter().rposition(|b| !matches!(b, b'.' | b' ')).map_or(0, |last| last + 1);
    name[..end].eq_ignore_ascii_case(b".git") || name[..end].eq_ignore_ascii_case(b"git~1")
}
