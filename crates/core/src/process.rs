//! Utilitários para processos filhos que o daemon abre: ler a saída linha a linha com teto de tamanho
//! ([`CappedLines`]) e abrir e encerrar o processo junto com tudo o que ele abriu ([`spawn`],
//! [`Spawned`], [`Tree`]).
//!
//! O `Runner` das tarefas usa os dois (com 32 MiB por linha e 5 s de prazo); o sandbox dos plugins
//! (`av-daemon`) também. As regras:
//!
//! - **Linha com teto:** o que passa de `max` é lido e descartado sem ficar na memória; sobra só o
//!   tamanho ([`Line::TooLong`]). UTF-8 inválido vira `U+FFFD`, sem derrubar a leitura.
//! - **Árvore de processos** ([`Tree`]): toda CLI, ferramenta ou serviço que o daemon abre vai por
//!   [`spawn`] (ou [`Tree::adopt`], para o processo de um PTY), e o encerramento alcança os netos.
//!   - **Unix: o grupo de processos.** [`spawn`] abre com `process_group(0)`, então o id do grupo é o pid
//!     do filho. Encerrar ([`Spawned::terminate`]): `SIGTERM` ao grupo, espera até `grace` ele esvaziar, depois
//!     `SIGKILL` ao que restar. **O filho só é recolhido depois do último sinal**: enquanto ele é um zumbi, o
//!     número do grupo não volta a ser usado, e o sinal nunca alcança um processo de outro. Um processo que saiu do grupo (`setsid`, `setpgid`) não é alcançado: para isso, o sandbox do
//!     Linux usa o namespace de PID.
//!   - **Windows: um Job Object por filho**, com `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` e sem
//!     `JOB_OBJECT_LIMIT_BREAKAWAY_OK`. [`spawn`] abre o filho suspenso (`CREATE_SUSPENDED`), põe no job e só
//!     então solta a thread principal: nada que ele abrir nasce fora do job, e nenhum descendente sai dele
//!     (`CREATE_BREAKAWAY_FROM_JOB` falha). Também `CREATE_NO_WINDOW`: o daemon roda sem console, e cada CLI
//!     de console abriria uma janela. Quem chama não define `creation_flags`: [`spawn`] os troca.
//!   - **Windows não tem aviso gentil geral:** `CTRL_BREAK_EVENT` só alcança quem divide o console com o
//!     daemon (que roda sem console, e o filho tem o dele, escondido), e `WM_CLOSE` só quem tem janela.
//!     Então encerrar é `TerminateJobObject` direto, e o `grace` não vale ali. O PTY dos serviços tem o
//!     próprio aviso (um Ctrl+C escrito no terminal, em `av-daemon`).
//!   - **Windows: largar a árvore mata o que sobrou.** Fechar o último handle do job (largar o [`Spawned`]
//!     e as cópias do [`Tree`], ou o daemon cair) encerra o que ainda roda nele. No Unix, o que ficou em
//!     segundo plano depois de o filho sair continua.
//!   - **Windows: largar com `kill_on_drop` um filho que ainda roda encerra a árvore** (`TerminateJobObject`),
//!     mesmo com cópias do [`Tree`] abertas (o `children` do `Manager`). O `kill_on_drop` do tokio só chama
//!     `TerminateProcess` no filho: um neto que ele estava abrindo naquele instante fica suspenso para sempre
//!     (o `CreateProcess` do filho não chegou a soltar a thread dele), com os pipes herdados abertos, e a
//!     leitura da saída, que no Windows o tokio faz no pool bloqueante, não acaba nunca: o runtime não
//!     desliga (um `#[tokio::test]` que termina com um turno no meio travava assim).
//!   - **O que sobra de uma queda do daemon:** no Windows os jobs caem com ele e levam as CLIs. No Linux ninguém as encerra, e
//!     `PR_SET_PDEATHSIG` não serve: o sinal sai quando acaba a **thread** que abriu o filho, e as do tokio acabam com o daemon de
//!     pé (o `block_in_place` do `store`). Por isso o `Manager` anota cada CLI de tarefa com o [`birth`] dela, e a subida seguinte
//!     encerra as que ficaram ([`stop_leftovers`], regras em `manager/leftovers.rs`).
//!   - **Processo que já roda** ([`Tree::adopt`], o PTY de serviços e terminais, que o `portable-pty` abre):
//!     no Unix, o grupo dele (o `portable-pty` chama `setsid`); no Windows, o job entra depois da partida, e
//!     o que o processo abrir antes disso escapa.
//! - **Limite de CPU e memória:** [`spawn`] e [`Tree::adopt`] põem o processo no grupo do `crate::limits`, quando o
//!   usuário liga o limite.
//! - **CLIs de agent** ([`spawn_agent`], [`Tree::adopt_agent`]): toda CLI aberta com `adapters::TASK_ENV`.
//!   No Unix é o [`spawn`] (a marca é a variável de ambiente, que o `av mcp` procura nos processos acima).
//!   No Windows o filho entra antes no job das tarefas ([`AGENTS_JOB`], de nome conhecido, sem limites e
//!   sem saída), e o job próprio fica aninhado nele: todo descendente das CLIs de agent pertence ao job
//!   das tarefas, e o `av mcp` pergunta por [`inside_agents_job`] (ADR 0020). Sem conseguir pôr a CLI no
//!   job das tarefas, ela não abre.
//! - **Programa pelo nome no Windows** ([`resolve_program`]): o `Command` do Rust só acrescenta `.exe`, então
//!   quem abre um programa que o usuário nomeia (`npx`, `ai-memory`, o comando de uma credencial) o procura
//!   antes com o `PATHEXT` (as CLIs de agent já vêm do `which` do `Manager`). Um `.cmd`/`.bat` roda pelo
//!   `cmd.exe`: o `Command` do Rust escapa os argumentos e recusa o que não sabe escapar, e
//!   [`spawn_error`] explica a recusa; **essa recusa não é afrouxada**. O PTY (`portable-pty`) não tem essa
//!   proteção: [`check_pty_args`] só deixa argumentos simples chegarem a um `.cmd`/`.bat` ali. Quem abre fora
//!   do [`spawn`] usa [`no_window`] para não abrir janela de console.
//! - **Ambiente que o processo mudou só para si** ([`restore_for_children`]): o app desktop no Linux define
//!   `GDK_BACKEND=x11` (o runtime CEF) e `RESOURCE_NAME` (o `WM_CLASS` da janela) no próprio processo, onde o
//!   daemon embutido roda. Os programas que o daemon abre recebem o valor de antes ([`restore_env`] no
//!   [`spawn`] e no editor; o PTY usa [`restored_env`]); o que quem chama define por conta própria vale.

use std::ffi::OsString;
use std::sync::OnceLock;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};

/// Uma linha da saída de um processo.
#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    Text(String),
    /// Passou do teto: só o tamanho, em bytes, sobra.
    TooLong(usize),
}

/// Leitor de linhas com teto de tamanho, no lugar do `lines()` do tokio, que junta a linha inteira
/// na memória e falha com UTF-8 inválido. Pode ser abandonado no meio de uma espera sem perder o que
/// já leu (o estado só muda depois que os bytes chegam), então serve dentro de `tokio::select!`.
pub struct CappedLines<R> {
    reader: BufReader<R>,
    max: usize,
    buf: Vec<u8>,
    /// Bytes já descartados da linha atual, quando ela passou do teto.
    dropped: usize,
}

impl<R: AsyncRead + Unpin> CappedLines<R> {
    /// Lê de `inner`, guardando no máximo `max` bytes por linha.
    pub fn new(inner: R, max: usize) -> Self {
        Self { reader: BufReader::new(inner), max, buf: Vec::new(), dropped: 0 }
    }

    fn finish(&mut self) -> Line {
        if self.dropped > 0 {
            return Line::TooLong(std::mem::take(&mut self.dropped));
        }
        if self.buf.last() == Some(&b'\r') {
            self.buf.pop();
        }
        let line = String::from_utf8_lossy(&self.buf).into_owned();
        self.buf.clear();
        Line::Text(line)
    }

