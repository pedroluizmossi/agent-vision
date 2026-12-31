//! As CLIs que sobrevivem a uma queda do daemon.
//!
//! O desligamento normal encerra tudo ([`Manager::shutdown`]). Numa queda (falta de memória, `kill -9`, o app que travou), no Linux as
//! CLIs das tarefas continuam trabalhando sem ninguém ouvindo. Continuar a tarefa sem encerrá-las poria duas na mesma sessão e na mesma
//! pasta, uma desfazendo o trabalho da outra.
//!
//! - **Toda CLI que trabalha na pasta de uma tarefa é anotada ao abrir** ([`Manager::note_process`]), por turno, na sessão viva ou na
//!   suíte de uma verificação.
//! - **A subida encerra as que ficaram antes de religar qualquer tarefa** ([`Manager::stop_leftovers`], chamado pelo `serve`), com o
//!   alcance e o prazo do desligamento.
//! - **Não dá para se ligar de novo a uma delas:** a entrada e a saída eram canais do daemon que caiu. O que continua é a sessão da CLI,
//!   que guarda o que ela fez até ali.

use uuid::Uuid;

use super::{Manager, SHUTDOWN_GRACE};
use crate::process::{self, Spawned};
use crate::store::off_runtime;

impl Manager {
    pub(super) fn note_process(&self, task: Uuid, child: &Spawned) {
        let Some((pid, birth)) = child.id().and_then(|pid| Some((pid, process::birth(pid)?))) else { return };
        if let Err(e) = off_runtime(|| self.inner.store.process_opened(pid, &birth, task)) {
            tracing::warn!(%task, "a CLI não foi anotada; uma queda do daemon a deixaria rodando: {e}");
        }
    }

    /// Encerra as CLIs que a execução anterior do daemon deixou. Devolve quantas havia.
    pub async fn stop_leftovers(&self) -> usize {
        let known = match off_runtime(|| self.inner.store.opened_processes()) {
            Ok(known) => known,
            Err(e) => {
                tracing::warn!("não deu para saber se sobrou alguma CLI da execução anterior: {e}");
                return 0;
            }
        };
        let stopped = process::stop_leftovers(&known, SHUTDOWN_GRACE).await;
        if let Err(e) = off_runtime(|| self.inner.store.forget_processes()) {
            tracing::warn!("as CLIs da execução anterior seguem anotadas: {e}");
        }
        stopped
    }
}
