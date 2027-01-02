//! Sessões locais das CLIs (Claude Code, Codex, Oh My Pi, Antigravity), lidas do histórico que cada uma
//! guarda em disco. **Somente leitura** e só dentro dos projetos cadastrados: nada aqui escreve
//! nessas pastas nem lê sessões de outros diretórios.
//!
//! A única exceção é [`session_folders`], que sugere pastas para cadastrar no assistente de configuração
//! do app: olha as sessões de qualquer pasta, mas só atrás do `cwd` e da data do arquivo, e devolve só o
//! caminho (a raiz do repositório git, quando a pasta está num), as CLIs e a data. Título e mensagens não são lidos; a rota é só do token mestre.
//!
//! Lê `~/.claude` (ou `CLAUDE_CONFIG_DIR`) e as outras contas do Claude (`Homes.claude`: a principal
//! primeiro, depois `AV_CLAUDE_HOMES` ou as `~/.claude-*` com `projects`; a conta é o nome da pasta,
//! [`claude_account`], e vai em `Session.account`), `~/.codex` (ou `CODEX_HOME`), `~/.omp/agent` e
//! `~/.gemini/antigravity-cli` (o Antigravity, que guarda a lista num SQLite: ver [`agy`]); `~` é
//! [`crate::paths::home`] (no Windows, `%USERPROFILE%`, onde as três CLIs guardam as mesmas pastas). As
//! pastas ficam em `SharedHomes`, a mesma instância no `Manager` e no `SessionReader` do daemon;
//! `Manager::set_claude_accounts` troca as pastas e apaga do índice o que era das contas que saíram.
//!
//! - `desktop` complementa a lista e a busca com metadados locais do Claude Desktop. A origem e o
//!   título não mudam o arquivo que o leitor abre, nem o índice de uso.
//! - As sessões filhas, fora da lista, abrem pelo arquivo do índice (`indexed_conversation`). As que nasceram na sessão
//!   de uma tarefa são achadas a partir dela, sem o índice nem o limite dos projetos ([`subagents`]).
//! - Mensagens de outros agents que a CLI não grava como texto (Codex `agent_message`, Oh My Pi
//!   `irc:incoming` e `async-result`) entram na conversa como [`MessagePart::AgentNote`].
//! - O papel do usuário também leva o que o daemon, a CLI e outros agents escreveram: [`said`] separa o texto, as partes e quem pediu.
//!   Título, busca, mural, tarefa aberta no terminal e a passagem para outro agent leem a mensagem já separada.
//! - `session_place` acha a pasta e a conta de uma sessão para `Manager::continue_session` e para o
//!   terminal.
//! - `search` procura o texto sem acentos nos títulos, mensagens e nomes de ferramentas, com limites de
//!   sessões, bytes e tempo; os trechos usam `MARK_START`/`MARK_END` do `store/search.rs`.

use serde::Serialize;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::io::Read;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::model::{AgentKind as Agent, MessageOrigin, MessagePart, ToolPatch};
use crate::store::{MARK_END, MARK_START};

mod agy;
mod claude_scripts;
mod codex_edits;
mod effort;
pub use agy::{agy_home, agy_turn};
mod desktop;
pub use desktop::ClaudeDesktop;
pub(crate) use claude_scripts::{script_title, waits_scripts};
pub(crate) use codex_edits::{annotate_codex_edits, has_codex_edits};
pub(crate) use effort::{chunk_effort, turn_effort};
mod said;
use said::{By, agent_message, messages, shown};
pub mod subagents;

#[derive(Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "LocalSession")]
pub struct Session {
    id: String,
    agent: Agent,
    title: Option<String>,
    pub(crate) cwd: Option<String>,
    pub(crate) updated_at_ms: u64,
    pub(crate) archived: bool,
    /// Tarefa do av dona da sessão (ela ou uma ancestral é a sessão da tarefa); `null` nas demais.
    task_id: Option<String>,
    /// Conta do Claude Code (a pasta de configuração, ver [`claude_account`]); `None` nas outras CLIs.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    desktop: Option<ClaudeDesktop>,
    /// Subagente do Codex: a sessão a que pertence ([`crate::comms::codex::owner`]).
    #[serde(skip)]
    parent: Option<String>,
}

impl Session {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn agent(&self) -> Agent {
        self.agent
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
}

#[derive(Default, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SessionList {
    pub(crate) sessions: Vec<Session>,
    unreadable: usize,
    /// Subagentes do Codex (rollouts soltos): fora da lista, só para o indexador.
    #[serde(skip)]
    children: Vec<Session>,
}

impl SessionList {
    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }
}

type SessionPaths = HashMap<(Agent, String), PathBuf>;

#[derive(Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ConversationEvent {
    ts: Option<String>,
    #[serde(flatten)]
    kind: ConversationKind,
}

impl ConversationEvent {
    pub fn kind(&self) -> &ConversationKind {
        &self.kind
    }

    /// Horário do evento, quando a CLI grava.
    pub fn at(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        self.ts.as_deref()?.parse().ok()
    }
}

#[derive(Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ConversationKind {
    /// O que chegou ao agent, separado como em [`crate::model::EventKind::UserMessage`]. Vem de um arquivo da CLI: não é confiável.
    UserMessage {
        text: String,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        #[ts(optional, as = "Option<Vec<MessagePart>>")]
        parts: Vec<MessagePart>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        origin: Option<MessageOrigin>,
    },
    Message { text: String },
    Thinking { text: String },
    ToolCall {
        id: String,
        name: String,
        #[ts(type = "unknown")]
        input: Value,
        /// Como em [`crate::model::EventKind::ToolCall`]. O próprio `REPL` também o leva.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        script: Option<String>,
    },
    /// Como em [`crate::model::EventKind::Script`].
    Script { id: String, title: String },
    ToolResult {
        id: String,
        output: String,
        is_error: bool,
        /// Como em [`crate::model::EventKind::ToolResult`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        patch: Option<ToolPatch>,
    },
}

/// Sessão que casou com uma busca, com até [`MAX_SNIPPETS`] trechos marcados entre
/// [`MARK_START`] e [`MARK_END`].
#[derive(Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "SessionSearchHit")]
pub struct SessionHit {
    pub(crate) session: Session,
    snippets: Vec<String>,
}

#[derive(Default)]
struct Labels {
    title: Option<String>,
    cwd: Option<String>,
}

fn records(path: &Path) -> io::Result<impl Iterator<Item = Value>> {
    // Em bytes: a linha com UTF-8 inválido só fica de fora. `lines()` devolveria erro, e o resto do arquivo se perderia.
    Ok(BufReader::new(File::open(path)?)
        .split(b'\n')
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_slice(&line).ok()))
}

/// Converte só metadados de sessão. Não interpreta URIs em caminhos fornecidos ao
/// sistema de arquivos nem transforma autoridades remotas em pastas locais.
fn session_cwd(raw: &str) -> String {
    #[cfg(windows)]
    {
        if let Some(uri) = raw.strip_prefix("file:///").or_else(|| raw.strip_prefix("file://localhost/")) {
            let bytes = uri.as_bytes();
            if bytes.first().is_some_and(u8::is_ascii_alphabetic)
                && bytes.get(1..3) == Some(b":/")
                && !uri.contains(['?', '#', '\\'])
                && let Ok(decoded) = percent_encoding::percent_decode_str(uri).decode_utf8()
                && !decoded.contains('\0')
            {
                return decoded.replace('/', "\\");
            }
        } else if let [b'/', drive, b'/', ..] = raw.as_bytes()
            && drive.is_ascii_alphabetic()
        {
            return format!("{}:\\{}", char::from(*drive), raw[3..].replace('/', "\\"));
        }
    }
    raw.to_owned()
}

/// A pasta `cwd` é um dos `projects` ou fica dentro de um deles, por componente (`/a/bc` não fica
/// dentro de `/a/b`; a barra no fim não conta; no Windows, nem maiúsculas: [`crate::paths::is_within`]).
/// A regra única de "sessão dentro de um projeto cadastrado": quem tem sessão sem `cwd` decide o que
/// fazer com ela.
pub fn inside_projects(cwd: &str, projects: &[String]) -> bool {
    projects
        .iter()
        .filter(|p| !crate::paths::trim_end(p).is_empty())
        .any(|root| crate::paths::is_within(cwd, root))
}

/// Projetos cadastrados no daemon. Só sessões cujo `cwd` está dentro de um deles são lidas.
struct Roots(Vec<String>);

impl Roots {
    fn new(paths: Vec<String>) -> Self {
        Self(paths.into_iter()
            .map(|p| crate::paths::native(Path::new(crate::paths::trim_end(&p))).to_string_lossy().into_owned())
            .filter(|p| !p.is_empty())
            .collect())
    }

    fn contains(&self, cwd: &str) -> bool {
        inside_projects(cwd, &self.0)
    }

    /// Tamanho da raiz cadastrada mais específica que contém `cwd`, para desempatar workspaces
    /// quando um projeto fica dentro de outro (ex.: `/home/eu` e `/home/eu/proj`).
    fn best_root_len(&self, cwd: &str) -> Option<usize> {
        self.0
            .iter()
            .filter(|root| crate::paths::is_within(cwd, root))
            .map(String::len)
            .max()
    }

    /// O Claude Code guarda cada diretório em `projects/<caminho com não alfanuméricos trocados por ->`
    /// (no Windows, `C:\Users\eu\x` vira `C--Users-eu-x`, na grafia de quem abriu a CLI: lá a comparação
    /// não diferencia maiúsculas). Subpastas viram o mesmo prefixo seguido de `-`; colisões são
    /// descartadas depois pelo `cwd`.
    fn has_claude_dir(&self, name: &str) -> bool {
        let fold = |s: &str| if cfg!(windows) { s.to_ascii_lowercase() } else { s.to_owned() };
        let name = fold(name);
        // A CLI troca cada unidade UTF-16: um emoji vira dois `-`.
        let dashed = |c: char| std::iter::repeat_n(if c.is_ascii_alphanumeric() { c } else { '-' }, c.len_utf16());
        self.0.iter().any(|root| {
            let encoded: String = fold(root).chars().flat_map(dashed).collect();
            let matches = |prefix: &str| name == prefix || name.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('-'));
            if matches(&encoded) {
                return true;
            }
            // O Git Bash grava /c/pasta como -c-pasta e o Windows grava C:\pasta como C--pasta.
            #[cfg(windows)]
            if root.as_bytes().get(1) == Some(&b':') && encoded.len() >= 3 {
                return matches(&format!("-{}-{}", &encoded[..1], &encoded[3..]));
            }
            false
        })
    }
}

fn read_index(path: &Path, agent: Agent, roots: &Roots, unreadable: &mut usize) -> HashMap<String, Labels> {
    let (id_key, title_key) = match agent {
        Agent::ClaudeCode => ("sessionId", "display"),
        Agent::Codex => ("id", "thread_name"),
        Agent::Omp | Agent::Agy => return HashMap::new(),
    };
    let rows = match records(path) {
        Ok(rows) => rows,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                *unreadable += 1;
            }
            return HashMap::new();
        }
    };
    let mut index = HashMap::<String, Labels>::new();
    for row in rows {
        let Some(id) = row[id_key].as_str() else { continue };
        let project = if agent == Agent::ClaudeCode {
            let Some(cwd) = row["project"].as_str().map(session_cwd).filter(|p| roots.contains(p)) else { continue };
            Some(cwd)
        } else {
            None
        };
        let entry = index.entry(id.to_owned()).or_default();
        let title = row[title_key].as_str().and_then(preview);
        if agent == Agent::ClaudeCode {
            entry.title = entry.title.take().or(title);
            entry.cwd = entry.cwd.take().or(project);
        } else {
            entry.title = title.or(entry.title.take());
        }
    }
    index
}

fn preview(text: &str) -> Option<String> {
    let Some(ConversationKind::UserMessage { text, parts, origin }) = said::said(text, By::Unknown) else { return None };
    if origin == Some(MessageOrigin::System) {
        return None;
    }
    let text = shown(&text, &parts)?;
    // Um pedido de várias linhas vira um título de uma linha só.
    let mut words = text.split_whitespace();
    let mut result = words.next().unwrap_or_default().to_owned();
    for word in words {
        result.push(' ');
        result.push_str(word);
        if result.len() > 160 * 4 {
            break;
        }
    }
    if let Some((end, _)) = result.char_indices().nth(160) {
        result.truncate(end);
        result.push('…');
    }
    Some(result)
}

/// O Oh My Pi prefixa títulos automáticos com um ícone de fonte (área de uso privado do Unicode).
fn omp_title(title: &str) -> Option<String> {
    let private = |c: char| matches!(c, '\u{E000}'..='\u{F8FF}' | '\u{F0000}'..='\u{FFFFD}' | '\u{100000}'..='\u{10FFFD}');
    preview(title.trim_start_matches(|c: char| private(c) || c.is_whitespace()))
}

/// O primeiro pedido de uma mensagem: o texto dela, ou o da primeira parte de texto que `title` aceitar.
fn first_text(content: &Value, title: fn(&str) -> Option<String>) -> Option<String> {
    content.as_str().and_then(title).or_else(|| {
        content.as_array()?.iter()
            .filter(|part| part["type"] == "text")
            .find_map(|part| part["text"].as_str().and_then(title))
    })
}

fn directories(path: &Path, unreadable: &mut usize) -> Vec<(PathBuf, fs::FileType)> {
    let mut paths = Vec::new();
    match fs::read_dir(path) {
        Ok(entries) => {
            for entry in entries {
                match entry.and_then(|entry| Ok((entry.path(), entry.file_type()?))) {
                    Ok(entry) => paths.push(entry),
                    Err(_) => *unreadable += 1,
                }
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => *unreadable += 1,
    }
    paths
}

fn session_files(root: &Path, agent: Agent, roots: &Roots, unreadable: &mut usize) -> Vec<PathBuf> {
    let mut pending = vec![(root.to_owned(), 0)];
    let mut files = Vec::new();
    while let Some((path, depth)) = pending.pop() {
        if agent == Agent::ClaudeCode && depth == 1
            && !path.file_name().and_then(|n| n.to_str()).is_some_and(|n| roots.has_claude_dir(n))
        {
            continue;
        }
        for (path, file_type) in directories(&path, unreadable) {
            if file_type.is_dir() && (agent == Agent::Codex || depth == 0) {
                pending.push((path, depth + 1));
            } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
                files.push(path);
            }
        }
    }
    files
}

fn read_session(
    path: &Path,
    agent: Agent,
    archived: bool,
    index: &HashMap<String, Labels>,
    roots: &Roots,
) -> io::Result<Option<Session>> {
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return Ok(None);
    };
    let id = match agent {
        Agent::ClaudeCode => stem,
        Agent::Codex => match codex_id(stem) {
            Some(id) => id,
            None => return Ok(None),
        },
        Agent::Omp => match stem.split_once('_') {
            Some((_, id)) if !id.is_empty() => id,
            _ => return Ok(None),
        },
        // A lista do Antigravity vem do banco dele (`agy::sessions`), não dos arquivos.
        Agent::Agy => return Ok(None),
    };
    let labels = index.get(id).filter(|_| agent == Agent::ClaudeCode);
    let (head, modified) = session_head(path, agent, id, labels.is_some_and(|l| l.cwd.is_some()), roots)?;
    let updated_at_ms = modified.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;

    let id = head.id.unwrap_or_else(|| id.to_owned());
    let cwd = labels.and_then(|l| l.cwd.clone()).or(head.cwd);
    if !cwd.as_deref().is_some_and(|cwd| roots.contains(cwd)) {
        return Ok(None);
    }
    // O nome que a CLI guarda na conversa, o do índice dela e, sem os dois, o primeiro pedido.
    let indexed = index.get(&id).and_then(|labels| labels.title.clone());
    Ok(Some(Session {
        title: head.name.or(indexed).or(head.prompt),
        id,
        agent,
        cwd,
        updated_at_ms,
        archived,
        desktop: None,
        task_id: None,
        account: None,
        parent: head.parent,
    }))
}

/// O que o começo (e, no Claude Code, o fim) do arquivo diz da sessão, sem os índices das CLIs.
#[derive(Clone, Default)]
struct Head {
    id: Option<String>,
    cwd: Option<String>,
    /// O nome que a CLI gravou na conversa.
    name: Option<String>,
    /// O primeiro pedido do usuário.
    prompt: Option<String>,
    parent: Option<String>,
    /// A sessão está fora dos projetos: só a pasta foi lida.
    outside: bool,
}

/// Quantos arquivos [`session_head`] lembra antes de recomeçar.
const MAX_HEADS: usize = 50_000;

/// O tamanho e o horário do arquivo quando foi lido, e o que saiu dele.
type ReadHead = ((u64, SystemTime), Head);

/// O começo do arquivo e o horário dele. A lista é relida a cada tela e a cada passada do indexador, e quase nenhum arquivo
/// mudou: só é aberto o que tem outro tamanho ou horário. `labeled`: o índice da CLI já diz a pasta, dentro de um projeto.
fn session_head(path: &Path, agent: Agent, id: &str, labeled: bool, roots: &Roots) -> io::Result<(Head, SystemTime)> {
    static HEADS: LazyLock<Mutex<HashMap<PathBuf, ReadHead>>> = LazyLock::new(Mutex::default);
    let meta = path.metadata()?;
    let modified = meta.modified()?;
    let stamp = (meta.len(), modified);
    let known = HEADS.lock().unwrap_or_else(|e| e.into_inner()).get(path).filter(|(at, _)| *at == stamp).map(|(_, head)| head.clone());
    // Um projeto novo pode incluir a sessão de que só a pasta tinha sido lida.
    if let Some(head) = known.filter(|h| !h.outside || !(labeled || h.cwd.as_deref().is_some_and(|cwd| roots.contains(cwd)))) {
        return Ok((head, modified));
    }
    let head = read_head(path, agent, id, labeled, roots)?;
    let mut heads = HEADS.lock().unwrap_or_else(|e| e.into_inner());
    if heads.len() >= MAX_HEADS {
        heads.clear();
    }
    heads.insert(path.to_owned(), (stamp, head.clone()));
    Ok((head, modified))
}

fn read_head(path: &Path, agent: Agent, id: &str, labeled: bool, roots: &Roots) -> io::Result<Head> {
    let mut head = Head::default();
    for row in records(path)?.take(64) {
        match agent {
            Agent::ClaudeCode => {
                if row["sessionId"].as_str() != Some(id) || row["isSidechain"].as_bool() == Some(true) {
                    continue;
                }
                if head.cwd.is_none() {
                    head.cwd = row["cwd"].as_str().map(session_cwd);
                }
                if head.prompt.is_none() && row["type"] == "user" && row["isMeta"] != true && row["isCompactSummary"] != true {
                    // O comando de barra que abre a sessão vale como foi digitado.
                    head.prompt = first_text(&row["message"]["content"], |text| preview(&claude_typed(text)?));
                }
            }
            Agent::Codex => {
                let payload = &row["payload"];
                if row["type"] == "session_meta" {
                    // Só o primeiro é o desta sessão: um fork traz os da origem junto com o histórico copiado.
                    if head.cwd.is_some() {
                        continue;
                    }
                    head.id = payload["id"].as_str().or_else(|| payload["session_id"].as_str()).map(str::to_owned);
                    head.cwd = payload["cwd"].as_str().map(session_cwd);
                    if head.cwd.is_none() {
                        break;
                    }
                    head.parent = crate::comms::codex::owner(payload);
                } else if head.prompt.is_none() && row["type"] == "event_msg" && payload["type"] == "user_message" {
                    head.prompt = payload["message"].as_str().and_then(preview);
                }
            }
            Agent::Omp => match row["type"].as_str() {
                Some("title" | "title_change") => head.name = row["title"].as_str().and_then(omp_title).or(head.name),
                Some("session") => {
                    head.id = row["id"].as_str().map(str::to_owned);
                    head.cwd = row["cwd"].as_str().map(session_cwd);
                    if head.cwd.is_none() {
                        break;
                    }
                }
                Some("message") if head.prompt.is_none() && row["message"]["role"] == "user" => {
                    head.prompt = first_text(&row["message"]["content"], preview);
                }
                _ => {}
            },
            Agent::Agy => {}
        }
        let Some(cwd) = &head.cwd else { continue };
        if !labeled && !roots.contains(cwd) {
            return Ok(Head { cwd: head.cwd, outside: true, ..Head::default() });
        }
        if head.name.is_some() || head.prompt.is_some() {
            break;
        }
    }
    if agent == Agent::ClaudeCode {
        head.name = claude_title(path, id);
    }
    Ok(head)
}

