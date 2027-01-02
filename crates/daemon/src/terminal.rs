//! Terminais interativos num PTY: a TUI de um agent (`claude --resume`, `codex resume`) ou um
//! shell solto (`agent` vazio) aberto pelo painel inferior do app.
//!
//! O daemon é dono do processo. Clientes se conectam por WebSocket, recebem o scrollback
//! e depois a saída ao vivo; desconectar não encerra o terminal.
//!
//! [`Pty`] (processo, leitor, scrollback e `attach`) é a parte comum com os serviços
//! (`crate::service`); o resto do arquivo é só do terminal interativo.
//!
//! - O shell solto é o do daemon (`av_core::shell`: `AV_SHELL`; sem ela, `$SHELL` no Unix e `pwsh`,
//!   `powershell` ou `cmd` no Windows), com os argumentos da sintaxe dele (`-l`, `-NoLogo`).
//! - O "Executar" da conversa ([`run`], ADR 0068) escreve um comando num shell solto que já está aberto e livre, ou
//!   num novo. O [`Pty`] acompanha a linha de comando de cada terminal para isso (`crate::shell_line`), e o fim e a saída desse
//!   comando ([`capture`]) esperam a próxima mensagem da conversa ([`report`]).
//! - O terminal que um desses comandos abriu fica **escondido** até alguém se conectar a ele. Escondido, o [`Pty`] responde quem
//!   é o terminal no lugar do xterm ([`DEVICE_QUERY`]), e ele fecha sozinho depois de [`HIDDEN_IDLE`] sem uso ([`watch`]).
//! - A TUI de um agent abre direto (sem shell), pelo caminho que o `Manager` achou no `PATH`. No Windows,
//!   o atalho padrão do npm abre pelo Node, pelo Bun ou pelo executável. Outros lotes só aceitam argumentos simples
//!   (`av_core::process::check_pty_args`): o `cmd.exe` leria aspas, `&` e `%` como sintaxe, e o PTY não
//!   tem as proteções do `Command` do Rust.
//! - **Perguntas ao terminal:** quem reconecta recebe o scrollback sem as perguntas que outro cliente já recebeu (posição
//!   do cursor, cor do fundo, quem é o terminal...): o xterm as responderia de novo, e a resposta entraria no programa
//!   como digitação ([`without_queries`]). A que ninguém recebeu ainda vai inteira.
//! - **ConPTY (Windows):** o console novo pergunta a posição do cursor e não anda até ter resposta; o [`Pty`]
//!   responde e tira a pergunta da saída ([`CURSOR_QUERY`]), senão um serviço sem cliente ficaria parado e um
//!   cliente que relê o scrollback responderia de novo. E a saída só acaba quando o pseudoconsole fecha:
//!   quando o processo sai, o [`Pty`] larga o master, para o leitor ver o fim e o `exit` ser anunciado.

pub(crate) mod auto_send;
pub(crate) mod capture;
pub(crate) mod report;
mod run;
pub(crate) mod watch;

pub use run::RunRequest;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use av_core::AgentKind;
use av_core::shell::{Dialect, Shell};
use axum::body::Bytes;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::shell_line::{Line, Reader};

/// Ao passar de `SCROLLBACK_MAX`, descarta o começo até sobrar `SCROLLBACK_KEEP`.
const SCROLLBACK_MAX: usize = 2 << 20;
const SCROLLBACK_KEEP: usize = 3 << 19;

/// Quanto um terminal que ninguém viu fica aberto sem comando nenhum. Com ele somem as variáveis e o ambiente ativado nele.
const HIDDEN_IDLE: std::time::Duration = std::time::Duration::from_secs(30 * 60);

