//! Perfis de linguagem da janela Serviços: tudo o que depende da linguagem ou do framework de um
//! serviço fica aqui, atrás de [`LanguageProfile`]. O núcleo dos serviços (`manager/services.rs` e
//! `crates/daemon/src/service.rs`) só conhece esta interface.
//!
//! # Regras
//!
//! - **Um perfil é dados mais funções puras**, compilado junto com o daemon e listado em [`PROFILES`].
//!   Não é sistema de plugins: nada de código externo. Um perfil novo (Node, Python...) implementa
//!   [`LanguageProfile`] num arquivo ao lado e entra em [`PROFILES`]; o núcleo e o app não mudam.
//! - O que um perfil descreve: como reconhecer o projeto e que serviços sugerir
//!   ([`LanguageProfile::suggest`]), as marcas de log que revelam a porta
//!   ([`LanguageProfile::port_markers`]), o formato de uma linha de stack trace
//!   ([`LanguageProfile::stack_frame`], expressão regular que o app aplica no log, com os prefixos das
//!   bibliotecas conhecidas), os formatos das linhas de log ([`LanguageProfile::log_lines`],
//!   expressões regulares que o app usa para colorir e compactar o log) e como achar o arquivo de um
//!   símbolo dentro do projeto ([`LanguageProfile::source_path`]). A URL de saúde sugerida vem junto
//!   da sugestão.
//! - **Padrões são dados**, no dialeto do JavaScript (quem aplica é o app): o core não tem motor de
//!   regex, e os testes conferem os grupos nomeados e que os testes do app usam os mesmos textos. O app
//!   trata o que chega como não confiável (tamanho limitado, compilação protegida); aqui cada padrão
//!   fica abaixo de [`MAX_LOG_PATTERN`].
//! - **O conteúdo do projeto não é confiável** (os agents editam essas pastas). Toda leitura passa
//!   por [`ProjectFiles`]: só dentro da pasta, sem seguir links, arquivos regulares de até
//!   [`MAX_FILE_BYTES`], no máximo [`MAX_READS`] leituras e [`MAX_ENTRIES`] entradas de pasta por
//!   consulta, profundidade limitada.
//! - **Sugestão não é configuração.** Nada aqui salva nem executa: a rota só devolve sugestões, e o
//!   usuário revisa o comando inteiro no diálogo antes de salvar. O comando de uma sugestão é sempre
//!   montado pelo perfil a partir de formas conhecidas (`./mvnw spring-boot:run`...); texto lido de
//!   arquivo só entra depois de passar por um conjunto de caracteres restrito, e nunca como comando.
//!   Campos com tamanho limitado ([`MAX_NAME`], [`MAX_COMMAND`]).
//! - **Saúde só local:** [`local_health_url`] aceita `http(s)://` com host `localhost`, `127.0.0.1` ou
//!   `[::1]`, sem usuário nem senha. O core valida ao salvar; o daemon valida de novo antes de cada
//!   consulta (e é ele quem faz a requisição: o core não tem rede).
//! - **Porta:** [`LogScanner`] procura as marcas de todos os perfis na saída do serviço, linha a
//!   linha, tirando as sequências ANSI e juntando linhas partidas entre leituras do PTY.
//! - **Contexto de fora do projeto** ([`SuggestContext`]): o que a sugestão precisa saber da máquina,
//!   como os JDKs instalados ([`jdk`], só arquivos `release` em lugares fixos e configurados). Nunca
//!   vem do cliente nem do repositório; os testes montam um contexto com pastas temporárias.
//! - **Aviso:** quando a sugestão sabe que não vai funcionar como está (nenhum JDK da versão que o
//!   projeto pede), ela vem com [`SuggestionWarning`] em vez de falhar calada; o app mostra o aviso.
//! - **Uma sugestão por módulo:** dois perfis não sugerem o mesmo módulo (o `java` pula os módulos que
//!   o `java-spring` reconhece, por [`spring::is_boot_module`]); a lista final ainda tira repetições de
//!   comando e pasta.
//! - **Resolução de arquivo:** [`resolve_source`] procura o caminho que o perfil indica (por
//!   exemplo `com/x/Classe.java`), preferindo as pastas de código do perfil, ignorando pastas de
//!   build e ocultas, sem seguir links e com busca limitada. Devolve caminho relativo ao projeto.

