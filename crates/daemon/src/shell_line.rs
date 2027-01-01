//! O que o daemon sabe da linha de comando de um terminal: se o shell está no prompt principal e se há texto digitado e
//! não enviado. Serve ao "Executar" da conversa (ADR 0068), que só escreve num shell livre.
//!
//! O estado sai de duas fontes, na ordem em que passam pelo PTY:
//!
//! - **A saída.** `ESC [ ? 2004 h` e `l` dizem quando um editor de linha (readline, zle, fish) começa e para de ler. O prompt de
//!   continuação (`>`) também liga o editor, então vale ainda a marca do prompt principal: a do `Shell::prompt_mark` no bash e
//!   no fish, e a limpeza de linha que o zsh faz antes de cada prompt principal.
//! - **A entrada que os clientes mandam.** Texto sem Enter deixa a linha ocupada. As respostas que o xterm dá sozinho não contam.
//!
//! Dessas mesmas marcas saem o começo, o fim e o código de saída do comando que a conversa mandou ([`Line::follow`]), e a saída dele
//! vai para a [`Capture`].
//!
//! **Na dúvida, não está livre.** Quem confere o grupo em primeiro plano, a pasta e o programa é `crate::terminal`.

use std::time::{Duration, Instant};

use av_core::shell::{Dialect, PROMPT_MARK, ZSH_MARK_ID};

use crate::terminal::capture::{Capture, End, Shared};

const EDITOR_ON: &[u8] = b"\x1b[?2004h";
const EDITOR_OFF: &[u8] = b"\x1b[?2004l";
/// O zsh completa a linha com espaços e volta, para não escrever o prompt em cima de uma saída sem quebra no fim.
const ZSH_PROMPT: &[u8] = b"          \r \r";
/// O maior trecho procurado que pode chegar partido entre duas leituras.
const TAIL: usize = 48;
/// Quanto o prompt fica parado antes de contar como livre: o que foi digitado durante o comando anterior é lido nesse tempo.
const SETTLE: Duration = Duration::from_millis(150);

/// Como o terminal lê o teclado no momento da entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Reader {
    /// O shell, ou não dá para saber.
    Shell,
    /// Outro programa em primeiro plano, lendo linhas. `echo`: mostrando o que é digitado (não é uma senha).
    Lines { echo: bool },
    /// Outro programa em primeiro plano, lendo tecla a tecla (`vim`, `less`): ele consome o que chega.
    Keys,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineState {
    Free,
    /// Parece livre, mas o prompt acabou de aparecer.
    Settling,
    Busy,
}

pub struct Line {
    dialect: Option<Dialect>,
    /// O PID do shell deste terminal, como ele vem nas marcas.
    pid: Option<String>,
    tail: Vec<u8>,
    editor: bool,
    /// O prompt principal apareceu depois do último Enter. Começa ligado: sem Enter não há prompt de continuação.
    primary: bool,
    typed: bool,
    /// Há quebra de linha no texto digitado e ainda não enviado.
    unsent_lines: bool,
    /// O último envio tinha várias linhas: a marca pode ser de uma do meio, e a última pode estar incompleta.
    many_lines: bool,
    since: Instant,
    /// Quando saiu o último texto; `None` antes do primeiro.
    pub spoke: Option<Instant>,
    /// O shell já disse o código de saída num prompt: o próximo comando também terá fim.
    reports: bool,
    /// O comando da conversa que roda aqui.
    run: Option<Shared>,
}

impl Line {
    pub fn new(dialect: Option<Dialect>, pid: Option<u32>) -> Self {
        Line {
            dialect,
            pid: pid.map(|pid| pid.to_string()),
            tail: Vec::new(),
            editor: false,
            primary: true,
            typed: false,
            unsent_lines: false,
            many_lines: false,
            since: Instant::now(),
            spoke: None,
            reports: false,
            run: None,
        }
    }

