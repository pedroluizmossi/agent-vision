//! O programa que um plugin oficial deixa aberto (`process/start`, em [`super::local`]): o navegador do plugin Navegador.
//!
//! - **Só com `av_official_plugins::Official::runs_process`**, um por plugin. Um plugin de fora é recusado: isto sai do sandbox.
//! - **O programa acaba com a sessão do plugin** ([`Programs::close`]), inclusive com um pedido no meio: fora de uma sessão nada abre.
//! - Abre e encerra por [`av_core::process`], que alcança a árvore inteira.

use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use av_core::process::Spawned;
use futures_util::FutureExt;

/// Para o programa gravar o que tem e sair sozinho.
const GRACE: Duration = Duration::from_secs(3);

/// As sessões abertas, com o programa de cada uma.
#[derive(Default)]
pub(crate) struct Programs(Mutex<HashMap<String, Option<Spawned>>>);

impl Programs {
    /// A sessão do plugin começou.
    pub(crate) fn open(&self, plugin: &str) {
        self.0.lock().unwrap().entry(plugin.to_owned()).or_default();
    }

    /// Abre o programa no lugar do anterior.
    pub(crate) async fn start(&self, plugin: &str, program: &Path, args: &[String]) -> Result<u32, String> {
        if !program.is_absolute() {
            return Err("o programa precisa de um caminho absoluto".into());
        }
        self.stop(plugin).await;
        let mut command = tokio::process::Command::new(program);
        command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
        // Com a trava: o fim da sessão não passa entre a conferência e o registro.
        let mut open = self.0.lock().unwrap();
        let slot = open.get_mut(plugin).ok_or("o plugin está encerrando")?;
        let child = av_core::process::spawn(&mut command)
            .map_err(|e| format!("não deu para abrir {}: {}", program.display(), av_core::process::spawn_error(program, &e)))?;
        let pid = child.id().unwrap_or_default();
        *slot = Some(child);
        Ok(pid)
    }

    pub(crate) fn running(&self, plugin: &str) -> bool {
        let mut open = self.0.lock().unwrap();
        // `exited` não recolhe o filho: o grupo dele ainda pode ser encerrado.
        open.get_mut(plugin).and_then(Option::as_mut).is_some_and(|child| child.exited().now_or_never().is_none())
    }

    pub(crate) async fn stop(&self, plugin: &str) {
        let child = self.0.lock().unwrap().get_mut(plugin).and_then(Option::take);
        if let Some(mut child) = child {
            child.terminate(GRACE).await;
        }
    }

    /// A sessão acabou: encerra o programa, e nada mais abre até a próxima.
    pub(crate) async fn close(&self, plugin: &str) {
        let child = self.0.lock().unwrap().remove(plugin).flatten();
        if let Some(mut child) = child {
            child.terminate(GRACE).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn o_programa_so_existe_dentro_da_sessao_e_acaba_com_ela() {
        let dir = tempfile::tempdir().unwrap();
        let program = av_fake_cli::sh(&dir.path().join("programa"), "[ \"$1\" = sai ] && exit 0\nwhile :; do sleep 0.1; date +%s%N > \"$1\"; done");
        let beat = dir.path().join("vivo");
        let args = [beat.to_string_lossy().replace('\\', "/")];
        let programs = Programs::default();
        assert!(programs.start("a", &program, &args).await.is_err(), "sem sessão");
        programs.open("a");
        assert!(programs.start("a", Path::new("relativo"), &args).await.is_err());
        programs.start("a", &program, &args).await.unwrap();
        assert!(programs.running("a") && !programs.running("b"));
        for _ in 0..200 {
            if beat.exists() { break; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(beat.exists(), "o programa rodou");
        programs.close("a").await;
        assert!(!programs.running("a"));
        std::fs::remove_file(&beat).unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(!beat.exists(), "o programa continuou vivo depois da sessão");
        assert!(programs.start("a", &program, &args).await.is_err(), "um pedido atrasado não abre nada");

        programs.open("a");
        programs.start("a", &program, &["sai".into()]).await.unwrap();
        for _ in 0..200 {
            if !programs.running("a") { return; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("o programa que saiu sozinho ainda aparece rodando");
    }
}