mod java;
pub mod jdk;
mod spring;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::model::ServiceInput;

/// Tamanho máximo de um arquivo lido para detectar o projeto.
pub const MAX_FILE_BYTES: u64 = 256 * 1024;
/// Leituras de arquivo por consulta de sugestões.
pub const MAX_READS: usize = 200;
/// Entradas de pasta examinadas por busca (sugestões ou resolução de arquivo).
pub const MAX_ENTRIES: usize = 20_000;
/// Nome de uma sugestão (o mesmo limite do nome de um serviço).
pub const MAX_NAME: usize = 60;
/// Comando de uma sugestão.
pub const MAX_COMMAND: usize = 500;
/// Pastas que nunca entram nas buscas, além das ocultas (que começam com `.`).
pub const IGNORED_DIRS: &[&str] = &["target", "build", "out", "node_modules", "dist", "bin", "obj"];

/// Uma sugestão de serviço: o que iria para o formulário ([`ServiceInput`]), o perfil que a gerou e o
/// arquivo de onde ela veio (relativo ao projeto).
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ServiceSuggestion {
    #[serde(flatten)]
    pub input: ServiceInput,
    pub profile: String,
    pub source: String,
    /// O que o usuário precisa resolver antes de rodar (o app mostra junto da sugestão).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<SuggestionWarning>,
}

/// Aviso de uma sugestão; o app traduz pelo `kind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
pub enum SuggestionWarning {
    /// Nenhum JDK da versão que o projeto pede foi achado; `found` é a versão do JDK do ambiente do
    /// daemon, se houver.
    JdkMissing { required: u32, found: Option<u32> },
}

/// O que a sugestão sabe da máquina (fora do projeto). Ver as regras no topo do módulo.
pub struct SuggestContext {
    locations: jdk::JdkLocations,
    installed: OnceCell<Vec<jdk::Jdk>>,
    current: OnceCell<Option<jdk::Jdk>>,
}

impl SuggestContext {
    /// Os lugares conhecidos de JDKs e o ambiente do daemon.
    pub fn from_env() -> Self {
        Self::with_jdks(jdk::JdkLocations::from_env())
    }

    pub fn with_jdks(locations: jdk::JdkLocations) -> Self {
        SuggestContext { locations, installed: OnceCell::new(), current: OnceCell::new() }
    }

    /// JDKs instalados, do mais novo para o mais velho (varridos uma vez, na primeira consulta).
    pub fn jdks(&self) -> &[jdk::Jdk] {
        self.installed.get_or_init(|| self.locations.installed())
    }

    /// JDK do ambiente do daemon.
    pub fn current_jdk(&self) -> Option<&jdk::Jdk> {
        self.current.get_or_init(|| self.locations.current()).as_ref()
    }
}

/// Linha de stack trace que o app transforma em link: expressão regular (sintaxe do JavaScript, com
/// a flag `g`) com os grupos nomeados `symbol`, `file` e, opcional, `line`.
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct StackFramePattern {
    pub pattern: String,
    /// Prefixos de `symbol` das bibliotecas conhecidas (`org.springframework.`): no log, os frames
    /// delas ficam mais apagados que os do projeto.
    pub library: Vec<String>,
}

/// Tamanho máximo de um padrão de linha de log (o app também limita o que recebe).
pub const MAX_LOG_PATTERN: usize = 1000;

/// O que o app precisa saber de um perfil (`GET /api/service-profiles`).
#[derive(Debug, Clone, PartialEq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ProfileInfo {
    pub id: String,
    pub label: String,
    pub stack_frame: Option<StackFramePattern>,
    /// Formatos de linha de log: expressões regulares (sintaxe do JavaScript, ancoradas no começo da
    /// linha) com os grupos nomeados `level`, `context`, `thread`, `logger`, `message`, `time` e `pid`,
    /// nenhum obrigatório. O app colore cada grupo e, no modo compacto, tira a thread e o contexto vazio.
    pub log_lines: Vec<String>,
}

