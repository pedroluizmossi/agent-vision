//! A saída e o fim de um comando que a conversa mandou para o terminal (ADR 0068), para o agent receber o resultado.
//!
//! - Quem diz onde o comando começa e acaba é o `crate::shell_line`, pelas marcas do shell. Aqui ficam os bytes entre as duas.
//! - **Só em memória, com teto** ([`HEAD_BYTES`] do começo e [`TAIL_BYTES`] do fim), e nada daqui vai para log.
//! - O texto sai limpo ([`plain_text`]), sem o que parece segredo (`av_core::redaction`) e cortado no meio até o limite pedido.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use av_core::redaction::redact;
use serde::Serialize;
use tokio::sync::Notify;

const HEAD_BYTES: usize = 64 << 10;
const TAIL_BYTES: usize = 256 << 10;
/// Entrar e sair da tela cheia; o maior pedaço que pode chegar partido entre duas leituras é o tamanho da marca menos um.
const SCREEN_ON: &[u8] = b"\x1b[?1049h";
const SCREEN_OFF: &[u8] = b"\x1b[?1049l";
const CUT: &str = "\n[… parte da saída cortada …]\n";

pub type Shared = Arc<Mutex<Capture>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Entregue ao terminal, e ainda sem fim: também um servidor, ou um comando que espera uma resposta.
    Running,
    /// Acabou. Sem código de saída quando o shell não o informou.
    Done,
    /// O terminal foi fechado antes do fim.
    Closed,
    /// O shell não ficou pronto, e o comando não foi entregue.
    NotRun,
}

/// Como o comando acabou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Exit(Option<i32>),
    Closed,
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub state: State,
    pub exit_code: Option<i32>,
    pub output: String,
    pub truncated: bool,
    /// Quanto o comando levou, ou leva até aqui.
    pub elapsed: Duration,
    /// Um programa de tela cheia está desenhando: a saída não o mostra.
    pub full_screen: bool,
}

pub struct Capture {
    max_chars: usize,
    /// A saída do comando já começou (o que vem antes é o eco do que foi digitado).
    started: bool,
    head: Vec<u8>,
    tail: Vec<u8>,
    cut: bool,
    /// O código do último comando que acabou. Só vale como fim quando o prompt abre: no bash, cada linha colada avisa.
    code: Option<Option<i32>>,
    /// O que veio depois desse aviso: o prompt, ou a saída da linha seguinte.
    after: Vec<u8>,
    done: Option<(Snapshot, Instant)>,
    since: Instant,
    full_screen: bool,
    /// O fim da última leitura, para achar uma marca de tela cheia partida.
    edge: Vec<u8>,
    /// Mudou desde o último [`Capture::take_news`].
    news: bool,
    /// O último [`Capture::text`], enquanto nada chega: a conversa relê todos os comandos quando um deles escreve.
    text: Option<(String, bool)>,
    signals: Signals,
}

/// Quem espera por um comando.
#[derive(Clone, Default)]
pub struct Signals {
    /// O comando acabou.
    pub ended: Arc<Notify>,
    /// Começou, escreveu ou acabou.
    pub changed: Arc<Notify>,
}

impl Capture {
    pub fn shared(max_chars: usize, signals: Signals) -> Shared {
        Arc::new(Mutex::new(Capture {
            max_chars, started: false, head: Vec::new(), tail: Vec::new(), cut: false, code: None, after: Vec::new(), done: None,
            since: Instant::now(), full_screen: false, edge: Vec::new(), news: false, text: None, signals,
        }))
    }

    pub fn push(&mut self, bytes: &[u8]) {
        if !self.started || self.done.is_some() || bytes.is_empty() {
            return;
        }
        self.watch_screen(bytes);
        self.text = None;
        self.changed();
        if self.code.is_some() {
            self.after.extend_from_slice(bytes);
            // Grande demais para ser o prompt: é a saída da linha seguinte, que entra na ordem em que veio.
            if self.after.len() > TAIL_BYTES {
                self.keep_after();
            }
        } else {
            self.keep(bytes);
        }
    }

    fn watch_screen(&mut self, bytes: &[u8]) {
        self.edge.extend_from_slice(bytes);
        let last = |mark: &[u8]| self.edge.windows(mark.len()).rposition(|w| w == mark);
        match (last(SCREEN_ON), last(SCREEN_OFF)) {
            (None, None) => {}
            (on, off) => self.full_screen = on > off,
        }
        self.edge.drain(..self.edge.len().saturating_sub(SCREEN_ON.len() - 1));
    }

