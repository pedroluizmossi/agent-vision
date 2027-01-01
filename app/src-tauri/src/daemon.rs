//! O daemon do app (ADR 0112): um processo próprio, que segue trabalhando com a janela fechada.
//!
//! - **Com um daemon já no ar, o app só se conecta**: um `av daemon`, ou o que ficou de uma janela anterior.
//! - **É o mesmo executável, sem janela** (`agent-vision-app daemon`, [`run`]): sempre da versão do app que o abriu, sem outro arquivo para
//!   instalar, assinar e atualizar. No AppImage ele roda da montagem do app, que fica de pé enquanto alguém a usa.
//! - **No Linux quem o segura é o systemd do usuário** ([`launch::supervised`]): ele fica fora do cgroup do app e volta depois de uma queda.
//!   Sem systemd, e no Windows, é um processo solto, e a UI o abre de novo se ele cair ([`daemon_start`]).
//! - **Fechar o app não o encerra.** Parar tudo e trocar de versão são pedidos da UI, por `POST /api/shutdown`.
//! - **O embutido é a reserva** ([`embed`]): roda dentro do app e termina com ele. Entra quando o processo próprio não abre, ou com
//!   `AV_EMBEDDED_DAEMON=1`, que o `pnpm tauri` define: em desenvolvimento a janela nova falaria com o daemon do código antigo, e o
//!   empacotador do AppImage, que abre o app por uns segundos, deixaria um para trás.

use std::net::TcpStream;
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use av_daemon::{StartedBy, launch};
use tokio::sync::watch;

use crate::startup;

/// O argumento que faz o executável do app rodar só o daemon.
const MODE: &str = "daemon";
/// O daemon é o embutido, que termina junto com o app.
static EMBEDDED: AtomicBool = AtomicBool::new(false);
/// O processo solto que este app abriu, para a memória dele não contar como do app. `0`: nenhum.
static SPAWNED: AtomicU32 = AtomicU32::new(0);
/// O app já sabe que daemon usa.
static SETTLED: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::Sender::new(false));
/// Uma abertura de cada vez.
static OPENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Folga, além de `AV_SERVICE_STOP_SECS`, para o daemon terminar. Cobre o prazo das CLIs das tarefas (5 s) e o das conexões
/// abertas (2 s) no `serve`.
const SHUTDOWN_EXTRA: Duration = Duration::from_secs(8);
/// Quanto o app espera o daemon que abriu, enquanto ele estiver de pé: na primeira subida de uma versão ele copia o banco antes de atender,
/// e um banco grande num disco lento leva bem mais que o prazo da CLI.
const OPEN_WAIT: Duration = Duration::from_secs(5 * 60);

/// Este processo é o daemon, e não o app.
pub fn requested() -> bool {
    std::env::args_os().nth(1).is_some_and(|arg| arg == MODE)
}