    /// A próxima linha (sem o `\n` e sem o `\r` do fim), ou `None` no fim da saída. O que sobrou sem
    /// quebra de linha no fim ainda é uma linha.
    pub async fn next_line(&mut self) -> std::io::Result<Option<Line>> {
        loop {
            let available = self.reader.fill_buf().await?;
            if available.is_empty() {
                return Ok((self.dropped > 0 || !self.buf.is_empty()).then(|| self.finish()));
            }
            let end = available.iter().position(|b| *b == b'\n');
            let chunk = &available[..end.unwrap_or(available.len())];
            if self.dropped > 0 {
                self.dropped += chunk.len();
            } else if self.buf.len() + chunk.len() > self.max {
                self.dropped = self.buf.len() + chunk.len();
                self.buf = Vec::new();
            } else {
                self.buf.extend_from_slice(chunk);
            }
            let used = chunk.len() + usize::from(end.is_some());
            self.reader.consume(used);
            if end.is_some() {
                return Ok(Some(self.finish()));
            }
        }
    }
}

/// A árvore de processos de um filho: o grupo no Unix, o Job Object no Windows (regras no topo do
/// módulo). Cópias apontam para a mesma árvore; no Windows, o job fecha (e mata o que sobrou) quando a
/// última cópia e o [`Spawned`] são largados.
#[derive(Clone)]
pub struct Tree {
    #[cfg(unix)]
    pgid: i32,
    #[cfg(windows)]
    job: std::sync::Arc<win::Handle>,
}

impl Tree {
    /// A árvore de um processo que já roda, aberto fora do [`spawn`] (o PTY dos serviços). No Unix, o
    /// processo precisa liderar o próprio grupo (`setsid`, como o `portable-pty` faz). No Windows, o
    /// processo entra num job novo agora: o que ele abriu antes disso fica de fora.
    pub fn adopt(pid: u32) -> std::io::Result<Tree> {
        Self::adopt_in(pid, false)
    }

    /// Como [`Tree::adopt`], para uma CLI de agent (a tarefa aberta num terminal): no Windows, entra
    /// também no job das tarefas.
    pub fn adopt_agent(pid: u32) -> std::io::Result<Tree> {
        Self::adopt_in(pid, true)
    }

    #[cfg(unix)]
    fn adopt_in(pid: u32, _agent: bool) -> std::io::Result<Tree> {
        // Nunca 0 nem 1: `kill(0)` e `kill(-1)` atingiriam o próprio daemon ou tudo do usuário.
        match i32::try_from(pid) {
            Ok(pgid) if pgid > 1 => {
                crate::limits::confine(pid);
                Ok(Tree { pgid })
            }
            _ => Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("pid inválido para um grupo: {pid}"))),
        }
    }

    #[cfg(windows)]
    fn adopt_in(pid: u32, agent: bool) -> std::io::Result<Tree> {
        Ok(Tree { job: std::sync::Arc::new(win::adopt(pid, agent)?) })
    }

    /// Pede para a árvore sair: `SIGTERM` ao grupo. Devolve `false` quando não há como pedir (Windows:
    /// ver o topo do módulo) e só resta [`Tree::kill`].
    pub fn ask_to_stop(&self) -> bool {
        #[cfg(unix)]
        {
            self.signal(libc::SIGTERM);
            true
        }
        #[cfg(windows)]
        false
    }

    /// Encerra a árvore à força: `SIGKILL` ao grupo, ou `TerminateJobObject`.
    pub fn kill(&self) {
        #[cfg(unix)]
        self.signal(libc::SIGKILL);
        #[cfg(windows)]
        win::terminate(&self.job);
    }

    /// Ainda há processo na árvore?
    pub fn alive(&self) -> bool {
        #[cfg(unix)]
        {
            // Sinal 0 só pergunta se ainda existe alguém no grupo.
            self.pgid > 1 && self.signal(0)
        }
        #[cfg(windows)]
        win::active(&self.job)
    }

    #[cfg(unix)]
    fn signal(&self, signal: i32) -> bool {
        if self.pgid <= 1 {
            return false;
        }
        // SAFETY: kill(2) só lê os argumentos; o pid negativo é o grupo criado via process_group(0) ou
        // setsid, nunca 0 nem -1.
        unsafe { libc::kill(-self.pgid, signal) == 0 }
    }
}

/// Encerra várias árvores juntas (o desligamento do daemon): pede para todas saírem, espera até `grace`
/// e força as que sobraram. No Windows, sem pedido, força na hora e espera até `grace` os processos
/// sumirem.
pub async fn stop_trees(trees: &[Tree], grace: Duration) {
    let alive = || trees.iter().any(Tree::alive);
    let asked = trees.iter().fold(false, |asked, tree| tree.ask_to_stop() | asked);
    let deadline = tokio::time::Instant::now() + grace;
    if asked {
        while alive() && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    if alive() {
        for tree in trees {
            tree.kill();
        }
    }
    // `TerminateJobObject` volta antes de os processos acabarem de sair.
    #[cfg(windows)]
    while alive() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Quando o processo nasceu, num texto que só ele tem: o número de quem saiu volta a ser usado. `None` se ele não existe ou fora do
/// Linux, onde ninguém sobrevive ao daemon (regras no topo do módulo).
pub fn birth(pid: u32) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
        // O nome, entre parênteses, pode ter espaços e parênteses: os campos contam depois do último `)`.
        let end = stat.iter().rposition(|b| *b == b')')?;
        let started = String::from_utf8_lossy(&stat[end + 1..]).split_ascii_whitespace().nth(19)?.to_owned();
        // A hora é contada desde o boot: sem ele, um processo de antes de reiniciar o computador poderia parecer o mesmo.
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
        Some(format!("{started}@{}", boot.trim()))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        None
    }
}

/// Encerra as árvores que um daemon que caiu deixou, dadas pelo pid e pelo [`birth`] de quem as lidera: pede para saírem, espera até
/// `grace` e força. Só vale para quem ainda é o mesmo processo. Devolve quantas havia.
pub async fn stop_leftovers(known: &[(u32, String)], grace: Duration) -> usize {
    #[cfg(unix)]
    {
        let trees: Vec<Tree> = known
            .iter()
            .filter(|(pid, born)| birth(*pid).as_ref() == Some(born))
            .filter_map(|(pid, _)| i32::try_from(*pid).ok())
            .map(|pgid| Tree { pgid })
            .collect();
        if !trees.is_empty() {
            stop_trees(&trees, grace).await;
            // O `SIGKILL` volta antes de o processo sair, e quem chama vai abrir outro na mesma pasta.
            let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
            while trees.iter().any(Tree::alive) && tokio::time::Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        trees.len()
    }
    #[cfg(windows)]
    {
        let _ = (known, grace);
        0
    }
}

/// Um filho aberto por [`spawn`] com a árvore dele. Funciona como o [`Child`] (`Deref`); encerre com
/// [`Spawned::terminate`], não com o [`terminate`] solto, que no Windows só alcança o filho.
pub struct Spawned {
    child: Child,
    tree: Tree,
    /// O comando pediu `kill_on_drop`: no Windows, largar o filho vivo encerra a árvore (ver o [`Drop`]).
    #[cfg(windows)]
    kill_on_drop: bool,
}

/// No Windows, largar com `kill_on_drop` um filho que ainda roda encerra a árvore inteira, não só o filho
/// (regras no topo do módulo). Filho que já saiu não muda nada: o que ele deixou em segundo plano segue até o
/// último handle do job fechar, como antes.
#[cfg(windows)]
impl Drop for Spawned {
    fn drop(&mut self) {
        if self.kill_on_drop && matches!(self.child.try_wait(), Ok(None)) {
            self.tree.kill();
        }
    }
}

impl std::ops::Deref for Spawned {
    type Target = Child;

    fn deref(&self) -> &Child {
        &self.child
    }
}

impl std::ops::DerefMut for Spawned {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.child
    }
}

