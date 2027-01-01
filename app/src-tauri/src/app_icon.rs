//! O ícone da janela e da bandeja, que o usuário escolhe em Configurações (`appIcon`).
//!
//! - **A interface diz qual é** ([`set_app_icon`]), ao abrir e ao mudar. A escolha fica em `<dados>/app-icon`, para a próxima janela já
//!   nascer com ele, antes de a interface carregar.
//! - **O ícone do menu de aplicativos e do executável é sempre o padrão**: o sistema o lê dos arquivos instalados. No Wayland, a maioria
//!   das barras também usa esse, e não o da janela.
//! - **As corujas vêm no executável**, e os PNG delas saem de `app/public/app-icons/`. **Um mascote quem desenha é a interface**, que
//!   conhece o visual em uso e os da loja: daqui ele é só um quadrado de pixels, guardado em `<dados>/app-icon.rgba`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine;
use tauri::image::Image;
use tauri::{AppHandle, Manager};

const FILE_NAME: &str = "app-icon";
const PIXELS_NAME: &str = "app-icon.rgba";
/// O nome que a interface manda no lugar do de uma coruja (`lib/app-icon.ts`).
const MASCOT: &str = "mascot";
/// O lado do desenho, em pixels; o mesmo `SIZE` da interface.
const SIZE: u32 = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Design {
    Geometric,
    Feather,
    GeometricTile,
    FeatherTile,
    Pixel,
    Anime,
    Origami,
}

impl Design {
    const ALL: [Self; 7] = [
        Self::Geometric, Self::Feather, Self::GeometricTile, Self::FeatherTile,
        Self::Pixel, Self::Anime, Self::Origami,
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
            Self::Origami => tauri::include_image!("icons/origami.png"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Choice {
    Design(Design),
    /// RGBA, linha a linha.
    Mascot(Vec<u8>),
}

impl Choice {
    fn mascot(pixels: Vec<u8>) -> Option<Self> {
        (pixels.len() == (SIZE * SIZE * 4) as usize).then_some(Self::Mascot(pixels))
    }

    fn image(&self) -> Image<'static> {
        match self {
            Self::Design(design) => design.image(),
            Self::Mascot(pixels) => Image::new_owned(pixels.clone(), SIZE, SIZE),
        }
    }
}

pub struct AppIcon {
    data_dir: PathBuf,
    choice: Mutex<Choice>,
}

impl AppIcon {
    pub fn load(data_dir: &Path) -> Self {
        let saved = std::fs::read_to_string(data_dir.join(FILE_NAME)).ok().and_then(|name| match name.trim() {
            MASCOT => std::fs::read(data_dir.join(PIXELS_NAME)).ok().and_then(Choice::mascot),
            name => Design::parse(name).map(Choice::Design),
        });
        Self { data_dir: data_dir.into(), choice: Mutex::new(saved.unwrap_or(Choice::Design(Design::Geometric))) }
    }

    fn choice(&self) -> std::sync::MutexGuard<'_, Choice> {
        self.choice.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn image(&self) -> Image<'static> {
        self.choice().image()
    }

    fn save(&self, choice: &Choice) -> std::io::Result<()> {
        let name = match choice {
            Choice::Design(design) => design.as_str(),
            Choice::Mascot(pixels) => {
                std::fs::write(self.data_dir.join(PIXELS_NAME), pixels)?;
                MASCOT
            }
        };
        std::fs::write(self.data_dir.join(FILE_NAME), name)
    }
}

/// `pixels` é o desenho de um mascote, em base64; uma coruja vai só com o nome.
fn parse(name: &str, pixels: Option<&str>) -> Option<Choice> {
    match pixels {
        Some(pixels) if name == MASCOT => Choice::mascot(base64::prelude::BASE64_STANDARD.decode(pixels).ok()?),
        _ => Design::parse(name).map(Choice::Design),
    }
}

#[tauri::command(async)]
pub fn set_app_icon(app: AppHandle, icon: tauri::State<'_, AppIcon>, name: String, pixels: Option<String>) -> Result<(), String> {
    let choice = parse(&name, pixels.as_deref()).ok_or("ícone desconhecido")?;
    if std::mem::replace(&mut *icon.choice(), choice.clone()) == choice {
        return Ok(());
    }
    if let Some(window) = app.get_window("main") {
        window.set_icon(choice.image()).map_err(|e| format!("não deu para trocar o ícone da janela: {e}"))?;
    }
    crate::tray::set_image(&app, choice.image());
    icon.save(&choice).map_err(|e| format!("não deu para guardar o ícone: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_escolha_volta_na_proxima_abertura_e_o_desconhecido_vira_o_padrao() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(*AppIcon::load(dir.path()).choice(), Choice::Design(Design::Geometric));
        for design in Design::ALL {
            std::fs::write(dir.path().join(FILE_NAME), design.as_str()).unwrap();
            assert_eq!(*AppIcon::load(dir.path()).choice(), Choice::Design(design));
        }
        std::fs::write(dir.path().join(FILE_NAME), "../outro").unwrap();
        assert_eq!(*AppIcon::load(dir.path()).choice(), Choice::Design(Design::Geometric));
    }

    #[test]
    fn o_mascote_volta_na_proxima_abertura_e_um_desenho_de_outro_tamanho_nao_entra() {
        let dir = tempfile::tempdir().unwrap();
        let pixels = vec![7; (SIZE * SIZE * 4) as usize];
        let sent = base64::prelude::BASE64_STANDARD.encode(&pixels);
        let choice = parse(MASCOT, Some(&sent)).unwrap();
        AppIcon::load(dir.path()).save(&choice).unwrap();
        assert_eq!(*AppIcon::load(dir.path()).choice(), Choice::Mascot(pixels));
        assert_eq!(parse(MASCOT, Some("AAAA")), None);
        assert_eq!(parse(MASCOT, None), None);
        std::fs::write(dir.path().join(PIXELS_NAME), "cortado").unwrap();
        assert_eq!(*AppIcon::load(dir.path()).choice(), Choice::Design(Design::Geometric));
    }

    #[test]
    fn cada_opcao_tem_o_proprio_desenho_no_mesmo_tamanho() {
        let images = Design::ALL.map(Design::image);
        for (i, image) in images.iter().enumerate() {
            assert_eq!((image.width(), image.height()), (SIZE, SIZE));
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
