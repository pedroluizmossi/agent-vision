//! Com os shells de verdade que a máquina tiver (o CI tem o bash) e a pasta do usuário vazia.

use super::*;
use crate::terminal::capture::State;
use crate::terminal::{Attach, Chunk};
use av_core::AgentKind;
use av_core::shell::Dialect;
use std::path::PathBuf;

struct Desk {
    dir: tempfile::TempDir,
    shell: Shell,
    terms: Terminals,
}

/// Uma mesa por shell instalado. O `sh` só entra quando é o bash: o dash (Debian e Ubuntu) não tem editor de linha e nunca é
/// reaproveitado (`dash_de_verdade_roda_uma_vez_e_nao_e_reaproveitado`).
fn desks(names: &[&str]) -> Vec<Desk> {
    let reusable = |name: &str, program: &PathBuf| name != "sh" || program.canonicalize().is_ok_and(|p| p.ends_with("bash"));
    let found: Vec<Desk> = names.iter()
        .filter_map(|name| which::which(name).ok().filter(|program| reusable(name, program)))
        .map(desk)
        .collect();
    assert!(!found.is_empty(), "nenhum shell para testar");
    found
}

fn desk(program: PathBuf) -> Desk {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("home")).unwrap();
    std::fs::create_dir(dir.path().join("p")).unwrap();
    // Sem ele, o zsh abre o assistente de primeira configuração.
    std::fs::write(dir.path().join("home/.zshrc"), "").unwrap();
    Desk { dir, shell: Shell { program, kind: ShellKind::Posix }, terms: Terminals::default() }
}

impl Desk {
    fn p(&self, name: &str) -> PathBuf {
        self.dir.path().join("p").join(name)
    }

    fn env(&self) -> Vec<(String, String)> {
        let home = self.dir.path().join("home").display().to_string();
        ["HOME", "ZDOTDIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME"].map(|key| (key.to_owned(), home.clone())).to_vec()
    }

    fn request(&self, command: &str, terminals: Vec<Uuid>) -> RunRequest {
        RunRequest { cwd: self.p("").display().to_string(), command: command.into(), terminals, cols: 80, rows: 24, report: None }
    }

    fn run_preferring(&self, command: &str, terminals: Vec<Uuid>) -> (Uuid, bool) {
        let (info, opened) = self.terms.run_in(&self.shell, self.request(command, terminals), self.env(), START_MAX).unwrap();
        if opened {
            self.answer(info.id);
        }
        (info.id, opened)
    }

    fn run(&self, command: &str) -> (Uuid, bool) {
        self.run_preferring(command, Vec::new())
    }

    /// Um shell que o usuário abriu pelo painel.
    fn open(&self) -> Uuid {
        let spec = TerminalSpec {
            agent: None, cwd: self.p("").display().to_string(), session_id: None, cols: 80, rows: 24, config_dir: None, task_id: None,
            extra_args: Vec::new(), extra_env: self.env(),
        };
        let term = self.terms.open(&self.shell, self.shell.program.clone(), spec, |_| {}, false).unwrap();
        self.answer(term.id);
        self.wait_free(term.id);
        term.id
    }

    /// O fish pergunta quem é o terminal a cada prompt; no app, quem responde é o xterm.
    fn answer(&self, id: Uuid) {
        if self.shell.dialect() != Some(Dialect::Fish) {
            return;
        }
        let pty = self.terms.get(id).unwrap().pty();
        std::thread::spawn(move || {
            let Attach::Running(seen, mut rx) = pty.attach() else { return };
            let mut next = Some(axum::body::Bytes::from(seen));
            while let Some(chunk) = next {
                if chunk.windows(4).any(|w| w == b"\x1b[0c") {
                    let _ = pty.write(b"\x1b[?62c");
                }
                next = match rx.blocking_recv() {
                    Ok(Chunk::Data(chunk)) => Some(chunk),
                    _ => None,
                };
            }
        });
    }

