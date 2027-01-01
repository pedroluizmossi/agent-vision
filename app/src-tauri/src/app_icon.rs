//! O ícone da janela e da bandeja, que o usuário escolhe em Configurações (`appIcon`).
//!
//! - **A interface diz qual é** ([`set_app_icon`]), ao abrir e ao mudar. A escolha fica em `<dados>/app-icon`, para a próxima janela já
//!   nascer com ele, antes de a interface carregar.
//! - **O ícone do menu de aplicativos e do executável é sempre o padrão**: o sistema o lê dos arquivos instalados. No Wayland, a maioria
//!   das barras também usa esse, e não o da janela.
//! - Os desenhos saem de `app/public/app-icons/`. Todos são SVG, menos o 3D, que é a imagem de um modelo.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::image::Image;
use tauri::{AppHandle, Manager};

const FILE_NAME: &str = "app-icon";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Design {
    Geometric,
    Feather,
    GeometricTile,
    FeatherTile,
    Pixel,
    Anime,
    Render,
    Origami,
}

impl Design {
    const ALL: [Self; 8] = [
        Self::Geometric, Self::Feather, Self::GeometricTile, Self::FeatherTile,
        Self::Pixel, Self::Anime, Self::Render, Self::Origami,
    ];

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|design| design.as_str() == name.trim())
    }

    /// O mesmo nome da interface (`APP_ICONS`).
    fn as_str(self) -> &'static str {
        match self {
            Self::Geometric => "geometric",
            Self::Feather => "feather",
            Self::GeometricTile => "geometric-tile",
            Self::FeatherTile => "feather-tile",
            Self::Pixel => "pixel",
            Self::Anime => "anime",
            Self::Render => "3d",
            Self::Origami => "origami",
        }
    }

    fn image(self) -> Image<'static> {
        match self {
            Self::Geometric => tauri::include_image!("icons/128x128.png"),
            Self::Feather => tauri::include_image!("icons/feather.png"),
            Self::GeometricTile => tauri::include_image!("icons/geometric-tile.png"),
            Self::FeatherTile => tauri::include_image!("icons/feather-tile.png"),
            Self::Pixel => tauri::include_image!("icons/pixel.png"),
            Self::Anime => tauri::include_image!("icons/anime.png"),
            Self::Render => tauri::include_image!("icons/3d.png"),
            Self::Origami => tauri::include_image!("icons/origami.png"),
        }
    }
}

pub struct AppIcon {
    file: PathBuf,
    design: Mutex<Design>,
}

impl AppIcon {
    pub fn load(data_dir: &Path) -> Self {
        let file = data_dir.join(FILE_NAME);
        let saved = std::fs::read_to_string(&file).ok().and_then(|name| Design::parse(&name));
        Self { file, design: Mutex::new(saved.unwrap_or(Design::Geometric)) }
    }

    fn design(&self) -> std::sync::MutexGuard<'_, Design> {
        self.design.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn image(&self) -> Image<'static> {
        self.design().image()
    }
}

#[tauri::command(async)]
pub fn set_app_icon(app: AppHandle, icon: tauri::State<'_, AppIcon>, name: String) -> Result<(), String> {
    let design = Design::parse(&name).ok_or("ícone desconhecido")?;
    if std::mem::replace(&mut *icon.design(), design) == design {
        return Ok(());
    }
    if let Some(window) = app.get_window("main") {
        window.set_icon(design.image()).map_err(|e| format!("não deu para trocar o ícone da janela: {e}"))?;
    }
    crate::tray::set_image(&app, design.image());
    std::fs::write(&icon.file, design.as_str()).map_err(|e| format!("não deu para guardar o ícone: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_escolha_volta_na_proxima_abertura_e_o_desconhecido_vira_o_padrao() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(*AppIcon::load(dir.path()).design(), Design::Geometric);
        for design in Design::ALL {
            std::fs::write(dir.path().join(FILE_NAME), design.as_str()).unwrap();
            assert_eq!(*AppIcon::load(dir.path()).design(), design);
        }
        std::fs::write(dir.path().join(FILE_NAME), "../outro").unwrap();
        assert_eq!(*AppIcon::load(dir.path()).design(), Design::Geometric);
    }

    #[test]
    fn cada_opcao_tem_o_proprio_desenho_no_mesmo_tamanho() {
        let images = Design::ALL.map(Design::image);
        for (i, image) in images.iter().enumerate() {
            assert_eq!((image.width(), image.height()), (128, 128));
            assert!(images[..i].iter().all(|other| other.rgba() != image.rgba()));
        }
    }

    /// Um nome só de um lado deixaria a janela com o ícone antigo, sem aviso.
    #[test]
    fn os_nomes_sao_os_da_interface() {
        let settings = include_str!("../../src/lib/user-settings.ts");
        let names = Design::ALL.map(|design| format!("\"{}\"", design.as_str())).join(", ");
        assert!(settings.contains(&format!("export const APP_ICONS = [{names}] as const;")));
    }
}
