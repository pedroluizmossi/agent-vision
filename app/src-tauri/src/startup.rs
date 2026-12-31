//! O que o app faz quando não consegue abrir: diz o motivo no stderr, no log e, no Linux, numa notificação. Aberto pelo
//! menu, ele não tem terminal, e sem a notificação só pareceria não ter reagido ao clique.
//!
//! No Linux, o display X11 é conferido antes do Tauri (`check_display`): o `tauri-runtime-cef` só roda em X11, também
//! numa sessão Wayland, e sem ele o GTK falha sem dizer qual `DISPLAY` tentou, ou espera para sempre um que não responde.
//!
//! - **Quem decide é o `XOpenDisplay` da própria libX11**, o mesmo que o GTK chama. Nada aqui interpreta o `DISPLAY` nem
//!   procura o socket: endereço TCP, socket por caminho e autorização ficam com ela, para as duas respostas não divergirem.
//! - **A conexão da conferência só fecha depois que o GTK abre a dele**: um servidor sem outros clientes reinicia, ou
//!   termina (`-terminate`, comum no XWayland sob demanda), quando o último sai.
//! - Na dúvida (sem libX11, sem thread), o app segue e o GTK decide.
//! - **O que pode falhar roda antes do Tauri**, também a configuração do daemon (`daemon_config`, no `main.rs`): um erro no
//!   `setup` vira um panic, e encerrar o CEF no meio da abertura pode derrubar o processo.
//! - **Abrir o app de novo não é falha** (`already_open`): o CEF avisa a instância que já está no ar e se recusa a iniciar.
//! - **A notificação vem por último e tem prazo**: ela vai pelo D-Bus, que também pode faltar, e nunca segura o erro.

use std::process::ExitCode;

/// Onde está o detalhe, para a notificação.
#[cfg(target_os = "linux")]
fn log_hint() -> String {
    av_daemon::logging::active().map(|log| format!(" O detalhe está em {}.", log.path.display())).unwrap_or_default()
}

/// Conta que o app não abriu e devolve o código de saída. `reason` é a frase para a pessoa; `detail`, o erro técnico.
pub fn fail(reason: &str, detail: Option<&dyn std::fmt::Debug>) -> ExitCode {
    eprintln!("erro: o agent-vision não abriu. {reason}");
    match detail {
        Some(detail) => {
            eprintln!("detalhe: {detail:?}");
            tracing::error!(?detail, "o app não abriu: {reason}");
        }
        None => tracing::error!("o app não abriu: {reason}"),
    }
    #[cfg(target_os = "linux")]
    if let Err(e) = linux::notify("O agent-vision não abriu", &format!("{reason}{}", detail.map(|_| log_hint()).unwrap_or_default())) {
        tracing::warn!("não deu para mostrar a notificação do erro: {e}");
    }
    ExitCode::FAILURE
}

/// O `build` falhou porque o app já está aberto? O CEF passou o pedido para a primeira instância, e o erro do Tauri é o
/// mesmo de um CEF que não iniciou: só o código de saída os separa.
pub fn already_open(error: &tauri::Error) -> bool {
    use tauri_runtime_cef::cef::{get_exit_code, sys::cef_resultcode_t::CEF_RESULT_CODE_NORMAL_EXIT_PROCESS_NOTIFIED};
    // Nos outros erros o CEF nem chegou a iniciar, e o código só vale depois disso.
    matches!(error, tauri::Error::Runtime(tauri_runtime::Error::WebviewRuntimeNotInstalled))
        && get_exit_code() == CEF_RESULT_CODE_NORMAL_EXIT_PROCESS_NOTIFIED as i32
}

/// Nenhum daemon subiu, nem o embutido, com a janela já aberta: ela só mostraria "daemon offline", sem o motivo.
pub fn daemon_failed(error: &anyhow::Error) {
    tracing::error!("o daemon não subiu: {error:#}");
    #[cfg(target_os = "linux")]
    if let Err(e) = linux::notify("O daemon do agent-vision não subiu", &format!("{error:#}.{}", log_hint())) {
        tracing::warn!("não deu para mostrar a notificação do erro: {e}");
    }
}