    fn press(&self, id: Uuid, keys: &str) {
        self.terms.get(id).unwrap().pty().write(keys.as_bytes()).unwrap();
    }

    /// A saída depois de parar de mudar. O shell ainda pode escrever quando o comando já está na frente: a integração do
    /// systemd com o bash manda uma marca (OSC 3008) ao abrir cada comando.
    fn settled_output(&self, id: Uuid) -> String {
        let mut last = self.output(id);
        let mut since = Instant::now();
        while since.elapsed() < Duration::from_millis(300) {
            std::thread::sleep(Duration::from_millis(20));
            let now = self.output(id);
            if now != last {
                (last, since) = (now, Instant::now());
            }
        }
        last
    }

    fn output(&self, id: Uuid) -> String {
        match self.terms.get(id).unwrap().attach() {
            Attach::Running(out, _) | Attach::Exited(out, _) => String::from_utf8_lossy(&out).into_owned(),
        }
    }

    fn wait(&self, id: Uuid, what: &str, ok: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !ok() {
            assert!(Instant::now() < deadline, "{}: não chegou: {what}. Saída: {:?}", self.shell.program.display(), self.output(id));
            std::thread::sleep(POLL);
        }
    }

    fn state(&self, id: Uuid) -> LineState {
        self.terms.get(id).unwrap().pty.line.lock().unwrap().state()
    }

    fn wait_free(&self, id: Uuid) {
        let term = self.terms.get(id).unwrap();
        // Depois de entregue o primeiro comando, se o terminal abriu para um.
        self.wait(id, "o prompt livre", || {
            !term.run.starting.load(Ordering::SeqCst) && self.state(id) == LineState::Free && term.pty.shell_in_front()
        });
    }

    fn wait_file(&self, id: Uuid, name: &str, text: &str) {
        self.wait(id, &format!("{name} com {text:?}"), || self.read(name) == text);
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.p(name)).unwrap_or_default()
    }
}

#[test]
fn cliques_seguidos_usam_o_mesmo_shell_e_guardam_o_estado() {
    for desk in desks(&["bash", "zsh", "fish", "sh"]) {
        let (first, opened) = desk.run("export AV_TESTE=um");
        assert!(opened);
        desk.wait_free(first);
        assert_eq!(desk.run("echo \"$AV_TESTE\" >> vezes.txt"), (first, false), "{:?}", desk.shell.program);
        desk.wait_file(first, "vezes.txt", "um\n");
        desk.wait_free(first);
        // Conectar de novo não repete nada.
        let _ = (desk.output(first), desk.output(first));
        assert_eq!(desk.run("echo dois >> vezes.txt\necho três >> vezes.txt\n"), (first, false));
        desk.wait_file(first, "vezes.txt", "um\ndois\ntrês\n");
        assert_eq!(desk.terms.list().len(), 1);
    }
}

#[test]
fn o_texto_chega_inteiro_e_o_que_ele_le_vem_do_teclado() {
    for desk in desks(&["bash", "zsh", "sh"]) {
        // Comentário, tab, aspas dos dois tipos, `!`, `$`, heredoc, laço, Unicode e um `read`.
        let command = "# comentário: não é comando\nprintf '%s\\n' 'a!b \"c\" $HOME\tação 🚀' > texto.txt\ncat <<'EOF' >> texto.txt\n\t$HOME `x` !!\nEOF\nfor i in 1 2; do\n  echo $i >> texto.txt\ndone\nread resposta\necho \"$resposta\" > lido.txt\n";
        let id = desk.open();
        assert_eq!(desk.run(command), (id, false), "{:?}", desk.shell.program);
        desk.wait_file(id, "texto.txt", "a!b \"c\" $HOME\tação 🚀\n\t$HOME `x` !!\n1\n2\n");
        assert_eq!(desk.state(id), LineState::Busy, "o `read` ainda espera");
        std::thread::sleep(Duration::from_millis(200));
        desk.press(id, "sim\r");
        desk.wait_file(id, "lido.txt", "sim\n");
        desk.wait_free(id);
        assert!(desk.output(id).contains("# comentário"), "o comando aparece no terminal");
        let script = desk.terms.get(id).unwrap().run.script.lock().unwrap().as_ref().map(|dir| dir.path().exists());
        assert_eq!(script, Some(false), "o arquivo do comando fica apagado");
    }
}

