//! Abre links externos (issues, work items) e o endereço local de um serviço (a porta que ele
//! anunciou no log) no navegador padrão do sistema.

use std::process::{Command, Stdio};

/// `https://`, ou `http://` só em host local (`localhost`, `127.0.0.1`, `[::1]`, com porta opcional),
/// sem espaços nem caracteres de controle: o endereço vai como argumento para o abridor do sistema,
/// e nada além de páginas web deve sair por aqui.
fn valid(url: &str) -> bool {
    let scheme_ok = url.starts_with("https://")
        || url.strip_prefix("http://").is_some_and(|rest| {
            let authority = &rest[..rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len())];
            let host = match authority.strip_prefix("[::1]") {
                Some(port) => ("[::1]", port),
                None => authority.split_once(':').map_or((authority, ""), |(h, _)| (h, &authority[h.len()..])),
            };
            let port_ok = host.1.is_empty()
                || host.1.strip_prefix(':').is_some_and(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()));
            matches!(host.0, "localhost" | "127.0.0.1" | "[::1]") && port_ok
        });
    scheme_ok && url.len() <= 2048 && !url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"')
}

#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !valid(&url) {
        return Err("endereço não permitido".into());
    }
    open(url.as_ref()).map_err(|e| format!("não foi possível abrir o navegador: {e}"))
}

/// Entrega um endereço ou uma pasta ao programa padrão do sistema. Quem chama confere o alvo antes.
pub(crate) fn open(target: &std::ffi::OsStr) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    let mut command = Command::new("xdg-open");
    #[cfg(target_os = "windows")]
    let mut command = Command::new("explorer");
    // O navegador recebe o ambiente de antes do app: com o `GDK_BACKEND=x11` do CEF, o Firefox em Wayland não acha a
    // janela que já está aberta e sobe outra.
    for (key, value) in av_core::process::restored_env() {
        match value {
            Some(value) => command.env(key, value),
            None => command.env_remove(key),
        };
    }
    command
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        // Sem o `wait`, cada link deixaria um processo zumbi até o app fechar.
        .map(|mut child| {
            std::thread::spawn(move || child.wait());
        })
}

#[cfg(test)]
mod tests {
    #[test]
    fn so_aceita_https_sem_espacos() {
        assert!(super::valid("https://github.com/dono/app/issues/12"));
        assert!(!super::valid("http://exemplo.com"));
        assert!(!super::valid("file:///etc/passwd"));
        assert!(!super::valid("https://a.com/ --flag"));
        assert!(!super::valid("https://a.com/\"x"));
    }

    #[test]
    fn http_so_em_host_local() {
        assert!(super::valid("http://localhost"));
        assert!(super::valid("http://localhost:8080"));
        assert!(super::valid("http://127.0.0.1:8080/actuator"));
        assert!(super::valid("http://[::1]"));
        assert!(super::valid("http://[::1]:9000/"));
        assert!(!super::valid("http://localhost.exemplo.com:8080"));
        assert!(!super::valid("http://localhost@exemplo.com"));
        assert!(!super::valid("http://localhost:"));
        assert!(!super::valid("http://localhost:80x"));
        assert!(!super::valid("http://[::1]:"));
        assert!(!super::valid("http://[::1]:999999"));
        assert!(!super::valid("http://127.0.0.2/"));
    }

    #[test]
    fn rejeita_comprimento_controle_e_esquemas_invalidos() {
        assert!(!super::valid("javascript:alert(1)"));
        assert!(!super::valid("https://a.com/\nfoo"));
        assert!(!super::valid("https://a.com/\rfoo"));
        assert!(!super::valid("https://a.com/\0foo"));

        let prefix = "https://exemplo.com/";
        let limite = format!("{prefix}{}", "a".repeat(2048 - prefix.len()));
        assert_eq!(limite.len(), 2048);
        assert!(super::valid(&limite));
        assert!(!super::valid(&format!("{limite}a")));
    }
}
