//! Pastas abertas sem seguir links, para ler, gravar e mudar nomes dentro de uma raiz
//! que um agent pode estar mexendo ao mesmo tempo.
//!
//! Quem usa: a leitura dos perfis de serviço (`service_profiles::ProjectFiles`), a cópia do
//! `.worktreeinclude` (`git::include`) e os arquivos do editor do daemon (`av-daemon`, `files.rs`). Regras:
//!
//! - **Nada segue link.** Um link (no Windows, também junção) no caminho é erro; na listagem, um
//!   link aparece como [`Kind::Other`]; [`Dir::open_regular`] devolve `None` para ele.
//! - **Um nome por vez.** Os métodos recebem um nome dentro da pasta, nunca um caminho: separador,
//!   `.` e `..` (e, no Windows, `:` de fluxo alternativo) são recusados com `InvalidInput`.
//! - **Unix:** cada nível é um descritor aberto com `openat` e `O_NOFOLLOW`; trocar uma pasta por
//!   link depois de aberta não muda o que o descritor aponta.
//! - **Windows:** não há `openat` na biblioteca padrão. Cada nível fica aberto (handle com
//!   `FILE_FLAG_OPEN_REPARSE_POINT`, sem `FILE_SHARE_DELETE`) enquanto o [`Dir`] existe: ninguém
//!   renomeia nem apaga essas pastas no meio, então o caminho guardado continua levando a elas. As
//!   pastas acima da raiz não são conferidas (no Unix, um link ali já recusa a raiz).

use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io;
use std::path::Path;

/// O que um nome é, sem seguir link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    /// Link, junção, dispositivo, fila... Nada que as regras deixem abrir.
    Other,
}

/// `.git` em qualquer grafia que o sistema abriria como `.git`.
pub fn is_git(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else { return false };
    // No Windows, `.git.` e `.git ` abrem a mesma pasta.
    #[cfg(windows)]
    let name = name.trim_end_matches(['.', ' ']);
    name.eq_ignore_ascii_case(".git")
}

fn check_name(name: &OsStr) -> io::Result<()> {
    let bytes = name.as_encoded_bytes();
    let separator = |b: &u8| *b == b'/' || (cfg!(windows) && matches!(*b, b'\\' | b':'));
    if bytes.is_empty() || name == "." || name == ".." || bytes.iter().any(separator) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "nome de arquivo inválido"));
    }
    Ok(())
}

pub use imp::Dir;

#[cfg(unix)]
mod imp {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Component;