/// Onde procurar o arquivo de um símbolo: o fim do caminho e as pastas de código preferidas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceQuery {
    /// Caminho relativo que o arquivo precisa ter no fim (`com/x/Classe.java`), já validado.
    pub suffix: String,
    /// Pastas preferidas, na ordem (`src/main/java`): um achado logo abaixo delas ganha dos outros.
    pub preferred: &'static [&'static str],
}

/// Tudo o que é específico de uma linguagem ou framework. Ver as regras no topo do módulo.
pub trait LanguageProfile: Send + Sync {
    /// Identificador estável, usado nas rotas (`java-spring`).
    fn id(&self) -> &'static str;
    /// Nome para mostrar.
    fn label(&self) -> &'static str;
    /// Serviços que o projeto parece ter, com o comando montado pelo próprio perfil.
    fn suggest(&self, files: &ProjectFiles, ctx: &SuggestContext) -> Vec<ServiceSuggestion>;
    /// Trechos de log seguidos da porta (`Tomcat started on port`); ver [`port_after`].
    fn port_markers(&self) -> &'static [&'static str];
    /// Formato de uma linha de stack trace, se o perfil tiver.
    fn stack_frame(&self) -> Option<StackFramePattern>;
    /// Formatos das linhas de log da linguagem ou framework (ver [`ProfileInfo::log_lines`]).
    fn log_lines(&self) -> &'static [&'static str];
    /// Onde procurar o arquivo de um símbolo de stack trace; `None` se os dados não forem válidos.
    fn source_path(&self, symbol: &str, file: &str) -> Option<SourceQuery>;
}

/// Os perfis conhecidos, na ordem de prioridade das sugestões.
pub static PROFILES: &[&dyn LanguageProfile] = &[&spring::SpringProfile, &java::JavaProfile];

pub fn profile(id: &str) -> Option<&'static dyn LanguageProfile> {
    PROFILES.iter().copied().find(|p| p.id() == id)
}

pub fn profiles_info() -> Vec<ProfileInfo> {
    PROFILES
        .iter()
        .map(|p| ProfileInfo {
            id: p.id().into(),
            label: p.label().into(),
            stack_frame: p.stack_frame(),
            log_lines: p.log_lines().iter().map(|&l| l.to_owned()).collect(),
        })
        .collect()
}

/// Sugestões de todos os perfis para a pasta, com o contexto da máquina ([`SuggestContext::from_env`]).
pub fn suggestions(root: &Path) -> Vec<ServiceSuggestion> {
    suggestions_with(root, &SuggestContext::from_env())
}

/// Sugestões de todos os perfis para a pasta, sem repetir comando e pasta.
pub fn suggestions_with(root: &Path, ctx: &SuggestContext) -> Vec<ServiceSuggestion> {
    let Some(files) = ProjectFiles::new(root) else { return Vec::new() };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for profile in PROFILES {
        for suggestion in profile.suggest(&files, ctx) {
            let input = &suggestion.input;
            let valid = !input.name.is_empty()
                && input.name.chars().count() <= MAX_NAME
                && !input.command.is_empty()
                && input.command.len() <= MAX_COMMAND
                && input.cwd.len() <= MAX_COMMAND
                && input.prepare.as_ref().is_none_or(|p| !p.command.is_empty() && p.command.len() <= MAX_COMMAND)
                && input.health_url.as_deref().is_none_or(|u| local_health_url(u).is_ok());
            if valid && seen.insert((input.command.clone(), input.cwd.clone())) {
                out.push(suggestion);
            }
        }
    }
    out
}

/// Todas as marcas de porta de todos os perfis (para o [`LogScanner`] do daemon).
pub fn port_markers() -> Vec<&'static str> {
    PROFILES.iter().flat_map(|p| p.port_markers().iter().copied()).collect()
}

