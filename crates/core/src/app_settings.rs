//! As preferências da interface e a foto de fundo, iguais em todas as janelas do app e no navegador (ADR 0127).
//!
//! O daemon só guarda: **não conhece os campos nem valida os valores**, que são do app
//! (`app/src/lib/user-settings.ts`). Assim, app e daemon de versões diferentes não apagam campo um do outro. Quem grava é
//! `manager/app_settings.rs`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

/// O maior JSON das preferências juntas.
pub const MAX_SETTINGS_BYTES: usize = 256 * 1024;
/// A maior foto de fundo.
pub const MAX_WALLPAPER_BYTES: usize = 12 << 20;

/// `GET` e `PUT /api/app-settings`: as preferências depois da operação.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AppSettings {
    /// Já havia preferências gravadas **antes** da operação.
    pub saved: bool,
    #[ts(type = "Record<string, unknown>")]
    pub settings: Map<String, Value>,
    /// Muda a cada gravação; `null` enquanto nada foi gravado.
    pub version: Option<Uuid>,
    /// A versão da foto; também muda quando ela é removida. `null`: nunca houve uma.
    pub wallpaper: Option<Uuid>,
}

/// `GET /api/app-wallpaper`. Sem foto, `type` e `data` são `null`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AppWallpaper {
    pub version: Option<Uuid>,
    #[serde(rename = "type")]
    pub mime: Option<String>,
    /// A imagem em base64.
    pub data: Option<String>,
}

/// `PUT` e `DELETE /api/app-wallpaper`. `written: false`: já havia uma escolha, e o pedido era só para quando não houvesse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AppWallpaperSaved {
    pub version: Uuid,
    pub written: bool,
}