    /// `front`: o shell do terminal está em primeiro plano agora (um prompt de outro programa não encerra o comando).
    pub fn output(&mut self, chunk: &[u8], front: &dyn Fn() -> bool) {
        self.spoke = Some(Instant::now());
        let mut buf = std::mem::take(&mut self.tail);
        let old = buf.len();
        buf.extend_from_slice(chunk);
        // Até onde a saída já foi para a captura.
        let mut fed = old;
        for end in old + 1..=buf.len() {
            let seen = &buf[..end];
            match seen[end - 1] {
                b'h' if seen.ends_with(EDITOR_ON) => {
                    self.editor = true;
                    self.capture(&seen[std::mem::replace(&mut fed, end)..], |run| run.prompt(front));
                }
                b'l' if seen.ends_with(EDITOR_OFF) => {
                    self.capture(&seen[std::mem::replace(&mut fed, end)..], Capture::started);
                    self.editor = false;
                    // O fish desliga e liga o editor sem sair do prompt, e guarda na linha o que está incompleto.
                    self.primary &= self.dialect == Some(Dialect::Fish);
                }
                0x07 => {
                    let Some((id, rest)) = mark(seen) else { continue };
                    let own = self.pid.as_deref() == Some(id);
                    let zsh = self.dialect == Some(Dialect::Zsh) && id == ZSH_MARK_ID;
                    if !own && !zsh {
                        continue;
                    }
                    let news = &seen[std::mem::replace(&mut fed, end)..];
                    match rest {
                        "C" => self.capture(news, Capture::restarted),
                        _ if rest.starts_with("D;") => self.capture(news, |run| run.finish(End::Exit(rest[2..].parse().ok()))),
                        code => {
                            let code = code.parse().ok();
                            self.reports |= code.is_some();
                            self.capture(news, |run| run.command_ended(code));
                        }
                    }
                    // O prompt do zsh quem diz é a limpeza da linha, logo depois.
                    if !own || matches!(rest.as_bytes(), [b'C' | b'D', ..]) {
                        continue;
                    }
                    self.primary = true;
                }
                b'\r' if self.dialect == Some(Dialect::Zsh) && seen.ends_with(ZSH_PROMPT) => {
                    self.capture(&seen[std::mem::replace(&mut fed, end)..], Capture::prompt_unmarked);
                    self.primary = true;
                }
                _ => continue,
            }
            self.since = Instant::now();
        }
        self.capture(&buf[fed..], |_| {});
        buf.drain(..buf.len().saturating_sub(TAIL));
        self.tail = buf;
    }

    /// Entrega `news` ao comando acompanhado e depois avisa `event`.
    fn capture(&mut self, news: &[u8], event: impl FnOnce(&mut Capture)) {
        let Some(run) = &self.run else { return };
        let mut run = run.lock().unwrap();
        run.push(news);
        event(&mut run);
        if run.ended() {
            drop(run);
            self.run = None;
        }
    }

    /// Acompanha o comando que está sendo enviado, ou nenhum. O anterior, se o fim dele não foi visto, acabou.
    pub fn follow(&mut self, run: Option<Shared>) {
        self.stop_following(End::Exit(None));
        self.run = run;
    }

    /// O terminal acabou, ou vai acabar.
    pub fn stop_following(&mut self, end: End) {
        if let Some(run) = self.run.take() {
            run.lock().unwrap().finish(end);
        }
    }

    /// É este o comando que roda agora?
    pub fn is_following(&self, run: &Shared) -> bool {
        self.run.as_ref().is_some_and(|own| std::sync::Arc::ptr_eq(own, run))
    }

    /// Nenhum comando da conversa roda aqui, e nada aparece há `time`.
    pub fn quiet_for(&self, time: Duration) -> bool {
        self.run.is_none() && self.spoke.is_some_and(|at| at.elapsed() >= time)
    }

    /// O shell avisa o código de saída a cada prompt?
    pub fn reports(&self) -> bool {
        self.reports
    }

    /// O que um cliente mandou para o terminal.
    pub fn input(&mut self, data: &[u8], reader: Reader) {
        let data = without_replies(data);
        if data.is_empty() || (reader == Reader::Keys && !self.editor) {
            return;
        }
        let at_prompt = self.editor;
        // Ctrl+C e Ctrl+\ descartam a linha; fora do prompt, Ctrl+D e Ctrl+Z também encerram o que foi digitado.
        let drops = |b: &u8| matches!(b, 0x03 | 0x1c) || (!at_prompt && matches!(b, 0x04 | 0x1a));
        let sent = data.iter().filter(|b| matches!(b, b'\r' | b'\n')).count();
        let last = data.iter().rposition(|b| matches!(b, b'\r' | b'\n') || drops(b));
        let Some(last) = last else {
            self.typed = true;
            return;
        };
        self.primary = false;
        self.typed = last + 1 < data.len();
        if sent == 0 {
            self.unsent_lines = false;
        } else if self.typed {
            // Texto colado com quebras, ainda no prompt (ou o começo de outra linha).
            self.unsent_lines = true;
            self.many_lines = true;
        } else {
            // O que foi digitado para um programa que lê linhas pode ter sobrado para o fish, que o guarda se estiver incompleto.
            let leftover = self.dialect == Some(Dialect::Fish) && !at_prompt && reader != (Reader::Lines { echo: false });
            self.many_lines = sent > 1 || self.unsent_lines || leftover;
            self.unsent_lines = false;
        }
    }

