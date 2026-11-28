//! A conversa de uma tarefa: mensagens com opções (anexos, autonomia e modelo do turno), a fila de
//! mensagens que esperam o turno acabar, os anexos e o nome dado pelo usuário.
//!
//! Regras:
//! - **A fila é do daemon.** Uma mensagem enviada com a tarefa rodando entra em `Task.queue` (campo do
//!   usuário, gravado só por `Store::update_task`) e sai no fim de um turno **concluído**, uma por turno,
//!   na ordem ([`Manager::deliver_queued`], chamado pelo `Runner`). Turno que falha ou é cancelado
//!   segura a fila: o usuário decide (enviar outra mensagem, que destrava, ou tirar da fila).
//! - Conferir o estado e agir acontece sob `Inner.claims`, como no `send_message`.
//! - **Anexos** ficam em `<dados>/attachments/<tarefa>/`, com nome gerado pelo daemon (o nome do
//!   cliente nunca vira caminho), só imagens e até [`MAX_ATTACHMENT_BYTES`]. Apagar a tarefa apaga a pasta.
//!   Os da primeira mensagem, que chegam antes de a tarefa existir, esperam em `attachments/pending/` e
//!   passam para a pasta da tarefa no envio; os que ninguém usou somem depois de [`PENDING_TTL_HOURS`].
//! - Autonomia, modelo e esforço mudados numa mensagem ficam no `spec` e valem do turno em diante.
//!   Numa subtarefa a autonomia nunca passa da do pai (`Manager::delegate`).

use std::path::PathBuf;

use chrono::Utc;
use uuid::Uuid;

use crate::adapters::Turn;
use crate::model::{Attachment, Autonomy, BusMessage, QueuedMessage, Task, TaskStatus, WorktreeState};

use super::{Manager, ManagerError, Result};

/// Maior anexo aceito.
pub const MAX_ATTACHMENT_BYTES: usize = 10 << 20;
/// Mais anexos numa mensagem.
pub const MAX_ATTACHMENTS: usize = 8;
/// Mais mensagens na fila de uma tarefa.
pub const MAX_QUEUE: usize = 20;
/// Quanto um anexo guardado antes da tarefa espera o envio.
pub const PENDING_TTL_HOURS: u64 = 24;
/// Pasta dos anexos que ainda não têm tarefa (nunca colide com um id de tarefa).
const PENDING_DIR: &str = "pending";

/// Maior nome de tarefa.
pub const MAX_TITLE_CHARS: usize = 120;

/// Tipos de anexo aceitos e a extensão de cada um.
const ATTACHMENT_TYPES: &[(&str, &str)] =
    &[("image/png", "png"), ("image/jpeg", "jpg"), ("image/gif", "gif"), ("image/webp", "webp")];

/// O que acompanha uma mensagem do usuário, além do texto.
#[derive(Debug, Clone, Default)]
pub struct MessageOptions {
    /// Já guardados por [`Manager::save_attachment`].
    pub attachments: Vec<Attachment>,
    /// Nova autonomia, do turno em diante.
    pub autonomy: Option<Autonomy>,
    /// Novo modelo, do turno em diante (`Some("")` volta ao padrão da CLI).
    pub model: Option<String>,
    /// Novo esforço de raciocínio, do turno em diante (`Some("")` volta ao padrão do modelo).
    pub effort: Option<String>,
}

impl Manager {
    /// Troca a pasta dos anexos (a subida usa a pasta ao lado do banco; os testes, outra).
    pub fn set_attachments_dir(&self, dir: PathBuf) {
        *self.inner.attachments_dir.write().unwrap() = dir;
    }

    /// Pasta dos anexos de uma tarefa.
    pub fn attachments_dir(&self, task: Uuid) -> PathBuf {
        self.inner.attachments_dir.read().unwrap().join(task.to_string())
    }

    /// Guarda um anexo da tarefa e devolve a referência para mandar junto da mensagem.
    pub fn save_attachment(&self, task: Uuid, mime: &str, bytes: &[u8]) -> Result<Attachment> {
        self.get_task(task)?;
        write_attachment(&self.attachments_dir(task), mime, bytes)
    }

