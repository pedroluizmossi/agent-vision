//! Trava do arquivo do banco: um processo do agent-vision por banco.

use std::path::Path;
use std::sync::Mutex;

/// Arquivos `<banco>.lock` (dispositivo, inode) travados por este processo. Só o Unix registra: no
/// Windows a trava é do handle e já recusa a segunda abertura do próprio processo.
static HELD_LOCKS: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());

/// Trava exclusiva de [`lock_db`]; sai quando o valor some.
pub(super) struct DbLock {
    file: Option<std::fs::File>,
    key: (u64, u64),
}

impl Drop for DbLock {
    fn drop(&mut self) {
        // Fecha e tira do registro sob o mesmo mutex: ninguém do processo abre o arquivo no meio.
        let mut held = HELD_LOCKS.lock().unwrap_or_else(|p| p.into_inner());
        drop(self.file.take());
        held.retain(|k| *k != self.key);
    }
}

/// Trava exclusiva ao lado do banco. Dois daemons no mesmo banco se atrapalham: o segundo marcaria
/// como interrompidas as tarefas que o primeiro está rodando.
///
/// É uma trava POSIX (`fcntl` com `F_SETLK`), não `flock`. A `flock` pertence à descrição do arquivo,
/// que um filho criado naquele instante (do `fork` ao `exec`) também segura: fechar o arquivo não a
/// soltava enquanto o daemon criava processos, e a próxima abertura podia falhar. A POSIX é do processo: o filho não a herda e fechar o arquivo a solta na hora. Ela
/// não conflita dentro do mesmo processo, e fechar qualquer descritor do arquivo a solta; por isso o
/// registro [`HELD_LOCKS`] recusa a segunda abertura do processo antes de abrir o arquivo.
#[cfg(unix)]
pub(super) fn lock_db(path: &Path) -> anyhow::Result<DbLock> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;

    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    let busy = || anyhow::anyhow!("o banco {} já está em uso por outro daemon do agent-vision", path.display());
    let mut held = HELD_LOCKS.lock().unwrap_or_else(|p| p.into_inner());
    if let Ok(meta) = std::fs::metadata(&name)
        && held.contains(&(meta.dev(), meta.ino()))
    {
        return Err(busy());
    }
    let file = std::fs::File::options().create(true).truncate(false).write(true).open(&name)?;
    let meta = file.metadata()?;
    let key = (meta.dev(), meta.ino());
    if held.contains(&key) {
        // Outro processo pôs o arquivo travado daqui no lugar entre as duas consultas: fechar este
        // descritor soltaria a trava de quem a tem, então ele fica aberto.
        std::mem::forget(file);
        return Err(busy());
    }
    // SAFETY: `flock` é uma struct C simples; zerada, com o tipo e a origem preenchidos, pede o
    // arquivo inteiro (`l_start` e `l_len` zero).
    let mut request: libc::flock = unsafe { std::mem::zeroed() };
    request.l_type = libc::F_WRLCK as _;
    request.l_whence = libc::SEEK_SET as _;
    // SAFETY: descritor aberto por `file` e ponteiro para uma struct válida durante a chamada.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &request) } == -1 {
        let err = std::io::Error::last_os_error();
        // A trava de outro processo: `EAGAIN` no Linux, `EACCES` em outros Unix.
        return match err.raw_os_error() {
            Some(libc::EAGAIN | libc::EACCES) => Err(busy()),
            _ => Err(err.into()),
        };
    }
    held.push(key);
    Ok(DbLock { file: Some(file), key })
}

/// No Windows a trava é `LockFileEx` (`File::try_lock`), que pertence ao handle: outro handle, do
/// mesmo processo ou de outro, é recusado, e o handle não passa aos filhos (o Rust abre sem herança).
/// Fechar o arquivo solta a trava; nada vai para [`HELD_LOCKS`].
#[cfg(windows)]
pub(super) fn lock_db(path: &Path) -> anyhow::Result<DbLock> {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    let file = std::fs::File::options().create(true).truncate(false).write(true).open(&name)?;
    match file.try_lock() {
        Ok(()) => Ok(DbLock { file: Some(file), key: (0, 0) }),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err(anyhow::anyhow!("o banco {} já está em uso por outro daemon do agent-vision", path.display()))
        }
        Err(std::fs::TryLockError::Error(err)) => Err(err.into()),
    }
}