    /// O daemon enviou um comando inteiro.
    pub fn sent_command(&mut self) {
        self.primary = false;
        self.many_lines = false;
        self.typed = false;
    }

    /// Há texto digitado, ou já enviado, desde que o terminal abriu?
    pub fn touched(&self) -> bool {
        self.typed || !self.primary
    }

    pub fn editing(&self) -> bool {
        self.editor
    }

    pub fn state(&self) -> LineState {
        if !self.primary || self.typed || self.many_lines {
            LineState::Busy
        } else if self.since.elapsed() < SETTLE {
            // Aqui o editor pode estar desligado: o fish o religa logo depois de escrever o prompt.
            LineState::Settling
        } else if self.editor {
            LineState::Free
        } else {
            LineState::Busy
        }
    }
}

/// A marca que acaba no fim de `seen`: quem a escreveu e o resto dela.
fn mark(seen: &[u8]) -> Option<(&str, &str)> {
    let window = &seen[seen.len().saturating_sub(TAIL)..seen.len() - 1];
    let at = window.windows(PROMPT_MARK.len()).rposition(|w| w == PROMPT_MARK.as_bytes())?;
    let body = std::str::from_utf8(&window[at + PROMPT_MARK.len()..]).ok()?;
    if body.contains(|c: char| c.is_control()) {
        return None;
    }
    Some(body.split_once(';').unwrap_or((body, "")))
}

/// `data` sem o que o xterm manda por conta própria: identificação, posição do cursor, foco, mouse e cores.
fn without_replies(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        match reply_len(&data[i..]) {
            Some(len) => i += len,
            None => {
                out.push(data[i]);
                i += 1;
            }
        }
    }
    out
}

