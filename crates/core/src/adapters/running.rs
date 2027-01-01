//! Os comandos que um processo vivo está rodando e o fim da saída de cada um, para o app mostrar o que roda em segundo
//! plano (ADR 0063) e a última linha do comando que segura o agent (ADR 0086).
//!
//! - **Só em memória**: morre com o processo da CLI. Nada daqui vai para o log, o banco ou o barramento.
//! - Cada CLI conta a saída de um jeito: o Codex manda pedaços, o Oh My Pi manda o texto inteiro a cada mudança, e o Claude
//!   Code e o Antigravity gravam um arquivo, que só é lido quando alguém pede ([`crate::manager`]).
//! - **O caminho do arquivo vem da CLI, nunca do texto do agent**, e o nome dele tem de ser o do comando. Em primeiro plano o
//!   Claude Code só diz o id do comando (`task_started`): a pasta sai da sessão dele ([`claude_tasks_dir`]).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::model::BackgroundTask;

/// Quanto do fim da saída fica guardado e vai para o app.
pub(crate) const MAX_OUTPUT: usize = 64 * 1024;
/// Comandos acompanhados por processo. Uma chamada interrompida pode ficar sem fim: a mais antiga sai.
const MAX_COMMANDS: usize = 100;

/// O registro de um processo, dividido entre quem lê a CLI e quem responde ao app.
#[derive(Debug, Clone, Default)]
pub(crate) struct Running(Arc<Mutex<Vec<Command>>>, Arc<Mutex<Option<PathBuf>>>);

#[derive(Debug, Clone)]
struct Command {
    /// O id da chamada no log.
    call: String,
    /// O id na lista do segundo plano; `None` em primeiro plano.
    task: Option<String>,
    text: String,
    output: Output,
}

/// De onde sai a saída de um comando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Output {
    /// O fim do texto, e se o começo ficou de fora.
    Text { tail: String, cut: bool },
    File(PathBuf),
}

impl Default for Output {
    fn default() -> Self {
        Output::Text { tail: String::new(), cut: false }
    }
}

impl Running {
    fn with<T>(&self, run: impl FnOnce(&mut Vec<Command>) -> T) -> T {
        run(&mut self.0.lock().unwrap_or_else(|p| p.into_inner()))
    }

    fn change(&self, call: &str, change: impl FnOnce(&mut Command)) {
        self.with(|all| {
            if let Some(command) = all.iter_mut().find(|c| c.call == call) {
                change(command);
            }
        });
    }

    pub(crate) fn start(&self, call: &str, text: &str) {
        self.with(|all| {
            all.retain(|c| c.call != call);
            if all.len() >= MAX_COMMANDS {
                all.remove(0);
            }
            all.push(Command { call: call.to_owned(), task: None, text: text.to_owned(), output: Output::default() });
        });
    }

    /// Mais um pedaço da saída.
    pub(crate) fn append(&self, call: &str, piece: &str) {
        self.change(call, |c| {
            if let Output::Text { tail, cut } = &mut c.output {
                tail.push_str(piece);
                *cut |= keep_tail(tail);
            }
        });
    }

    /// A saída inteira até agora.
    pub(crate) fn replace(&self, call: &str, text: &str) {
        self.change(call, |c| {
            let from = text.ceil_char_boundary(text.len().saturating_sub(MAX_OUTPUT));
            c.output = Output::Text { tail: text[from..].to_owned(), cut: from > 0 };
        });
    }

    /// O comando passou para o segundo plano, com o id `task`.
    pub(crate) fn detach(&self, call: &str, task: &str, file: Option<PathBuf>) {
        self.change(call, |c| {
            c.task = Some(task.to_owned());
            if let Some(file) = file {
                c.output = Output::File(file);
            }
        });
    }

    pub(crate) fn end(&self, call: &str) {
        self.with(|all| all.retain(|c| c.call != call));
    }

    /// Só os comandos de `tasks` seguem no segundo plano. Os de primeiro plano ficam.
    pub(crate) fn keep_tasks(&self, tasks: &[BackgroundTask]) {
        self.with(|all| all.retain(|c| c.task.as_ref().is_none_or(|t| tasks.iter().any(|b| b.task_id == *t))));
    }

    pub(crate) fn end_task(&self, task: &str) {
        self.with(|all| all.retain(|c| c.task.as_deref() != Some(task)));
    }

    /// Os que estão em segundo plano, para a CLI que não tem uma lista própria.
    pub(crate) fn tasks(&self) -> Vec<BackgroundTask> {
        self.with(|all| {
            all.iter()
                .filter_map(|c| Some(BackgroundTask { task_id: c.task.clone()?, kind: Some("local_bash".into()), description: Some(c.text.clone()) }))
                .collect()
        })
    }