#[cfg(target_os = "linux")]
pub use linux::check_display;

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::{CStr, CString, OsStr};
    use std::sync::mpsc;
    use std::time::Duration;

    use x11_dl::xlib::{self, Xlib};

    /// Folga para o XWayland, que alguns compositores só sobem na primeira conexão, e para um display remoto lento.
    const DISPLAY_WAIT: Duration = Duration::from_secs(10);
    /// O serviço de notificações pode estar travado, e o app já vai fechar.
    const NOTIFY_WAIT: Duration = Duration::from_secs(5);

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Problem {
        /// Ninguém escutando, endereço inválido ou acesso negado.
        Refused,
        /// Aceitou a conexão e não respondeu dentro do prazo.
        Silent,
    }

    /// Uma conexão com o display, fechada no `drop`.
    pub struct Connection {
        xlib: Xlib,
        display: *mut xlib::Display,
    }

    // SAFETY: a conexão tem um dono só e muda de thread uma vez, depois de aberta; nunca é usada por duas ao mesmo tempo.
    unsafe impl Send for Connection {}

    impl Drop for Connection {
        fn drop(&mut self) {
            // SAFETY: `display` veio do `XOpenDisplay`, não é nulo e só é fechado aqui.
            unsafe { (self.xlib.XCloseDisplay)(self.display) };
        }
    }

    /// Confere o display do ambiente. O erro é a frase que a pessoa lê; a conexão deve viver até o GTK abrir a dele, e
    /// falta quando não deu para perguntar.
    pub fn check_display() -> Result<Option<Connection>, String> {
        probe(None, DISPLAY_WAIT).map_err(|problem| explain(std::env::var_os("DISPLAY").as_deref(), problem))
    }

    fn explain(display: Option<&OsStr>, problem: Problem) -> String {
        let display = display.filter(|d| !d.is_empty()).map(|d| d.to_string_lossy());
        let cause = match (problem, display) {
            (_, None) => "A variável DISPLAY não está definida.".to_string(),
            (Problem::Refused, Some(d)) => format!("Não deu para conectar ao display X11 (DISPLAY={d})."),
            (Problem::Silent, Some(d)) => format!("O display X11 não respondeu (DISPLAY={d})."),
        };
        format!("{cause} O app precisa do X11 ou, numa sessão Wayland, do XWayland.")
    }

    /// Conecta ao display (`None`: o do ambiente). Numa thread porque o `XOpenDisplay` não tem prazo; a que ficar presa
    /// termina com o processo, que fecha em seguida.
    fn probe(display: Option<CString>, wait: Duration) -> Result<Option<Connection>, Problem> {
        let (tx, rx) = mpsc::channel();
        let ask = move || {
            let _ = tx.send(open_display(display.as_deref()));
        };
        if std::thread::Builder::new().name("display".into()).spawn(ask).is_err() {
            return Ok(None);
        }
        match rx.recv_timeout(wait) {
            Ok(answer) => answer,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(Problem::Silent),
            Err(mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        }
    }

    fn open_display(display: Option<&CStr>) -> Result<Option<Connection>, Problem> {
        let Ok(xlib) = Xlib::open() else { return Ok(None) };
        // SAFETY: o nome é nulo (a libX11 lê `DISPLAY`) ou um texto terminado em NUL que vive durante a chamada.
        let display = unsafe { (xlib.XOpenDisplay)(display.map_or(std::ptr::null(), CStr::as_ptr)) };
        if display.is_null() { Err(Problem::Refused) } else { Ok(Some(Connection { xlib, display })) }
    }

    /// Pelo D-Bus, que não depende do X11. O GNOME tira a notificação de um app quando o processo que a mandou termina,
    /// o que aqui é logo em seguida, e reconhece o app pela dica `desktop-entry` ou pelo `<appname>.desktop`: por isso
    /// ela vai sem a dica e com um nome diferente do `agent-vision.desktop`.
    pub fn notify(summary: &str, reason: &str) -> Result<(), String> {
        let mut notification = notify_rust::Notification::new();
        notification
            .appname("agent-vision (app)")
            .summary(summary)
            .body(reason)
            .icon("dialog-error")
            .urgency(notify_rust::Urgency::Critical);
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("notificacao".into())
            .spawn(move || {
                let _ = tx.send(notification.show().map(drop).map_err(|e| e.to_string()));
            })
            .map_err(|e| e.to_string())?;
        rx.recv_timeout(NOTIFY_WAIT).map_err(|e| e.to_string())?
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::net::UnixListener;

        fn socket(dir: &tempfile::TempDir) -> (std::path::PathBuf, CString) {
            let path = dir.path().join("x");
            let name = CString::new(path.as_os_str().as_bytes()).unwrap();
            (path, name)
        }

        #[test]
        fn a_mensagem_diz_qual_display_falhou_e_o_que_o_app_precisa() {
            let refused = explain(Some(OsStr::new(":99")), Problem::Refused);
            assert!(refused.contains("DISPLAY=:99") && refused.contains("XWayland"), "{refused}");
            let silent = explain(Some(OsStr::new("host:0")), Problem::Silent);
            assert!(silent.contains("não respondeu (DISPLAY=host:0)"), "{silent}");
            for unset in [None, Some(OsStr::new(""))] {
                let text = explain(unset, Problem::Refused);
                assert!(text.contains("DISPLAY não está definida"), "{text}");
            }
        }

        // A libxcb aceita o caminho do socket no lugar do `DISPLAY`, o que deixa os testes longe dos displays reais.

        #[test]
        fn socket_sem_ninguem_escutando_e_recusado() {
            let dir = tempfile::tempdir().unwrap();
            let (path, name) = socket(&dir);
            drop(UnixListener::bind(path).unwrap());
            assert_eq!(probe(Some(name), Duration::from_secs(10)).err(), Some(Problem::Refused));
        }

        #[test]
        fn socket_que_aceita_e_nao_responde_para_no_prazo() {
            let dir = tempfile::tempdir().unwrap();
            let (path, name) = socket(&dir);
            let listener = UnixListener::bind(path).unwrap();
            assert_eq!(probe(Some(name), Duration::from_millis(500)).err(), Some(Problem::Silent));
            // A conexão chegou mesmo: sem isto, um caminho que a libxcb não entendesse pareceria silêncio.
            listener.set_nonblocking(true).unwrap();
            listener.accept().unwrap();
        }
    }
}