/// Valida a URL de saúde de um serviço: `http(s)://` com host local, sem credenciais, sem espaços.
/// Devolve a URL sem espaços em volta.
pub fn local_health_url(raw: &str) -> Result<String, String> {
    let url = raw.trim();
    if url.len() > 2048 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("o endereço de saúde tem caracteres inválidos".into());
    }
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://")) else {
        return Err("o endereço de saúde precisa começar com http:// ou https://".into());
    };
    let authority = &rest[..rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len())];
    if authority.contains('@') {
        return Err("o endereço de saúde não pode ter usuário ou senha".into());
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(inner) => match inner.split_once(']') {
            Some((ip, after)) => (format!("[{ip}]"), after),
            None => return Err("endereço IPv6 inválido".into()),
        },
        None => match authority.split_once(':') {
            Some((host, _)) => (host.to_owned(), &authority[host.len()..]),
            None => (authority.to_owned(), ""),
        },
    };
    let port_ok = match port.strip_prefix(':') {
        None => port.is_empty(),
        Some(digits) => {
            !digits.is_empty()
                && digits.len() <= 5
                && digits.bytes().all(|b| b.is_ascii_digit())
                && digits.parse::<u32>().is_ok_and(|p| (1..=65535).contains(&p))
        }
    };
    if !port_ok {
        return Err("porta inválida no endereço de saúde".into());
    }
    if !matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]") {
        return Err("o endereço de saúde só pode apontar para localhost, 127.0.0.1 ou [::1]".into());
    }
    Ok(url.to_owned())
}

/// A porta logo depois de alguma das marcas na linha: pula `(s)`, `:` e espaços e lê os dígitos.
pub fn port_after(line: &str, markers: &[&str]) -> Option<u16> {
    markers.iter().find_map(|marker| {
        let at = line.find(marker)?;
        let rest = line[at + marker.len()..].strip_prefix("(s)").unwrap_or(&line[at + marker.len()..]);
        let rest = rest.trim_start_matches([':', ' ', '\t']);
        let digits: String = rest.chars().take_while(char::is_ascii_digit).take(6).collect();
        digits.parse::<u16>().ok().filter(|p| *p > 0)
    })
}

/// Maior linha guardada à espera do fim; o que passar disso é descartado até a próxima quebra.
const MAX_LINE: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ansi {
    Text,
    Esc,
    /// `ESC [` ... até o byte final.
    Csi,
    /// `ESC ]` ... até `BEL` ou `ESC \`.
    Osc,
    OscEsc,
    /// `ESC (` e parecidos: um byte intermediário e o final.
    EscIntermediate,
}

/// Lê a saída de um serviço aos pedaços e acha a porta pelas marcas dos perfis. Tira as sequências
/// ANSI (mesmo partidas entre pedaços) e só examina linhas inteiras.
pub struct LogScanner {
    markers: Vec<&'static str>,
    line: Vec<u8>,
    overflow: bool,
    state: Ansi,
}

impl LogScanner {
    pub fn new(markers: Vec<&'static str>) -> Self {
        LogScanner { markers, line: Vec::new(), overflow: false, state: Ansi::Text }
    }

    /// Consome um pedaço da saída e devolve a última porta achada nas linhas que ele completou.
    pub fn feed(&mut self, bytes: &[u8]) -> Option<u16> {
        let mut found = None;
        for &b in bytes {
            self.state = match self.state {
                Ansi::Text => match b {
                    0x1b => Ansi::Esc,
                    b'\n' | b'\r' => {
                        if let Some(port) = self.end_line() {
                            found = Some(port);
                        }
                        Ansi::Text
                    }
                    _ => {
                        if b >= 0x20 || b == b'\t' {
                            if self.line.len() < MAX_LINE {
                                self.line.push(b);
                            } else {
                                self.overflow = true;
                            }
                        }
                        Ansi::Text
                    }
                },
                Ansi::Esc => match b {
                    b'[' => Ansi::Csi,
                    b']' => Ansi::Osc,
                    0x20..=0x2f => Ansi::EscIntermediate,
                    _ => Ansi::Text,
                },
                Ansi::Csi => {
                    if (0x40..=0x7e).contains(&b) {
                        Ansi::Text
                    } else {
                        Ansi::Csi
                    }
                }
                Ansi::Osc => match b {
                    0x07 => Ansi::Text,
                    0x1b => Ansi::OscEsc,
                    _ => Ansi::Osc,
                },
                Ansi::OscEsc => {
                    if b == b'\\' {
                        Ansi::Text
                    } else {
                        Ansi::Osc
                    }
                }
                Ansi::EscIntermediate => {
                    if (0x20..=0x2f).contains(&b) {
                        Ansi::EscIntermediate
                    } else {
                        Ansi::Text
                    }
                }
            };
        }
        found
    }