impl Spawned {
    /// A árvore do filho, para encerrá-la de fora (o desligamento do daemon).
    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    /// Espera o filho sair. No Unix ele não é recolhido aqui (regras no topo do módulo): quem espera ainda pode
    /// encerrar o que ficou no grupo com [`Spawned::terminate`], e o código de saída vem do `wait`.
    pub async fn exited(&mut self) {
        #[cfg(unix)]
        {
            let mut pause = Duration::from_millis(5);
            while let Some(pid) = self.child.id()
                && !unix::exited(pid as i32)
            {
                tokio::time::sleep(pause).await;
                pause = (pause * 2).min(Duration::from_millis(200));
            }
        }
        #[cfg(windows)]
        let _ = self.child.wait().await;
    }

    /// Encerra o filho e a árvore dele e volta com o filho já recolhido. No Unix, `SIGTERM` ao grupo,
    /// espera até `grace` todos saírem e manda `SIGKILL` ao que restar. No Windows, `TerminateJobObject`
    /// na hora.
    pub async fn terminate(&mut self, grace: Duration) {
        #[cfg(unix)]
        terminate(&mut self.child, grace).await;
        #[cfg(windows)]
        {
            let _ = grace;
            self.tree.kill();
            let _ = self.child.kill().await;
        }
    }
}

/// Abre `cmd` numa árvore própria (regras no topo do módulo). Erro se o processo não abre ou, no
/// Windows, se não entra no job (aí ele é encerrado antes de rodar).
pub fn spawn(cmd: &mut Command) -> std::io::Result<Spawned> {
    spawn_in(cmd, false)
}

/// Como [`spawn`], para uma CLI de agent (com `adapters::TASK_ENV`): no Windows, entra também no job
/// das tarefas, que o `av mcp` consulta.
pub fn spawn_agent(cmd: &mut Command) -> std::io::Result<Spawned> {
    spawn_in(cmd, true)
}

#[cfg(unix)]
fn spawn_in(cmd: &mut Command, _agent: bool) -> std::io::Result<Spawned> {
    restore_env(cmd);
    cmd.process_group(0);
    let child = spawn_when_not_busy(cmd)?;
    // Com `process_group(0)`, o id do grupo é o pid do filho.
    let pgid = child.id().and_then(|pid| i32::try_from(pid).ok()).unwrap_or(0);
    child.id().inspect(|pid| crate::limits::confine(*pid));
    Ok(Spawned { child, tree: Tree { pgid } })
}

/// `spawn` que tenta de novo, com espera curta e crescente, quando o executável está aberto para escrita
/// (`ETXTBSY`): logo depois de gravar o arquivo (a CLI acabou de ser atualizada, ou a CLI falsa dos testes), um
/// processo criado nesse instante por outra thread segura o descritor de escrita até o próprio `exec`. Outro
/// erro sai na hora. A mesma regra do `cli_link` e do ai-memory do daemon; a espera (no máximo ~0,6 s) só
/// acontece nesse caso raro.
#[cfg(unix)]
fn spawn_when_not_busy(cmd: &mut Command) -> std::io::Result<Child> {
    let mut attempt = 0;
    loop {
        match cmd.spawn() {
            Err(e) if e.raw_os_error() == Some(libc::ETXTBSY) && attempt < 5 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(10 << attempt));
            }
            result => return result,
        }
    }
}

#[cfg(windows)]
fn spawn_in(cmd: &mut Command, agent: bool) -> std::io::Result<Spawned> {
    use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};
    restore_env(cmd);
    cmd.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
    let kill_on_drop = cmd.get_kill_on_drop();
    let mut child = cmd.spawn()?;
    match win::contain(&child, agent) {
        Ok(job) => Ok(Spawned { child, tree: Tree { job: std::sync::Arc::new(job) }, kill_on_drop }),
        Err(e) => {
            // Ainda suspenso: nada rodou.
            let _ = child.start_kill();
            Err(e)
        }
    }
}

/// Encerra um `child` aberto fora do [`spawn`] com `process_group(0)` (o sandbox dos plugins, que só
/// existe no Linux): `SIGTERM` ao grupo, espera até `grace` todos saírem e manda `SIGKILL` ao que
/// restar. Volta com o filho já recolhido. Fora do Unix, só `kill` no filho: para alcançar os netos, abra
/// com [`spawn`] e use [`Spawned::terminate`].
pub async fn terminate(child: &mut Child, grace: Duration) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // SAFETY: kill(2) com pid negativo sinaliza o grupo criado via process_group(0).
        unsafe {
            libc::kill(-(pid as i32), libc::SIGTERM);
        }
        // O filho pode sair e deixar um neto que ignora o sinal: espera o grupo inteiro, sem recolher o filho.
        let deadline = tokio::time::Instant::now() + grace;
        let mut pause = Duration::from_millis(5);
        while unix::running(pid as i32) && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(Duration::from_millis(50));
        }
        // SAFETY: como acima; o filho ainda não foi recolhido, então o número do grupo é o dele.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    let _ = grace;
    let _ = child.kill().await;
}

/// Continua lendo e jogando fora a saída de um filho que já saiu e deixou alguém com ela aberta: sem quem leia, o
/// que ficou em segundo plano morreria (`SIGPIPE`) na próxima linha que escrevesse.
pub fn discard<R: AsyncRead + Unpin + Send + 'static>(mut lines: CappedLines<R>) {
    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
}

/// O líder de um grupo de processos aberto fora do [`spawn`] (o PTY, em que o `portable-pty` chama `setsid`). Ele só é
/// recolhido depois do último sinal ao grupo: enquanto é um zumbi, o número do grupo é dele, e nenhum sinal daqui alcança
/// um processo de outro.
#[cfg(unix)]
pub struct Leader {
    pid: i32,
    reaped: std::sync::Mutex<bool>,
}

#[cfg(unix)]
impl Leader {
    pub fn new(pid: u32) -> Option<Self> {
        // Nunca 0 nem 1: `kill(0)` e `kill(-1)` atingiriam o próprio daemon ou tudo do usuário.
        let pid = i32::try_from(pid).ok().filter(|pid| *pid > 1)?;
        Some(Self { pid, reaped: std::sync::Mutex::new(false) })
    }

    /// Espera o líder sair, sem recolhê-lo, e devolve o código de saída (1 se um sinal o encerrou). Bloqueia a thread.
    pub fn wait(&self) -> Option<i32> {
        unix::wait_exit(self.pid)
    }

    /// Alguém do grupo ainda roda?
    pub fn group_alive(&self) -> bool {
        let reaped = self.reaped.lock().unwrap_or_else(|p| p.into_inner());
        !*reaped && unix::running(self.pid)
    }

    /// `SIGTERM` ao grupo ou, com `force`, `SIGKILL`.
    pub fn signal_group(&self, force: bool) {
        let reaped = self.reaped.lock().unwrap_or_else(|p| p.into_inner());
        if !*reaped {
            // SAFETY: kill(2) só lê os argumentos; o líder não foi recolhido, então o grupo é o dele.
            unsafe { libc::kill(-self.pid, if force { libc::SIGKILL } else { libc::SIGTERM }) };
        }
    }

    /// Depois do [`Leader::wait`]: espera o grupo esvaziar (o líder pode ter deixado filhos) e só então recolhe o líder com
    /// `reap`. Bloqueia a thread enquanto alguém do grupo roda.
    pub fn reap_when_empty(&self, reap: impl FnOnce()) {
        let mut pause = Duration::from_millis(50);
        while unix::running(self.pid) {
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_secs(2));
        }
        let mut reaped = self.reaped.lock().unwrap_or_else(|p| p.into_inner());
        reap();
        *reaped = true;
    }
}

