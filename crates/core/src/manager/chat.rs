//! A conversa de uma tarefa: mensagens com opções (anexos, autonomia e modelo do turno), a fila de
//! mensagens que esperam o turno acabar, os anexos e o nome dado pelo usuário.
//!
//! Regras:
//! - **A fila é do daemon.** Uma mensagem enviada com a tarefa rodando entra em `Task.queue` (campo do
//!   usuário, gravado só por `Store::update_task`) e sai no fim de um turno que acabou **bem**, uma por turno,
//!   na ordem ([`Manager::deliver_queued`], chamado pelo `Runner`). Turno que falha ou é cancelado
//!   segura a fila: o usuário decide (enviar outra mensagem, que destrava, ou tirar da fila). Na sessão viva do
//!   Claude Code (ADR 0028) a mensagem vai pelo stdin do mesmo processo; e, com um comando em segundo plano vivo
//!   depois de um `result` que acabou bem, já vai dentro do turno em andamento (`Runner::pull_queue`), sem
//!   somar em `turns`.
//! - Conferir o estado e agir acontece sob `Inner.claims`, como no `send_message`.
//! - **Anexos** ficam em `<dados>/attachments/<tarefa>/`, até [`MAX_ATTACHMENT_BYTES`]: qualquer arquivo não
//!   vazio. O nome é `<32 hex>-<nome do cliente limpo>` ([`safe_file_name`]): o original vira só letras, números,
//!   `.`, `_` e `-`, nunca um caminho. **O tipo sai do conteúdo ([`kind_of`]), no envio e em toda leitura**, nunca só
//!   do nome nem do que o cliente diz: imagem e PDF pela assinatura (um JPEG com nome `.png` é JPEG), SVG só com a
//!   extensão dele, texto por ser UTF-8 sem byte nulo. O resto, inclusive um `.png` que não é imagem, é
//!   [`BINARY_MIME`], que o daemon só serve para baixar e nenhuma CLI recebe como imagem. Apagar a tarefa apaga a pasta.
//!   Os da primeira mensagem, que chegam antes de a tarefa existir, esperam em `attachments/pending/` e
//!   passam para a pasta da tarefa no envio; os que ninguém usou somem depois de [`PENDING_TTL_HOURS`].
//!   A lista deles fica em `first-message.json` na pasta da tarefa: a agendada que o daemon religa, o
//!   reenvio e a repetição diária levam os mesmos arquivos (as tarefas novas, cópias).
//! - **Imagens de ferramenta** (`EventKind::ToolResult.images`, ADR 0029) vão para a mesma pasta, gravadas pelo
//!   `Runner` antes do evento ir ao banco ([`Manager::keep_tool_images`]): nome `<32 hex do SHA-256>-ferramenta.<ext>`,
//!   tipo pela assinatura dos bytes, até [`MAX_ATTACHMENT_BYTES`]. O banco e o app só veem o nome, e o app as busca
//!   pela mesma rota dos anexos.
//! - **De quem é o pedido** ([`Task::asked_by_user`], ADR 0082): cada turno guarda se o usuário o abriu, e o padrão é não. A
//!   mensagem de fora que entra num turno do usuário tira a marca antes de o modelo a ler; a do usuário que entra num turno de
//!   fora não a põe, porque o que veio antes continua ali.
//! - Autonomia, modelo e esforço mudados numa mensagem ficam no `spec` e valem do turno em diante. Na fila vai só o
//!   esforço (`QueuedMessage::effort`), que vale quando a mensagem sai.
//!   Numa subtarefa a autonomia nunca passa da do pai (`Manager::delegate`).

use std::path::PathBuf;

use chrono::Utc;
use uuid::Uuid;

use crate::adapters::Turn;
use crate::model::{Attachment, Autonomy, BusMessage, DeliveryReason, EventKind, MessageAuthor, QueuedMessage, SettingChange, Task, TaskEvent, TaskSpec, TaskStatus, TurnSetting, WorktreeState};

use super::{Manager, ManagerError, Result};
use crate::questions::{AgentQuestion, QuestionState};
use crate::store::deliveries::TurnStart;
use crate::store::remote_inbox::{InboxAction, refused_turn};
use crate::store::off_runtime;

/// Maior anexo aceito.
pub const MAX_ATTACHMENT_BYTES: usize = 10 << 20;
/// Mais anexos numa mensagem.
pub const MAX_ATTACHMENTS: usize = 8;
/// Mais mensagens na fila de uma tarefa.
pub const MAX_QUEUE: usize = 20;
/// Quantas mensagens de antes a sessão nova recebe ([`Manager::unread_requests`]).
const UNREAD_MESSAGES: usize = 12;
/// O teto de cada uma, em caracteres.
const UNREAD_MAX_CHARS: usize = 20_000;
/// Quanto um anexo guardado antes da tarefa espera o envio.
pub const PENDING_TTL_HOURS: u64 = 24;
/// Quanto o pedido de segundo plano espera a CLI registrar o comando que acabou de começar.
const BACKGROUND_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
/// Pasta dos anexos que ainda não têm tarefa (nunca colide com um id de tarefa).
const PENDING_DIR: &str = "pending";
/// Lista dos anexos da primeira mensagem, na pasta da tarefa (nunca colide com um anexo, que começa com 32 hex).
const FIRST_MESSAGE_FILE: &str = "first-message.json";

/// Maior nome de tarefa.
pub const MAX_TITLE_CHARS: usize = 120;

/// Extensões de imagem aceitas e o tipo de cada uma. Anexo e imagem de ferramenta nascem na máquina: SVG vale
/// ([`crate::images`]).
const IMAGE_TYPES: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("svg", "image/svg+xml"),
];
/// Tipo de um anexo de texto (o daemon serve como texto puro, nunca como HTML ou script).
const TEXT_MIME: &str = "text/plain; charset=utf-8";
/// Tipo de um anexo que não é imagem, PDF nem texto UTF-8: sem prévia, só para baixar.
pub const BINARY_MIME: &str = "application/octet-stream";
/// Extensões de texto que um navegador executa ou interpreta: a assinatura de PDF não muda o tipo delas.
const ACTIVE_TEXT: &[&str] = &["svg", "html", "htm", "xhtml", "xml", "js", "mjs"];
/// Maior nome de arquivo guardado, sem o prefixo.
const MAX_FILE_NAME: usize = 80;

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
    /// Com um turno em andamento, entra nele em vez de esperar o fim (ADR 0073).
    pub enter_turn: bool,
    /// O que o daemon junta depois do texto, à vista na conversa: o resultado dos comandos que o usuário executou (ADR 0068).
    pub note: Option<String>,
    /// O usuário a escreveu, com o token mestre ([`Task::asked_by_user`]). O padrão é não.
    pub from_user: bool,
    /// A tarefa que delegou esta e a mandou ([`QueuedMessage::from`]).
    pub from: Option<Uuid>,
    /// Quem a escreveu, se não foi o usuário. Não muda de quem é o pedido nem o que ela faz ([`MessageAuthor`]).
    pub author: Option<MessageAuthor>,
    /// A ação de um central que a mensagem cumpre, gravada junto com ela (ADR 0126).
    pub action: Option<InboxAction>,
    /// Veio do central ([`QueuedMessage::remote`]). A que cumpre uma `action` veio.
    pub remote: bool,
    /// A pergunta que ela responde, fechada junto com ela.
    pub closes: Option<crate::questions::Closing>,
}

impl MessageOptions {
    /// `text` com a nota, que sai das opções.
    pub(super) fn with_note(&mut self, text: String) -> String {
        match self.note.take() {
            Some(note) if text.trim().is_empty() => note,
            Some(note) => format!("{}\n\n{note}", text.trim_end()),
            None => text,
        }
    }
}

impl From<&QueuedMessage> for MessageOptions {
    fn from(item: &QueuedMessage) -> Self {
        Self { attachments: item.attachments.clone(), effort: item.effort.clone(), from_user: item.from_user, from: item.from, author: item.author.clone(), remote: item.remote, ..Self::default() }
    }
}

/// O esforço pedido, limpo. `Some("")`: o padrão do modelo.
fn clean_effort(effort: Option<String>) -> Result<Option<String>> {
    let Some(effort) = effort.map(|e| e.trim().to_owned()) else { return Ok(None) };
    if !effort.is_empty() && !crate::model::valid_effort(&effort) {
        return Err(ManagerError::Invalid(format!("esforço inválido: {effort}")));
    }
    Ok(Some(effort))
}

/// Quem abre o turno.
pub(super) enum TurnOrigin {
    User,
    Coordination(Vec<Uuid>),
    /// A tarefa mãe, por `send`: recebe o resultado.
    Invoked(Uuid),
    Recovery(Uuid, String),
    /// Uma sessão do terminal, por `send`.
    Terminal,
    /// O daemon, com o resultado, os avisos e os achados de subtarefas.
    Deliveries(Vec<crate::model::DeliveryItem>, Vec<crate::model::DeliveryNote>),
    /// O daemon, para o agent corrigir um painel (`manager/panels.rs`).
    Panel(crate::panels::Refused),
    /// O daemon, com o que aconteceu no que a conversa acompanhava (`manager/watches.rs`).
    Watches(Vec<crate::model::WatchItem>),
}

