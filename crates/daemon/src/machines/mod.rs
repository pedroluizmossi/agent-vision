//! Outras máquinas: a ligação entre o daemon **central** (o do usuário, com o app) e as **máquinas**, que rodam o mesmo `av` (ADR 0125).
//! Um daemon pode ser os dois. As tarefas que o central pede estão em [`remote`]; o que a máquina responde, em [`serve`]; e o contrato, em
//! [`av_core::remote`] (ADR 0126). Os commits dos passos de workflow vão e voltam por [`code`] (ADR 0128).
//!
//! # Regras
//!
//! - **Quem liga é a máquina**, e ela não abre porta. No central, a porta é outra ([`central`]), só com TLS e só com `/machines/v1/*`. Sem
//!   `AV_MACHINES_ADDR` nada escuta e nenhum certificado nasce.
//! - **As duas portas não se misturam.** O roteador daqui não conhece o token mestre, e o da API local não conhece o token de uma máquina.
//! - **O certificado é conferido pela impressão que veio no convite** ([`tls`]), antes de qualquer byte nosso sair. Não há autoridade
//!   certificadora, "confiar na primeira vez" nem opção de ignorar.
//! - **Segredos** (código do convite, token, chave do certificado) são [`crate::vault::Secret`] em memória e ficam no chaveiro
//!   ([`secrets`]). Nunca vão para log, argv, evento, mensagem de erro ou `Debug`. Do código e do token, o central só tem o SHA-256.
//! - **O convite vale uma vez, por 10 minutos.** Errado, vencido ou usado dão a mesma resposta, e os códigos errados de cada endereço têm limite.
//! - **Remover a máquina vale na hora**: a linha sai do banco e a ligação aberta cai. Quem entra confere de novo o token *depois* de se
//!   registrar, para a remoção feita no meio não escapar.
//! - **Uma ligação por máquina**: a nova substitui a anterior.
//! - **Tudo o que vem do outro lado tem teto**: conexões, prazo, corpo, mensagem, e os textos que a máquina diz de si ([`tidy`]).
//! - **Perder a ligação não é falha** e não muda nada das tarefas. A máquina tenta de novo; só para de insistir quando um convite novo é o
//!   único remédio ([`av_core::machines::Stopped`]).
//! - **A resposta de uma máquina é dela**: o que entra no banco do central fica à parte das tarefas daqui, e só enquanto a entrada e a geração
//!   forem as da ligação que a trouxe (`av_core::store`, `remote_tasks`).
//! - A identidade e a geração (reinício, backup restaurado, pasta copiada) são regra do core, `av_core::machines`.

mod central;
mod code;
mod invite;
mod joined;
mod protocol;
mod remote;
mod secrets;
mod serve;
#[cfg(test)]
mod tests;
mod tls;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use av_core::machines::{Continuity, Host, Identity, Machine, SecretPlace, Stopped};
use av_core::{Manager, ManagerError};
use chrono::{DateTime, Utc};
use serde::Serialize;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::routes::blocking;
use crate::vault::Vault;

pub(crate) use central::AskError;
pub(crate) use invite::InviteError;
pub(crate) use joined::JoinError;
pub(crate) use remote::RemoteError;

/// Os tempos da ligação e o computador que este daemon acredita ser. Só os testes mudam.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct Tuning {
    /// De quanto em quanto tempo cada lado manda um ping.
    pub ping: Duration,
    /// Silêncio do outro lado até dar a ligação como perdida.
    pub lost: Duration,
    /// Espera antes de ligar de novo: dobra entre os dois, com variação.
    pub retry_min: Duration,
    pub retry_max: Duration,
    /// Espera depois de uma falha do chaveiro: insistir abre o pedido de senha de novo.
    pub retry_secret: Duration,
    /// De quanto em quanto tempo o central consulta as tarefas de uma máquina que não avisou nada.
    pub poll: Duration,
    /// `None`: o do sistema.
    pub host: Option<Host>,
    /// Quem decide as trocas de commits.
    pub(crate) desk: code::DeskChoice,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            ping: Duration::from_secs(15),
            lost: Duration::from_secs(45),
            retry_min: Duration::from_secs(1),
            retry_max: Duration::from_secs(30),
            retry_secret: Duration::from_secs(5 * 60),
            poll: Duration::from_secs(30),
            host: None,
            desk: Default::default(),
        }
    }
}

