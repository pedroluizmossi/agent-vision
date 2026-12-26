//! O que a CLI (`av plugin`) usa para quem escreve plugins, fora do daemon: conferir uma pasta de plugin
//! sem executar nada ([`validate`]), copiá-la para a pasta dos plugins ([`install_dir`], regras em
//! `install.rs`), extrair um `.tar.gz` ([`extract_archive`], regras em `archive.rs`), apagar um instalado
//! ([`remove_installed`]) e abri-lo no sandbox para um teste curto ([`check_run`], regras em `check.rs`).
//!
//! Regras:
//!
//! - **Nada aqui liga um plugin.** Ligar é aprovar as permissões, e isso é sempre do usuário, pela rota
//!   `POST /api/plugins/{id}/enable` (o app ou o `av plugin enable`, que mostram o que o plugin pede antes).
//! - **A pasta é conteúdo não confiável:** a leitura é a mesma do daemon ([`manifest::load_as`]), e o
//!   interpretador é conferido pela regra do sandbox ([`sandbox::check_interpreter`]), sem abrir processo. O
//!   começo do programa (a linha `#!`) é lido como texto, com teto, só para avisar de um interpretador que o
//!   sandbox não enxerga.

mod archive;
mod check;
mod install;
pub(super) use install::Staging;

use std::path::{Path, PathBuf};

use serde::Serialize;

pub use check::{CheckReport, Step, check_run};
pub use install::{
    Extracted, Installed, Snapshot, extract_archive, install_dir, installed_manifest, manifest_changes, remove_installed,
    source_snapshot,
};

/// O começo do resumo do conteúdo (`sha256:0123456789ab`), para a tela.
pub fn short_digest(digest: &str) -> String {
    super::digest::short(digest)
}

/// `id` de plugin válido (`^[a-z][a-z0-9-]{1,31}$`).
pub fn valid_id(id: &str) -> bool {
    manifest::valid_id(id)
}

/// O id é de um plugin que já vem com o app: nenhum outro pode usá-lo.
pub fn reserved_id(id: &str) -> bool {
    super::embedded::get(id).is_some()
}

pub use super::manifest::{MANIFEST_FILE, Manifest};
use super::manifest;
pub use crate::sandbox::Availability;
use crate::sandbox;

/// Um texto que veio do plugin (saída de erro, `log`, nome de arquivo, resposta) pronto para o terminal: sem
/// caracteres de controle (uma sequência de escape poderia reescrever o que a CLI já mostrou), menos a tabulação.
pub(crate) fn printable(text: &str) -> String {
    text.chars().map(|c| if c.is_control() && c != '\t' { ' ' } else { c }).collect()
}

/// Os escopos da API com a descrição, na ordem da tabela de escopos (a mesma dos tokens com escopo).
pub fn scope_descriptions() -> &'static [(&'static str, &'static str)] {
    crate::scopes::ALL
}

/// O sandbox desta máquina (a primeira chamada roda um teste real e bloqueia por alguns segundos).
pub fn sandbox() -> Availability {
    sandbox::detect()
}

/// Resultado de [`validate`].
#[derive(Debug, Clone, Serialize)]
pub struct Validation {
    /// A pasta conferida.
    pub dir: PathBuf,
    /// O manifesto, quando ele é válido.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manifest: Option<Manifest>,
    /// Por que o manifesto (ou o esquema das configurações) é inválido.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// O interpretador que o sandbox vai executar, conferido.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interpreter: Option<Interpreter>,
    /// O que não impede o plugin de ser instalado, mas vai dar errado (ou merece atenção).
    pub warnings: Vec<String>,
}

impl Validation {
    /// Passa: manifesto válido e interpretador aceito pelo sandbox.
    pub fn ok(&self) -> bool {
        self.error.is_none() && self.interpreter.as_ref().is_some_and(|i| i.refused.is_none())
    }
}

