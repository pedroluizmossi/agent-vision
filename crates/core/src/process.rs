//! Utilitários para processos filhos que o daemon abre: ler a saída linha a linha com teto de tamanho
//! ([`CappedLines`]) e encerrar o processo pelo grupo ([`terminate`]).
//!
//! O `Runner` das tarefas usa os dois (com 32 MiB por linha e 5 s de prazo); o sandbox dos plugins
//! (`av-daemon`) também. As regras:
//!
//! - **Linha com teto:** o que passa de `max` é lido e descartado sem ficar na memória; sobra só o
//!   tamanho ([`Line::TooLong`]). UTF-8 inválido vira `U+FFFD`, sem derrubar a leitura.
//! - **Encerramento pelo grupo:** quem chama [`terminate`] abriu o filho com `process_group(0)`, então o
//!   id do grupo é o pid do filho. `SIGTERM` ao grupo, espera `grace`, depois `SIGKILL` ao grupo. Um
//!   processo que saiu do grupo (`setsid`, `setpgid`) não é alcançado: para isso, o sandbox do Linux usa
//!   o namespace de PID.

use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Child;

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

/// Encerra `child` e o grupo dele: `SIGTERM` ao grupo, espera até `grace` o filho sair e, se não saiu,
/// `SIGKILL` ao grupo. O filho precisa ter sido aberto com `process_group(0)` (o id do grupo é o pid
/// dele). Volta com o filho já recolhido. Fora do Unix, só `kill` no filho.
pub async fn terminate(child: &mut Child, grace: Duration) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // SAFETY: kill(2) com pid negativo sinaliza o grupo criado via process_group(0).
        unsafe {
            libc::kill(-(pid as i32), libc::SIGTERM);
        }
        if tokio::time::timeout(grace, child.wait()).await.is_ok() {
            return;
        }
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    // PENDENTE (Windows nativo): Job Object para alcançar os processos que o filho abriu.
    #[cfg(not(unix))]
    let _ = grace;
    let _ = child.kill().await;
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[cfg(unix)]
    #[tokio::test]
    async fn encerrar_pelo_grupo_alcanca_o_neto_em_segundo_plano() {
        // Um número de segundos único para achar o neto pelo `ps`.
        let marca = format!("3{}", std::process::id());
        let mut child = tokio::process::Command::new("/bin/sh")
            .args(["-c", &format!("sleep {marca} & wait")])
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let ate = std::time::Instant::now() + Duration::from_secs(5);
        while !alive(&format!("sleep {marca}")) {
            assert!(std::time::Instant::now() < ate, "o neto não subiu");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        terminate(&mut child, Duration::from_secs(5)).await;
        assert!(child.try_wait().unwrap().is_some(), "o filho foi recolhido");
        let ate = std::time::Instant::now() + Duration::from_secs(5);
        while alive(&format!("sleep {marca}")) {
            assert!(std::time::Instant::now() < ate, "o neto sobreviveu ao encerramento do grupo");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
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
