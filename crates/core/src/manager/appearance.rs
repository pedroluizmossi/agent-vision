//! O arquivo do estilo próprio do app ([`crate::appearance`], ADR 0067).
//!
//! Regras:
//! - O gravado fica em `<dados>/ui/custom.css`, e o usuário pode editar à mão: **toda leitura confere de novo**, e um
//!   arquivo recusado vale como vazio, com o motivo.
//! - **Só o usuário grava** (rotas do token mestre). A prévia do assistente fica em memória, uma por vez, e a resposta
//!   diz qual estava na tela: ninguém mantém um estilo que não viu.
//! - Antes de gravar, o que havia vai para `<dados>/ui/history`, até [`MAX_HISTORY`] versões.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use uuid::Uuid;

use super::{Manager, ManagerError, Result};
use crate::appearance::{Appearance, AppearanceDraft, MAX_CSS_BYTES, MAX_SUMMARY_CHARS, check};
use crate::model::BusMessage;

const MAX_HISTORY: usize = 20;

pub(super) struct State(Mutex<Inner>);

struct Inner {
    dir: PathBuf,
    draft: Option<AppearanceDraft>,
    /// Do arquivo na última olhada: a mudança por fora avisa o app.
    seen: Option<SystemTime>,
}

impl State {
    pub(super) fn new(dir: PathBuf) -> Self {
        Self(Mutex::new(Inner { dir, draft: None, seen: None }))
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

fn io(e: std::io::Error) -> ManagerError {
    ManagerError::Internal(e.into())
}

impl Inner {
    fn file(&self) -> PathBuf {
        self.dir.join("custom.css")
    }

    /// As versões guardadas, da mais antiga para a mais nova (o nome é um número crescente).
    fn history(&self) -> Vec<PathBuf> {
        let mut found: Vec<(u64, PathBuf)> = std::fs::read_dir(self.dir.join("history"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| Some((entry.path().file_stem()?.to_str()?.parse().ok()?, entry.path())))
            .collect();
        found.sort();
        found.into_iter().map(|(_, path)| path).collect()
    }

    fn raw(&self) -> std::result::Result<String, String> {
        read(&self.file())
    }

    fn view(&self) -> Appearance {
        let (css, problem) = match self.raw() {
            Ok(css) => (css, None),
            Err(problem) => (String::new(), Some(problem)),
        };
        Appearance { css, problem, file: self.file().display().to_string(), can_undo: !self.history().is_empty(), draft: self.draft.clone() }
    }

    fn write(&mut self, css: &str) -> Result<()> {
        std::fs::create_dir_all(&self.dir).map_err(io)?;
        let part = self.dir.join("custom.css.part");
        std::fs::write(&part, css).map_err(io)?;
        std::fs::rename(&part, self.file()).map_err(io)?;
        self.seen = modified(&self.file());
        Ok(())
    }

    fn save(&mut self, css: &str) -> Result<()> {
        check(css).map_err(ManagerError::Invalid)?;
        // Os bytes de antes, mesmo que recusados: podem ser uma edição à mão pela metade.
        let before = std::fs::read(self.file()).unwrap_or_default();
        if before == css.as_bytes() {
            return Ok(());
        }
        let history = self.history();
        let next = history.last().and_then(|p| p.file_stem()?.to_str()?.parse::<u64>().ok()).unwrap_or(0) + 1;
        let dir = self.dir.join("history");
        std::fs::create_dir_all(&dir).map_err(io)?;
        std::fs::write(dir.join(format!("{next}.css")), before).map_err(io)?;
        for old in history.iter().take((history.len() + 1).saturating_sub(MAX_HISTORY)) {
            let _ = std::fs::remove_file(old);
        }
        self.write(css)
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

fn read(path: &Path) -> std::result::Result<String, String> {
    match std::fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(e.to_string()),
        Ok(meta) if meta.len() > MAX_CSS_BYTES as u64 => return Err(format!("o arquivo passa de {} KiB", MAX_CSS_BYTES / 1024)),
        Ok(_) => {}
    }
    let css = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    check(&css).map(|()| css)
}

impl Manager {
    /// Troca a pasta do estilo (a subida usa `ui`, ao lado do banco; os testes, outra).
    pub fn set_appearance_dir(&self, dir: PathBuf) {
        let mut state = self.inner.appearance.lock();
        state.dir = dir;
        state.seen = modified(&state.file());
    }

    pub fn appearance(&self) -> Appearance {
        self.inner.appearance.lock().view()
    }

    /// O arquivo mudou por fora desde a última olhada? Avisa o app.
    pub fn poll_appearance(&self) {
        let mut state = self.inner.appearance.lock();
        let now = modified(&state.file());
        if now != state.seen {
            state.seen = now;
            drop(state);
            self.publish(BusMessage::AppearanceChanged);
        }
    }

    fn change_appearance(&self, change: impl FnOnce(&mut Inner) -> Result<()>) -> Result<Appearance> {
        let mut state = self.inner.appearance.lock();
        change(&mut state)?;
        let view = state.view();
        drop(state);
        self.publish(BusMessage::AppearanceChanged);
        Ok(view)
    }

    /// Grava o CSS do usuário; vazio tira o estilo.
    pub fn save_appearance(&self, css: &str) -> Result<Appearance> {
        self.change_appearance(|state| state.save(css))
    }

    /// Volta à versão anterior.
    pub fn undo_appearance(&self) -> Result<Appearance> {
        self.change_appearance(|state| {
            let last = state.history().pop().ok_or_else(|| ManagerError::Invalid("não há versão anterior".into()))?;
            let css = std::fs::read_to_string(&last).map_err(io)?;
            state.write(&css)?;
            std::fs::remove_file(last).map_err(io)
        })
    }

    /// Mostra uma prévia no app, no lugar da que houver.
    pub(super) fn preview_appearance(&self, task_id: Uuid, css: &str, summary: &str) -> Result<()> {
        check(css).map_err(ManagerError::Invalid)?;
        let summary = crate::assistant::clip(summary, MAX_SUMMARY_CHARS);
        self.change_appearance(|state| {
            state.draft = Some(AppearanceDraft { id: Uuid::new_v4(), css: css.to_owned(), summary, task_id });
            Ok(())
        })?;
        Ok(())
    }

    /// A resposta do usuário à prévia `id`: manter grava, desfazer volta ao que estava.
    pub fn answer_appearance(&self, id: Uuid, keep: bool) -> Result<Appearance> {
        self.change_appearance(|state| {
            let draft = state
                .draft
                .take_if(|draft| draft.id == id)
                .ok_or_else(|| ManagerError::Invalid("essa prévia já foi respondida ou trocada por outra".into()))?;
            if keep { state.save(&draft.css) } else { Ok(()) }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn manager() -> (Manager, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let mgr = Manager::with_binaries(Store::in_memory().unwrap(), Default::default()).unwrap();
        mgr.set_appearance_dir(dir.path().join("ui"));
        (mgr, dir)
    }

    #[test]
    fn a_previa_so_vira_arquivo_quando_o_usuario_mantem() {
        let (mgr, dir) = manager();
        let file = dir.path().join("ui/custom.css");
        mgr.preview_appearance(Uuid::new_v4(), "a { color: red }", "links vermelhos").unwrap();
        assert!(!file.exists());
        let first = mgr.appearance().draft.unwrap();
        mgr.preview_appearance(Uuid::new_v4(), "a { color: blue }", "links azuis").unwrap();
        // A resposta à prévia que já saiu da tela não vale para a nova.
        assert!(mgr.answer_appearance(first.id, true).is_err());
        let second = mgr.appearance().draft.unwrap();
        let kept = mgr.answer_appearance(second.id, true).unwrap();
        assert_eq!((kept.css.as_str(), kept.draft), ("a { color: blue }", None));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "a { color: blue }");

        mgr.preview_appearance(Uuid::new_v4(), "b {}", "x").unwrap();
        let draft = mgr.appearance().draft.unwrap();
        assert_eq!(mgr.answer_appearance(draft.id, false).unwrap().css, "a { color: blue }");
        assert!(mgr.preview_appearance(Uuid::new_v4(), "@import 'x';", "x").is_err());
    }

    #[test]
    fn desfazer_volta_uma_versao_por_vez_e_o_historico_tem_teto() {
        let (mgr, _dir) = manager();
        assert!(!mgr.appearance().can_undo);
        for n in 0..MAX_HISTORY + 5 {
            mgr.save_appearance(&format!("a {{ order: {n} }}")).unwrap();
        }
        let last = MAX_HISTORY + 4;
        assert_eq!(mgr.undo_appearance().unwrap().css, format!("a {{ order: {} }}", last - 1));
        for _ in 0..MAX_HISTORY - 1 {
            mgr.undo_appearance().unwrap();
        }
        assert!(mgr.undo_appearance().is_err());
    }

    #[test]
    fn edicao_a_mao_avisa_o_app_e_a_proibida_nao_vale() {
        let (mgr, dir) = manager();
        mgr.save_appearance("a {}").unwrap();
        let mut bus = mgr.subscribe();
        mgr.poll_appearance();
        assert!(bus.try_recv().is_err());
        let file = dir.path().join("ui/custom.css");
        std::fs::write(&file, "a { background: url(https://x.test) }").unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(SystemTime::now() + std::time::Duration::from_secs(5)).unwrap();
        mgr.poll_appearance();
        assert!(matches!(bus.try_recv(), Ok(BusMessage::AppearanceChanged)));
        let view = mgr.appearance();
        assert_eq!(view.css, "");
        assert!(view.problem.unwrap().contains("url"));
    }
}