fn reply_len(data: &[u8]) -> Option<usize> {
    match data {
        [0x1b, b'[', rest @ ..] => {
            let end = rest.iter().position(|b| (0x40..=0x7e).contains(b))?;
            let params = &rest[..end];
            let reply = match rest[end] {
                b'c' | b'n' | b't' => true,
                b'R' => params.contains(&b';'),
                b'y' => params.ends_with(b"$"),
                b'I' | b'O' => params.is_empty(),
                b'M' | b'm' => params.starts_with(b"<"),
                b'u' => params.starts_with(b"?"),
                _ => false,
            };
            reply.then_some(end + 3)
        }
        // Cores e recursos: vão até o BEL ou o ESC \.
        [0x1b, b']' | b'P', rest @ ..] => {
            let bell = rest.iter().position(|b| *b == 0x07).map(|at| at + 3);
            let st = rest.windows(2).position(|w| w == b"\x1b\\").map(|at| at + 4);
            bell.into_iter().chain(st).min()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(dialect: Dialect) -> Line {
        let mut line = Line::new(Some(dialect), Some(7));
        line.output(b"$ \x1b[?2004h", &|| true);
        line
    }

    fn free(line: &mut Line) -> bool {
        line.since -= SETTLE;
        line.state() == LineState::Free
    }

    #[test]
    fn livre_so_no_prompt_principal_e_vazio() {
        let mut line = Line::new(Some(Dialect::Bash), Some(7));
        assert!(!free(&mut line));
        line.output(b"\x1b[?20", &|| true);
        line.output(b"04h$ ", &|| true);
        assert_eq!(line.state(), LineState::Settling);
        assert!(free(&mut line));
        line.input(b"ls", Reader::Shell);
        assert!(!free(&mut line));
        line.input(b"\r", Reader::Shell);
        line.output(b"\x1b[?2004l", &|| true);
        assert!(!free(&mut line));
        // Continuação: o editor volta, sem a marca. A de outro shell não vale.
        line.output(b"\x1b]7717;8\x07\x1b[?2004h> ", &|| true);
        assert!(!free(&mut line));
        line.input(b"'\r", Reader::Shell);
        line.output(b"\x1b[?2004l\x1b]7717;7\x07\x1b[?2004h$ ", &|| true);
        assert!(free(&mut line));
    }

    #[test]
    fn zsh_avisa_pela_limpeza_da_linha() {
        let mut line = prompt(Dialect::Zsh);
        line.sent_command();
        line.output(b"\x1b[?2004l\r\n\x1b[?2004h", &|| true);
        assert!(!free(&mut line));
        line.output(b"%                    \r \r$ \x1b[?2004h", &|| true);
        assert!(free(&mut line));
    }

    #[test]
    fn texto_que_sobra_para_o_prompt_ocupa_e_o_que_o_programa_consome_nao() {
        let back = b"\x1b[?2004l...\x1b]7717;7\x07\x1b[?2004h";
        for (input, reader, expected) in [
            (&b"ls"[..], Reader::Lines { echo: true }, false),
            (b"s\r", Reader::Lines { echo: true }, true),
            (b"ls\x03", Reader::Lines { echo: true }, true),
            (b":q", Reader::Keys, true),
            (b"x", Reader::Shell, false),
        ] {
            let mut line = prompt(Dialect::Bash);
            line.sent_command();
            line.output(&back[..11], &|| true);
            line.input(input, reader);
            line.output(&back[11..], &|| true);
            assert_eq!(free(&mut line), expected, "{input:?}");
        }
    }

    #[test]
    fn varias_linhas_coladas_deixam_duvida_ate_o_proximo_enter() {
        let back = b"\x1b[?2004l\x1b]7717;7\x07\x1b[?2004h";
        let mut line = prompt(Dialect::Bash);
        line.input(b"\x1b[200~echo 1\recho 'a\x1b[201~", Reader::Shell);
        line.input(b"\r", Reader::Shell);
        line.output(back, &|| true);
        assert!(!free(&mut line));
        line.input(b"\r", Reader::Shell);
        line.output(back, &|| true);
        assert!(free(&mut line));
    }

    #[test]
    fn o_comando_acompanhado_acaba_no_prompt_do_shell_com_o_codigo_dele() {
        let run = |dialect, output: &[&[u8]], front: bool| {
            let (mut line, run) = (prompt(dialect), Capture::shared(1_000, crate::terminal::capture::Signals::default()));
            line.sent_command();
            line.follow(Some(run.clone()));
            for chunk in output {
                line.output(chunk, &|| front);
            }
            let seen = run.lock().unwrap().snapshot();
            (seen.state, seen.exit_code, seen.output)
        };
        use crate::terminal::capture::State;
        // A marca do meio, de várias linhas coladas no bash, não é o fim.
        let two: &[&[u8]] = &[b"echo 1\r\n\x1b[?2004l\r1\r\n\x1b]7717;7;0\x07", b"2\r\n\x1b]77", b"17;7;3\x07titulo\x1b[?2004h$ "];
        assert_eq!(run(Dialect::Bash, two, true), (State::Done, Some(3), "1\n2".into()));
        // Um programa com o próprio editor de linha não encerra o comando.
        assert_eq!(run(Dialect::Bash, two, false).0, State::Running);
        let zsh = |mark: &str| [b"\x1b[?2004l\r\r\noi\r\n".to_vec(), format!("{mark}%          \r \r\x1b[?2004h$ ").into_bytes()].concat();
        assert_eq!(run(Dialect::Zsh, &[&zsh("\x1b]7717;z;1\x07")], true), (State::Done, Some(1), "oi".into()));
        assert_eq!(run(Dialect::Zsh, &[&zsh("")], true), (State::Done, None, "oi".into()));
        // Por script: só o que está entre os avisos.
        let script: &[&[u8]] = &[b"\x1b[?2004l\rcat a\r\n\x1b]7717;7;C\x07\x1b]7717;8;D;0\x07b\r\n\x1b]7717;7;D;2\x07resto"];
        assert_eq!(run(Dialect::Sh, script, true), (State::Done, Some(2), "b".into()));
    }

    #[test]
    fn respostas_do_xterm_nao_sao_digitacao() {
        let mut line = prompt(Dialect::Fish);
        for reply in [&b"\x1b[?62;4c"[..], b"\x1b[12;1R", b"\x1b[I", b"\x1b[O", b"\x1b]11;rgb:0/0/0\x1b\\", b"\x1b[<0;1;1M", b"\x1b[?2026;2$y"] {
            line.input(reply, Reader::Shell);
            assert!(free(&mut line), "{reply:?}");
        }
        // A seta para cima traz um comando do histórico.
        line.input(b"\x1b[A", Reader::Shell);
        assert!(!free(&mut line));
    }
}