    /// O comando e a origem da saída, por um id do segundo plano ou pelo da chamada que está rodando.
    pub(crate) fn get(&self, id: &str) -> Option<(String, Output)> {
        self.with(|all| {
            let found = all.iter().find(|c| c.task.as_deref() == Some(id)).or_else(|| all.iter().find(|c| c.call == id));
            found.map(|c| (c.text.clone(), c.output.clone()))
        })
    }

    /// O comando de primeiro plano `call` grava a saída no arquivo do id `task`, na pasta da sessão.
    fn claude_file(&self, call: &str, task: &str) {
        let dir = self.1.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some(dir) = dir.filter(|_| safe(task)) {
            self.change(call, |c| c.output = Output::File(dir.join(format!("{task}.output"))));
        }
    }

    /// Uma linha do Claude Code. O fim de um comando em segundo plano vem na lista ([`Running::keep_tasks`]).
    pub(crate) fn claude_line(&self, v: &Value) {
        let parts = || v["message"]["content"].as_array().into_iter().flatten();
        match v["type"].as_str() {
            Some("system") if v["subtype"] == "init" => {
                if let (Some(cwd), Some(session)) = (v["cwd"].as_str(), v["session_id"].as_str()) {
                    *self.1.lock().unwrap_or_else(|p| p.into_inner()) = claude_tasks_dir(cwd, session);
                }
            }
            Some("system") if v["subtype"] == "task_started" && v["is_backgrounded"] != true && v["task_type"] == "local_bash" => {
                if let (Some(call), Some(task)) = (v["tool_use_id"].as_str(), v["task_id"].as_str()) {
                    self.claude_file(call, task);
                }
            }
            Some("assistant") => {
                for part in parts().filter(|p| p["type"] == "tool_use") {
                    if let (Some(id), Some("Bash" | "PowerShell"), Some(command)) = (part["id"].as_str(), part["name"].as_str(), part["input"]["command"].as_str()) {
                        self.start(id, command);
                    }
                }
            }
            Some("user") => {
                let result = &v["tool_use_result"];
                for call in parts().filter(|p| p["type"] == "tool_result").filter_map(|p| p["tool_use_id"].as_str()) {
                    match result["backgroundTaskId"].as_str() {
                        Some(task) => {
                            let file = result["backgroundOutputPath"].as_str().map(PathBuf::from).filter(|p| named(p, task, "output"));
                            self.detach(call, task, file);
                        }
                        None => self.end(call),
                    }
                }
            }
            _ => {}
        }
    }

