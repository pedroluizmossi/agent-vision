//! A janela aparece já com a cara do tema, sem passar pela cor do GTK nem pelo branco do Chromium: um clarão, sobretudo no tema
//! escuro.
//!
//! - **Ela nasce escondida e a página pede para mostrá-la** ([`page_ready`], de `public/boot.js`) quando o CSS chegou. O Chromium
//!   pinta branco até lá, qualquer que seja a cor dada a ele. Se a página não pedir, ela aparece no fim do prazo ([`SHOW_LIMIT`]):
//!   uma página que não abre ainda precisa ser vista.
//! - **O GTK, que pinta em volta e por baixo, usa a cor do fundo do app** (`<dados>/window-color`), gravada pela interface. Na
//!   primeira abertura não há uma, e fica o padrão. Se o sistema trocou de claro para escuro com o app fechado, vale a antiga.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::window::Color;
use tauri::{AppHandle, Manager, WebviewWindow};

/// A janela já foi mostrada nesta abertura: um recarregamento da página não a tira da bandeja.
static SHOWN: AtomicBool = AtomicBool::new(false);
const SHOW_LIMIT: Duration = Duration::from_millis(1500);

const FILE_NAME: &str = "window-color";

pub struct Look {
    file: PathBuf,
}

impl Look {
    pub fn new(data_dir: &Path) -> Self {
        Self { file: data_dir.join(FILE_NAME) }
    }

    pub fn color(&self) -> Option<Color> {
        parse(&std::fs::read_to_string(&self.file).ok()?)
    }
}

/// `#rrggbb`, sempre opaca.
fn parse(raw: &str) -> Option<Color> {
    let hex = raw.trim().strip_prefix('#').filter(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let part = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some(Color(part(0)?, part(2)?, part(4)?, 255))
}

/// A página já tem o tema.
#[tauri::command]
pub fn page_ready(app: AppHandle) {
    show_once(&app);
}

pub fn show_when_ready(window: &WebviewWindow) {
    let app = window.app_handle().clone();
    let wait = move || {
        std::thread::sleep(SHOW_LIMIT);
        show_once(&app);
    };
    if std::thread::Builder::new().name("janela".into()).spawn(wait).is_err() {
        show_once(window.app_handle());
    }
}

fn show_once(app: &AppHandle) {
    if !SHOWN.swap(true, Ordering::Relaxed) {
        crate::tray::show(app);
    }
}

/// A interface diz a cor do fundo dela, para a próxima abertura.
#[tauri::command]
pub fn set_window_color(look: tauri::State<'_, Look>, color: String) -> Result<(), String> {
    parse(&color).ok_or("cor inválida")?;
    std::fs::write(&look.file, color.trim()).map_err(|e| format!("não deu para guardar a cor da janela: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_uma_cor_inteira_vale() {
        assert_eq!(parse("#1b263b\n"), Some(Color(0x1b, 0x26, 0x3b, 255)));
        for bad in ["", "1b263b", "#fff", "#1b263g", "#1b263b80", "#é1b26"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn sem_arquivo_fica_o_padrao() {
        let dir = tempfile::tempdir().unwrap();
        let look = Look::new(dir.path());
        assert_eq!(look.color(), None);
        std::fs::write(&look.file, "#000000").unwrap();
        assert_eq!(look.color(), Some(Color(0, 0, 0, 255)));
    }
}