/// O processo do daemon: nada de Tauri, CEF nem display.
pub fn run() -> ExitCode {
    av_daemon::limit_allocator();
    av_daemon::logging::init(av_daemon::logging::DAEMON);
    match serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("o daemon parou com erro: {e:#}");
            // O formato que o `launch` procura no stderr.
            eprintln!("erro: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn serve() -> anyhow::Result<()> {
    let config = av_daemon::Config { started_by: StartedBy::App, ..av_daemon::Config::from_env()? };
    let runtime = tokio::runtime::Runtime::new()?;
    // Numa task: o futuro do `serve` não cabe na pilha da thread principal do Windows (1 MiB; ver `crates/cli/build.rs`).
    let served = runtime.block_on(async { tokio::spawn(av_daemon::serve(config, launch::stop_signal())).await });
    runtime.shutdown_timeout(Duration::from_secs(2));
    served?
}

/// Lê a configuração do daemon e o token mestre. Fica fora do `setup`, onde um erro vira um panic do Tauri com o CEF
/// já no ar.
pub fn config() -> anyhow::Result<av_daemon::Config> {
    let mut config = av_daemon::Config::from_env()?;
    // Síncrono, antes de abrir o daemon: ele e a UI usam o mesmo token, sem corrida com o `serve` criando o arquivo. Com um daemon
    // já rodando, é o arquivo que ele criou.
    config.token = av_daemon::token::load_or_create(&config.db_path)?;
    config.started_by = StartedBy::App;
    Ok(config)
}

/// Usa o daemon que já está no ar ou abre um, sem segurar a janela.
pub fn start(config: av_daemon::Config) {
    tauri::async_runtime::spawn(async move {
        let _ = open_or_embed(&config).await;
        SETTLED.send_replace(true);
    });
}

fn wants_embedded() -> bool {
    std::env::var("AV_EMBEDDED_DAEMON").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

fn on_air(config: &av_daemon::Config) -> bool {
    TcpStream::connect_timeout(&config.addr, Duration::from_millis(300)).is_ok()
}

/// Abre o daemon num processo próprio ou, se ele não abre, dentro do app. O erro é o do que segue sem responder.
async fn open_or_embed(config: &av_daemon::Config) -> Result<(), String> {
    let _one = OPENING.lock().await;
    // Fechou parando tudo e abriu de novo em seguida: o anterior ainda está encerrando as tarefas.
    launch::until_stopped(&config.addr.to_string(), stop_wait(config)).await;
    if on_air(config) {
        tracing::info!(addr = %config.addr, "usando daemon existente");
        return Ok(());
    }
    if wants_embedded() {
        embed(config.clone());
        return Ok(());
    }
    match open(config).await {
        Ok(()) => Ok(()),
        // Abrir outro esbarraria na porta e no banco deste, que ainda está subindo.
        Err(e @ launch::StartError::Slow) => {
            tracing::warn!("{e}");
            Err(e.to_string())
        }
        Err(e) if e.db_busy() => {
            let reason = e.to_string();
            startup::daemon_failed(&e.into());
            Err(reason)
        }
        Err(e) => {
            tracing::warn!("o daemon não abriu num processo próprio, e vai dentro do app: {e}");
            embed(config.clone());
            Ok(())
        }
    }
}

async fn open(config: &av_daemon::Config) -> Result<(), launch::StartError> {
    let stderr = launch::Stderr::open().map_err(anyhow::Error::from)?;
    launch::start(&config.addr.to_string(), &stderr, OPEN_WAIT, || {
        let mut cmd = Command::new(std::env::current_exe()?);
        cmd.arg(MODE);
        // O que o app mudou só para a janela dele (`set_linux_app_id`).
        for (key, value) in av_core::process::restored_env() {
            match value {
                Some(value) => cmd.env(key, value),
                None => cmd.env_remove(key),
            };
        }
        #[cfg(target_os = "linux")]
        if av_core::systemd::available() {
            match launch::supervised(&cmd, &unit(config.addr.port()), stop_wait(config), &stderr) {
                Ok(opened) => return Ok(opened),
                Err(e) => tracing::warn!("o systemd não abriu o daemon, e ele vai solto: {e}"),
            }
        }
        let opened = launch::detached(&mut cmd, &stderr)?;
        SPAWNED.store(opened.pid().unwrap_or(0), Ordering::Relaxed);
        Ok(opened)
    })
    .await
}

/// O nome diz a porta quando não é a padrão: uma instância de desenvolvimento não disputa a unidade com a de uso.
#[cfg(target_os = "linux")]
fn unit(port: u16) -> String {
    let default = av_daemon::DEFAULT_ADDR.rsplit(':').next();
    if default == Some(port.to_string().as_str()) { "agent-vision-daemon".into() } else { format!("agent-vision-daemon-{port}") }
}

fn stop_wait(config: &av_daemon::Config) -> Duration {
    Duration::from_secs(config.service_stop_secs) + SHUTDOWN_EXTRA
}

/// O processo solto que este app abriu ([`SPAWNED`]).
pub fn spawned() -> Option<u32> {
    Some(SPAWNED.load(Ordering::Relaxed)).filter(|pid| *pid != 0)
}

pub fn embedded() -> bool {
    EMBEDDED.load(Ordering::Relaxed)
}

/// Token mestre da API do daemon, lido (ou criado) antes de ele subir, e o resto da configuração, para abri-lo de novo.
pub struct Daemon(pub av_daemon::Config);

/// A UI pede o token para falar com o daemon (cabeçalho `Authorization` e subprotocolo dos
/// WebSockets). Só a janela do app chama comandos do Tauri.
#[tauri::command]
pub fn daemon_token(daemon: tauri::State<'_, Daemon>) -> String {
    daemon.0.token.clone()
}

/// A UI pergunta se o daemon é o embutido: as tarefas dele param quando o app fecha, e a UI avisa antes da hora de fechar. Só responde
/// quando o daemon atende ou o app desistiu de abri-lo, e a página espera isto para conectar. Dali em diante, só muda depois de um
/// [`daemon_start`] ou de o embutido falhar ao subir.
#[tauri::command]
pub async fn daemon_embedded() -> bool {
    let _ = SETTLED.subscribe().wait_for(|settled| *settled).await;
    embedded()
}

/// O daemon ainda copia o banco antes de atender (troca de versão): a UI diz o que está esperando.
#[tauri::command(async)]
pub fn daemon_preparing(daemon: tauri::State<'_, Daemon>) -> bool {
    av_core::store::copying(&daemon.0.db_path)
}

/// Abre o daemon de novo: ele caiu, ou a UI o encerrou para trocar de versão. Com um no ar, não faz nada. Devolve se ficou o embutido.
#[tauri::command]
pub async fn daemon_start(daemon: tauri::State<'_, Daemon>) -> Result<bool, String> {
    open_or_embed(&daemon.0).await?;
    Ok(embedded())
}

/// O daemon embutido: o `serve` no próprio processo, o sinal de desligar e o aviso de que ele terminou.
struct OwnDaemon {
    stop: tokio::sync::oneshot::Sender<()>,
    done: std::sync::mpsc::Receiver<()>,
    wait: Duration,
}

impl OwnDaemon {
    /// Desliga o daemon embutido pelo caminho normal do `serve`, que para os serviços e as CLIs
    /// das tarefas pela árvore de processos (no Unix, o grupo: `SIGTERM`, `SIGKILL` depois do prazo; no
    /// Windows, o Job Object). Sem isso, os processos dos serviços ficariam órfãos. Espera no máximo o
    /// prazo de parada mais uma folga: um cliente que segura uma conexão aberta não pode prender o
    /// fechamento.
    fn stop(self) {
        let OwnDaemon { stop, done, wait } = self;
        // O `serve` já terminou (falhou ao subir): não há o que parar.
        if stop.send(()).is_err() {
            return;
        }
        tracing::info!("parando o daemon embutido e os serviços");
        if done.recv_timeout(wait).is_err() {
            tracing::warn!("o daemon embutido não terminou em {wait:?}; fechando assim mesmo");
        }
    }
}

static OWN_DAEMON: Mutex<Option<OwnDaemon>> = Mutex::new(None);

pub fn stop_embedded() {
    if let Some(daemon) = OWN_DAEMON.lock().unwrap_or_else(|e| e.into_inner()).take() {
        daemon.stop();
    }
}

fn embed(mut config: av_daemon::Config) {
    EMBEDDED.store(true, Ordering::Relaxed);
    // Quem desliga o embutido é o app: `av daemon stop` deixaria a janela sem daemon.
    config.api_shutdown = false;
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let (finished, done) = std::sync::mpsc::channel();
    let wait = stop_wait(&config);
    *OWN_DAEMON.lock().unwrap_or_else(|e| e.into_inner()) = Some(OwnDaemon { stop, done, wait });
    // Pilha: como no [`serve`], numa task, nunca na thread principal.
    tauri::async_runtime::spawn(async move {
        // Só desliga com o sinal; o `Sender` fica guardado até a saída do app.
        let shutdown = async move {
            if stopped.await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        if let Err(e) = av_daemon::serve(config, shutdown).await {
            // Não há daemon neste processo: o que um `daemon_start` abrir depois não pode continuar contando como embutido.
            EMBEDDED.store(false, Ordering::Relaxed);
            startup::daemon_failed(&e);
        }
        let _ = finished.send(());
    });
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn stop_daemon_embutido_envia_sinal_e_aguarda_termino() {
        let (stop, mut stopped) = tokio::sync::oneshot::channel();
        let (finished, done) = std::sync::mpsc::channel();
        let daemon = OwnDaemon { stop, done, wait: Duration::from_secs(1) };

        let handle = std::thread::spawn(move || daemon.stop());
        // Aguarda o sinal de desligar chegar e sinaliza término limpo.
        while stopped.try_recv().is_err() {
            std::thread::sleep(Duration::from_millis(5));
        }
        finished.send(()).unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn stop_daemon_embutido_nao_trava_quando_ja_encerrou_ou_da_timeout() {
        // Caso 1: `serve` já terminou (receiver descartado) — retorna imediatamente.
        let (stop, stopped) = tokio::sync::oneshot::channel();
        drop(stopped);
        let (_finished, done) = std::sync::mpsc::channel();
        let start = Instant::now();
        OwnDaemon { stop, done, wait: Duration::from_secs(5) }.stop();
        assert!(start.elapsed() < Duration::from_secs(1));

        // Caso 2: `serve` recebe o sinal mas não termina dentro do prazo — respeita o timeout.
        let (stop, _stopped) = tokio::sync::oneshot::channel();
        let (_finished, done) = std::sync::mpsc::channel();
        let start = Instant::now();
        OwnDaemon { stop, done, wait: Duration::from_millis(50) }.stop();
        assert!(start.elapsed() >= Duration::from_millis(40));
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_unidade_so_diz_a_porta_que_nao_e_a_padrao() {
        assert_eq!(unit(7317), "agent-vision-daemon");
        assert_eq!(unit(7400), "agent-vision-daemon-7400");
    }
}