#[cfg(unix)]
mod unix {
    /// Espera o filho `pid` sair, sem recolhê-lo.
    pub(super) fn wait_exit(pid: i32) -> Option<i32> {
        loop {
            // SAFETY: como em `exited`; sem `WNOHANG`, volta quando o filho sai.
            let (result, info) = unsafe {
                let mut info: libc::siginfo_t = std::mem::zeroed();
                (libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT), info)
            };
            if result == 0 {
                // SAFETY: o `waitid` preencheu a estrutura para um filho que saiu.
                return Some(if info.si_code == libc::CLD_EXITED { unsafe { info.si_status() } } else { 1 });
            }
            if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                return None;
            }
        }
    }

    /// O filho `pid` já saiu? Não o recolhe.
    pub(super) fn exited(pid: i32) -> bool {
        // SAFETY: `siginfo_t` é uma estrutura de dados simples, toda em zero é válida, e o `waitid` só escreve nela.
        unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            let flags = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
            libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, flags) != 0 || info.si_pid() != 0
        }
    }

    /// Alguém do grupo `pgid` ainda roda? O zumbi do líder, que ainda não foi recolhido, não conta.
    #[cfg(target_os = "linux")]
    pub(super) fn running(pgid: i32) -> bool {
        let Ok(processes) = std::fs::read_dir("/proc") else { return true };
        processes.flatten().any(|entry| {
            if !entry.file_name().as_encoded_bytes().iter().all(u8::is_ascii_digit) {
                return false;
            }
            let Ok(stat) = std::fs::read(entry.path().join("stat")) else { return false };
            // `pid (nome) estado pai grupo ...`: o nome pode ter espaços e parênteses.
            let Some(end) = stat.iter().rposition(|b| *b == b')') else { return false };
            let rest = String::from_utf8_lossy(&stat[end + 1..]);
            let mut fields = rest.split_ascii_whitespace();
            let state = fields.next();
            fields.nth(1).and_then(|g| g.parse().ok()) == Some(pgid) && !matches!(state, Some("Z" | "X"))
        })
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn running(pgid: i32) -> bool {
        // SAFETY: o sinal 0 só pergunta se o grupo existe.
        unsafe { libc::kill(-pgid, 0) == 0 }
    }
}

/// O programa que o daemon abre pelo nome (`npx`, `ai-memory`, o comando de uma credencial). No Windows,
/// procurado como o sistema procura (`PATH` e `PATHEXT`, relativo a `cwd`): o `Command` do Rust só
/// acrescenta `.exe`, e o `npx` do Node é `npx.cmd`. Sem achar, ou no Unix, volta como veio (o erro de
/// abrir diz o resto).
pub fn resolve_program(program: &std::path::Path, cwd: &std::path::Path) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        which::which_in(program, std::env::var_os("PATH"), cwd).unwrap_or_else(|_| program.to_path_buf())
    }
    #[cfg(not(windows))]
    {
        let _ = cwd;
        program.to_path_buf()
    }
}

/// Para quem abre um programa fora do [`spawn`] (o comando de uma credencial, o editor): no Windows, sem
/// janela de console (`CREATE_NO_WINDOW`), já que o daemon roda sem console e cada programa de console (ou
/// o `cmd.exe` de um `.cmd`) abriria uma. No Unix, nada.
pub fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd
}

/// Para um processo que vive mais que quem o abre: ele não herda nada além da entrada e das saídas. O CEF deixa abertos para os filhos os
/// sockets dele e a conexão com o X11, e quem os segurasse manteria a janela na tela depois de o app cair. No Windows quem faz isso é o
/// [`spawn_detached`].
pub fn inherit_only_stdio(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: entre o `fork` e o `exec` roda só uma chamada de sistema, que não aloca nem espera ninguém.
        unsafe {
            cmd.pre_exec(|| {
                // Pelo número, e não pela função da libc, que só existe nas mais novas. Um kernel anterior ao 5.11 recusa, e fica como era.
                libc::syscall(libc::SYS_close_range, 3, libc::c_uint::MAX, libc::CLOSE_RANGE_CLOEXEC);
                Ok(())
            });
        }
    }
    cmd
}

/// Variáveis que o processo mudou só para si, com o valor de antes (`None`: não existia). Fixadas uma vez.
static RESTORED: OnceLock<Vec<(OsString, Option<OsString>)>> = OnceLock::new();

/// Guarda, antes de o processo mudar o próprio ambiente, o valor que os filhos devem receber (regras no
/// topo do módulo). Vale a primeira chamada; chame antes de abrir qualquer processo.
pub fn restore_for_children(vars: Vec<(OsString, Option<OsString>)>) {
    let _ = RESTORED.set(vars);
}

/// O que [`restore_for_children`] guardou, para quem monta o ambiente por conta própria (o PTY).
pub fn restored_env() -> &'static [(OsString, Option<OsString>)] {
    RESTORED.get().map(Vec::as_slice).unwrap_or(&[])
}

/// Devolve a `cmd` o ambiente de antes ([`restore_for_children`]), menos o que `cmd` já define.
pub fn restore_env(cmd: &mut Command) -> &mut Command {
    apply_restored(cmd, restored_env())
}

fn apply_restored<'a>(cmd: &'a mut Command, vars: &[(OsString, Option<OsString>)]) -> &'a mut Command {
    for (key, value) in vars {
        if cmd.as_std().get_envs().any(|(k, _)| k == key.as_os_str()) {
            continue;
        }
        match value {
            Some(value) => cmd.env(key, value),
            None => cmd.env_remove(key),
        };
    }
    cmd
}

/// Depois do PATH e só sem configuração explícita, procura instalações por usuário.
/// Nunca procura dentro do projeto nem escolhe uma versão arbitrária em WindowsApps.
#[cfg(windows)]
pub(crate) fn installed_agent(name: &str) -> Option<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = crate::paths::home() {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".codex/packages/standalone/current/bin"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = std::path::PathBuf::from(local);
        dirs.push(local.join("Programs/OpenAI/Codex/bin"));
        dirs.push(local.join("Microsoft/WinGet/Links"));
    }
    if let Some(roaming) = std::env::var_os("APPDATA") {
        dirs.push(std::path::PathBuf::from(roaming).join("npm"));
    }
    find_installed(name, &dirs)
}

#[cfg(windows)]
fn find_installed(name: &str, dirs: &[std::path::PathBuf]) -> Option<std::path::PathBuf> {
    dirs.iter().filter(|d| d.is_absolute()).find_map(|dir| {
        ["exe", "cmd"].into_iter().map(|ext| dir.join(name).with_extension(ext)).find(|path| path.is_file())
    })
}

#[cfg(all(test, windows))]
#[test]
fn busca_local_prefere_exe_e_ignora_pastas_relativas() {
    let temp = tempfile::tempdir().unwrap();
    let dirs = [temp.path().to_owned()];
    let cmd = temp.path().join("codex.cmd");
    let exe = temp.path().join("codex.exe");
    std::fs::write(&cmd, "").unwrap();
    assert_eq!(find_installed("codex", &dirs), Some(cmd));
    std::fs::write(&exe, "").unwrap();
    assert_eq!(find_installed("codex", &dirs), Some(exe));
    assert_eq!(find_installed("codex", &[".".into()]), None);
}

/// Monta a chamada de uma CLI de agent. Compartilhada com o PTY, que precisa do mesmo
/// executável e do mesmo prefixo de argumentos antes de acrescentar o JSON do MCP.
pub fn agent_command(program: &std::path::Path) -> std::process::Command {
    #[cfg(windows)]
    if is_batch(program) && let Some(cmd) = npm::command(program) {
        return cmd;
    }
    std::process::Command::new(program)
}

#[cfg(windows)]
mod npm;

