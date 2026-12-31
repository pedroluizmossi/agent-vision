//! Escolha do modo de renderização do CEF no Linux (`AV_CEF_RENDERER` e preferência salva em `<dados>/cef-renderer`).
//!
//! No Linux, o `tauri-runtime-cef` roda sobre X11/XWayland. Em sessões Wayland (sobretudo com NVIDIA e monitores
//! de alta frequência), o caminho GLX padrão com VSync do XWayland pode derrubar o FPS; ANGLE/Vulkan com
//! `--disable-gpu-vsync` evita esse gargalo.
//!
//! **Com o driver da NVIDIA, `auto` e `max` ficam no OpenGL**, também sem VSync. Com a feature `Vulkan`, o Skia compila os
//! shaders direto no driver, e o compilador dele (`libnvidia-glvkspirv`, visto no 620.85.02 com o CEF 156) derruba o processo
//! de GPU. Na terceira queda o Chromium desiste do Vulkan e a janela pode ficar cinza até reabrir. Só o modo `vulkan`,
//! escolhido à mão, ainda força esse caminho.
//!
//! A escolha é lida no início do `main`, antes de o CEF subir, então uma
//! troca na UI passa a valer ao reabrir o app. No Windows o CEF já usa D3D11 nativo e o ajuste não se aplica.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Variável de ambiente que força o modo de renderização do CEF no Linux (`auto`, `vulkan`, `max` ou `default`).
pub const ENV_VAR: &str = "AV_CEF_RENDERER";

const FILE_NAME: &str = "cef-renderer";

/// Existe quando o módulo da NVIDIA (fechado ou aberto) está carregado; o nouveau não o cria.
const NVIDIA_DRIVER: &str = "/proc/driver/nvidia/version";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RendererMode {
    /// Sem VSync da GPU em sessão Wayland (XWayland), com Vulkan ou, na NVIDIA, OpenGL; padrão do CEF em X11 puro.
    Auto,
    /// Força ANGLE/Vulkan + sem VSync da GPU em qualquer sessão Linux.
    Vulkan,
    /// Sem VSync da GPU em qualquer sessão, com Vulkan ou, na NVIDIA, OpenGL, e na taxa do monitor mais rápido (`monitor.rs`).
    Max,
    /// Mantém o padrão puro do CEF (escape para drivers sem Vulkan ou com problema gráfico).
    Default,
}

impl RendererMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "vulkan" => Some(Self::Vulkan),
            "max" => Some(Self::Max),
            "default" => Some(Self::Default),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vulkan => "vulkan",
            Self::Max => "max",
            Self::Default => "default",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EffectiveRenderer {
    Vulkan,
    /// OpenGL sem VSync da GPU.
    Gl,
    /// Vulkan na taxa do monitor mais rápido.
    Max,
    /// OpenGL sem VSync da GPU, na taxa do monitor mais rápido.
    MaxGl,
    Default,
}

/// Só o Linux monta as flags; no Windows, sem este `cfg`, seria código sem uso.
#[cfg(any(target_os = "linux", test))]
impl EffectiveRenderer {
    const fn vulkan(self) -> bool {
        matches!(self, Self::Vulkan | Self::Max)
    }

    const fn fastest_monitor(self) -> bool {
        matches!(self, Self::Max | Self::MaxGl)
    }
}

/// Estado devolvido à UI (`cef_renderer_status`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RendererStatus {
    /// `true` apenas no Linux, onde o CEF roda sobre X11/XWayland.
    pub supported: bool,
    pub saved: RendererMode,
    pub active: EffectiveRenderer,
    pub env_override: Option<RendererMode>,
    pub wayland: bool,
    /// Driver da NVIDIA carregado: `auto` e `max` evitam o Vulkan.
    pub nvidia: bool,
}

/// Estado guardado no `tauri::App` após o CEF subir.
pub struct RendererState {
    file: PathBuf,
    active: EffectiveRenderer,
    env_override: Option<RendererMode>,
    wayland: bool,
    nvidia: bool,
}

impl RendererState {
    /// Lê a variável de ambiente e o arquivo salvo antes de criar o runtime CEF.
    pub fn load(data_dir: &Path) -> Self {
        let file = data_dir.join(FILE_NAME);
        let wayland = cfg!(target_os = "linux")
            && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        let nvidia = cfg!(target_os = "linux") && Path::new(NVIDIA_DRIVER).exists();
        let env_override = read_env();
        let saved = read_saved(&file).unwrap_or(RendererMode::Auto);
        let chosen = env_override.unwrap_or(saved);
        let active = if cfg!(target_os = "linux") {
            resolve(chosen, wayland, nvidia)
        } else {
            EffectiveRenderer::Default
        };
        Self { file, active, env_override, wayland, nvidia }
    }

    /// Aplica as flags de GPU/Vulkan ao builder do CEF quando ativo no Linux.
    #[cfg(target_os = "linux")]
    pub fn apply(&self, cef: tauri_runtime_cef::Cef) -> tauri_runtime_cef::Cef {
        if self.active == EffectiveRenderer::Default {
            return cef;
        }
        tracing::info!(
            wayland = self.wayland,
            nvidia = self.nvidia,
            renderer = ?self.active,
            "CEF no Linux: sem VSync da GPU"
        );
        let mut cef = cef
            .command_line_arg("--ignore-gpu-blocklist", None::<String>)
            .command_line_arg("--use-gl", Some("angle"))
            .command_line_arg("--enable-gpu-rasterization", None::<String>)
            .command_line_arg("--enable-zero-copy", None::<String>)
            .command_line_arg("--disable-gpu-vsync", None::<String>);
        if self.active.vulkan() {
            cef = cef
                .command_line_arg("--use-angle", Some("vulkan"))
                .enable_features(["Vulkan", "VulkanFromANGLE", "DefaultANGLEVulkan"]);
        }
        cef
    }