#[test]
fn ocupado_abre_outro_nao_recebe_nada_e_volta_a_ser_usado() {
    for desk in desks(&["bash", "zsh", "fish"]) {
        let busy = desk.open();
        assert_eq!(desk.run("sleep 60"), (busy, false));
        desk.wait(busy, "o sleep", || !desk.terms.get(busy).unwrap().pty.shell_in_front());
        let before = desk.settled_output(busy);
        let (other, opened) = desk.run_preferring("echo oi >> oi.txt", vec![busy]);
        assert!(opened && other != busy);
        desk.wait_file(other, "oi.txt", "oi\n");
        assert_eq!(desk.output(busy), before, "o ocupado não recebe nada");
        desk.press(busy, "\x03");
        if desk.shell.dialect() == Some(Dialect::Fish) {
            desk.wait(busy, "o prompt", || desk.output(busy).len() > before.len() + 2);
        }
        desk.wait_free(busy);
        assert_eq!(desk.run_preferring("echo de novo >> oi.txt", vec![busy]), (busy, false));
        desk.wait_file(busy, "oi.txt", "oi\nde novo\n");
    }
}

/// Um laço só de builtins roda no grupo do próprio shell.
#[test]
fn laco_do_shell_conta_como_ocupado() {
    for desk in desks(&["bash", "zsh"]) {
        let id = desk.open();
        assert_eq!(desk.run("while [ ! -e fim ]; do :; done"), (id, false));
        std::thread::sleep(Duration::from_millis(400));
        assert!(desk.terms.get(id).unwrap().pty.shell_in_front());
        assert!(desk.run("echo a > a.txt").1);
        std::fs::write(desk.p("fim"), "").unwrap();
        desk.wait_free(id);
    }
}

#[test]
fn texto_pendente_no_prompt_nao_se_mistura() {
    for desk in desks(&["bash", "zsh", "fish"]) {
        let id = desk.open();
        desk.press(id, "echo rascunho >> r.txt");
        let (other, opened) = desk.run_preferring("echo limpo >> limpo.txt", vec![id]);
        assert!(opened && other != id, "{:?}", desk.shell.program);
        desk.wait_file(other, "limpo.txt", "limpo\n");
        desk.press(id, "\r");
        desk.wait_file(id, "r.txt", "rascunho\n");
        desk.wait_free(id);
        // Comando incompleto: o prompt de continuação parece um prompt, mas não é livre.
        desk.press(id, "echo 'aberta\r");
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(desk.state(id), LineState::Busy, "{:?}: {:?}", desk.shell.program, desk.output(id));
        // O digitado durante um comando sobra para o prompt seguinte.
        desk.press(id, "'\r");
        desk.wait_free(id);
        desk.press(id, "sleep 0.5\r");
        std::thread::sleep(Duration::from_millis(200));
        desk.press(id, "sobra");
        std::thread::sleep(Duration::from_millis(900));
        assert_eq!(desk.state(id), LineState::Busy, "{:?}: {:?}", desk.shell.program, desk.output(id));
    }
}

/// O comando da conversa também pode estar incompleto: o clique seguinte não o completa.
#[test]
fn comando_incompleto_deixa_o_terminal_ocupado() {
    for desk in desks(&["bash", "zsh", "fish"]) {
        let id = desk.open();
        assert_eq!(desk.run("echo 'aberta"), (id, false));
        std::thread::sleep(Duration::from_millis(500));
        let (other, opened) = desk.run("echo oi > oi.txt");
        assert!(opened && other != id, "{:?}", desk.shell.program);
        desk.wait_file(other, "oi.txt", "oi\n");
    }
}