    fn end_line(&mut self) -> Option<u16> {
        let port = if self.overflow || self.line.is_empty() {
            None
        } else {
            port_after(&String::from_utf8_lossy(&self.line), &self.markers)
        };
        self.line.clear();
        self.overflow = false;
        port
    }
}

/// Leitura limitada da pasta de um projeto, para os perfis. Ver as regras no topo do módulo.
pub struct ProjectFiles {
    root: PathBuf,
    reads: Cell<usize>,
    /// Arquivos já lidos nesta consulta: dois perfis lendo o mesmo `pom.xml` gastam uma leitura só.
    cache: RefCell<HashMap<String, Option<String>>>,
}

impl ProjectFiles {
    /// `None` se a pasta não existir.
    pub fn new(root: &Path) -> Option<Self> {
        let root = root.canonicalize().ok().filter(|r| r.is_dir())?;
        Some(ProjectFiles { root, reads: Cell::new(0), cache: RefCell::default() })
    }

    /// Nome da pasta do projeto.
    pub fn root_name(&self) -> String {
        self.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// Caminho relativo seguro (só componentes normais) dentro da pasta, sem links no caminho.
    fn path(&self, rel: &str) -> Option<PathBuf> {
        let mut path = self.root.clone();
        for component in Path::new(rel).components() {
            match component {
                Component::Normal(part) => {
                    path.push(part);
                    if fs::symlink_metadata(&path).ok()?.file_type().is_symlink() {
                        return None;
                    }
                }
                Component::CurDir => {}
                _ => return None,
            }
        }
        Some(path)
    }

    pub fn is_file(&self, rel: &str) -> bool {
        self.path(rel).and_then(|p| fs::symlink_metadata(p).ok()).is_some_and(|m| m.is_file())
    }

    pub fn is_dir(&self, rel: &str) -> bool {
        self.path(rel).and_then(|p| fs::symlink_metadata(p).ok()).is_some_and(|m| m.is_dir())
    }

    /// Texto de um arquivo regular de até [`MAX_FILE_BYTES`], dentro do orçamento de leituras. O mesmo
    /// arquivo lido de novo na consulta vem da memória, sem gastar o orçamento.
    pub fn read(&self, rel: &str) -> Option<String> {
        if let Some(text) = self.cache.borrow().get(rel) {
            return text.clone();
        }
        if self.reads.get() >= MAX_READS {
            return None;
        }
        let text = self.read_uncached(rel);
        self.cache.borrow_mut().insert(rel.to_owned(), text.clone());
        text
    }

    fn read_uncached(&self, rel: &str) -> Option<String> {
        if self.reads.get() >= MAX_READS {
            return None;
        }
        let path = self.path(rel)?;
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
            return None;
        }
        self.reads.set(self.reads.get() + 1);
        let mut bytes = Vec::new();
        fs::File::open(&path).ok()?.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return None;
        }
        String::from_utf8(bytes).ok()
    }

    /// Nomes dos arquivos regulares de uma pasta (até `limit`), em ordem.
    pub fn list(&self, rel: &str, limit: usize) -> Vec<String> {
        let Some(dir) = self.path(rel) else { return Vec::new() };
        let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
        let mut names: Vec<String> = entries
            .flatten()
            .take(MAX_ENTRIES)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        names.sort();
        names.truncate(limit);
        names
    }

    /// Arquivos com um dos nomes, até `max_depth` pastas abaixo da raiz (0 = só a raiz), sem entrar
    /// em pastas ignoradas, ocultas ou links. Caminhos relativos, em largura e depois em ordem.
    pub fn find(&self, names: &[&str], max_depth: usize, limit: usize) -> Vec<String> {
        let mut found = Vec::new();
        walk_dirs(&self.root, "", max_depth, IGNORED_DIRS, |rel, dir| {
            for name in names {
                let path = dir.join(name);
                if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                    found.push(join(rel, name));
                    if found.len() >= limit {
                        return false;
                    }
                }
            }
            true
        });
        found
    }
}