/// Prazo de cada passo da conexão e de cada envio.
const STEP: Duration = Duration::from_secs(10);
/// Quanto a parada espera as ligações se despedirem.
const GOODBYE: Duration = Duration::from_secs(1);

pub(crate) struct Machines {
    manager: Manager,
    db: PathBuf,
    tuning: Tuning,
    secrets: secrets::Secrets,
    started: Instant,
    central: central::Central,
    joined: joined::Joined,
    /// O teto da cópia das conversas, em bytes (`AV_REMOTE_CACHE_MB`).
    cache_limit: Option<u64>,
    /// As trocas de commits que podem continuar.
    code: code::Transfers,
    /// Um aviso de tarefa remota de cada vez.
    announcing: std::sync::Mutex<()>,
    stop: CancellationToken,
    /// Cada tarefa de fundo leva um clone: a parada espera o último sumir.
    alive: std::sync::Mutex<Option<tokio::sync::mpsc::Sender<()>>>,
    gone: tokio::sync::Mutex<tokio::sync::mpsc::Receiver<()>>,
}

impl Machines {
    pub(crate) fn new(manager: Manager, vault: Arc<Vault>, config: &crate::Config) -> Arc<Self> {
        let (alive, gone) = tokio::sync::mpsc::channel(1);
        // Sem banco em arquivo (testes), a pasta temporária do core.
        let data = config.db_path.parent().filter(|_| !config.db_path.as_os_str().is_empty());
        let dir = data.map_or_else(|| manager.code_transfers().0, |data| data.join("machine-code"));
        manager.set_code_transfers(dir, config.remote_code_mb);
        let this = Arc::new(Self {
            manager,
            db: config.db_path.clone(),
            tuning: config.machines_tuning.clone(),
            secrets: secrets::Secrets::new(vault, &config.db_path),
            started: Instant::now(),
            central: central::Central::new(config.machines_addr),
            joined: joined::Joined::default(),
            cache_limit: (config.remote_cache_mb > 0).then(|| config.remote_cache_mb.saturating_mul(1024 * 1024)),
            code: Default::default(),
            announcing: std::sync::Mutex::default(),
            stop: CancellationToken::new(),
            alive: std::sync::Mutex::new(Some(alive)),
            gone: tokio::sync::Mutex::new(gone),
        });
        // Fraca: o `Manager` guarda a porta, e as máquinas guardam o `Manager`.
        let weak = Arc::downgrade(&this);
        this.manager.set_remote_news(Arc::new(move |ids| {
            if let Some(this) = weak.upgrade() {
                this.workflow_asked(ids);
            }
        }));
        this
    }

    /// Confere a identidade e sobe o que estiver ligado. Chamado pelo `serve`, uma vez, antes de atender.
    pub(crate) async fn start(self: &Arc<Self>) {
        let (db, host) = (self.db.clone(), self.host());
        let found = blocking(&self.manager, move |m| {
            m.clear_code();
            let found = m.check_machine_identity(&db, &host)?;
            match found {
                Some((_, Continuity::Copied)) => {
                    m.forget_machines()?;
                    if let Some(mut central) = m.machine_central()? {
                        central.stopped = Some(Stopped::Copied);
                        m.set_machine_central(Some(&central))?;
                    }
                }
                // Um convite gasto depois do backup voltaria a valer.
                Some((_, Continuity::Restored)) => m.clear_machine_invites()?,
                _ => {}
            }
            Ok(found)
        })
        .await;
        let copied = match found {
            Ok(Some((_, Continuity::Copied))) => {
                tracing::warn!("máquinas: esta pasta de dados veio de outro lugar; ela ganhou uma identidade nova, e as ligações pedem um convite novo");
                true
            }
            Ok(Some((_, Continuity::Restored))) => {
                tracing::warn!("máquinas: o banco foi restaurado de um backup; confira em `av machine list` se voltou alguma máquina já removida");
                false
            }
            Ok(_) => false,
            Err(e) => {
                // Sem saber quem é, ligar arrisca dois daemons com o mesmo nome.
                tracing::error!("máquinas: não deu para conferir a identidade deste daemon, e as ligações ficam desligadas: {e:#}");
                self.central.failed("não deu para conferir a identidade deste daemon (veja `av daemon logs`)");
                self.joined.failed("não deu para conferir a identidade deste daemon (veja `av daemon logs`)");
                return;
            }
        };
        // Antes de atender, para não apagar o que um `join` acabou de gravar. O prazo é do chaveiro que pede senha.
        if copied {
            let _ = tokio::time::timeout(STEP, self.secrets.clear()).await;
        }
        self.sweep_code();
        let this = self.clone();
        self.spawn(async move {
            this.clone().spawn_central();
            this.trim_copies().await;
            this.resume_joined().await;
        });
    }