    fn changed(&mut self) {
        self.news = true;
        self.signals.changed.notify_one();
    }

    /// Mudou desde a última pergunta?
    pub fn take_news(&mut self) -> bool {
        std::mem::take(&mut self.news)
    }

    fn keep(&mut self, bytes: &[u8]) {
        let room = HEAD_BYTES.saturating_sub(self.head.len()).min(bytes.len());
        self.head.extend_from_slice(&bytes[..room]);
        self.tail.extend_from_slice(&bytes[room..]);
        if self.tail.len() > 2 * TAIL_BYTES {
            self.tail.drain(..self.tail.len() - TAIL_BYTES);
            self.cut = true;
        }
    }

    fn keep_after(&mut self) {
        let after = std::mem::take(&mut self.after);
        self.keep(&after);
    }

    /// O editor de linha soltou o teclado: o que vem agora é do comando.
    pub fn started(&mut self) {
        if !self.started {
            (self.started, self.since) = (true, Instant::now());
            self.changed();
        }
    }

    /// O comando começa aqui: o que veio antes era do script que o entrega.
    pub fn restarted(&mut self) {
        (self.started, self.cut, self.code, self.since) = (true, false, None, Instant::now());
        self.head.clear();
        self.tail.clear();
        self.after.clear();
        self.text = None;
    }

    /// O shell avisou o fim de um comando.
    pub fn command_ended(&mut self, code: Option<i32>) {
        if self.started {
            self.keep_after();
            self.code = Some(code);
        }
    }

    /// O zsh abriu um prompt, com ou sem o aviso antes.
    pub fn prompt_unmarked(&mut self) {
        if self.started && self.code.is_none() {
            self.code = Some(None);
        }
    }

    /// Um editor de linha abriu. Se é o do shell, o comando acabou.
    pub fn prompt(&mut self, front: impl Fn() -> bool) {
        if let Some(code) = self.code
            && self.done.is_none()
            && front()
        {
            self.after.clear();
            self.text = None;
            self.finish(End::Exit(code));
        }
    }

    pub fn finish(&mut self, end: End) {
        if self.done.is_some() {
            return;
        }
        self.keep_after();
        let (state, exit_code) = match end {
            End::Exit(code) => (State::Done, code),
            End::Closed => (State::Closed, None),
            End::NotRun => (State::NotRun, None),
        };
        let (output, truncated) = self.text.take().unwrap_or_else(|| self.text());
        let snapshot = Snapshot { state, exit_code, output, truncated, elapsed: self.since.elapsed(), full_screen: false };
        self.done = Some((snapshot, Instant::now()));
        (self.head, self.tail) = (Vec::new(), Vec::new());
        self.signals.ended.notify_one();
        self.changed();
    }

    pub fn ended(&self) -> bool {
        self.done.is_some()
    }

    /// Como acabou, com que código e quando, sem copiar a saída.
    pub fn end(&self) -> Option<(State, Option<i32>, Instant)> {
        self.done.as_ref().map(|(done, at)| (done.state, done.exit_code, *at))
    }

    /// O resultado, ou como o comando está até aqui.
    pub fn snapshot(&mut self) -> Snapshot {
        if let Some((done, _)) = &self.done {
            return done.clone();
        }
        let (output, truncated) = self.text.take().unwrap_or_else(|| self.text());
        self.text = Some((output.clone(), truncated));
        Snapshot { state: State::Running, exit_code: None, output, truncated, elapsed: self.since.elapsed(), full_screen: self.full_screen }
    }

    fn text(&self) -> (String, bool) {
        let rest = [&self.tail[..], &self.after[..]].concat();
        if self.cut {
            // As duas linhas partidas pelo corte saem: metade de um segredo não é reconhecida.
            let head = &self.head[..self.head.iter().rposition(|b| *b == b'\n').unwrap_or(0)];
            let rest = &rest[rest.iter().position(|b| *b == b'\n').unwrap_or(0)..];
            return (join(&redact(&plain_text(head)), &redact(without_cut_key(&plain_text(rest))), self.max_chars), true);
        }
        let text = redact(&plain_text(&[&self.head[..], &rest[..]].concat()));
        if text.chars().count() <= self.max_chars { (text, false) } else { (join(&text, &text, self.max_chars), true) }
    }
}

