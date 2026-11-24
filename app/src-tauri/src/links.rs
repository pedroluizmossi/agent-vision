//! Abre links externos (issues, work items) no navegador padrão do sistema.

use std::process::{Command, Stdio};

/// Só `https://`, sem espaços nem caracteres de controle: o endereço vai como argumento para
/// o abridor do sistema, e nada além de páginas web deve sair por aqui.
fn valid(url: &str) -> bool {
    url.starts_with("https://")
        && url.len() <= 2048
        && !url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"')
}

#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !valid(&url) {
        return Err("endereço não permitido".into());
    }
    #[cfg(target_os = "linux")]
    let mut command = Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = Command::new("explorer");
    command
        .arg(&url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| format!("não foi possível abrir o navegador: {e}"))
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
}