    /// No X11 puro, o monitor principal é do ambiente do usuário, e não do app.
    #[cfg(target_os = "linux")]
    pub fn follows_fastest_monitor(&self) -> bool {
        self.wayland && self.active.fastest_monitor()
    }

    #[cfg(not(target_os = "linux"))]
    pub fn apply(&self, cef: tauri_runtime_cef::Cef) -> tauri_runtime_cef::Cef {
        cef
    }

    pub fn status(&self) -> RendererStatus {
        RendererStatus {
            supported: cfg!(target_os = "linux"),
            saved: read_saved(&self.file).unwrap_or(RendererMode::Auto),
            active: self.active,
            env_override: self.env_override,
            wayland: self.wayland,
            nvidia: self.nvidia,
        }
    }

    pub fn save(&self, mode: RendererMode) -> Result<RendererStatus, String> {
        if !cfg!(target_os = "linux") {
            return Err("A escolha de renderização do CEF só se aplica no Linux.".into());
        }
        write_saved(&self.file, mode).map_err(|e| format!("não deu para salvar a preferência: {e}"))?;
        Ok(self.status())
    }
}

pub fn resolve(mode: RendererMode, wayland: bool, nvidia: bool) -> EffectiveRenderer {
    match mode {
        RendererMode::Vulkan => EffectiveRenderer::Vulkan,
        RendererMode::Max if nvidia => EffectiveRenderer::MaxGl,
        RendererMode::Max => EffectiveRenderer::Max,
        RendererMode::Default => EffectiveRenderer::Default,
        RendererMode::Auto => {
            match (wayland, nvidia) {
                (true, true) => EffectiveRenderer::Gl,
                (true, false) => EffectiveRenderer::Vulkan,
                (false, _) => EffectiveRenderer::Default,
            }
        }
    }
}

fn read_env() -> Option<RendererMode> {
    let raw = std::env::var(ENV_VAR).ok()?;
    if raw.trim().is_empty() {
        return None;
    }
    let parsed = RendererMode::parse(&raw);
    if parsed.is_none() {
        tracing::warn!(value = %raw, "valor inválido em {ENV_VAR}; usando auto, vulkan, max ou default");
    }
    parsed
}

fn read_saved(path: &Path) -> Option<RendererMode> {
    let text = std::fs::read_to_string(path).ok()?;
    RendererMode::parse(&text)
}

fn write_saved(path: &Path, mode: RendererMode) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, format!("{}\n", mode.as_str()))
}

#[tauri::command]
pub fn cef_renderer_status(state: tauri::State<'_, RendererState>) -> RendererStatus {
    state.status()
}

#[tauri::command]
pub fn set_cef_renderer(
    mode: RendererMode,
    state: tauri::State<'_, RendererState>,
) -> Result<RendererStatus, String> {
    state.save(mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_aceita_modos_validos_e_recusa_desconhecido() {
        assert_eq!(RendererMode::parse("auto"), Some(RendererMode::Auto));
        assert_eq!(RendererMode::parse(" VULKAN \n"), Some(RendererMode::Vulkan));
        assert_eq!(RendererMode::parse("max"), Some(RendererMode::Max));
        assert_eq!(RendererMode::parse("Default"), Some(RendererMode::Default));
        assert_eq!(RendererMode::parse("gl"), None);
        assert_eq!(RendererMode::parse(""), None);
    }

    #[test]
    fn resolve_auto_liga_vulkan_so_no_wayland() {
        assert_eq!(resolve(RendererMode::Auto, true, false), EffectiveRenderer::Vulkan);
        assert_eq!(resolve(RendererMode::Auto, false, false), EffectiveRenderer::Default);
        assert_eq!(resolve(RendererMode::Vulkan, false, false), EffectiveRenderer::Vulkan);
        assert_eq!(resolve(RendererMode::Max, false, false), EffectiveRenderer::Max);
        assert_eq!(resolve(RendererMode::Default, true, false), EffectiveRenderer::Default);
    }

    #[test]
    fn na_nvidia_so_a_escolha_explicita_usa_vulkan() {
        for wayland in [true, false] {
            for mode in [RendererMode::Auto, RendererMode::Max, RendererMode::Default] {
                assert!(!resolve(mode, wayland, true).vulkan(), "{mode:?}, wayland={wayland}");
            }
            assert_eq!(resolve(RendererMode::Vulkan, wayland, true), EffectiveRenderer::Vulkan);
            assert_eq!(resolve(RendererMode::Max, wayland, true), EffectiveRenderer::MaxGl);
        }
        assert_eq!(resolve(RendererMode::Auto, true, true), EffectiveRenderer::Gl);
        assert_eq!(resolve(RendererMode::Auto, false, true), EffectiveRenderer::Default);
        assert!(EffectiveRenderer::MaxGl.fastest_monitor() && !EffectiveRenderer::Gl.fastest_monitor());
    }

    #[test]
    fn grava_e_rele_preferencia_no_disco() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE_NAME);
        assert_eq!(read_saved(&file), None);

        write_saved(&file, RendererMode::Vulkan).unwrap();
        assert_eq!(read_saved(&file), Some(RendererMode::Vulkan));

        write_saved(&file, RendererMode::Default).unwrap();
        assert_eq!(read_saved(&file), Some(RendererMode::Default));
    }
}
