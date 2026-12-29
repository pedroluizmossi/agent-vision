//! A CLI de um plugin oficial, aberta pelo daemon a pedido dele (`cli/run`, em [`super::local`]): saída com teto, prazo e a
//! árvore inteira encerrada no fim.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;

use crate::tool_sources::MAX_RESULT_BYTES;

pub(crate) struct Output {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Tentativas do `spawn` quando o executável está "ocupado" (`ETXTBSY`).
const BUSY_RETRIES: u32 = 5;

/// `spawn` que tenta de novo, com espera curta e crescente, quando o executável está aberto para escrita
/// (`ETXTBSY`). Acontece logo depois de gravar o arquivo: um processo filho criado nesse instante por outra
/// thread herda o descritor de escrita até o próprio `exec` (a CLI acabou de ser atualizada, ou a CLI falsa
/// dos testes). Outro erro sai na hora.
async fn spawn_when_not_busy(command: &mut tokio::process::Command) -> std::io::Result<av_core::process::Spawned> {
    let mut attempt = 0;
    loop {
        match av_core::process::spawn(command) {
            Err(e) if text_busy(&e) && attempt < BUSY_RETRIES => {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(10 << attempt)).await;
            }
            result => return result,
        }
    }
}

#[cfg(unix)]
pub(crate) fn text_busy(e: &std::io::Error) -> bool {
    e.raw_os_error() == Some(libc::ETXTBSY)
}

/// `ETXTBSY` é do Unix: o filho que herda o descritor entre o `fork` e o `exec` não existe no Windows.
#[cfg(not(unix))]
pub(crate) fn text_busy(_: &std::io::Error) -> bool {
    false
}

/// Roda `program` com `args` em `cwd`. O erro é de abrir, de prazo ou de tamanho; a saída com falha vem em [`Output`].
pub(crate) async fn run(name: &str, program: &Path, cwd: &Path, args: &[String], limit: Duration) -> Result<Output, String> {
    let mut command = tokio::process::Command::new(program);
    command.args(args).current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    // Árvore própria (`av_core::process::spawn`): no prazo, o encerramento alcança também o que a CLI abriu.
    let mut child = spawn_when_not_busy(&mut command)
        .await
        .map_err(|e| format!("não deu para rodar o {name} ({}): {}", program.display(), av_core::process::spawn_error(program, &e)))?;
    // Um byte além do teto basta para saber que passou.
    let mut stdout = child.stdout.take().expect("stdout").take(MAX_RESULT_BYTES as u64 + 1);
    let mut stderr = child.stderr.take().expect("stderr").take(64 * 1024);
    let work = async {
        let mut err = Vec::new();
        // Dono do pipe: lido o byte além do teto, ele fecha e a CLI (que travaria escrevendo num pipe cheio,
        // sem fechar o stderr) sai. Senão passar do limite viraria sempre "não respondeu no prazo".
        let read_out = async move {
            let mut out = Vec::new();
            let read = stdout.read_to_end(&mut out).await;
            (read, out)
        };
        // O que passa do teto do stderr é lido e jogado fora: com o pipe cheio, a CLI travaria sem terminar a resposta.
        let read_err = async {
            let read = stderr.read_to_end(&mut err).await;
            let _ = tokio::io::copy(stderr.get_mut(), &mut tokio::io::sink()).await;
            read
        };
        let ((a, out), b) = tokio::join!(read_out, read_err);
        a.and(b).map_err(|e| format!("falha ao ler a saída do {name}: {e}"))?;
        let status = child.wait().await.map_err(|e| format!("falha ao esperar o {name}: {e}"))?;
        Ok::<_, String>((status, out, err))
    };
    let Ok(outcome) = tokio::time::timeout(limit, work).await else {
        child.terminate(Duration::from_secs(2)).await;
        return Err(format!("o {name} não respondeu em {} s", limit.as_secs()));
    };
    let (status, out, err) = outcome?;
    if out.len() > MAX_RESULT_BYTES {
        return Err(format!("o resultado do {name} passou do limite de {MAX_RESULT_BYTES} bytes"));
    }
    Ok(Output { ok: status.success(), stdout: String::from_utf8_lossy(&out).into_owned(), stderr: String::from_utf8_lossy(&err).into_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Só no Unix: o `ETXTBSY` (o filho que herda o descritor de escrita entre o `fork` e o `exec`) não existe no
    /// Windows.
    #[cfg(unix)]
    #[tokio::test]
    async fn spawn_tenta_de_novo_enquanto_o_executavel_esta_aberto_para_escrita() {
        let dir = tempfile::tempdir().unwrap();
        let script = av_fake_cli::sh(&dir.path().join("cli"), "exit 0");
        // Segura o arquivo aberto para escrita, como o processo filho que herdou o descritor, e solta em 30 ms.
        let writer = std::fs::OpenOptions::new().write(true).open(&script).unwrap();
        let mut command = tokio::process::Command::new(&script);
        command.arg("tools").stdout(Stdio::null()).stderr(Stdio::null());
        assert_eq!(command.spawn().unwrap_err().raw_os_error(), Some(libc::ETXTBSY));
        let release = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            drop(writer);
        });
        let status = spawn_when_not_busy(&mut command).await.unwrap().wait().await.unwrap();
        assert!(status.success());
        release.await.unwrap();
    }

    #[tokio::test]
    async fn a_saida_a_falha_e_o_prazo() {
        let dir = tempfile::tempdir().unwrap();
        let cli = av_fake_cli::sh(&dir.path().join("cli"), "case \"$1\" in lento) sleep 20;; falha) echo motivo >&2; exit 3;; verboso) head -c 300000 /dev/zero >&2;; esac\necho \"$1\"");
        let run = |arg: &str, limit: u64| {
            let (cli, dir, arg) = (cli.clone(), dir.path().to_owned(), arg.to_owned());
            async move { run("teste", &cli, &dir, &[arg], Duration::from_millis(limit)).await }
        };
        let (done, failed, late, loud) = tokio::join!(run("oi", 20_000), run("falha", 20_000), run("lento", 300), run("verboso", 20_000));
        let (done, failed, loud) = (done.unwrap(), failed.unwrap(), loud.unwrap());
        assert_eq!((loud.ok, loud.stdout.trim(), loud.stderr.len()), (true, "verboso", 64 * 1024), "o log comprido não trava a CLI");
        assert_eq!((done.ok, done.stdout.trim()), (true, "oi"));
        assert_eq!((failed.ok, failed.stderr.trim()), (false, "motivo"));
        assert!(late.err().unwrap().contains("não respondeu"));
        assert!(super::run("teste", Path::new("/nao/existe"), dir.path(), &[], Duration::from_secs(1)).await.err().unwrap().contains("não deu para rodar o teste"));
    }
}