    /// Fecha as ligações. Depois daqui nada novo sobe.
    pub(crate) async fn shutdown(&self) {
        self.stop.cancel();
        self.alive.lock().unwrap_or_else(|p| p.into_inner()).take();
        let _ = tokio::time::timeout(GOODBYE, async { self.gone.lock().await.recv().await }).await;
    }

    /// A última gravação desta execução.
    pub(crate) async fn seal(&self) {
        let db = self.db.clone();
        if let Err(e) = blocking(&self.manager, move |m| m.seal_machine_identity(&db)).await {
            tracing::warn!("máquinas: a marca do banco não trocou na parada: {e:#}");
        }
    }

    /// Roda `work` até ele acabar ou o daemon parar. Com a parada, `work` é quem se despede, por `self.stop`.
    fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) -> Option<tokio::task::JoinHandle<()>> {
        let alive = self.alive.lock().unwrap_or_else(|p| p.into_inner()).clone()?;
        Some(tokio::spawn(async move {
            work.await;
            drop(alive);
        }))
    }

    fn host(&self) -> Host {
        self.tuning.host.clone().unwrap_or_else(Host::current)
    }

    async fn identity(&self) -> Result<Identity, ManagerError> {
        let (db, host) = (self.db.clone(), self.host());
        blocking(&self.manager, move |m| m.machine_identity(&db, &host)).await
    }

    /// O retrato de `GET /api/machines`. Não cria identidade.
    pub(crate) async fn overview(&self) -> Result<Overview, ManagerError> {
        let (db, host) = (self.db.clone(), self.host());
        let (machines, central, certificate, known) = blocking(&self.manager, move |m| {
            let (machines, central, certificate) = (m.machines()?, m.machine_central()?, m.machines_certificate()?);
            let used = central.is_some() || certificate.is_some();
            let known = if used { Some(m.machine_identity(&db, &host)?) } else { None };
            Ok((machines, central, certificate, known))
        })
        .await?;
        let machines = machines.into_iter().map(|machine| {
            let connected_since = self.central.connected_since(machine.id);
            MachineView { connected: connected_since.is_some(), connected_since, machine }
        });
        Ok(Overview {
            identity: known,
            name: host_name(),
            listener: self.central.listener(certificate.map(|c| c.key)),
            machines: machines.collect(),
            central: central.map(|central| self.joined.view(central)),
        })
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct Overview {
    /// `null` enquanto este daemon nunca usou máquinas.
    identity: Option<Identity>,
    name: String,
    listener: central::ListenerView,
    machines: Vec<MachineView>,
    pub(crate) central: Option<joined::CentralView>,
}

#[derive(Debug, Serialize)]
struct MachineView {
    #[serde(flatten)]
    machine: Machine,
    connected: bool,
    connected_since: Option<DateTime<Utc>>,
}

/// Onde o segredo ficou, para quem lê: o arquivo merece um aviso.
fn storage_warning(place: SecretPlace) -> Option<&'static str> {
    (place == SecretPlace::File).then_some("o segredo foi guardado numa sessão sem chaveiro, e está num arquivo ao lado do banco, que só o seu usuário lê")
}

/// SHA-256 em hexadecimal.
fn hash(text: &str) -> String {
    crate::routes::tokens::hash(text)
}

/// Um texto que veio do outro lado, para guardar e mostrar num terminal: sem controle (inclusive os que invertem a direção) e com teto.
fn tidy(text: &str, max: usize) -> String {
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    text.chars().filter(|c| !hidden(*c)).take(max).collect::<String>().trim().to_owned()
}

const MAX_NAME: usize = 64;

/// O nome do computador.
fn host_name() -> String {
    #[cfg(unix)]
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").ok();
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok();
    Some(tidy(&name.unwrap_or_default(), MAX_NAME)).filter(|name| !name.is_empty()).unwrap_or_else(|| "sem nome".into())
}

fn os_name() -> String {
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Um `Uuid` curto para o log.
fn short(id: Uuid) -> String {
    id.simple().to_string()[..8].to_owned()
}