    /// Guarda um anexo para a primeira mensagem de uma tarefa que ainda vai ser enviada
    /// (`SubmitOptions::attachments`). Aproveita para apagar os que passaram do prazo sem uso.
    pub fn save_pending_attachment(&self, mime: &str, bytes: &[u8]) -> Result<Attachment> {
        let dir = self.pending_dir();
        drop_expired(&dir);
        write_attachment(&dir, mime, bytes)
    }

    fn pending_dir(&self) -> PathBuf {
        self.inner.attachments_dir.read().unwrap().join(PENDING_DIR)
    }

    /// Os anexos pendentes citados existem? Erro com o primeiro que falta.
    pub(super) fn check_pending_attachments(&self, names: &[String]) -> Result<()> {
        if names.len() > MAX_ATTACHMENTS {
            return Err(ManagerError::Invalid(format!("uma mensagem leva até {MAX_ATTACHMENTS} anexos")));
        }
        for name in names {
            attachment_mime(name)?;
            if !self.pending_dir().join(name).is_file() {
                return Err(ManagerError::Invalid(format!("anexo não encontrado: {name}")));
            }
        }
        Ok(())
    }

    /// Passa os anexos pendentes para a pasta da tarefa e devolve as referências.
    pub(super) fn claim_pending_attachments(&self, task: Uuid, names: &[String]) -> Result<Vec<Attachment>> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let dir = self.attachments_dir(task);
        std::fs::create_dir_all(&dir).map_err(anyhow::Error::from)?;
        names
            .iter()
            .map(|name| {
                let mime = attachment_mime(name)?;
                let path = dir.join(name);
                std::fs::rename(self.pending_dir().join(name), &path)
                    .map_err(|e| ManagerError::Invalid(format!("anexo não encontrado: {name} ({e})")))?;
                Ok(Attachment { name: name.clone(), path: path.display().to_string(), mime: mime.to_owned() })
            })
            .collect()
    }
}

/// Grava os bytes com nome gerado na pasta dada.
fn write_attachment(dir: &std::path::Path, mime: &str, bytes: &[u8]) -> Result<Attachment> {
    let Some((mime, ext)) = ATTACHMENT_TYPES.iter().find(|(m, _)| *m == mime) else {
        return Err(ManagerError::Invalid(format!("tipo de anexo não aceito: {mime} (só PNG, JPEG, GIF e WebP)")));
    };
    if bytes.is_empty() {
        return Err(ManagerError::Invalid("anexo vazio".into()));
    }
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(ManagerError::Invalid(format!(
            "o anexo passa de {} MB",
            MAX_ATTACHMENT_BYTES >> 20
        )));
    }
    std::fs::create_dir_all(dir).map_err(anyhow::Error::from)?;
    let name = format!("{}.{ext}", Uuid::new_v4().simple());
    let path = dir.join(&name);
    std::fs::write(&path, bytes).map_err(anyhow::Error::from)?;
    Ok(Attachment { name, path: path.display().to_string(), mime: (*mime).to_owned() })
}

/// Tipo de um anexo pelo nome. Só nomes que o daemon gerou (32 hexadecimais e a extensão, sem `/` nem `..`).
fn attachment_mime(name: &str) -> Result<&'static str> {
    let (stem, ext) = name.rsplit_once('.').ok_or_else(|| ManagerError::Invalid("anexo inválido".into()))?;
    ATTACHMENT_TYPES
        .iter()
        .find(|(_, e)| *e == ext)
        .map(|(m, _)| *m)
        .filter(|_| stem.len() == 32 && stem.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| ManagerError::Invalid("anexo inválido".into()))
}

/// Apaga os anexos pendentes mais velhos que [`PENDING_TTL_HOURS`].
fn drop_expired(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let ttl = std::time::Duration::from_secs(PENDING_TTL_HOURS * 3600);
    for entry in entries.flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age > ttl);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