/// Quanto do fim do arquivo é lido atrás do nome da sessão.
const TITLE_TAIL_BYTES: u64 = 64 * 1024;

/// O nome da sessão no Claude Code: o que o usuário deu (`custom-title`) ou, sem ele, o que a CLI gerou (`ai-title`).
fn claude_title(path: &Path, id: &str) -> Option<String> {
    const MARK: &[u8] = b"-title\"";
    let (mut custom, mut generated) = (None, None);
    for line in read_tail(path, TITLE_TAIL_BYTES).ok()?.split(|b| *b == b'\n').rev() {
        if !line.windows(MARK.len()).any(|part| part == MARK) {
            continue;
        }
        let Ok(row) = serde_json::from_slice::<Value>(line) else { continue };
        if row["sessionId"] != id {
            continue;
        }
        match row["type"].as_str() {
            Some("custom-title") => custom = row["customTitle"].as_str().and_then(preview),
            Some("ai-title") if generated.is_none() => generated = row["aiTitle"].as_str().and_then(preview),
            _ => {}
        }
        if custom.is_some() {
            break;
        }
    }
    custom.or(generated)
}

fn collect_sessions(claude: &[PathBuf], codex: &Path, omp: &Path, agy: &Path, roots: &Roots) -> (SessionList, SessionPaths) {
    let mut list = SessionList::default();
    if roots.0.is_empty() {
        return (list, HashMap::new());
    }
    // Uma pasta por conta do Claude Code, cada uma com o próprio índice de títulos.
    let claude_indexes: Vec<_> = claude
        .iter()
        .map(|home| (home, read_index(&home.join("history.jsonl"), Agent::ClaudeCode, roots, &mut list.unreadable)))
        .collect();
    let codex_index = read_index(&codex.join("session_index.jsonl"), Agent::Codex, roots, &mut list.unreadable);
    let no_index = HashMap::new();
    let mut sessions = HashMap::<_, (Session, PathBuf)>::new();

    // (pasta, agent, arquivada, índice de títulos, conta do Claude)
    type Source<'a> = (PathBuf, Agent, bool, &'a HashMap<String, Labels>, Option<String>);
    let mut sources: Vec<Source> = claude_indexes
        .iter()
        .map(|(home, index)| (home.join("projects"), Agent::ClaudeCode, false, index, Some(claude_account(home))))
        .collect();
    sources.extend([
        (codex.join("archived_sessions"), Agent::Codex, true, &codex_index, None),
        (codex.join("sessions"), Agent::Codex, false, &codex_index, None),
        (omp.join("sessions"), Agent::Omp, false, &no_index, None),
    ]);
    for (root, agent, archived, index, account) in sources {
        for path in session_files(&root, agent, roots, &mut list.unreadable) {
            match read_session(&path, agent, archived, index, roots) {
                Ok(Some(mut session)) => {
                    session.account.clone_from(&account);
                    let key = (agent, session.id.clone());
                    let replace = sessions.get(&key).is_none_or(|(previous, _)| {
                        (previous.archived && !session.archived)
                            || (previous.archived == session.archived
                                && previous.updated_at_ms < session.updated_at_ms)
                    });
                    if replace {
                        sessions.insert(key, (session, path));
                    }
                }
                Ok(None) => {}
                Err(_) => list.unreadable += 1,
            }
        }
    }
    for (session, path) in agy::sessions(agy, roots, &mut list.unreadable) {
        sessions.insert((Agent::Agy, session.id.clone()), (session, path));
    }
    let mut paths = HashMap::with_capacity(sessions.len());
    list.sessions.reserve(sessions.len());
    for (key, (session, path)) in sessions {
        paths.insert(key, path);
        if session.parent.is_some() {
            list.children.push(session);
        } else {
            list.sessions.push(session);
        }
    }
    list.sessions.sort_unstable_by(|a, b| {
        b.updated_at_ms.cmp(&a.updated_at_ms).then_with(|| a.id.cmp(&b.id))
    });
    (list, paths)
}

/// Subagente do Claude: as linhas trazem o `sessionId` do pai e `isSidechain`; o arquivo é só dele. Os de um workflow
/// ficam dois níveis abaixo, em `subagents/workflows/wf_<execução>/`.
pub(crate) fn is_child_file(agent: Agent, path: &Path) -> bool {
    agent == Agent::ClaudeCode && path.ancestors().skip(1).take(3).any(|dir| dir.file_name().is_some_and(|n| n == "subagents"))
}

fn conversation(path: &Path, agent: Agent, id: &str) -> io::Result<Vec<ConversationEvent>> {
    parse_conversation(BufReader::new(File::open(path)?), agent, id, is_child_file(agent, path))
}

/// Conversa de uma sessão já indexada, pelo arquivo que o índice guardou (sessões filhas, que a lista
/// de sessões não mostra). O caminho vem do banco do daemon, nunca do cliente.
pub fn indexed_conversation(path: &Path, agent: Agent, id: &str) -> io::Result<Vec<ConversationEvent>> {
    conversation(path, agent, id)
}

/// Quantas linhas recentes cada sessão ativa leva ([`recent_lines`]).
pub const ACTIVE_LINES: usize = 40;
/// Quanto do fim do arquivo é lido para achar as linhas recentes.
const ACTIVE_TAIL_BYTES: u64 = 256 * 1024;
/// Tamanho máximo do texto de cada linha recente, em caracteres.
const ACTIVE_TEXT_CHARS: usize = 400;

/// Últimas [`ACTIVE_LINES`] linhas da conversa (mensagens, ferramentas e erros), lidas só do fim do
/// arquivo (a primeira linha, cortada no meio, é descartada). Sessão fora dos projetos cadastrados ou
/// que não dá para ler devolve a lista vazia.
pub fn recent_lines(
    path: &Path,
    agent: Agent,
    id: &str,
    cwd: Option<&str>,
    projects: &[String],
) -> Vec<crate::session_stats::ActiveLine> {
    if !cwd.is_some_and(|cwd| inside_projects(cwd, projects)) {
        return Vec::new();
    }
    let Ok(tail) = read_tail(path, ACTIVE_TAIL_BYTES) else { return Vec::new() };
    let Ok(events) = parse_conversation(io::Cursor::new(tail), agent, id, is_child_file(agent, path)) else { return Vec::new() };
    let mut lines: Vec<_> = events.into_iter().filter_map(active_line).collect();
    lines.drain(..lines.len().saturating_sub(ACTIVE_LINES));
    lines
}

/// Horário da primeira linha com `timestamp` no começo do arquivo (até [`FOLDER_HEAD`]: a do Codex leva as instruções inteiras), para sessões que o
/// índice ainda não tem uso. Fora dos projetos cadastrados devolve `None`.
pub fn first_timestamp(path: &Path, cwd: Option<&str>, projects: &[String]) -> Option<chrono::DateTime<chrono::Utc>> {
    if !cwd.is_some_and(|cwd| inside_projects(cwd, projects)) {
        return None;
    }
    head_timestamp(path)
}

fn head_timestamp(path: &Path) -> Option<chrono::DateTime<chrono::Utc>> {
    let reader = BufReader::new(File::open(path).ok()?.take(FOLDER_HEAD));
    reader.split(b'\n').map_while(Result::ok).find_map(|line| {
        let row: Value = serde_json::from_slice(&line).ok()?;
        let ts = row["timestamp"].as_str().or_else(|| row["created_at"].as_str())?;
        chrono::DateTime::parse_from_rfc3339(ts).ok().map(|t| t.with_timezone(&chrono::Utc))
    })
}

/// Os últimos `max` bytes do arquivo, a partir da primeira linha inteira.
fn read_tail(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    use std::io::{Seek, SeekFrom};
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    // Lê um byte antes do corte: se ele for `\n`, a primeira linha do trecho já está inteira e fica.
    let start = len.saturating_sub(max).saturating_sub(u64::from(len > max));
    file.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity((len - start) as usize);
    file.take(len - start).read_to_end(&mut buf)?;
    if start > 0 {
        let cut = buf.iter().position(|b| *b == b'\n').map_or(buf.len(), |i| i + 1);
        buf.drain(..cut);
    }
    Ok(buf)
}

/// Evento da conversa como linha curta do mural; raciocínio, resultados sem erro e avisos da CLI ([`shown`]) ficam de fora.
fn active_line(event: ConversationEvent) -> Option<crate::session_stats::ActiveLine> {
    use crate::session_stats::{ActiveLine, ActiveLineKind as Kind};
    let (kind, text) = match event.kind {
        ConversationKind::UserMessage { text, parts, .. } => (Kind::User, shown(&text, &parts)?),
        ConversationKind::Message { text } => (Kind::Agent, text),
        ConversationKind::ToolCall { name, input, .. } => {
            let text = match tool_summary(&input) {
                Some(arg) => format!("{name} {arg}"),
                None => name,
            };
            (Kind::Tool, text)
        }
        ConversationKind::ToolResult { output, is_error: true, .. } => (Kind::Error, output),
        ConversationKind::ToolResult { .. } | ConversationKind::Thinking { .. } | ConversationKind::Script { .. } => return None,
    };
    let text = short_line(&text);
    if text.is_empty() {
        return None;
    }
    let at = event.ts.and_then(|ts| chrono::DateTime::parse_from_rfc3339(&ts).ok()).map(|t| t.with_timezone(&chrono::Utc));
    Some(ActiveLine { kind, text, at })
}

/// Argumento principal de uma ferramenta (comando, arquivo, padrão...), se houver um óbvio.
fn tool_summary(input: &Value) -> Option<String> {
    // Os com maiúscula são do Antigravity.
    const KEYS: [&str; 17] = [
        "command", "cmd", "CommandLine", "file_path", "TargetFile", "AbsolutePath", "Path", "path", "pattern", "Query", "query", "url",
        "description", "prompt", "message", "name", "to",
    ];
    let value = match input {
        Value::String(_) => input,
        Value::Object(map) => KEYS.iter().find_map(|key| map.get(*key).filter(|v| !v.is_null()))?,
        _ => return None,
    };
    let text = match value {
        Value::String(text) => text.clone(),
        // Codex `shell`: `["bash", "-lc", "comando"]`; o último item é o comando.
        Value::Array(parts) => match parts.last()?.as_str() {
            Some(last) if parts.len() == 3 && parts[1] == "-lc" => last.to_owned(),
            _ => parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
        },
        other => other.to_string(),
    };
    Some(text).filter(|t| !t.trim().is_empty())
}

/// Texto numa linha só (espaços e quebras viram um espaço), cortado em [`ACTIVE_TEXT_CHARS`].
fn short_line(text: &str) -> String {
    let mut out = String::new();
    for (i, word) in text.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() > ACTIVE_TEXT_CHARS {
            break;
        }
    }
    if out.chars().count() > ACTIVE_TEXT_CHARS {
        out = out.chars().take(ACTIVE_TEXT_CHARS - 1).collect::<String>().trim_end().to_owned();
        out.push('…');
    }
    out
}

/// Codex: `agent_message` (pai ↔ subagente). O cabeçalho é texto (`Message Type`, `Sender`, `Payload:`);
/// do pai para o filho o conteúdo vem cifrado.
fn codex_agent_message(payload: &Value) -> Option<ConversationKind> {
    let parts = payload["content"].as_array()?;
    let text: String = parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n");
    let encrypted = parts.iter().any(|p| p["type"] == "encrypted_content");
    let body = text.split_once("Payload:").map_or(text.as_str(), |(_, rest)| rest);
    let report = text.contains("Message Type: FINAL_ANSWER");
    let from = payload["author"].as_str().unwrap_or("?");
    Some(agent_message(from, report, body, encrypted && body.trim().is_empty()))
}

/// Oh My Pi: mensagens de outros agents que chegam como `custom_message`: IRC (`irc:incoming`) e o
/// resultado de um subagente ou worker (`async-result` com `<task-result>` ou `<vibe-turn>`). Os outros
/// avisos do Oh My Pi (jobs em segundo plano, ferramentas, diagnósticos) ficam de fora, como antes.
fn omp_custom_message(row: &Value) -> Option<ConversationKind> {
    let content = row["content"].as_str()?;
    match row["customType"].as_str()? {
        "irc:incoming" => {
            let from = row["details"]["from"].as_str().map(str::to_owned).or_else(|| {
                let start = content.find("from agent `")? + "from agent `".len();
                Some(content[start..].split('`').next()?.to_owned())
            })?;
            let body = row["details"]["message"].as_str().map(str::to_owned).unwrap_or_else(|| {
                let text = content.trim().trim_start_matches("<irc>").trim_end_matches("</irc>");
                text.split_once("\n\n").map_or(text, |(_, rest)| rest).to_owned()
            });
            // O texto repete o remetente no começo ("SemanticPipeline: …").
            let body = body.trim().strip_prefix(&format!("{from}: ")).unwrap_or(body.trim()).to_owned();
            Some(agent_message(&from, false, &body, false))
        }
        "async-result" => {
            let (tag, name, inner) = if content.contains("<task-result") {
                ("<task-result", "id", "output")
            } else if content.contains("<vibe-turn") {
                ("<vibe-turn", "session", "response")
            } else {
                return None;
            };
            let open = &content[content.find(tag)?..];
            let attr = format!(" {name}=\"");
            let start = open.find(&attr)? + attr.len();
            let from = &open[start..start + open[start..].find('"')?];
            let body_start = open.find(&format!("<{inner}"))?;
            let body = &open[body_start..];
            let body = &body[body.find('>')? + 1..];
            let body = body.split(&format!("</{inner}>")).next().unwrap_or(body);
            Some(agent_message(from, true, body, false))
        }
        _ => None,
    }
}

fn parse_conversation(reader: impl BufRead, agent: Agent, id: &str, child: bool) -> io::Result<Vec<ConversationEvent>> {
    let mut parser = ConversationParser::new(agent, id, child);
    // Em bytes: uma linha com UTF-8 inválido (como a última, cortada no teto de leitura da busca no meio de um
    // caractere) só fica de fora; `lines()` devolveria erro e a conversa inteira se perderia.
    for line in reader.split(b'\n') {
        if let Ok(row) = serde_json::from_slice::<Value>(&line?) {
            parser.push(&row);
        }
    }
    Ok(parser.finish())
}

/// Monta a conversa a partir das linhas do log.
struct ConversationParser<'a> {
    agent: Agent,
    id: &'a str,
    child: bool,
    events: Vec<ConversationEvent>,
    /// Chamadas do Antigravity que ainda esperam a saída, na ordem (o transcript não liga uma à outra por id).
    pending: std::collections::VecDeque<String>,}

impl<'a> ConversationParser<'a> {
    fn new(agent: Agent, id: &'a str, child: bool) -> Self {
        Self { agent, id, child, events: Vec::new(), pending: Default::default() }
    }

    fn finish(self) -> Vec<ConversationEvent> {
        self.events
    }

    fn push(&mut self, row: &Value) {
        let (agent, id, child) = (self.agent, self.id, self.child);
        // O Antigravity grava o horário em `created_at`.
        let ts = row["timestamp"].as_str().or_else(|| row["created_at"].as_str());
        let timestamp = |kind| ConversationEvent {
            ts: ts.map(str::to_owned),
            kind,
        };
        match agent {
            Agent::ClaudeCode => {
                // `isMeta` de outro agent (outra sessão, o pai do subagente) é mensagem; as demais são internas.
                let from_agent = matches!(row["origin"]["kind"].as_str(), Some("peer" | "coordinator"));
                // `isCompactSummary`: o resumo que a compactação grava no papel do usuário, que a própria CLI esconde.
                if (!child && (row["sessionId"] != id || row["isSidechain"] == true))
                    || (row["isMeta"] == true && !from_agent)
                    || row["isCompactSummary"] == true
                {
                    return;
                }
                let role = row["type"].as_str();
                let content = &row["message"]["content"];
                if !matches!(role, Some("user" | "assistant")) {
                    return;
                }
                // Cada mensagem sai no lugar do texto dela: a mesma linha pode trazer o resultado de uma ferramenta antes ou depois.
                let mut said = Vec::new().into_iter().peekable();
                if role == Some("user") {
                    said = user_messages(content, "image", claude_by(row, child), claude_typed).into_iter().peekable();
                } else if let Some(text) = content.as_str().and_then(agent_text) {
                    self.events.push(timestamp(text));
                }
                if let Some(parts) = content.as_array() {
                    for (at, part) in parts.iter().enumerate() {
                        self.events.extend(said.next_if(|(place, _)| *place == at).map(|(_, kind)| timestamp(kind)));
                        self.events.extend(claude_scripts::script_of(part).map(timestamp));
                        let kind = match part["type"].as_str() {
                            Some("text") if role == Some("assistant") => part["text"].as_str().and_then(agent_text),
                            // Como na conversa ao vivo: é a fala do agent no meio do turno.
                            Some("thinking") if crate::adapters::claude::is_speech(row, part) => part["thinking"].as_str().and_then(agent_text),
                            Some("thinking") => part["thinking"].as_str().map(|text| ConversationKind::Thinking { text: text.to_owned() }),
                            Some("tool_use") => tool_call(part, "id", "input").map(|kind| claude_scripts::with_script(kind, row)),
                            Some("tool_result") => tool_result(part, "tool_use_id", "content", "is_error")
                                .map(|kind| claude_scripts::with_patch(with_virtual_output(kind, row), row)),
                            _ => None,
                        };
                        if let Some(kind) = kind {
                            self.events.push(timestamp(kind));
                        }
                    }
                }
                self.events.extend(said.map(|(_, kind)| timestamp(kind)));
            }
            Agent::Codex if row["type"] == "response_item" => {
                let payload = &row["payload"];
                let kind = match payload["type"].as_str() {
                    Some("agent_message") => codex_agent_message(payload),
                    Some("message") => {
                        let user = payload["role"] == "user";
                        if !user && payload["role"] != "assistant" {
                            return;
                        }
                        let content = &payload["content"];
                        if user {
                            let typed = |text| (!codex_injected(text)).then_some(Cow::Borrowed(text));
                            self.events.extend(user_messages(content, "input_image", By::Unknown, typed).into_iter().map(|(_, kind)| timestamp(kind)));
                        } else {
                            let texts = content.as_array().into_iter().flatten().filter_map(|part| part["text"].as_str());
                            self.events.extend(texts.filter_map(agent_text).map(timestamp));
                        }
                        return;
                    }
                    Some("function_call") => tool_call(payload, "call_id", "arguments"),
                    Some("custom_tool_call") => tool_call(payload, "call_id", "input"),
                    Some("function_call_output" | "custom_tool_call_output") => tool_result(payload, "call_id", "output", "is_error").map(codex_failure),
                    // O resumo do raciocínio, quando pedido: sem ele, a linha só tem o conteúdo cifrado.
                    Some("reasoning") => {
                        let summary: Vec<&str> = payload["summary"].as_array().into_iter().flatten().filter_map(|part| part["text"].as_str()).collect();
                        Some(summary.join("\n")).filter(|text| !text.trim().is_empty()).map(|text| ConversationKind::Thinking { text })
                    }
                    // A busca que o próprio modelo faz vem numa linha só, sem id de chamada nem resultado.
                    Some("web_search_call") => {
                        let action = &payload["action"];
                        // O arquivo é lido aos pedaços: a contagem sozinha se repetiria.
                        let Some(query) = ["query", "url"].iter().find_map(|key| action[*key].as_str()).filter(|q| !q.trim().is_empty()) else { return };
                        let id = payload["id"].as_str().map_or_else(|| format!("web-{}-{}", row["timestamp"].as_str().unwrap_or_default(), self.events.len()), str::to_owned);
                        let input = serde_json::json!({ "query": query });
                        self.events.push(timestamp(ConversationKind::ToolCall { id: id.clone(), name: "web_search".into(), input, script: None }));
                        Some(ConversationKind::ToolResult { id, output: String::new(), is_error: payload["status"] == "failed", patch: None })
                    }
                    _ => None,
                };
                if let Some(kind) = kind {
                    self.events.push(timestamp(kind));
                }
            }
            Agent::Omp if row["type"] == "custom_message" => {
                if let Some(kind) = omp_custom_message(row) {
                    self.events.push(timestamp(kind));
                }
            }
            Agent::Omp if row["type"] == "message" => {
                let message = &row["message"];
                let role = message["role"].as_str();
                if role == Some("toolResult") {
                    if let Some(mut kind) = tool_result(message, "toolCallId", "content", "isError") {
                        if let ConversationKind::ToolResult { patch, is_error: false, .. } = &mut kind && message["toolName"] == "edit" {
                            *patch = crate::adapters::omp::edit_patch(&message["details"]);
                        }
                        self.events.push(timestamp(kind));
                    }
                    return;
                }
                let user = role == Some("user");
                if !user && role != Some("assistant") {
                    return;
                }
                if user {
                    let by = match message["attribution"].as_str() {
                        Some("user") => By::Human,
                        Some("agent") => By::Agent,
                        _ => By::Unknown,
                    };
                    self.events.extend(user_messages(&message["content"], "image", by, |text| Some(Cow::Borrowed(text))).into_iter().map(|(_, kind)| timestamp(kind)));
                    return;
                }
                if let Some(kind) = message["content"].as_str().and_then(agent_text) {
                    self.events.push(timestamp(kind));
                }
                for part in message["content"].as_array().map(Vec::as_slice).unwrap_or_default() {
                    let kind = match part["type"].as_str() {
                        Some("text") => part["text"].as_str().and_then(agent_text),
                        Some("thinking") => part["thinking"].as_str()
                            .filter(|text| !text.trim().is_empty())
                            .map(|text| ConversationKind::Thinking { text: text.to_owned() }),
                        Some("toolCall") => tool_call(part, "id", "arguments"),
                        _ => None,
                    };
                    if let Some(kind) = kind {
                        self.events.push(timestamp(kind));
                    }
                }
            }
            Agent::Agy => {
                let mut kinds = Vec::new();
                agy::push(row, &mut self.pending, &mut kinds);
                self.events.extend(kinds.into_iter().map(timestamp));
            }
            _ => {}
        }
    }
}