#[test]
fn so_reaproveita_o_shell_que_esta_na_pasta() {
    for desk in desks(&["bash", "zsh", "fish"]) {
        std::fs::create_dir(desk.p("sub")).unwrap();
        let id = desk.open();
        desk.press(id, "cd sub\r");
        std::thread::sleep(Duration::from_millis(100));
        desk.wait_free(id);
        let (other, opened) = desk.run_preferring("pwd > onde.txt", vec![id]);
        assert!(opened && other != id);
        desk.wait(other, "a pasta", || !desk.read("onde.txt").is_empty());
        assert!(!desk.p("sub/onde.txt").exists());
        desk.press(id, "cd ..\r");
        std::thread::sleep(Duration::from_millis(100));
        desk.wait_free(id);
        assert_eq!(desk.run_preferring("true", vec![id]), (id, false));
    }
}

#[test]
fn a_ordem_dos_preferidos_vale_e_o_resto_vem_do_mais_novo() {
    for desk in desks(&["bash"]) {
        let (a, b, c) = (desk.open(), desk.open(), desk.open());
        assert_eq!(desk.run_preferring("true", vec![b, a]).0, b);
        assert_eq!(desk.run("true").0, c);
        assert!(desk.terms.close(c));
        desk.wait_free(a);
        assert_eq!(desk.run_preferring("true", vec![c, a]).0, a, "o encerrado é pulado");
    }
}

#[test]
fn a_tui_de_um_agent_e_outro_programa_no_lugar_do_shell_nunca_recebem() {
    for desk in desks(&["bash"]) {
        // Uma TUI que imita um prompt livre.
        let tui = av_fake_cli::sh(&desk.dir.path().join("claude"), "printf '\\033[?2004h'\nread -r linha\necho \"$linha\" > recebido.txt");
        let spec = |agent| TerminalSpec {
            agent, cwd: desk.p("").display().to_string(), session_id: None, cols: 80, rows: 24, config_dir: None, task_id: None,
            extra_args: Vec::new(), extra_env: Vec::new(),
        };
        let agent = desk.terms.open(&desk.shell, tui.clone(), spec(Some(AgentKind::ClaudeCode)), |_| {}, false).unwrap().id;
        // O shell do usuário trocado pelo mesmo programa, com `exec`: o PID e o grupo não mudam.
        let swapped = desk.open();
        desk.press(swapped, &format!("exec {}\r", tui.display()));
        std::thread::sleep(Duration::from_millis(500));
        for id in [agent, swapped] {
            let (used, opened) = desk.run_preferring("true", vec![id]);
            assert!(opened && used != id);
            assert!(desk.terms.close(used));
        }
        assert!(!desk.p("recebido.txt").exists());
    }
}

#[test]
fn dois_pedidos_ao_mesmo_tempo_nao_caem_no_mesmo_prompt() {
    for desk in desks(&["bash", "zsh"]) {
        let id = desk.open();
        let barrier = std::sync::Barrier::new(2);
        let used: Vec<_> = std::thread::scope(|scope| {
            let jobs = ["um", "dois"].map(|name| {
                let (desk, barrier) = (&desk, &barrier);
                scope.spawn(move || {
                    barrier.wait();
                    desk.run_preferring(&format!("sleep 1; echo {name} > {name}.txt"), vec![id])
                })
            });
            jobs.into_iter().map(|job| job.join().unwrap()).collect()
        });
        assert_ne!(used[0].0, used[1].0);
        assert_eq!(used.iter().filter(|(_, opened)| !opened).count(), 1, "{used:?}");
        desk.wait_file(id, "um.txt", "um\n");
        desk.wait_file(id, "dois.txt", "dois\n");
    }
}

