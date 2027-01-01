//! O monitor mais rápido como principal do XWayland, para o modo **Máximo** (`renderer.rs`).
//!
//! O Chromium desenha na taxa do monitor principal do X e, sem um, na do primeiro da lista. Compositores como o Hyprland não definem
//! nenhum no XWayland: com um monitor de 60 Hz na frente, um de 240 Hz fica em 60. Tirar o limite de quadros não é saída: uma
//! animação pequena passava de 2000 quadros por segundo e ocupava quase três núcleos, em cada página à vista.
//!
//! - **Só sem um principal definido**, para não passar por cima da escolha do usuário ou do ambiente dele.
//! - **É do servidor X inteiro**, e não só do app: por isso só no Máximo, só no XWayland, e desfeito ao fechar o app. Os programas do
//!   Wayland não usam isso.

use std::sync::Mutex;

use x11_dl::{xlib::{self, Xlib}, xrandr::{RROutput, Xrandr, XRRModeInfo}};

/// O que [`prefer_fastest`] definiu.
static CHOSEN: Mutex<Option<RROutput>> = Mutex::new(None);

/// Define o principal, se não houver um. Chame antes de o CEF subir.
pub fn prefer_fastest() {
    with_display(|x, rr, display, root| {
        // SAFETY: as respostas do Xrandr só são lidas enquanto existem, com o tamanho que elas dizem ter, e liberadas aqui.
        unsafe {
            if (rr.XRRGetOutputPrimary)(display, root) != 0 {
                return;
            }
            let resources = (rr.XRRGetScreenResourcesCurrent)(display, root);
            if resources.is_null() {
                return;
            }
            let modes = list((*resources).modes, (*resources).nmode);
            let mut monitors = Vec::new();
            for output in list((*resources).outputs, (*resources).noutput) {
                let info = (rr.XRRGetOutputInfo)(display, resources, *output);
                if info.is_null() {
                    continue;
                }
                let crtc = (*info).crtc;
                (rr.XRRFreeOutputInfo)(info);
                // Sem um, o monitor está desligado.
                if crtc == 0 {
                    continue;
                }
                let info = (rr.XRRGetCrtcInfo)(display, resources, crtc);
                if info.is_null() {
                    continue;
                }
                if let Some(mode) = modes.iter().find(|mode| mode.id == (*info).mode) {
                    monitors.push((*output, rate(mode)));
                }
                (rr.XRRFreeCrtcInfo)(info);
            }
            (rr.XRRFreeScreenResources)(resources);
            let Some((output, hz)) = fastest(&monitors) else { return };
            (rr.XRRSetOutputPrimary)(display, root, output);
            (x.XSync)(display, 0);
            *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(output);
            tracing::info!(hz = hz.round(), "monitor mais rápido como principal do XWayland");
        }
    });
}

/// Volta a não ter um principal, a não ser que alguém já tenha escolhido outro.
pub fn restore() {
    let Some(chosen) = CHOSEN.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    with_display(|x, rr, display, root| {
        // SAFETY: só chamadas com a conexão aberta.
        unsafe {
            if (rr.XRRGetOutputPrimary)(display, root) == chosen {
                (rr.XRRSetOutputPrimary)(display, root, 0);
                (x.XSync)(display, 0);
            }
        }
    });
}

/// Sem as bibliotecas ou o display, nada acontece: a taxa continua a do primeiro monitor.
fn with_display(work: impl FnOnce(&Xlib, &Xrandr, *mut xlib::Display, xlib::Window)) {
    let (Ok(x), Ok(rr)) = (Xlib::open(), Xrandr::open()) else { return };
    // SAFETY: a conexão é aberta, usada e fechada aqui.
    unsafe {
        let display = (x.XOpenDisplay)(std::ptr::null());
        if display.is_null() {
            return;
        }
        // Sem a extensão, as outras chamadas encerrariam o processo com um erro do X.
        let (mut event, mut error) = (0, 0);
        if (rr.XRRQueryExtension)(display, &raw mut event, &raw mut error) != 0 {
            work(&x, &rr, display, (x.XDefaultRootWindow)(display));
        }
        (x.XCloseDisplay)(display);
    }
}

/// SAFETY: `first` aponta para `len` itens que vivem mais que a lista.
unsafe fn list<'a, T>(first: *const T, len: std::ffi::c_int) -> &'a [T] {
    let len = usize::try_from(len).unwrap_or(0);
    if first.is_null() || len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(first, len) } }
}

fn rate(mode: &XRRModeInfo) -> f64 {
    let pixels = f64::from(mode.hTotal) * f64::from(mode.vTotal);
    if pixels > 0.0 { mode.dotClock as f64 / pixels } else { 0.0 }
}

/// `None` quando a escolha não mudaria nada: um monitor só, ou todos na mesma taxa.
fn fastest(monitors: &[(RROutput, f64)]) -> Option<(RROutput, f64)> {
    let best = monitors.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
    monitors.iter().any(|(_, hz)| best.1 - hz > 1.0).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escolhe_o_monitor_mais_rapido_so_quando_faz_diferenca() {
        assert_eq!(fastest(&[(1, 59.96), (2, 239.63)]), Some((2, 239.63)));
        assert_eq!(fastest(&[(2, 239.63), (1, 59.96)]), Some((2, 239.63)));
        assert_eq!(fastest(&[(1, 59.96), (2, 60.0)]), None);
        assert_eq!(fastest(&[(2, 239.63)]), None);
        assert_eq!(fastest(&[]), None);
    }
}