    use rustix::fd::OwnedFd;
    use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};

    use super::*;

    const DIRECTORY: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

    /// Pasta aberta por descritor. Ver as regras no topo do módulo.
    pub struct Dir(OwnedFd);

    fn kind_of(kind: FileType) -> Kind {
        match kind {
            FileType::RegularFile => Kind::File,
            FileType::Directory => Kind::Dir,
            _ => Kind::Other,
        }
    }

    impl Dir {
        /// Abre `path` (absoluto) a partir de `/`, nível por nível, sem seguir link em nenhum.
        pub fn open(path: &Path) -> io::Result<Self> {
            if !path.has_root() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "caminho de pasta relativo"));
            }
            let mut dir = fs::open("/", DIRECTORY, Mode::empty())?;
            for component in path.components() {
                match component {
                    Component::RootDir | Component::CurDir => {}
                    Component::Normal(name) => dir = fs::openat(&dir, name, DIRECTORY, Mode::empty())?,
                    _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "caminho de pasta inválido")),
                }
            }
            Ok(Self(dir))
        }

        pub fn try_clone(&self) -> io::Result<Self> {
            Ok(Self(rustix::io::fcntl_dupfd_cloexec(&self.0, 0)?))
        }

        pub fn open_dir(&self, name: &OsStr) -> io::Result<Self> {
            check_name(name)?;
            Ok(Self(fs::openat(&self.0, name, DIRECTORY, Mode::empty())?))
        }

        pub fn kind(&self, name: &OsStr) -> io::Result<Kind> {
            check_name(name)?;
            let stat = fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW)?;
            Ok(kind_of(FileType::from_raw_mode(stat.st_mode)))
        }

        /// Entradas da pasta (sem `.` e `..`). Some quem sumiu entre a listagem e a consulta do tipo.
        pub fn entries(&self) -> io::Result<impl Iterator<Item = io::Result<(OsString, Kind)>> + '_> {
            let entries = fs::Dir::read_from(&self.0)?;
            Ok(entries.filter_map(move |entry| {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(err) => return Some(Err(err.into())),
                };
                let name = OsStr::from_bytes(entry.file_name().to_bytes());
                if name == "." || name == ".." {
                    return None;
                }
                let kind = match entry.file_type() {
                    FileType::Unknown => match fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW) {
                        Ok(stat) => FileType::from_raw_mode(stat.st_mode),
                        Err(rustix::io::Errno::NOENT) => return None,
                        Err(err) => return Some(Err(err.into())),
                    },
                    kind => kind,
                };
                Some(Ok((name.to_owned(), kind_of(kind))))
            }))
        }

        /// Abre só leitura um arquivo regular; `None` se o nome é outra coisa (link inclusive).
        pub fn open_regular(&self, name: &OsStr) -> io::Result<Option<File>> {
            if self.kind(name)? != Kind::File {
                return Ok(None);
            }
            // `NONBLOCK`: se trocaram por uma fila entre as duas chamadas, a abertura não trava.
            let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
            let file = File::from(fs::openat(&self.0, name, flags, Mode::empty())?);
            Ok(file.metadata()?.is_file().then_some(file))
        }

        /// Cria um arquivo vazio. `AlreadyExists` se o nome já está em uso, até por um link.
        pub fn create_file(&self, name: &OsStr) -> io::Result<()> {
            check_name(name)?;
            let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            fs::openat(&self.0, name, flags, Mode::from_raw_mode(0o666))?;
            Ok(())
        }

        /// Cria uma pasta. `AlreadyExists` se o nome já está em uso.
        pub fn create_dir(&self, name: &OsStr) -> io::Result<()> {
            check_name(name)?;
            Ok(fs::mkdirat(&self.0, name, Mode::from_raw_mode(0o777))?)
        }

        /// Leva `name` para `to` com o nome `target`. Nunca troca o que já está lá (`AlreadyExists`).
        pub fn rename(&self, name: &OsStr, to: &Self, target: &OsStr) -> io::Result<()> {
            check_name(name)?;
            check_name(target)?;
            match fs::renameat_with(&self.0, name, &to.0, target, fs::RenameFlags::NOREPLACE) {
                // Sistema de arquivos sem `RENAME_NOREPLACE` (alguns de rede): confere antes.
                Err(rustix::io::Errno::INVAL | rustix::io::Errno::NOSYS) => {
                    match fs::statat(&to.0, target, AtFlags::SYMLINK_NOFOLLOW) {
                        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
                        Err(rustix::io::Errno::NOENT) => Ok(fs::renameat(&self.0, name, &to.0, target)?),
                        Err(err) => Err(err.into()),
                    }
                }
                other => Ok(other?),
            }
        }

        /// Erro se o usuário do daemon não pode gravar no nome. Trocar um arquivo só depende da pasta, então isto é conferido antes.
        pub fn check_writable(&self, name: &OsStr) -> io::Result<()> {
            check_name(name)?;
            Ok(fs::accessat(&self.0, name, fs::Access::WRITE_OK, AtFlags::SYMLINK_NOFOLLOW)?)
        }

        /// Cria um arquivo para gravar, só do dono. `AlreadyExists` se o nome já está em uso.
        pub fn create_new(&self, name: &OsStr) -> io::Result<File> {
            check_name(name)?;
            let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            Ok(File::from(fs::openat(&self.0, name, flags, Mode::RUSR | Mode::WUSR)?))
        }

        /// Dá a `file` as permissões (`rwx` de dono, grupo e outros) de `like`.
        pub fn copy_permissions(file: &File, like: &Metadata) -> io::Result<()> {
            file.set_permissions(std::fs::Permissions::from_mode(like.permissions().mode() & 0o777))
        }

        /// Dá a esta pasta as permissões de `like`, sem tirar as do dono: ele ainda precisa gravar nela e apagá-la.
        pub fn copy_dir_permissions(&self, like: &Self) -> io::Result<()> {
            let mode = Mode::from_raw_mode(fs::fstat(&like.0)?.st_mode & 0o777);
            Ok(fs::fchmod(&self.0, mode | Mode::RWXU)?)
        }

        /// Põe `from` no lugar de `to`, os dois nesta pasta, de uma vez só.
        pub fn replace(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
            check_name(from)?;
            check_name(to)?;
            Ok(fs::renameat(&self.0, from, &self.0, to)?)
        }

        pub fn remove_file(&self, name: &OsStr) -> io::Result<()> {
            check_name(name)?;
            Ok(fs::unlinkat(&self.0, name, AtFlags::empty())?)
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::path::PathBuf;
    use std::sync::Arc;

    use super::*;

    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

    /// Pasta pelo caminho, com o handle dela e os de cada nível acima, até a raiz, abertos. Ver as
    /// regras no topo do módulo.
    pub struct Dir {
        path: PathBuf,
        held: Vec<Arc<File>>,
    }

    fn not_dir() -> io::Error {
        io::Error::new(io::ErrorKind::NotADirectory, "não é uma pasta (ou é um link)")
    }

    /// Abre a pasta sem seguir o link, se for um, e a segura sem deixar renomear nem apagar.
    fn hold(path: &Path) -> io::Result<File> {
        let handle = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let meta = handle.metadata()?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(not_dir());
        }
        Ok(handle)
    }

    /// Um arquivo novo. No nome de uma pasta, o Windows responde "acesso negado": aqui, é o mesmo `AlreadyExists` do Linux.
    fn create(path: &Path) -> io::Result<File> {
        File::options().write(true).create_new(true).open(path).map_err(|err| {
            if err.kind() == io::ErrorKind::PermissionDenied && std::fs::symlink_metadata(path).is_ok() {
                return io::ErrorKind::AlreadyExists.into();
            }
            err
        })
    }

    fn kind_of(meta: &Metadata) -> Kind {
        // `is_symlink` no Windows cobre link simbólico e junção (pontos de nova análise de nome).
        let kind = meta.file_type();
        if kind.is_symlink() {
            Kind::Other
        } else if kind.is_dir() {
            Kind::Dir
        } else if kind.is_file() {
            Kind::File
        } else {
            Kind::Other
        }
    }

    impl Dir {
        /// Abre `path` (absoluto). Só a própria pasta é conferida: as de cima não ficam presas.
        pub fn open(path: &Path) -> io::Result<Self> {
            if !path.is_absolute() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "caminho de pasta relativo"));
            }
            let path = std::path::absolute(path)?;
            let handle = hold(&path)?;
            Ok(Self { path, held: vec![Arc::new(handle)] })
        }

        pub fn try_clone(&self) -> io::Result<Self> {
            Ok(Self { path: self.path.clone(), held: self.held.clone() })
        }

        pub fn open_dir(&self, name: &OsStr) -> io::Result<Self> {
            check_name(name)?;
            let path = self.path.join(name);
            let handle = hold(&path)?;
            let mut held = self.held.clone();
            held.push(Arc::new(handle));
            Ok(Self { path, held })
        }

        pub fn kind(&self, name: &OsStr) -> io::Result<Kind> {
            check_name(name)?;
            Ok(kind_of(&std::fs::symlink_metadata(self.path.join(name))?))
        }

        /// Entradas da pasta. Some quem sumiu entre a listagem e a consulta do tipo.
        pub fn entries(&self) -> io::Result<impl Iterator<Item = io::Result<(OsString, Kind)>> + '_> {
            Ok(std::fs::read_dir(&self.path)?.filter_map(|entry| {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(err) => return Some(Err(err)),
                };
                // `DirEntry::metadata` no Windows não segue link.
                match entry.metadata() {
                    Ok(meta) => Some(Ok((entry.file_name(), kind_of(&meta)))),
                    Err(err) if err.kind() == io::ErrorKind::NotFound => None,
                    Err(err) => Some(Err(err)),
                }
            }))
        }

        /// Abre só leitura um arquivo regular; `None` se o nome é outra coisa (link inclusive).
        pub fn open_regular(&self, name: &OsStr) -> io::Result<Option<File>> {
            if self.kind(name)? != Kind::File {
                return Ok(None);
            }
            let path = self.path.join(name);
            // Abre o próprio ponto de nova análise, se for um, para recusar link no handle aberto.
            let file = File::options().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&path)?;
            let meta = file.metadata()?;
            if kind_of(&meta) != Kind::File {
                return Ok(None);
            }
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                return Ok(Some(file));
            }
            // Ponto de nova análise que não é link (arquivo do OneDrive, deduplicação...): só o
            // filtro dele sabe ler, então abre de novo pelo caminho normal, com a pasta presa.
            drop(file);
            let file = File::open(&path)?;
            let meta = file.metadata()?;
            Ok((kind_of(&meta) == Kind::File).then_some(file))
        }

        /// Cria um arquivo vazio. `AlreadyExists` se o nome já está em uso, até por um link.
        pub fn create_file(&self, name: &OsStr) -> io::Result<()> {
            check_name(name)?;
            create(&self.path.join(name)).map(drop)
        }

        /// Cria uma pasta. `AlreadyExists` se o nome já está em uso.
        pub fn create_dir(&self, name: &OsStr) -> io::Result<()> {
            check_name(name)?;
            std::fs::create_dir(self.path.join(name))
        }

        /// Leva `name` para `to` com o nome `target`. Nunca troca o que já está lá (`AlreadyExists`).
        pub fn rename(&self, name: &OsStr, to: &Self, target: &OsStr) -> io::Result<()> {
            check_name(name)?;
            check_name(target)?;
            let (from, dest) = (self.path.join(name), to.path.join(target));
            // Mudar só maiúsculas de um nome é o mesmo arquivo no Windows: não é conflito.
            let same = self.path == to.path && name.to_string_lossy().to_lowercase() == target.to_string_lossy().to_lowercase();
            if !same && std::fs::symlink_metadata(&dest).is_ok() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            std::fs::rename(from, dest)
        }

        /// Erro se o arquivo está marcado só leitura.
        pub fn check_writable(&self, name: &OsStr) -> io::Result<()> {
            check_name(name)?;
            if std::fs::symlink_metadata(self.path.join(name))?.permissions().readonly() {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "arquivo só leitura"));
            }
            Ok(())
        }

        /// Cria um arquivo para gravar. `AlreadyExists` se o nome já está em uso.
        pub fn create_new(&self, name: &OsStr) -> io::Result<File> {
            check_name(name)?;
            create(&self.path.join(name))
        }

        /// No Windows não há bits de permissão a copiar; o arquivo novo herda a ACL da pasta.
        pub fn copy_permissions(_file: &File, _like: &Metadata) -> io::Result<()> {
            Ok(())
        }

        /// Como em [`Self::copy_permissions`]: a pasta nova herda a ACL da de cima.
        pub fn copy_dir_permissions(&self, _like: &Self) -> io::Result<()> {
            Ok(())
        }

        /// Põe `from` no lugar de `to`, os dois nesta pasta (`MoveFileEx` com substituição).
        pub fn replace(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
            check_name(from)?;
            check_name(to)?;
            std::fs::rename(self.path.join(from), self.path.join(to))
        }

        pub fn remove_file(&self, name: &OsStr) -> io::Result<()> {
            check_name(name)?;
            std::fs::remove_file(self.path.join(name))
        }
    }
}