/// Um texto que o Codex grava no papel do usuário e a pessoa não escreveu: o ambiente, o AGENTS.md do projeto, a skill citada e
/// as marcas em volta de uma imagem.
fn codex_injected(text: &str) -> bool {
    const TAGS: [&str; 6] =
        ["<environment_context>", "<recommended_plugins>", "<user_memory>", "<user_instructions>", "<turn_aborted>", "<skill>"];
    let text = text.trim();
    TAGS.iter().any(|tag| text.starts_with(tag))
        || (text.starts_with("# AGENTS.md instructions") && text.contains("<INSTRUCTIONS>"))
        || (text.starts_with("<image name=") && text.ends_with('>') && !text.contains('\n'))
        || text == "</image>"
}

/// Quem o Claude Code diz que escreveu a linha (`origin.kind`). No subagente, sem a marca, foi o agent que o abriu.
fn claude_by(row: &Value, child: bool) -> By {
    match row["origin"]["kind"].as_str() {
        Some("human") => By::Human,
        Some("peer" | "coordinator") => By::Agent,
        Some("task-notification" | "auto-continuation") => By::Cli,
        None if child => By::Agent,
        _ => By::Unknown,
    }
}

/// As mensagens de uma linha do papel do usuário. `typed`: o texto como a pessoa o digitou, ou `None` no que não é mensagem.
fn user_messages<'a>(content: &'a Value, image: &str, by: By, typed: impl Fn(&'a str) -> Option<Cow<'a, str>>) -> Vec<(usize, ConversationKind)> {
    let parts = content.as_array().map(Vec::as_slice).unwrap_or_default();
    let texts = parts.iter().enumerate().filter_map(|(at, part)| Some((at, part["text"].as_str()?)));
    let texts: Vec<(usize, Cow<str>)> = content.as_str().map(|text| (0, text)).into_iter().chain(texts).filter_map(|(at, text)| Some((at, typed(text)?))).collect();
    let images: Vec<usize> = parts.iter().enumerate().filter(|(_, part)| part["type"] == image).map(|(at, _)| at).collect();
    messages(texts.iter().map(|(at, text)| (*at, text.as_ref())), &images, by)
}

/// Quem pediu o que vem depois desta linha, se ela é um pedido: `Some(None)` quando não se sabe de quem. Um bloco da CLI sem texto não
/// muda de quem é o uso. `child`: o arquivo é de um subagente; a linha de um, num arquivo que não é dele, não conta.
pub(crate) fn asked(agent: Agent, child: bool, row: &Value) -> Option<Option<MessageOrigin>> {
    let content = match agent {
        Agent::ClaudeCode if row["type"] == "user" => &row["message"]["content"],
        Agent::Codex if row["type"] == "response_item" && (row["payload"]["role"] == "user" || row["payload"]["type"] == "agent_message") => &row["payload"]["content"],
        Agent::Omp if row["type"] == "custom_message" || row["message"]["role"] == "user" => &Value::Null,
        Agent::Agy if row["type"] == "USER_INPUT" => &Value::Null,
        _ => return None,
    };
    // O resultado de uma ferramenta também vem no papel do usuário, e pode ser enorme.
    if content.as_array().is_some_and(|parts| parts.iter().all(|part| part["type"] == "tool_result")) {
        return None;
    }
    let mut parser = ConversationParser::new(agent, row["sessionId"].as_str().unwrap_or_default(), child);
    parser.push(row);
    parser.events.into_iter().find_map(|event| match event.kind {
        ConversationKind::UserMessage { text, parts, origin } if !text.trim().is_empty() || !parts.iter().all(|part| matches!(part, MessagePart::Context { .. })) => Some(origin),
        _ => None,
    })
}

/// O Codex não marca a falha de uma ferramenta: ela só está na primeira linha da saída (`Script failed`).
fn codex_failure(kind: ConversationKind) -> ConversationKind {
    match kind {
        ConversationKind::ToolResult { id, output, is_error, patch } => {
            let is_error = is_error || output.starts_with("Script failed");
            ConversationKind::ToolResult { id, output, is_error, patch }
        }
        kind => kind,
    }
}

/// Uma mensagem do usuário do Claude Code como a pessoa a digitou. Um comando de barra fica gravado em marcas
/// (`<command-name>`, `<command-args>`): vira `/nome argumentos`. `None`: a saída de um comando local, ou um comando local
/// sem argumentos (`/clear`, `/model`), que não é um pedido. O de uma skill ou comando do projeto começa pelo
/// `<command-message>` e fica mesmo sem argumentos (`/init`).
fn claude_typed(text: &str) -> Option<Cow<'_, str>> {
    let marks = text.trim_start();
    if marks.starts_with("<local-command-") {
        return None;
    }
    let local = marks.starts_with("<command-name>");
    let tag = |name: &str| {
        let (_, rest) = marks.split_once(&format!("<{name}>"))?;
        rest.split_once(&format!("</{name}>")).map(|(value, _)| value.trim())
    };
    let command = tag("command-name").filter(|c| !c.is_empty() && (local || marks.starts_with("<command-message>")));
    let Some(command) = command else { return Some(Cow::Borrowed(text)) };
    let args = tag("command-args").unwrap_or_default();
    if local && args.is_empty() {
        return None;
    }
    let slash = if command.starts_with('/') { "" } else { "/" };
    Some(Cow::Owned(format!("{slash}{command} {args}").trim_end().to_owned()))
}

fn agent_text(text: &str) -> Option<ConversationKind> {
    (!text.trim().is_empty()).then(|| ConversationKind::Message { text: text.to_owned() })
}

fn tool_call(row: &Value, id: &str, input: &str) -> Option<ConversationKind> {
    let input = &row[input];
    Some(ConversationKind::ToolCall {
        id: row[id].as_str()?.to_owned(),
        name: row["name"].as_str()?.to_owned(),
        input: if let Some(text) = input.as_str() {
            serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()))
        } else {
            input.clone()
        },
        script: None,
    })
}

fn tool_result(row: &Value, id: &str, output: &str, error: &str) -> Option<ConversationKind> {
    let result = &row[output];
    let output = match result {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        // Imagem vira uma nota, nunca o base64 no texto.
        Value::Array(_) => {
            let (mut text, images) = crate::adapters::tool_content(result);
            for _ in images {
                if !text.is_empty() { text.push('\n'); }
                text.push_str("[imagem]");
            }
            text
        }
        value => value.to_string(),
    };
    Some(ConversationKind::ToolResult {
        id: row[id].as_str()?.to_owned(),
        output,
        is_error: row[error] == true,
        patch: None,
    })
}

/// Claude Code em Code Mode: a chamada feita de dentro do script vira linhas `isVirtual`, com o
/// `tool_result` vazio e a saída só em `toolUseResult`.
fn with_virtual_output(kind: ConversationKind, row: &Value) -> ConversationKind {
    match kind {
        ConversationKind::ToolResult { id, output, is_error, patch } if output.is_empty() && row["isVirtual"] == true => {
            ConversationKind::ToolResult { id, output: virtual_output(&row["toolUseResult"]), is_error, patch }
        }
        kind => kind,
    }
}

/// Texto de um `toolUseResult`. O de uma edição repete o arquivo inteiro: fica só o caminho dele.
fn virtual_output(result: &Value) -> String {
    if let Some(stdout) = result["stdout"].as_str() {
        let stderr = result["stderr"].as_str().unwrap_or_default().trim();
        return [stdout.trim_end(), stderr].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
    }
    if let Some(text) = result["file"]["content"].as_str().or_else(|| result["filePath"].as_str()).or_else(|| result.as_str()) {
        return text.to_owned();
    }
    match result {
        Value::Null => String::new(),
        Value::Array(parts) if !parts.is_empty() && parts.iter().all(|part| part["text"].is_string()) => {
            parts.iter().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n")
        }
        value => value.to_string(),
    }
}

/// Quanto do fim da conversa é lido antes de percorrê-la inteira atrás do modo.
const MODE_TAIL_BYTES: u64 = 1024 * 1024;

/// A sessão do Claude Code em `path` está em Code Mode: vale a última linha `repl-mode`.
pub(crate) fn claude_code_mode(path: &Path) -> bool {
    // As linhas do modo são curtas e começam pelo tipo; as outras nem passam pelo JSON.
    let mode = |line: &[u8]| {
        let row: Value = line.starts_with(br#"{"type":"repl-mode""#).then(|| serde_json::from_slice(line).ok()).flatten()?;
        Some(row["replMode"] == true)
    };
    // A CLI repete o modo a cada turno: quase sempre a última linha está no fim, e a conversa pode ter centenas de megabytes.
    if let Ok(tail) = read_tail(path, MODE_TAIL_BYTES)
        && let Some(on) = tail.split(|b| *b == b'\n').rev().find_map(mode)
    {
        return on;
    }
    let Ok(file) = fs::File::open(path) else { return false };
    io::BufReader::new(file).split(b'\n').map_while(Result::ok).filter_map(|line| mode(&line)).last().unwrap_or(false)
}

/// Limites da busca nas sessões: só as mais recentes, só o começo de arquivos enormes e um
/// tempo máximo, para não travar em históricos grandes.
const SEARCH_MAX_SESSIONS: usize = 400;
const SEARCH_MAX_BYTES: u64 = 16 * 1024 * 1024;
const SEARCH_TIME_LIMIT: Duration = Duration::from_secs(4);
const MAX_SNIPPETS: usize = 3;
const SNIPPET_BEFORE: usize = 50;
const SNIPPET_AFTER: usize = 110;

/// Minúscula e sem acento, sempre um caractere por caractere (as posições continuam valendo
/// no texto original).
pub(crate) fn fold(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        c if c.is_whitespace() => ' ',
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ł' | 'ľ' | 'ĺ' | 'ļ' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'ţ' | 'ť' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        c => c,
    }
}

/// Palavras e frases entre aspas da busca, já normalizadas; vazio se não sobrar nenhuma.
fn search_terms(query: &str) -> Vec<Vec<char>> {
    let mut terms: Vec<Vec<char>> = Vec::new();
    for part in crate::store::phrases(query) {
        match part {
            crate::store::Quoted::Phrase(phrase) if phrase.contains(char::is_alphanumeric) => {
                terms.push(phrase.split_whitespace().collect::<Vec<_>>().join(" ").chars().map(fold).collect());
            }
            crate::store::Quoted::Phrase(_) => {}
            crate::store::Quoted::Loose(text) => {
                let words = text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty());
                terms.extend(words.map(|w| w.chars().map(fold).collect()));
            }
        }
    }
    terms.truncate(12);
    terms
}