impl ProjectFiles {
    /// Arquivos com a extensão (`java`) dentro de `dir`, até `max_depth` pastas abaixo dela e `limit`
    /// arquivos, sem entrar em pastas ocultas nem links (as pastas de build não são puladas: um pacote
    /// pode se chamar `build`). Caminhos relativos ao projeto, em largura e depois em ordem.
    pub fn find_ext(&self, dir: &str, ext: &str, max_depth: usize, limit: usize) -> Vec<String> {
        let Some(start) = self.path(dir).filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())) else {
            return Vec::new();
        };
        let suffix = format!(".{ext}");
        let mut found = Vec::new();
        walk_dirs(&start, dir, max_depth, &[], |rel, path| {
            let Ok(entries) = fs::read_dir(path) else { return true };
            let mut names: Vec<String> = entries
                .flatten()
                .take(MAX_ENTRIES)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.ends_with(&suffix))
                .collect();
            names.sort();
            for name in names {
                found.push(join(rel, &name));
                if found.len() >= limit {
                    return false;
                }
            }
            true
        });
        found
    }
}

/// `a/b` a partir de `a` (que pode ser vazio) e `b`.
pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_owned() } else { format!("{dir}/{name}") }
}

/// Pasta de um caminho relativo (`a/b/pom.xml` → `a/b`; `pom.xml` → vazio).
pub fn parent_dir(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Percorre as pastas em largura a partir de `start` (que entra como `start_rel`), até `max_depth`,
/// sem seguir links e pulando as ocultas e as de `ignored`. Para quando `visit` devolve `false` ou
/// quando passa de [`MAX_ENTRIES`] entradas lidas.
fn walk_dirs(start: &Path, start_rel: &str, max_depth: usize, ignored: &[&str], mut visit: impl FnMut(&str, &Path) -> bool) {
    let mut queue = VecDeque::from([(start_rel.to_owned(), start.to_path_buf(), 0usize)]);
    let mut entries = 0usize;
    while let Some((rel, dir, depth)) = queue.pop_front() {
        if !visit(&rel, &dir) {
            return;
        }
        if depth >= max_depth {
            continue;
        }
        let Ok(read) = fs::read_dir(&dir) else { continue };
        let mut children = Vec::new();
        for entry in read.flatten() {
            entries += 1;
            if entries > MAX_ENTRIES {
                break;
            }
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Ok(name) = entry.file_name().into_string() else { continue };
            if name.starts_with('.') || ignored.contains(&name.as_str()) {
                continue;
            }
            children.push(name);
        }
        children.sort();
        for name in children {
            queue.push_back((join(&rel, &name), dir.join(&name), depth + 1));
        }
        if entries > MAX_ENTRIES {
            // Termina as pastas já na fila, sem ler mais nenhuma.
            while let Some((rel, dir, _)) = queue.pop_front() {
                if !visit(&rel, &dir) {
                    return;
                }
            }
            return;
        }
    }
}

/// Profundidade máxima da busca de um arquivo de código.
const SOURCE_DEPTH: usize = 12;

/// Arquivo de um símbolo de stack trace dentro do projeto, pelo perfil: caminho relativo ou `None`
/// (perfil desconhecido, dados inválidos ou não achado, como uma classe de biblioteca).
pub fn resolve_source(root: &Path, profile_id: &str, symbol: &str, file: &str) -> Option<String> {
    let query = profile(profile_id)?.source_path(symbol, file)?;
    let files = ProjectFiles::new(root)?;
    let mut best: Option<(usize, usize, String)> = None;
    walk_dirs(&files.root, "", SOURCE_DEPTH, IGNORED_DIRS, |rel, _| {
        let candidate = join(rel, &query.suffix);
        if files.is_file(&candidate) {
            let rank = query
                .preferred
                .iter()
                .position(|p| rel == *p || rel.ends_with(&format!("/{p}")))
                .unwrap_or(query.preferred.len());
            let key = (rank, candidate.len(), candidate);
            if best.as_ref().is_none_or(|b| (key.0, key.1) < (b.0, b.1)) {
                best = Some(key);
            }
        }
        true
    });
    best.map(|(_, _, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porta_nos_formatos_do_spring() {
        let markers = port_markers();
        let cases = [
            ("Tomcat started on port 8080 (http) with context path ''", Some(8080)),
            ("o.s.b.w.e.tomcat.TomcatWebServer  : Tomcat started on port(s): 8081 (http) with context path ''", Some(8081)),
            ("Netty started on port 8082", Some(8082)),
            ("Netty started on port(s): 8083", Some(8083)),
            ("Jetty started on port(s) 8084 (http/1.1) with context path '/'", Some(8084)),
            ("Undertow started on port(s) 8085 (http)", Some(8085)),
            ("Tomcat initialized with port 8080 (http)", None),
            ("Tomcat started on port 99999", None),
            ("Tomcat started on port 0", None),
        ];
        for (line, port) in cases {
            assert_eq!(port_after(line, &markers), port, "{line}");
        }
    }

    #[test]
    fn porta_com_ansi_e_linha_partida_entre_leituras() {
        let mut scanner = LogScanner::new(port_markers());
        // Cor no meio da marca e a sequência partida entre dois pedaços.
        assert_eq!(scanner.feed(b"2026 INFO \x1b[32mTomcat\x1b[0;"), None);
        assert_eq!(scanner.feed(b"39m started on po"), None);
        assert_eq!(scanner.feed(b"rt(s): 90"), None);
        assert_eq!(scanner.feed(b"90 (http)\r\nseguinte"), Some(9090));
        // OSC (título da janela) no meio, terminado por ESC \.
        assert_eq!(scanner.feed(b"\n\x1b]0;titulo\x1b\\Netty started on port 7070\n"), Some(7070));
        // Linha comprida demais é descartada inteira.
        let mut long = vec![b'x'; MAX_LINE + 10];
        long.extend_from_slice(b"Tomcat started on port 1234\n");
        assert_eq!(scanner.feed(&long), None);
        assert_eq!(scanner.feed(b"Tomcat started on port 1235\n"), Some(1235));
    }

    #[test]
    fn padroes_de_linha_de_log_sao_dados_validos() {
        const GROUPS: &[&str] = &["level", "context", "thread", "logger", "message", "time", "pid"];
        let info = profiles_info();
        let java = info.iter().find(|p| p.id == "java").unwrap();
        assert_eq!(java.log_lines.len(), 3, "log4j com contexto, TTCC/Logback e Spring Boot");
        for profile in &info {
            for pattern in &profile.log_lines {
                assert!(pattern.starts_with('^') && pattern.len() <= MAX_LOG_PATTERN, "{pattern}");
                let names: Vec<&str> = pattern.split("(?<").skip(1).map(|rest| &rest[..rest.find('>').unwrap()]).collect();
                assert!(names.contains(&"level") && names.contains(&"message"), "{pattern}");
                assert!(names.iter().all(|n| GROUPS.contains(n)), "grupo desconhecido em {pattern}");
                assert_eq!(pattern.matches("(?<").count(), names.len());
            }
        }
        // O motor de regex é o do app: os testes dele (`log-format.test.ts`) exercitam estes textos.
        let app_test = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/lib/log-format.test.ts");
        let app_test = fs::read_to_string(app_test).unwrap();
        for pattern in &java.log_lines {
            assert!(app_test.contains(pattern.as_str()), "log-format.test.ts desatualizado: {pattern}");
        }
        let spring = info.iter().find(|p| p.id == "java-spring").unwrap();
        assert_eq!(spring.log_lines, java.log_lines);
        let library = &spring.stack_frame.as_ref().unwrap().library;
        assert!(library.iter().all(|p| p.ends_with('.')) && library.contains(&"org.springframework.".to_owned()));
    }

    #[test]
    fn saude_so_aceita_host_local() {
        for ok in [
            "http://localhost:8080/actuator/health",
            " https://127.0.0.1/health ",
            "http://[::1]:9000",
            "HTTP://LOCALHOST:1/x?y#z",
        ] {
            assert!(local_health_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "localhost:8080",
            "ftp://localhost/",
            "http://exemplo.com/health",
            "http://localhost.exemplo.com/",
            "http://user@localhost/",
            "http://localhost@exemplo.com/",
            "http://127.0.0.2/",
            "http://10.0.0.1:8080/",
            "http://localhost:0/",
            "http://localhost:70000/",
            "http://localhost:80a/",
            "http://[::2]/",
            "http://localhost /x",
            "http://exemplo.com\\@localhost/",
        ] {
            assert!(local_health_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn resolve_classe_dentro_do_projeto() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("loja");
        let write = |rel: &str| {
            let path = root.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "class X {}").unwrap();
        };
        write("api/target/classes/com/x/Pedido.java");
        write("api/src/test/java/com/x/Pedido.java");
        write("api/src/main/java/com/x/Pedido.java");
        write("outro/com/x/Pedido.java");
        write("node_modules/com/x/Item.java");
        write("build/com/x/Item.java");
        let resolve = |symbol: &str, file: &str| resolve_source(&root, "java-spring", symbol, file);
        assert_eq!(resolve("com.x.Pedido", "Pedido.java").as_deref(), Some("api/src/main/java/com/x/Pedido.java"));
        // Classe interna e lambda: vale o arquivo do pacote.
        assert_eq!(resolve("com.x.Pedido$Item", "Pedido.java").as_deref(), Some("api/src/main/java/com/x/Pedido.java"));
        // Só em pastas ignoradas, ou de biblioteca: não acha.
        assert_eq!(resolve("com.x.Item", "Item.java"), None);
        assert_eq!(resolve("org.springframework.boot.SpringApplication", "SpringApplication.java"), None);
        // Tentativas de sair do projeto ou de passar caminho no lugar do nome.
        assert_eq!(resolve("com.x.Pedido", "../Pedido.java"), None);
        assert_eq!(resolve("..x.Pedido", "Pedido.java"), None);
        assert_eq!(resolve("com.x.Pedido", "/etc/passwd"), None);
        assert_eq!(resolve("com.x.Pedido", "Pedido.txt"), None);
        assert_eq!(resolve("com.x.Pedido", "Pedido.java"), resolve_source(&root, "java-spring", "com.x.Pedido", "Pedido.java"));
        assert_eq!(resolve_source(&root, "desconhecido", "com.x.Pedido", "Pedido.java"), None);
        // Link para fora do projeto não é seguido.
        #[cfg(unix)]
        {
            let fora = dir.path().join("fora/com/y");
            fs::create_dir_all(&fora).unwrap();
            fs::write(fora.join("Segredo.java"), "x").unwrap();
            std::os::unix::fs::symlink(dir.path().join("fora"), root.join("api/src/main/java/link")).unwrap();
            std::os::unix::fs::symlink(dir.path().join("fora/com/y"), root.join("api/src/main/java/com/y")).unwrap();
            assert_eq!(resolve("com.y.Segredo", "Segredo.java"), None);
        }
    }

    #[test]
    fn leitura_limitada_e_sem_links() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("p");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("pequeno"), "oi").unwrap();
        fs::write(root.join("grande"), vec![b'a'; MAX_FILE_BYTES as usize + 1]).unwrap();
        fs::write(dir.path().join("fora"), "segredo").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("fora"), root.join("link")).unwrap();
        let files = ProjectFiles::new(&root).unwrap();
        assert_eq!(files.read("pequeno").as_deref(), Some("oi"));
        assert_eq!(files.read("grande"), None);
        assert_eq!(files.read("link"), None);
        assert_eq!(files.read("../fora"), None);
        assert_eq!(files.read("/etc/hostname"), None);
        // O mesmo arquivo de novo vem da memória, sem gastar o orçamento.
        assert_eq!(files.read("pequeno").as_deref(), Some("oi"));
        let spent = files.reads.get();
        for i in 0..MAX_READS {
            fs::write(root.join(format!("f{i}")), "x").unwrap();
        }
        for i in 0..MAX_READS - spent {
            assert!(files.read(&format!("f{i}")).is_some());
        }
        assert_eq!(files.read(&format!("f{}", MAX_READS - 1)), None, "orçamento de leituras");
        assert_eq!(files.read("pequeno").as_deref(), Some("oi"), "o que já foi lido continua valendo");
    }
}