impl Manager {
    /// Caminho e tipo de um anexo da tarefa, pelo nome. Só nomes que o daemon gerou (sem `/` nem `..`).
    pub fn attachment_file(&self, task: Uuid, name: &str) -> Result<(PathBuf, &'static str)> {
        let mime = attachment_mime(name)?;
        let path = self.attachments_dir(task).join(name);
        if !path.is_file() {
            return Err(ManagerError::Invalid("anexo não encontrado".into()));
        }
        Ok((path, mime))
    }

    /// Os anexos da tarefa pelos nomes que o cliente recebeu ao guardá-los. O cliente nunca manda
    /// caminho: só o que está na pasta de anexos desta tarefa chega à CLI.
    pub fn resolve_attachments(&self, task: Uuid, names: &[String]) -> Result<Vec<Attachment>> {
        names
            .iter()
            .map(|name| {
                let (path, mime) = self.attachment_file(task, name)?;
                Ok(Attachment { name: name.clone(), path: path.display().to_string(), mime: mime.to_owned() })
            })
            .collect()
    }

    /// Apaga os anexos de uma tarefa (ela foi apagada).
    pub(super) fn drop_attachments(&self, task: Uuid) {
        let dir = self.attachments_dir(task);
        if dir.exists()
            && let Err(e) = std::fs::remove_dir_all(&dir)
        {
            tracing::warn!(task = %task, "não deu para apagar os anexos: {e}");
        }
    }

    /// Continua a conversa com as opções do turno (anexos, autonomia e modelo).
    pub fn send_message_with(&self, id: Uuid, text: String, options: MessageOptions) -> Result<Task> {
        let _claim = self.inner.claims.lock(id);
        self.send_locked(id, text, options)
    }

    /// [`Manager::send_message_with`] já com `claims` seguro.
    pub(super) fn send_locked(&self, id: Uuid, text: String, options: MessageOptions) -> Result<Task> {
        validate_message(&text, &options.attachments)?;
        let mut task = self.get_task(id)?;
        if !task.status.is_terminal() || self.inner.running.lock().unwrap().contains_key(&id) {
            return Err(ManagerError::Busy(id));
        }
        if task.worktree.as_ref().is_some_and(|w| w.state != WorktreeState::Active) {
            return Err(ManagerError::Invalid(
                "a worktree desta tarefa já foi encerrada; reenvie como uma tarefa nova".into(),
            ));
        }
        let session = task.session_id.clone().ok_or_else(|| {
            ManagerError::Invalid("a tarefa não registrou sessão; não há como continuar".into())
        })?;
        if let Some(autonomy) = options.autonomy {
            if let Some(parent) = task.parent_id.and_then(|p| self.inner.store.get_task(p).ok().flatten())
                && autonomy > parent.spec.autonomy
            {
                return Err(ManagerError::Invalid(
                    "a autonomia de uma subtarefa não passa da de quem a delegou".into(),
                ));
            }
            task.spec.autonomy = autonomy;
        }
        if let Some(model) = options.model {
            let model = model.trim();
            task.spec.model = (!model.is_empty()).then(|| model.to_owned());
        }
        if let Some(effort) = options.effort {
            let effort = effort.trim();
            if !effort.is_empty() && !crate::model::valid_effort(effort) {
                return Err(ManagerError::Invalid(format!("esforço inválido: {effort}")));
            }
            task.spec.effort = (!effort.is_empty()).then(|| effort.to_owned());
        }
        let program = self.program_for(task.spec.agent)?;
        if let Some(max) = task.spec.max_cost_usd.filter(|max| task.consumed_usd() >= *max) {
            return Err(ManagerError::Invalid(format!(
                "a tarefa já atingiu o teto de custo de US$ {max:.2}"
            )));
        }

        task.status = TaskStatus::Queued;
        task.finished_at = None;
        task.exit_code = None;
        task.summary = None;
        task.interrupted = false;
        task.turns += 1;
        let seq = self.inner.store.last_seq(id)?;
        let turn = Turn {
            prompt: text,
            resume: Some(session),
            orchestration: None,
            budget_usd: None,
            attachments: options.attachments,
        };
        Ok(self.start(task, program, turn, seq)?)
    }