/// O executável de um plugin (o `command[0]`, ou o interpretador da linha `#!` dele) diante do sandbox.
#[derive(Debug, Clone, Serialize)]
pub struct Interpreter {
    /// O caminho conferido (canônico quando existe).
    pub path: PathBuf,
    /// De onde veio: `command` ou `shebang`.
    pub from: &'static str,
    /// Por que o sandbox recusa (`None`: aceito).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// O que fazer, quando recusado.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// Quanto da linha `#!` do programa é lido.
const SHEBANG_BYTES: usize = 256;

/// O `PATH` dentro do sandbox (o mesmo de `sandbox/linux.rs`): onde o `#!/usr/bin/env x` procura.
const SANDBOX_PATH: &[&str] = &["/usr/local/bin", "/usr/bin", "/bin"];

/// Confere uma pasta de plugin como o daemon a leria, sem executar nada. A pasta pode ter outro nome que
/// não o `id` (uma pasta de origem): instalada, ela vira `plugins/<id>`.
pub fn validate(dir: &Path) -> Validation {
    let mut out = Validation { dir: dir.to_owned(), manifest: None, error: None, interpreter: None, warnings: Vec::new() };
    let root = match dir.canonicalize() {
        Ok(root) if root.is_dir() => root,
        Ok(_) => {
            out.error = Some(format!("{} não é uma pasta", dir.display()));
            return out;
        }
        Err(e) => {
            out.error = Some(format!("não deu para abrir {}: {e}", dir.display()));
            return out;
        }
    };
    out.dir = root.clone();
    let manifest = match manifest::load_as(&root, None, &super::is_known_scope) {
        Ok(m) => m,
        Err(e) => {
            if let Some(program) = missing_absolute_program(&root) {
                out.warnings.push(format!("{} não existe nesta máquina. {}", program.display(), hint()));
            }
            out.error = Some(e);
            return out;
        }
    };
    let folder = root.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if folder != manifest.id {
        out.warnings.push(format!(
            "a pasta se chama {} e o id é {}: instalado, o plugin fica em plugins/{} (o nome da pasta precisa ser o id)",
            manifest::clip(folder, 64),
            manifest.id,
            manifest.id
        ));
    }
    if let Some(warning) = not_executable(&manifest.program) {
        out.warnings.push(warning);
    }
    let mut interpreter = check(&manifest.program, &root, "command");
    if interpreter.refused.is_none() {
        // Um script da pasta do plugin: o sandbox aceita o arquivo, mas quem roda é o interpretador do `#!`.
        match shebang(&manifest.program) {
            Some(Shebang::Path(path)) => {
                let checked = check(&path, &root, "shebang");
                if checked.refused.is_some() {
                    interpreter = checked;
                }
            }
            Some(Shebang::Env(name)) if !SANDBOX_PATH.iter().any(|dir| Path::new(dir).join(&name).is_file()) => {
                out.warnings.push(format!(
                    "a linha #! usa `env {name}`, e {name} não está nas pastas do sistema ({}): dentro do sandbox o env não o acha. {}",
                    SANDBOX_PATH.join(", "),
                    hint()
                ));
            }
            Some(Shebang::Env(_)) | None => {}
        }
    }
    out.interpreter = Some(interpreter);
    if root.join("data").exists() {
        out.warnings.push(
            "a pasta tem `data/`: é a pasta gravável do plugin instalado; o `av plugin install` e o `av plugin dev` não a copiam".into(),
        );
    }
    out.manifest = Some(manifest);
    out
}

/// O `command[0]` do manifesto, quando é um caminho absoluto que não existe (um `/usr/bin/node` numa máquina sem
/// node): o erro da leitura diz só "não existe", e o aviso diz a saída.
fn missing_absolute_program(root: &Path) -> Option<PathBuf> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(root.join(MANIFEST_FILE)).ok()?.take(manifest::MAX_MANIFEST_BYTES).read_to_string(&mut text).ok()?;
    let value: toml::Value = toml::from_str(&text).ok()?;
    let program = PathBuf::from(value.get("command")?.as_array()?.first()?.as_str()?);
    (program.is_absolute() && !program.exists()).then_some(program)
}

fn check(program: &Path, root: &Path, from: &'static str) -> Interpreter {
    match sandbox::check_interpreter(program, root) {
        Ok(path) => Interpreter { path, from, refused: None, hint: None },
        Err(reason) => Interpreter {
            path: program.canonicalize().unwrap_or_else(|_| program.to_owned()),
            from,
            refused: Some(reason),
            hint: Some(hint()),
        },
    }
}

/// A saída prática para um interpretador que o sandbox não enxerga.
fn hint() -> String {
    "O sandbox só monta as pastas do sistema e a pasta do plugin. Saídas: instale o interpretador pelo \
     gerenciador de pacotes do sistema (ele fica em /usr/bin) e use esse caminho no `command`, ou empacote um \
     binário dentro da pasta do plugin (por exemplo `bin/node`) e aponte o `command` para ele. Gerenciadores de \
     versão como nvm, pyenv e asdf instalam no HOME, que o sandbox não monta."
        .into()
}

enum Shebang {
    /// `#!/caminho/do/interpretador`.
    Path(PathBuf),
    /// `#!/usr/bin/env nome`.
    Env(String),
}

/// A linha `#!` do programa, se ele é um script.
fn shebang(program: &Path) -> Option<Shebang> {
    use std::io::Read;
    let mut head = Vec::with_capacity(SHEBANG_BYTES);
    std::fs::File::open(program).ok()?.take(SHEBANG_BYTES as u64).read_to_end(&mut head).ok()?;
    let line = head.strip_prefix(b"#!")?;
    let line = String::from_utf8_lossy(line.split(|b| *b == b'\n').next()?).into_owned();
    let mut words = line.split_whitespace();
    let interpreter = words.next()?;
    if Path::new(interpreter).file_name().is_some_and(|n| n == "env") {
        let name = words.find(|w| !w.starts_with('-'))?;
        return Some(Shebang::Env(manifest::clip(name, 64)));
    }
    Some(Shebang::Path(PathBuf::from(interpreter)))
}