/// `text` sem o resto de uma chave privada cujo começo ficou antes do corte: sem o `BEGIN`, o filtro de segredos não a
/// reconhece. Sai tudo até o fim da linha do `END`.
pub(crate) fn without_cut_key(text: &str) -> &str {
    let first = |mark: &str| {
        let label = |at: usize| text[at + mark.len()..].lines().next().and_then(|line| line.split_once("-----"));
        text.match_indices(mark).map(|(at, _)| at).find(|at| label(*at).is_some_and(|(label, _)| label.contains("PRIVATE KEY")))
    };
    let Some(end) = first("-----END ") else { return text };
    if first("-----BEGIN ").is_some_and(|begin| begin < end) {
        return text;
    }
    text[end..].split_once('\n').map_or("", |(_, rest)| rest)
}

/// O começo de `head` e o fim de `tail`: o erro costuma estar no fim, que fica com a maior parte.
fn join(head: &str, tail: &str, max: usize) -> String {
    let first: String = head.chars().take(max / 4).collect();
    let skip = tail.chars().count().saturating_sub(max - max / 4);
    format!("{first}{CUT}{}", tail.chars().skip(skip).collect::<String>())
}

/// O texto que a saída deixa na tela: sem cores e títulos, com as barras de progresso no último estado e sem o que um programa
/// de tela cheia desenhou. Conta só o que o próprio comando escreveu, sem a largura do terminal.
pub fn plain_text(bytes: &[u8]) -> String {
    let source = String::from_utf8_lossy(bytes);
    let mut chars = source.chars().peekable();
    let mut rows: Vec<Vec<char>> = vec![Vec::new()];
    let (mut row, mut col, mut full_screen) = (0usize, 0usize, false);
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => {
                    let mut params = String::new();
                    let end = loop {
                        match chars.next() {
                            Some(c @ '\x40'..='\x7e') => break c,
                            Some(c) => params.push(c),
                            None => break ' ',
                        }
                    };
                    let count = params.parse::<usize>().unwrap_or(1).clamp(1, 1_000);
                    match end {
                        'h' | 'l' if matches!(params.as_str(), "?1049" | "?1047" | "?47") => full_screen = end == 'h',
                        _ if full_screen => {}
                        'A' | 'F' => {
                            row = row.saturating_sub(count);
                            if end == 'F' { col = 0 }
                        }
                        'B' | 'E' => {
                            row = (row + count).min(rows.len() - 1);
                            if end == 'E' { col = 0 }
                        }
                        'C' => col += count,
                        'D' => col = col.saturating_sub(count),
                        'G' => col = count - 1,
                        'K' => match params.as_str() {
                            "" | "0" => rows[row].truncate(col),
                            "2" => rows[row].clear(),
                            _ => {}
                        },
                        'J' => match params.as_str() {
                            "" | "0" => {
                                rows.truncate(row + 1);
                                rows[row].truncate(col);
                            }
                            // Limpar a tela apaga o que o comando tinha escrito.
                            _ => {
                                rows = vec![Vec::new()];
                                (row, col) = (0, 0);
                            }
                        },
                        _ => {}
                    }
                }
                // Título, endereço, marca do shell: até o BEL ou o ESC \.
                Some(']' | 'P' | '_' | '^' | 'X') => {
                    while let Some(c) = chars.next() {
                        if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                Some('(' | ')' | '*' | '+' | '#' | '%') => {
                    chars.next();
                }
                _ => {}
            },
            _ if full_screen => {}
            '\n' => {
                row += 1;
                col = 0;
                if row == rows.len() {
                    rows.push(Vec::new());
                }
            }
            '\r' => col = 0,
            '\x08' => col = col.saturating_sub(1),
            c if c.is_control() && c != '\t' => {}
            c => {
                let line = &mut rows[row];
                // Um salto sem sentido não pode virar megabytes de espaços.
                col = col.min(line.len() + 1_000);
                if line.len() < col {
                    line.resize(col, ' ');
                }
                if col < line.len() { line[col] = c } else { line.push(c) }
                col += 1;
            }
        }
    }
    let lines: Vec<String> = rows.into_iter().map(|line| line.into_iter().collect::<String>().trim_end().to_owned()).collect();
    lines.join("\n").trim_matches('\n').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_texto_e_o_que_sobra_na_tela() {
        for (raw, expected) in [
            ("\r\n\x1b[31merro\x1b[0m: a\tb\r\n\x1b]0;título\x07fim\r\n", "erro: a\tb\nfim"),
            ("10%\r50%\r100%\r\nok", "100%\nok"),
            ("baixando 10\r\x1b[Kpronto", "pronto"),
            ("a: 1\r\nb: 1\r\n\x1b[2A\x1b[2Ka: 2\r\n\x1b[2Kb: 2\r\n", "a: 2\nb: 2"),
            ("antes\r\n\x1b[?1049h\x1b[2Jvim\x1b[?1049ldepois", "antes\ndepois"),
            ("velho\r\n\x1b[H\x1b[2Jnovo", "novo"),
            ("ação 🚀 abd\x08c", "ação 🚀 abc"),
            ("oi\x1b]7717;1;", "oi"),
        ] {
            assert_eq!(plain_text(raw.as_bytes()), expected, "{raw:?}");
        }
    }

    #[test]
    fn chave_privada_cortada_no_comeco_nao_sai() {
        let end = "-----END RSA PRIVATE KEY-----";
        assert_eq!(without_cut_key(&format!("MIIEmiolo\nmais\n{end}\nfim")), "fim");
        assert_eq!(without_cut_key(&format!("MIIEmiolo\n{end}")), "");
        let whole = format!("ok\n-----BEGIN RSA PRIVATE KEY-----\nMIIE\n{end}\nfim");
        assert_eq!(without_cut_key(&whole), whole, "a inteira é do filtro");
        let public = "abc\n-----END CERTIFICATE-----\nfim";
        assert_eq!(without_cut_key(public), public);

        let capture = Capture::shared(1000, Signals::default());
        let mut run = capture.lock().unwrap();
        run.cut = true;
        run.head = b"inicio\n".to_vec();
        run.tail = format!("partida\r\nMIIEmiolo\r\n{end}\r\nfim\r\n").into_bytes();
        let output = run.snapshot().output;
        assert!(output.starts_with("inicio") && output.ends_with("fim") && !output.contains("miolo"), "{output}");
    }

    #[test]
    fn saida_longa_de_uma_linha_colada_depois_da_primeira_fica_na_ordem() {
        let capture = Capture::shared(1000, Signals::default());
        let mut run = capture.lock().unwrap();
        run.started();
        run.push(b"um\r\n");
        // No bash cada linha colada avisa o fim: o que vem depois é a linha seguinte, ainda do mesmo comando.
        run.command_ended(Some(0));
        for i in 0..40_000 {
            run.push(format!("linha {i}\r\n").as_bytes());
        }
        run.command_ended(Some(1));
        run.push(b"$ ");
        run.prompt(|| true);
        let seen = run.snapshot();
        assert_eq!((seen.state, seen.exit_code), (State::Done, Some(1)));
        assert!(seen.output.starts_with("um\nlinha 0\n") && seen.output.ends_with("linha 39998\nlinha 39999"), "{}", seen.output);
    }

    #[test]
    fn a_limpeza_so_se_repete_quando_chega_saida() {
        let capture = Capture::shared(1000, Signals::default());
        let mut run = capture.lock().unwrap();
        run.started();
        run.push(b"um\r\n");
        assert_eq!(run.snapshot().output, "um");
        // Por fora do `push`: só uma limpeza nova o veria.
        run.head = b"outro\r\n".to_vec();
        assert_eq!(run.snapshot().output, "um", "nada chegou: vale a limpeza anterior");
        run.push(b"dois\r\n");
        assert_eq!(run.snapshot().output, "outro\ndois");
        run.command_ended(Some(0));
        run.push(b"$ ");
        assert_eq!(run.snapshot().output, "outro\ndois\n$");
        // O prompt não é saída do comando: o fim não pode aproveitar a leitura que o mostrou.
        run.prompt(|| true);
        assert_eq!(run.snapshot().output, "outro\ndois");
        run.done = None;
        run.restarted();
        assert_eq!(run.snapshot().output, "");
    }

    #[test]
    fn saida_longa_perde_o_meio_e_segredo_nao_sai() {
        let capture = Capture::shared(100, Signals::default());
        let mut run = capture.lock().unwrap();
        run.push(b"eco do comando\r\n");
        run.started();
        run.push(b"TOKEN=ghp_0123456789abcdefghijABCDEFGHIJ\r\n");
        assert_eq!(run.snapshot().output, "TOKEN=[segredo removido]");
        for i in 0..200_000 {
            run.push(format!("linha {i}\r\n").as_bytes());
        }
        assert!(run.head.len() + run.tail.len() <= HEAD_BYTES + 2 * TAIL_BYTES + 100, "a memória tem teto");
        run.finish(End::Exit(Some(1)));
        run.finish(End::Closed);
        let seen = run.snapshot();
        assert_eq!((seen.state, seen.exit_code, seen.truncated), (State::Done, Some(1), true));
        assert!(seen.output.starts_with("TOKEN=[segredo") && seen.output.contains(CUT) && seen.output.ends_with("linha 199999"), "{}", seen.output);
        assert_eq!(seen.output.chars().count(), 100 + CUT.chars().count());
    }
}