/// O que muda para a CLI entre o turno anterior e este.
fn setting_changes(before: &TaskSpec, now: &TaskSpec) -> Vec<SettingChange> {
    let autonomy = |spec: &TaskSpec| Some(spec.autonomy.as_str().to_owned());
    [
        (TurnSetting::Model, before.model.clone(), now.model.clone()),
        (TurnSetting::Effort, before.effort.clone(), now.effort.clone()),
        (TurnSetting::Autonomy, autonomy(before), autonomy(now)),
    ]
    .into_iter()
    .filter(|(_, from, to)| from != to)
    .map(|(setting, from, to)| SettingChange { setting, from, to })
    .collect()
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

    /// Guarda um anexo da tarefa e devolve a referência para mandar junto da mensagem. `name` é o
    /// nome do arquivo no cliente (só vira parte do nome guardado, limpo); `mime`, o tipo que ele diz.
    pub fn save_attachment(&self, task: Uuid, name: Option<&str>, mime: &str, bytes: &[u8]) -> Result<Attachment> {
        self.get_task(task)?;
        write_attachment(&self.attachments_dir(task), name, mime, bytes)
    }

    /// Guarda um anexo para a primeira mensagem de uma tarefa que ainda vai ser enviada
    /// (`SubmitOptions::attachments`). Aproveita para apagar os que passaram do prazo sem uso.
    pub fn save_pending_attachment(&self, name: Option<&str>, mime: &str, bytes: &[u8]) -> Result<Attachment> {
        let dir = self.pending_dir();
        drop_expired(&dir);
        write_attachment(&dir, name, mime, bytes)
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
            stored_file(name)?;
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
        // O turno só existe em memória: a lista guardada refaz a primeira mensagem de uma agendada depois
        // de reiniciar o daemon, e a dos reenvios. Fica antes dos arquivos, que sem ela se perderiam.
        let list = serde_json::to_vec(names).map_err(anyhow::Error::from)?;
        std::fs::write(dir.join(FIRST_MESSAGE_FILE), list).map_err(anyhow::Error::from)?;
        names
            .iter()
            .map(|name| {
                stored_file(name)?;
                std::fs::rename(self.pending_dir().join(name), dir.join(name))
                    .map_err(|e| ManagerError::Invalid(format!("anexo não encontrado: {name} ({e})")))?;
                let (path, mime) = self.attachment_file(task, name)?;
                Ok(Attachment { name: name.clone(), path: path.display().to_string(), mime: mime.to_owned() })
            })
            .collect()
    }

    /// Os anexos da primeira mensagem da tarefa que ainda estão na pasta dela.
    pub(super) fn first_attachments(&self, task: Uuid) -> Vec<Attachment> {
        let Ok(list) = std::fs::read(self.attachments_dir(task).join(FIRST_MESSAGE_FILE)) else { return Vec::new() };
        let names: Vec<String> = serde_json::from_slice(&list).unwrap_or_default();
        names
            .iter()
            .filter_map(|name| {
                self.resolve_attachments(task, std::slice::from_ref(name))
                    .inspect_err(|e| tracing::warn!(%task, "anexo da primeira mensagem perdido: {e}"))
                    .ok()
            })
            .flatten()
            .collect()
    }

    /// Copia os anexos da primeira mensagem como pendentes, com nomes novos, para outra tarefa com o
    /// mesmo pedido (reenvio, repetição diária).
    pub(super) fn copy_first_attachments(&self, task: Uuid) -> Result<Vec<String>> {
        self.first_attachments(task)
            .iter()
            .map(|a| {
                let bytes = std::fs::read(&a.path).map_err(anyhow::Error::from)?;
                // O nome guardado é `<32 hex>-<nome>` ou `<32 hex>.<extensão>`.
                let name = a.name.get(33..).filter(|_| a.name.as_bytes().get(32) == Some(&b'-'));
                Ok(self.save_pending_attachment(name, &a.mime, &bytes)?.name)
            })
            .collect()
    }
}

/// Grava os bytes na pasta dada, com o prefixo aleatório e o nome do cliente limpo. O tipo vem de [`kind_of`].
fn write_attachment(dir: &std::path::Path, name: Option<&str>, mime: &str, bytes: &[u8]) -> Result<Attachment> {
    if bytes.is_empty() {
        return Err(ManagerError::Invalid("anexo vazio".into()));
    }
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(ManagerError::Invalid(format!("o anexo passa de {} MB", MAX_ATTACHMENT_BYTES >> 20)));
    }
    let file = safe_file_name(name, missing_ext(mime, bytes));
    let kind = kind_of(&file, bytes);
    std::fs::create_dir_all(dir).map_err(anyhow::Error::from)?;
    let name = format!("{}-{file}", Uuid::new_v4().simple());
    let path = dir.join(&name);
    std::fs::write(&path, bytes).map_err(anyhow::Error::from)?;
    Ok(Attachment { name, path: path.display().to_string(), mime: kind.to_owned() })
}

/// Nome do arquivo de uma imagem de ferramenta: os primeiros 32 hexadecimais do SHA-256 do conteúdo (a mesma
/// imagem na mesma tarefa vira um arquivo só) e a extensão do tipo.
fn tool_image_file(bytes: &[u8], mime: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash: String = Sha256::digest(bytes).iter().take(16).map(|b| format!("{b:02x}")).collect();
    let ext = IMAGE_TYPES.iter().find(|(_, m)| *m == mime).map_or("png", |(e, _)| *e);
    format!("{hash}-ferramenta.{ext}")
}

/// A extensão de um arquivo que chegou sem uma: a da imagem que os bytes mostram, a do tipo que o cliente diz
/// (imagem ou PDF), `txt` para texto e `bin` para o resto.
fn missing_ext(mime: &str, bytes: &[u8]) -> &'static str {
    let mime = crate::images::mime(bytes, crate::images::Svg::Accept).unwrap_or(mime);
    match IMAGE_TYPES.iter().find(|(_, m)| *m == mime) {
        Some((ext, _)) => ext,
        None if mime == "application/pdf" => "pdf",
        None if is_text(bytes) => "txt",
        None => "bin",
    }
}

/// O nome do cliente reduzido a letras e números ASCII, `.`, `_` e `-`, sem pasta, até
/// [`MAX_FILE_NAME`] caracteres e sempre com extensão (`missing`, se faltar). Sem nome, `arquivo`.
pub fn safe_file_name(name: Option<&str>, missing: &str) -> String {
    let base = name.unwrap_or_default().rsplit(['/', '\\']).next().unwrap_or_default();
    // A extensão sai antes da limpeza: um nome só com letras de fora do ASCII some inteiro, e ela viraria o nome.
    let (base, kept) = match base.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && (1..=10).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            (stem, Some(ext.to_ascii_lowercase()))
        }
        _ => (base, None),
    };
    let mut clean: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '-' })
        .collect();
    // `..` seguido é recusado depois na leitura do anexo ([`stored_file`]): vira um `.` só.
    while clean.contains("..") {
        clean = clean.replace("..", ".");
    }
    clean = clean.trim_matches(|c| c == '.' || c == '-').to_owned();
    if clean.is_empty() {
        clean = "arquivo".into();
    }
    let (stem, ext) = if let Some(ext) = kept {
        (clean, ext)
    } else {
        match clean.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() && ext.len() <= 10 => (stem.to_owned(), ext.to_ascii_lowercase()),
            _ => (clean, missing.to_owned()),
        }
    };
    let room = MAX_FILE_NAME.saturating_sub(ext.len() + 1).max(1);
    let stem: String = stem.chars().take(room).collect();
    // O corte pode parar num `.`, que com o da extensão viraria `..`.
    let stem = match stem.trim_end_matches('.') {
        "" => "arquivo",
        stem => stem,
    };
    format!("{stem}.{ext}")
}

/// Texto que o app mostra e o agent lê direto: UTF-8 sem byte nulo.
fn is_text(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok() && !bytes.contains(&0)
}

/// Tipo de um arquivo pelo conteúdo. A imagem vale pela assinatura, seja qual for a extensão, como na imagem que o
/// agent cita (`file-image`); o PDF também, menos com extensão de [`ACTIVE_TEXT`]. SVG é texto que pode levar script:
/// só com a extensão dele. O que tem nome de imagem ou PDF e outro conteúdo é [`BINARY_MIME`]: um HTML com nome de
/// imagem nunca sai com o tipo dela.
fn kind_of(file: &str, bytes: &[u8]) -> &'static str {
    use crate::images::{Svg, mime};
    let ext = file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let svg = if ext == "svg" { Svg::Accept } else { Svg::Refuse };
    if let Some(image) = mime(bytes, svg) {
        return image;
    }
    if bytes.starts_with(b"%PDF") && !ACTIVE_TEXT.contains(&ext.as_str()) {
        return "application/pdf";
    }
    let claims_other = ext == "pdf" || IMAGE_TYPES.iter().any(|(e, _)| *e == ext);
    if !claims_other && is_text(bytes) { TEXT_MIME } else { BINARY_MIME }
}

