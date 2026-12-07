//! JDKs instalados na máquina, para os perfis Java escolherem o `JAVA_HOME` de uma sugestão.
//!
//! # Regras
//!
//! - **Só leitura e sem executar nada:** a versão de um JDK vem do arquivo `release` dele
//!   (`JAVA_VERSION="17.0.2"`), nunca de rodar `java -version`. Um JDK é uma pasta com `release`,
//!   `bin/java` e `bin/javac` (um JRE não compila).
//! - **Só lugares fixos e configurados:** `/usr/lib/jvm`, `/usr/lib64/jvm`,
//!   `/Library/Java/JavaVirtualMachines` (com `Contents/Home`), `~/.sdkman/candidates/java`, `~/.jdks`,
//!   `~/.asdf/installs/java`, as pastas de `~/.local/share` (cada uma pode guardar JDKs, como
//!   `~/.local/share/<ferramenta>/temurin-17`) e as de `AV_JDK_DIRS` (lista separada por `:`; cada item
//!   pode ser um JDK ou uma pasta de JDKs; `;` no Windows). No Windows também as pastas dos instaladores
//!   em `%ProgramFiles%` (`Java`, `Eclipse Adoptium`, `Microsoft`, `Zulu`...), e os executáveis são
//!   `java.exe` e `javac.exe`; `~` é [`crate::paths::home`]. Nunca um caminho vindo do cliente nem do
//!   repositório.
//! - Busca limitada: [`MAX_CHILDREN`] subpastas por lugar, [`MAX_PROBES`] pastas examinadas no total e
//!   `release` de até [`MAX_RELEASE_BYTES`]. Links são seguidos (os lugares são do sistema ou do
//!   usuário), e o mesmo JDK achado por dois caminhos conta uma vez.
//! - **JDK do ambiente do daemon:** o de `JAVA_HOME`, ou o do `java` achado no `PATH` (com os links
//!   resolvidos). É uma aproximação: o serviço roda num shell de login, que ainda pode mudar o PATH.

use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Subpastas examinadas em cada lugar.
pub const MAX_CHILDREN: usize = 64;
/// Pastas examinadas no total numa varredura.
pub const MAX_PROBES: usize = 2000;
/// Tamanho máximo do arquivo `release`.
pub const MAX_RELEASE_BYTES: u64 = 64 * 1024;
/// Extensão dos executáveis (`java.exe` no Windows).
const EXE: &str = std::env::consts::EXE_SUFFIX;

/// Pastas em que os instaladores do Windows põem os JDKs, dentro de `%ProgramFiles%`: Oracle (`Java`),
/// Temurin (`Eclipse Adoptium`), Microsoft, Azul (`Zulu`), Amazon Corretto, Liberica (`BellSoft`) e Semeru.
/// Vazio fora do Windows.
fn windows_dirs() -> Vec<PathBuf> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let Some(program_files) = std::env::var_os("ProgramFiles").filter(|v| !v.is_empty()).map(PathBuf::from) else {
        return Vec::new();
    };
    ["Java", "Eclipse Adoptium", "Microsoft", "Zulu", "Amazon Corretto", "BellSoft", "Semeru"]
        .iter()
        .map(|vendor| program_files.join(vendor))
        .collect()
}

/// Um JDK achado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jdk {
    /// Pasta do JDK (o `JAVA_HOME`), como foi achada.
    pub home: PathBuf,
    /// Versão principal (8, 11, 17...).
    pub major: u32,
    /// Versão completa do `release` (`17.0.21`).
    pub version: String,
}

/// Onde procurar JDKs. Os testes montam à mão; o daemon usa [`JdkLocations::from_env`].
#[derive(Debug, Clone, Default)]
pub struct JdkLocations {
    /// Lugares que guardam JDKs (ou são um JDK), na ordem.
    pub dirs: Vec<PathBuf>,
    /// `JAVA_HOME` do daemon.
    pub java_home: Option<PathBuf>,
    /// `PATH` do daemon, para achar o `java` padrão.
    pub path: Option<OsString>,
}

/// As pastas de `AV_JDK_DIRS` (separadas por `:`), sem itens vazios.
pub fn configured_dirs() -> Vec<PathBuf> {
    std::env::var_os("AV_JDK_DIRS").map(|v| split_dirs(&v)).unwrap_or_default()
}

fn split_dirs(value: &std::ffi::OsStr) -> Vec<PathBuf> {
    std::env::split_paths(value).filter(|p| !p.as_os_str().is_empty()).collect()
}