#[test]
fn shell_que_nao_fica_pronto_avisa_e_nao_executa_depois() {
    let desk = desk(PathBuf::from("/bin/false"));
    // Um zsh que demora para abrir e, quando abre, leria o que estivesse guardado.
    let slow = av_fake_cli::sh(&desk.dir.path().join("zsh"), "sleep 1\nread -r -t 1 linha\necho \"$linha\" > lido.txt\nsleep 20");
    let shell = Shell { program: slow, kind: ShellKind::Posix };
    let task = Uuid::new_v4();
    let request = RunRequest { report: Some(ReportTo { task_id: task, ..Default::default() }), ..desk.request("echo a", Vec::new()) };
    let (info, _) = desk.terms.run_in(&shell, request, desk.env(), Duration::from_millis(400)).unwrap();
    desk.wait(info.id, "o aviso", || desk.output(info.id).contains("o comando não foi executado"));
    assert_eq!(desk.terms.reports.list(task)[0].state, State::NotRun);
    desk.wait_file(info.id, "lido.txt", "\n");
}

/// O sh do Debian não tem editor de linha: o comando novo vai depois do silêncio do prompt, e o terminal não é reaproveitado.
#[test]
fn shell_sem_editor_recebe_o_comando_uma_vez() {
    let desk = desk(PathBuf::from("/bin/false"));
    let plain = av_fake_cli::sh(&desk.dir.path().join("dash"), "printf '$ '\nwhile read -r linha; do eval \"$linha\"; printf '$ '; done");
    let shell = Shell { program: plain, kind: ShellKind::Posix };
    let run = || desk.terms.run_in(&shell, desk.request("echo 'a\tb' >> vezes.txt", Vec::new()), desk.env(), START_MAX).unwrap();
    let (first, _) = run();
    desk.wait_file(first.id, "vezes.txt", "a\tb\n");
    let (second, opened) = run();
    assert!(opened && second.id != first.id);
    desk.wait_file(second.id, "vezes.txt", "a\tb\na\tb\n");
}

#[test]
fn dash_de_verdade_roda_uma_vez_e_nao_e_reaproveitado() {
    let Ok(program) = which::which("dash") else { return };
    let desk = desk(program);
    let command = "# comentário\ncat <<'EOF' >> vezes.txt\n\ta!b $HOME ação\nEOF\n";
    let (first, opened) = desk.run(command);
    assert!(opened);
    desk.wait_file(first, "vezes.txt", "\ta!b $HOME ação\n");
    let (second, opened) = desk.run(command);
    assert!(opened && second != first);
    desk.wait_file(second, "vezes.txt", "\ta!b $HOME ação\n\ta!b $HOME ação\n");
}

/// O que a conversa recebe de `command`, quando ele acaba.
fn told(desk: &Desk, command: &str, terminals: Vec<Uuid>) -> (Uuid, crate::terminal::report::PendingReport) {
    let task = Uuid::new_v4();
    let request = RunRequest { report: Some(ReportTo { task_id: task, ..Default::default() }), ..desk.request(command, terminals) };
    let (info, opened) = desk.terms.run_in(&desk.shell, request, desk.env(), START_MAX).unwrap();
    if opened {
        desk.answer(info.id);
    }
    let last = || desk.terms.reports.list(task).remove(0);
    desk.wait(info.id, &format!("o fim de {command:?}"), || last().state != State::Running);
    (info.id, last())
}