/// Intervalos (em caracteres) onde alguma palavra aparece, ordenados e sem sobreposição. Marca em `found` as que apareceram.
fn matches(folded: &[char], terms: &[Vec<char>], found: &mut [bool]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    for (term, found) in terms.iter().zip(found) {
        if term.is_empty() || term.len() > folded.len() {
            continue;
        }
        let mut i = 0;
        while i + term.len() <= folded.len() {
            if folded[i..i + term.len()] == term[..] {
                ranges.push((i, i + term.len()));
                *found = true;
                i += term.len();
            } else {
                i += 1;
            }
        }
    }
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// Trecho em volta do primeiro resultado, com cada ocorrência marcada.
fn snippet(text: &[char], ranges: &[(usize, usize)]) -> String {
    let first = ranges[0].0;
    let start = first.saturating_sub(SNIPPET_BEFORE);
    let end = (first + SNIPPET_AFTER).min(text.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    let mut at = start;
    for &(from, to) in ranges.iter().filter(|(from, _)| *from >= start && *from < end) {
        out.extend(&text[at..from]);
        out.push(MARK_START);
        out.extend(&text[from..to]);
        out.push(MARK_END);
        at = to;
    }
    if at < end {
        out.extend(&text[at..end]);
    }
    if end < text.len() {
        out.push('…');
    }
    out
}

/// Textos de uma conversa que entram na busca: o que a pessoa e os agents escreveram e os nomes
/// das ferramentas usadas.
fn searchable_texts(events: Vec<ConversationEvent>) -> impl Iterator<Item = String> {
    events.into_iter().filter_map(|event| match event.kind {
        ConversationKind::UserMessage { text, parts, .. } => shown(&text, &parts),
        ConversationKind::Message { text } => Some(text),
        ConversationKind::ToolCall { name, .. } => Some(name),
        _ => None,
    })
}

fn search_session(session: &Session, path: &Path, terms: &[Vec<char>]) -> io::Result<Option<Vec<String>>> {
    let reader = BufReader::new(File::open(path)?.take(SEARCH_MAX_BYTES));
    let events = parse_conversation(reader, session.agent, &session.id, false)?;
    let mut found = vec![false; terms.len()];
    let mut snippets = Vec::new();
    for text in session.title.clone().into_iter().chain(searchable_texts(events)) {
        let folded: Vec<char> = text.chars().map(fold).collect();
        let ranges = matches(&folded, terms, &mut found);
        if ranges.is_empty() {
            continue;
        }
        if snippets.len() < MAX_SNIPPETS {
            // O título costuma repetir o primeiro prompt: trecho igual só aparece uma vez.
            // Numa linha só, como o título.
            let text = snippet(&text.chars().collect::<Vec<char>>(), &ranges).split_whitespace().collect::<Vec<_>>().join(" ");
            if !snippets.contains(&text) {
                snippets.push(text);
            }
        }
        if snippets.len() == MAX_SNIPPETS && found.iter().all(|f| *f) {
            break;
        }
    }
    Ok(found.iter().all(|f| *f).then_some(snippets))
}

/// O id da conversa no nome de um arquivo do Codex, sem o da volta ([`codex_rollout`]).
fn codex_id(stem: &str) -> Option<&str> {
    let id = stem.strip_prefix("rollout-")?.get("YYYY-MM-DDTHH-MM-SS-".len()..)?;
    id.split('_').next().filter(|id| !id.is_empty())
}

/// Nome do arquivo da sessão `id` do Codex: `rollout-<data>-<id>.jsonl`, ou `rollout-<data>-<id>_<rollout>.jsonl`, que ele
/// abre quando a conversa volta a um ponto anterior. A data vem antes do id, então o último na ordem do nome é o mais novo.
fn codex_rollout(id: &str) -> impl Fn(&str) -> bool {
    let (whole, rewound) = (format!("-{id}"), format!("-{id}_"));
    move |name| {
        let stem = name.strip_prefix("rollout-").and_then(|name| name.strip_suffix(".jsonl"));
        stem.is_some_and(|stem| stem.ends_with(&whole) || stem.contains(&rewound))
    }
}

/// Quanto do fim da sessão do Codex é lido para achar os limites mais recentes.
const LIMITS_TAIL_BYTES: u64 = 512 * 1024;

/// Limites, plano e modelo mais recentes da sessão `thread_id` do Codex, do arquivo mais novo dela: voltar a conversa abre
/// outro, em qualquer dia. Lê o fim do arquivo, e mais dele só enquanto não acha o modelo: o Codex o escreve no começo do
/// turno, e um turno longo passa da primeira leitura. `since`: o começo do turno; o contexto medido antes dele é de outro turno
/// e fica de fora.
pub fn codex_turn(codex_home: &Path, thread_id: &str, since: Option<chrono::DateTime<chrono::Utc>>) -> Option<crate::adapters::TurnExtras> {
    if thread_id.is_empty() || thread_id.contains(['/', '\\', '.']) {
        return None;
    }
    let path = find_file(&codex_home.join("sessions"), 3, &codex_rollout(thread_id))?;
    let len = fs::metadata(&path).ok()?.len();
    let mut max = LIMITS_TAIL_BYTES;
    loop {
        let turn = codex_turn_tail(&read_tail(&path, max).ok()?, since);
        if turn.model.is_some() || max >= len {
            return Some(turn);
        }
        max = max.saturating_mul(4);
    }
}

/// O que [`codex_turn`] tira de um trecho do fim da sessão, da última linha para a primeira.
fn codex_turn_tail(tail: &[u8], since: Option<chrono::DateTime<chrono::Utc>>) -> crate::adapters::TurnExtras {
    let text = String::from_utf8_lossy(tail);
    let mut turn = crate::adapters::TurnExtras::default();
    let mut limits_seen = false;
    for line in text.lines().rev() {
        let wants_limits = !limits_seen && line.contains("\"rate_limits\"");
        let wants_model = turn.model.is_none() && line.contains("\"turn_context\"");
        let wants_usage = turn.session_tokens.is_none() && line.contains("\"total_token_usage\"");
        if !wants_limits && !wants_model && !wants_usage {
            continue;
        }
        let Ok(row) = serde_json::from_str::<Value>(line) else { continue };
        let payload = &row["payload"];
        if wants_limits && payload["rate_limits"].is_object() {
            limits_seen = true;
            let limits = &payload["rate_limits"];
            turn.plan = limits["plan_type"].as_str().filter(|p| !p.is_empty()).map(str::to_owned);
            turn.limits = parse_codex_limits(limits);
        }
        if wants_model && row["type"] == "turn_context" {
            turn.model = payload["model"].as_str().filter(|m| !m.is_empty()).map(str::to_owned);
        }
        let info = &payload["info"];
        if wants_usage && let Some(total) = crate::adapters::codex_tokens(&info["total_token_usage"]) {
            turn.session_tokens = Some(total);
            let at = || row["timestamp"].as_str().and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok());
            turn.context = info["last_token_usage"]["total_tokens"].as_u64()
                .filter(|_| since.is_none_or(|since| at().is_some_and(|at| at >= since)))
                .map(|used| crate::model::ContextUse { used, window: info["model_context_window"].as_u64(), limit: None });
        }
        if limits_seen && turn.model.is_some() && turn.session_tokens.is_some() {
            break;
        }
    }
    turn
}

/// Imagens que o `image_gen` do Codex gravou em `generated_images/<sessão>/` a partir de `since` (o começo do
/// turno), da mais antiga à mais nova, até [`crate::adapters::MAX_TOOL_IMAGES`]. O `codex exec --json` não manda
/// essas imagens no stream: sem isto, a conversa só vê o caminho que o agent citar. Leitura sem seguir link
/// (a pasta é da CLI, e o agent pode mexer nela); o tipo e o tamanho são conferidos de novo por quem grava.
pub fn codex_generated_images(
    codex_home: &Path,
    thread_id: &str,
    since: chrono::DateTime<chrono::Utc>,
) -> Vec<crate::adapters::GeneratedImage> {
    use base64::Engine;
    if thread_id.is_empty() || thread_id.contains(['/', '\\', '.']) {
        return Vec::new();
    }
    let Ok(home) = crate::paths::canonicalize(codex_home) else { return Vec::new() };
    let dir = home.join("generated_images").join(thread_id);
    let Ok(folder) = crate::nofollow::Dir::open(&dir) else { return Vec::new() };
    let Ok(entries) = folder.entries() else { return Vec::new() };
    // Um segundo de folga: o relógio do arquivo e o do daemon não andam juntos.
    let since = std::time::SystemTime::from(since) - Duration::from_secs(1);
    let limit = crate::manager::MAX_ATTACHMENT_BYTES as u64;
    let mut found: Vec<_> = entries
        .flatten()
        .filter(|(name, kind)| {
            *kind == crate::nofollow::Kind::File
                && Path::new(name).extension().and_then(|e| e.to_str())
                    .is_some_and(|e| ["png", "jpg", "jpeg", "webp", "gif", "avif", "svg"].contains(&e.to_ascii_lowercase().as_str()))
        })
        .filter_map(|(name, _)| {
            let file = folder.open_regular(&name).ok()??;
            let meta = file.metadata().ok()?;
            let modified = meta.modified().ok()?;
            (modified >= since && meta.len() <= limit).then_some((modified, name, file))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    found
        .into_iter()
        .filter_map(|(_, name, file)| {
            let mut bytes = Vec::new();
            file.take(limit + 1).read_to_end(&mut bytes).ok()?;
            // A pasta é da sessão local da CLI: SVG vale.
            let mime = crate::images::mime(&bytes, crate::images::Svg::Accept)?;
            Some(crate::adapters::GeneratedImage {
                path: dir.join(&name).display().to_string(),
                image: crate::model::ToolImage {
                    name: String::new(),
                    mime: mime.to_owned(),
                    data: Some(base64::engine::general_purpose::STANDARD.encode(&bytes)),
                    source_path: None,
                },
            })
        })
        .take(crate::adapters::MAX_TOOL_IMAGES)
        .collect()
}

/// `rate_limits` de um `token_count` do Codex: janelas `primary` e `secondary`.
pub(crate) fn parse_codex_limits(v: &Value) -> Option<Vec<crate::model::UsageLimit>> {
    use crate::model::{LimitStatus, UsageLimit};
    let limits: Vec<_> = ["primary", "secondary"]
        .iter()
        .filter_map(|key| {
            let w = v.get(key).filter(|w| w.is_object())?;
            let used = w["used_percent"].as_f64()?;
            let window = match w["window_minutes"].as_u64() {
                Some(300) => "five_hour".to_owned(),
                Some(10080) => "weekly".to_owned(),
                Some(m) => format!("{m}m"),
                None => (*key).to_owned(),
            };
            let resets_at = w["resets_at"]
                .as_i64()
                .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
                .or_else(|| {
                    // Valor fora da faixa (linha corrompida) não pode derrubar a leitura: `seconds` e `+` dão panic.
                    let s = chrono::Duration::try_seconds(w["resets_in_seconds"].as_i64()?)?;
                    chrono::Utc::now().checked_add_signed(s)
                });
            Some(UsageLimit {
                window,
                used_percent: Some(used.clamp(0.0, 100.0)),
                resets_at,
                status: if used >= 100.0 { LimitStatus::Rejected } else { LimitStatus::Allowed },
            })
        })
        .collect();
    (!limits.is_empty()).then_some(limits)
}

/// Pastas de histórico das CLIs: as do Claude Code (uma por conta, ver [`Homes::from_env`]),
/// `~/.codex` (ou `CODEX_HOME`), `~/.omp/agent` e `~/.gemini/antigravity-cli`.
#[derive(Debug, Clone)]
pub struct Homes {
    /// Pastas de configuração do Claude Code, uma por conta. A primeira é a que o daemon (e as
    /// tarefas) usa: `CLAUDE_CONFIG_DIR` ou `~/.claude`.
    pub claude: Vec<PathBuf>,
    pub codex: PathBuf,
    pub omp: PathBuf,
    /// `~/.gemini/antigravity-cli` ([`agy_home`]).
    pub agy: PathBuf,
}

impl Homes {
    pub fn from_env() -> Option<Self> {
        let home = crate::paths::home()?;
        let dir = |var: &str, default: PathBuf| {
            std::env::var_os(var).filter(|d| !d.is_empty()).map_or(default, PathBuf::from)
        };
        let primary = dir("CLAUDE_CONFIG_DIR", home.join(".claude"));
        let others = match std::env::var_os("AV_CLAUDE_HOMES").filter(|v| !v.is_empty()) {
            Some(list) => std::env::split_paths(&list).collect(),
            None => discover_claude_homes(&home),
        };
        Some(Self {
            claude: claude_homes(primary, others),
            codex: dir("CODEX_HOME", home.join(".codex")),
            omp: home.join(".omp").join("agent"),
            agy: home.join(".gemini").join("antigravity-cli"),
        })
    }
}

/// Procura um arquivo até `depth` níveis abaixo de `root`, dos nomes mais novos para os mais antigos.
fn find_file(root: &Path, depth: u8, matches: &dyn Fn(&str) -> bool) -> Option<PathBuf> {
    let mut entries: Vec<_> = fs::read_dir(root).ok()?.flatten().collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if path.is_dir() {
            if depth > 0 && let Some(found) = find_file(&path, depth - 1, matches) {
                return Some(found);
            }
        } else if matches(name) {
            return Some(path);
        }
    }
    None
}

/// Arquivo da sessão `id` da CLI: no Claude Code, `<pasta da conta>/projects/<pasta>/<id>.jsonl` (na conta
/// `claude_home`, ou em qualquer uma); no Codex, `sessions/AAAA/MM/DD/rollout-...-<id>.jsonl` ou, arquivada, em `archived_sessions/`; no Oh My Pi,
/// `sessions/<pasta>/<data>_<id>.jsonl`. Só lê nomes de pastas; `None` se não achar.
pub fn session_file(homes: &Homes, agent: Agent, id: &str, claude_home: Option<&Path>) -> Option<PathBuf> {
    if id.is_empty() || id.contains(['/', '\\']) || id.starts_with('.') {
        return None;
    }
    match agent {
        Agent::ClaudeCode => {
            let wanted = format!("{id}.jsonl");
            let homes: Vec<&Path> = match claude_home {
                Some(home) => vec![home],
                None => homes.claude.iter().map(PathBuf::as_path).collect(),
            };
            homes.into_iter().find_map(|home| find_file(&home.join("projects"), 1, &|n| n == wanted))
        }
        // Arquivar move o arquivo: sem olhar lá, a sessão que a lista mostra não teria arquivo.
        Agent::Codex => ["sessions", "archived_sessions"].iter().find_map(|dir| find_file(&homes.codex.join(dir), 3, &codex_rollout(id))),
        Agent::Omp => {
            let suffix = format!("_{id}.jsonl");
            find_file(&homes.omp.join("sessions"), 1, &|n| n.ends_with(&suffix))
        }
        Agent::Agy => Some(agy::transcript(&homes.agy, id)).filter(|path| path.is_file()),
    }
}

/// A origem das mensagens de uma sessão que é de uma tarefa nossa, pelo log dela: `asked` traz o texto e a origem de cada mensagem, na ordem. Só
/// vale onde o texto escrito casa.
pub(crate) fn origins_from_log(events: &mut [ConversationEvent], asked: Vec<(String, Option<MessageOrigin>)>) {
    let mut known: HashMap<String, std::collections::VecDeque<MessageOrigin>> = HashMap::new();
    for (text, origin) in asked {
        if let Some(origin) = origin.filter(|_| !text.trim().is_empty()) {
            known.entry(text.trim().to_owned()).or_default().push_back(origin);
        }
    }
    for event in events {
        if let ConversationKind::UserMessage { text, origin, .. } = &mut event.kind
            && let Some(found) = known.get_mut(text.trim()).and_then(std::collections::VecDeque::pop_front)
        {
            *origin = Some(found);
        }
    }
}

/// Eventos de um trecho da sessão `id`, para a conversa da tarefa aberta no terminal.
pub(crate) fn chunk_events(agent: Agent, id: &str, text: &str) -> Vec<ConversationEvent> {
    parse_conversation(io::Cursor::new(text.as_bytes()), agent, id, false).unwrap_or_default()
}

#[cfg(windows)]
pub(crate) mod windows;

/// Sessão que o processo `pid` da CLI usa agora (o `/clear` troca). Claude Code: `sessions/<pid>.json` da
/// conta; Codex e Oh My Pi: o arquivo de sessão que o processo, ou um filho dele, mantém aberto. Nunca
/// deduz pelo arquivo mais novo da pasta, que pode ser de outra sessão do usuário.
pub(crate) fn process_session(homes: &Homes, agent: Agent, pid: u32, claude_home: Option<&Path>) -> Option<String> {
    if agent == Agent::ClaudeCode {
        let home = claude_home.or(homes.claude.first().map(PathBuf::as_path))?;
        let row: Value = serde_json::from_slice(&fs::read(home.join("sessions").join(format!("{pid}.json"))).ok()?).ok()?;
        return (row["pid"] == pid).then(|| row["sessionId"].as_str().map(str::to_owned)).flatten();
    }
    // PENDENTE (Antigravity): o `agy` não mantém o transcript aberto; a sessão do processo não sai do `/proc`.
    if cfg!(windows) || agent == Agent::Agy {
        return None;
    }
    let root = fs::canonicalize(if agent == Agent::Codex { homes.codex.join("sessions") } else { homes.omp.join("sessions") }).ok()?;
    let mut pids = vec![pid];
    let mut i = 0;
    while i < pids.len() && i < 64 {
        let pid = pids[i];
        i += 1;
        for fd in fs::read_dir(format!("/proc/{pid}/fd")).into_iter().flatten().flatten() {
            let Ok(path) = fs::read_link(fd.path()) else { continue };
            let Some(stem) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".jsonl")) else { continue };
            if !path.starts_with(&root) { continue }
            let id = if agent == Agent::Codex { codex_id(stem) } else { stem.rsplit_once('_').map(|(_, id)| id) };
            if let Some(id) = id { return Some(id.to_owned()) }
        }
        let children = fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_default();
        pids.extend(children.split_whitespace().filter_map(|p| p.parse::<u32>().ok()));
    }
    None
}

/// O `CLAUDE_CONFIG_DIR` que faz o Claude Code usar a pasta de conta `dir`. `None` é a pasta padrão
/// (`~/.claude`), escolhida **tirando** a variável: com ela definida, a CLI lê o `.claude.json` de dentro
/// da pasta e não o `~/.claude.json`, onde ficam os servidores MCP e as preferências do usuário.
pub fn claude_config_env(dir: &Path) -> Option<&Path> {
    match crate::paths::home() {
        Some(home) if dir == home.join(".claude") => None,
        _ => Some(dir),
    }
}

/// Pastas das CLIs compartilhadas entre o [`crate::Manager`] e o [`SessionReader`] do daemon.
pub type SharedHomes = std::sync::Arc<std::sync::RwLock<Option<Homes>>>;

/// Outras contas do Claude Code na pasta do usuário: `~/.claude` e `~/.claude-*` (como a
/// `~/.claude-work` de um `CLAUDE_CONFIG_DIR=~/.claude-work claude`) que têm a pasta `projects`.
fn discover_claude_homes(home: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(home) else { return Vec::new() };
    let mut found: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_str().is_some_and(|n| n == ".claude" || n.starts_with(".claude-")))
        .map(|e| e.path())
        .filter(|p| p.join("projects").is_dir())
        .collect();
    found.sort();
    found
}

/// A pasta principal primeiro e as outras sem repetir (compara o caminho resolvido).
pub fn claude_homes(primary: PathBuf, others: Vec<PathBuf>) -> Vec<PathBuf> {
    let key = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let mut seen = std::collections::HashSet::new();
    std::iter::once(primary).chain(others).filter(|p| seen.insert(key(p))).collect()
}

/// Nome da conta do Claude Code de uma pasta de configuração: o nome da pasta sem o ponto
/// (`~/.claude` → `claude`, `~/.claude-work` → `claude-work`).
pub fn claude_account(home: &Path) -> String {
    let name = home.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match name.trim_start_matches('.') {
        "" => home.display().to_string(),
        trimmed => trimmed.to_owned(),
    }
}

/// Conta do Claude Code dona de um transcript (`<pasta>/projects/<projeto>/…`): a pasta acima de
/// `projects`, a mais próxima do arquivo.
pub fn claude_account_of(path: &Path) -> Option<String> {
    path.ancestors().skip(1).find(|a| a.file_name().is_some_and(|n| n == "projects")).and_then(Path::parent).map(claude_account)
}

/// Sessão dentro de um projeto cadastrado, com o arquivo, para o indexador de estatísticas.
#[derive(Debug, Clone)]
pub struct IndexableSession {
    pub agent: Agent,
    pub id: String,
    pub path: PathBuf,
    pub cwd: Option<String>,
    pub title: Option<String>,
    /// Sessão filha (subagente): o id da sessão que a criou.
    pub parent: Option<String>,
}

/// As sessões das CLIs dentro de `projects` (as mesmas que a lista de sessões mostra) e, logo
/// depois de cada uma, os subagentes dela, que a lista não mostra.
pub fn indexable_sessions(homes: &Homes, projects: Vec<String>) -> Vec<IndexableSession> {
    let (list, mut paths) = collect_sessions(&homes.claude, &homes.codex, &homes.omp, &homes.agy, &Roots::new(projects));
    let mut out = Vec::with_capacity(list.sessions.len() + list.children.len());
    // Subagentes do Codex: a lista já os separou pelo `session_meta` de cada rollout.
    let mut codex_children: HashMap<String, Vec<Session>> = HashMap::new();
    for child in list.children {
        codex_children.entry(child.parent.clone().unwrap_or_default()).or_default().push(child);
    }
    let indexable = |s: Session, paths: &mut SessionPaths| {
        let path = paths.remove(&(s.agent, s.id.clone()))?;
        Some(IndexableSession { agent: s.agent, id: s.id, path, cwd: s.cwd, title: s.title, parent: s.parent })
    };
    for s in list.sessions {
        let Some(path) = paths.remove(&(s.agent, s.id.clone())) else { continue };
        let children = match s.agent {
            Agent::ClaudeCode => claude_subagents(&path, &s.id, s.cwd.as_deref()),
            Agent::Codex => {
                let mut found = codex_children.remove(&s.id).unwrap_or_default();
                found.sort_by(|a, b| a.id.cmp(&b.id));
                found.into_iter().filter_map(|c| indexable(c, &mut paths)).collect()
            }
            Agent::Omp => crate::comms::omp::children(&path, &s.id, s.cwd.as_deref()),
            // Subconversas do Antigravity (`parent_conversation_id`) já vêm na lista de filhas, abaixo.
            Agent::Agy => Vec::new(),
        };
        out.push(IndexableSession { agent: s.agent, id: s.id, path, cwd: s.cwd, title: s.title, parent: None });
        out.extend(children);
    }
    // Subagentes cuja sessão dona não está na lista (arquivada fora do projeto, apagada): o uso
    // ainda soma nela.
    for child in codex_children.into_values().flatten() {
        out.extend(indexable(child, &mut paths));
    }
    out
}