impl JdkLocations {
    /// Os lugares conhecidos mais os de `AV_JDK_DIRS`, e o JDK do ambiente do daemon.
    pub fn from_env() -> Self {
        let mut dirs: Vec<PathBuf> =
            ["/usr/lib/jvm", "/usr/lib64/jvm", "/Library/Java/JavaVirtualMachines"].iter().map(PathBuf::from).collect();
        dirs.extend(windows_dirs());
        if let Some(home) = crate::paths::home() {
            for rel in [".sdkman/candidates/java", ".jdks", ".asdf/installs/java"] {
                dirs.push(home.join(rel));
            }
            // Cada pasta de `~/.local/share` pode guardar JDKs (`~/.local/share/<ferramenta>/temurin-17`).
            let share = home.join(".local/share");
            if let Ok(entries) = fs::read_dir(&share) {
                let mut children: Vec<PathBuf> = entries
                    .flatten()
                    .take(MAX_CHILDREN * 4)
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                    .map(|e| e.path())
                    .collect();
                children.sort();
                dirs.extend(children);
            }
        }
        dirs.extend(configured_dirs());
        JdkLocations {
            dirs,
            java_home: std::env::var_os("JAVA_HOME").filter(|v| !v.is_empty()).map(PathBuf::from),
            path: std::env::var_os("PATH"),
        }
    }

    /// Os JDKs dos lugares, do mais novo para o mais velho (e por caminho), sem repetir.
    pub fn installed(&self) -> Vec<Jdk> {
        let mut found: Vec<(PathBuf, Jdk)> = Vec::new();
        let mut probes = 0usize;
        fn consider(dir: &Path, found: &mut Vec<(PathBuf, Jdk)>) {
            for home in [dir.to_path_buf(), dir.join("Contents/Home")] {
                let Some(jdk) = probe(&home) else { continue };
                let canonical = home.canonicalize().unwrap_or_else(|_| home.clone());
                if !found.iter().any(|(c, _)| *c == canonical) {
                    found.push((canonical, jdk));
                }
                return;
            }
        }
        for dir in &self.dirs {
            if probes >= MAX_PROBES {
                break;
            }
            probes += 1;
            if is_jdk_dir(dir) {
                consider(dir, &mut found);
                continue;
            }
            let Ok(entries) = fs::read_dir(dir) else { continue };
            // `default`, `current` e afins costumam ser links para um JDK da mesma pasta: as pastas de
            // verdade vêm primeiro, e o caminho canônico evita contar o mesmo JDK duas vezes.
            let mut children: Vec<(bool, PathBuf)> = entries
                .flatten()
                .take(MAX_CHILDREN)
                .map(|e| (e.file_type().is_ok_and(|t| t.is_symlink()), e.path()))
                .collect();
            children.sort();
            for (_, child) in children {
                if probes >= MAX_PROBES {
                    break;
                }
                probes += 1;
                if child.is_dir() {
                    consider(&child, &mut found);
                }
            }
        }
        let mut jdks: Vec<Jdk> = found.into_iter().map(|(_, jdk)| jdk).collect();
        jdks.sort_by(|a, b| version_key(&b.version).cmp(&version_key(&a.version)).then_with(|| a.home.cmp(&b.home)));
        jdks
    }

    /// O JDK que o daemon usaria: `JAVA_HOME`, ou o do `java` no `PATH`.
    pub fn current(&self) -> Option<Jdk> {
        if let Some(home) = &self.java_home {
            return probe(home);
        }
        let path = self.path.as_ref()?;
        for dir in std::env::split_paths(path) {
            let java = dir.join(format!("java{EXE}"));
            if !java.is_file() {
                continue;
            }
            // `/usr/bin/java` → `/usr/lib/jvm/<jdk>/bin/java`: o JDK é a pasta dois níveis acima. No JDK 8 o
            // `java` fica em `<jdk>/jre/bin/java`, e o JDK é um nível acima do `jre`.
            let Ok(real) = crate::paths::canonicalize(&java) else { continue };
            let Some(home) = real.parent().and_then(Path::parent) else { continue };
            let jdk = probe(home).or_else(|| (home.file_name()? == "jre").then(|| home.parent()).flatten().and_then(probe));
            return jdk;
        }
        None
    }
}

fn is_jdk_dir(dir: &Path) -> bool {
    dir.join("release").is_file() || dir.join("Contents/Home/release").is_file()
}

/// O JDK da pasta, se ela tiver `release` com `JAVA_VERSION`, `bin/java` e `bin/javac`.
pub fn probe(home: &Path) -> Option<Jdk> {
    if !home.join(format!("bin/java{EXE}")).is_file() || !home.join(format!("bin/javac{EXE}")).is_file() {
        return None;
    }
    let file = fs::File::open(home.join("release")).ok()?;
    if file.metadata().ok()?.len() > MAX_RELEASE_BYTES {
        return None;
    }
    let mut text = String::new();
    file.take(MAX_RELEASE_BYTES).read_to_string(&mut text).ok()?;
    let version = text.lines().find_map(|line| {
        let value = line.trim().strip_prefix("JAVA_VERSION=")?;
        Some(value.trim().trim_matches('"').to_owned())
    })?;
    let major = major_version(&version)?;
    Some(Jdk { home: home.to_path_buf(), major, version })
}