#[test]
fn a_conversa_recebe_o_codigo_e_so_a_saida_do_comando() {
    for desk in desks(&["bash", "zsh", "fish", "sh", "dash"]) {
        let name = desk.shell.program.display().to_string();
        let reusable = !name.ends_with("dash");
        let same = |a: Uuid, b: Uuid| assert!(!reusable || a == b, "{name}: abriu outro terminal");
        // O primeiro, num terminal que abre para ele.
        let (id, first) = told(&desk, "echo oi; echo erro >&2", Vec::new());
        assert_eq!((first.state, first.exit_code, first.output.as_str()), (State::Done, Some(0), "oi\nerro"), "{name}");
        desk.press(id, "echo do usuário\r");
        if reusable {
            desk.wait(id, "o echo", || desk.output(id).matches("do usuário").count() >= 2);
            desk.wait_free(id);
        }
        // Programa externo, com falha, e um que não termina a linha.
        let (used, failed) = told(&desk, "ls /nao-existe-av", vec![id]);
        same(used, id);
        assert!(failed.exit_code.is_some_and(|code| code != 0) && failed.output.contains("/nao-existe-av"), "{name}: {:?}", failed.output);
        assert!(!failed.output.contains("usuário") && !failed.output.contains("7717"), "{name}: {:?}", failed.output);
        if reusable {
            desk.wait_free(id);
        }
        let (used, partial) = told(&desk, "printf 'sem fim de linha'; false", vec![id]);
        same(used, id);
        assert_eq!((partial.exit_code, partial.output.as_str()), (Some(1), "sem fim de linha"), "{name}");
        if reusable {
            desk.wait_free(id);
        }
        // Várias linhas coladas acabam na última.
        let (_, lines) = told(&desk, "echo um\nsleep 0.2\necho dois", vec![id]);
        assert_eq!((lines.exit_code, lines.output.as_str()), (Some(0), "um\ndois"), "{name}");
    }
}

#[test]
fn comando_que_vai_por_arquivo_tambem_informa_o_resultado() {
    for desk in desks(&["bash", "zsh", "sh", "dash"]) {
        let (_, seen) = told(&desk, "# comentário\nfor i in 1 2; do\n  echo \"linha $i\"\ndone\n(exit 7)", Vec::new());
        assert_eq!((seen.exit_code, seen.output.as_str()), (Some(7), "linha 1\nlinha 2"), "{:?}", desk.shell.program);
    }
}

/// No Linux o PowerShell só entra no teste, se estiver instalado: aqui vale a sintaxe dos avisos, e não o ConPTY.
#[test]
fn powershell_informa_o_resultado() {
    let Ok(program) = which::which("pwsh") else { return };
    let desk = Desk { shell: Shell { program: program.clone(), kind: ShellKind::PowerShell }, ..desk(program) };
    for (command, code, output) in [
        ("Write-Output 'a\"b'\nWrite-Output fim # comentário", 0, "a\"b\nfim"),
        ("/bin/sh -c 'echo saiu; exit 5'", 5, "saiu"),
        ("Write-Output antes; throw 'quebrou'", 1, "antes"),
    ] {
        let (_, seen) = told(&desk, command, Vec::new());
        assert_eq!(seen.exit_code, Some(code), "{command}: {}", seen.output);
        assert!(seen.output.starts_with(output) && !seen.output.contains("__av"), "{command}: {:?}", seen.output);
    }
}

/// Um `.bashrc` ou `.zshrc` que troca o que o daemon pôs no prompt não esconde o resultado.
#[test]
fn prompt_do_usuario_que_apaga_a_marca_ainda_informa_o_resultado() {
    for desk in desks(&["bash", "zsh"]) {
        std::fs::write(desk.dir.path().join("home/.bash_profile"), "PROMPT_COMMAND=\n").unwrap();
        std::fs::write(desk.dir.path().join("home/.zshrc"), "PROMPT_EOL_MARK=''\n").unwrap();
        let (_, seen) = told(&desk, "echo oi; false", Vec::new());
        assert_eq!((seen.exit_code, seen.output.as_str()), (Some(1), "oi"), "{:?}", desk.shell.program);
    }
}

