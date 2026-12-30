//! O clique de um agent não tira o foco da janela em que o usuário está (Linux).
//!
//! O Chromium pede o foco ao sistema em todo clique que entra pelo CDP, se achar que a janela da aba está inativa. Num compositor que
//! atende o pedido, o app pularia para a frente a cada clique. Aqui, só ele recebe um aviso de que a janela já está em foco, desfeito
//! depois do clique: o foco de verdade não muda. O primeiro clique de uma aba nova escapa, porque o CEF a cria sem poder ficar ativa: o
//! foco volta em seguida para onde estava.

/// Enquanto existir, o Chromium acha que a janela está em foco.
#[cfg(target_os = "linux")]
pub(super) struct Quiet {
    xlib: x11_dl::xlib::Xlib,
    display: *mut x11_dl::xlib::Display,
    windows: Vec<x11_dl::xlib::Window>,
    /// Quem tinha o foco antes.
    before: x11_dl::xlib::Window,
}

#[cfg(target_os = "linux")]
impl Quiet {
    /// `None`: a aba já está em foco de verdade, ou não há como avisar.
    pub(super) fn start(window: u64) -> Option<Self> {
        if window == 0 {
            return None;
        }
        let xlib = x11_dl::xlib::Xlib::open().ok()?;
        // SAFETY: a conexão é só deste valor, que a fecha no `Drop`. As funções recebem ponteiros para variáveis locais.
        let display = unsafe { (xlib.XOpenDisplay)(std::ptr::null()) };
        if display.is_null() {
            return None;
        }
        let mut quiet = Self { xlib, display, windows: Vec::new(), before: 0 };
        let windows = quiet.tree(window);
        quiet.before = quiet.focused();
        if windows.contains(&quiet.before) {
            return None;
        }
        quiet.windows = windows;
        quiet.tell(x11_dl::xlib::FocusIn);
        // O aviso e o clique chegam ao Chromium por caminhos diferentes.
        std::thread::sleep(std::time::Duration::from_millis(20));
        Some(quiet)
    }

    pub(super) fn end(self) {}

    fn focused(&self) -> x11_dl::xlib::Window {
        let (mut focused, mut revert) = (0, 0);
        // SAFETY: a conexão está aberta, e os ponteiros são de variáveis locais.
        unsafe { (self.xlib.XGetInputFocus)(self.display, &mut focused, &mut revert) };
        focused
    }

    /// A janela e as de dentro dela: qual delas pede o foco é um detalhe do CEF.
    fn tree(&self, top: x11_dl::xlib::Window) -> Vec<x11_dl::xlib::Window> {
        let mut found = vec![top];
        let mut at = 0;
        while at < found.len() && found.len() < 64 {
            let (mut root, mut parent, mut children, mut count) = (0, 0, std::ptr::null_mut(), 0);
            // SAFETY: `children` só é lido se o X disse que o preencheu, com `count` itens, e é devolvido a ele.
            unsafe {
                if (self.xlib.XQueryTree)(self.display, found[at], &mut root, &mut parent, &mut children, &mut count) != 0 && !children.is_null() {
                    found.extend_from_slice(std::slice::from_raw_parts(children, count as usize));
                    (self.xlib.XFree)(children.cast());
                }
            }
            at += 1;
        }
        found
    }

    fn tell(&self, kind: std::os::raw::c_int) {
        use x11_dl::xlib::{NotifyNonlinear, NotifyNormal, XEvent, XFocusChangeEvent};
        for window in &self.windows {
            let mut event = XEvent {
                focus_change: XFocusChangeEvent {
                    type_: kind, serial: 0, send_event: 1, display: self.display, window: *window, mode: NotifyNormal, detail: NotifyNonlinear,
                },
            };
            // SAFETY: com a máscara vazia, o evento vai só para quem criou a janela, que é este processo.
            unsafe { (self.xlib.XSendEvent)(self.display, *window, 0, 0, &mut event) };
        }
        // SAFETY: a conexão está aberta.
        unsafe { (self.xlib.XSync)(self.display, 0) };
    }
}

#[cfg(target_os = "linux")]
impl Drop for Quiet {
    fn drop(&mut self) {
        if !self.windows.is_empty() {
            self.tell(x11_dl::xlib::FocusOut);
            // O pedido de foco sai junto com a resposta do clique. Só devolve se foi a aba que o tomou, e não o usuário indo a outro lugar.
            std::thread::sleep(std::time::Duration::from_millis(15));
            if self.windows.contains(&self.focused()) {
                // SAFETY: se a janela de antes já fechou, o X só gera um erro, que o runtime trata.
                unsafe {
                    (self.xlib.XSetInputFocus)(self.display, self.before, x11_dl::xlib::RevertToParent, x11_dl::xlib::CurrentTime);
                    (self.xlib.XSync)(self.display, 0);
                }
            }
        }
        // SAFETY: aberta em `start`, e ninguém mais a usa.
        unsafe { (self.xlib.XCloseDisplay)(self.display) };
    }
}

/// PENDENTE no Windows: não foi conferido se o clique de um agent tira o foco de outra janela.
#[cfg(not(target_os = "linux"))]
pub(super) struct Quiet;

#[cfg(not(target_os = "linux"))]
impl Quiet {
    pub(super) fn start(_: u64) -> Option<Self> {
        None
    }

    pub(super) fn end(self) {}
}