/// Versão principal de um texto de versão do Java: `1.8.0_392` → 8, `17.0.2` → 17, `21` → 21.
pub fn major_version(text: &str) -> Option<u32> {
    let text = text.trim();
    let mut parts = text.split(|c: char| !c.is_ascii_digit());
    let first: u32 = parts.next()?.parse().ok()?;
    let major = if first == 1 { parts.next()?.parse().ok()? } else { first };
    (1..=99).contains(&major).then_some(major)
}

fn version_key(version: &str) -> Vec<u32> {
    version.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Cria um JDK falso (só os arquivos que a detecção lê).
    pub(crate) fn fake_jdk(home: &Path, version: &str) {
        fs::create_dir_all(home.join("bin")).unwrap();
        fs::write(home.join(format!("bin/java{EXE}")), "").unwrap();
        fs::write(home.join(format!("bin/javac{EXE}")), "").unwrap();
        fs::write(home.join("release"), format!("IMPLEMENTOR=\"Teste\"\nJAVA_VERSION=\"{version}\"\n")).unwrap();
    }

    #[test]
    fn versao_principal() {
        assert_eq!(major_version("1.8.0_392"), Some(8));
        assert_eq!(major_version("17.0.21"), Some(17));
        assert_eq!(major_version("21"), Some(21));
        assert_eq!(major_version(" 11 "), Some(11));
        assert_eq!(major_version("x"), None);
        assert_eq!(major_version("1"), None);
    }

    #[test]
    fn acha_jdks_pelos_arquivos_release_sem_repetir() {
        let dir = tempfile::tempdir().unwrap();
        let jvm = dir.path().join("jvm");
        fake_jdk(&jvm.join("temurin-17"), "17.0.21");
        fake_jdk(&jvm.join("temurin-17-velho"), "17.0.2");
        fake_jdk(&jvm.join("jdk-21"), "21.0.1");
        // Um JRE (sem javac) não conta; nem pasta sem `release`.
        fake_jdk(&jvm.join("jre-11"), "11.0.1");
        fs::remove_file(jvm.join(format!("jre-11/bin/javac{EXE}"))).unwrap();
        fs::create_dir_all(jvm.join("vazio")).unwrap();
        av_fake_cli::symlink(&jvm.join("jdk-21"), &jvm.join("default"));
        // Um item de `AV_JDK_DIRS` que já é um JDK.
        let solto = dir.path().join("solto");
        fake_jdk(&solto, "1.8.0_392");
        let locations = JdkLocations { dirs: vec![jvm.clone(), solto.clone(), dir.path().join("nao-existe")], ..Default::default() };
        let found: Vec<(u32, String)> =
            locations.installed().into_iter().map(|j| (j.major, j.home.file_name().unwrap().to_string_lossy().into_owned())).collect();
        assert_eq!(
            found,
            [(21, "jdk-21".into()), (17, "temurin-17".into()), (17, "temurin-17-velho".into()), (8, "solto".into())]
        );
    }

    #[test]
    fn jdk_do_ambiente_pelo_java_home_ou_pelo_path() {
        let dir = tempfile::tempdir().unwrap();
        let jdk = dir.path().join("jdk-21");
        fake_jdk(&jdk, "21.0.1");
        let by_home = JdkLocations { java_home: Some(jdk.clone()), ..Default::default() };
        assert_eq!(by_home.current().map(|j| j.major), Some(21));
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        if av_fake_cli::symlink(&jdk.join(format!("bin/java{EXE}")), &bin.join(format!("java{EXE}"))) {
            let by_path = JdkLocations { path: Some(bin.into_os_string()), ..Default::default() };
            assert_eq!(by_path.current().map(|j| j.major), Some(21));
        }
        assert_eq!(JdkLocations::default().current(), None);
        // JDK 8 do Debian: o `java` do PATH aponta para `<jdk>/jre/bin/java`.
        let jdk8 = dir.path().join("java-8");
        fake_jdk(&jdk8, "1.8.0_392");
        fs::create_dir_all(jdk8.join("jre/bin")).unwrap();
        fs::write(jdk8.join(format!("jre/bin/java{EXE}")), "").unwrap();
        let bin8 = dir.path().join("bin8");
        fs::create_dir_all(&bin8).unwrap();
        if av_fake_cli::symlink(&jdk8.join(format!("jre/bin/java{EXE}")), &bin8.join(format!("java{EXE}"))) {
            let by_path = JdkLocations { path: Some(bin8.into_os_string()), ..Default::default() };
            assert_eq!(by_path.current().map(|j| j.major), Some(8));
        }
        assert!(split_dirs(&std::env::join_paths(["/a", "", "/b"]).unwrap()).len() == 2);
    }
}
