//! No CEF 156, uma fonte do GLib continua pedindo timeout zero mesmo
//! com a janela parada. Depois de oito consultas vazias, damos até 4 ms
//! ao poll. Entrada, IPC e os demais descritores continuam acordando a
//! thread imediatamente. Rever ao atualizar o runtime do CEF.

use glib_sys as glib;
use std::ffi::{c_int, c_uint};
use std::sync::atomic::{AtomicU8, Ordering};

type Poll = unsafe extern "C" fn(*mut glib::GPollFD, c_uint, c_int) -> c_int;

pub fn install() {
    // SAFETY: no setup do GTK o contexto padrão já existe. Só substituímos
    // o poll padrão, e o callback permanece válido até o fim do processo.
    unsafe {
        let context = glib::g_main_context_default();
        if let Some(current) = glib::g_main_context_get_poll_func(context)
            && std::ptr::fn_addr_eq(current, glib::g_poll as Poll)
        {
            glib::g_main_context_set_poll_func(context, Some(poll));
        }
    }
}

fn poll_after(empty: u8, timeout: c_int, run: impl FnOnce(c_int) -> c_int) -> (c_int, u8) {
    let timeout = if timeout == 0 && empty >= 8 {
        4
    } else {
        timeout
    };
    let result = run(timeout);
    let next = if timeout == 0 && result == 0 {
        empty + 1
    } else {
        0
    };
    (result, next)
}

unsafe extern "C" fn poll(fds: *mut glib::GPollFD, count: c_uint, timeout: c_int) -> c_int {
    // O contexto tem um único dono de cada vez.
    static EMPTY: AtomicU8 = AtomicU8::new(0);
    let (result, next) = poll_after(EMPTY.load(Ordering::Relaxed), timeout, |ms| {
        // SAFETY: o GLib forneceu o vetor e a contagem para esta chamada.
        unsafe { glib::g_poll(fds, count, ms) }
    });
    EMPTY.store(next, Ordering::Relaxed);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_limita_uma_sequencia_de_consultas_vazias() {
        let mut empty = 0;
        for expected in [0, 0, 0, 0, 0, 0, 0, 0, 4, 0] {
            (_, empty) = poll_after(empty, 0, |ms| {
                assert_eq!(ms, expected);
                0
            });
        }
        for (timeout, result) in [(0, 1), (0, -1), (20, 0), (-1, 2)] {
            assert_eq!(
                poll_after(7, timeout, |ms| {
                    assert_eq!(ms, timeout);
                    result
                }),
                (result, 0)
            );
        }
    }
}