    /// Mensagem do usuário que espera a vez: com a tarefa parada vai na hora (como
    /// [`Manager::send_message_with`]); rodando, entra na fila e sai no fim do turno.
    pub fn queue_message(&self, id: Uuid, text: String, attachments: Vec<Attachment>) -> Result<Task> {
        validate_message(&text, &attachments)?;
        let _claim = self.inner.claims.lock(id);
        let task = self.get_task(id)?;
        let busy = !task.status.is_terminal() || self.inner.running.lock().unwrap().contains_key(&id);
        if !busy && task.queue.is_empty() {
            return self.send_locked(id, text, MessageOptions { attachments, ..Default::default() });
        }
        let item = QueuedMessage { id: Uuid::new_v4(), text, attachments, created_at: Utc::now() };
        let (task, _) = self
            .inner
            .store
            .update_task(id, |task| {
                if task.queue.len() >= MAX_QUEUE {
                    return false;
                }
                task.queue.push(item.clone());
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        if !task.queue.iter().any(|q| q.id == item.id) {
            return Err(ManagerError::Invalid(format!("a fila já tem {MAX_QUEUE} mensagens")));
        }
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    /// Tira uma mensagem da fila (ela não é enviada).
    pub fn unqueue_message(&self, id: Uuid, item: Uuid) -> Result<Task> {
        let _claim = self.inner.claims.lock(id);
        let (task, changed) = self
            .inner
            .store
            .update_task(id, |task| {
                let before = task.queue.len();
                task.queue.retain(|q| q.id != item);
                task.queue.len() != before
            })?
            .ok_or(ManagerError::NotFound(id))?;
        if !changed {
            return Err(ManagerError::Invalid("a mensagem não está mais na fila".into()));
        }
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    /// Fim de um turno: se ele concluiu e há fila, manda a primeira mensagem.
    pub(super) fn deliver_queued(&self, id: Uuid) {
        if self.stopping() {
            return;
        }
        let _claim = self.inner.claims.lock(id);
        let Ok(task) = self.get_task(id) else { return };
        let Some(next) = task.queue.first().cloned() else { return };
        if task.status != TaskStatus::Completed || self.inner.running.lock().unwrap().contains_key(&id) {
            return;
        }
        match self.send_locked(id, next.text.clone(), MessageOptions { attachments: next.attachments.clone(), ..Default::default() }) {
            Ok(_) => {
                match self.inner.store.update_task(id, |task| {
                    let before = task.queue.len();
                    task.queue.retain(|q| q.id != next.id);
                    task.queue.len() != before
                }) {
                    Ok(Some((task, true))) => self.publish(BusMessage::TaskUpdated(task)),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(task = %id, "não deu para tirar a mensagem da fila: {e:#}"),
                }
            }
            Err(e) => tracing::warn!(task = %id, "a mensagem da fila não foi enviada: {e}"),
        }
    }

    /// Dá um nome à tarefa (`None` ou vazio volta a usar a primeira linha do pedido).
    pub fn rename_task(&self, id: Uuid, title: Option<String>) -> Result<Task> {
        let title = title.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
        if title.as_ref().is_some_and(|t| t.chars().count() > MAX_TITLE_CHARS) {
            return Err(ManagerError::Invalid(format!("o nome passa de {MAX_TITLE_CHARS} caracteres")));
        }
        let (task, changed) = self
            .inner
            .store
            .update_task(id, |task| {
                let changed = task.title != title;
                task.title = title.clone();
                changed
            })?
            .ok_or(ManagerError::NotFound(id))?;
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        Ok(task)
    }
}

fn validate_message(text: &str, attachments: &[Attachment]) -> Result<()> {
    if text.trim().is_empty() && attachments.is_empty() {
        return Err(ManagerError::Invalid("a mensagem não pode ser vazia".into()));
    }
    if attachments.len() > MAX_ATTACHMENTS {
        return Err(ManagerError::Invalid(format!("uma mensagem leva até {MAX_ATTACHMENTS} anexos")));
    }
    Ok(())
}