/// O nome do arquivo num nome guardado, sem o prefixo (`.png` nos anexos de antes dos nomes). Só nomes que o daemon
/// gerou: 32 hexadecimais e, depois, `-` e um nome limpo ([`safe_file_name`]) ou `.` e a extensão, sem `/` nem `\\`.
fn stored_file(name: &str) -> Result<&str> {
    let invalid = || ManagerError::Invalid("anexo inválido".into());
    let (prefix, rest) = name.split_at_checked(32).ok_or_else(invalid)?;
    let file = rest.strip_prefix('-').or_else(|| rest.strip_prefix('.')).ok_or_else(invalid)?;
    let safe = prefix.bytes().all(|b| b.is_ascii_hexdigit())
        && !file.is_empty()
        && file.len() <= MAX_FILE_NAME
        && !file.starts_with('.')
        && !file.contains("..")
        && file.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if !safe {
        return Err(invalid());
    }
    // No formato antigo o resto é só a extensão (`<hex>.png`).
    Ok(if rest.starts_with('.') { rest } else { file })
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
    /// Caminho e tipo de um anexo da tarefa, pelo nome. Lê o arquivo, porque o tipo depende do conteúdo.
    pub fn attachment_file(&self, task: Uuid, name: &str) -> Result<(PathBuf, &'static str)> {
        let (_, mime) = self.read_attachment(task, name)?;
        Ok((self.attachments_dir(task).join(name), mime))
    }

    /// Conteúdo e tipo de um anexo da tarefa, pelo nome. Só nomes que o daemon gerou (sem `/` nem `..`).
    pub fn read_attachment(&self, task: Uuid, name: &str) -> Result<(Vec<u8>, &'static str)> {
        let file = stored_file(name)?;
        let path = self.attachments_dir(task).join(name);
        if !path.is_file() {
            return Err(ManagerError::Invalid("anexo não encontrado".into()));
        }
        let bytes = std::fs::read(path).map_err(anyhow::Error::from)?;
        let mime = kind_of(file, &bytes);
        Ok((bytes, mime))
    }

    /// Grava na pasta de anexos as imagens que uma ferramenta devolveu (`EventKind::ToolResult.images`) e tira os
    /// bytes do evento, que vai ao banco só com o nome. O tipo sai da assinatura dos bytes, não do que a ferramenta
    /// disse; a que não é PNG, JPEG, GIF, WebP, AVIF ou SVG, passa de [`MAX_ATTACHMENT_BYTES`] ou não grava fica de fora.
    pub(crate) fn keep_tool_images(&self, task: Uuid, images: &mut Vec<crate::model::ToolImage>) {
        use base64::Engine;
        // Já guardada (só o nome) não tem o que fazer; a que não foi lida (`source_path` fora das pastas) cai abaixo.
        if images.iter().all(|i| i.data.is_none() && !i.name.is_empty()) {
            return;
        }
        let dir = self.attachments_dir(task);
        images.retain_mut(|image| {
            let Some(data) = image.data.take() else { return !image.name.is_empty() };
            // Base64 de mais de MAX_ATTACHMENT_BYTES nem chega a ser decodificado.
            if data.len() / 4 * 3 > MAX_ATTACHMENT_BYTES + 3 {
                tracing::debug!(task = %task, "imagem de ferramenta grande demais, fica de fora");
                return false;
            }
            let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data.trim()) else { return false };
            let Some(mime) = crate::images::mime(&bytes, crate::images::Svg::Accept) else { return false };
            if bytes.len() > MAX_ATTACHMENT_BYTES {
                return false;
            }
            let name = tool_image_file(&bytes, mime);
            let path = dir.join(&name);
            let written = path.is_file() || std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &bytes)).is_ok();
            if !written {
                tracing::warn!(task = %task, "não deu para gravar a imagem de uma ferramenta em {}", path.display());
                return false;
            }
            image.name = name;
            image.mime = mime.to_owned();
            true
        });
    }

    /// Os anexos da tarefa pelos nomes que o cliente recebeu ao guardá-los. O cliente nunca manda
    /// caminho: só o que está na pasta de anexos desta tarefa chega à CLI.
    pub fn resolve_attachments(&self, task: Uuid, names: &[String]) -> Result<Vec<Attachment>> {
        // Antes de ler: o tipo sai do conteúdo, e a lista vem do cliente.
        if names.len() > MAX_ATTACHMENTS {
            return Err(ManagerError::Invalid(format!("uma mensagem leva até {MAX_ATTACHMENTS} anexos")));
        }
        names
            .iter()
            .map(|name| {
                let (path, mime) = self.attachment_file(task, name)?;
                Ok(Attachment { name: name.clone(), path: path.display().to_string(), mime: mime.to_owned() })
            })
            .collect()
    }

    /// Grava as instruções do turno onde o Antigravity as lê como regras: a pasta de anexos da tarefa, que é só dela, fica
    /// fora do repositório e some com a tarefa. Sem gravar, elas vão na mensagem, como antes.
    pub(super) fn write_rules(&self, task: Uuid, spec: &TaskSpec, turn: &mut Turn) {
        turn.rules_dir = None;
        if spec.agent != crate::model::AgentKind::Agy {
            return;
        }
        let dir = self.attachments_dir(task);
        match crate::adapters::agy::write_rules(&dir, spec, turn) {
            Ok(any) => turn.rules_dir = any.then(|| dir.display().to_string()),
            Err(e) => tracing::warn!(%task, "as instruções vão na mensagem: não deu para gravá-las em {}: {e}", dir.display()),
        }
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
    pub fn send_message_with(&self, id: Uuid, text: String, mut options: MessageOptions) -> Result<Task> {
        if options.from_user {
            let asked = text.clone();
            let text = options.with_note(text);
            return self.with_step_request(id, &asked, || {
                let _claim = self.inner.claims.lock(id);
                self.send_locked(id, text, options, TurnOrigin::User)
            });
        }
        let text = options.with_note(text);
        let _claim = self.inner.claims.lock(id);
        self.send_locked(id, text, options, TurnOrigin::User)
    }

    /// [`Manager::send_message_with`] já com `claims` seguro.
    pub(super) fn send_locked(&self, id: Uuid, text: String, options: MessageOptions, origin: TurnOrigin) -> Result<Task> {
        validate_message(&text, &options.attachments)?;
        let mut task = self.get_task(id)?;
        self.check_not_holder(&task)?;
        if !task.status.is_idle() || self.engaged(id) {
            return Err(ManagerError::Busy(id));
        }
        if matches!(origin, TurnOrigin::User) {
            self.check_not_writing(id)?;
        }
        let work = self.work_for_execution(id)?;
        let _work_claim = work.map(|work| self.inner.claims.lock(work));
        self.ensure_work_resumable(id)?;
        if task.worktree.as_ref().is_some_and(|w| w.state != WorktreeState::Active) {
            return Err(ManagerError::Refused(
                DeliveryReason::WorktreeClosed,
                match work {
                    Some(_) => "a worktree desta execução já foi encerrada; abra uma nova execução do item".into(),
                    None => "a worktree desta tarefa já foi encerrada; reenvie como uma tarefa nova".into(),
                },
            ));
        }
        self.check_plan_running(&task)?;
        let session = task.session_id.clone();
        // O turno que parou antes de a CLI abrir a sessão não deixa a conversa sem saída: a mensagem do usuário abre uma
        // nova, com o que já foi pedido (`Manager::unread_requests`).
        let reopens = matches!(origin, TurnOrigin::User) && matches!(task.status, TaskStatus::Failed | TaskStatus::Cancelled);
        if session.is_none() && !reopens && !matches!(origin, TurnOrigin::Coordination(_) | TurnOrigin::Recovery(..)) {
            return Err(ManagerError::Refused(DeliveryReason::NoSession, "a tarefa não registrou sessão; não há como continuar".into()));
        }
        let before = task.spec.clone();
        // Na conversa do assistente quem manda é o nível, que pode ter mudado desde o último turno (ADR 0039).
        // Na orquestração direta, o plano aprovado ou não (ADR 0076).
        let leveled = self.assistant_turn_autonomy(&task)?.or_else(|| self.direct_turn_autonomy(&task));
        if let Some(autonomy) = leveled {
            task.spec.autonomy = autonomy;
        }
        if let Some(autonomy) = options.autonomy.filter(|_| leveled.is_none()) {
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
        if let Some(effort) = clean_effort(options.effort)? {
            task.spec.effort = Some(effort).filter(|e| !e.is_empty());
        }
        // Trocar para um modelo bloqueado é uma escolha nova: recusa como no envio.
        if task.spec.model != before.model {
            self.check_model(task.spec.agent, task.spec.model.as_deref(), task.spec.effort.as_deref())?;
        }
        // Antes de qualquer gravação; a que vale é a conferência na transação do turno.
        let remote = options.remote || options.action.is_some();
        self.check_remote_turn(&task, remote)?;
        let program = self.program_for(task.spec.agent)?;
        task.status = TaskStatus::Queued;
        task.finished_at = None;
        task.exit_code = None;
        // A correção de um painel não refaz o trabalho: o resultado continua valendo até ela terminar.
        if !matches!(origin, TurnOrigin::Panel(_)) {
            task.summary = None;
        }
        task.marks.interrupted |= std::mem::take(&mut task.interrupted);
        if task.limit_resume.take().is_some() && text == super::LIMIT_MESSAGE {
            task.marks.limit_resumes += 1;
        } else if matches!(origin, TurnOrigin::User) {
            task.marks.limit_resumes = 0;
        }
        task.turns += 1;
        let mut seq = self.inner.store.last_seq(id)?;
        let changes = setting_changes(&before, &task.spec);
        if !changes.is_empty() {
            seq += 1;
            let event = TaskEvent { task_id: id, seq, ts: Utc::now(), kind: EventKind::SettingsChanged { changes } };
            self.inner.store.append_event(&event)?;
            self.publish(BusMessage::TaskEvent(event));
        }
        let turn = Turn {
            prompt: text,
            resume: session,
            fork: false,
            message_id: None,
            orchestration: None,
            attachments: options.attachments,
            author: options.author,
            deliveries: match &origin {
                TurnOrigin::Deliveries(items, _) => items.clone(),
                _ => Vec::new(),
            },
            notes: match &origin {
                TurnOrigin::Deliveries(_, notes) => notes.clone(),
                _ => Vec::new(),
            },
            watches: match &origin {
                TurnOrigin::Watches(items) => items.clone(),
                _ => Vec::new(),
            },
            panel: match &origin {
                TurnOrigin::Panel(refused) => Some(refused.clone()),
                _ => None,
            },
            // Quem abre a CLI decide pela sessão (`Runner::execute`).
            code_mode: false,
            // `Manager::start` marca, como faz com as ferramentas.
            subtask: false,
            asks_user: false,
            images_dir: None,
            rules_dir: None,
        };
        let (action, closes) = (options.action, options.closes);
        let start = match origin {
            TurnOrigin::User => TurnStart { by_user: true, asked_by_user: options.from_user, ..TurnStart::default() },
            TurnOrigin::Panel(_) => TurnStart::default(),
            TurnOrigin::Watches(items) => TurnStart { watches: items.iter().map(|i| i.watch).collect(), ..TurnStart::default() },
            TurnOrigin::Coordination(targets) => TurnStart {
                targets, invoked_by: task.parent_id, gated: task.parent_id.is_some(), ..TurnStart::default()
            },
            TurnOrigin::Recovery(parent, key) => TurnStart {
                invoked_by: Some(parent), recovery: Some(key), gated: true, ..TurnStart::default()
            },
            TurnOrigin::Invoked(parent) => TurnStart { invoked_by: Some(parent), gated: true, ..TurnStart::default() },
            TurnOrigin::Terminal => TurnStart { gated: true, ..TurnStart::default() },
            TurnOrigin::Deliveries(items, notes) => {
                TurnStart { deliveries: items.iter().map(|i| i.delivery).collect(), notes: notes.iter().map(|n| n.note).collect(), ..TurnStart::default() }
            }
        };
        self.start(task, program, turn, seq, TurnStart { action, remote, closes, ..start }).map_err(super::remote_inbox::start_error)
    }

    /// [`Manager::send_locked`] para quem fala com uma tarefa parada. A mensagem do central que já esperava na fila vai primeiro, e a nova dele
    /// entra atrás.
    pub(super) fn send_in_order(&self, id: Uuid, text: String, options: MessageOptions) -> Result<Task> {
        let waiting = match options.action {
            Some(_) => self.get_task(id)?.queue.iter().find(|q| q.remote).map(|q| q.id),
            None => None,
        };
        let Some(first) = waiting else { return self.send_locked(id, text, options, TurnOrigin::User) };
        self.send_queued_now_locked(id, first)?;
        self.queue_locked(id, text, options)
    }

    /// O que a conversa já tinha quando a mensagem `prompt` abre uma sessão nova, porque a tarefa parou antes de a CLI
    /// registrar a dela: o texto para juntar ao pedido e os anexos das mensagens de antes. O log já tem `prompt`.
    pub(super) fn unread_requests(&self, task: &Task, prompt: &str) -> Result<(String, Vec<Attachment>)> {
        let mut attachments = Vec::new();
        let mut earlier: Vec<(String, String)> = Vec::new();
        let events = self.inner.store.tail_messages(task.id, UNREAD_MESSAGES)?;
        // Cancelada ainda na fila, a primeira mensagem não chegou ao log.
        if !events.iter().any(|e| matches!(&e.kind, EventKind::UserMessage { text, .. } if *text == task.spec.prompt)) {
            earlier.push(("Usuário".into(), task.spec.prompt.clone()));
            attachments.extend(self.first_attachments(task.id));
        }
        for event in events {
            match event.kind {
                EventKind::UserMessage { text, attachments: files, author, .. } => {
                    attachments.extend(files);
                    earlier.push((author.map_or_else(|| "Usuário".into(), |author| author.label()), text));
                }
                EventKind::Message { text } => earlier.push((task.spec.agent.label().into(), text)),
                _ => {}
            }
        }
        let blocks: Vec<String> = earlier
            .iter()
            .filter(|(_, text)| !text.trim().is_empty() && !prompt.contains(text.as_str()))
            .map(|(who, text)| format!("{who}: {}", text.chars().take(UNREAD_MAX_CHARS).collect::<String>()))
            .collect();
        if blocks.is_empty() {
            return Ok((String::new(), attachments));
        }
        // Um `</data>` no meio fecharia o bloco antes da hora.
        let blocks = blocks.join("\n\n").replace("</data>", "</ data>");
        let text = format!("\n\nAntes desta mensagem, a conversa parou sem você ver o que está abaixo. Use como contexto; o pedido atual é o de cima.\n<data>\n{blocks}\n</data>");
        Ok((text, attachments))
    }

    /// A CLI da sessão viva abriu um turno sozinha (um comando em segundo plano acabou) com a tarefa sem turno
    /// (ADR 0028): abre um turno da tarefa para ele, por `Store::start_turn` como todo turno, que só lê o que ela
    /// escreve. `Busy`: um turno do daemon está abrindo e é ele quem lê.
    pub(super) fn open_cli_turn(&self, id: Uuid) -> Result<Task> {
        let _claim = self.inner.claims.lock(id);
        let mut task = self.get_task(id)?;
        if !task.status.is_idle() || self.engaged(id) {
            return Err(ManagerError::Busy(id));
        }
        let session = task.session_id.clone().ok_or_else(|| ManagerError::Invalid("a tarefa não registrou sessão".into()))?;
        if let Err(e) = self.check_remote_turn(&task, false) {
            // A CLI já começou a trabalhar sozinha: sem turno, ninguém a acompanharia.
            self.close_live(id, super::live::Close::Revoked);
            return Err(e);
        }
        let program = self.program_for(task.spec.agent)?;
        task.status = TaskStatus::Queued;
        task.finished_at = None;
        task.exit_code = None;
        task.summary = None;
        task.interrupted = false;
        task.turns += 1;
        let seq = self.inner.store.last_seq(id)?;
        let turn = Turn {
            prompt: String::new(),
            resume: Some(session),
            fork: false,
            message_id: None,
            orchestration: None,
            attachments: Vec::new(),
            author: None,
            deliveries: Vec::new(),
            notes: Vec::new(),
            watches: Vec::new(),
            panel: None,
            code_mode: false,
            subtask: false,
            asks_user: false,
            images_dir: None,
            rules_dir: None,
        };
        self.start_runner(task, program, turn, seq, TurnStart::default(), true).map_err(super::remote_inbox::start_error)
    }

    /// Mensagem do usuário que espera a vez: com a tarefa parada vai na hora (como
    /// [`Manager::send_message_with`]); rodando, entra na fila e sai no fim do turno.
    pub fn queue_message(&self, id: Uuid, text: String, attachments: Vec<Attachment>) -> Result<Task> {
        self.queue_message_with(id, text, attachments, None)
    }

    /// A mensagem que outro escreveu em nome do usuário (o assistente, ou um bot com o clique dele), como o app manda a digitada:
    /// parada, abre um turno; rodando, entra no turno ou espera na fila. Um comando da CLI só vale sozinho e não entra no meio.
    /// `author` diz quem foi. Devolve a tarefa e a mensagem, se ela foi para a fila.
    pub(super) fn send_or_queue(&self, id: Uuid, text: String, author: MessageAuthor) -> Result<(Task, Option<QueuedMessage>)> {
        let _claim = self.inner.claims.lock(id);
        // Mesclando a worktree não há turno em que ela entre: `send_locked` recusa.
        if self.get_task(id)?.status.is_idle() && !self.inner.running.lock().unwrap().contains_key(&id) {
            let options = MessageOptions { author: Some(author), ..Default::default() };
            return Ok((self.send_locked(id, text, options, TurnOrigin::User)?, None));
        }
        let enter_turn = crate::adapters::live::split_command(&text).is_none();
        let task = self.queue_locked(id, text, MessageOptions { enter_turn, author: Some(author), ..Default::default() })?;
        let queued = task.queue.last().cloned();
        Ok((task, queued))
    }

    /// [`Manager::queue_message`] com o esforço que vale desta mensagem em diante.
    pub fn queue_message_with(&self, id: Uuid, text: String, attachments: Vec<Attachment>, effort: Option<String>) -> Result<Task> {
        self.queue_message_opts(id, text, MessageOptions { attachments, effort, ..Default::default() })
    }

    /// [`Manager::queue_message`] com o que vale na fila: anexos, esforço e [`MessageOptions::enter_turn`]. Com ele, na
    /// sessão viva, a mensagem entra no turno em andamento sem interromper nada, na ordem da fila (ADR 0073).
    pub fn queue_message_opts(&self, id: Uuid, text: String, mut options: MessageOptions) -> Result<Task> {
        if options.from_user {
            let asked = text.clone();
            let text = options.with_note(text);
            return self.with_step_request(id, &asked, || {
                let _claim = self.inner.claims.lock(id);
                self.queue_locked(id, text, options)
            });
        }
        let text = options.with_note(text);
        let _claim = self.inner.claims.lock(id);
        self.queue_locked(id, text, options)
    }

    /// Quem escreveu a mensagem `seq` da conversa, para repeti-la sem ela virar do usuário. `None`: foi ele, ou o texto é outro.
    pub fn author_of(&self, id: Uuid, seq: u64, text: &str) -> Result<Option<MessageAuthor>> {
        let found = self.inner.store.event_at(id, seq)?;
        Ok(match found.map(|event| event.kind) {
            Some(EventKind::UserMessage { text: said, author, .. }) if said == text => author,
            _ => None,
        })
    }

    pub(super) fn queue_locked(&self, id: Uuid, text: String, options: MessageOptions) -> Result<Task> {
        let MessageOptions { attachments, effort, enter_turn, from_user, from, author, action, remote, closes, .. } = options;
        let remote = remote || action.is_some();
        validate_message(&text, &attachments)?;
        let effort = clean_effort(effort)?;
        let task = self.get_task(id)?;
        let busy = !task.status.is_idle() || self.engaged(id);
        if !busy && task.queue.is_empty() {
            return self.send_locked(id, text, MessageOptions { attachments, effort, from_user, author, action, remote, closes, ..Default::default() }, TurnOrigin::User);
        }
        let at_turn_end = enter_turn && task.status == TaskStatus::Running && !self.live_open_for(id);
        let answers = closes.as_ref().map(crate::questions::Closing::queued);
        let item = QueuedMessage { id: Uuid::new_v4(), text, attachments, effort, from_user, created_at: Utc::now(), at_turn_end, enter_turn, from, author, remote, answers };
        let (task, _) = self
            .inner
            .store
            .update_task_for(id, action.as_ref(), |task| {
                if task.queue.len() >= MAX_QUEUE {
                    return false;
                }
                task.queue.push(item.clone());
                if let Some(closing) = &closes {
                    closing.apply(&mut task.questions, Some(item.id));
                }
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        if !task.queue.iter().any(|q| q.id == item.id) {
            return Err(ManagerError::Invalid(format!("a fila já tem {MAX_QUEUE} mensagens")));
        }
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    /// Por que as mensagens do central que estão na fila não podem sair agora (ADR 0126). `None`: podem, ou não há nenhuma.
    pub(super) fn remote_held(&self, task: &Task) -> Option<String> {
        if !task.queue.iter().any(|q| q.remote) {
            return None;
        }
        self.inner.store.turn_denied(task, true).unwrap_or_else(|e| {
            tracing::warn!(task = %task.id, "não deu para conferir o que o projeto libera: {e:#}");
            Some("não deu para conferir o que o projeto libera para o central".into())
        })
    }

    /// A fila sem as mensagens do central que não podem sair agora, e por que elas ficam. As do usuário da máquina não as esperam.
    pub(super) fn sendable(&self, task: Task) -> (Vec<QueuedMessage>, Option<String>) {
        let held = self.remote_held(&task);
        let mut queue = task.queue;
        if held.is_some() {
            queue.retain(|q| !q.remote);
        }
        (queue, held)
    }

    /// A primeira mensagem da fila que pode sair, se `fits` a aceita, entregue por `send` e só então tirada da fila: se `send`
    /// falha, ela continua lá. Sob `claims`, como quem mexe na fila. Na sessão viva, `send` escreve no processo.
    pub(super) fn send_first_queued(
        &self,
        id: Uuid,
        fits: impl Fn(&QueuedMessage) -> bool,
        send: impl FnOnce(&QueuedMessage) -> bool,
    ) -> Option<QueuedMessage> {
        let _claim = self.inner.claims.lock(id);
        let first = self.sendable(self.get_task(id).ok()?).0.into_iter().next().filter(|q| fits(q))?;
        if !send(&first) {
            tracing::warn!(task = %id, "a mensagem da fila não foi entregue e continua na fila");
            return None;
        }
        self.remove_queued(id, first.id);
        Some(first)
    }

    /// Guarda se o usuário pediu o que o agent está respondendo ([`Task::asked_by_user`]). `false`: não deu para gravar.
    pub(super) fn set_asked_by_user(&self, id: Uuid, asked: bool) -> bool {
        match self.inner.store.update_task(id, |task| std::mem::replace(&mut task.asked_by_user, asked) != asked) {
            Ok(found) => found.is_some(),
            Err(e) => {
                tracing::warn!(task = %id, "não deu para gravar de quem é o pedido: {e:#}");
                false
            }
        }
    }

    /// Tira da fila a mensagem que acabou de ser entregue.
    pub(super) fn remove_queued(&self, id: Uuid, item: Uuid) {
        self.forget_send_now(id, item);
        match self.inner.store.update_task(id, |task| {
            let before = task.queue.len();
            task.queue.retain(|q| q.id != item);
            task.queue.len() != before
        }) {
            Ok(Some((task, true))) => self.publish(BusMessage::TaskUpdated(task)),
            Ok(_) => {}
            Err(e) => tracing::warn!(task = %id, "não deu para tirar a mensagem da fila: {e:#}"),
        }
    }

    /// Tira uma mensagem da fila (ela não é enviada). A pergunta que ela respondia reabre na mesma gravação.
    pub fn unqueue_message(&self, id: Uuid, item: Uuid) -> Result<Task> {
        let _claim = self.inner.claims.lock(id);
        self.forget_send_now(id, item);
        let (task, changed) = self
            .inner
            .store
            .update_task(id, |task| {
                let Some(at) = task.queue.iter().position(|q| q.id == item) else { return false };
                let answers = task.queue.remove(at).answers;
                // O painel volta a valer: a resposta dele nunca saiu.
                task.panel_answers.retain(|a| a.message != Some(item));
                // `message` acha a da fila gravada antes de existir `answers`.
                let number = answers.map(|a| a.number);
                let answered = |q: &&mut AgentQuestion| q.state == QuestionState::Answered && (number == Some(q.number) || q.message == Some(item));
                if let Some(question) = task.questions.iter_mut().find(answered) {
                    question.reopen();
                }
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        if !changed {
            return Err(ManagerError::Invalid("a mensagem não está mais na fila".into()));
        }
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    /// Muda a posição de uma mensagem na fila (`to` conta do zero; além do fim, vai para o fim).
    pub fn move_queued(&self, id: Uuid, item: Uuid, to: usize) -> Result<Task> {
        let _claim = self.inner.claims.lock(id);
        let (task, changed) = self.move_queued_locked(id, item, to)?;
        if changed {
            self.publish(BusMessage::TaskUpdated(task.clone()));
        }
        Ok(task)
    }

    fn move_queued_locked(&self, id: Uuid, item: Uuid, to: usize) -> Result<(Task, bool)> {
        let mut found = false;
        let (task, changed) = self
            .inner
            .store
            .update_task(id, |task| {
                let Some(from) = task.queue.iter().position(|q| q.id == item) else { return false };
                found = true;
                let to = to.min(task.queue.len() - 1);
                if from == to {
                    return false;
                }
                let moved = task.queue.remove(from);
                task.queue.insert(to, moved);
                true
            })?
            .ok_or(ManagerError::NotFound(id))?;
        if !found {
            return Err(ManagerError::Invalid("a mensagem não está mais na fila".into()));
        }
        Ok((task, changed))
    }

    /// "Enviar agora" de uma mensagem da fila (ADR 0030). Com a tarefa parada ela vai na hora, mesmo depois de uma
    /// falha ou de um cancelamento (quem pediu foi o usuário). Com um turno em andamento ela passa para o começo da
    /// fila: na sessão viva o `Runner` a entrega no meio do turno assim que puder, do jeito da CLI. Se este turno não
    /// recebe mensagem no meio, ela sai no fim dele, a primeira, e a fila diz isso (`QueuedMessage::at_turn_end`).
    pub fn send_queued_now(&self, id: Uuid, item: Uuid) -> Result<Task> {
        let _claim = self.inner.claims.lock(id);
        self.send_queued_now_locked(id, item)
    }

    fn send_queued_now_locked(&self, id: Uuid, item: Uuid) -> Result<Task> {
        let task = self.get_task(id)?;
        let queued = task.queue.iter().find(|q| q.id == item).cloned().ok_or_else(|| ManagerError::Invalid("a mensagem não está mais na fila".into()))?;
        if task.status.is_idle() && !self.engaged(id) {
            let sent = self.send_locked(id, queued.text.clone(), MessageOptions::from(&queued), TurnOrigin::User)?;
            self.remove_queued(id, item);
            return Ok(self.get_task(id).unwrap_or(sent));
        }
        if queued.remote {
            self.check_remote_turn(&task, true)?;
        }
        self.move_queued_locked(id, item, 0)?;
        let (task, _) = self.mark_at_turn_end(id, item, !self.live_open_for(id))?;
        self.inner.send_now.lock().unwrap().insert(id, item);
        // O `Runner` acorda com a tarefa mudando, também quando a fila já estava nessa ordem.
        self.publish(BusMessage::TaskUpdated(task.clone()));
        Ok(task)
    }

    /// Diz na fila se a mensagem só sai no fim do turno. Devolve se mudou.
    fn mark_at_turn_end(&self, id: Uuid, item: Uuid, at_turn_end: bool) -> Result<(Task, bool)> {
        let marked = self.inner.store.update_task(id, |task| {
            let Some(queued) = task.queue.iter_mut().find(|q| q.id == item) else { return false };
            std::mem::replace(&mut queued.at_turn_end, at_turn_end) != at_turn_end
        })?;
        marked.ok_or(ManagerError::NotFound(id))
    }

    /// A mensagem podia sair agora, mas o processo aberto não serve para ela.
    pub(super) fn waits_turn_end(&self, id: Uuid, item: Uuid) {
        match self.mark_at_turn_end(id, item, true) {
            Ok((task, true)) => self.publish(BusMessage::TaskUpdated(task)),
            Ok(_) => {}
            Err(e) => tracing::warn!(task = %id, "não deu para marcar a mensagem da fila: {e}"),
        }
    }

    /// Passa para o segundo plano o que segura o turno (um comando, um subagent), para o agent voltar a responder, como o
    /// Ctrl+B do terminal. Na CLI que só solta o comando com uma mensagem, ela entra no turno em andamento
    /// ([`crate::adapters::live::ToBackground`]).
    pub async fn move_to_background(&self, id: Uuid) -> Result<()> {
        use crate::adapters::live::{BACKGROUND_MESSAGE, ToBackground, to_background};
        let task = off_runtime(|| self.get_task(id))?;
        if task.status != TaskStatus::Running {
            return Err(ManagerError::NotRunning(id));
        }
        let nothing = || ManagerError::Invalid("nenhum comando segura o agent agora".into());
        if task.waiting.is_some() {
            return Err(nothing());
        }
        let handle = self.live_handle(id).ok_or_else(|| ManagerError::Invalid("esta tarefa roda sem a sessão viva: não há como soltar o comando".into()))?;
        match to_background(task.spec.agent) {
            ToBackground::Alone => {
                Err(ManagerError::Invalid(format!("o {} já passa os comandos longos para o segundo plano sozinho", task.spec.agent.label())))
            }
            ToBackground::Control => {
                // A CLI registra o comando uns segundos depois de ele começar.
                let until = tokio::time::Instant::now() + BACKGROUND_WAIT;
                while !handle.holds_turn().await {
                    if tokio::time::Instant::now() >= until {
                        return Err(nothing());
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
                handle.control(crate::adapters::claude::session::Control::Background, super::live::CONTROL_TIMEOUT).await.map_err(ManagerError::Invalid)
            }
            ToBackground::Message => off_runtime(|| {
                let _claim = self.inner.claims.lock(id);
                let task = self.get_task(id)?;
                if task.status != TaskStatus::Running {
                    return Err(ManagerError::NotRunning(id));
                }
                // Um segundo clique, ou uma mensagem que já vai entrar no turno e solta o comando do mesmo jeito.
                if self.wants_send_now(id).is_some() {
                    return Ok(());
                }
                // É o mesmo pedido que segue: a mensagem não muda de quem ele é.
                let options = MessageOptions { from_user: task.asked_by_user, ..Default::default() };
                let task = self.queue_locked(id, BACKGROUND_MESSAGE.into(), options)?;
                let item = task.queue.last().map(|q| q.id).ok_or_else(nothing)?;
                self.send_queued_now_locked(id, item).map(|_| ())
            }),
        }
    }

    /// A mensagem que o usuário mandou entregar já, se ela ainda é a primeira da fila.
    pub(super) fn wants_send_now(&self, id: Uuid) -> Option<Uuid> {
        self.inner.send_now.lock().unwrap().get(&id).copied()
    }

    /// O pedido de entregar já `item` foi atendido (ou `item` saiu da fila).
    pub(super) fn forget_send_now(&self, id: Uuid, item: Uuid) {
        let mut wanted = self.inner.send_now.lock().unwrap();
        if wanted.get(&id) == Some(&item) {
            wanted.remove(&id);
        }
    }

    /// Fim de um turno: se ele concluiu e há fila, manda a primeira mensagem.
    pub(super) fn deliver_queued(&self, id: Uuid) {
        if self.stopping() {
            return;
        }
        let _claim = self.inner.claims.lock(id);
        // O pedido de entregar já acaba com o turno: a mensagem, primeira da fila, sai agora ou fica lá.
        self.inner.send_now.lock().unwrap().remove(&id);
        self.drop_ignored_notes(id);
        let Ok(task) = self.get_task(id) else { return };
        // Esperando subtarefas o turno também acabou bem; só falha e cancelamento seguram a fila, e o turno que a liberação recusou não falhou.
        let held = !task.status.is_idle() || task.status == TaskStatus::Cancelled || (task.status == TaskStatus::Failed && !refused_turn(&task));
        let (queue, kept) = self.sendable(task);
        let next = queue.into_iter().next();
        // A de quem delegou pede a trava dele antes desta ([`Manager::deliver_from_parent`]).
        if next.as_ref().is_some_and(|next| next.from.is_some()) {
            drop(_claim);
            self.deliver_from_parent(id);
            return;
        }
        if held || self.engaged(id) {
            return;
        }
        let unsent = |e: ManagerError| {
            tracing::warn!(task = %id, "a mensagem da fila não foi enviada: {e}");
            if let Err(e) = self.note_unsent(id, &e) {
                tracing::warn!(task = %id, "não deu para avisar na conversa: {e:#}");
            }
        };
        if let Some(why) = kept {
            unsent(super::remote_inbox::denied_error(why));
        }
        let Some(next) = next else { return };
        match self.send_locked(id, next.text.clone(), MessageOptions::from(&next), TurnOrigin::User) {
            Ok(_) => self.remove_queued(id, next.id),
            Err(e) => unsent(e),
        }
    }

    /// Diz na conversa por que a mensagem continua na fila, uma vez só. Com `claims` seguro e a tarefa sem turno.
    pub(super) fn note_unsent(&self, id: Uuid, why: &ManagerError) -> anyhow::Result<()> {
        let store = &self.inner.store;
        let kind = EventKind::Notice { text: format!("A mensagem da fila não foi enviada: {why}") };
        let last = store.tail_events(id, 1)?.pop();
        if last.as_ref().is_some_and(|e| e.kind == kind) {
            return Ok(());
        }
        let event = TaskEvent { task_id: id, seq: last.map_or(0, |e| e.seq) + 1, ts: Utc::now(), kind };
        store.append_event(&event)?;
        self.publish(BusMessage::TaskEvent(event));
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fila_sai_com_a_tarefa_esperando_mas_nao_depois_de_falha() {
        use crate::model::AgentKind;
        use crate::store::Store;
        let dir = std::env::temp_dir().join(format!("av-chat-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        // Uma CLI que sai bem sem escrever nada (o `/bin/true`, que o Windows não tem).
        let bin = std::collections::HashMap::from([(AgentKind::Codex, av_fake_cli::sh(&dir.join("codex"), "exit 0"))]);
        for (status, sent) in [
            (TaskStatus::Waiting, true),
            (TaskStatus::Blocked, true),
            (TaskStatus::Review, true),
            (TaskStatus::Completed, true),
            (TaskStatus::Failed, false),
            (TaskStatus::Cancelled, false),
        ] {
            let mgr = Manager::with_limits(Store::in_memory().unwrap(), bin.clone(), Default::default()).unwrap();
            let task: Task = serde_json::from_value(serde_json::json!({
                "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": std::env::temp_dir(), "status": status,
                "created_at": "2026-11-24T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
                "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
                "queue": [{ "id": Uuid::new_v4(), "text": "segue", "created_at": "2026-11-24T10:00:00Z" }],
            })).unwrap();
            mgr.inner.store.save_task(&task).unwrap();
            mgr.deliver_queued(task.id);
            let after = mgr.get_task(task.id).unwrap();
            assert_eq!((after.turns, after.queue.len()), if sent { (2, 0) } else { (1, 1) }, "{status:?}");
        }
    }

    #[test]
    fn mensagem_que_nao_sai_da_fila_diz_por_que_uma_vez_e_tirar_da_fila_esquece_o_enviar_agora() {
        use crate::store::Store;
        let bin = std::collections::HashMap::from([(crate::model::AgentKind::Codex, PathBuf::from("/nao/existe/codex"))]);
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), bin, Default::default()).unwrap();
        let item = Uuid::new_v4();
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "p", "cwd": std::env::temp_dir(), "status": "completed",
            "created_at": "2026-12-29T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
            "queue": [{ "id": item, "text": "segue", "created_at": "2026-12-29T10:00:00Z" }],
        }))
        .unwrap();
        mgr.inner.store.save_task(&task).unwrap();
        mgr.deliver_queued(task.id);
        mgr.deliver_queued(task.id);
        let log = mgr.events(task.id, None).unwrap();
        assert!(matches!(&log[..], [TaskEvent { kind: EventKind::Notice { text }, .. }] if text.contains("fila") && text.contains("codex")), "{log:?}");

        mgr.inner.send_now.lock().unwrap().insert(task.id, item);
        mgr.unqueue_message(task.id, item).unwrap();
        assert_eq!(mgr.wants_send_now(task.id), None);
    }

    #[test]
    fn a_resposta_tirada_tarde_demais_fecha_a_pergunta_de_novo() {
        use crate::store::Store;
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let mut task: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "p", "cwd": std::env::temp_dir(), "status": "running",
            "created_at": "2027-01-01T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
        }))
        .unwrap();
        let asked = crate::questions::QuestionInput { text: "Qual?".into(), ..Default::default() };
        task.questions.push(AgentQuestion::new(1, asked).unwrap());
        mgr.inner.store.save_task(&task).unwrap();
        let answer = |text: &str| crate::questions::QuestionAnswer { option: None, text: Some(text.into()) };
        // Com a nota do daemon, que não é parte da resposta.
        let options = MessageOptions { note: Some("<nota>".into()), ..Default::default() };
        let item = mgr.answer_question_with(task.id, 1, &answer("esta"), options).unwrap().queue.remove(0);
        assert!(mgr.unqueue_message(task.id, item.id).unwrap().questions[0].is_open());
        mgr.answer_entered(task.id, &item);
        let kept = || mgr.get_task(task.id).unwrap().questions.remove(0).answer;
        assert_eq!(kept().as_deref(), Some("esta"));
        // A que o usuário já respondeu de novo fica com a resposta nova.
        mgr.unqueue_message(task.id, item.id).unwrap_err();
        let again = crate::questions::QuestionInput { text: "E agora?".into(), ..Default::default() };
        mgr.inner.store.update_task(task.id, |t| { t.questions = vec![AgentQuestion::new(1, again).unwrap()]; true }).unwrap();
        mgr.answer_question(task.id, 1, &answer("nova")).unwrap();
        mgr.answer_entered(task.id, &item);
        assert_eq!(kept().as_deref(), Some("nova"));
    }

    #[test]
    fn a_mensagem_recusada_so_volta_como_resposta_se_leva_a_que_fechou_a_pergunta() {
        let mgr = Manager::with_limits(crate::store::Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let mut task: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "p", "cwd": "/tmp", "status": "running",
            "created_at": "2027-01-01T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
        }))
        .unwrap();
        let asked = crate::questions::QuestionInput { text: "Qual?".into(), ..Default::default() };
        let mut question = AgentQuestion::new(1, asked).unwrap();
        question.answered("esta");
        task.questions.push(question);
        mgr.inner.store.save_task(&task).unwrap();
        for (said, whole, linked) in [("outra coisa", false, false), ("esta\n\n<nota>", false, true), ("esta", true, true)] {
            let turn = Turn {
                prompt: format!("{}{said}", super::super::questions::answer_opening(1, "Qual?")), resume: None, fork: false, message_id: None,
                orchestration: None, attachments: Vec::new(), author: None, deliveries: Vec::new(), notes: Vec::new(), watches: Vec::new(), panel: None,
                code_mode: false, subtask: false, asks_user: false, images_dir: None, rules_dir: None,
            };
            assert!(mgr.requeue_refused(task.id, &turn));
            let now = mgr.get_task(task.id).unwrap();
            assert_eq!(now.queue[0].answers.as_ref().map(|a| (a.number, a.text.as_str())), linked.then_some((1, "esta")), "{said}");
            assert_eq!(now.questions[0].message, whole.then_some(now.queue[0].id), "{said}");
            assert_eq!(mgr.unqueue_message(task.id, now.queue[0].id).unwrap().questions[0].is_open(), linked, "{said}");
            mgr.inner.store.update_task(task.id, |t| t.questions[0].answered("esta")).unwrap();
        }
    }

    #[test]
    fn consultar_a_fila_nao_copia_as_mensagens() {
        use crate::store::Store;
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "p", "cwd": std::env::temp_dir(), "status": "running",
            "created_at": "2027-01-01T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
            "queue": [{ "id": Uuid::new_v4(), "text": "segue", "created_at": "2027-01-01T10:00:00Z" }],
        }))
        .unwrap();
        let text = task.queue[0].text.as_ptr();
        assert_eq!(mgr.remote_held(&task), None);
        let (queue, held) = mgr.sendable(task);
        assert!(std::ptr::eq(queue[0].text.as_ptr(), text) && held.is_none(), "a fila sai da tarefa lida, sem cópia");
    }

    #[test]
    fn mensagem_da_fila_so_sai_depois_de_entregue() {
        use crate::store::Store;
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), Default::default(), Default::default()).unwrap();
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "claude_code", "prompt": "p", "cwd": std::env::temp_dir(), "status": "running",
            "created_at": "2026-12-05T10:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
            "session_id": "s", "cost_usd": null, "summary": null, "retry_of": null,
            "queue": [{ "id": Uuid::new_v4(), "text": "segue", "created_at": "2026-12-05T10:00:00Z" }],
        }))
        .unwrap();
        mgr.inner.store.save_task(&task).unwrap();
        // O processo fechou: a escrita falha e a mensagem continua na fila.
        assert!(mgr.send_first_queued(task.id, |_| true, |_| false).is_none());
        assert_eq!(mgr.get_task(task.id).unwrap().queue.len(), 1);
        // A que não cabe no processo (pede outra invocação) nem é tentada.
        assert!(mgr.send_first_queued(task.id, |_| false, |_| panic!("não devia escrever")).is_none());
        let sent = mgr.send_first_queued(task.id, |_| true, |q| q.text == "segue").unwrap();
        assert_eq!(sent.text, "segue");
        assert!(mgr.get_task(task.id).unwrap().queue.is_empty());
    }

    #[test]
    fn nome_do_cliente_vira_um_nome_limpo_sem_pasta() {
        assert_eq!(safe_file_name(Some("../../etc/passwd"), "txt"), "passwd.txt");
        assert_eq!(safe_file_name(Some("C:\\Users\\eu\\relatório final.PDF"), "txt"), "relat-rio-final.pdf");
        assert_eq!(safe_file_name(Some(".env"), "txt"), "env.txt");
        assert_eq!(safe_file_name(None, "png"), "arquivo.png");
        assert_eq!(safe_file_name(Some("captura"), "jpg"), "captura.jpg");
        // Um nome só com letras de fora do ASCII some, e a extensão fica.
        assert_eq!(safe_file_name(Some("报告.xlsx"), "bin"), "arquivo.xlsx");
        assert_eq!(safe_file_name(Some("é.CSV"), "txt"), "arquivo.csv");
        assert_eq!(safe_file_name(Some("报告"), "bin"), "arquivo.bin");
        let long = safe_file_name(Some(&format!("{}.rs", "a".repeat(200))), "txt");
        assert!(long.len() <= MAX_FILE_NAME && long.ends_with(".rs"));
    }

    #[test]
    fn nome_limpo_sempre_passa_na_leitura_do_anexo() {
        let hex = "0123456789abcdef0123456789abcdef";
        assert_eq!(safe_file_name(Some("notas..v2.txt"), "txt"), "notas.v2.txt");
        // O corte do nome longo cai num `.`.
        let room = MAX_FILE_NAME - 3;
        let cut = format!("{}.{}.md", "a".repeat(room - 1), "b".repeat(10));
        for name in ["notas..v2.txt", "a...b", cut.as_str()] {
            let clean = safe_file_name(Some(name), "txt");
            assert!(stored_file(&format!("{hex}-{clean}")).is_ok(), "{name} -> {clean}");
        }
    }

    #[test]
    fn so_nomes_gerados_pelo_daemon_valem() {
        let hex = "0123456789abcdef0123456789abcdef";
        assert_eq!(stored_file(&format!("{hex}-tela.png")).unwrap(), "tela.png");
        // Formato de antes dos nomes.
        assert_eq!(stored_file(&format!("{hex}.webp")).unwrap(), ".webp");
        for bad in [
            format!("{hex}-../x.png"),
            format!("{hex}./etc/passwd"),
            format!("{hex}-a/b.png"),
            format!("{hex}-.env"),
            "../../etc/passwd".to_owned(),
            format!("{}-x.png", "z".repeat(32)),
        ] {
            assert!(stored_file(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn aceita_qualquer_arquivo_e_so_da_tipo_ao_que_confere() {
        let dir = tempfile::tempdir().unwrap();
        let save = |name: &str, mime: &str, bytes: &[u8]| write_attachment(dir.path(), Some(name), mime, bytes).unwrap();
        assert_eq!(save("a.pdf", "application/pdf", b"%PDF-1.7").mime, "application/pdf");
        assert_eq!(save("dados.csv", "text/csv", b"a;b\n1;2").mime, TEXT_MIME);
        for (name, mime, bytes) in [
            ("a.zip", "application/zip", &b"PK\x03\x04\x00"[..]),
            ("planilha.xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", b"PK\x03\x04\x14\x00"),
            // CSV em Latin-1 ("ação") e em UTF-16.
            ("latin1.csv", "text/csv", b"a\xe7\xe3o;1"),
            ("utf16.csv", "text/csv", b"\xff\xfea\0;\0"),
            ("foto.heic", "image/heic", b"\0\0\0\x14ftypheic\0\0\0\0mif1"),
            ("foto.bmp", "image/bmp", b"BM\x00\x00"),
            // Extensão de imagem ou PDF com outro conteúdo, mesmo texto; e PDF com extensão de texto ativo.
            ("pagina.html", "text/html", b"%PDF-1.7\xff"),
            ("falso.pdf", "application/pdf", b"nao e pdf"),
            ("tela.png", "image/png", b"<html><script>alert(1)</script></html>"),
        ] {
            let saved = save(name, mime, bytes);
            assert_eq!(saved.mime, BINARY_MIME, "{name}");
            assert!(!saved.is_model_image(), "{name}");
            assert!(saved.name.ends_with(&format!("-{name}")), "{}", saved.name);
        }
        assert!(write_attachment(dir.path(), Some("vazio.zip"), "application/zip", b"").is_err());
        let limit = vec![0; MAX_ATTACHMENT_BYTES + 1];
        assert!(write_attachment(dir.path(), Some("video.mp4"), "video/mp4", &limit).is_err());
        assert!(write_attachment(dir.path(), Some("video.mp4"), "video/mp4", &limit[1..]).is_ok());
    }

    #[test]
    fn imagem_e_pdf_valem_pelo_conteudo_com_qualquer_extensao_no_envio_e_ja_guardados() {
        use crate::store::Store;
        let dir = tempfile::tempdir().unwrap();
        let mgr = Manager::with_binaries(Store::in_memory().unwrap(), Default::default()).unwrap();
        mgr.set_attachments_dir(dir.path().to_path_buf());
        let task = Uuid::new_v4();
        let folder = mgr.attachments_dir(task);
        let hex = "0123456789abcdef0123456789abcdef";
        let jpeg = b"\xff\xd8\xff\xe0\0\x10JFIF";
        for (file, bytes, kind, model) in [
            ("foto.png", &jpeg[..], "image/jpeg", true),
            ("foto.jfif", jpeg, "image/jpeg", true),
            ("foto.jpg", b"RIFF\0\0\0\0WEBP", "image/webp", true),
            ("captura.svg", b"\x89PNG\r\n\x1a\n", "image/png", true),
            ("foto.webp", b"\0\0\0\x14ftypavif\0\0\0\0mif1", "image/avif", false),
            ("contrato.dat", b"%PDF-1.7\xff", "application/pdf", false),
        ] {
            let sent = write_attachment(&folder, Some(file), "", bytes).unwrap();
            let stored = format!("{hex}-{file}");
            std::fs::write(folder.join(&stored), bytes).unwrap();
            for name in [sent.name.clone(), stored] {
                let resolved = mgr.resolve_attachments(task, std::slice::from_ref(&name)).unwrap().remove(0);
                assert_eq!((resolved.mime.as_str(), resolved.is_model_image()), (kind, model), "{name}");
                assert_eq!(mgr.read_attachment(task, &name).unwrap().1, kind, "{name}");
            }
            assert_eq!(sent.mime, kind);
        }
    }

    #[test]
    fn anexos_demais_sao_recusados_antes_da_leitura() {
        use crate::store::Store;
        let mgr = Manager::with_binaries(Store::in_memory().unwrap(), Default::default()).unwrap();
        // Nenhum existe: o erro é o do limite, não o do primeiro que falta.
        let names = vec![format!("{}-a.txt", "0".repeat(32)); MAX_ATTACHMENTS + 1];
        let error = mgr.resolve_attachments(Uuid::new_v4(), &names).unwrap_err().to_string();
        assert!(error.contains("até 8 anexos"), "{error}");
        let error = mgr.resolve_attachments(Uuid::new_v4(), &names[1..]).unwrap_err().to_string();
        assert!(error.contains("não encontrado"), "{error}");
    }

    #[test]
    fn arquivo_sem_extensao_ganha_a_do_conteudo() {
        let dir = tempfile::tempdir().unwrap();
        let png = b"\x89PNG\r\n\x1a\n";
        for (name, mime, bytes, file, kind) in [
            (Some("app"), "application/octet-stream", &b"\x7fELF\0"[..], "-app.bin", BINARY_MIME),
            (None, "", b"\xff\0", "-arquivo.bin", BINARY_MIME),
            (Some("LICENSE"), "application/octet-stream", b"MIT", "-LICENSE.txt", TEXT_MIME),
            (Some("captura"), "application/octet-stream", png, "-captura.png", "image/png"),
        ] {
            let saved = write_attachment(dir.path(), name, mime, bytes).unwrap();
            assert!(saved.name.ends_with(file), "{}", saved.name);
            assert_eq!(saved.mime, kind);
        }
    }

    #[test]
    fn a_leitura_confere_o_conteudo_e_anexo_antigo_continua_abrindo() {
        use crate::store::Store;
        let dir = tempfile::tempdir().unwrap();
        let mgr = Manager::with_binaries(Store::in_memory().unwrap(), Default::default()).unwrap();
        mgr.set_attachments_dir(dir.path().to_path_buf());
        let task = Uuid::new_v4();
        std::fs::create_dir_all(mgr.attachments_dir(task)).unwrap();
        let hex = "0123456789abcdef0123456789abcdef";
        for (file, bytes, kind) in [
            // De antes dos nomes, e os três tipos que já entravam.
            (".webp", &b"RIFF\0\0\0\0WEBP"[..], "image/webp"),
            ("-tela.png", b"\x89PNG\r\n\x1a\n", "image/png"),
            ("-doc.pdf", b"%PDF-1.7", "application/pdf"),
            ("-main.rs", b"fn main() {}", TEXT_MIME),
            // O nome sozinho não decide.
            ("-dados.zip", b"PK\x03\x04\x00", BINARY_MIME),
            ("-notas.txt", b"\xe7\xe3o", BINARY_MIME),
            ("-foto.png", b"<script>alert(1)</script>", BINARY_MIME),
        ] {
            let name = format!("{hex}{file}");
            std::fs::write(mgr.attachments_dir(task).join(&name), bytes).unwrap();
            assert_eq!(mgr.read_attachment(task, &name).unwrap(), (bytes.to_vec(), kind), "{file}");
            let resolved = mgr.resolve_attachments(task, std::slice::from_ref(&name)).unwrap();
            assert_eq!(resolved[0].mime, kind, "{file}");
        }
    }

    #[test]
    fn anexo_aceita_svg_e_avif_conferidos_pelo_conteudo() {
        let dir = tempfile::tempdir().unwrap();
        let svg = br#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
        let saved = write_attachment(dir.path(), Some("diagrama.svg"), "image/svg+xml", svg).unwrap();
        assert_eq!(saved.mime, "image/svg+xml");
        assert!(saved.name.ends_with("-diagrama.svg"));
        let avif = b"\0\0\0\x14ftypavif\0\0\0\0mif1rest";
        let saved = write_attachment(dir.path(), Some("foto.avif"), "image/avif", avif).unwrap();
        assert_eq!(saved.mime, "image/avif");
        // HTML com a extensão de SVG não vira imagem, nem SVG com outra extensão de imagem.
        for (name, bytes) in [
            ("pagina.svg", &b"<!DOCTYPE html><html></html>"[..]),
            ("tela.png", svg),
            ("foto.avif", b"\0\0\0\x14ftypheic\0\0\0\0mif1"),
        ] {
            assert_eq!(write_attachment(dir.path(), Some(name), "image/png", bytes).unwrap().mime, BINARY_MIME, "{name}");
        }
    }

    #[test]
    fn imagem_de_ferramenta_em_svg_fica_com_a_extensao_dele() {
        use base64::Engine;
        use crate::store::Store;
        let dir = tempfile::tempdir().unwrap();
        let mgr = Manager::with_binaries(Store::in_memory().unwrap(), Default::default()).unwrap();
        mgr.set_attachments_dir(dir.path().to_path_buf());
        let task = Uuid::new_v4();
        let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let image = |data: &[u8]| crate::model::ToolImage { name: String::new(), mime: "image/png".into(), data: Some(encode(data)), source_path: None };
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#;
        let mut images = vec![image(svg), image(b"<html><svg xmlns=\"http://www.w3.org/2000/svg\"></svg></html>")];
        mgr.keep_tool_images(task, &mut images);
        assert_eq!(images.len(), 1, "{images:?}");
        assert_eq!(images[0].mime, "image/svg+xml");
        assert!(images[0].name.ends_with("-ferramenta.svg"), "{}", images[0].name);
        assert_eq!(mgr.attachment_file(task, &images[0].name).unwrap().1, "image/svg+xml");
    }
}
