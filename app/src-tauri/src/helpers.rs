//! Os processos auxiliares do CEF não sobrevivem ao app (Linux).
//!
//! O processo de GPU nasce de um `fork` do zygote sem sandbox. Se o app cai ou é encerrado à força, o zygote termina, mas o de GPU
//! continua, sem dono e com toda a memória que tinha: já ficou um com 22 GB. Aqui, cada filho do zygote pede ao kernel para morrer
//! junto com ele (`PR_SET_PDEATHSIG`).
//!
//! **Só vale para os filhos do zygote.** O sinal sai quando termina a *thread* que criou o processo, e os que o app abre direto nascem
//! de uma thread temporária do Chromium: morreriam com o app aberto. O zygote só tem a thread principal.

/// Chame antes de tudo no `main`, que também é a entrada dos processos auxiliares.
pub fn die_with_the_app() {
    if std::env::args_os().any(|arg| arg == "--type=zygote") {
        // SAFETY: a função registrada só faz uma chamada de sistema, permitida entre o `fork` e o resto do filho.
        unsafe { libc::pthread_atfork(None, None, Some(follow_parent)) };
    }
}

unsafe extern "C" fn follow_parent() {
    // SAFETY: só troca um atributo do próprio processo.
    unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O papel do app é de um `fork` intermediário: ele cria o neto e termina, como o zygote quando o app some.
    #[test]
    fn o_filho_do_zygote_morre_com_ele() {
        let mut pipe = [0; 2];
        // SAFETY: entre o `fork` e o `_exit`, os filhos só fazem chamadas de sistema.
        unsafe {
            assert_eq!(libc::pipe(pipe.as_mut_ptr()), 0);
            let zygote = libc::fork();
            if zygote == 0 {
                if libc::fork() == 0 {
                    follow_parent();
                    libc::write(pipe[1], b"x".as_ptr().cast(), 1);
                    libc::sleep(30);
                    libc::_exit(0);
                }
                // Só termina com o neto pronto.
                let mut ready = 0u8;
                libc::read(pipe[0], (&raw mut ready).cast(), 1);
                libc::_exit(0);
            }
            libc::close(pipe[1]);
            libc::waitpid(zygote, std::ptr::null_mut(), 0);
            // O outro lado do pipe só fecha quando o neto termina.
            let mut wait = libc::pollfd { fd: pipe[0], events: libc::POLLIN, revents: 0 };
            assert_eq!(libc::poll(&raw mut wait, 1, 10_000), 1, "o neto continuou vivo");
            libc::close(pipe[0]);
        }
    }
}
