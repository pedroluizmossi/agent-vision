//! O ícone da janela e da bandeja, que o usuário escolhe em Configurações (`appIcon`).
//!
//! - **Quem desenha é a interface**, que conhece os ícones da loja: aqui chega um quadrado de pixels, ou nada, que é o ícone do app.
//! - **A escolha fica em `<dados>/app-icon.rgba`**, para a próxima janela já nascer com ela, antes de a interface carregar.
//! - **O ícone do menu de aplicativos e do executável é sempre o do app**: o sistema o lê dos arquivos instalados. No Wayland, a maioria
//!   das barras também usa esse, e não o da janela.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine;
use tauri::image::Image;
use tauri::{AppHandle, Manager};

const FILE_NAME: &str = "app-icon.rgba";
/// O lado do desenho, em pixels; o mesmo `SIZE` de `lib/app-icon.ts`.
const SIZE: u32 = 128;

/// RGBA, linha a linha. `None` é o ícone do app.
type Pixels = Option<Vec<u8>>;

pub struct AppIcon {
    file: PathBuf,
    chosen: Mutex<Pixels>,
}

fn whole(pixels: &[u8]) -> bool {
    pixels.len() == (SIZE * SIZE * 4) as usize
}

fn image(pixels: &Pixels) -> Image<'static> {
    match pixels {
        Some(pixels) => Image::new_owned(pixels.clone(), SIZE, SIZE),
        None => tauri::include_image!("icons/128x128.png"),
    }
}

impl AppIcon {
    pub fn load(data_dir: &Path) -> Self {
        let file = data_dir.join(FILE_NAME);
        let saved = std::fs::read(&file).ok().filter(|pixels| whole(pixels));
        Self { file, chosen: Mutex::new(saved) }
    }

    fn chosen(&self) -> std::sync::MutexGuard<'_, Pixels> {
        self.chosen.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn image(&self) -> Image<'static> {
        image(&self.chosen())
    }

    fn save(&self, pixels: &Pixels) -> std::io::Result<()> {
        match pixels {
            Some(pixels) => std::fs::write(&self.file, pixels),
            None => std::fs::remove_file(&self.file).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) }),
        }
    }
}

/// O desenho que a interface mandou, em base64.
fn read(pixels: Option<&str>) -> Result<Pixels, &'static str> {
    let Some(text) = pixels else { return Ok(None) };
    base64::prelude::BASE64_STANDARD.decode(text).ok().filter(|pixels| whole(pixels)).map(Some).ok_or("ícone fora do formato")
}

#[tauri::command(async)]
pub fn set_app_icon(app: AppHandle, icon: tauri::State<'_, AppIcon>, pixels: Option<String>) -> Result<(), String> {
    let pixels = read(pixels.as_deref())?;
    if std::mem::replace(&mut *icon.chosen(), pixels.clone()) == pixels {
        return Ok(());
    }
    if let Some(window) = app.get_window("main") {
        window.set_icon(image(&pixels)).map_err(|e| format!("não deu para trocar o ícone da janela: {e}"))?;
    }
    crate::tray::set_image(&app, image(&pixels));
    icon.save(&pixels).map_err(|e| format!("não deu para guardar o ícone: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_escolha_volta_na_proxima_abertura_e_o_padrao_apaga_o_arquivo() {
        let dir = tempfile::tempdir().unwrap();
        let icon = AppIcon::load(dir.path());
        assert_eq!(*icon.chosen(), None);
        let pixels = vec![7; (SIZE * SIZE * 4) as usize];
        let sent = base64::prelude::BASE64_STANDARD.encode(&pixels);
        icon.save(&read(Some(&sent)).unwrap()).unwrap();
        assert_eq!(*AppIcon::load(dir.path()).chosen(), Some(pixels));
        icon.save(&None).unwrap();
        icon.save(&None).unwrap();
        assert_eq!(*AppIcon::load(dir.path()).chosen(), None);
    }

    #[test]
    fn um_desenho_cortado_nao_entra() {
        assert!(read(Some("AAAA")).is_err() && read(Some("não é base64")).is_err());
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE_NAME), "cortado").unwrap();
        assert_eq!(*AppIcon::load(dir.path()).chosen(), None);
    }

    #[test]
    fn o_icone_do_app_tem_o_tamanho_dos_outros() {
        let own = image(&None);
        assert_eq!((own.width(), own.height()), (SIZE, SIZE));
    }
}