/// O programa é um script `.cmd`/`.bat`, que o Windows só roda pelo `cmd.exe`.
pub fn is_batch(program: &std::path::Path) -> bool {
    cfg!(windows)
        && program
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

/// A mensagem de um processo que não abriu. Um `.cmd`/`.bat` com argumento que o `cmd.exe` interpretaria
/// (o `Command` do Rust recusa em vez de arriscar: aspas, `%`, quebras de linha) ganha a explicação.
pub fn spawn_error(program: &std::path::Path, error: &std::io::Error) -> String {
    if is_batch(program) && error.kind() == std::io::ErrorKind::InvalidInput {
        return format!(
            "{} é um script .cmd/.bat, que o Windows roda pelo cmd.exe, e um dos argumentos tem caracteres que o \
             cmd.exe não recebe com segurança ({error}); use o executável do programa (.exe) em vez do script",
            program.display()
        );
    }
    error.to_string()
}

/// Confere os argumentos de um `.cmd`/`.bat` aberto num PTY (o `portable-pty` não tem as proteções do
/// `Command` do Rust: o `cmd.exe` leria `&`, `|`, `%` e aspas como sintaxe). Só passam letras, números e
/// `-_.:/\@+`; fora de um script, tudo passa.
pub fn check_pty_args<S: AsRef<std::ffi::OsStr>>(program: &std::path::Path, args: &[S]) -> Result<(), String> {
    if !is_batch(program) {
        return Ok(());
    }
    let plain = |arg: &std::ffi::OsStr| {
        arg.to_str().is_some_and(|a| !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:/\\@+".contains(c)))
    };
    match args.iter().find(|a| !plain(a.as_ref())) {
        None => Ok(()),
        Some(arg) => Err(format!(
            "{} é um script .cmd/.bat, que o Windows roda pelo cmd.exe, e o argumento {:?} tem caracteres que o \
             cmd.exe interpretaria; use o executável do programa (.exe) em vez do script",
            program.display(),
            arg.as_ref()
        )),
    }
}

/// Nome do job das tarefas no Windows: todo descendente de uma CLI de agent pertence a ele. `Local\`
/// é o espaço de nomes da sessão de logon do usuário.
#[cfg(windows)]
pub const AGENTS_JOB: &str = r"Local\agent-vision-agents";

/// Este processo descende de uma CLI de agent aberta pelo daemon (está no job das tarefas)? `Ok(false)`
/// se o job não existe (nenhum daemon com CLI de agent nesta sessão). Ver o `//!` de `av mcp`.
#[cfg(windows)]
pub fn inside_agents_job() -> std::io::Result<bool> {
    win::inside_agents_job()
}

/// O processo pai deste e o início dele, em unidades de 100 ns desde 1601 (`FILETIME`, absoluto: muda de
/// um boot para outro). `None` se o pai já saiu ou se o pid dele foi reaproveitado (o "pai" começou
/// depois deste processo).
#[cfg(windows)]
pub fn parent_process() -> Option<(u32, u64)> {
    win::parent_process()
}

#[cfg(windows)]
pub use win::{Detached, process_exe, process_family, process_usage};

/// Abre `cmd` para viver mais que quem o abre: sem console, sem entrada nem saída e com os erros em `stderr`. De `cmd` valem o
/// programa (pelo caminho), os argumentos, o ambiente e a pasta.
///
/// - **Fora do job de quem o abre.** O OpenSSH põe a sessão inteira num job que morre com ela, e o daemon ia junto. Onde o job não
///   deixa sair (o das CLIs de agent, [`AGENTS_JOB`]), ele abre dentro, como qualquer filho.
/// - **Só os canais dele.** O `Command` do Rust passa ao filho todo handle herdável: o daemon segurava a saída do `av run`, e quem a
///   lia até o fim (o PowerShell, a sessão SSH) nunca terminava.
#[cfg(windows)]
pub fn spawn_detached(cmd: &std::process::Command, stderr: &std::fs::File) -> std::io::Result<Detached> {
    win::spawn_detached(cmd, stderr)
}

#[cfg(windows)]
mod win {
    //! As chamadas do Windows: Job Objects, a thread principal do filho suspenso e o pai do processo.

    use std::ffi::{OsStr, OsString, c_void};
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::{
        CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, FILETIME, HANDLE,
        INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS, TH32CS_SNAPTHREAD,
        THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
        JobObjectExtendedLimitInformation, OpenJobObjectW, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS,
        DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetCurrentProcessId, GetProcessTimes,
        InitializeProcThreadAttributeList, OpenProcess, OpenThread, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE, QueryFullProcessImageNameW, ResumeThread,
        STARTF_USESTDHANDLES, STARTUPINFOEXW, THREAD_SUSPEND_RESUME, UpdateProcThreadAttribute, WaitForSingleObject,
    };

    /// Direito de consultar um job (`JOB_OBJECT_QUERY`), que o `windows-sys` não traz.
    const JOB_OBJECT_QUERY: u32 = 0x0004;

    /// Código de saída dos processos encerrados pelo job.
    const KILLED_EXIT_CODE: u32 = 1;

    /// Um handle do Windows, fechado ao largar.
    pub struct Handle(HANDLE);

    // SAFETY: um handle de kernel vale em qualquer thread; as chamadas sobre ele são do próprio sistema.
    unsafe impl Send for Handle {}
    unsafe impl Sync for Handle {}

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: o handle é nosso e é fechado uma vez só.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn owned(handle: HANDLE) -> io::Result<Handle> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            Ok(Handle(handle))
        }
    }

    fn check(ok: i32) -> io::Result<()> {
        if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Troca os limites do job por `flags` (e nenhum outro).
    fn set_limits(job: &Handle, flags: u32) -> io::Result<()> {
        // SAFETY: estrutura de dados simples, toda em zero é válida.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = flags;
        // SAFETY: o ponteiro e o tamanho são da estrutura acima, que vive durante a chamada.
        check(unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast::<c_void>(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        })
    }

    /// Um job novo, sem nome, que mata o que tiver dentro quando o último handle fecha.
    fn new_job() -> io::Result<Handle> {
        // SAFETY: sem atributos de segurança nem nome.
        let job = owned(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) })?;
        set_limits(&job, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)?;
        Ok(job)
    }

    /// O job das tarefas, criado (ou aberto) na primeira CLI de agent e mantido até o daemon sair.
    fn agents_job() -> io::Result<&'static Handle> {
        static JOB: OnceLock<Handle> = OnceLock::new();
        if let Some(job) = JOB.get() {
            return Ok(job);
        }
        let name = wide(super::AGENTS_JOB);
        // SAFETY: o nome termina em zero e vive durante a chamada.
        let job = owned(unsafe { CreateJobObjectW(std::ptr::null(), name.as_ptr()) })?;
        // Pode já existir (outro daemon na sessão, ou quem o criou antes): os limites voltam a zero, e
        // com isso ninguém tem permissão de sair dele.
        set_limits(&job, 0)?;
        Ok(JOB.get_or_init(|| job))
    }

    fn assign(job: &Handle, process: HANDLE) -> io::Result<()> {
        // SAFETY: os dois handles estão abertos durante a chamada.
        check(unsafe { AssignProcessToJobObject(job.0, process) })
    }

    /// Põe `process` no job das tarefas (com `agent`) e num job próprio, aninhado nele. A ordem importa:
    /// um processo que já está num job só entra em outro que esteja vazio ou abaixo do dele.
    fn contain_handle(process: HANDLE, agent: bool) -> io::Result<Handle> {
        if agent {
            assign(agents_job()?, process)
                .map_err(|e| io::Error::new(e.kind(), format!("a CLI não entrou no job das tarefas do agent-vision: {e}")))?;
        }
        let job = new_job()?;
        assign(&job, process)?;
        Ok(job)
    }

    /// Põe o filho suspenso no job e solta a thread principal dele.
    pub(super) fn contain(child: &tokio::process::Child, agent: bool) -> io::Result<Handle> {
        let (Some(process), Some(pid)) = (child.raw_handle(), child.id()) else {
            return Err(io::Error::other("o processo saiu antes de entrar no job"));
        };
        let job = contain_handle(process, agent)?;
        resume(pid)?;
        Ok(job)
    }

    /// Um processo que já roda (o PTY) entra num job.
    pub(super) fn adopt(pid: u32, agent: bool) -> io::Result<Handle> {
        // SAFETY: só abre um handle para o pid; o resultado é conferido.
        let process = owned(unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) })?;
        contain_handle(process.0, agent)
    }

    /// Solta as threads de `pid`, aberto com `CREATE_SUSPENDED` (só a principal existe). O `Child` do tokio
    /// não guarda o handle da thread, então ela é achada pelo Toolhelp.
    fn resume(pid: u32) -> io::Result<()> {
        // SAFETY: a foto das threads é só leitura; as entradas são preenchidas pelo sistema.
        unsafe {
            let snapshot = owned(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0))?;
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            let mut resumed = 0;
            let mut more = Thread32First(snapshot.0, &mut entry);
            while more != 0 {
                if entry.th32OwnerProcessID == pid {
                    let thread = owned(OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID))?;
                    if ResumeThread(thread.0) == u32::MAX {
                        return Err(io::Error::last_os_error());
                    }
                    resumed += 1;
                }
                more = Thread32Next(snapshot.0, &mut entry);
            }
            if resumed == 0 {
                return Err(io::Error::other("a thread principal do processo não foi achada"));
            }
        }
        Ok(())
    }

    pub(super) fn terminate(job: &Handle) {
        // SAFETY: o handle do job está aberto.
        unsafe { TerminateJobObject(job.0, KILLED_EXIT_CODE) };
    }

    pub(super) fn active(job: &Handle) -> bool {
        // SAFETY: estrutura de dados simples, preenchida pela chamada com o tamanho dela.
        unsafe {
            let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = std::mem::zeroed();
            let ok = QueryInformationJobObject(
                job.0,
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast::<c_void>(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            );
            ok != 0 && info.ActiveProcesses > 0
        }
    }

    pub(super) fn inside_agents_job() -> io::Result<bool> {
        let name = wide(super::AGENTS_JOB);
        // SAFETY: o nome termina em zero e vive durante a chamada.
        let job = unsafe { OpenJobObjectW(JOB_OBJECT_QUERY, 0, name.as_ptr()) };
        if job.is_null() {
            let error = io::Error::last_os_error();
            return match error.raw_os_error() {
                Some(code) if code == ERROR_FILE_NOT_FOUND as i32 => Ok(false),
                _ => Err(error),
            };
        }
        let job = Handle(job);
        let mut inside = 0;
        // SAFETY: o pseudo-handle do próprio processo e o do job valem durante a chamada.
        check(unsafe { IsProcessInJob(GetCurrentProcess(), job.0, &mut inside) })?;
        Ok(inside != 0)
    }

    /// Um processo aberto por [`super::spawn_detached`]. Largar não o encerra.
    pub struct Detached {
        process: Handle,
        pid: u32,
    }

    impl Detached {
        pub fn id(&self) -> u32 {
            self.pid
        }

        pub fn exited(&self) -> io::Result<bool> {
            // SAFETY: o handle do processo está aberto.
            match unsafe { WaitForSingleObject(self.process.0, 0) } {
                WAIT_OBJECT_0 => Ok(true),
                WAIT_TIMEOUT => Ok(false),
                _ => Err(io::Error::last_os_error()),
            }
        }
    }

    /// Uma cópia que o filho pode herdar.
    fn inheritable(file: &std::fs::File) -> io::Result<Handle> {
        let mut copy: HANDLE = std::ptr::null_mut();
        // SAFETY: o handle do arquivo está aberto, e a cópia é conferida antes do uso.
        check(unsafe {
            let this = GetCurrentProcess();
            DuplicateHandle(this, file.as_raw_handle(), this, &mut copy, 0, 1, DUPLICATE_SAME_ACCESS)
        })?;
        owned(copy)
    }

    /// A lista dos únicos handles que o filho herda.
    struct Inherited(Vec<usize>);

    impl Inherited {
        /// `handles` precisa viver enquanto a lista for usada: o sistema guarda o ponteiro, e não uma cópia.
        fn new(handles: &[HANDLE]) -> io::Result<Self> {
            let mut size = 0;
            // SAFETY: a primeira chamada só mede; a memória tem o tamanho pedido e o alinhamento de um ponteiro.
            unsafe {
                InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
                let mut memory = vec![0usize; size.div_ceil(size_of::<usize>())];
                check(InitializeProcThreadAttributeList(memory.as_mut_ptr().cast(), 1, 0, &mut size))?;
                let list = Self(memory);
                check(UpdateProcThreadAttribute(
                    list.as_ptr(),
                    0,
                    PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                    handles.as_ptr().cast(),
                    size_of_val(handles),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                ))?;
                Ok(list)
            }
        }

        fn as_ptr(&self) -> *mut c_void {
            self.0.as_ptr().cast_mut().cast()
        }
    }

    impl Drop for Inherited {
        fn drop(&mut self) {
            // SAFETY: a lista foi iniciada em [`Inherited::new`].
            unsafe { DeleteProcThreadAttributeList(self.as_ptr()) };
        }
    }

    fn no_nul(text: &OsStr) -> io::Result<Vec<u16>> {
        let text: Vec<u16> = text.encode_wide().collect();
        if text.contains(&0) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "caractere nulo no comando"));
        }
        Ok(text)
    }

    /// A linha de comando que o `CommandLineToArgvW` separa de volta nos mesmos argumentos.
    pub(super) fn command_line<'a>(parts: impl Iterator<Item = &'a OsStr>) -> io::Result<Vec<u16>> {
        const QUOTE: u16 = b'"' as u16;
        const SLASH: u16 = b'\\' as u16;
        let mut line = Vec::new();
        for part in parts {
            if !line.is_empty() {
                line.push(b' ' as u16);
            }
            line.push(QUOTE);
            let mut slashes = 0;
            for unit in no_nul(part)? {
                // Antes de uma aspa, cada barra vale meia.
                if unit == QUOTE {
                    line.extend(std::iter::repeat_n(SLASH, slashes + 1));
                }
                slashes = if unit == SLASH { slashes + 1 } else { 0 };
                line.push(unit);
            }
            line.extend(std::iter::repeat_n(SLASH, slashes));
            line.push(QUOTE);
        }
        line.push(0);
        Ok(line)
    }

    /// O ambiente deste processo com as mudanças de `cmd`, no formato do `CreateProcessW`.
    fn environment(cmd: &std::process::Command) -> io::Result<Vec<u16>> {
        // Os nomes não diferenciam maiúsculas.
        let key = |name: &OsStr| name.to_string_lossy().to_uppercase();
        let mut vars: std::collections::BTreeMap<String, (OsString, OsString)> =
            std::env::vars_os().map(|(name, value)| (key(&name), (name, value))).collect();
        for (name, value) in cmd.get_envs() {
            match value {
                Some(value) => vars.insert(key(name), (name.to_owned(), value.to_owned())),
                None => vars.remove(&key(name)),
            };
        }
        let mut block = Vec::new();
        for (name, value) in vars.values() {
            block.extend(no_nul(name)?);
            block.push(b'=' as u16);
            block.extend(no_nul(value)?);
            block.push(0);
        }
        block.push(0);
        Ok(block)
    }

    pub(super) fn spawn_detached(cmd: &std::process::Command, stderr: &std::fs::File) -> io::Result<Detached> {
        let nul = inheritable(&std::fs::File::options().read(true).write(true).open("NUL")?)?;
        let stderr = inheritable(stderr)?;
        let handles = [nul.0, stderr.0];
        let inherited = Inherited::new(&handles)?;
        let program: Vec<u16> = no_nul(cmd.get_program())?.into_iter().chain([0]).collect();
        let folder = cmd.get_current_dir().map(|dir| no_nul(dir.as_os_str())).transpose()?;
        let folder: Option<Vec<u16>> = folder.map(|dir| dir.into_iter().chain([0]).collect());
        let environment = environment(cmd)?;
        // SAFETY: estrutura de dados simples, toda em zero é válida.
        let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = nul.0;
        startup.StartupInfo.hStdOutput = nul.0;
        startup.StartupInfo.hStdError = stderr.0;
        startup.lpAttributeList = inherited.as_ptr();
        let open = |extra: u32| -> io::Result<Detached> {
            // O `CreateProcessW` pode escrever na linha de comando.
            let mut line = command_line(std::iter::once(cmd.get_program()).chain(cmd.get_args()))?;
            // SAFETY: todo ponteiro é de memória que vive até o fim da chamada, e os textos terminam em zero.
            unsafe {
                let mut info: PROCESS_INFORMATION = std::mem::zeroed();
                check(CreateProcessW(
                    program.as_ptr(),
                    line.as_mut_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    1,
                    DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT | extra,
                    environment.as_ptr().cast(),
                    folder.as_ref().map_or(std::ptr::null(), |dir| dir.as_ptr()),
                    &raw const startup.StartupInfo,
                    &mut info,
                ))?;
                drop(Handle(info.hThread));
                Ok(Detached { process: Handle(info.hProcess), pid: info.dwProcessId })
            }
        };
        match open(CREATE_BREAKAWAY_FROM_JOB) {
            Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => open(0),
            opened => opened,
        }
    }

    /// PIDs de cada árvore, inclusive a raiz. A foto é única para todos os serviços.
    /// Um PID de pai reutilizado não faz um filho mais antigo entrar na árvore nova.
    pub fn process_family(roots: &[u32]) -> Vec<(u32, u32)> {
        let mut family: std::collections::HashMap<_, _> = roots.iter().map(|&pid| (pid, pid)).collect();
        if roots.is_empty() { return Vec::new() }
        let mut children = std::collections::HashMap::<u32, Vec<u32>>::new();
        // SAFETY: o handle fica vivo durante a enumeração e a estrutura tem o tamanho exigido.
        unsafe {
            if let Ok(snapshot) = owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)) {
                let mut entry: PROCESSENTRY32W = std::mem::zeroed();
                entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
                let mut more = Process32FirstW(snapshot.0, &mut entry);
                while more != 0 {
                    children.entry(entry.th32ParentProcessID).or_default().push(entry.th32ProcessID);
                    more = Process32NextW(snapshot.0, &mut entry);
                }
            }
        }
        let born = |pid| {
            // SAFETY: acesso limitado a consulta, fechado por Handle.
            let process = owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) }).ok()?;
            start_time(process.0)
        };
        let mut pending = roots.to_vec();
        while let Some(parent) = pending.pop() {
            let Some(list) = children.get(&parent) else { continue };
            let Some(at) = born(parent) else { continue };
            for &pid in list {
                if !family.contains_key(&pid) && born(pid).is_some_and(|t| t >= at) {
                    family.insert(pid, family[&parent]);
                    pending.push(pid);
                }
            }
        }
        family.into_iter().collect()
    }

    /// O caminho do executável de um processo.
    pub fn process_exe(pid: u32) -> Option<std::path::PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        // Caminhos longos passam de `MAX_PATH`: 32767 é o maior que o sistema aceita.
        let mut name = vec![0u16; 32_768];
        let mut len = name.len() as u32;
        // SAFETY: o handle é nosso, e o buffer tem o tamanho informado em `len`.
        unsafe {
            let process = owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)).ok()?;
            check(QueryFullProcessImageNameW(process.0, 0, name.as_mut_ptr(), &mut len)).ok()?;
        }
        Some(std::ffi::OsString::from_wide(&name[..len as usize]).into())
    }

    /// Memória residente em bytes e CPU acumulada (usuário + kernel) em microssegundos.
    pub fn process_usage(pid: u32) -> Option<(u64, u64)> {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        // SAFETY: o handle é nosso e os buffers têm o tamanho das estruturas do SDK.
        unsafe {
            let process = owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)).ok()?;
            let mut mem: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            mem.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            let size = mem.cb;
            check(K32GetProcessMemoryInfo(process.0, &mut mem, size)).ok()?;
            let [mut created, mut exited, mut kernel, mut user]: [FILETIME; 4] = std::mem::zeroed();
            check(GetProcessTimes(process.0, &mut created, &mut exited, &mut kernel, &mut user)).ok()?;
            let ticks = |v: FILETIME| (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime);
            Some((mem.WorkingSetSize as u64, (ticks(kernel) + ticks(user)) / 10))
        }
    }

    fn start_time(process: HANDLE) -> Option<u64> {
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: o handle está aberto; as estruturas vivem durante a chamada.
        let ok = unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) };
        (ok != 0).then(|| (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
    }

    pub(super) fn parent_process() -> Option<(u32, u64)> {
        // SAFETY: a foto dos processos é só leitura; as entradas são preenchidas pelo sistema.
        let parent = unsafe {
            let me = GetCurrentProcessId();
            let snapshot = owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)).ok()?;
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snapshot.0, &mut entry);
            let mut parent = None;
            while more != 0 {
                if entry.th32ProcessID == me {
                    parent = Some(entry.th32ParentProcessID);
                    break;
                }
                more = Process32NextW(snapshot.0, &mut entry);
            }
            parent?
        };
        // SAFETY: só abre um handle de consulta para o pid; o resultado é conferido.
        let handle = owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, parent) }).ok()?;
        let started = start_time(handle.0)?;
        // SAFETY: pseudo-handle do próprio processo.
        let own = start_time(unsafe { GetCurrentProcess() })?;
        (started <= own).then_some((parent, started))
    }

    #[cfg(test)]
    pub(super) mod tests {
        use super::*;
        use windows_sys::Win32::System::JobObjects::JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        use windows_sys::Win32::System::Threading::{PROCESS_SYNCHRONIZE, TerminateProcess};

        /// Põe `child`, aberto suspenso, num job como o da sessão do OpenSSH, e o solta. Largar o job encerra o que ficou nele.
        pub fn session_job(child: &std::process::Child) -> Handle {
            let job = new_job().unwrap();
            set_limits(&job, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK).unwrap();
            assign(&job, child.as_raw_handle()).unwrap();
            resume(child.id()).unwrap();
            job
        }

        /// Encerra `pid`; `false` se ele já tinha saído.
        pub fn kill(pid: u32) -> bool {
            // SAFETY: o handle é conferido antes do uso.
            unsafe {
                let Ok(process) = owned(OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, pid)) else { return false };
                let alive = WaitForSingleObject(process.0, 0) == WAIT_TIMEOUT;
                TerminateProcess(process.0, 1);
                alive
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_filho_recebe_o_ambiente_de_antes_menos_o_que_quem_chama_define() {
        let vars = vec![
            (OsString::from("AV_TESTE_SUMIU"), None),
            (OsString::from("AV_TESTE_VOLTA"), Some(OsString::from("wayland"))),
            (OsString::from("AV_TESTE_PROPRIO"), None),
        ];
        let mut cmd = Command::new("true");
        cmd.env("AV_TESTE_PROPRIO", "do chamador");
        apply_restored(&mut cmd, &vars);
        let envs: Vec<_> = cmd.as_std().get_envs().map(|(k, v)| (k.to_owned(), v.map(ToOwned::to_owned))).collect();
        assert!(envs.contains(&(OsString::from("AV_TESTE_SUMIU"), None)));
        assert!(envs.contains(&(OsString::from("AV_TESTE_VOLTA"), Some(OsString::from("wayland")))));
        assert!(envs.contains(&(OsString::from("AV_TESTE_PROPRIO"), Some(OsString::from("do chamador")))));
    }

    async fn all_lines(input: &[u8], max: usize) -> Vec<Line> {
        // Leitor de 7 em 7 bytes: as linhas atravessam as leituras.
        let mut lines = CappedLines { reader: BufReader::with_capacity(7, input), max, buf: Vec::new(), dropped: 0 };
        let mut out = Vec::new();
        while let Some(line) = lines.next_line().await.unwrap() {
            out.push(line);
        }
        out
    }

    #[tokio::test]
    async fn linhas_com_teto_descartam_so_a_que_passa_do_limite() {
        let text = |s: &str| Line::Text(s.to_owned());
        let lines = all_lines(b"curta\r\n\numa linha comprida demais para caber\nfim sem quebra", 20).await;
        assert_eq!(lines, vec![text("curta"), text(""), Line::TooLong(36), text("fim sem quebra")]);
        // Bytes que não são UTF-8 não derrubam a leitura.
        assert_eq!(all_lines(b"ol\xff\n", 20).await, vec![text("ol\u{fffd}")]);
        assert_eq!(all_lines(b"", 20).await, vec![]);
        // Passou do teto e a saída acabou sem quebra de linha.
        assert_eq!(all_lines(&[b'x'; 50], 20).await, vec![Line::TooLong(50)]);
    }

    /// O processo do grupo cujo argv tem `marca` ainda existe? Só vê processos do mesmo usuário.
    #[cfg(unix)]
    fn alive(marca: &str) -> bool {
        let out = std::process::Command::new("ps").args(["-A", "-o", "args="]).output().expect("ps");
        String::from_utf8_lossy(&out.stdout).lines().any(|l| l.contains(marca) && !l.contains("ps -A"))
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn sobra_de_uma_queda_so_e_encerrada_se_ainda_for_o_mesmo_processo() {
        let sleeper = || spawn(tokio::process::Command::new("sleep").arg("300").kill_on_drop(true)).unwrap();
        let (mut left, reused) = (sleeper(), sleeper());
        let (left_pid, reused_pid) = (left.id().unwrap(), reused.id().unwrap());
        let born = birth(left_pid).unwrap();
        assert_eq!(birth(left_pid).as_ref(), Some(&born), "não muda enquanto ele vive");
        assert_eq!(birth(u32::MAX), None);
        // O segundo ficou com o número de uma CLI anotada que já saiu, e o terceiro número não é de ninguém.
        let known = [(left_pid, born.clone()), (reused_pid, format!("0{born}")), (u32::MAX, born)];
        // Quem recolhe a que sobrou é o sistema; aqui ela é filha do teste.
        let (stopped, _) = tokio::join!(stop_leftovers(&known, Duration::from_secs(5)), left.wait());
        assert_eq!(stopped, 1);
        assert!(!left.tree().alive());
        assert!(reused.tree().alive(), "o processo que não é dela segue rodando");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn encerrar_pelo_grupo_alcanca_o_neto_em_segundo_plano() {
        // Um número de segundos único para achar o neto pelo `ps`.
        let marca = format!("3{}", std::process::id());
        let mut child = spawn(tokio::process::Command::new("/bin/sh").args(["-c", &format!("sleep {marca} & wait")]).kill_on_drop(true))
            .unwrap();
        let ate = std::time::Instant::now() + Duration::from_secs(5);
        while !alive(&format!("sleep {marca}")) {
            assert!(std::time::Instant::now() < ate, "o neto não subiu");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        child.terminate(Duration::from_secs(5)).await;
        assert!(child.try_wait().unwrap().is_some(), "o filho foi recolhido");
        let ate = std::time::Instant::now() + Duration::from_secs(5);
        while alive(&format!("sleep {marca}")) {
            assert!(std::time::Instant::now() < ate, "o neto sobreviveu ao encerramento do grupo");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!child.tree().alive());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn quem_vive_mais_que_o_pai_so_herda_a_entrada_e_as_saidas() {
        // Sem `CLOEXEC`, como os sockets que o CEF deixa para os filhos.
        let open = unsafe { libc::dup(1) };
        let seen = |alone: bool| {
            let mut cmd = std::process::Command::new("sh");
            cmd.args(["-c", &format!("[ -e /proc/self/fd/{open} ] && echo herdou || echo limpo")]);
            if alone {
                inherit_only_stdio(&mut cmd);
            }
            String::from_utf8(cmd.output().unwrap().stdout).unwrap()
        };
        assert_eq!((seen(false).trim(), seen(true).trim()), ("herdou", "limpo"));
        unsafe { libc::close(open) };
    }

    /// O papel de quem abre o processo solto, num processo à parte ([`o_processo_solto_sobrevive_ao_job_e_nao_segura_a_saida`]).
    #[cfg(windows)]
    const DETACHER: &str = "AV_TESTE_ABRE_SOLTO";

    #[cfg(windows)]
    #[test]
    fn o_processo_solto_sobrevive_ao_job_e_nao_segura_a_saida() {
        use std::io::Read;
        use std::os::windows::process::CommandExt;

        if let Ok(dir) = std::env::var(DETACHER) {
            let mut cmd = std::process::Command::new(which::which("ping").unwrap());
            cmd.args(["-n", "60", "127.0.0.1"]);
            let stderr = std::fs::File::create(std::path::Path::new(&dir).join("stderr")).unwrap();
            let opened = spawn_detached(&cmd, &stderr).unwrap();
            std::fs::write(std::path::Path::new(&dir).join("pid"), opened.id().to_string()).unwrap();
            return;
        }
        let dir = std::env::temp_dir().join(format!("av-solto-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        const CREATE_SUSPENDED: u32 = 0x4;
        let mut opener = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "process::tests::o_processo_solto_sobrevive_ao_job_e_nao_segura_a_saida"])
            .env(DETACHER, &dir)
            .stdout(std::process::Stdio::piped())
            .creation_flags(CREATE_SUSPENDED)
            .spawn()
            .unwrap();
        // O mesmo job da sessão do OpenSSH: morre com ela, e deixa sair.
        let session = win::tests::session_job(&opener);
        let mut out = opener.stdout.take().unwrap();
        let (done, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = out.read_to_string(&mut text);
            let _ = done.send(text);
        });
        assert!(opener.wait().unwrap().success());
        let pid: u32 = std::fs::read_to_string(dir.join("pid")).unwrap().parse().unwrap();
        let released = ended.recv_timeout(Duration::from_secs(10));
        drop(session);
        std::thread::sleep(Duration::from_millis(500));
        let survived = win::tests::kill(pid);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(released.is_ok(), "o processo solto segurou a saída de quem o abriu");
        assert!(survived, "o processo solto morreu com o job da sessão");
    }

    #[cfg(windows)]
    #[test]
    fn a_linha_de_comando_volta_nos_mesmos_argumentos() {
        let line = |parts: &[&str]| {
            let line = win::command_line(parts.iter().map(std::ffi::OsStr::new)).unwrap();
            String::from_utf16(&line[..line.len() - 1]).unwrap()
        };
        assert_eq!(line(&[r"C:\Meus Programas\av.exe", "daemon"]), r#""C:\Meus Programas\av.exe" "daemon""#);
        assert_eq!(line(&["", r"C:\pasta\", r#"diz "oi" \"fim"#]), r#""" "C:\pasta\\" "diz \"oi\" \\\"fim""#);
        assert!(win::command_line([std::ffi::OsStr::new("a\0b")].into_iter()).is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn quem_ignora_sigterm_leva_sigkill_depois_do_prazo() {
        let mut child = tokio::process::Command::new("/bin/sh")
            .args(["-c", "trap '' TERM; echo pronto; while :; do sleep 1; done"])
            .process_group(0)
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        // Espera o `trap` valer antes de mandar o sinal.
        let mut out = CappedLines::new(child.stdout.take().unwrap(), 64);
        assert_eq!(out.next_line().await.unwrap(), Some(Line::Text("pronto".into())));
        let inicio = std::time::Instant::now();
        terminate(&mut child, Duration::from_millis(300)).await;
        let status = child.wait().await.unwrap();
        assert!(!status.success());
        assert!(inicio.elapsed() >= Duration::from_millis(300));
    }
}
