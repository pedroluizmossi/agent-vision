//! Apagar o build das worktrees paradas (ADR 0121): a opção, a contagem e a passada.
//!
//! # Regras
//!
//! - **Só dentro da worktree de uma tarefa, na pasta de worktrees do daemon.** Nunca na pasta do projeto.
//! - **Só o que um perfil de linguagem reconhece** (`LanguageProfile::build_dirs`, ADR 0123), ignorado pelo git e sem nenhum arquivo
//!   rastreado. Nenhum link simbólico é seguido nem apagado.
//! - A tarefa precisa estar parada ([`Manager::parked`]) e o build, sem mudança no prazo: alguém pode compilar ali por fora.
//! - **A worktree fica ocupada só enquanto a pasta muda de nome** para a lixeira ([`TRASH`]); apagar vem depois, antes da tarefa
//!   seguinte. O que não muda de nome (no Windows, um arquivo aberto) fica como está.
//! - Com o daemon fechando, a lixeira para entre uma pasta e outra, e o resto sai na subida seguinte.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use uuid::Uuid;

use super::projects::dir_size;
use super::task_data::days_ago;
use super::{Manager, ManagerError, Result};
use crate::git::{self, GitError};
use crate::model::{BuildCleanup, BuildReport, Task, TaskWorktree, WorktreeState};
use crate::service_profiles::{BuildDir, Mark, PROFILES};

/// Chave da tabela `settings`: os dias, com 0 para desligada. Ausente vale [`DEFAULT_DAYS`].
const KEY: &str = "build_cleanup";
const DAYS: [u32; 4] = [1, 3, 7, 30];
const DEFAULT_DAYS: u32 = 7;
/// Quanto um build precisa estar quieto quando o pedido é de todas as paradas.
const QUIET: Duration = Duration::from_secs(10 * 60);
/// Na pasta de worktrees. Não começa com `av-`, para não aparecer como órfã.
const TRASH: &str = "lixeira-build";
const MAX_DEPTH: usize = 6;
/// Entradas somadas por build.
const MAX_ENTRIES: usize = 2_000_000;

/// Um build achado, e até onde procurar uma mudança recente nele ([`BuildDir::depth`]).
struct Build {
    path: PathBuf,
    depth: usize,
}

fn is_file(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|meta| meta.is_file())
}

fn is_dir(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|meta| meta.is_dir())
}

/// `name`, dentro de `parent`, é um build que `rule` reconhece.
fn matches(rule: &BuildDir, parent: &Path, name: &str) -> bool {
    let marked = |path: PathBuf| match rule.inside {
        Mark::File(mark) => is_file(&path.join(mark)),
        Mark::Dir(mark) => is_dir(&path.join(mark)),
    };
    rule.dir == name && marked(parent.join(name)) && is_file(&parent.join(rule.beside))
}