#[test]
fn sem_fim_fica_rodando_e_interromper_fechar_ou_sair_encerra() {
    for desk in desks(&["bash", "zsh"]) {
        let name = desk.shell.program.display().to_string();
        let start = |command: &str| {
            let task = Uuid::new_v4();
            let request = RunRequest { report: Some(ReportTo { task_id: task, ..Default::default() }), ..desk.request(command, Vec::new()) };
            let id = desk.terms.run_in(&desk.shell, request, desk.env(), START_MAX).unwrap().0.id;
            (id, move |terms: &Terminals| terms.reports.list(task).remove(0))
        };
        // Um shell dentro do outro tem os próprios prompts, e não encerra o comando.
        let (id, seen) = start(&format!("echo servindo; {} -i", desk.shell.program.display()));
        desk.wait(id, "a saída", || seen(&desk.terms).output.contains("servindo"));
        std::thread::sleep(Duration::from_millis(700));
        desk.press(id, "echo dentro\r");
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!(seen(&desk.terms).state, State::Running, "{name}");
        desk.press(id, "exit 4\r");
        desk.wait(id, "o fim", || seen(&desk.terms).state == State::Done);
        assert_eq!(seen(&desk.terms).exit_code, Some(4), "{name}");

        let (id, seen) = start("echo antes; sleep 60");
        desk.wait(id, "a saída", || seen(&desk.terms).output.contains("antes") && !desk.terms.get(id).unwrap().pty.shell_in_front());
        desk.press(id, "\x03");
        desk.wait(id, "o fim", || seen(&desk.terms).state == State::Done);
        assert_eq!(seen(&desk.terms).exit_code, Some(130), "{name}");

        let (id, seen) = start("exit 3");
        desk.wait(id, "o fim", || seen(&desk.terms).state == State::Done);
        assert_eq!(seen(&desk.terms).exit_code, Some(3), "{name}");

        let (id, seen) = start("sleep 60");
        assert!(desk.terms.close(id));
        assert_eq!(seen(&desk.terms).state, State::Closed, "{name}");
    }
}

/// Um comando acompanhado, num terminal que ninguém mostra: a tarefa, o terminal e o comando na lista.
fn hidden<'a>(desk: &'a Desk, command: &str) -> (Uuid, Uuid, impl Fn() -> crate::terminal::report::PendingReport + use<'a>) {
    let task = Uuid::new_v4();
    let request = RunRequest { report: Some(ReportTo { task_id: task, auto: true, ..Default::default() }), ..desk.request(command, Vec::new()) };
    let id = desk.terms.run_in(&desk.shell, request, desk.env(), START_MAX).unwrap().0.id;
    (task, id, move || desk.terms.commands(task).remove(0))
}

#[test]
fn diz_quando_o_comando_espera_uma_senha_ou_ocupa_a_tela() {
    use crate::terminal::report::Needs;
    for desk in desks(&["bash", "zsh"]) {
        // Como o `sudo`: outro programa desliga o eco e lê uma linha.
        let ask = av_fake_cli::sh(&desk.dir.path().join("pede"), "stty -echo\nprintf 'senha: '\nread -r x\nstty echo\necho \"li $x\"");
        let (_, id, seen) = hidden(&desk, &ask.display().to_string());
        desk.wait(id, "a senha", || seen().needs == Some(Needs::Password));
        desk.press(id, "segredo\r");
        desk.wait(id, "o fim", || seen().state == State::Done);
        assert_eq!((seen().needs, seen().output.contains("li segredo")), (None, true), "{:?}", seen().output);

        let (_, id, seen) = hidden(&desk, "printf '\\033[?1049h'; sleep 1; printf '\\033[?1049l'; sleep 1; echo fim");
        desk.wait(id, "a tela cheia", || seen().needs == Some(Needs::Screen));
        desk.wait(id, "a saída dela", || seen().state == State::Running && seen().needs.is_none());
        desk.wait(id, "o fim", || seen().state == State::Done);
        assert!(seen().elapsed_ms >= 2_000, "{}", seen().elapsed_ms);
        // Um comando comum não espera nada.
        let (_, id, seen) = hidden(&desk, "sleep 0.6");
        desk.wait(id, "o começo", || !desk.terms.get(id).unwrap().pty.shell_in_front());
        assert_eq!(seen().needs, None);
    }
}