    /// Uma linha do Oh My Pi. `true`: a lista do segundo plano mudou, e a CLI não tem um aviso para isso.
    pub(crate) fn omp_line(&self, v: &Value) -> bool {
        let call = v["toolCallId"].as_str().unwrap_or_default();
        match v["type"].as_str() {
            Some("tool_execution_start") if v["toolName"] == "bash" => {
                self.start(call, v["args"]["command"].as_str().unwrap_or_default());
                false
            }
            Some("tool_execution_update") => {
                let parts = v["partialResult"]["content"].as_array().into_iter().flatten();
                self.replace(call, &parts.filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n"));
                false
            }
            Some("tool_execution_end") => {
                let job = &v["result"]["details"]["async"];
                match job["jobId"].as_str().filter(|_| job["state"] == "running") {
                    Some(task) => self.detach(call, task, None),
                    None => self.end(call),
                }
                job["state"] == "running"
            }
            Some("message_end") if v["message"]["customType"] == "async-result" => {
                for task in v["message"]["details"]["jobs"].as_array().into_iter().flatten().filter_map(|j| j["jobId"].as_str()) {
                    self.end_task(task);
                }
                true
            }
            _ => false,
        }
    }

    /// A lista do segundo plano do Antigravity: o id é `<conversa>/<tarefa>`, e a saída fica na pasta da conversa.
    pub(crate) fn agy_tasks(&self, tasks: &[BackgroundTask], home: Option<&Path>) {
        self.keep_tasks(tasks);
        for task in tasks.iter().filter(|t| t.kind.as_deref() == Some("run_command")) {
            if self.get(&task.task_id).is_some() {
                continue;
            }
            let file = home.zip(task.task_id.split_once('/')).filter(|(_, (conversation, name))| safe(conversation) && safe(name)).map(
                |(home, (conversation, name))| home.join("brain").join(conversation).join(".system_generated").join("tasks").join(format!("{name}.log")),
            );
            self.start(&task.task_id, task.description.as_deref().unwrap_or_default());
            self.detach(&task.task_id, &task.task_id, file);
        }
    }
}

/// Um id que pode virar nome de arquivo.
fn safe(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Onde o Claude Code grava a saída dos comandos de uma sessão enquanto eles rodam: `<tmp>/claude-<uid>/<pasta>/<sessão>/tasks`.
/// A CLI não documenta isso (conferido na 2.1.358, no Linux). Se ela mudar, o arquivo não existe e a saída só não aparece.
fn claude_tasks_dir(cwd: &str, session: &str) -> Option<PathBuf> {
    #[cfg(unix)]
    // SAFETY: `getuid` não recebe nada e nunca falha.
    let owner = format!("claude-{}", unsafe { libc::getuid() });
    // PENDENTE: não conferido no Windows.
    #[cfg(windows)]
    let owner = "claude";
    // A CLI troca cada unidade UTF-16: um emoji vira dois `-`.
    let folder: String = cwd.chars().flat_map(|c| std::iter::repeat_n(if c.is_ascii_alphanumeric() { c } else { '-' }, c.len_utf16())).collect();
    let tmp = std::env::var_os("CLAUDE_CODE_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    safe(session).then(|| tmp.join(owner).join(folder).join(session).join("tasks"))
}

/// O arquivo é o do comando (`<id>.<ext>`), num caminho absoluto deste computador.
fn named(path: &Path, task: &str, ext: &str) -> bool {
    let text = path.to_string_lossy();
    path.is_absolute() && !text.starts_with("//") && !text.starts_with("\\\\") && path.file_name().is_some_and(|n| n.to_str() == Some(&format!("{task}.{ext}")))
}

/// Deixa só o fim do texto. `true` se cortou. Corta com folga, para não mover o texto a cada linha nova.
fn keep_tail(text: &mut String) -> bool {
    if text.len() <= MAX_OUTPUT * 2 {
        return false;
    }
    let from = text.ceil_char_boundary(text.len() - MAX_OUTPUT);
    text.drain(..from);
    true
}

/// O texto sem as sequências de terminal, com cada linha como ela ficou na tela: um `\r` sozinho (barra de progresso)
/// recomeça a linha.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut line = 0;
    let mut back = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                // A troca de alfabeto (`ESC ( B`, que o `tput sgr0` manda).
                Some(' '..='/') => while chars.next().is_some_and(|c| (' '..='/').contains(&c)) {},
                _ => {}
            },
            // O `\r` no fim do texto ou da linha não apaga nada.
            '\r' if chars.peek().is_some_and(|c| !matches!(c, '\n' | '\r')) => out.truncate(line),
            '\n' => {
                out.push('\n');
                line = out.len();
                back = 0;
            }
            // O `\b` do spinner (`|\b/\b-`) só volta: quem apaga é o texto que vem depois.
            '\u{8}' => back += 1,
            c if c.is_control() && c != '\t' => {}
            c => {
                for _ in 0..std::mem::take(&mut back) {
                    if c != '\t' && out.len() > line {
                        out.pop();
                    }
                }
                out.push(c);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(running: &Running, task: &str) -> (String, bool) {
        match running.get(task).unwrap().1 {
            Output::Text { tail, cut } => (tail, cut),
            Output::File(path) => panic!("arquivo {path:?}"),
        }
    }

    #[test]
    fn guarda_so_o_fim_da_saida() {
        let r = Running::default();
        r.start("c", "cmd");
        r.detach("c", "t", None);
        r.append("c", "ã\n");
        assert_eq!(text(&r, "t"), ("ã\n".into(), false));
        for _ in 0..3 {
            r.append("c", &"é".repeat(MAX_OUTPUT / 2));
        }
        let (tail, cut) = text(&r, "t");
        assert!(cut && tail.len() <= MAX_OUTPUT * 2 && !tail.contains('ã'));
        r.replace("c", &"é".repeat(MAX_OUTPUT));
        assert_eq!(text(&r, "t").0.len(), MAX_OUTPUT);
        r.end_task("t");
        assert!(r.get("t").is_none());
    }

    #[test]
    fn claude_liga_o_comando_ao_arquivo_da_cli() {
        let r = Running::default();
        let call = |id: &str| json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": id, "name": "Bash", "input": { "command": "npm run build" } }] } });
        let done = |id: &str, extra: Value| json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": id }] }, "tool_use_result": extra });
        let dir = std::env::temp_dir();
        r.claude_line(&call("a"));
        assert!(r.get("b1").is_none(), "em primeiro plano não está na lista");
        r.claude_line(&done("a", json!({ "backgroundTaskId": "b1", "backgroundOutputPath": dir.join("b1.output") })));
        assert_eq!(r.get("b1"), Some(("npm run build".into(), Output::File(dir.join("b1.output")))));
        // Um arquivo que não é o do comando não é lido.
        r.claude_line(&call("c"));
        r.claude_line(&done("c", json!({ "backgroundTaskId": "b2", "backgroundOutputPath": dir.join("outro.txt") })));
        assert_eq!(text(&r, "b2"), (String::new(), false));
        r.claude_line(&call("d"));
        r.claude_line(&done("d", json!({ "stdout": "ok" })));
        r.keep_tasks(&[BackgroundTask { task_id: "b1".into(), kind: None, description: None }]);
        assert_eq!(r.with(|all| all.len()), 1);
    }

    #[test]
    fn claude_em_primeiro_plano_acha_o_arquivo_pela_sessao_e_pelo_id_do_comando() {
        let r = Running::default();
        let started = |call: &str, task: &str, extra: Value| {
            let mut v = json!({ "type": "system", "subtype": "task_started", "task_id": task, "tool_use_id": call, "is_backgrounded": false, "task_type": "local_bash" });
            v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            v
        };
        let call = |id: &str| json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": id, "name": "Bash", "input": { "command": "cargo test" } }] } });
        r.claude_line(&json!({ "type": "system", "subtype": "init", "cwd": "/home/eu/meu.proj", "session_id": "s-1" }));
        for id in ["a", "b", "c", "d"] {
            r.claude_line(&call(id));
        }
        r.claude_line(&started("a", "b1", json!({})));
        let Some((command, Output::File(file))) = r.get("a") else { panic!("sem arquivo") };
        assert_eq!(command, "cargo test");
        assert!(file.ends_with("-home-eu-meu-proj/s-1/tasks/b1.output"), "{file:?}");
        // Um id que sairia da pasta, o que não é comando e o que já foi para o segundo plano não ganham arquivo por aqui.
        r.claude_line(&started("b", "../x", json!({})));
        r.claude_line(&started("c", "b3", json!({ "task_type": "local_agent" })));
        r.claude_line(&started("d", "b4", json!({ "is_backgrounded": true })));
        for id in ["b", "c", "d"] {
            assert_eq!(text(&r, id), (String::new(), false));
        }
        assert!(r.tasks().is_empty(), "primeiro plano não entra na lista do segundo");
        r.claude_line(&json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "a" }] }, "tool_use_result": { "stdout": "ok" } }));
        assert!(r.get("a").is_none());
    }

    #[test]
    fn antigravity_so_monta_caminho_dentro_da_conversa() {
        let r = Running::default();
        let task = |id: &str| BackgroundTask { task_id: id.into(), kind: Some("run_command".into()), description: Some("sleep 9".into()) };
        r.agy_tasks(&[task("conv-1/task-3"), task("../x/task-4"), task("conv/../../x")], Some(Path::new("/h")));
        assert_eq!(r.get("conv-1/task-3"), Some(("sleep 9".into(), Output::File("/h/brain/conv-1/.system_generated/tasks/task-3.log".into()))));
        for id in ["../x/task-4", "conv/../../x"] {
            assert_eq!(text(&r, id), (String::new(), false));
        }
        r.agy_tasks(&[], None);
        assert!(r.get("conv-1/task-3").is_none());
    }

    #[test]
    fn oh_my_pi_lista_o_comando_que_passou_para_o_segundo_plano() {
        let r = Running::default();
        let update = |text: &str| json!({ "type": "tool_execution_update", "toolCallId": "c", "partialResult": { "content": [{ "type": "text", "text": text }] } });
        r.omp_line(&json!({ "type": "tool_execution_start", "toolCallId": "c", "toolName": "bash", "args": { "command": "make" } }));
        r.omp_line(&update("1\n"));
        assert!(r.tasks().is_empty());
        assert!(r.omp_line(&json!({ "type": "tool_execution_end", "toolCallId": "c", "result": { "details": { "async": { "state": "running", "jobId": "sh-1" } } } })));
        // A CLI segue contando a saída depois do fim da chamada.
        r.omp_line(&update("1\n2\n"));
        assert_eq!(r.tasks()[0].task_id, "sh-1");
        assert_eq!(r.get("sh-1").unwrap().0, "make");
        assert_eq!(text(&r, "sh-1").0, "1\n2\n");
        assert!(r.omp_line(&json!({ "type": "message_end", "message": { "customType": "async-result", "details": { "jobs": [{ "jobId": "sh-1" }] } } })));
        assert!(r.tasks().is_empty());
    }

    #[test]
    fn texto_como_ficou_na_tela() {
        assert_eq!(plain("\u{1b}[32mok\u{1b}[0m\r\n10%\r50%\r100%\nfim\r"), "ok\n100%\nfim");
        assert_eq!(plain("baixando |\u{8}/\u{8}-\u{8}ok\n\u{8}fim 10%\u{8}\u{8}\u{8}99%"), "baixando ok\nfim 99%");
        assert_eq!(plain("\u{1b}[1mok\u{1b}(B\u{1b}[m fim"), "ok fim");
        assert_eq!(plain("\u{1b}]0;titulo\u{7}a\u{1b}]8;;x\u{1b}\\b\u{8}\tc"), "ab\tc");
    }
}