/// As pastas de build da worktree em `root`. A que mais de um perfil reconhece sai uma vez só.
fn builds(root: &Path) -> std::result::Result<Vec<Build>, GitError> {
    let repo = git::include::open(root)?;
    let index = repo.index()?;
    let tracked = |dir: &str| index.iter().any(|entry| entry.path.starts_with(dir.as_bytes()));
    let mut found = Vec::new();
    let mut stack = vec![(root.to_path_buf(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else { continue };
            // O tipo é o da própria entrada: um link para uma pasta não é uma pasta.
            if name == ".git" || !entry.file_type()?.is_dir() {
                continue;
            }
            let (path, rel) = (entry.path(), format!("{prefix}{name}/"));
            if repo.is_path_ignored(&rel)? {
                let known = PROFILES.iter().flat_map(|p| p.build_dirs()).filter(|rule| matches(rule, &dir, &name)).map(|rule| rule.depth).max();
                if let Some(depth) = known.filter(|_| !tracked(&rel)) {
                    found.push(Build { path, depth });
                }
            } else if depth < MAX_DEPTH && path.join(".git").symlink_metadata().is_err() {
                stack.push((path, rel, depth + 1));
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// Algo em `dir`, até `levels` níveis abaixo, mudou depois de `since`.
fn touched(dir: &Path, since: SystemTime, levels: usize) -> io::Result<bool> {
    let meta = dir.symlink_metadata()?;
    if meta.modified()? > since {
        return Ok(true);
    }
    if levels > 0 && meta.is_dir() {
        for entry in std::fs::read_dir(dir)? {
            if touched(&entry?.path(), since, levels - 1)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Apaga o que há na lixeira, uma pasta por vez, até `stop`. A que não sai não segura as outras.
fn empty_trash(root: &Path, stop: impl Fn() -> bool) -> io::Result<()> {
    let trash = root.join(TRASH);
    match trash.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_dir() => return Err(io::Error::other("a lixeira do build não é uma pasta")),
        Ok(_) => {}
    }
    let mut failed = None;
    for entry in std::fs::read_dir(&trash)? {
        if stop() {
            return Ok(());
        }
        let entry = entry?;
        // `remove_dir_all` apaga os links sem entrar neles.
        let gone = if entry.file_type()?.is_dir() { std::fs::remove_dir_all(entry.path()) } else { std::fs::remove_file(entry.path()) };
        failed = failed.or(gone.err());
    }
    failed.map_or_else(|| std::fs::remove_dir(&trash), Err)
}

fn stays(why: &str) -> ManagerError {
    ManagerError::Conflict(why.into())
}

impl Manager {
    pub fn build_cleanup(&self) -> Result<BuildCleanup> {
        let days = self.load_setting::<Option<u32>>(KEY)?.unwrap_or(DEFAULT_DAYS);
        Ok(BuildCleanup { days: Some(days).filter(|days| DAYS.contains(days)) })
    }

    pub fn set_build_cleanup(&self, setting: BuildCleanup) -> Result<BuildCleanup> {
        if setting.days.is_some_and(|days| !DAYS.contains(&days)) {
            return Err(ManagerError::Invalid("o prazo é de 1, 3, 7 ou 30 dias, ou nenhum".into()));
        }
        self.save_setting(KEY, &setting.days.unwrap_or(0))?;
        self.build_cleanup()
    }

    /// Apaga o build das tarefas paradas há pelo menos `days` dias; com 0, de todas as paradas. Com `dry_run`, só conta.
    pub fn clean_builds(&self, days: u32, dry_run: bool) -> Result<BuildReport> {
        if days != 0 && !DAYS.contains(&days) {
            return Err(ManagerError::Invalid("o prazo é de 1, 3, 7 ou 30 dias, ou 0 para todas as paradas".into()));
        }
        // Uma por vez: duas esvaziariam a mesma lixeira.
        let _one = self.inner.cleaning_builds.lock().unwrap_or_else(|e| e.into_inner());
        let quiet = if days == 0 { QUIET } else { Duration::from_secs(u64::from(days) * 24 * 60 * 60) };
        let since = SystemTime::now().checked_sub(quiet).ok_or_else(|| ManagerError::Invalid("o relógio do computador está errado".into()))?;
        let mut report = BuildReport { dry_run, ..BuildReport::default() };
        let empty = || {
            if let Err(e) = empty_trash(&self.inner.worktrees, || self.stopping()) {
                tracing::warn!("a lixeira do build não esvaziou; a próxima limpeza tenta de novo: {e}");
            }
        };
        if !dry_run {
            empty();
        }
        for task in self.inner.store.tasks_with_open_worktree()? {
            if self.stopping() {
                break;
            }
            match self.clean_build(&task, days, since, dry_run) {
                Ok(None) => {}
                Ok(Some(bytes)) => {
                    report.tasks += 1;
                    report.bytes += bytes;
                    if !dry_run {
                        empty();
                    }
                }
                Err(e) => {
                    tracing::debug!(task = %task.id, "o build ficou: {e}");
                    report.skipped += 1;
                }
            }
        }
        Ok(report)
    }

    /// A passada automática: `None` com a opção desligada.
    pub fn apply_build_cleanup(&self) -> Result<Option<BuildReport>> {
        self.build_cleanup()?.days.map(|days| self.clean_builds(days, false)).transpose()
    }

    /// O que uma limpeza interrompida deixou. Chamado na subida do daemon.
    pub fn empty_build_trash(&self) -> Result<()> {
        let _one = self.inner.cleaning_builds.lock().unwrap_or_else(|e| e.into_inner());
        Ok(empty_trash(&self.inner.worktrees, || self.stopping()).map_err(anyhow::Error::from)?)
    }

    /// Quanto o build da tarefa ocupa, já fora da worktree sem `dry_run`. `None`: a tarefa não entra ou não tem build.
    fn clean_build(&self, task: &Task, days: u32, since: SystemTime, dry_run: bool) -> Result<Option<u64>> {
        if !task.status.is_settled() || task.finished_at.unwrap_or(task.created_at) > days_ago(days) {
            return Ok(None);
        }
        let Some(wt) = task.worktree.as_ref().filter(|wt| self.owns(wt)) else { return Ok(None) };
        let found = builds(Path::new(&wt.path))?;
        if found.is_empty() {
            return Ok(None);
        }
        self.check_quiet(task, &found, since)?;
        let sizes: Vec<u64> = found.iter().map(|build| dir_size(&build.path, MAX_ENTRIES).0).collect();
        if dry_run {
            return Ok(Some(sizes.iter().sum()));
        }
        let (held, _, busy) = self.hold_worktree(task.id)?;
        let moved = self.trash_builds(task, &held, &found, since);
        drop(busy);
        // O que chegou enquanto ela estava ocupada.
        self.deliver(task.id);
        self.deliver_queued(task.id);
        Ok(Some(sizes.iter().zip(moved?).filter(|(_, moved)| *moved).map(|(size, _)| size).sum()))
    }

    /// Com a worktree ocupada: confere de novo e tira os builds dela. Diz quais saíram.
    fn trash_builds(&self, seen: &Task, held: &Task, found: &[Build], since: SystemTime) -> Result<Vec<bool>> {
        if held.turns != seen.turns || held.worktree.as_ref().map(|w| &w.path) != seen.worktree.as_ref().map(|w| &w.path) {
            return Err(stays("a tarefa voltou a trabalhar"));
        }
        self.check_quiet(held, found, since)?;
        let trash = self.inner.worktrees.join(TRASH);
        if let Err(e) = std::fs::create_dir(&trash)
            && !is_dir(&trash)
        {
            return Err(anyhow::Error::from(e).into());
        }
        let moved: Vec<bool> = found.iter().map(|Build { path, .. }| is_dir(path) && std::fs::rename(path, trash.join(Uuid::new_v4().simple().to_string())).is_ok()).collect();
        if moved.contains(&true) { Ok(moved) } else { Err(stays("o build não saiu da worktree")) }
    }

    fn check_quiet(&self, task: &Task, found: &[Build], since: SystemTime) -> Result<()> {
        if !self.parked(task)? {
            return Err(stays("algo ainda usa a worktree"));
        }
        for build in found {
            if touched(&build.path, since, build.depth).map_err(anyhow::Error::from)? {
                return Err(stays("o build mudou há pouco"));
            }
        }
        Ok(())
    }

    /// É uma worktree de pé, direto na pasta de worktrees do daemon.
    fn owns(&self, wt: &TaskWorktree) -> bool {
        let path = Path::new(&wt.path);
        let inside = path.parent().is_some_and(|parent| crate::paths::same(&parent.display().to_string(), &self.inner.worktrees.display().to_string()));
        wt.state == WorktreeState::Active && inside && is_dir(path) && is_file(&path.join(".git"))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;

    use super::*;
    use crate::model::TaskStatus;
    use crate::store::Store;

    struct World {
        dir: tempfile::TempDir,
        mgr: Manager,
    }

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Envelhece `path` e o que há nele.
    fn age(path: &Path, days: u64) {
        let meta = path.symlink_metadata().unwrap();
        if meta.is_symlink() {
            return;
        }
        if meta.is_dir() {
            std::fs::read_dir(path).unwrap().for_each(|entry| age(&entry.unwrap().path(), days));
        }
        #[cfg(unix)]
        let file = std::fs::File::open(path);
        // `FILE_WRITE_ATTRIBUTES` com `FILE_FLAG_BACKUP_SEMANTICS`: sem eles, uma pasta não abre.
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::File::options().access_mode(0x100).custom_flags(0x0200_0000).open(path)
        };
        file.unwrap().set_modified(SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60)).unwrap();
    }

    impl World {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let project = dir.path().join("app");
            std::fs::create_dir(&project).unwrap();
            let repo = git2::Repository::init(&project).unwrap();
            for (file, text) in [(".gitignore", "target/\nnode_modules/\nbuild/\ndist/\n.venv/\n/link\n"), ("Cargo.toml", "[workspace]"), ("crates/a/Cargo.toml", "[package]"), ("src/main.rs", "fn main() {}"), ("java/pom.xml", "<project/>"), ("java/loja/pom.xml", "<project/>")] {
                put(&project.join(file), text);
            }
            let mut index = repo.index().unwrap();
            index.add_all(["*"], git2::IndexAddOption::DEFAULT, None).unwrap();
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
            repo.commit(Some("HEAD"), &sig, &sig, "início", &tree, &[]).unwrap();
            let mgr = Manager::build(Store::in_memory().unwrap(), HashMap::new(), dir.path().join("worktrees"), Default::default()).unwrap();
            mgr.set_folder_watch(|_| false);
            Self { dir, mgr }
        }

        /// Uma tarefa parada há `days` dias, com um build de 1.000 bytes na raiz da worktree.
        fn task(&self, name: &str, status: TaskStatus, days: i64) -> (Uuid, PathBuf) {
            let wt = git::create_worktree(&self.dir.path().join("app"), &self.dir.path().join("worktrees").join(format!("av-{name}")), name).unwrap();
            let (id, path) = (Uuid::new_v4(), PathBuf::from(&wt.path));
            let at = chrono::Utc::now() - chrono::Duration::days(days);
            let task: Task = serde_json::from_value(json!({
                "id": id, "agent": "claude_code", "prompt": "p", "cwd": self.dir.path().join("app"), "status": status, "created_at": at, "started_at": at,
                "finished_at": at, "exit_code": 0, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null, "worktree": wt,
            })).unwrap();
            self.mgr.inner.store.save_task(&task).unwrap();
            self.build(&path.join("target"), days.unsigned_abs());
            (id, path)
        }

        fn build(&self, target: &Path, days: u64) {
            put(&target.join("CACHEDIR.TAG"), &"x".repeat(400));
            put(&target.join("debug/deps/app"), &"x".repeat(600));
            age(target, days);
        }
    }

    /// Um `target` do Maven de 1.000 bytes.
    fn maven(target: &Path, days: u64) {
        put(&target.join("maven-status/maven-compiler-plugin/compile/default-compile/inputFiles.lst"), &"x".repeat(400));
        put(&target.join("classes/com/exemplo/loja/Pedido.class"), &"x".repeat(600));
        age(target, days);
    }

    fn counts(report: BuildReport) -> (usize, u64, usize) {
        (report.tasks, report.bytes, report.skipped)
    }

    #[tokio::test]
    async fn apaga_so_o_build_das_paradas_e_a_contagem_nao_muda_nada() {
        let w = World::new();
        let (_, done) = w.task("a", TaskStatus::Review, 2);
        let (_, failed) = w.task("b", TaskStatus::Failed, 2);
        let (_, new) = w.task("c", TaskStatus::Review, 0);
        let (_, running) = w.task("d", TaskStatus::Running, 2);
        w.build(&done.join("crates/a/target"), 2);
        put(&done.join("node_modules/x/target/CACHEDIR.TAG"), "x");
        put(&done.join("trabalho.rs"), "meu");
        // O do projeto é do usuário.
        w.build(&w.dir.path().join("app/target"), 9);

        let counted = w.mgr.clean_builds(1, true).unwrap();
        assert_eq!((counts(counted), counted.dry_run), ((2, 3_000, 0), true));
        assert!(done.join("target/debug/deps/app").is_file() && !w.dir.path().join("worktrees").join(TRASH).exists());

        assert_eq!(counts(w.mgr.clean_builds(1, false).unwrap()), (2, 3_000, 0), "apaga o que contou");
        for gone in [done.join("target"), done.join("crates/a/target"), failed.join("target"), w.dir.path().join("worktrees").join(TRASH)] {
            assert!(!gone.exists(), "{}", gone.display());
        }
        for kept in [done.join("src/main.rs"), done.join("trabalho.rs"), done.join("node_modules/x/target/CACHEDIR.TAG"), new.join("target/debug"), running.join("target/debug"), w.dir.path().join("app/target/debug")] {
            assert!(kept.exists(), "{}", kept.display());
        }
        assert_eq!(counts(w.mgr.clean_builds(1, false).unwrap()), (0, 0, 0));
    }

    #[tokio::test]
    async fn o_target_que_nao_e_build_fica() {
        let w = World::new();
        let (_, plain) = w.task("a", TaskStatus::Review, 9);
        std::fs::remove_file(plain.join("target/CACHEDIR.TAG")).unwrap();
        let (_, lonely) = w.task("b", TaskStatus::Review, 9);
        std::fs::rename(lonely.join("target"), lonely.join("src/target")).unwrap();
        let (_, tracked) = w.task("c", TaskStatus::Review, 9);
        let repo = git2::Repository::open(&tracked).unwrap();
        let mut index = repo.index().unwrap();
        index.add_all(["target/debug/deps/app"], git2::IndexAddOption::FORCE, None).unwrap();
        index.write().unwrap();
        let (_, shown) = w.task("d", TaskStatus::Review, 9);
        put(&shown.join(".gitignore"), "");
        assert_eq!(counts(w.mgr.clean_builds(1, false).unwrap()), (0, 0, 0));
        for kept in [plain.join("target"), lonely.join("src/target"), tracked.join("target"), shown.join("target")] {
            assert!(kept.join("debug/deps/app").is_file(), "{}", kept.display());
        }
    }

    #[tokio::test]
    async fn o_target_do_maven_sai_uma_vez_so_e_o_que_parece_build_fica() {
        let w = World::new();
        let (_, path) = w.task("a", TaskStatus::Review, 9);
        std::fs::remove_dir_all(path.join("target")).unwrap();
        // Java e Spring reconhecem os dois módulos.
        maven(&path.join("java/target"), 9);
        maven(&path.join("java/loja/target"), 9);
        // Sem `pom.xml` ao lado, sem `maven-status`, com um arquivo no lugar dela, e as pastas de outras linguagens.
        maven(&path.join("src/target"), 9);
        let (_, unmarked) = w.task("b", TaskStatus::Review, 9);
        std::fs::remove_dir_all(unmarked.join("target")).unwrap();
        put(&unmarked.join("java/target/classes/A.class"), "x");
        put(&unmarked.join("java/loja/target/maven-status"), "x");
        for dir in ["build", "dist", "node_modules", ".venv"] {
            maven(&path.join("java").join(dir), 9);
            put(&path.join("java").join(dir).join("CACHEDIR.TAG"), "x");
        }
        age(&path.join("java"), 9);
        age(&unmarked.join("java"), 9);
        let (_, tracked) = w.task("c", TaskStatus::Review, 9);
        std::fs::remove_dir_all(tracked.join("target")).unwrap();
        maven(&tracked.join("java/target"), 9);
        let repo = git2::Repository::open(&tracked).unwrap();
        let mut index = repo.index().unwrap();
        index.add_all(["java/target/classes"], git2::IndexAddOption::FORCE, None).unwrap();
        index.write().unwrap();

        assert_eq!(counts(w.mgr.clean_builds(1, true).unwrap()), (1, 2_000, 0), "cada pasta conta uma vez");
        assert_eq!(counts(w.mgr.clean_builds(1, false).unwrap()), (1, 2_000, 0));
        assert!(!path.join("java/target").exists() && !path.join("java/loja/target").exists());
        for kept in ["src/target", "java/build", "java/dist", "java/node_modules", "java/.venv"] {
            assert!(path.join(kept).join("classes/com/exemplo/loja/Pedido.class").is_file(), "{kept}");
        }
        assert!(unmarked.join("java/target/classes/A.class").is_file() && unmarked.join("java/loja/target/maven-status").is_file());
        assert!(tracked.join("java/target/maven-status").is_dir());
    }

    #[tokio::test]
    async fn uma_classe_recompilada_la_no_fundo_segura_o_target_do_maven() {
        let w = World::new();
        let (_, path) = w.task("a", TaskStatus::Review, 9);
        std::fs::remove_dir_all(path.join("target")).unwrap();
        maven(&path.join("java/target"), 9);
        // No lugar, sem mudar a data de nenhuma pasta.
        std::fs::write(path.join("java/target/classes/com/exemplo/loja/Pedido.class"), "nova").unwrap();
        assert_eq!(counts(w.mgr.clean_builds(1, false).unwrap()), (0, 0, 1));
        assert!(path.join("java/target/maven-status").is_dir());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn o_target_do_maven_com_link_no_lugar_da_pasta_ou_da_marca_fica() {
        let w = World::new();
        let outside = w.dir.path().join("de-fora/target");
        maven(&outside, 9);
        let (_, path) = w.task("a", TaskStatus::Review, 9);
        std::fs::remove_dir_all(path.join("target")).unwrap();
        std::os::unix::fs::symlink(&outside, path.join("java/target")).unwrap();
        put(&path.join("java/loja/target/classes/A.class"), "x");
        std::os::unix::fs::symlink(outside.join("maven-status"), path.join("java/loja/target/maven-status")).unwrap();
        age(&path.join("java/loja/target"), 9);
        assert_eq!(counts(w.mgr.clean_builds(0, false).unwrap()), (0, 0, 0));
        assert!(path.join("java/loja/target/classes/A.class").is_file() && outside.join("maven-status").is_dir());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn nenhum_link_simbolico_e_seguido_nem_apagado() {
        let w = World::new();
        let outside = w.dir.path().join("de-fora");
        put(&outside.join("Cargo.toml"), "[package]");
        w.build(&outside.join("target"), 9);
        let (_, linked) = w.task("a", TaskStatus::Review, 9);
        std::fs::remove_dir_all(linked.join("target")).unwrap();
        std::os::unix::fs::symlink(outside.join("target"), linked.join("target")).unwrap();
        std::os::unix::fs::symlink(&outside, linked.join("pasta")).unwrap();
        assert_eq!(counts(w.mgr.clean_builds(1, false).unwrap()), (0, 0, 0));
        assert!(linked.join("target").symlink_metadata().unwrap().is_symlink());

        // Dentro do build, o link sai e o que ele aponta fica.
        let (_, path) = w.task("b", TaskStatus::Review, 9);
        std::os::unix::fs::symlink(&outside, path.join("target/debug/deps/link")).unwrap();
        age(&path.join("target"), 9);
        // O link nasce agora, no terceiro nível: não conta como mudança recente.
        assert_eq!(w.mgr.clean_builds(1, false).unwrap().tasks, 1);
        assert!(!path.join("target").exists() && outside.join("target/debug/deps/app").is_file() && outside.join("Cargo.toml").is_file());
    }

    #[tokio::test]
    async fn build_mexido_ha_pouco_e_pasta_em_uso_sao_pulados() {
        let w = World::new();
        let (_, path) = w.task("a", TaskStatus::Review, 9);
        put(&path.join("target/debug/novo"), "x");
        assert_eq!(counts(w.mgr.clean_builds(1, true).unwrap()), (0, 0, 1));
        assert_eq!(counts(w.mgr.clean_builds(0, false).unwrap()), (0, 0, 1), "todas as paradas também espera 10 minutos");
        age(&path.join("target"), 1);
        assert_eq!(w.mgr.clean_builds(0, true).unwrap().tasks, 1);

        let (id, _) = w.task("b", TaskStatus::Review, 9);
        w.mgr.inner.running.lock().unwrap().insert(id, tokio::sync::oneshot::channel().0);
        assert_eq!(counts(w.mgr.clean_builds(3, false).unwrap()), (0, 0, 2), "um tem o turno aberto e o outro mudou ontem");

        let w = World::new();
        let (_, path) = w.task("a", TaskStatus::Review, 9);
        let other = Manager::build(Store::in_memory().unwrap(), HashMap::new(), w.dir.path().join("worktrees"), Default::default()).unwrap();
        for task in w.mgr.inner.store.tasks_with_open_worktree().unwrap() {
            other.inner.store.save_task(&task).unwrap();
        }
        assert_eq!(counts(other.clean_builds(1, false).unwrap()), (0, 0, 1), "sem saber quem usa a pasta");
        other.set_folder_watch(|_| true);
        assert_eq!(counts(other.clean_builds(1, false).unwrap()), (0, 0, 1), "um serviço roda nela");
        assert!(path.join("target/debug").is_dir());
    }

    #[test]
    fn a_lixeira_que_sobrou_sai_na_subida() {
        let w = World::new();
        w.mgr.empty_build_trash().unwrap();
        let trash = w.dir.path().join("worktrees").join(TRASH);
        put(&trash.join("velho/debug/app"), "x");
        w.mgr.empty_build_trash().unwrap();
        assert!(!trash.exists() && !TRASH.starts_with("av-"));
    }

    #[test]
    fn com_o_daemon_fechando_a_lixeira_para_entre_uma_pasta_e_outra() {
        let root = tempfile::tempdir().unwrap();
        let trash = root.path().join(TRASH);
        for name in ["a", "b", "c"] {
            put(&trash.join(name).join("debug/app"), "x");
        }
        let asked = std::cell::Cell::new(0);
        empty_trash(root.path(), || asked.replace(asked.get() + 1) == 1).unwrap();
        assert_eq!(std::fs::read_dir(&trash).unwrap().count(), 2, "uma saiu e as outras esperam a subida seguinte");
        empty_trash(root.path(), || false).unwrap();
        assert!(!trash.exists());
    }

    #[tokio::test]
    async fn a_lixeira_esvazia_antes_da_tarefa_seguinte() {
        let w = World::new();
        let (_, first) = w.task("a", TaskStatus::Review, 9);
        let (_, second) = w.task("b", TaskStatus::Review, 9);
        let trash = w.dir.path().join("worktrees").join(TRASH);
        // Quem pergunta pela pasta é a conferência de cada tarefa.
        let other = Manager::build(Store::in_memory().unwrap(), HashMap::new(), w.dir.path().join("worktrees"), Default::default()).unwrap();
        for task in w.mgr.inner.store.tasks_with_open_worktree().unwrap() {
            other.inner.store.save_task(&task).unwrap();
        }
        let (seen, looked) = (std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)), trash.clone());
        let full = seen.clone();
        other.set_folder_watch(move |_| {
            full.fetch_add(usize::from(looked.exists()), std::sync::atomic::Ordering::SeqCst);
            false
        });
        assert_eq!(other.clean_builds(1, false).unwrap().tasks, 2);
        assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), 0, "nada do anterior estava na lixeira");
        assert!(!trash.exists() && !first.join("target").exists() && !second.join("target").exists());
    }

    #[test]
    fn a_opcao_nasce_em_sete_dias_e_so_aceita_os_prazos() {
        let w = World::new();
        assert_eq!(w.mgr.build_cleanup().unwrap().days, Some(7));
        for days in [Some(1), None] {
            assert_eq!(w.mgr.set_build_cleanup(BuildCleanup { days }).unwrap().days, days);
        }
        assert_eq!(w.mgr.apply_build_cleanup().unwrap(), None);
        for days in [0, 2, 90] {
            assert!(matches!(w.mgr.set_build_cleanup(BuildCleanup { days: Some(days) }), Err(ManagerError::Invalid(_))));
        }
        assert!(matches!(w.mgr.clean_builds(2, true), Err(ManagerError::Invalid(_))));
    }
}