#[derive(Debug, Deserialize)]
pub struct TerminalSpec {
    /// `None`: shell do usuário ([`shell_program`]).
    #[serde(default)]
    pub agent: Option<AgentKind>,
    pub cwd: String,
    /// Sessão a retomar; sem ela, abre uma conversa nova.
    pub session_id: Option<String>,
    pub cols: u16,
    pub rows: u16,
    /// Pasta de configuração da conta do Claude Code dona da sessão (`CLAUDE_CONFIG_DIR`). O daemon
    /// preenche pela sessão; nunca vem do cliente.
    #[serde(skip)]
    pub config_dir: Option<PathBuf>,
    /// Tarefa aberta no terminal: o daemon tira dela o agent, a pasta e a sessão, e abre um turno com o
    /// MCP da tarefa (ADR 0019).
    #[serde(default)]
    pub task_id: Option<Uuid>,
    /// Argumentos que vão antes dos que retomam a sessão (o MCP da tarefa). Só o daemon preenche.
    #[serde(skip)]
    pub extra_args: Vec<String>,
    /// Variáveis a mais para o processo (o token da tarefa). Só o daemon preenche.
    #[serde(skip)]
    pub extra_env: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TerminalInfo {
    pub id: Uuid,
    pub agent: Option<AgentKind>,
    pub cwd: String,
    pub session_id: Option<String>,
    pub exit_code: Option<i32>,
    /// Tarefa com o turno aberto neste terminal.
    pub task_id: Option<Uuid>,
}

#[derive(Debug, Clone)]
pub enum Chunk {
    Data(Bytes),
    Exit(i32),
}

struct Output {
    scrollback: Vec<u8>,
    /// Até onde do scrollback algum cliente já recebeu.
    seen: usize,
    exit_code: Option<i32>,
    tx: broadcast::Sender<Chunk>,
}

/// Pergunta da posição do cursor (`ESC [ 6 n`) que o ConPTY do Windows manda ao abrir (o `portable-pty` cria o
/// console com `PSEUDOCONSOLE_INHERIT_CURSOR`): até alguém responder, o console não anda, e um serviço sem
/// janela de log aberta ficaria parado para sempre. O [`Pty`] responde ele mesmo ([`CURSOR_REPLY`], o canto
/// de cima, onde o terminal novo começa) e tira a pergunta da saída, para nenhum cliente responder de novo
/// (nem ao reler o scrollback, o que mandaria a resposta como entrada para o programa). Só a primeira, nos
/// primeiros [`STARTUP_WINDOW`] bytes; as perguntas do próprio programa passam. No Unix não há nada disso.
const CURSOR_QUERY: &[u8] = b"\x1b[6n";
const CURSOR_REPLY: &[u8] = b"\x1b[1;1R";
const STARTUP_WINDOW: usize = 256;

/// A pergunta de quem é o terminal, nas duas formas. O fish a faz a cada prompt e espera até 10 s; sem cliente, não há xterm para
/// responder. A resposta é a do xterm (VT100 com vídeo avançado), e a pergunta sai da saída: quem se conectar depois a responderia
/// de novo, como entrada do shell.
const DEVICE_QUERY: [&[u8]; 2] = [b"\x1b[c", b"\x1b[0c"];
const DEVICE_REPLY: &[u8] = b"\x1b[?1;2c";

/// O tamanho da pergunta que o xterm responde e que começa `bytes`: quem é o terminal (`CSI c`), o estado e a posição do
/// cursor (`CSI n`), um modo (`CSI $ p`), uma configuração (`DCS $ q`) ou uma cor (`OSC 4`, `10`, `11` e `12` com `?`).
fn query_len(bytes: &[u8]) -> Option<usize> {
    match bytes {
        [0x1b, b'[', rest @ ..] => {
            let params = rest.iter().take_while(|b| (0x30..=0x3f).contains(*b)).count();
            let inter = rest[params..].iter().take_while(|b| (0x20..=0x2f).contains(*b)).count();
            let asks = match (&rest[params..params + inter], rest.get(params + inter)?) {
                (b"", b'c') => matches!(&rest[..params], b"" | b"0" | b">" | b">0"),
                (b"", b'n') => matches!(&rest[..params], b"5" | b"6" | b"?6"),
                (b"$", b'p') => true,
                _ => false,
            };
            asks.then_some(2 + params + inter + 1)
        }
        [0x1b, b']', rest @ ..] => {
            let end = rest.iter().position(|b| matches!(b, 0x07 | 0x1b))?;
            let terminator = match (rest[end], rest.get(end + 1)) {
                (0x07, _) => 1,
                (_, Some(b'\\')) => 2,
                _ => return None,
            };
            let mut fields = rest[..end].split(|b| *b == b';');
            let color = matches!(fields.next()?, b"4" | b"10" | b"11" | b"12");
            (color && fields.any(|field| field == b"?")).then_some(2 + end + terminator)
        }
        [0x1b, b'P', b'$', b'q', rest @ ..] => rest.windows(2).position(|end| end == b"\x1b\\").map(|end| 4 + end + 2),
        _ => None,
    }
}

/// `bytes` sem as perguntas ao terminal ([`query_len`]): um cliente já as recebeu e respondeu, e a resposta repetida
/// entraria no programa como digitação.
fn without_queries(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match query_len(&bytes[at..]) {
            Some(len) => at += len,
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    out
}

/// `chunk` sem as [`DEVICE_QUERY`] e quantas havia.
fn without_device_query(chunk: Vec<u8>) -> (Vec<u8>, usize) {
    let mut asked = 0;
    let mut out = Vec::with_capacity(chunk.len());
    let mut rest = &chunk[..];
    while let Some(first) = rest.first() {
        if let Some(query) = DEVICE_QUERY.iter().find(|query| rest.starts_with(query)) {
            asked += 1;
            rest = &rest[query.len()..];
        } else {
            out.push(*first);
            rest = &rest[1..];
        }
    }
    (out, asked)
}

enum Startup {
    /// Ainda pode ser o começo da pergunta: segura.
    Waiting,
    /// Achou a pergunta: responda e siga com o resto.
    Answer(Vec<u8>),
    Pass(Vec<u8>),
}

/// Procura a pergunta do ConPTY no começo da saída (ver [`CURSOR_QUERY`]).
struct StartupQuery {
    /// `None`: já achou ou desistiu (e sempre no Unix).
    pending: Option<Vec<u8>>,
}

impl StartupQuery {
    fn new() -> Self {
        StartupQuery { pending: cfg!(windows).then(Vec::new) }
    }

    fn feed(&mut self, bytes: &[u8]) -> Startup {
        let Some(pending) = self.pending.as_mut() else { return Startup::Pass(bytes.to_vec()) };
        pending.extend_from_slice(bytes);
        // Texto do programa antes de qualquer sequência: a pergunta do ConPTY já não vem (ela chega antes de
        // tudo), e um `ESC [ 6 n` depois do texto é do programa.
        if pending.first().is_some_and(|b| *b != 0x1b) {
            return Startup::Pass(self.pending.take().unwrap_or_default());
        }
        if let Some(at) = pending.windows(CURSOR_QUERY.len()).position(|w| w == CURSOR_QUERY) {
            let mut rest = self.pending.take().unwrap_or_default();
            rest.drain(at..at + CURSOR_QUERY.len());
            return Startup::Answer(rest);
        }
        // Sem a pergunta ainda: segura enquanto a saída é curta e começa por uma sequência de controle (o
        // ConPTY a manda junto com as dele, antes de qualquer texto do programa, que espera a resposta).
        if pending.len() < STARTUP_WINDOW && pending.first() == Some(&0x1b) {
            return Startup::Waiting;
        }
        Startup::Pass(self.pending.take().unwrap_or_default())
    }
}

/// Quem olha a saída de um [`Pty`] enquanto ela chega (ver [`Pty::spawn_observed`]).
pub type Observer = Box<dyn FnMut(&[u8]) + Send>;

/// Processo num PTY com o leitor e o scrollback: a peça comum dos terminais e dos serviços
/// (`crate::service`). Cada `Pty` é uma execução; o scrollback nasce vazio e acaba com ela.
pub struct Pty {
    /// `None` depois que o processo sai, no Windows (ver o fim de [`Pty::spawn_observed`]).
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    /// Quem confere a [`Line`] e depois escreve segura esta trava entre as duas coisas ([`Pty::type_if`]).
    writer: Mutex<Box<dyn Write + Send>>,
    /// Trava folha, sempre curta: a thread do leitor também a usa.
    line: Mutex<Line>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    output: Mutex<Output>,
    /// O `portable-pty` chama `setsid` no filho: o PID é também o do grupo de processos e da sessão.
    pid: Option<u32>,
    #[cfg(unix)]
    leader: Option<av_core::process::Leader>,
}

/// Quanto quem está num terminal fechado tem para sair com o `SIGHUP`.
#[cfg(unix)]
const CLOSE_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// Quanto esperar, num terminal, a saída que o processo deixou ao sair.
const EXIT_DRAIN: std::time::Duration = std::time::Duration::from_secs(2);
/// Menor linha de um segredo que é escondida também sozinha: mais curta, ela apareceria em qualquer texto.
const MIN_SECRET_LINE: usize = 8;

/// As formas em que um segredo de várias linhas aparece na saída: o PTY troca `\n` por `\r\n`, e um programa pode mostrar só
/// uma das linhas (de uma chave PEM, por exemplo).
fn secret_forms(secrets: Vec<crate::vault::Secret>) -> Vec<crate::vault::Secret> {
    let mut forms = Vec::new();
    for secret in secrets {
        let plain = secret.expose().replace("\r\n", "\n");
        if plain.contains('\n') {
            forms.push(crate::vault::Secret::new(plain.replace('\n', "\r\n")));
            // Quem o imprime num `$(...)` perde as quebras do fim.
            forms.push(crate::vault::Secret::new(plain.trim_end_matches('\n').replace('\n', "\r\n")));
            forms.extend(plain.lines().map(str::trim).filter(|line| line.len() >= MIN_SECRET_LINE).map(crate::vault::Secret::new));
            forms.push(crate::vault::Secret::new(plain));
        }
        forms.push(secret);
    }
    forms.retain(|form| !form.expose().is_empty());
    forms
}

fn write_all(writer: &mut Box<dyn Write + Send>, data: &[u8]) -> std::io::Result<()> {
    writer.write_all(data)?;
    writer.flush()
}

/// O que um cliente recebe ao se conectar: tudo que já saiu e, se ainda roda, a saída nova.
pub enum Attach {
    Running(Vec<u8>, broadcast::Receiver<Chunk>),
    Exited(Vec<u8>, i32),
}

// Retém prefixos entre leituras. No fim, descarta o prefixo incompleto.
fn hide_secrets(pending: &mut Vec<u8>, bytes: &[u8], secrets: &[crate::vault::Secret]) -> Vec<u8> {
    pending.extend_from_slice(bytes);
    let mut output = Vec::with_capacity(pending.len());
    let mut rest = pending.as_slice();
    while !rest.is_empty() {
        let mut matched = 0;
        let mut partial = false;
        for secret in secrets {
            let value = secret.expose().as_bytes();
            if rest.starts_with(value) { matched = matched.max(value.len()); }
            else if value.starts_with(rest) { partial = true; }
        }
        if partial { break; }
        if matched > 0 {
            output.extend_from_slice(b"***");
            rest = &rest[matched..];
        } else {
            output.push(rest[0]);
            rest = &rest[1..];
        }
    }
    pending.drain(..pending.len() - rest.len());
    output
}

#[test]
fn cofre_oculta_valores_entre_leituras_do_pty() {
    let mut pending = Vec::new();
    let secrets = [crate::vault::Secret::new("abc123")];
    assert_eq!(hide_secrets(&mut pending, b"antes abc", &secrets), b"antes ");
    assert_eq!(hide_secrets(&mut pending, b"123 abc123!", &secrets), b"*** ***!");
}

impl Pty {
    /// Abre o PTY e roda `cmd`. `on_exit` roda (numa thread própria) depois de a saída final entrar no
    /// scrollback e de os clientes receberem [`Chunk::Exit`]. `label` só nomeia as threads. `observe` recebe cada
    /// pedaço da saída na thread do leitor, antes de ele entrar no scrollback e fora do lock (os serviços procuram a
    /// porta assim). Precisa ser rápido: o leitor espera por ele.
    pub fn spawn_observed(
        cmd: CommandBuilder,
        cols: u16,
        rows: u16,
        label: &str,
        on_exit: impl FnOnce(i32) + Send + 'static,
        observe: Option<Observer>,
        protected: Vec<crate::vault::Secret>,
    ) -> anyhow::Result<Arc<Pty>> {
        Self::open(cmd, cols, rows, label, on_exit, observe, protected, None, None)
    }

    /// `dialect`: o shell interativo que `cmd` abre, para acompanhar o prompt dele. `drain`: até quando esperar o fim da
    /// saída depois de o processo sair; sem ele, até ela fechar.
    #[allow(clippy::too_many_arguments)]
    fn open(
        cmd: CommandBuilder,
        cols: u16,
        rows: u16,
        label: &str,
        on_exit: impl FnOnce(i32) + Send + 'static,
        mut observe: Option<Observer>,
        protected: Vec<crate::vault::Secret>,
        dialect: Option<Dialect>,
        drain: Option<std::time::Duration>,
    ) -> anyhow::Result<Arc<Pty>> {
        let pair = native_pty_system().openpty(size(cols, rows))?;
        let mut child = pair.slave.spawn_command(cmd)?;
        // Sem o slave aberto aqui, o leitor recebe EOF quando o processo sai.
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let protected = secret_forms(protected);

        let pty = Arc::new(Pty {
            pid: child.process_id(),
            #[cfg(unix)]
            leader: child.process_id().and_then(av_core::process::Leader::new),
            killer: Mutex::new(child.clone_killer()),
            master: Mutex::new(Some(pair.master)),
            writer: Mutex::new(writer),
            line: Mutex::new(Line::new(dialect, child.process_id())),
            output: Mutex::new(Output {
                scrollback: Vec::new(),
                seen: 0,
                exit_code: None,
                tx: broadcast::channel(1024).0,
            }),
        });

        // Fecha quando o leitor termina.
        let (reading, read_all) = std::sync::mpsc::channel::<()>();
        {
            let pty = pty.clone();
            std::thread::Builder::new()
                .name(format!("pty-read-{label}"))
                .spawn(move || {
                    let _reading = reading;
                    let mut buf = [0u8; 16 * 1024];
                    let mut startup = StartupQuery::new();
                    let mut pending = Vec::new();
                    let mut push = |mut chunk: Vec<u8>| {
                        // Só nos shells: num serviço, ninguém responde hoje, e o programa segue sem a resposta.
                        if dialect.is_some() && pty.output.lock().unwrap().tx.receiver_count() == 0 {
                            let (rest, asked) = without_device_query(chunk);
                            chunk = rest;
                            if asked > 0 {
                                pty.answer(DEVICE_REPLY.repeat(asked));
                            }
                        }
                        if !protected.is_empty() {
                            chunk = hide_secrets(&mut pending, &chunk, &protected);
                        }
                        if chunk.is_empty() {
                            return;
                        }
                        if let Some(observe) = observe.as_mut() {
                            observe(&chunk);
                        }
                        pty.line.lock().unwrap().output(&chunk, &|| pty.shell_in_front());
                        pty.push(chunk);
                    };
                    loop {
                        let n = match reader.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        match startup.feed(&buf[..n]) {
                            Startup::Waiting => {}
                            Startup::Answer(rest) => {
                                let _ = pty.send(CURSOR_REPLY);
                                push(rest);
                            }
                            Startup::Pass(bytes) => push(bytes),
                        }
                    }
                    // O que ficou segurando a pergunta que não veio.
                    push(startup.pending.take().unwrap_or_default());
                })?;
        }

        {
            let pty = pty.clone();
            std::thread::Builder::new()
                .name(format!("pty-wait-{label}"))
                .spawn(move || {
                    let mut wait = || child.wait().map(|s| s.exit_code() as i32).unwrap_or(-1);
                    // No Unix o processo só é recolhido no fim, quando ninguém mais do grupo roda: até lá, parar ainda
                    // alcança o que ele deixou (`av_core::process::Leader`).
                    #[cfg(unix)]
                    let code = pty.leader.as_ref().and_then(|leader| leader.wait()).unwrap_or_else(&mut wait);
                    #[cfg(windows)]
                    let code = wait();
                    // No Windows a saída do ConPTY só acaba (EOF no leitor) quando o pseudoconsole fecha, e ele
                    // vive no master: sem fechar, o leitor esperaria para sempre e o fim nunca seria anunciado.
                    // Fechar entrega ao leitor o que o console ainda tinha.
                    #[cfg(windows)]
                    drop(pty.master.lock().unwrap().take());
                    // A saída final precisa estar no scrollback antes de anunciar o fim.
                    // Quem ficou em segundo plano segura o PTY aberto e pode nunca sair: num terminal, não se espera por ele.
                    let _ = match drain {
                        Some(limit) => read_all.recv_timeout(limit).is_ok(),
                        None => read_all.recv().is_ok(),
                    };
                    pty.line.lock().unwrap().stop_following(capture::End::Exit(Some(code)));
                    {
                        let mut out = pty.output.lock().unwrap();
                        out.exit_code = Some(code);
                        let _ = out.tx.send(Chunk::Exit(code));
                    }
                    on_exit(code);
                    #[cfg(unix)]
                    if let Some(leader) = &pty.leader {
                        leader.reap_when_empty(|| {
                            wait();
                        });
                    }
                })?;
        }
        Ok(pty)
    }

    pub fn attach(&self) -> Attach {
        // Snapshot e inscrição sob o mesmo lock: nenhum byte se perde nem se repete.
        let mut out = self.output.lock().unwrap();
        // O que outro cliente já recebeu vai sem as perguntas ao terminal; o resto, como saiu do programa.
        let (seen, unseen) = out.scrollback.split_at(out.seen.min(out.scrollback.len()));
        let mut scrollback = without_queries(seen);
        scrollback.extend_from_slice(unseen);
        out.seen = out.scrollback.len();
        match out.exit_code {
            Some(code) => Attach::Exited(scrollback, code),
            None => Attach::Running(scrollback, out.tx.subscribe()),
        }
    }

    /// A saída guardada, para o daemon ler. Quem a mostra num terminal usa [`Pty::attach`].
    pub fn scrollback(&self) -> Vec<u8> {
        self.output.lock().unwrap().scrollback.clone()
    }

    /// Põe `chunk` no scrollback e manda a quem está conectado.
    fn push(&self, chunk: Vec<u8>) {
        let mut out = self.output.lock().unwrap();
        out.scrollback.extend_from_slice(&chunk);
        // Quem está ligado recebe o pedaço agora.
        if out.tx.receiver_count() > 0 {
            out.seen = out.scrollback.len();
        }
        if out.scrollback.len() > SCROLLBACK_MAX {
            let excess = out.scrollback.len() - SCROLLBACK_KEEP;
            out.scrollback.drain(..excess);
            out.seen = out.seen.saturating_sub(excess);
        }
        let _ = out.tx.send(Chunk::Data(Bytes::from(chunk)));
    }

    fn send(&self, data: &[u8]) -> std::io::Result<()> {
        write_all(&mut self.writer.lock().unwrap(), data)
    }

    /// Responde ao programa pela thread do leitor, que não pode esperar: quem escreve um texto longo só acaba se ela ler a saída.
    fn answer(self: &Arc<Self>, data: Vec<u8>) {
        if let Ok(mut writer) = self.writer.try_lock() {
            let _ = write_all(&mut writer, &data);
            return;
        }
        let pty = self.clone();
        std::thread::spawn(move || pty.send(&data));
    }

    /// A entrada que um cliente mandou.
    pub fn write(&self, data: &[u8]) -> std::io::Result<()> {
        let mut writer = self.writer.lock().unwrap();
        let reader = self.reader();
        self.line.lock().unwrap().input(data, reader);
        write_all(&mut writer, data)
    }

    /// Escreve `data`, um comando inteiro, se `ready` aprovar a linha. Nenhuma outra entrada passa entre a conferência e a
    /// escrita, e dois pedidos ao mesmo tempo não aprovam a mesma linha.
    /// `follow`: quem acompanha o comando até o fim.
    fn type_if(&self, data: &[u8], follow: Option<&capture::Shared>, ready: impl FnOnce(&Line) -> bool) -> std::io::Result<bool> {
        let mut writer = self.writer.lock().unwrap();
        {
            let mut line = self.line.lock().unwrap();
            if self.exit_code().is_some() || !ready(&line) {
                return Ok(false);
            }
            line.sent_command();
            line.follow(follow.cloned());
        }
        write_all(&mut writer, data)?;
        Ok(true)
    }

    /// Quem lê o teclado agora.
    #[cfg(unix)]
    fn reader(&self) -> Reader {
        if self.shell_in_front() {
            return Reader::Shell;
        }
        match self.local_modes() {
            Some(modes) if modes & libc::ICANON == 0 => Reader::Keys,
            Some(modes) => Reader::Lines { echo: modes & libc::ECHO != 0 },
            None => Reader::Shell,
        }
    }

    // PENDENTE (Windows): sem grupo em primeiro plano nem modos do terminal, nenhum shell aberto conta como livre
    // (`Terminal::shell_at`), e o que se digita nele não muda isso.
    #[cfg(windows)]
    fn reader(&self) -> Reader {
        Reader::Shell
    }

    // PENDENTE (Windows): o ConPTY não diz quem está em primeiro plano.
    #[cfg(windows)]
    fn shell_in_front(&self) -> bool {
        true
    }

    /// O grupo em primeiro plano é o do próprio processo do terminal: nenhum comando externo está rodando.
    #[cfg(unix)]
    fn shell_in_front(&self) -> bool {
        let front = self.master.lock().unwrap().as_ref().and_then(|master| master.process_group_leader());
        front.is_some() && front == self.pid.map(|pid| pid as libc::pid_t)
    }

    #[cfg(unix)]
    fn local_modes(&self) -> Option<libc::tcflag_t> {
        let master = self.master.lock().unwrap();
        let fd = master.as_ref()?.as_raw_fd()?;
        let mut modes = std::mem::MaybeUninit::<libc::termios>::uninit();
        // SAFETY: o master segue aberto enquanto a trava está presa, e o `tcgetattr` preenche `modes` quando devolve 0.
        unsafe { (libc::tcgetattr(fd, modes.as_mut_ptr()) == 0).then(|| modes.assume_init().c_lflag) }
    }

    /// Quem está em primeiro plano lê uma linha sem a mostrar: uma senha.
    #[cfg(unix)]
    fn reads_password(&self) -> bool {
        self.local_modes().is_some_and(|modes| modes & libc::ICANON != 0 && modes & libc::ECHO == 0)
    }

    // PENDENTE (Windows): o ConPTY não diz os modos do console.
    #[cfg(windows)]
    fn reads_password(&self) -> bool {
        false
    }

    /// Manda um Ctrl+C se o comando `run` ainda roda aqui. Conferir e escrever é uma operação só, como em [`Pty::type_if`]: o
    /// que o usuário começou depois não é interrompido.
    fn interrupt(&self, run: &capture::Shared) -> std::io::Result<bool> {
        let mut writer = self.writer.lock().unwrap();
        let reader = self.reader();
        {
            let mut line = self.line.lock().unwrap();
            if !line.is_following(run) {
                return Ok(false);
            }
            line.input(b"\x03", reader);
        }
        write_all(&mut writer, b"\x03")?;
        Ok(true)
    }

    pub fn resize(&self, cols: u16, rows: u16) -> anyhow::Result<()> {
        match self.master.lock().unwrap().as_ref() {
            Some(master) => master.resize(size(cols, rows)),
            None => Ok(()),
        }
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.output.lock().unwrap().exit_code
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// Encerra só o processo direto (no Unix, um `SIGHUP`, que ele pode ignorar). Os serviços param pelo grupo
    /// (`crate::service`).
    pub fn kill(&self) {
        if self.exit_code().is_none() {
            let _ = self.killer.lock().unwrap().kill();
        }
    }

    /// Fecha o terminal: o `SIGHUP` e, no Unix, `SIGKILL` ao que restar do grupo depois de [`CLOSE_GRACE`]. Não espera. Um
    /// comando que o shell interativo pôs em segundo plano tem o próprio grupo, e continua.
    pub fn close(self: &Arc<Self>) {
        self.kill();
        #[cfg(unix)]
        if self.group_alive() {
            let pty = self.clone();
            std::thread::spawn(move || {
                let deadline = std::time::Instant::now() + CLOSE_GRACE;
                while pty.group_alive() {
                    if std::time::Instant::now() >= deadline {
                        return pty.signal_group(true);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            });
        }
    }

    /// Alguém do grupo do processo ainda roda, mesmo que ele já tenha saído?
    #[cfg(unix)]
    pub fn group_alive(&self) -> bool {
        self.leader.as_ref().is_some_and(|leader| leader.group_alive())
    }

    /// `SIGTERM` ao grupo ou, com `force`, `SIGKILL`.
    #[cfg(unix)]
    pub fn signal_group(&self, force: bool) {
        if let Some(leader) = &self.leader {
            leader.signal_group(force);
        }
    }
}

pub struct Terminal {
    id: Uuid,
    agent: Option<AgentKind>,
    cwd: String,
    session_id: Option<String>,
    task_id: Option<Uuid>,
    pty: Arc<Pty>,
    /// O programa aberto, para reconhecer um shell trocado por outro com `exec`.
    #[cfg_attr(windows, allow(dead_code))]
    program: PathBuf,
    opened: std::time::Instant,
    run: run::RunState,
    /// Aberto por um comando da conversa, e ninguém se conectou ainda.
    hidden: std::sync::atomic::AtomicBool,
    /// No Windows, a árvore da CLI de uma tarefa (ver [`task_tree`]); largar o terminal fecha o job.
    _tree: Option<av_core::process::Tree>,
}

/// No Windows, a CLI de uma tarefa aberta no terminal (ADR 0019) entra no job das tarefas, como as que o
/// daemon abre por pipe: o `av mcp` que ela carregar se reconhece dentro de uma tarefa mesmo que a CLI
/// limpe o ambiente dos servidores MCP. O processo já roda quando entra (o `portable-pty` não deixa
/// abrir suspenso), e sem entrar o terminal não abre. No Unix a marca é só a variável de ambiente.
#[cfg(windows)]
fn task_tree(pty: &Pty, task: bool) -> anyhow::Result<Option<av_core::process::Tree>> {
    if !task {
        return Ok(None);
    }
    let pid = pty.pid().ok_or_else(|| anyhow::anyhow!("o terminal da tarefa abriu sem processo"))?;
    let tree = av_core::process::Tree::adopt_agent(pid).map_err(|e| anyhow::anyhow!("o terminal da tarefa não entrou no job das tarefas: {e}"))?;
    Ok(Some(tree))
}

#[cfg(not(windows))]
fn task_tree(pty: &Pty, _task: bool) -> anyhow::Result<Option<av_core::process::Tree>> {
    // Todo terminal, também o solto: é dele que sai muito build pesado.
    pty.pid().inspect(|pid| av_core::limits::confine(*pid));
    Ok(None)
}

impl Terminal {
    pub fn info(&self) -> TerminalInfo {
        TerminalInfo {
            id: self.id,
            agent: self.agent,
            cwd: self.cwd.clone(),
            session_id: self.session_id.clone(),
            exit_code: self.pty.exit_code(),
            task_id: self.task_id,
        }
    }

    pub fn pty(&self) -> Arc<Pty> {
        self.pty.clone()
    }

    /// Um cliente vai mostrar este terminal: daqui em diante, quem o fecha é o usuário.
    pub fn shown(&self) {
        self.hidden.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// Escondido, sem comando nenhum e parado há `idle`?
    fn forgotten(&self, idle: std::time::Duration) -> bool {
        self.hidden.load(std::sync::atomic::Ordering::SeqCst) && self.pty.line.lock().unwrap().quiet_for(idle)
            && (self.pty.exit_code().is_some() || self.pty.shell_in_front())
    }

    #[cfg(test)]
    fn attach(&self) -> Attach {
        self.pty.attach()
    }
}

#[derive(Clone, Default)]
pub struct Terminals {
    inner: Arc<Mutex<HashMap<Uuid, Arc<Terminal>>>>,
    /// Os comandos da conversa que o agent ainda não viu.
    pub reports: report::Reports,
}

#[derive(Debug, thiserror::Error)]
pub enum TerminalError {
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl Terminals {
    pub fn list(&self) -> Vec<TerminalInfo> {
        let mut open: Vec<_> = self.inner.lock().unwrap().values().cloned().collect();
        open.sort_by_key(|t| t.opened);
        open.iter().map(|t| t.info()).collect()
    }

    pub fn get(&self, id: Uuid) -> Option<Arc<Terminal>> {
        self.inner.lock().unwrap().get(&id).cloned()
    }

    /// Algum terminal com processo está em `dir` ou abaixo: pela pasta em que abriu ou, no Linux, pela de agora.
    pub(crate) fn runs_in(&self, dir: &str) -> bool {
        let inside = |cwd: &str| av_core::paths::is_within(cwd, dir);
        self.inner.lock().unwrap().values().filter(|term| term.pty.exit_code().is_none()).any(|term| {
            let now = term.pty.pid().and_then(|pid| std::fs::read_link(format!("/proc/{pid}/cwd")).ok());
            inside(&term.cwd) || now.is_some_and(|cwd| inside(&cwd.display().to_string()))
        })
    }

    /// Encerra o processo (se ainda roda) e esquece o terminal.
    pub fn close(&self, id: Uuid) -> bool {
        let Some(term) = self.inner.lock().unwrap().remove(&id) else {
            return false;
        };
        term.pty.line.lock().unwrap().stop_following(capture::End::Closed);
        term.pty.close();
        true
    }

    /// Os comandos que a conversa `task` executou, com o que cada um ainda espera do usuário.
    pub fn commands(&self, task: Uuid) -> Vec<report::PendingReport> {
        let mut found = self.reports.list(task);
        for item in found.iter_mut().filter(|item| item.state == capture::State::Running && item.needs.is_none()) {
            if self.get(item.terminal_id).is_some_and(|term| term.pty.reads_password()) {
                item.needs = Some(report::Needs::Password);
            }
        }
        found
    }

    /// Interrompe um comando da conversa com Ctrl+C. `false`: ele não roda mais, ou ainda não começou.
    pub fn stop_command(&self, task: Uuid, id: Uuid) -> bool {
        let Some((terminal, run)) = self.reports.running(task, id) else { return false };
        let Some(term) = self.get(terminal) else { return false };
        let sent = term.pty.interrupt(&run).unwrap_or(false);
        // Só o que de fato recebeu o Ctrl+C: um que acabou neste instante não foi interrompido. O envio automático espera mais do que isto.
        if sent {
            self.reports.stopped(task, id);
        }
        sent
    }

    /// Fecha os terminais escondidos parados há `idle`.
    fn close_forgotten(&self, idle: std::time::Duration) {
        let all: Vec<_> = self.inner.lock().unwrap().values().cloned().collect();
        for term in all.into_iter().filter(|term| term.forgotten(idle)) {
            self.close(term.id);
        }
    }

    #[cfg(test)]
    pub fn spawn(&self, program: PathBuf, spec: TerminalSpec) -> Result<TerminalInfo, TerminalError> {
        self.spawn_with(program, spec, |_| {})
    }

    /// Como [`Terminals::spawn`], com `on_exit` recebendo o código de saída (numa thread própria).
    pub fn spawn_with(&self, program: PathBuf, spec: TerminalSpec, on_exit: impl FnOnce(i32) + Send + 'static)
        -> Result<TerminalInfo, TerminalError> {
        Ok(self.open(Shell::current(), program, spec, on_exit, false)?.info())
    }

    /// `shell`: a sintaxe do shell solto (nos testes, um que não é o do daemon). `starting`: o terminal nasce reservado para o
    /// comando de quem o abre.
    fn open(&self, shell: &Shell, program: PathBuf, spec: TerminalSpec, on_exit: impl FnOnce(i32) + Send + 'static, starting: bool)
        -> Result<Arc<Terminal>, TerminalError> {
        let session_id = spec
            .session_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if session_id.as_deref().is_some_and(|s| s.starts_with('-')) {
            return Err(TerminalError::Invalid("id de sessão inválido".into()));
        }
        if !Path::new(&spec.cwd).is_dir() {
            return Err(TerminalError::Invalid(format!("diretório não existe: {}", spec.cwd)));
        }

        let mut mark_env = Vec::new();
        let args: Vec<String> = match spec.agent {
            Some(agent) => {
                let resume = resume_args(agent, session_id.as_deref()).into_iter().map(str::to_owned);
                spec.extra_args.iter().cloned().chain(resume).collect()
            }
            // Shell de login (no PowerShell, com o perfil), para carregar o PATH e os aliases como num
            // terminal comum (`av_core::shell`).
            None => {
                let (mark, env) = shell.prompt_mark(std::env::var("PROMPT_COMMAND").ok().as_deref());
                mark_env = env;
                [shell.interactive_args(), mark, spec.extra_args.clone()].concat()
            }
        };
        let launch = if spec.agent.is_some() {
            av_core::process::agent_command(&program)
        } else {
            std::process::Command::new(&program)
        };
        av_core::process::check_pty_args(Path::new(launch.get_program()), &args).map_err(TerminalError::Invalid)?;
        let mut cmd = CommandBuilder::new(launch.get_program());
        cmd.args(launch.get_args());
        cmd.args(&args);
        pty_restored_env(&mut cmd);
        for (key, value) in mark_env.iter().chain(&spec.extra_env) {
            cmd.env(key, value);
        }
        cmd.cwd(&spec.cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        // A pasta padrão vai sem a variável, senão a CLI perde o `~/.claude.json` (servidores MCP do usuário).
        if let Some(dir) = &spec.config_dir {
            match av_core::sessions::claude_config_env(dir) {
                Some(dir) => cmd.env("CLAUDE_CONFIG_DIR", dir),
                None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
            }
        }

        let id = Uuid::new_v4();
        let dialect = if spec.agent.is_none() { shell.dialect() } else { None };
        let pty = Pty::open(cmd, spec.cols, spec.rows, &id.to_string(), on_exit, None, Vec::new(), dialect, Some(EXIT_DRAIN))
            // O erro do PTY no Windows traz a linha de comando, que no PowerShell tem o comando do usuário.
            .map_err(|e| if starting { anyhow::anyhow!("o shell não abriu em {}", spec.cwd) } else { e })?;
        let tree = match task_tree(&pty, spec.task_id.is_some()) {
            Ok(tree) => tree,
            Err(e) => {
                pty.kill();
                return Err(TerminalError::Internal(e));
            }
        };
        let term = Arc::new(Terminal {
            id,
            agent: spec.agent,
            cwd: spec.cwd,
            session_id,
            task_id: spec.task_id,
            pty,
            program,
            opened: std::time::Instant::now(),
            run: run::RunState::new(starting),
            hidden: std::sync::atomic::AtomicBool::new(starting),
            _tree: tree,
        });
        self.inner.lock().unwrap().insert(term.id, term.clone());
        Ok(term)
    }
}

/// O shell do daemon ([`Shell::current`]: no Unix `AV_SHELL`, `$SHELL` ou `/bin/sh`; no Windows
/// `AV_SHELL`, `pwsh`, `powershell` ou `%COMSPEC%`).
/// O ambiente de antes que o processo do daemon mudou só para si (`av_core::process::restore_for_children`):
/// o `CommandBuilder` começa do ambiente atual, então volta aqui, antes das variáveis que quem chama define.
pub(crate) fn pty_restored_env(cmd: &mut CommandBuilder) {
    for (key, value) in av_core::process::restored_env() {
        match value {
            Some(value) => cmd.env(key, value),
            None => cmd.env_remove(key),
        }
    }
}

pub fn shell_program() -> PathBuf {
    Shell::current().program.clone()
}

fn resume_args(agent: AgentKind, session_id: Option<&str>) -> Vec<&str> {
    match (agent, session_id) {
        (_, None) => vec![],
        (AgentKind::ClaudeCode | AgentKind::Omp, Some(id)) => vec!["--resume", id],
        (AgentKind::Codex, Some(id)) => vec!["resume", id],
        (AgentKind::Agy, Some(id)) => vec!["--conversation", id],
    }
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols: cols.clamp(2, 1000),
        rows: rows.clamp(1, 500),
        pixel_width: 0,
        pixel_height: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um `echo` dos argumentos, nos dois sistemas (no Windows não há `/bin/echo`).
    fn echo() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("av-term-echo-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        av_fake_cli::sh(&dir.join("echo"), "echo \"$@\"")
    }

    #[test]
    fn a_pergunta_do_conpty_no_comeco_e_respondida_e_some_da_saida() {
        let pass = |s: Startup| match s {
            Startup::Pass(b) => b,
            _ => panic!("devia passar"),
        };
        // Partida entre leituras e depois de outras sequências do console.
        let mut q = StartupQuery { pending: Some(Vec::new()) };
        assert!(matches!(q.feed(b"\x1b[?9001h\x1b["), Startup::Waiting));
        match q.feed(b"6noi") {
            Startup::Answer(rest) => assert_eq!(rest, b"\x1b[?9001hoi"),
            _ => panic!("devia responder"),
        }
        // Depois da primeira, as do programa passam.
        assert_eq!(pass(q.feed(b"\x1b[6n")), b"\x1b[6n");
        // Texto primeiro: desiste na hora.
        let mut q = StartupQuery { pending: Some(Vec::new()) };
        assert_eq!(pass(q.feed(b"oi\x1b[6n")), b"oi\x1b[6n");
        // No Unix nunca procura.
        let mut q = StartupQuery { pending: None };
        assert_eq!(pass(q.feed(b"\x1b[6n")), b"\x1b[6n");
    }

    #[test]
    fn resume_flags_per_agent() {
        assert_eq!(resume_args(AgentKind::ClaudeCode, Some("s1")), ["--resume", "s1"]);
        assert_eq!(resume_args(AgentKind::Codex, Some("s1")), ["resume", "s1"]);
        assert!(resume_args(AgentKind::Codex, None).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn terminal_npm_preserva_json_do_mcp_e_entrada_interativa() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("Projeto com espaço");
        std::fs::create_dir_all(dir.join("node_modules/cli")).unwrap();
        let shim = dir.join("cli.cmd");
        std::fs::write(&shim, r#"@ECHO off
SET dp0=%~dp0
  SET "_prog=node"
endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\node_modules\cli\main.js" %*
"#).unwrap();
        std::fs::write(dir.join("node_modules/cli/main.js"), "").unwrap();
        av_fake_cli::sh(&dir.join("node"), r#"
test "$#" = 3 && test "$2" = --mcp-config || exit 1
printf '%s' "$3" > args.txt
read -r line
printf 'recebi:%s\n' "$line"
"#);
        let json = r#"{"mcpServers":{"av":{"command":"C:\\Meu app\\av.exe","args":["%PATH%","a & b","ação"]}}}"#;
        let terms = Terminals::default();
        let info = terms.spawn(shim, TerminalSpec {
            agent: Some(AgentKind::ClaudeCode), cwd: dir.display().to_string(),
            session_id: None, cols: 120, rows: 24, config_dir: None, task_id: Some(Uuid::new_v4()),
            extra_args: vec!["--mcp-config".into(), json.into()], extra_env: vec![],
        }).unwrap();
        let term = terms.get(info.id).unwrap();
        term.pty.write(b"teste\r").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Attach::Exited(output, code) = term.attach() {
                assert_eq!(code, 0, "{}", String::from_utf8_lossy(&output));
                assert_eq!(std::fs::read_to_string(dir.join("args.txt")).unwrap(), json);
                assert!(String::from_utf8_lossy(&output).contains("recebi:teste"));
                break;
            }
            assert!(std::time::Instant::now() < deadline, "terminal não encerrou");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_pasta_de_um_terminal_aberto_conta_como_em_uso_tambem_depois_de_um_cd() {
        let (opened, moved) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let path = |dir: &tempfile::TempDir| av_core::paths::canonicalize(dir.path()).unwrap().display().to_string();
        let (opened_path, moved_path) = (path(&opened), path(&moved));
        let terms = Terminals::default();
        let info = terms.spawn("/bin/sh".into(), TerminalSpec {
            agent: None, cwd: opened_path.clone(), session_id: None, cols: 80, rows: 24, config_dir: None, task_id: None,
            extra_args: Vec::new(), extra_env: Vec::new(),
        }).unwrap();
        assert!(terms.runs_in(&opened_path) && !terms.runs_in(&moved_path));
        if cfg!(target_os = "linux") {
            terms.get(info.id).unwrap().pty.write(format!("cd '{moved_path}'\n").as_bytes()).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !terms.runs_in(&moved_path) {
                assert!(std::time::Instant::now() < deadline, "a pasta nova não apareceu");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        terms.close(info.id);
        assert!(!terms.runs_in(&opened_path) && !terms.runs_in(&moved_path));
    }

    #[test]
    fn output_survives_exit_and_reaches_late_clients() {
        let terms = Terminals::default();
        let dir = std::env::temp_dir();
        let info = terms
            .spawn(
                echo(),
                TerminalSpec {
                    agent: Some(AgentKind::ClaudeCode),
                    cwd: dir.display().to_string(),
                    session_id: Some("abc".into()),
                    cols: 80,
                    rows: 24,
                    config_dir: None,
                    task_id: None,
                    extra_args: Vec::new(),
                    extra_env: Vec::new(),
                },
            )
            .unwrap();
        let term = terms.get(info.id).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Attach::Exited(scrollback, code) = term.attach() {
                assert_eq!(code, 0);
                assert!(String::from_utf8_lossy(&scrollback).contains("--resume abc"));
                break;
            }
            assert!(std::time::Instant::now() < deadline, "processo não terminou");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(terms.close(info.id));
        assert!(terms.get(info.id).is_none());
    }

    #[test]
    fn sessao_da_conta_padrao_abre_sem_claude_config_dir() {
        let terms = Terminals::default();
        let dir = std::env::temp_dir().join(format!("av-term-padrao-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = av_fake_cli::sh(&dir.join("claude"), "echo \"config=${CLAUDE_CONFIG_DIR-nenhuma}\"");
        let home = av_core::paths::home().expect("pasta do usuário");
        let info = terms
            .spawn(script, TerminalSpec {
                agent: Some(AgentKind::ClaudeCode),
                cwd: dir.display().to_string(),
                session_id: Some("abc".into()),
                cols: 80,
                rows: 24,
                config_dir: Some(home.join(".claude")),
                task_id: None,
                extra_args: Vec::new(),
                extra_env: Vec::new(),
            })
            .unwrap();
        let term = terms.get(info.id).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Attach::Exited(scrollback, _) = term.attach() {
                // Com a variável, o Claude Code leria `~/.claude/.claude.json` e perderia os MCP do usuário.
                assert!(String::from_utf8_lossy(&scrollback).contains("config=nenhuma"));
                break;
            }
            assert!(std::time::Instant::now() < deadline, "processo não terminou");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        terms.close(info.id);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sessao_de_outra_conta_abre_com_a_pasta_dela() {
        let terms = Terminals::default();
        let dir = std::env::temp_dir().join(format!("av-term-conta-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        // CLI falsa: mostra a pasta de configuração que recebeu.
        let script = av_fake_cli::sh(&dir.join("claude"), "echo \"config=$CLAUDE_CONFIG_DIR\"");
        let info = terms
            .spawn(
                script,
                TerminalSpec {
                    agent: Some(AgentKind::ClaudeCode),
                    cwd: dir.display().to_string(),
                    session_id: Some("abc".into()),
                    cols: 80,
                    rows: 24,
                    config_dir: Some(PathBuf::from("/home/u/.claude-work")),
                    task_id: None,
                    extra_args: Vec::new(),
                    extra_env: Vec::new(),
                },
            )
            .unwrap();
        let term = terms.get(info.id).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Attach::Exited(scrollback, _) = term.attach() {
                assert!(String::from_utf8_lossy(&scrollback).contains("config=/home/u/.claude-work"));
                break;
            }
            assert!(std::time::Instant::now() < deadline, "processo não terminou");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[test]
    fn shell_solto_roda_como_shell_de_login_sem_retomar_sessao() {
        let terms = Terminals::default();
        let info = terms
            .spawn(
                echo(),
                TerminalSpec {
                    agent: None,
                    cwd: std::env::temp_dir().display().to_string(),
                    session_id: Some("ignorada".into()),
                    cols: 80,
                    rows: 24,
                    config_dir: None,
                    task_id: None,
                    extra_args: Vec::new(),
                    extra_env: Vec::new(),
                },
            )
            .unwrap();
        assert_eq!(info.agent, None);
        let term = terms.get(info.id).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if let Attach::Exited(scrollback, _) = term.attach() {
                // Os argumentos de shell de login da sintaxe do shell do daemon (`-l` no Unix), numa linha só. No
                // Windows, o ConPTY põe sequências de controle e o título da janela em volta.
                let out = String::from_utf8_lossy(&scrollback).into_owned();
                let expected = Shell::current().interactive_args().join(" ");
                if cfg!(unix) {
                    assert_eq!(out.trim(), expected);
                } else {
                    assert!(out.lines().any(|line| line.trim().ends_with(&expected)) && !out.contains("ignorada"), "{out:?}");
                }
                break;
            }
            assert!(std::time::Instant::now() < deadline, "processo não terminou");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        terms.close(info.id);
    }

    #[test]
    fn rejects_flag_like_session_ids() {
        let terms = Terminals::default();
        let err = terms.spawn(
            PathBuf::from("/bin/echo"),
            TerminalSpec {
                agent: Some(AgentKind::Codex),
                cwd: "/".into(),
                session_id: Some("--dangerously-bypass".into()),
                cols: 80,
                rows: 24,
                config_dir: None,
                task_id: None,
                extra_args: Vec::new(),
                extra_env: Vec::new(),
            },
        );
        assert!(matches!(err, Err(TerminalError::Invalid(_))));
    }

    #[cfg(unix)]
    #[test]
    fn comando_em_segundo_plano_nao_esconde_o_fim_do_terminal() {
        let mut cmd = CommandBuilder::new("/bin/bash");
        // O `set -m` dá ao comando o próprio grupo, como num shell interativo.
        cmd.args(["--norc", "-c", "set -m; sleep 20 & echo ate logo; exit 3"]);
        let (told, exit) = std::sync::mpsc::channel();
        let pty = Pty::open(cmd, 80, 24, "fundo", move |code| told.send(code).unwrap(), None, Vec::new(), None, Some(EXIT_DRAIN)).unwrap();
        assert_eq!(exit.recv_timeout(std::time::Duration::from_secs(10)), Ok(3));
        let Attach::Exited(output, 3) = pty.attach() else { panic!("o terminal ainda aparece aberto") };
        assert!(String::from_utf8_lossy(&output).contains("ate logo"));
    }

    #[cfg(unix)]
    #[test]
    fn pergunta_ja_respondida_nao_volta_para_quem_reconecta() {
        let wait = |ready: &mut dyn FnMut() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !ready() {
                assert!(std::time::Instant::now() < deadline, "a saída não chegou");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        };
        // Quem é o terminal, a cor do fundo, a posição do cursor e um modo: o xterm responde às quatro.
        let ask = "printf 'a\\033[c\\033]11;?\\033\\\\b\\033[6n\\033[?2004$p\\033[31mfim'";
        let asked = "a\x1b[c\x1b]11;?\x1b\\b\x1b[6n\x1b[?2004$p\x1b[31mfim";
        let spawn = |script: String| {
            let mut cmd = CommandBuilder::new("/bin/sh");
            cmd.args(["-c", &script]);
            Pty::spawn_observed(cmd, 80, 24, "pergunta", |_| {}, None, Vec::new()).unwrap()
        };
        let text = |attach: Attach| match attach {
            Attach::Running(bytes, _) | Attach::Exited(bytes, _) => String::from_utf8_lossy(&bytes).into_owned(),
        };

        // Com um cliente ligado, as perguntas chegam a ele; quem reconecta não as recebe de novo.
        let pty = spawn(format!("read _; {ask}; read _"));
        let Attach::Running(_, mut rx) = pty.attach() else { panic!("o programa saiu cedo") };
        pty.send(b"\n").unwrap();
        let mut live = String::new();
        wait(&mut || {
            while let Ok(Chunk::Data(bytes)) = rx.try_recv() {
                live.push_str(&String::from_utf8_lossy(&bytes));
            }
            live.contains("fim")
        });
        assert!(live.contains(asked), "{live:?}");
        let replay = text(pty.attach());
        assert!(replay.contains("ab\x1b[31mfim"), "{replay:?}");
        pty.kill();

        // Sem ninguém ligado, a pergunta espera o primeiro cliente, e só ele.
        let pty = spawn(format!("{ask}; read _"));
        wait(&mut || String::from_utf8_lossy(&pty.output.lock().unwrap().scrollback).contains("fim"));
        assert!(text(pty.attach()).contains(asked));
        assert!(text(pty.attach()).contains("ab\x1b[31mfim"));
        pty.kill();
    }

    #[cfg(unix)]
    #[test]
    fn segredo_de_varias_linhas_some_da_saida_do_pty() {
        let key = "INICIO-DA-CHAVE\nLINHA-UM-SECRETA\nLINHA-DOIS-SECRETA\nab\n";
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.args(["-c", "printf '%s' \"$CHAVE\"; echo fim; printf '%s' \"$CHAVE\" | sed -n 2p; echo acabou"]);
        cmd.env("CHAVE", key);
        let pty = Pty::spawn_observed(cmd, 80, 24, "segredo", |_| {}, None, vec![crate::vault::Secret::new(key)]).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let output = loop {
            if let Attach::Exited(output, _) = pty.attach() {
                break String::from_utf8_lossy(&output).into_owned();
            }
            assert!(std::time::Instant::now() < deadline, "o programa não saiu");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(output.contains("fim") && output.contains("acabou"), "a saída comum continua");
        // Sem mostrar a saída: ela pode ter o segredo.
        assert!(!output.contains("SECRETA") && !output.contains("CHAVE"), "o segredo apareceu na saída");
    }

    #[cfg(unix)]
    #[test]
    fn fechar_o_terminal_mata_quem_ignora_o_sighup() {
        let dir = tempfile::tempdir().unwrap();
        let ready = dir.path().join("pronto");
        let cli = av_fake_cli::sh(&dir.path().join("cli"), &format!("trap '' HUP TERM\necho $$ > '{0}.tmp'; mv '{0}.tmp' '{0}'\nwhile :; do sleep 0.2; done", ready.display()));
        let terms = Terminals::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let info = terms.spawn_with(cli, TerminalSpec {
            agent: Some(AgentKind::ClaudeCode), cwd: dir.path().display().to_string(), session_id: None, cols: 80, rows: 24,
            config_dir: None, task_id: None, extra_args: Vec::new(), extra_env: Vec::new(),
        }, move |code| { let _ = tx.send(code); }).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !ready.exists() {
            assert!(std::time::Instant::now() < deadline, "a CLI não abriu");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(terms.close(info.id));
        rx.recv_timeout(std::time::Duration::from_secs(6)).expect("o processo continua vivo depois de fechar o terminal");
    }
}