/// Subagentes de uma sessão do Claude Code: `<projeto>/<sessão>/subagents/agent-<agentId>.jsonl` e, os de um workflow,
/// `subagents/workflows/wf_<execução>/agent-<agentId>.jsonl`. O id da sessão filha é o `agentId`; o título vem do
/// `description` do `.meta.json`.
fn claude_subagents(transcript: &Path, parent: &str, cwd: Option<&str>) -> Vec<IndexableSession> {
    let dir = transcript.with_extension("").join("subagents");
    let mut unreadable = 0;
    let mut folders = vec![dir.clone()];
    folders.extend(directories(&dir.join("workflows"), &mut unreadable).into_iter().filter(|(_, kind)| kind.is_dir()).map(|(path, _)| path));
    let mut found: Vec<IndexableSession> = folders
        .iter()
        .flat_map(|folder| directories(folder, &mut unreadable))
        .filter(|(path, kind)| kind.is_file() && path.extension().is_some_and(|ext| ext == "jsonl"))
        .filter_map(|(path, _)| {
            let id = path.file_stem()?.to_str()?.strip_prefix("agent-")?.to_owned();
            if id.is_empty() {
                return None;
            }
            let title = fs::read_to_string(path.with_extension("meta.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .and_then(|meta| meta["description"].as_str().and_then(preview));
            Some(IndexableSession { agent: Agent::ClaudeCode, id, path, cwd: cwd.map(str::to_owned), title, parent: Some(parent.to_owned()) })
        })
        .collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

impl SessionList {
    /// Marca as sessões que pertencem a tarefas do av ([`crate::Store::session_task_ids`]).
    pub fn set_task_ids(&mut self, owners: &HashMap<String, String>) {
        for session in &mut self.sessions {
            session.task_id = owners.get(&session.id).cloned();
        }
    }
}

/// Onde uma sessão continua: a pasta e a conta (Claude Code) em que nasceu, com o nome dela.
pub struct SessionPlace {
    pub cwd: String,
    pub account: Option<String>,
    pub title: Option<String>,
}

/// Lê as sessões e lembra onde está o arquivo de cada uma, para abrir a conversa sem varrer
/// tudo de novo.
pub struct SessionReader {
    homes: SharedHomes,
    /// Os arquivos da última leitura, com os projetos dela.
    paths: Mutex<(Vec<String>, SessionPaths)>,
    desktop_dir: Option<PathBuf>,
    desktop: Mutex<desktop::Cache>,
}

impl SessionReader {
    pub fn new(homes: Option<Homes>) -> Self {
        Self::shared(std::sync::Arc::new(std::sync::RwLock::new(homes)))
    }

    /// Lê as pastas de um estado compartilhado (o do [`crate::Manager`]), que muda quando o usuário
    /// troca as contas do Claude Code nas Configurações.
    pub fn shared(homes: SharedHomes) -> Self {
        Self {
            homes,
            paths: Mutex::default(),
            desktop_dir: crate::paths::claude_desktop_sessions(),
            desktop: Mutex::default(),
        }
    }

    fn homes(&self) -> Option<Homes> {
        self.homes.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Sessões cujo diretório fica dentro de um dos `projects`.
    pub fn list(&self, projects: Vec<String>) -> SessionList {
        let Some(homes) = &self.homes() else {
            return SessionList::default();
        };
        let roots = Roots::new(projects.clone());
        let (mut list, paths) = collect_sessions(&homes.claude, &homes.codex, &homes.omp, &homes.agy, &roots);
        self.label_sessions(&mut list.sessions, &roots.0);
        *self.paths.lock().unwrap_or_else(|e| e.into_inner()) = (projects, paths);
        list
    }

    /// Pasta, conta (Claude Code) e nome de uma sessão que está num projeto cadastrado, para continuá-la
    /// como tarefa ou no terminal.
    pub fn session_place(&self, projects: Vec<String>, agent: Agent, id: &str) -> Option<SessionPlace> {
        let session = self.list(projects).sessions.into_iter().find(|s| s.agent == agent && s.id == id)?;
        Some(SessionPlace { cwd: session.cwd?, account: session.account, title: session.title })
    }

    /// Sessões (as [`SEARCH_MAX_SESSIONS`] mais recentes) cujo título ou conversa têm todas as
    /// palavras de `query`, sem diferenciar maiúsculas nem acentos. Mais recentes primeiro.
    pub fn search(&self, projects: Vec<String>, query: &str, limit: usize) -> Vec<SessionHit> {
        self.search_in(projects, query, limit, |_| true)
    }

    /// Restringe as sessões antes do limite de leitura e do limite de resultados.
    pub fn search_in(&self, projects: Vec<String>, query: &str, limit: usize, includes: impl Fn(&str) -> bool) -> Vec<SessionHit> {
        self.search_matching(projects, query, limit, |s| s.cwd.as_deref().is_some_and(&includes))
    }

    /// Aplica o recorte antes de ler os históricos e de contar o limite de sessões examinadas.
    pub(crate) fn search_matching(&self, projects: Vec<String>, query: &str, limit: usize, includes: impl Fn(&Session) -> bool) -> Vec<SessionHit> {
        let terms = search_terms(query);
        let Some(homes) = self.homes().filter(|_| !terms.is_empty() && limit > 0) else {
            return Vec::new();
        };
        let roots = Roots::new(projects.clone());
        let (mut list, paths) = collect_sessions(&homes.claude, &homes.codex, &homes.omp, &homes.agy, &roots);
        self.label_sessions(&mut list.sessions, &roots.0);
        let deadline = Instant::now() + SEARCH_TIME_LIMIT;
        let mut hits = Vec::new();
        for session in list.sessions.into_iter().filter(includes).take(SEARCH_MAX_SESSIONS) {
            if hits.len() >= limit || Instant::now() > deadline {
                break;
            }
            let Some(path) = paths.get(&(session.agent, session.id.clone())) else { continue };
            if let Ok(Some(snippets)) = search_session(&session, path, &terms) {
                hits.push(SessionHit { session, snippets });
            }
        }
        *self.paths.lock().unwrap_or_else(|e| e.into_inner()) = (projects, paths);
        hits
    }

    /// Conversa de uma sessão; `None` se ela não estiver (mais) num projeto cadastrado.
    pub fn conversation(&self, projects: Vec<String>, agent: Agent, id: &str) -> io::Result<Option<Vec<ConversationEvent>>> {
        let key = (agent, id.to_owned());
        let known = {
            let paths = self.paths.lock().unwrap_or_else(|e| e.into_inner());
            // Lida com um projeto que não vale mais, a lista antiga não serve.
            paths.1.get(&key).filter(|_| paths.0.iter().all(|p| projects.contains(p))).cloned()
        };
        // Sessão que a última lista não viu (nova, ou o daemon acabou de subir): relê.
        let path = match known {
            Some(path) if path.exists() => Some(path),
            _ => {
                self.list(projects);
                self.paths.lock().unwrap_or_else(|e| e.into_inner()).1.get(&key).cloned()
            }
        };
        match path {
            Some(path) => conversation(&path, agent, id).map(Some),
            None => Ok(None),
        }
    }
}

/// Uma pasta onde alguma CLI tem sessões, sugerida como projeto no assistente (`GET /api/sessions/folders`).
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct SessionFolder {
    pub path: String,
    /// As CLIs com sessões ali (ou numa subpasta).
    pub agents: Vec<Agent>,
    /// Quando a sessão mais recente mudou.
    pub last_used_at: chrono::DateTime<chrono::Utc>,
}

/// Fim do `history.jsonl` de cada conta do Claude Code lido atrás das pastas.
const FOLDER_CLAUDE_HISTORY: u64 = 8 * 1024 * 1024;
/// Arquivos de sessão do Codex lidos (só o começo), dos mais novos.
const FOLDER_CODEX_FILES: usize = 300;
/// Pastas de sessão do Oh My Pi lidas (só o começo do arquivo mais novo de cada).
const FOLDER_OMP_DIRS: usize = 200;
/// Bytes lidos do começo de um arquivo de sessão atrás da pasta.
const FOLDER_HEAD: u64 = 1024 * 1024;

/// Pastas com sessões das CLIs fora de `skip` (os projetos cadastrados, as worktrees), as mais recentes
/// primeiro, no máximo `limit`. É a exceção à regra do módulo: olha sessões fora dos projetos, mas só atrás
/// da pasta e da data (o `cwd` e a data do arquivo); título e mensagens não são lidos nem devolvidos.
/// Subpasta de um repositório git entra na raiz dele; pasta que não existe mais, `home` e a raiz ficam de fora.
pub fn session_folders(homes: &Homes, skip: &[String], home: Option<&Path>, limit: usize) -> Vec<SessionFolder> {
    let mut found: HashMap<String, (Vec<Agent>, u64)> = HashMap::new();
    let mut add = |cwd: &str, agent: Agent, at_ms: u64| {
        let normalized = session_cwd(cwd);
        let cwd = crate::paths::trim_end(&normalized);
        // A raiz (`/`, que o corte deixa vazia, ou a unidade `C:\` no Windows) fica de fora.
        if cwd.is_empty() || !crate::paths::is_absolute(cwd) || Path::new(cwd).parent().is_none() {
            return;
        }
        let entry = found.entry(cwd.to_owned()).or_insert_with(|| (Vec::new(), 0));
        if !entry.0.contains(&agent) {
            entry.0.push(agent);
        }
        entry.1 = entry.1.max(at_ms);
    };
    for claude in &homes.claude {
        claude_history_folders(&claude.join("history.jsonl"), &mut |cwd, at| add(cwd, Agent::ClaudeCode, at));
    }
    for (path, at) in newest_files(&homes.codex.join("sessions"), 3, FOLDER_CODEX_FILES) {
        if let Some(cwd) = head_cwd(&path, Agent::Codex) {
            add(&cwd, Agent::Codex, at);
        }
    }
    let mut omp_dirs: Vec<(PathBuf, u64)> = directories(&homes.omp.join("sessions"), &mut 0)
        .into_iter()
        .filter(|(_, kind)| kind.is_dir())
        .filter_map(|(dir, _)| newest_files(&dir, 0, 1).pop())
        .collect();
    omp_dirs.sort_unstable_by_key(|(_, at)| std::cmp::Reverse(*at));
    for (path, at) in omp_dirs.into_iter().take(FOLDER_OMP_DIRS) {
        if let Some(cwd) = head_cwd(&path, Agent::Omp) {
            add(&cwd, Agent::Omp, at);
        }
    }
    for (cwd, at) in agy::folders(&homes.agy) {
        add(&cwd, Agent::Agy, at);
    }

    let home = home.map(|h| h.to_string_lossy().into_owned());
    let is_home = |path: &str| home.as_deref().is_some_and(|home| crate::paths::same(path, home));
    let paths: Vec<(String, (Vec<Agent>, u64))> = found
        .into_iter()
        .filter(|(path, _)| !inside_projects(path, skip) && !is_home(path))
        .filter(|(path, _)| Path::new(path).is_dir())
        .collect();
    // Sessão aberta numa subpasta de um repositório conta para a raiz dele. Pasta de cima sem repositório
    // (`~/Projetos`) não engole as de baixo: cada projeto continua aparecendo.
    let mut kept: Vec<(String, (Vec<Agent>, u64))> = Vec::new();
    for (path, (agents, at)) in paths {
        // A pasta pessoal versionada (`dotfiles`) não é o projeto de tudo o que está dentro dela.
        let root = repo_root(&path).filter(|root| !is_home(root)).unwrap_or(path);
        if inside_projects(&root, skip) {
            continue;
        }
        match kept.iter_mut().find(|(known, _)| *known == root) {
            Some((_, (into, last))) => {
                for agent in agents {
                    if !into.contains(&agent) {
                        into.push(agent);
                    }
                }
                *last = (*last).max(at);
            }
            None => kept.push((root, (agents, at))),
        }
    }
    kept.sort_unstable_by(|a, b| b.1.1.cmp(&a.1.1).then_with(|| a.0.cmp(&b.0)));
    kept.into_iter()
        .take(limit)
        .map(|(path, (mut agents, at))| {
            // Ordem fixa das CLIs: a de chegada depende de qual subpasta do repositório foi lida primeiro.
            agents.sort_by_key(|agent| *agent as u8);
            (path, agents, at)
        })
        .map(|(path, agents, at)| SessionFolder {
            path,
            agents,
            last_used_at: chrono::DateTime::from_timestamp_millis(at as i64).unwrap_or_default(),
        })
        .collect()
}

/// A pasta mais próxima, de `path` para cima, que tem um `.git` (só confere se existe; nada é lido).
fn repo_root(path: &str) -> Option<String> {
    Path::new(path).ancestors().find(|dir| dir.join(".git").exists()).map(|dir| dir.to_string_lossy().into_owned())
}

/// `project` e `timestamp` das linhas do fim do `history.jsonl`; o texto dos pedidos é ignorado.
fn claude_history_folders(path: &Path, add: &mut dyn FnMut(&str, u64)) {
    #[derive(serde::Deserialize)]
    struct Row {
        project: Option<String>,
        timestamp: Option<u64>,
    }
    let Ok(tail) = read_tail(path, FOLDER_CLAUDE_HISTORY) else { return };
    for line in tail.split(|b| *b == b'\n') {
        if let Ok(Row { project: Some(project), timestamp }) = serde_json::from_slice::<Row>(line) {
            add(&project, timestamp.unwrap_or(0));
        }
    }
}

/// Os `.jsonl` até `depth` pastas abaixo de `root`, das pastas e arquivos mais novos pelo nome (o nome
/// começa com a data nas duas CLIs), no máximo `max`, com a data de mudança em milissegundos.
fn newest_files(root: &Path, depth: u8, max: usize) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    let mut entries = directories(root, &mut 0);
    entries.sort_unstable_by(|a, b| b.0.file_name().cmp(&a.0.file_name()));
    for (path, kind) in entries {
        if out.len() >= max {
            break;
        }
        if kind.is_dir() && depth > 0 {
            out.extend(newest_files(&path, depth - 1, max - out.len()));
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
            let at = path.metadata().and_then(|m| m.modified()).ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64);
            out.push((path, at));
        }
    }
    out
}

/// O `cwd` do começo de um arquivo de sessão: o `session_meta` do Codex (primeira linha) ou a linha
/// `session` do Oh My Pi (logo depois do título). Lê no máximo [`FOLDER_HEAD`] bytes e só esse campo.
fn head_cwd(path: &Path, agent: Agent) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Payload {
        cwd: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Head {
        #[serde(rename = "type")]
        kind: Option<String>,
        cwd: Option<String>,
        payload: Option<Payload>,
    }
    let reader = BufReader::new(File::open(path).ok()?.take(FOLDER_HEAD));
    for line in reader.lines().take(8) {
        let Ok(head) = serde_json::from_str::<Head>(&line.ok()?) else { continue };
        match (agent, head.kind.as_deref()) {
            (Agent::Codex, Some("session_meta")) => return head.payload?.cwd,
            (Agent::Omp, Some("session")) => return head.cwd,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod folder_tests {
    #[cfg(windows)]
    #[test]
    fn caminhos_de_sessao_do_git_bash_e_uri_respeitam_a_raiz() {
        let roots = Roots::new(vec![r"C:\Meu projeto".into()]);
        for raw in ["/c/Meu projeto/ação", "file:///C:/Meu%20projeto/a%C3%A7%C3%A3o", r"C:\Meu projeto\ação"] {
            let cwd = session_cwd(raw);
            assert!(roots.contains(&cwd));
            assert!(crate::paths::same(&cwd, r"C:\Meu projeto\ação"));
        }
        for raw in ["file://host/C:/Meu%20projeto", "file:///C:/Meu%20projeto/%2e%2e/fora", "/c/Meu projeto2", "/d/Meu projeto"] {
            assert!(!roots.contains(&session_cwd(raw)));
        }
        assert!(roots.has_claude_dir("-c-Meu-projeto-sub"));
        assert!(!roots.has_claude_dir("-c-Meu-projeto2"));
        let tmp = tempfile::tempdir().unwrap();
        let history = tmp.path().join("history.jsonl");
        std::fs::write(&history, r#"{"sessionId":"ok","project":"/c/Meu projeto","display":"pedido"}
{"sessionId":"fora","project":"/c/Meu projeto2","display":"outro"}"#).unwrap();
        let index = read_index(&history, Agent::ClaudeCode, &roots, &mut 0);
        assert_eq!(index.len(), 1);
        assert_eq!(index["ok"].cwd.as_deref(), Some(r"c:\Meu projeto"));
        assert_eq!(session_cwd("/c/a%20b"), r"c:\a%20b");
    }

    use super::*;

    #[test]
    fn pastas_sugeridas_trazem_so_caminho_cli_e_data_fora_dos_projetos() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = |name: &str| {
            let path = root.join(name);
            fs::create_dir_all(&path).unwrap();
            path.display().to_string()
        };
        let (app, sub, cadastrado, home) = (dir("app"), dir("app/sub"), dir("cadastrado"), dir("casa"));
        dir("app/.git");
        let sumiu = root.join("sumiu").display().to_string();
        let homes = Homes { claude: vec![root.join(".claude")], codex: root.join(".codex"), omp: root.join(".omp"), agy: root.join(".agy") };
        fs::create_dir_all(&homes.claude[0]).unwrap();
        // Os caminhos entram no JSON escapados (as `\` do Windows).
        let j = |path: &str| serde_json::to_string(path).unwrap();
        let history = [
            format!(r#"{{"display":"segredo do pedido","project":{},"timestamp":1000}}"#, j(&app)),
            format!(r#"{{"display":"x","project":{},"timestamp":9000}}"#, j(&cadastrado)),
            format!(r#"{{"display":"x","project":{},"timestamp":9000}}"#, j(&sumiu)),
            format!(r#"{{"display":"x","project":{},"timestamp":9000}}"#, j(&home)),
        ];
        fs::write(homes.claude[0].join("history.jsonl"), history.join("\n")).unwrap();
        let codex_day = homes.codex.join("sessions/2026/12/01");
        fs::create_dir_all(&codex_day).unwrap();
        fs::write(
            codex_day.join("rollout-2026-12-01T10-00-00-abc.jsonl"),
            format!(r#"{{"type":"session_meta","payload":{{"id":"abc","cwd":{},"base_instructions":"longo"}}}}"#, j(&sub)),
        ).unwrap();
        let omp_dir = homes.omp.join("sessions/-x");
        fs::create_dir_all(&omp_dir).unwrap();
        let outra = dir("outra");
        fs::write(
            omp_dir.join("2026-12-01_id1.jsonl"),
            format!("{{\"type\":\"title\",\"title\":\"oi\"}}\n{{\"type\":\"session\",\"id\":\"id1\",\"cwd\":{}}}", j(&outra)),
        ).unwrap();

        // O Antigravity guarda as pastas num banco. A do MCP da tarefa é do daemon.
        let (so_agy, mcp) = (dir("so-agy"), dir("agy-mcp"));
        fs::create_dir_all(&homes.agy).unwrap();
        let conn = rusqlite::Connection::open(homes.agy.join("conversation_summaries.db")).unwrap();
        conn.execute_batch("CREATE TABLE conversation_summaries (conversation_id text, workspace_uris text, last_modified_time datetime)").unwrap();
        let uri = |path: &str| if path.starts_with('/') { format!("file://{path}") } else { format!("file:///{}", path.replace('\\', "/")) };
        let uris = serde_json::to_string(&[uri(&so_agy), uri(&mcp)]).unwrap();
        conn.execute("INSERT INTO conversation_summaries VALUES ('c1', ?1, '2026-12-12 16:34:22.9+00:00')", [uris]).unwrap();
        drop(conn);

        let folders = session_folders(&homes, std::slice::from_ref(&cadastrado), Some(Path::new(&home)), 10);
        let paths: Vec<_> = folders.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths.len(), 3, "{paths:?}");
        assert!(paths.contains(&app.as_str()) && paths.contains(&outra.as_str()), "{paths:?}");
        assert_eq!(folders.iter().find(|f| f.path == so_agy).map(|f| f.agents.as_slice()), Some([Agent::Agy].as_slice()));
        let app_folder = folders.iter().find(|f| f.path == app).unwrap();
        // A subpasta do Codex entra na raiz do repositório, com a data mais nova das duas.
        assert_eq!(app_folder.agents, vec![Agent::ClaudeCode, Agent::Codex]);
        assert!(app_folder.last_used_at.timestamp_millis() > 1000);
        assert_eq!(session_folders(&homes, &[], None, 1).len(), 1);

        // A pasta pessoal é um repositório: a que está dentro dela, sem um próprio, continua aparecendo.
        dir("casa/.git");
        let notas = dir("casa/notas");
        fs::write(homes.claude[0].join("history.jsonl"), format!(r#"{{"display":"x","project":{},"timestamp":1}}"#, j(&notas))).unwrap();
        let folders = session_folders(&homes, &[], Some(Path::new(&home)), 10);
        assert!(folders.iter().any(|f| f.path == notas) && folders.iter().all(|f| f.path != home), "{folders:?}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn conversa_com_ultima_linha_cortada_no_meio_de_um_caractere() {
        let mut text = br#"{"type":"user","sessionId":"s","message":{"role":"user","content":"ol\u00e1"},"timestamp":"2026-01-01T00:00:00Z"}"#.to_vec();
        text.push(b'\n');
        text.extend_from_slice("{\"type\":\"user\",\"x\":\"é".as_bytes());
        text.pop(); // corta o `é` no meio
        let events = super::parse_conversation(std::io::Cursor::new(text), super::Agent::ClaudeCode, "s", false);
        assert!(events.is_ok());
    }

    #[test]
    fn read_tail_guarda_a_linha_que_comeca_no_corte() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("log.jsonl");
        std::fs::write(&path, "primeira\nsegunda\nterceira\n").unwrap();
        // Os últimos 17 bytes começam exatamente em `segunda`.
        assert_eq!(super::read_tail(&path, 17).unwrap(), b"segunda\nterceira\n");
        // No meio de uma linha, ela fica de fora.
        assert_eq!(super::read_tail(&path, 15).unwrap(), b"terceira\n");
        assert_eq!(super::read_tail(&path, 100).unwrap(), b"primeira\nsegunda\nterceira\n");
    }

    use super::*;

    fn texts(events: Vec<ConversationEvent>) -> Vec<String> {
        events
            .into_iter()
            .filter_map(|e| match e.kind {
                ConversationKind::UserMessage { text, parts, .. } => Some(crate::model::compose(&text, &parts)),
                ConversationKind::Message { text } => Some(text),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_conversa_de_uma_tarefa_toma_a_origem_do_log() {
        let rows = ["faça", "faça", "outra"].map(|text| serde_json::json!({ "type": "user", "sessionId": "c", "message": { "role": "user", "content": text } }).to_string()).join("\n");
        let mut events = parse_conversation(rows.as_bytes(), Agent::ClaudeCode, "c", false).unwrap();
        origins_from_log(&mut events, vec![("faça".into(), Some(MessageOrigin::Agent)), ("faça ".into(), Some(MessageOrigin::User)), ("sem dono".into(), None)]);
        let origins: Vec<_> = events.iter().map(|e| match &e.kind { ConversationKind::UserMessage { origin, .. } => *origin, _ => panic!() }).collect();
        assert_eq!(origins, [Some(MessageOrigin::Agent), Some(MessageOrigin::User), None]);
    }

    #[test]
    fn a_mensagem_sai_no_lugar_dela_entre_os_resultados_da_linha() {
        let result = |id: &str| serde_json::json!({ "type": "tool_result", "tool_use_id": id, "content": id });
        let row = serde_json::json!({ "type": "user", "sessionId": "c", "message": { "role": "user", "content": [
            result("um"), { "type": "text", "text": "pare" }, result("dois"), { "type": "text", "text": "e siga" },
        ] } });
        let order: Vec<String> = parse_conversation(row.to_string().as_bytes(), Agent::ClaudeCode, "c", false).unwrap().into_iter().map(|e| match e.kind {
            ConversationKind::UserMessage { text, .. } => text,
            ConversationKind::ToolResult { id, .. } => id,
            _ => panic!("outro evento"),
        }).collect();
        assert_eq!(order, ["um", "pare", "dois", "e siga"]);
    }

    #[test]
    fn o_uso_segue_o_ultimo_pedido_e_ignora_ferramentas_e_blocos_da_cli() {
        let row = |content: Value, kind: &str| serde_json::json!({ "type": "user", "sessionId": "c", "origin": { "kind": kind }, "message": { "role": "user", "content": content } });
        let of = |row: &Value| asked(Agent::ClaudeCode, false, row);
        assert_eq!(of(&row("oi".into(), "human")), Some(Some(MessageOrigin::User)));
        assert_eq!(of(&row("<task-notification><summary>x</summary></task-notification>".into(), "task-notification")), Some(Some(MessageOrigin::System)));
        assert_eq!(of(&row(serde_json::json!([{ "type": "tool_result", "tool_use_id": "t", "content": "x" }]), "human")), None);
        assert_eq!(of(&row("<system-reminder>x</system-reminder>".into(), "human")), None);
        // A linha de um subagente gravada no arquivo de quem o abriu não muda de quem é o uso.
        let inner = serde_json::json!({ "type": "user", "sessionId": "c", "isSidechain": true, "message": { "role": "user", "content": "faça" } });
        assert_eq!((of(&inner), asked(Agent::ClaudeCode, true, &inner)), (None, Some(Some(MessageOrigin::Agent))));
        let omp = serde_json::json!({ "type": "message", "message": { "role": "user", "attribution": "agent", "content": [{ "type": "text", "text": "x" }] } });
        assert_eq!(asked(Agent::Omp, false, &omp), Some(Some(MessageOrigin::Agent)));
    }

    #[test]
    fn conversa_mostra_as_mensagens_de_outros_agents_num_envelope_unico() {
        // Linhas reais (encurtadas) do Codex: relatório do filho no pai e pedido cifrado no filho.
        let codex = [
            r#"{"timestamp":"2026-11-24T23:09:04Z","type":"response_item","payload":{"type":"agent_message","author":"/root/eco","recipient":"/root","content":[{"type":"input_text","text":"Message Type: FINAL_ANSWER\nTask name: /root\nSender: /root/eco\nPayload:\nPRONTO-1"}]}}"#,
            r#"{"timestamp":"2026-11-24T23:09:02Z","type":"response_item","payload":{"type":"agent_message","author":"/root","recipient":"/root/eco","content":[{"type":"input_text","text":"Message Type: NEW_TASK\nTask name: /root/eco\nSender: /root\nPayload:\n"},{"type":"encrypted_content","encrypted_content":"gAAAAABrBkM-"}]}}"#,
        ]
        .join("\n");
        assert_eq!(texts(parse_conversation(codex.as_bytes(), Agent::Codex, "x", false).unwrap()), [
            "<agent-message from=\"eco\" kind=\"report\">\nPRONTO-1\n</agent-message>",
            "<agent-message from=\"root\" kind=\"message\" encrypted=\"true\">\n\n</agent-message>",
        ]);

        // Oh My Pi: IRC e relatório de subagente chegam como `custom_message`; os avisos ficam de fora.
        let omp = [
            r#"{"type":"custom_message","customType":"irc:incoming","content":"<irc>\nIncoming IRC message from agent `SemanticPipeline`:\n\nSemanticPipeline: Posso mexer no teste?\n</irc>","timestamp":"2026-11-23T02:00:00Z"}"#,
            r#"{"type":"custom_message","customType":"async-result","content":"<system-notice>\nBackground job LlmQueue has completed.\n<task-result id=\"LlmQueue\" agent=\"fable\" status=\"completed\">\n\n<output>\nA fila F4 está pronta.\n</output>\n</task-result>","timestamp":"2026-11-23T02:01:00Z"}"#,
            r#"{"type":"custom_message","customType":"async-result","content":"<system-notice>\nBackground job bg_25 (python3 x.py) has completed.\n</system-notice>","timestamp":"2026-11-23T02:02:00Z"}"#,
            r#"{"type":"custom_message","customType":"tool-roster-notice","content":"<system-notice>Tool availability changed.</system-notice>"}"#,
        ]
        .join("\n");
        assert_eq!(texts(parse_conversation(omp.as_bytes(), Agent::Omp, "x", false).unwrap()), [
            "<agent-message from=\"SemanticPipeline\" kind=\"message\">\nPosso mexer no teste?\n</agent-message>",
            "<agent-message from=\"LlmQueue\" kind=\"report\">\nA fila F4 está pronta.\n</agent-message>",
        ]);

        // Claude: o filho tem o `sessionId` do pai e `isSidechain`; a mensagem do pai é `isMeta`.
        let claude = [
            r#"{"sessionId":"pai","isSidechain":true,"type":"user","isMeta":true,"timestamp":"2026-11-23T20:01:53Z","origin":{"kind":"coordinator"},"message":{"role":"user","content":"The coordinator sent a message while you were working:\nRetome o lote 1."}}"#,
            r#"{"sessionId":"pai","isSidechain":true,"type":"assistant","timestamp":"2026-11-23T20:01:54Z","message":{"role":"assistant","content":[{"type":"text","text":"Retomando."}]}}"#,
            r#"{"sessionId":"pai","isSidechain":true,"type":"user","isMeta":true,"timestamp":"2026-11-23T20:01:55Z","message":{"role":"user","content":"<system-reminder>interno</system-reminder>"}}"#,
        ]
        .join("\n");
        assert_eq!(texts(parse_conversation(claude.as_bytes(), Agent::ClaudeCode, "a1", true).unwrap()), [
            "<agent-message from=\"coordinator\" kind=\"message\">\nRetome o lote 1.\n</agent-message>",
            "Retomando.",
        ]);
        assert!(texts(parse_conversation(claude.as_bytes(), Agent::ClaudeCode, "a1", false).unwrap()).is_empty());
    }

    #[test]
    fn lista_de_sessoes_marca_a_tarefa_dona_e_sempre_traz_a_chave() {
        let session = |id: &str| Session {
            id: id.into(),
            agent: Agent::Codex,
            title: None,
            cwd: None,
            updated_at_ms: 0,
            archived: false,
            desktop: None,
            task_id: None,
            account: None,
            parent: None,
        };
        let mut list = SessionList { sessions: vec![session("da-tarefa"), session("solta")], ..Default::default() };
        list.set_task_ids(&HashMap::from([("da-tarefa".to_owned(), "t-1".to_owned())]));
        let json = serde_json::to_value(&list).unwrap();
        assert_eq!(json["sessions"][0]["task_id"], "t-1");
        assert!(json["sessions"][1].as_object().unwrap().get("task_id").is_some_and(Value::is_null));
    }

    #[test]
    fn linhas_recentes_leem_so_o_fim_do_arquivo_e_ficam_curtas() {
        use crate::session_stats::ActiveLineKind as Kind;
        let root = std::env::temp_dir().join(format!("agent-vision-recent-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let projects = vec!["/projeto".to_owned()];
        let kinds = |lines: &[crate::session_stats::ActiveLine]| lines.iter().map(|l| (l.kind, l.text.clone())).collect::<Vec<_>>();

        // Claude: um começo enorme (fora do fim lido, ACTIVE_TAIL_BYTES), avisos internos e ferramenta com erro.
        let filler = r#"{"type":"user","sessionId":"c1","timestamp":"2026-11-25T09:00:00Z","message":{"role":"user","content":"antigo"}}"#;
        let mut claude = std::iter::repeat_n(filler, 4000).collect::<Vec<_>>().join("\n");
        claude.push('\n');
        claude.push_str(&[
            r#"{"type":"user","sessionId":"c1","timestamp":"2026-11-25T10:00:00Z","message":{"role":"user","content":"Corrija o\nteste   do mural"}}"#,
            r#"{"type":"user","sessionId":"c1","timestamp":"2026-11-25T10:00:01Z","message":{"role":"user","content":"<command-name>/clear</command-name>"}}"#,
            r#"{"type":"assistant","sessionId":"c1","timestamp":"2026-11-25T10:00:02Z","message":{"role":"assistant","content":[{"type":"thinking","thinking":"pensando"},{"type":"text","text":"Vou rodar os testes."}]}}"#,
            r#"{"type":"assistant","sessionId":"c1","timestamp":"2026-11-25T10:00:03Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cargo test -p av-core","description":"Roda os testes"}}]}}"#,
            r#"{"type":"user","sessionId":"c1","timestamp":"2026-11-25T10:00:04Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"error[E0425]: cannot find value\n  --> src/lib.rs","is_error":true}]}}"#,
            r#"{"type":"assistant","sessionId":"c1","timestamp":"2026-11-25T10:00:05Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t2","name":"Read","input":{"file_path":"/projeto/src/lib.rs"}}]}}"#,
            r#"{"type":"user","sessionId":"c1","timestamp":"2026-11-25T10:00:06Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t2","content":"ok"}]}}"#,
        ].join("\n"));
        let path = root.join("c1.jsonl");
        fs::write(&path, &claude).unwrap();
        assert!(claude.len() as u64 > ACTIVE_TAIL_BYTES);
        let all = recent_lines(&path, Agent::ClaudeCode, "c1", Some("/projeto/sub"), &projects);
        // Até ACTIVE_LINES linhas, as mais novas por último.
        assert_eq!(all.len(), ACTIVE_LINES);
        let lines = &all[ACTIVE_LINES - 5..];
        assert_eq!(kinds(lines), [
            (Kind::User, "Corrija o teste do mural".to_owned()),
            (Kind::Agent, "Vou rodar os testes.".to_owned()),
            (Kind::Tool, "Bash cargo test -p av-core".to_owned()),
            (Kind::Error, "error[E0425]: cannot find value --> src/lib.rs".to_owned()),
            (Kind::Tool, "Read /projeto/src/lib.rs".to_owned()),
        ]);
        assert_eq!(lines[0].at.unwrap().to_rfc3339(), "2026-11-25T10:00:00+00:00");
        // Fora dos projetos cadastrados (ou sem pasta), nada é lido.
        assert!(recent_lines(&path, Agent::ClaudeCode, "c1", Some("/outro"), &projects).is_empty());
        assert!(recent_lines(&path, Agent::ClaudeCode, "c1", None, &projects).is_empty());
        assert!(recent_lines(&root.join("nao-existe.jsonl"), Agent::ClaudeCode, "c1", Some("/projeto"), &projects).is_empty());
        assert_eq!(first_timestamp(&path, Some("/projeto"), &projects).unwrap().to_rfc3339(), "2026-11-25T09:00:00+00:00");
        assert_eq!(first_timestamp(&path, Some("/outro"), &projects), None);
        // O Codex põe as instruções dele na primeira linha: ela sozinha passa de 16 KiB.
        let codex_path = root.join("longa.jsonl");
        let meta = serde_json::json!({ "timestamp": "2026-11-25T08:00:00Z", "type": "session_meta", "payload": { "id": "x0", "base_instructions": "x".repeat(20 * 1024) } });
        fs::write(&codex_path, format!("{meta}\n")).unwrap();
        assert_eq!(first_timestamp(&codex_path, Some("/projeto"), &projects).unwrap().to_rfc3339(), "2026-11-25T08:00:00+00:00");

        // Codex: `shell` com argv, `exec_command`, `apply_patch` (texto) e mensagem de outro agent.
        let long = "x".repeat(ACTIVE_TEXT_CHARS + 200);
        let codex = [
            r#"{"timestamp":"2026-11-25T11:00:00Z","type":"session_meta","payload":{"id":"x1","cwd":"/projeto"}}"#,
            r#"{"timestamp":"2026-11-25T11:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>cwd</environment_context>"},{"type":"input_text","text":"Ajuste o README"}]}}"#,
            r#"{"timestamp":"2026-11-25T11:00:02Z","type":"response_item","payload":{"type":"reasoning","summary":[]}}"#,
            r#"{"timestamp":"2026-11-25T11:00:03Z","type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"rg -n mural README.md\"],\"workdir\":\"/projeto\"}","call_id":"call_1"}}"#,
            r#"{"timestamp":"2026-11-25T11:00:04Z","type":"response_item","payload":{"type":"function_call_output","call_id":"call_1","output":"{\"output\":\"12: mural\"}"}}"#,
            r#"{"timestamp":"2026-11-25T11:00:05Z","type":"response_item","payload":{"type":"custom_tool_call","status":"completed","call_id":"call_2","name":"apply_patch","input":"*** Begin Patch\n*** Update File: README.md\n@@\n-a\n+b\n*** End Patch"}}"#,
            r#"{"timestamp":"2026-11-25T11:00:06Z","type":"response_item","payload":{"type":"function_call","name":"exec_command","arguments":"{\"cmd\":\"cargo fmt\"}","call_id":"call_3"}}"#,
            r#"{"timestamp":"2026-11-25T11:00:07Z","type":"response_item","payload":{"type":"agent_message","author":"/root/eco","recipient":"/root","content":[{"type":"input_text","text":"Message Type: FINAL_ANSWER\nTask name: /root\nSender: /root/eco\nPayload:\nPRONTO"}]}}"#,
            &format!(r#"{{"timestamp":"2026-11-25T11:00:08Z","type":"response_item","payload":{{"type":"message","role":"assistant","content":[{{"type":"output_text","text":"{long}"}}]}}}}"#),
        ].join("\n");
        let path = root.join("x1.jsonl");
        fs::write(&path, &codex).unwrap();
        let lines = recent_lines(&path, Agent::Codex, "x1", Some("/projeto"), &projects);
        assert_eq!(kinds(&lines[..5]), [
            (Kind::User, "Ajuste o README".to_owned()),
            (Kind::Tool, "shell rg -n mural README.md".to_owned()),
            (Kind::Tool, "apply_patch *** Begin Patch *** Update File: README.md @@ -a +b *** End Patch".to_owned()),
            (Kind::Tool, "exec_command cargo fmt".to_owned()),
            (Kind::User, "eco: PRONTO".to_owned()),
        ]);
        assert_eq!(lines[5].kind, Kind::Agent);
        assert_eq!(lines[5].text.chars().count(), ACTIVE_TEXT_CHARS);
        assert!(lines[5].text.ends_with('…'));
        // Sessão curta: vem tudo.
        assert_eq!(lines.len(), 6);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sessao_do_codex_e_achada_em_outro_dia_e_no_arquivo_que_a_volta_cria() {
        let root = tempfile::tempdir().unwrap();
        let write = |day: &str, name: &str, total: u64| {
            let dir = root.path().join("sessions").join(day);
            fs::create_dir_all(&dir).unwrap();
            let usage = serde_json::json!({ "type": "event_msg", "payload": { "type": "token_count", "info": { "total_token_usage": { "input_tokens": total, "output_tokens": 0, "total_tokens": total } },
                "rate_limits": { "plan_type": "plus" } } });
            fs::write(dir.join(name), format!("{usage}\n")).unwrap();
        };
        let read = || {
            let turn = codex_turn(root.path(), "t1", None)?;
            Some((turn.plan, turn.session_tokens.map(|t| t.input)))
        };
        // Aberta semanas antes de a tarefa a continuar.
        write("2026/10/01", "rollout-2026-10-01T08-00-00-t1.jsonl", 1000);
        assert_eq!(read(), Some((Some("plus".into()), Some(1000))));
        // Depois de voltar, o Codex grava num arquivo novo, no mesmo dia ou em outro, que não precisa ser o de hoje.
        write("2026/10/01", "rollout-2026-10-01T09-00-00-t1_r2.jsonl", 3000);
        assert_eq!(read(), Some((Some("plus".into()), Some(3000))));
        write("2026/11/24", "rollout-2026-11-24T09-00-00-t1_r3.jsonl", 7000);
        assert_eq!(read(), Some((Some("plus".into()), Some(7000))));
        let homes = Homes { claude: vec![], codex: root.path().into(), omp: root.path().join("x"), agy: root.path().join("x") };
        assert!(session_file(&homes, Agent::Codex, "t1", None).unwrap().ends_with("rollout-2026-11-24T09-00-00-t1_r3.jsonl"));
        // Arquivada, ela sai da pasta das datas; a que ainda está lá vale mais.
        write("../archived_sessions", "rollout-2026-11-25T09-00-00-t1.jsonl", 1);
        write("../archived_sessions", "rollout-2026-11-25T09-00-00-t2.jsonl", 1);
        assert!(session_file(&homes, Agent::Codex, "t1", None).unwrap().ends_with("rollout-2026-11-24T09-00-00-t1_r3.jsonl"));
        assert!(session_file(&homes, Agent::Codex, "t2", None).is_some_and(|path| path.ends_with("rollout-2026-11-25T09-00-00-t2.jsonl")));
        // O id de outra sessão, ou o do rollout, não é o desta.
        assert!(codex_turn(root.path(), "r3", None).is_none() && codex_turn(root.path(), "1", None).is_none());
    }

    #[test]
    fn a_fala_do_claude_no_meio_do_turno_nao_e_raciocinio() {
        let line = |display: &str, thinking: &str| {
            format!(r#"{{"type":"assistant","sessionId":"c1"{display},"message":{{"role":"assistant","content":[{{"type":"thinking","thinking":"{thinking}","signature":"x"}}]}}}}"#)
        };
        let updates = r#","thinkingDisplay":"updates""#;
        let log = [line(updates, ""), line(&format!(r#"{updates},"staysIfReplyIsCut":true"#), "Achei a causa."), line("", "pensando")].join("\n");
        let events = parse_conversation(log.as_bytes(), Agent::ClaudeCode, "c1", false).unwrap();
        let kinds: Vec<Value> = events.iter().map(|e| serde_json::to_value(&e.kind).unwrap()).collect();
        assert_eq!(kinds, [
            serde_json::json!({ "type": "message", "text": "Achei a causa." }),
            serde_json::json!({ "type": "thinking", "text": "pensando" }),
        ]);
    }

    #[test]
    fn o_comando_de_barra_que_abre_a_sessao_do_claude_vira_o_titulo() {
        let row = |content: &str| serde_json::json!({ "type": "user", "sessionId": "c1", "cwd": "/projeto", "message": { "role": "user", "content": content } }).to_string() + "\n";
        let log = [
            row("<command-name>/clear</command-name>\n<command-message>clear</command-message>\n<command-args></command-args>"),
            row("<command-message>revisar</command-message>\n<command-name>/revisar</command-name>\n<command-args>o PR 12</command-args>"),
            row("agora corrija"),
        ]
        .concat();
        let root = tempfile::tempdir().unwrap();
        let reader = claude_reader(root.path(), &[("-projeto", "c1", log)]);
        assert_eq!(reader.list(vec!["/projeto".into()]).sessions[0].title.as_deref(), Some("/revisar o PR 12"));
    }

    #[test]
    fn o_resumo_da_compactacao_do_claude_nao_e_mensagem_do_usuario() {
        // Linhas reais (encurtadas, 2.1.358): depois do `compact_boundary` a CLI grava o resumo no papel do usuário.
        let summary = r#"{"type":"user","sessionId":"c1","cwd":"/projeto","isSidechain":false,"isVisibleInTranscriptOnly":true,"isCompactSummary":true,"message":{"role":"user","content":"This session is being continued from a previous conversation that ran out of context."}}"#;
        let asked = claude_line("c1", "/projeto");
        let log = format!("{}{summary}\n", asked.replace(r#""type":"user""#, r#""type":"user","isSidechain":false"#));
        assert_eq!(texts(parse_conversation(log.as_bytes(), Agent::ClaudeCode, "c1", false).unwrap()), ["Primeiro pedido"]);

        // A sessão que começa pelo resumo (continuada num arquivo novo) não leva ele no título.
        let root = tempfile::tempdir().unwrap();
        let reader = claude_reader(root.path(), &[("-projeto", "c1", format!("{summary}\n{asked}"))]);
        assert_eq!(reader.list(vec!["/projeto".into()]).sessions[0].title.as_deref(), Some("Primeiro pedido"));
    }

    #[test]
    fn comandos_de_barra_do_claude_aparecem_como_foram_digitados() {
        let row = |content: &str| serde_json::json!({ "type": "user", "sessionId": "c1", "message": { "role": "user", "content": content } }).to_string() + "\n";
        let log = [
            row("<command-name>/clear</command-name>\n            <command-message>clear</command-message>\n            <command-args></command-args>"),
            row("<local-command-stdout>Set model to opus</local-command-stdout>"),
            row("<command-message>revisar</command-message>\n<command-name>/revisar</command-name>\n<command-args>o PR 12</command-args>"),
            row("<command-message>init</command-message>\n<command-name>/init</command-name>"),
            row("corrija o login"),
        ]
        .concat();
        let typed = ["/revisar o PR 12", "/init", "corrija o login"];
        assert_eq!(texts(parse_conversation(log.as_bytes(), Agent::ClaudeCode, "c1", false).unwrap()), typed);
        // A conversa da tarefa no terminal também: a resposta não fica sem a pergunta.
        assert_eq!(texts(chunk_events(Agent::ClaudeCode, "c1", &log)), typed);
    }

    #[test]
    fn a_fala_do_claude_aparece_com_o_resumo_do_raciocinio_ligado() {
        let line = |signature: &str, text: &str| serde_json::json!({
            "type": "assistant", "sessionId": "c1", "thinkingDisplay": "summarized",
            "message": { "role": "assistant", "content": [{ "type": "thinking", "thinking": text, "signature": signature }] }
        }).to_string();
        // O começo de assinaturas reais (2.1.358).
        let log = [
            line("CAQS6AYKEAgkGAI4AUIIdGhpbmtpbmcSDEzDdJ84OAbPifqYEBoMI6kktQth", "pensando"),
            line("CAQS9goKEQgkGAI4AUIJbmFycmF0aW9uEgz4plySIOgRk8RGmzsaDP0I9nKh", "Quase pronto."),
        ].join("\n");
        let events = parse_conversation(log.as_bytes(), Agent::ClaudeCode, "c1", false).unwrap();
        let kinds: Vec<Value> = events.iter().map(|e| serde_json::to_value(&e.kind).unwrap()).collect();
        assert_eq!(kinds, [
            serde_json::json!({ "type": "thinking", "text": "pensando" }),
            serde_json::json!({ "type": "message", "text": "Quase pronto." }),
        ]);
    }

    #[test]
    fn fork_do_codex_aparece_ao_lado_da_sessao_de_origem() {
        let root = tempfile::tempdir().unwrap();
        let write = |id: &str, lines: &[Value]| {
            let dir = root.path().join("codex/sessions/2026/11/24");
            fs::create_dir_all(&dir).unwrap();
            let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
            fs::write(dir.join(format!("rollout-2026-11-24T00-00-00-{id}.jsonl")), text).unwrap();
        };
        let meta = |id: &str| serde_json::json!({ "type": "session_meta", "payload": { "id": id, "cwd": "/projeto" } });
        let said = serde_json::json!({ "type": "event_msg", "payload": { "type": "user_message", "message": "Oi" } });
        write("pai", &[meta("pai"), said.clone()]);
        // O fork traz o histórico da origem, com o `session_meta` dela.
        write("fork", &[meta("fork"), meta("pai"), said]);
        let none = root.path().join("x");
        let (list, _) = collect_sessions(&[], &root.path().join("codex"), &none, &none, &Roots::new(vec!["/projeto".into()]));
        let mut ids: Vec<&str> = list.sessions.iter().map(|s| s.id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(ids, ["fork", "pai"]);
    }

    #[test]
    fn limites_do_codex_vem_do_ultimo_token_count_da_sessao() {
        let root = std::env::temp_dir().join(format!("agent-vision-limits-test-{}", std::process::id()));
        let day = root.join("sessions/2026/11/24");
        fs::create_dir_all(&day).unwrap();
        let old = r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":10.0,"window_minutes":300,"resets_at":1795504593}}}}"#;
        let new = r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":{"limit_id":"codex","primary":{"used_percent":97.0,"window_minutes":300,"resets_at":1795504593},"secondary":{"used_percent":100.0,"window_minutes":10080,"resets_at":1795561976},"credits":null,"plan_type":"plus"}}}"#;
        let context = r#"{"type":"turn_context","payload":{"model":"gpt-6.2-sol"}}"#;
        fs::write(day.join("rollout-2026-11-24T05-15-26-t1.jsonl"), format!("{context}\n{old}\n{new}\n{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"agent_message\"}}}}\n")).unwrap();
        fs::write(day.join("rollout-2026-11-24T05-15-26-outra.jsonl"), format!("{old}\n")).unwrap();

        let turn = codex_turn(&root, "t1", None).unwrap();
        assert_eq!(turn.plan.as_deref(), Some("plus"));
        assert_eq!(turn.model.as_deref(), Some("gpt-6.2-sol"));
        let limits = turn.limits.unwrap();
        assert_eq!(limits.len(), 2);
        assert_eq!((limits[0].window.as_str(), limits[0].used_percent), ("five_hour", Some(97.0)));
        assert_eq!(limits[0].resets_at.unwrap().timestamp(), 1795504593);
        assert_eq!(limits[1].window, "weekly");
        assert_eq!(limits[1].status, crate::model::LimitStatus::Rejected);
        assert!(codex_turn(&root, "inexistente", None).is_none());
        assert!(codex_turn(&root, "../t1", None).is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn modelo_do_codex_e_achado_no_comeco_de_um_turno_longo() {
        let root = tempfile::tempdir().unwrap();
        let day = root.path().join("sessions/2026/12/12");
        fs::create_dir_all(&day).unwrap();
        let context = |model: &str| serde_json::json!({ "type": "turn_context", "payload": { "model": model } });
        let output = serde_json::json!({ "type": "response_item", "payload": { "output": "x".repeat(64 * 1024) } });
        // O turno passa de duas leituras: 512 KB e 2 MB.
        let long = format!("{output}\n").repeat(40);
        fs::write(day.join("rollout-2026-12-12T15-44-52-t1.jsonl"), format!("{}\n{}\n{long}", context("gpt-6"), context("gpt-6.3-astra"))).unwrap();
        fs::write(day.join("rollout-2026-12-12T15-44-52-t2.jsonl"), &long).unwrap();
        assert_eq!(codex_turn(root.path(), "t1", None).unwrap().model.as_deref(), Some("gpt-6.3-astra"));
        assert_eq!(codex_turn(root.path(), "t2", None).unwrap().model, None);
    }

    #[test]
    fn imagens_geradas_pelo_codex_so_do_turno_e_so_imagem_de_verdade() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("generated_images/t1");
        fs::create_dir_all(&dir).unwrap();
        let png = b"\x89PNG\r\n\x1a\nresto";
        let turn = chrono::Utc::now();
        let at = |secs: i64| std::time::SystemTime::from(turn + chrono::Duration::seconds(secs));
        let write = |name: &str, bytes: &[u8], when| {
            let file = File::create(dir.join(name)).unwrap();
            std::io::Write::write_all(&mut &file, bytes).unwrap();
            file.set_modified(when).unwrap();
        };
        write("antiga.png", png, at(-600));
        write("segunda.png", png, at(5));
        write("primeira.png", png, at(2));
        write("falsa.png", b"<svg/>", at(3));
        write("notas.txt", png, at(3));
        // SVG de verdade vale: a pasta é da sessão local.
        write("diagrama.svg", br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#, at(4));
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("primeira.png"), dir.join("link.png")).unwrap();

        let images = codex_generated_images(root.path(), "t1", turn);
        let names: Vec<_> = images.iter().map(|i| Path::new(&i.path).file_name().unwrap().to_str().unwrap()).collect();
        // Da mais antiga à mais nova, sem a de outro turno, a que não é imagem, o texto e o link.
        assert_eq!(names, ["primeira.png", "diagrama.svg", "segunda.png"]);
        assert_eq!(images[0].image.mime, "image/png");
        assert_eq!(images[1].image.mime, "image/svg+xml");
        assert!(images[0].image.data.is_some());
        assert!(codex_generated_images(root.path(), "../t1", turn).is_empty());
        assert!(codex_generated_images(root.path(), "outra", turn).is_empty());
    }

    #[test]
    fn a_conversa_guardada_do_omp_leva_o_diff_da_edicao() {
        let row = r#"{"type":"message","timestamp":"2026-11-23T02:00:00Z","message":{"role":"toolResult","toolCallId":"e1","toolName":"edit","content":[{"type":"text","text":"[a.txt#13A4]"}],"details":{"diff":" 1|antes\n+2|nova","path":"/projeto/a.txt","op":"update"},"isError":false}}"#;
        let events = parse_conversation(row.as_bytes(), Agent::Omp, "s", false).unwrap();
        let [ConversationKind::ToolResult { patch: Some(patch), .. }] = events.iter().map(|e| &e.kind).collect::<Vec<_>>()[..] else {
            panic!("sem o diff da edição")
        };
        assert_eq!((patch.added, patch.removed, patch.diff.as_str()), (1, 0, " antes\n+nova"));
    }

    #[test]
    fn code_mode_mostra_a_saida_das_chamadas_do_script() {
        let call = |id: &str, content: &str, is_error: bool, result: &str| {
            format!(r#"{{"type":"user","sessionId":"s","isVirtual":true,"message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{id}","content":"{content}","is_error":{is_error}}}]}},"toolUseResult":{result}}}"#)
        };
        let lines = [
            call("bash", "", false, r#"{"stdout":"oi\n","stderr":"aviso","interrupted":false,"isImage":false,"noOutputExpected":false}"#),
            call("read", "", false, r##"{"type":"text","file":{"filePath":"/p/README.md","content":"# agent-vision","numLines":1,"startLine":1,"totalLines":94}}"##),
            call("edit", "", false, r#"{"filePath":"/p/a.rs","originalFile":"tudo","structuredPatch":[]}"#),
            call("mcp", "", false, r#"{"presets":[]}"#),
            call("erro", "Exit code 2", true, "null"),
            // Fora do Code Mode, um resultado vazio continua vazio.
            r#"{"type":"user","sessionId":"s","message":{"content":[{"type":"tool_result","tool_use_id":"normal","content":""}]},"toolUseResult":{"stdout":"x"}}"#.to_owned(),
        ];
        let events = parse_conversation(lines.join("\n").as_bytes(), Agent::ClaudeCode, "s", false).unwrap();
        let got: Vec<_> = events.iter().map(|e| match &e.kind {
            ConversationKind::ToolResult { id, output, is_error, .. } => (id.as_str(), output.as_str(), *is_error),
            _ => panic!("só resultados"),
        }).collect();
        assert_eq!(got, [
            ("bash", "oi\naviso", false),
            ("read", "# agent-vision", false),
            ("edit", "/p/a.rs", false),
            ("mcp", r#"{"presets":[]}"#, false),
            ("erro", "Exit code 2", true),
            ("normal", "", false),
        ]);
    }

    #[test]
    fn titulo_de_um_pedido_de_varias_linhas_fica_numa_so() {
        assert_eq!(preview(" Corrija:\n\n- o  teste\n- o mural\n").as_deref(), Some("Corrija: - o teste - o mural"));
        let long = preview(&"é ".repeat(200)).unwrap();
        assert_eq!((long.chars().count(), long.ends_with('…')), (161, true));
        let root = tempfile::tempdir().unwrap();
        let line = serde_json::json!({ "type": "user", "sessionId": "c1", "cwd": "/projeto", "message": { "content": "Corrija\no alvo" } }).to_string();
        let hits = claude_reader(root.path(), &[("-projeto", "c1", line)]).search(vec!["/projeto".into()], "alvo", 5);
        assert_eq!(hits[0].snippets.len(), 1, "o título e o pedido são o mesmo trecho: {:?}", hits[0].snippets);
    }

    #[test]
    fn o_mural_mostra_o_comando_do_antigravity() {
        assert_eq!(tool_summary(&serde_json::json!({ "WaitMsBeforeAsync": 5, "CommandLine": "cargo test" })).as_deref(), Some("cargo test"));
        assert_eq!(tool_summary(&serde_json::json!({ "AbsolutePath": "/p/a.rs", "StartLine": 1 })).as_deref(), Some("/p/a.rs"));
    }

    /// O bloco que o daemon junta à mensagem (ADR 0068) não é do usuário: nem título, nem mural, nem busca.
    #[test]
    fn o_resultado_dos_comandos_fica_fora_do_titulo_do_mural_e_da_busca() {
        let root = tempfile::tempdir().unwrap();
        let commands: crate::model::MessagePart = serde_json::from_value(serde_json::json!({
            "type": "commands", "results": [{ "command": "ls", "cwd": "/p", "status": "succeeded", "exit_code": 0, "output": "zebra", "truncated": false }],
        })).unwrap();
        let text = crate::model::compose("Arrume isto", &[commands]);
        let line = serde_json::json!({ "type": "user", "sessionId": "c1", "cwd": "/projeto", "message": { "content": text } }).to_string() + "\n";
        let reader = claude_reader(root.path(), &[("-projeto", "c1", line.clone())]);
        let projects = vec!["/projeto".to_owned()];
        assert_eq!(reader.list(projects.clone()).sessions[0].title.as_deref(), Some("Arrume isto"));
        assert!(reader.search(projects.clone(), "zebra", 5).is_empty());
        assert_eq!(reader.search(projects.clone(), "arrume", 5).len(), 1);
        let lines = recent_lines(&root.path().join("claude/projects/-projeto/c1.jsonl"), Agent::ClaudeCode, "c1", Some("/projeto"), &projects);
        assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["Arrume isto"]);
    }

    #[test]
    fn code_mode_ligado_antes_do_fim_lido_ainda_vale() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("c1.jsonl");
        let filler = format!("{{\"type\":\"user\",\"message\":\"{}\"}}\n", "x".repeat(MODE_TAIL_BYTES as usize));
        fs::write(&path, format!("{{\"type\":\"repl-mode\",\"replMode\":true,\"sessionId\":\"s\"}}\n{filler}")).unwrap();
        assert!(claude_code_mode(&path));
    }

    #[test]
    fn uma_linha_estragada_no_indice_do_codex_nao_esconde_os_nomes_seguintes() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("indice.jsonl");
        fs::write(&path, b"{\"id\":\"a\"}\n{\"id\":\"\xff\"}\n{\"id\":\"b\"}\n").unwrap();
        let ids: Vec<String> = records(&path).unwrap().filter_map(|row| row["id"].as_str().map(str::to_owned)).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    /// O que o Codex injeta no papel do usuário (formatos de sessões reais) não é fala da pessoa.
    #[test]
    fn conversa_do_codex_esconde_o_que_a_cli_injeta_e_mostra_a_mensagem_so_com_imagem() {
        let user = |content: Value| serde_json::json!({ "type": "response_item", "payload": { "type": "message", "role": "user", "content": content } }).to_string();
        let text = |text: &str| serde_json::json!({ "type": "input_text", "text": text });
        let image = serde_json::json!({ "type": "input_image", "image_url": "data:image/png;base64,AAAA" });
        let rows = [
            user(serde_json::json!([text("# AGENTS.md instructions for /projeto\n\n<INSTRUCTIONS>\nregras\n</INSTRUCTIONS>"), text("<environment_context>x</environment_context>")])),
            user(serde_json::json!([text("<turn_aborted>\nO turno parou.\n</turn_aborted>")])),
            user(serde_json::json!([text("<image name=[Image #1] path=\"/tmp/a.png\">"), image, text("</image>"), text("O que é isto?")])),
            user(serde_json::json!([text("<image name=[Image #1] path=\"/tmp/a.png\">"), image, text("</image>")])),
            user(serde_json::json!([text("# AGENTS.md instructions precisam mudar")])),
        ].join("\n");
        assert_eq!(texts(parse_conversation(rows.as_bytes(), Agent::Codex, "x", false).unwrap()), ["O que é isto?", "[imagem]", "# AGENTS.md instructions precisam mudar"]);

        let claude = r#"{"type":"user","sessionId":"c","message":{"role":"user","content":[{"type":"image","source":{}},{"type":"image","source":{}}]}}"#;
        assert_eq!(texts(parse_conversation(claude.as_bytes(), Agent::ClaudeCode, "c", false).unwrap()), ["[imagem] [imagem]"]);
    }

    #[test]
    fn conversa_do_codex_mostra_falha_raciocinio_e_busca_na_web() {
        let rows = [
            r#"{"type":"response_item","payload":{"type":"reasoning","summary":[{"type":"summary_text","text":"Vou procurar."}],"encrypted_content":"gAAA"}}"#,
            r#"{"type":"response_item","payload":{"type":"reasoning","summary":[],"encrypted_content":"gAAA"}}"#,
            r#"{"type":"response_item","payload":{"type":"web_search_call","status":"completed","action":{"type":"search","query":"axum 0.9"}}}"#,
            r#"{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"c1","output":[{"type":"input_text","text":"Script failed\nWall time 0.1 seconds"}]}}"#,
            r#"{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"c2","output":[{"type":"input_text","text":"Script completed\nScript failed"}]}}"#,
        ].join("\n");
        let events = parse_conversation(rows.as_bytes(), Agent::Codex, "x", false).unwrap();
        let kinds: Vec<String> = events.iter().map(|e| match &e.kind {
            ConversationKind::Thinking { text } => format!("pensa {text}"),
            ConversationKind::ToolCall { name, input, .. } => format!("{name} {}", input["query"]),
            ConversationKind::ToolResult { is_error, .. } => format!("erro {is_error}"),
            _ => "outro".into(),
        }).collect();
        assert_eq!(kinds, ["pensa Vou procurar.", "web_search \"axum 0.9\"", "erro false", "erro true", "erro false"]);

        // Lida aos pedaços, cada busca continua com o próprio id.
        let id = |ts: &str| {
            let row = format!(r#"{{"timestamp":"{ts}","type":"response_item","payload":{{"type":"web_search_call","action":{{"query":"axum"}}}}}}"#);
            match parse_conversation(row.as_bytes(), Agent::Codex, "x", false).unwrap().remove(0).kind {
                ConversationKind::ToolCall { id, .. } => id,
                _ => panic!(),
            }
        };
        assert_ne!(id("2026-12-22T10:00:00Z"), id("2026-12-22T10:00:05Z"));
    }

    /// `codex resume` grava em `<conversa>_<volta>`: o processo está na conversa, e não na volta.
    #[cfg(target_os = "linux")]
    #[test]
    fn processo_do_codex_que_voltou_a_uma_sessao_e_achado_pelo_id_da_conversa() {
        let root = tempfile::tempdir().unwrap();
        let homes = Homes { claude: vec![], codex: root.path().join("codex"), omp: root.path().join("omp"), agy: root.path().join("agy") };
        let dir = homes.codex.join("sessions/2026/12/22");
        fs::create_dir_all(&dir).unwrap();
        let id = "019a0000-1234-7321-8765-111111111111";
        let _open = File::create(dir.join(format!("rollout-2026-12-22T10-00-00-{id}_019a0000-aaaa-7bbb-8ccc-222222222222.jsonl"))).unwrap();
        assert_eq!(process_session(&homes, Agent::Codex, std::process::id(), None).as_deref(), Some(id));
    }

    #[test]
    fn a_lista_ve_a_sessao_que_mudou_e_a_de_um_projeto_novo() {
        let root = tempfile::tempdir().unwrap();
        let reader = claude_reader(root.path(), &[("-projeto", "c1", claude_line("c1", "/projeto"))]);
        let day = root.path().join("codex/sessions/2026/12/22");
        fs::create_dir_all(&day).unwrap();
        let codex = [
            r#"{"type":"session_meta","payload":{"id":"c2","cwd":"/outro"}}"#,
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"Pedido ao Codex"}}"#,
        ].join("\n");
        fs::write(day.join("rollout-2026-12-22T10-00-00-c2.jsonl"), codex).unwrap();
        let titles = |projects: &[&str]| {
            let mut titles: Vec<_> = reader.list(projects.iter().map(|p| (*p).to_owned()).collect()).sessions.into_iter().filter_map(|s| s.title).collect();
            titles.sort();
            titles
        };
        assert_eq!(titles(&["/projeto"]), ["Primeiro pedido"]);
        let named = claude_line("c1", "/projeto") + "{\"type\":\"custom-title\",\"customTitle\":\"Com nome\",\"sessionId\":\"c1\"}\n";
        fs::write(root.path().join("claude/projects/-projeto/c1.jsonl"), named).unwrap();
        assert_eq!(titles(&["/projeto"]), ["Com nome"]);
        assert_eq!(titles(&["/projeto", "/outro"]), ["Com nome", "Pedido ao Codex"]);
        assert_eq!(titles(&["/outro"]), ["Pedido ao Codex"]);
    }

    #[test]
    fn code_mode_vale_o_ultimo_modo_da_sessao() {
        let path = std::env::temp_dir().join(format!("av-code-mode-{}.jsonl", uuid::Uuid::new_v4()));
        let mode = |on: bool| format!("{{\"type\":\"repl-mode\",\"replMode\":{on},\"sessionId\":\"s\"}}\n");
        let user = "{\"type\":\"user\",\"message\":{\"content\":\"\\\"repl-mode\\\"\"}}\n";
        fs::write(&path, format!("{}{user}", mode(true))).unwrap();
        assert!(claude_code_mode(&path));
        fs::write(&path, format!("{}{user}{}", mode(true), mode(false))).unwrap();
        assert!(!claude_code_mode(&path));
        fs::write(&path, user).unwrap();
        assert!(!claude_code_mode(&path));
        fs::remove_file(&path).unwrap();
        assert!(!claude_code_mode(&path));
    }

    #[test]
    fn reads_only_the_selected_session_and_preserves_conversation_order() {
        let root = std::env::temp_dir().join(format!("agent-vision-session-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let write = |name: &str, text: &str| {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write(
            "claude/projects/-projeto/claude-id.jsonl",
            r#"incomplete row
{"type":"user","sessionId":"claude-id","cwd":"/projeto","message":{"content":[{"type":"text","text":"Prompt Claude"}]}}
{"type":"user","sessionId":"claude-id","isMeta":true,"message":{"content":"Contexto interno"}}
{"type":"assistant","sessionId":"claude-id","isSidechain":true,"message":{"content":"Outro agente"}}
{"type":"assistant","sessionId":"claude-id","message":{"content":[{"type":"tool_use","id":"call-1","name":"Bash","input":{"command":"ls"}}]}}
{"type":"user","sessionId":"claude-id","message":{"content":[{"type":"tool_result","tool_use_id":"call-1","content":[{"type":"text","text":"a.txt"}],"is_error":true}]}}
{"type":"assistant","sessionId":"claude-id","message":{"content":"Resposta Claude"}}"#,
        );
        write("claude/projects/-projeto/claude-id/subagents/agent-1.jsonl", "{}");
        write(
            "claude/projects/-outro/outside-claude.jsonl",
            r#"{"type":"user","sessionId":"outside-claude","cwd":"/outro","message":{"content":"Fora"}}"#,
        );
        write(
            "claude/projects/-projeto-velho/collision.jsonl",
            r#"{"type":"user","sessionId":"collision","cwd":"/projeto-velho","message":{"content":"Prefixo parecido"}}"#,
        );
        write(
            "codex/sessions/2026/11/24/rollout-2026-11-24T00-00-00-outside-codex.jsonl",
            r#"{"type":"session_meta","payload":{"id":"outside-codex","cwd":"/outro"}}"#,
        );
        write(
            "codex/session_index.jsonl",
            r#"{"id":"codex-id","thread_name":"Título Codex"}"#,
        );
        write(
            "codex/archived_sessions/rollout-2026-11-24T00-00-00-codex-id.jsonl",
            r#"{"type":"session_meta","payload":{"id":"codex-id","cwd":"/projeto"}}"#,
        );
        write(
            "codex/sessions/2026/11/24/rollout-2026-11-24T00-00-00-codex-id.jsonl",
            r#"{"type":"session_meta","payload":{"id":"codex-id","cwd":"/projeto"}}
{"type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"Instruções internas"}]}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>cwd</environment_context>"},{"type":"input_text","text":"Prompt Codex"}]}}
{"type":"event_msg","payload":{"type":"user_message","message":"Prompt Codex"}}
{"type":"response_item","payload":{"type":"function_call","call_id":"call-2","name":"shell","arguments":"{\"command\":\"pwd\"}"}}
{"type":"response_item","payload":{"type":"function_call_output","call_id":"call-2","output":"/projeto"}}
{"type":"response_item","timestamp":"2026-11-24T00:00:00Z","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Resposta Codex"}]}}"#,
        );
        write(
            "codex/archived_sessions/rollout-2026-11-23T00-00-00-archived-id.jsonl",
            r#"{"type":"session_meta","payload":{"id":"archived-id","cwd":"/projeto"}}"#,
        );
        write(
            "omp/sessions/-projeto/2026-11-24T00-00-00-000Z_omp-id.jsonl",
            "{\"type\":\"title\",\"title\":\"\u{F03D8} Título Oh My Pi\"}\n\
{\"type\":\"session\",\"id\":\"omp-id\",\"cwd\":\"/projeto/app\"}\n\
{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Prompt OMP\"}]}}\n\
{\"type\":\"message\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"thinking\",\"thinking\":\"Pensando\"},{\"type\":\"toolCall\",\"id\":\"call-3\",\"name\":\"bash\",\"arguments\":{\"command\":\"ls\"}}]}}\n\
{\"type\":\"message\",\"message\":{\"role\":\"toolResult\",\"toolCallId\":\"call-3\",\"content\":[{\"type\":\"text\",\"text\":\"b.txt\"}],\"isError\":false}}\n\
{\"type\":\"custom\",\"data\":{}}\n\
{\"type\":\"message\",\"timestamp\":\"2026-11-24T00:00:01Z\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"Resposta OMP\"}]}}",
        );
        write("omp/sessions/-projeto/2026-11-24T00-00-00-000Z_omp-id/sub.jsonl", "{}");
        write(
            "omp/sessions/-outro/2026-11-24T00-00-00-000Z_outside-omp.jsonl",
            r#"{"type":"session","id":"outside-omp","cwd":"/outro"}"#,
        );

        let reader = SessionReader::new(Some(Homes {
            claude: vec![root.join("claude")],
            codex: root.join("codex"),
            omp: root.join("omp"), agy: root.join("agy"),
        }));
        assert!(reader.conversation(vec!["/projeto".into()], Agent::Omp, "outside-omp").unwrap().is_none());
        assert!(reader.conversation(vec!["/projeto".into()], Agent::Omp, "omp-id").unwrap().is_some());
        assert!(SessionReader::new(None).list(vec!["/projeto".into()]).sessions.is_empty());
        let homes = |roots| collect_sessions(&[root.join("claude")], &root.join("codex"), &root.join("omp"), &root.join("agy"), &Roots::new(roots));
        let (none, _) = homes(Vec::new());
        assert!(none.sessions.is_empty());
        let (output, paths) = homes(vec!["/projeto/".into()]);
        let read = |agent, id: &str| {
            let path = &paths[&(agent, id.to_owned())];
            serde_json::to_value(conversation(path, agent, id).unwrap()).unwrap()
        };
        let claude = read(Agent::ClaudeCode, "claude-id");
        let codex = read(Agent::Codex, "codex-id");
        let omp = read(Agent::Omp, "omp-id");
        fs::remove_dir_all(root).unwrap();
        assert_eq!(output.unreadable, 0);
        assert_eq!(output.sessions.len(), 4);
        let find = |id| output.sessions.iter().find(|entry| entry.id == id).unwrap();
        assert_eq!(find("claude-id").title.as_deref(), Some("Prompt Claude"));
        assert_eq!(find("codex-id").title.as_deref(), Some("Título Codex"));
        assert_eq!(find("codex-id").cwd.as_deref(), Some("/projeto"));
        assert!(!find("codex-id").archived);
        assert!(find("archived-id").archived);
        assert_eq!(find("omp-id").title.as_deref(), Some("Título Oh My Pi"));
        assert_eq!(find("omp-id").cwd.as_deref(), Some("/projeto/app"));
        assert_eq!(claude, serde_json::json!([
            {"ts":null,"type":"user_message","text":"Prompt Claude"},
            {"ts":null,"type":"tool_call","id":"call-1","name":"Bash","input":{"command":"ls"}},
            {"ts":null,"type":"tool_result","id":"call-1","output":"a.txt","is_error":true},
            {"ts":null,"type":"message","text":"Resposta Claude"}
        ]));
        assert_eq!(codex, serde_json::json!([
            {"ts":null,"type":"user_message","text":"Prompt Codex"},
            {"ts":null,"type":"tool_call","id":"call-2","name":"shell","input":{"command":"pwd"}},
            {"ts":null,"type":"tool_result","id":"call-2","output":"/projeto","is_error":false},
            {"ts":"2026-11-24T00:00:00Z","type":"message","text":"Resposta Codex"}
        ]));
        assert_eq!(omp, serde_json::json!([
            {"ts":null,"type":"user_message","text":"Prompt OMP"},
            {"ts":null,"type":"thinking","text":"Pensando"},
            {"ts":null,"type":"tool_call","id":"call-3","name":"bash","input":{"command":"ls"}},
            {"ts":null,"type":"tool_result","id":"call-3","output":"b.txt","is_error":false},
            {"ts":"2026-11-24T00:00:01Z","type":"message","text":"Resposta OMP"}
        ]));
    }
    /// Um leitor com as sessões do Claude Code de `/projeto`, uma por arquivo de `files` (pasta, id e linhas).
    fn claude_reader(root: &Path, files: &[(&str, &str, String)]) -> SessionReader {
        for (dir, id, text) in files {
            let dir = root.join("claude/projects").join(dir);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(format!("{id}.jsonl")), text).unwrap();
        }
        SessionReader::new(Some(Homes { claude: vec![root.join("claude")], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") }))
    }

    fn claude_line(id: &str, cwd: &str) -> String {
        serde_json::json!({ "type": "user", "sessionId": id, "cwd": cwd, "message": { "content": "Primeiro pedido" } }).to_string() + "\n"
    }

    #[test]
    fn sessao_do_claude_leva_o_nome_do_usuario_e_senao_o_que_a_cli_gerou() {
        let root = tempfile::tempdir().unwrap();
        let name = |kind: &str, key: &str, id: &str, value: Value| serde_json::json!({ "type": kind, key: value, "sessionId": id }).to_string() + "\n";
        let ai = |id: &str, value: &str| name("ai-title", "aiTitle", id, value.into());
        let custom = |id: &str, value: Value| name("custom-title", "customTitle", id, value);
        let reader = claude_reader(root.path(), &[
            ("-projeto", "dado", claude_line("dado", "/projeto") + &custom("dado", "Velho".into()) + &custom("dado", "Meu nome".into()) + &ai("dado", "Gerado")),
            ("-projeto", "gerado", claude_line("gerado", "/projeto") + &ai("gerado", "Antes") + &ai("gerado", "Gerado") + &custom("gerado", " ".into())),
            ("-projeto", "nenhum", claude_line("nenhum", "/projeto") + &custom("nenhum", 3.into()) + &custom("outra", "De outra".into())),
        ]);
        let list = reader.list(vec!["/projeto".into()]);
        let title = |id: &str| list.sessions.iter().find(|s| s.id == id).unwrap().title.as_deref();
        assert_eq!((title("dado"), title("gerado"), title("nenhum")), (Some("Meu nome"), Some("Gerado"), Some("Primeiro pedido")));
    }

    #[test]
    fn sessao_numa_pasta_com_emoji_no_caminho_e_achada() {
        let root = tempfile::tempdir().unwrap();
        let reader = claude_reader(root.path(), &[("-casa---app-api", "c1", claude_line("c1", "/casa/🚀app/api"))]);
        assert_eq!(reader.list(vec!["/casa/🚀app/api".into()]).sessions.len(), 1);
    }

    #[test]
    fn conversa_de_um_projeto_removido_nao_abre_pela_lista_antiga() {
        let root = tempfile::tempdir().unwrap();
        let reader = claude_reader(root.path(), &[("-projeto", "c1", claude_line("c1", "/projeto"))]);
        assert_eq!(reader.list(vec!["/projeto".into()]).sessions.len(), 1);
        let open = |projects: &[&str]| reader.conversation(projects.iter().map(|p| (*p).to_owned()).collect(), Agent::ClaudeCode, "c1").unwrap().is_some();
        assert!(open(&["/projeto", "/outro"]));
        assert!(!open(&["/outro"]));
    }

    #[test]
    fn busca_ignora_acentos_exige_todas_as_palavras_e_marca_os_trechos() {
        let root = std::env::temp_dir().join(format!("agent-vision-session-search-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let write = |name: &str, text: &str| {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write(
            "claude/projects/-projeto/claude-id.jsonl",
            r#"{"type":"user","sessionId":"claude-id","cwd":"/projeto","message":{"content":"Corrigir a Migração do banco"}}
{"type":"assistant","sessionId":"claude-id","isSidechain":true,"message":{"content":"migracao escondida"}}
{"type":"assistant","sessionId":"claude-id","message":{"content":[{"type":"tool_use","id":"c1","name":"Bash","input":{"command":"ls"}}]}}
{"type":"user","sessionId":"claude-id","message":{"content":[{"type":"tool_result","tool_use_id":"c1","content":"saida com migracao"}]}}
{"type":"assistant","sessionId":"claude-id","message":{"content":"Pronto: a migracao do banco rodou."}}"#,
        );
        write(
            "codex/sessions/2026/11/24/rollout-2026-11-24T00-00-00-codex-id.jsonl",
            r#"{"type":"session_meta","payload":{"id":"codex-id","cwd":"/projeto"}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Ajustar o login"}]}}
{"type":"response_item","payload":{"type":"function_call","call_id":"c2","name":"apply_patch","arguments":"{}"}}"#,
        );
        write(
            "omp/sessions/-outro/2026-11-24T00-00-00-000Z_omp-id.jsonl",
            r#"{"type":"session","id":"omp-id","cwd":"/outro"}
{"type":"message","message":{"role":"user","content":"migração fora do projeto"}}"#,
        );
        let reader = SessionReader::new(Some(Homes {
            claude: vec![root.join("claude")],
            codex: root.join("codex"),
            omp: root.join("omp"), agy: root.join("agy"),
        }));
        let search = |query: &str, limit| {
            serde_json::to_value(reader.search(vec!["/projeto".into(), "/outro2".into()], query, limit)).unwrap()
        };
        let migracao = search("MIGRACAO banco", 10);
        let patch = search("apply_patch", 10);
        let none = search("migração login", 10);
        let empty = search("  ...  ", 10);
        let limited = search("a", 1);
        let roots = vec!["/projeto".to_owned(), "/outro".to_owned()];
        for dir in ["/projeto", "/outro"] {
            let hits = reader.search_in(roots.clone(), "migração", 1, |cwd| cwd == dir);
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].session.cwd.as_deref(), Some(dir));
        }
        let opened = reader.conversation(vec!["/projeto".into()], Agent::Codex, "codex-id").unwrap();
        fs::remove_dir_all(&root).unwrap();

        assert_eq!(migracao.as_array().unwrap().len(), 1);
        assert_eq!(migracao[0]["session"]["id"], "claude-id");
        assert_eq!(migracao[0]["session"]["agent"], "claude_code");
        assert_eq!(migracao[0]["snippets"], serde_json::json!([
            "Corrigir a \u{2}Migração\u{3} do \u{2}banco\u{3}",
            "Pronto: a \u{2}migracao\u{3} do \u{2}banco\u{3} rodou.",
        ]));
        assert_eq!(patch[0]["session"]["id"], "codex-id");
        assert_eq!(patch[0]["snippets"], serde_json::json!(["\u{2}apply_patch\u{3}"]));
        assert_eq!(none, serde_json::json!([]));
        assert_eq!(empty, serde_json::json!([]));
        assert_eq!(limited.as_array().unwrap().len(), 1);
        assert!(opened.is_some());
        assert!(SessionReader::new(None).search(vec!["/projeto".into()], "x", 10).is_empty());
    }

    #[test]
    fn trecho_longo_e_cortado_em_volta_do_resultado() {
        let text: Vec<char> = format!("{}alvo{}", "x".repeat(80), "y".repeat(200)).chars().collect();
        let folded: Vec<char> = text.iter().copied().map(fold).collect();
        let words = |query: &str| search_terms(query).iter().map(|t| t.iter().collect::<String>()).collect::<Vec<_>>();
        assert_eq!(words("Olá \"Erro  de Login\" \"\" fim"), ["ola", "erro de login", "fim"]);
        assert_eq!(words("sem \"par"), ["sem", "par"]);
        let ranges = matches(&folded, &search_terms("ALVO"), &mut [false]);
        let out = snippet(&text, &ranges);
        assert!(out.starts_with('…') && out.ends_with('…'));
        assert!(out.contains("\u{2}alvo\u{3}"));
        assert_eq!(out.chars().count(), 1 + SNIPPET_BEFORE + SNIPPET_AFTER + 2 + 1);
    }
}

#[cfg(test)]
mod contas_claude {
    use super::*;

    #[test]
    fn conta_vem_da_pasta_acima_de_projects() {
        assert_eq!(claude_account(Path::new("/home/u/.claude")), "claude");
        assert_eq!(claude_account(Path::new("/home/u/.claude-work")), "claude-work");
        let sub = Path::new("/home/u/.claude-work/projects/-home-u-proj/sess/subagents/agent-1.jsonl");
        assert_eq!(claude_account_of(sub).as_deref(), Some("claude-work"));
        assert_eq!(claude_account_of(Path::new("/home/u/.claude/projects/-p/s.jsonl")).as_deref(), Some("claude"));
        assert_eq!(claude_account_of(Path::new("/tmp/solto.jsonl")), None);
    }

    #[test]
    fn descobre_as_pastas_do_claude_sem_repetir_a_principal() {
        let home = std::env::temp_dir().join(format!("av-homes-{}", uuid::Uuid::new_v4()));
        for dir in [".claude/projects", ".claude-work/projects", ".claude-vazia", ".claudex/projects"] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
        }
        let found = discover_claude_homes(&home);
        assert_eq!(found, [home.join(".claude"), home.join(".claude-work")]);
        // Com CLAUDE_CONFIG_DIR=~/.claude-work, ela vem primeiro e a ~/.claude continua na lista.
        assert_eq!(claude_homes(home.join(".claude-work"), found), [home.join(".claude-work"), home.join(".claude")]);
    }
}