#[test]
fn parar_pela_conversa_interrompe_so_o_comando_dela_e_nao_o_envia() {
    for desk in desks(&["bash", "zsh"]) {
        let (task, id, seen) = hidden(&desk, "echo antes; sleep 60");
        desk.wait(id, "o sleep", || seen().output.contains("antes") && !desk.terms.get(id).unwrap().pty.shell_in_front());
        assert!(!desk.terms.stop_command(Uuid::new_v4(), seen().id), "a conversa errada");
        assert!(desk.terms.stop_command(task, seen().id));
        desk.wait(id, "o fim", || seen().state == State::Done);
        assert_eq!((seen().exit_code, seen().stopped, seen().held), (Some(130), true, true));
        assert!(desk.terms.reports.take(task).is_none());
        // Já acabou: o Ctrl+C não cai no que o usuário fizer depois.
        assert!(!desk.terms.stop_command(task, seen().id));
        desk.wait_free(id);
    }
}

#[test]
fn terminal_escondido_fecha_parado_e_o_que_alguem_viu_fica() {
    for desk in desks(&["bash", "zsh"]) {
        let (_, idle, seen) = hidden(&desk, "true");
        desk.wait(idle, "o fim", || seen().state == State::Done);
        desk.wait_free(idle);
        let shown = desk.open();
        desk.terms.close_forgotten(Duration::from_secs(60));
        assert_eq!(desk.terms.list().len(), 2, "ainda não passou o prazo");
        assert_eq!(desk.run_preferring("sleep 60", vec![shown]).0, shown);
        let (_, busy, running) = hidden(&desk, "sleep 60");
        assert_eq!(busy, idle, "o escondido é reaproveitado");
        desk.wait(busy, "o sleep", || !desk.terms.get(busy).unwrap().pty.shell_in_front());
        desk.terms.close_forgotten(Duration::ZERO);
        assert_eq!((desk.terms.list().len(), running().state), (2, State::Running), "com um comando rodando ele não fecha");
        desk.press(busy, "\x03");
        desk.wait_free(busy);
        desk.terms.close_forgotten(Duration::ZERO);
        assert_eq!(desk.terms.list().iter().map(|t| t.id).collect::<Vec<_>>(), [shown], "o aberto pelo usuário fica");
        let (_, seen_by_user, _) = hidden(&desk, "true");
        desk.terms.get(seen_by_user).unwrap().shown();
        desk.wait_free(seen_by_user);
        desk.terms.close_forgotten(Duration::ZERO);
        assert_eq!(desk.terms.list().len(), 2);
    }
}

/// O fish faz esta pergunta a cada prompt, e esperaria 10 s por ela num terminal que ninguém mostra.
#[test]
fn sem_cliente_o_daemon_responde_quem_e_o_terminal() {
    for desk in desks(&["bash", "zsh"]) {
        let ask = av_fake_cli::sh(&desk.dir.path().join("pergunta"), "stty raw -echo min 0 time 30\nprintf 'a\\033[0cb'\nx=$(dd bs=7 count=1 2>/dev/null | od -An -c)\nstty sane\necho \"veio $x\"");
        let (_, id, seen) = hidden(&desk, &ask.display().to_string());
        desk.wait(id, "o fim", || seen().state == State::Done);
        assert!(seen().output.contains("? 1 ; 2 c") || seen().output.contains("?   1   ;   2   c"), "{:?}", seen().output);
        assert!(!desk.output(id).contains("\x1b[0c"), "quem se conectar depois não responde de novo");
    }
}