/// Aviso quando o programa não tem permissão de execução (o sandbox não conseguiria abri-lo).
#[cfg(unix)]
fn not_executable(program: &Path) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(program).ok()?.permissions().mode();
    (mode & 0o111 == 0).then(|| format!("{} não tem permissão de execução (chmod +x)", program.display()))
}

#[cfg(not(unix))]
fn not_executable(_program: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFESTO: &str = "id = \"meu-plugin\"\nname = \"Meu plugin\"\nversion = \"0.1.0\"\napi = 1\ncommand = [\"bin/plugin\"]\n";

    fn pasta(nome: &str, manifesto: &str, programa: &str) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(nome);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("plugin.toml"), manifesto).unwrap();
        std::fs::write(dir.join("bin/plugin"), programa).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.join("bin/plugin"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        (tmp, dir)
    }

    #[test]
    fn pasta_valida_passa_mesmo_com_outro_nome() {
        let (_tmp, dir) = pasta("origem", MANIFESTO, "#!/bin/sh\necho oi\n");
        let v = validate(&dir);
        assert!(v.error.is_none(), "{v:?}");
        assert_eq!(v.manifest.as_ref().unwrap().id, "meu-plugin");
        assert!(v.warnings.iter().any(|w| w.contains("plugins/meu-plugin")), "{v:?}");
        #[cfg(target_os = "linux")]
        assert!(v.ok(), "{v:?}");
    }

    #[test]
    fn manifesto_invalido_vem_com_o_erro_do_daemon() {
        let (_tmp, dir) = pasta("meu-plugin", &MANIFESTO.replace("api = 1", "api = 7"), "");
        let v = validate(&dir);
        assert!(!v.ok());
        assert!(v.error.as_deref().unwrap().contains("api"), "{v:?}");
        assert!(validate(&dir.join("nao-existe")).error.is_some());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn interpretador_fora_do_sistema_e_recusado_com_a_saida() {
        let fora = tempfile::tempdir().unwrap();
        let node = fora.path().join("node");
        std::fs::write(&node, "").unwrap();
        let manifesto = MANIFESTO.replace("[\"bin/plugin\"]", &format!("[{:?}, \"main.js\"]", node.display().to_string()));
        let (_tmp, dir) = pasta("meu-plugin", &manifesto, "");
        let v = validate(&dir);
        assert!(v.error.is_none() && !v.ok(), "{v:?}");
        let interpreter = v.interpreter.unwrap();
        assert!(interpreter.refused.unwrap().contains("fora do sandbox"));
        assert!(interpreter.hint.unwrap().contains("gerenciador de pacotes"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn script_com_interpretador_de_fora_na_linha_do_shebang() {
        let fora = tempfile::tempdir().unwrap();
        let node = fora.path().join("node");
        std::fs::write(&node, "").unwrap();
        let (_tmp, dir) = pasta("meu-plugin", MANIFESTO, &format!("#!{}\n", node.display()));
        let v = validate(&dir);
        assert!(!v.ok(), "{v:?}");
        assert_eq!(v.interpreter.as_ref().unwrap().from, "shebang");

        let (_tmp, dir) = pasta("meu-plugin", MANIFESTO, "#!/usr/bin/env interpretador-que-nao-existe-av\n");
        let v = validate(&dir);
        assert!(v.ok(), "o env é do sistema: {v:?}");
        assert!(v.warnings.iter().any(|w| w.contains("interpretador-que-nao-existe-av")), "{v:?}");
    }

    /// Só no Unix: `/usr/bin/...` não é caminho absoluto no Windows (falta a unidade).
    #[cfg(unix)]
    #[test]
    fn interpretador_absoluto_que_nao_existe_ganha_a_saida() {
        let manifesto = MANIFESTO.replace("[\"bin/plugin\"]", "[\"/usr/bin/interpretador-que-nao-existe-av\", \"../main.js\"]");
        let (_tmp, dir) = pasta("meu-plugin", &manifesto, "");
        let v = validate(&dir);
        assert!(v.error.as_deref().unwrap().contains("não existe"), "{v:?}");
        assert!(v.warnings.iter().any(|w| w.contains("gerenciador de pacotes")), "{v:?}");
    }

    #[cfg(unix)]
    #[test]
    fn programa_sem_permissao_de_execucao_avisa() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, dir) = pasta("meu-plugin", MANIFESTO, "#!/bin/sh\n");
        std::fs::set_permissions(dir.join("bin/plugin"), std::fs::Permissions::from_mode(0o644)).unwrap();
        let v = validate(&dir);
        assert!(v.warnings.iter().any(|w| w.contains("chmod +x")), "{v:?}");
    }
}
