//! Memória do processo que hospeda o daemon.
//!
//! **Problema.** O daemon lê históricos grandes em muitas threads. O alocador da glibc abre uma arena por thread (até
//! 8 por núcleo) e, depois do pico, tende a ficar com as páginas livres de cada uma: em horas, o processo passa a
//! ocupar várias vezes o que usa. Não é vazamento, é memória livre presa no processo.
//!
//! **Estratégia.** Duas arenas, para haver poucos lugares onde a memória fica presa, e limites fixos: sem isso, a
//! glibc sobe sozinha o tamanho a partir do qual um bloco volta direto para o sistema, e os blocos grandes deixam de
//! voltar. Com a mesma carga, o daemon foi de 44 a 47 MB para 20 MB. Medições, limites e por que não trocar de
//! alocador: `docs/contribuir/consumo-de-recursos.md`.

/// Chame no começo do `main`, antes de abrir threads. Só a glibc precisa; nos outros sistemas não faz nada. O que o
/// usuário definiu nas variáveis `MALLOC_*` vale.
pub fn limit_allocator() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    for (var, param, value) in [
        ("MALLOC_ARENA_MAX", libc::M_ARENA_MAX, 2),
        ("MALLOC_TRIM_THRESHOLD_", libc::M_TRIM_THRESHOLD, 128 * 1024),
        ("MALLOC_MMAP_THRESHOLD_", libc::M_MMAP_THRESHOLD, 128 * 1024),
    ] {
        if std::env::var_os(var).is_none() {
            // SAFETY: só ajusta parâmetros do alocador, antes de qualquer outra thread existir.
            unsafe { libc::mallopt(param, value) };
        }
    }
}
