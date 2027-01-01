//! Perfis de linguagem (ADR 0123): tudo o que depende da linguagem ou do framework de um projeto fica aqui,
//! atrás de [`LanguageProfile`]. Quem usa só conhece esta interface: a janela Serviços (`manager/services.rs` e
//! `crates/daemon/src/service.rs`), a suíte que confere as entregas (`manager/work/verification.rs`), a limpeza do build
//! (`manager/build_cleanup.rs`), as buscas que pulam pastas geradas ([`is_generated_dir`]) e a atividade ao vivo do app.
//!
//! # Regras
//!
//! - **Uma função nova que dependa da linguagem é um método do trait, sem implementação padrão**: cada perfil responde, nem que
//!   seja "nada". O que cada um atende sai em `docs/referencia/suporte-por-linguagem.md`, gerada por `support.rs`.
//! - **A limpeza apaga o que [`LanguageProfile::build_dirs`] reconhece.** Só entra ali uma pasta com uma marca que a própria
//!   ferramenta grava; um nome comum (`build`, `dist`) não basta.
//! - **Os comandos de teste e de build são dados** ([`DevCommand`]): o app os recebe em
//!   `app/src/bindings/dev-commands.json`, por `cargo bindings`, e monta a busca.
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
//!   usuário revisa o comando inteiro (no detalhe da sugestão, na janela Serviços, ou no diálogo) antes
//!   de criar. O comando de uma sugestão é sempre
//!   montado pelo perfil a partir de formas conhecidas (`./mvnw spring-boot:run`...); texto lido de
//!   arquivo só entra depois de passar por um conjunto de caracteres restrito, e nunca como comando.
//!   Campos com tamanho limitado ([`MAX_NAME`], [`MAX_COMMAND`]). O rascunho do "Configurar com IA" é outra
//!   fonte, com as próprias regras (`crate::service_assist`): esta regra vale para os perfis.
//! - **Saúde só local:** [`local_health_url`] aceita `http(s)://` com host `localhost`, `127.0.0.1` ou
//!   `[::1]`, sem usuário nem senha. O core valida ao salvar; o daemon valida de novo antes de cada
//!   consulta (e é ele quem faz a requisição: o core não tem rede).
//! - **Porta:** [`LogScanner`] procura as marcas de todos os perfis na saída do serviço, linha a
//!   linha, tirando as sequências ANSI e juntando linhas partidas entre leituras do PTY.
//! - **Contexto de fora do projeto** ([`SuggestContext`]): o que a sugestão precisa saber da máquina,
//!   como os JDKs instalados ([`jdk`], só arquivos `release` em lugares fixos e configurados) e a
//!   sintaxe do shell que vai rodar o comando ([`SuggestContext::syntax`], `crate::shell::Syntax`: POSIX
//!   no Unix; no Windows, a do PowerShell ou do cmd, com `mvnw.cmd`, `gradlew.bat` e o Python do
//!   `.venv/Scripts`). Nunca vem do cliente nem do repositório; os testes montam um contexto com pastas
//!   temporárias.
//! - **Aviso:** quando a sugestão sabe que não vai funcionar como está (nenhum JDK da versão que o
//!   projeto pede), ela vem com [`SuggestionWarning`] em vez de falhar calada; o app mostra o aviso.
//! - **Uma sugestão por módulo:** dois perfis não sugerem o mesmo módulo (o `java` pula os módulos que
//!   o `java-spring` reconhece, por [`spring::is_boot_module`]); a lista final ainda tira repetições de
//!   comando e pasta.
//! - **Resolução de arquivo:** [`resolve_source`] procura o caminho que o perfil indica (por
//!   exemplo `com/x/Classe.java`), preferindo as pastas de código do perfil, ignorando pastas de
//!   build e ocultas, sem seguir links e com busca limitada. Devolve caminho relativo ao projeto.

mod java;
mod go;
pub mod jdk;
mod node;
mod python;
mod rust;
mod spring;
#[cfg(test)]
mod support;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::fs::File;
#[cfg(test)]
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use crate::nofollow::{self, Dir, Kind};
use serde::Serialize;

use crate::model::ServiceInput;
use crate::shell::Syntax;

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
/// Saídas de build que só a busca dos serviços pula: em muitos projetos `bin/` é código do usuário.
const SERVICE_SKIPPED: &[&str] = &["bin", "obj"];

const MANIFEST_DEPTH: usize = 4;
const MANIFEST_ENTRIES: usize = MAX_ENTRIES / 2;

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
    syntax: Syntax,
    installed: OnceCell<Vec<jdk::Jdk>>,
    current: OnceCell<Option<jdk::Jdk>>,
}

impl SuggestContext {
    /// Os lugares conhecidos de JDKs, o ambiente do daemon e a sintaxe do shell dele.
    pub fn from_env() -> Self {
        Self::with_jdks(jdk::JdkLocations::from_env()).with_syntax(Syntax::current())
    }

    /// Com os JDKs de `locations`, na sintaxe POSIX do Unix ([`Syntax::UNIX`]).
    pub fn with_jdks(locations: jdk::JdkLocations) -> Self {
        SuggestContext { locations, syntax: Syntax::UNIX, installed: OnceCell::new(), current: OnceCell::new() }
    }

    /// Em outra sintaxe de shell (os testes do Windows).
    pub fn with_syntax(mut self, syntax: Syntax) -> Self {
        self.syntax = syntax;
        self
    }

    /// A sintaxe em que os comandos sugeridos são escritos (`crate::shell`).
    pub fn syntax(&self) -> Syntax {
        self.syntax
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
/// a flag `g`) com o grupo nomeado `file` e os grupos opcionais `symbol` e `line`.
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

/// Caminho de um frame informado pelo runtime ou derivado de um símbolo Java.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceQuery {
    Reported(String),
    Suffix { suffix: String, preferred: &'static [&'static str] },
}

#[derive(Clone, Copy)]
pub enum PortMarker {
    Number(&'static str),
    Url(&'static str),
    Address(&'static str),
}

/// Uma pasta de build que a limpeza das worktrees pode apagar (`manager/build_cleanup.rs`).
pub struct BuildDir {
    pub dir: &'static str,
    /// O que a ferramenta grava dentro dela.
    pub inside: Mark,
    /// O manifesto ao lado dela.
    pub beside: &'static str,
    /// Quantos níveis abaixo dela um build sempre muda algo: até onde procurar uma mudança recente.
    pub depth: usize,
}

/// A marca de uma pasta de build. Um link simbólico nunca vale.
pub enum Mark {
    File(&'static str),
    Dir(&'static str),
}

/// Um comando que a atividade ao vivo reconhece: um dos programas, seguido dos argumentos (opções podem vir antes deles).
/// Sem argumentos, basta o programa.
#[derive(Debug, PartialEq, Serialize)]
pub struct DevCommand {
    pub programs: &'static [&'static str],
    pub args: &'static [&'static str],
}

pub struct DevCommands {
    pub test: &'static [DevCommand],
    pub build: &'static [DevCommand],
}

/// Tudo o que é específico de uma linguagem ou framework. Ver as regras no topo do módulo.
pub trait LanguageProfile: Send + Sync {
    /// Identificador estável, usado nas rotas (`java-spring`).
    fn id(&self) -> &'static str;
    /// Nome para mostrar.
    fn label(&self) -> &'static str;
    /// Manifestos que ativam o perfil. Caminhos iniciados por ponto são relativos à raiz.
    fn manifests(&self) -> &'static [&'static str];
    /// Serviços que o projeto parece ter, com o comando montado pelo próprio perfil.
    fn suggest(&self, files: &ProjectFiles, ctx: &SuggestContext) -> Vec<ServiceSuggestion>;
    /// Trechos de log seguidos da porta (`Tomcat started on port`); ver [`port_after`].
    fn port_markers(&self) -> &'static [PortMarker] { &[] }
    /// Formato de uma linha de stack trace, se o perfil tiver.
    fn stack_frame(&self) -> Option<StackFramePattern>;
    /// Formatos das linhas de log da linguagem ou framework (ver [`ProfileInfo::log_lines`]).
    fn log_lines(&self) -> &'static [&'static str];
    /// Onde procurar o arquivo de um símbolo de stack trace; `None` se os dados não forem válidos.
    fn source_path(&self, symbol: &str, file: &str) -> Option<SourceQuery>;
    /// A suíte de testes da linguagem (programa do `PATH` e argumentos fixos), que o projeto pode escolher para
    /// conferir as entregas (ADR 0044). O nome da suíte é o `id` do perfil; o perfil sem suíte fica de fora.
    fn test_suite(&self) -> Option<(&'static str, &'static [&'static str])>;
    /// A saída da suíte diz que nenhum teste rodou: a rodada não vale como prova, mesmo com código 0.
    fn no_tests(&self, output: &str) -> bool;
    /// As pastas de build que a limpeza das worktrees paradas pode apagar.
    fn build_dirs(&self) -> &'static [BuildDir];
    /// Pastas que não são código do usuário (build e dependências): as buscas as pulam pelo nome.
    fn generated_dirs(&self) -> &'static [&'static str];
    /// Os comandos de teste e de build que a atividade ao vivo reconhece.
    fn dev_commands(&self) -> DevCommands;
}

/// Os perfis conhecidos, na ordem de prioridade das sugestões e na das suítes nas telas. O Rust não sugere nada: na frente, ele não
/// tira leituras dos outros ([`suggestions_with`]).
pub static PROFILES: &[&dyn LanguageProfile] = &[
    &rust::RustProfile, &spring::SpringProfile, &java::JavaProfile, &node::NodeProfile, &python::PythonProfile, &go::GoProfile,
];

/// A pasta é de build ou de dependências em alguma linguagem. Vale para todas as buscas em pastas de projeto.
pub fn is_generated_dir(name: &str) -> bool {
    PROFILES.iter().any(|p| p.generated_dirs().contains(&name))
}

fn skipped_for_services(name: &str) -> bool {
    is_generated_dir(name) || SERVICE_SKIPPED.contains(&name)
}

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

/// Como [`suggestions`], na sintaxe POSIX do Unix em qualquer sistema: os testes que conferem o comando escrito
/// para o `sh` (os da sintaxe do Windows montam o contexto com `with_syntax`).
#[cfg(test)]
pub(crate) fn suggestions_posix(root: &Path) -> Vec<ServiceSuggestion> {
    suggestions_with(root, &SuggestContext::from_env().with_syntax(Syntax::UNIX))
}

/// Sugestões de todos os perfis para a pasta, sem repetir comando e pasta.
pub fn suggestions_with(root: &Path, ctx: &SuggestContext) -> Vec<ServiceSuggestion> {
    let Some(files) = ProjectFiles::new(root) else { return Vec::new() };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let active: Vec<_> = PROFILES.iter().filter(|profile| files.has_manifest(profile.manifests())).collect();
    for (index, profile) in active.iter().enumerate() {
        let remaining = active.len() - index;
        files.read_limit.set(files.reads.get() + (MAX_READS - files.reads.get()) / remaining);
        files.entry_limit.set(files.entries.get() + (MAX_ENTRIES - files.entries.get()) / remaining);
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
pub fn port_markers() -> Vec<PortMarker> {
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

/// Porta depois da marca, em um número ou no endereço anunciado pelo servidor.
pub fn port_after(line: &str, markers: &[PortMarker]) -> Option<u16> {
    markers.iter().find_map(|marker| {
        let text = match *marker {
            PortMarker::Number(mark) => {
                let (_, rest) = line.split_once(mark)?;
                // `port(s): 8080` (Boot 2), `port 8080` e, com mais de um conector, `ports 8080 (http), 8443` (Boot 3).
                let rest = rest.strip_prefix("(s)").or_else(|| rest.strip_prefix("s ")).unwrap_or(rest).trim_start_matches([':', ' ', '\t']);
                let end = rest.find(|ch: char| !ch.is_ascii_digit()).unwrap_or(rest.len());
                if rest[end..].starts_with(|ch: char| !ch.is_ascii_whitespace() && ch != '(') {
                    return None;
                }
                &rest[..end]
            }
            PortMarker::Url(mark) => {
                let (_, rest) = line.split_once(mark)?;
                let url = rest.split_whitespace().next()?;
                let address = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"))?;
                let authority = address.split(['/', '?', '#', '"']).next()?;
                authority.rsplit_once(':')?.1
            }
            PortMarker::Address(mark) => {
                let (_, rest) = line.split_once(mark)?;
                rest.split_whitespace().next()?.rsplit_once(':')?.1
            }
        };
        if text.is_empty() || text.len() > 5 || !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.parse::<u16>().ok().filter(|p| *p > 0)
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

/// O que um byte da saída vira, fora das sequências do terminal.
enum Out {
    None,
    Byte(u8),
    Newline,
}

impl Ansi {
    fn advance(self, b: u8) -> (Ansi, Out) {
        let state = match self {
            Ansi::Text => {
                return match b {
                    0x1b => (Ansi::Esc, Out::None),
                    b'\n' | b'\r' => (Ansi::Text, Out::Newline),
                    _ if b >= 0x20 || b == b'\t' => (Ansi::Text, Out::Byte(b)),
                    _ => (Ansi::Text, Out::None),
                };
            }
            Ansi::Esc => match b {
                b'[' => Ansi::Csi,
                b']' => Ansi::Osc,
                0x20..=0x2f => Ansi::EscIntermediate,
                _ => Ansi::Text,
            },
            Ansi::Csi if (0x40..=0x7e).contains(&b) => Ansi::Text,
            Ansi::Csi => Ansi::Csi,
            Ansi::Osc => match b {
                0x07 => Ansi::Text,
                0x1b => Ansi::OscEsc,
                _ => Ansi::Osc,
            },
            Ansi::OscEsc if b == b'\\' => Ansi::Text,
            Ansi::OscEsc => Ansi::Osc,
            Ansi::EscIntermediate if (0x20..=0x2f).contains(&b) => Ansi::EscIntermediate,
            Ansi::EscIntermediate => Ansi::Text,
        };
        (state, Out::None)
    }
}

/// A saída de um terminal em linhas de texto, sem as sequências ANSI e sem linhas vazias (`\r\n` e o `\r` das
/// barras de progresso também quebram a linha). Para mostrar o log de um serviço a quem não é terminal.
pub fn plain_lines(bytes: &[u8]) -> Vec<String> {
    let (mut lines, mut line, mut state) = (Vec::new(), Vec::new(), Ansi::Text);
    for &b in bytes {
        let (next, out) = state.advance(b);
        state = next;
        match out {
            Out::Byte(b) => line.push(b),
            Out::Newline if !line.is_empty() => lines.push(String::from_utf8_lossy(&std::mem::take(&mut line)).into_owned()),
            Out::Newline | Out::None => {}
        }
    }
    if !line.is_empty() {
        lines.push(String::from_utf8_lossy(&line).into_owned());
    }
    lines
}

/// Lê a saída de um serviço aos pedaços e acha a porta pelas marcas dos perfis. Tira as sequências
/// ANSI (mesmo partidas entre pedaços) e só examina linhas inteiras.
///
/// O Spring Boot (o único com [`PortMarker::Number`]) anuncia a porta da aplicação e depois a de gerenciamento, no mesmo
/// início: vale a primeira, até a linha que fecha o início ou o banner do próximo.
pub struct LogScanner {
    markers: Vec<PortMarker>,
    /// O início em andamento do Spring Boot já disse a porta da aplicação.
    announced: bool,
    line: Vec<u8>,
    overflow: bool,
    state: Ansi,
}

impl LogScanner {
    pub fn new(markers: Vec<PortMarker>) -> Self {
        LogScanner { markers, announced: false, line: Vec::new(), overflow: false, state: Ansi::Text }
    }

    /// Consome um pedaço da saída e devolve a última porta achada nas linhas que ele completou.
    pub fn feed(&mut self, bytes: &[u8]) -> Option<u16> {
        let mut found = None;
        for &b in bytes {
            let (state, out) = self.state.advance(b);
            self.state = state;
            match out {
                Out::Newline => {
                    if let Some(port) = self.end_line() {
                        found = Some(port);
                    }
                }
                Out::Byte(b) if self.line.len() < MAX_LINE => self.line.push(b),
                Out::Byte(_) => self.overflow = true,
                Out::None => {}
            }
        }
        found
    }

    fn end_line(&mut self) -> Option<u16> {
        let port = if self.overflow || self.line.is_empty() {
            None
        } else {
            let line = String::from_utf8_lossy(&self.line);
            if line.contains(":: Spring Boot ::") || (line.contains("Started ") && line.contains(" seconds")) {
                self.announced = false;
            }
            let numbered = self.markers.iter().any(|m| matches!(m, PortMarker::Number(mark) if line.contains(*mark)));
            let port = port_after(&line, &self.markers).filter(|_| !(numbered && self.announced));
            self.announced |= numbered && port.is_some();
            port
        };
        self.line.clear();
        self.overflow = false;
        port
    }
}

/// Leitura limitada da pasta de um projeto, para os perfis. Ver as regras no topo do módulo.
pub struct ProjectFiles {
    root: PathBuf,
    root_dir: Dir,
    reads: Cell<usize>,
    read_limit: Cell<usize>,
    entries: Cell<usize>,
    entry_limit: Cell<usize>,
    manifests: OnceCell<Vec<(String, HashSet<String>)>>,
    cache: RefCell<HashMap<String, Option<String>>>,
}

impl ProjectFiles {
    pub fn new(root: &Path) -> Option<Self> {
        let root = std::path::absolute(root).ok()?;
        if root.components().any(|c| nofollow::is_git(c.as_os_str())) {
            return None;
        }
        let root_dir = Dir::open(&root).ok()?;
        Some(Self {
            root, root_dir, reads: Cell::new(0), read_limit: Cell::new(MAX_READS),
            entries: Cell::new(0), entry_limit: Cell::new(MAX_ENTRIES),
            manifests: OnceCell::new(), cache: RefCell::default(),
        })
    }

    pub fn root_name(&self) -> String {
        self.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn dir(&self, rel: &str) -> Option<Dir> {
        open_dirs(&self.root_dir, Path::new(rel))
    }

    fn parent<'a>(&self, rel: &'a str) -> Option<(Dir, &'a OsStr)> {
        let path = Path::new(rel);
        let name = path.file_name()?;
        if nofollow::is_git(name) {
            return None;
        }
        let dir = open_dirs(&self.root_dir, path.parent()?)?;
        Some((dir, name))
    }

    pub fn is_file(&self, rel: &str) -> bool {
        let Some((dir, name)) = self.parent(rel) else { return false };
        dir.kind(name).ok() == Some(Kind::File)
    }

    pub fn is_dir(&self, rel: &str) -> bool {
        self.dir(rel).is_some()
    }

    /// Abre sem seguir links; o tipo e o tamanho são conferidos no descritor que será lido.
    pub fn read(&self, rel: &str) -> Option<String> {
        if let Some(text) = self.cache.borrow().get(rel) {
            return text.clone();
        }
        if self.reads.get() >= self.read_limit.get() {
            return None;
        }
        let text = self.read_uncached(rel);
        self.cache.borrow_mut().insert(rel.to_owned(), text.clone());
        text
    }

    fn read_uncached(&self, rel: &str) -> Option<String> {
        let (dir, name) = self.parent(rel)?;
        let file: File = dir.open_regular(name).ok()??;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
            return None;
        }
        self.reads.set(self.reads.get() + 1);
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return None;
        }
        // Fonte antiga em ISO-8859-1 e arquivo gravado com BOM no Windows também valem: o que não é UTF-8 vira `U+FFFD`, que
        // nenhum perfil aceita num nome ou comando.
        Some(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_owned())
    }

    fn list_entries(&self, dir: &Dir, ceiling: usize) -> Vec<(String, Kind)> {
        let Ok(entries) = dir.entries() else { return Vec::new() };
        let mut result = Vec::new();
        let limit = ceiling.min(self.entry_limit.get());
        for entry in entries.take(limit.saturating_sub(self.entries.get())) {
            self.entries.set(self.entries.get() + 1);
            let Ok((name, kind)) = entry else { break };
            let Ok(text) = name.into_string() else { continue };
            if matches!(kind, Kind::Dir | Kind::File) {
                result.push((text, kind));
            }
        }
        result.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        result
    }

    pub fn list(&self, rel: &str, limit: usize) -> Vec<String> {
        let Some(dir) = self.dir(rel) else { return Vec::new() };
        self.list_entries(&dir, MAX_ENTRIES)
            .into_iter().filter(|(_, kind)| *kind == Kind::File)
            .take(limit).map(|(name, _)| name).collect()
    }

    fn manifest_index(&self) -> &[(String, HashSet<String>)] {
        self.manifests.get_or_init(|| {
            let mut index = Vec::new();
            self.walk("", MANIFEST_DEPTH, skipped_for_services, MANIFEST_ENTRIES, |rel, entries| {
                let names: HashSet<_> = entries.iter().filter(|(_, kind)| *kind == Kind::File)
                    .map(|(name, _)| name.clone()).collect();
                if !names.is_empty() {
                    index.push((rel.to_owned(), names));
                }
                true
            });
            index
        })
    }

    fn has_manifest(&self, names: &[&str]) -> bool {
        names.iter().any(|name| name.starts_with('.') && self.is_dir(name))
            || self.manifest_index().iter().any(|(_, files)| names.iter().any(|name| files.contains(*name)))
    }

    pub fn find(&self, names: &[&str], max_depth: usize, limit: usize) -> Vec<String> {
        self.manifest_index().iter()
            .filter(|(dir, _)| Path::new(dir).components().count() <= max_depth)
            .flat_map(|(dir, files)| names.iter().filter(|name| files.contains(**name)).map(|name| join(dir, name)))
            .take(limit).collect()
    }

    /// Arquivos com a extensão, em largura e ordem de nome. Pastas ocultas são puladas.
    pub fn find_ext(&self, dir: &str, ext: &str, max_depth: usize, limit: usize) -> Vec<String> {
        let suffix = format!(".{ext}");
        let mut found = Vec::new();
        self.walk(dir, max_depth, |_| false, MAX_ENTRIES, |rel, entries| {
            found.extend(entries.iter()
                .filter(|(name, kind)| *kind == Kind::File && name.ends_with(&suffix))
                .take(limit.saturating_sub(found.len()))
                .map(|(name, _)| join(rel, name)));
            found.len() < limit
        });
        found
    }

    fn walk(
        &self, start: &str, max_depth: usize, skip: fn(&str) -> bool, ceiling: usize,
        mut visit: impl FnMut(&str, &[(String, Kind)]) -> bool,
    ) {
        let mut queue = VecDeque::from([(start.to_owned(), 0)]);
        while let Some((rel, depth)) = queue.pop_front() {
            if self.entries.get() >= ceiling.min(self.entry_limit.get()) {
                break;
            }
            let Some(dir) = self.dir(&rel) else { continue };
            let entries = self.list_entries(&dir, ceiling);
            if !visit(&rel, &entries) {
                break;
            }
            if depth < max_depth {
                queue.extend(entries.into_iter().filter(|(name, kind)| {
                    *kind == Kind::Dir && !name.starts_with('.') && !skip(name)
                }).map(|(name, _)| (join(&rel, &name), depth + 1)));
            }
        }
    }
}

fn open_dirs(base: &Dir, path: &Path) -> Option<Dir> {
    let mut dir = base.try_clone().ok()?;
    for component in path.components() {
        match component {
            Component::Normal(name) if !nofollow::is_git(name) => dir = dir.open_dir(name).ok()?,
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(dir)
}

/// Sugestão com comando e pasta validados pelo perfil, ainda sem configuração salva.
fn detected(
    profile: &dyn LanguageProfile, files: &ProjectFiles, source: &str, dir: &str,
    name: Option<&str>, command: String,
) -> ServiceSuggestion {
    let name = name.and_then(spring::clean_name)
        .or_else(|| dir.rsplit('/').find(|part| !part.is_empty()).and_then(spring::clean_name))
        .or_else(|| spring::clean_name(&files.root_name()))
        .unwrap_or_else(|| profile.label().to_owned());
    ServiceSuggestion {
        input: ServiceInput { name, command, cwd: dir.to_owned(), ..ServiceInput::default() },
        profile: profile.id().to_owned(),
        source: source.to_owned(),
        warning: None,
    }
}

/// Ancestrais do módulo, da pasta atual até a raiz do projeto.
fn ancestors(dir: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(dir), |dir| (!dir.is_empty()).then(|| parent_dir(dir)))
}

/// `a/b` a partir de `a` (que pode ser vazio) e `b`.
pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_owned() } else { format!("{dir}/{name}") }
}

/// Pasta de um caminho relativo (`a/b/pom.xml` → `a/b`; `pom.xml` → vazio).
pub fn parent_dir(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Profundidade máxima da busca de um arquivo de código.
const SOURCE_DEPTH: usize = 12;

/// Arquivo de um símbolo de stack trace dentro do projeto, pelo perfil: caminho relativo ou `None`
/// (perfil desconhecido, dados inválidos ou não achado, como uma classe de biblioteca).
pub fn resolve_source(root: &Path, cwd: &str, profile_id: &str, symbol: &str, file: &str) -> Option<String> {
    let query = profile(profile_id)?.source_path(symbol, file)?;
    let files = ProjectFiles::new(root)?;
    match query {
        SourceQuery::Reported(path) => resolve_reported(&files, cwd, &path),
        SourceQuery::Suffix { suffix, preferred } => resolve_suffix(&files, &suffix, preferred),
    }
}

fn resolve_reported(files: &ProjectFiles, cwd: &str, reported: &str) -> Option<String> {
    let path = Path::new(reported);
    let joined;
    let relative = if path.is_absolute() {
        path.strip_prefix(&files.root).ok()?
    } else {
        joined = Path::new(cwd).join(path);
        joined.as_path()
    };
    let mut clean = PathBuf::new();
    for component in relative.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) if !part.as_encoded_bytes().starts_with(b".")
                && !["node_modules", "vendor"].iter().any(|dir| part == OsStr::new(dir)) => clean.push(part),
            _ => return None,
        }
    }
    clean.to_str()?;
    // Com `/` também no Windows, como o resto das respostas daqui (`resolve_suffix`, `ProjectFiles`).
    let relative = crate::paths::to_slash(&clean);
    files.is_file(&relative).then_some(relative)
}

fn resolve_suffix(files: &ProjectFiles, suffix: &str, preferred: &[&str]) -> Option<String> {
    let mut best: Option<(usize, usize, String)> = None;
    files.walk("", SOURCE_DEPTH, skipped_for_services, MAX_ENTRIES, |rel, _| {
        let candidate = join(rel, suffix);
        if files.is_file(&candidate) {
            let rank = preferred.iter().position(|p| rel == *p || rel.ends_with(&format!("/{p}")))
                .unwrap_or(preferred.len());
            let key = (rank, candidate.len(), candidate);
            if best.as_ref().is_none_or(|b| (key.0, key.1) < (b.0, b.1)) {
                best = Some(key);
            }
        }
        true
    });
    best.map(|(_, _, path)| path)
}

pub(super) fn reported_path(file: &str, extensions: &[&str]) -> Option<SourceQuery> {
    let extension = Path::new(file).extension()?.to_str()?;
    (extensions.contains(&extension) && !file.chars().any(char::is_control))
        .then(|| SourceQuery::Reported(file.to_owned()))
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
            ("Tomcat started on ports 8086 (http), 8443 (https) with context path ''", Some(8086)),
            ("Tomcat initialized with port 8080 (http)", None),
            ("Tomcat started on port 99999", None),
            ("Tomcat started on port 0", None),
        ];
        for (line, port) in cases {
            assert_eq!(port_after(line, &markers), port, "{line}");
        }
    }

    #[test]
    fn detecta_portas_de_node_python_e_go() {
        let markers = port_markers();
        for (line, port) in [
            ("  ➜  Local: http://localhost:5174/", Some(5174)),
            ("INFO: Uvicorn running on http://[::1]:8000 (Press CTRL+C to quit)", Some(8000)),
            ("Starting development server at http://127.0.0.1:8001/", Some(8001)),
            ("[GIN-debug] Listening and serving HTTP on :3000", Some(3000)),
            ("http server started on 127.0.0.1:4100", Some(4100)),
            (" * Running on http://127.0.0.1:5000", Some(5000)),
            ("[2026-12-24 10:00:00 +0000] [12] [INFO] Listening at: http://0.0.0.0:8002 (12)", Some(8002)),
            (r#"{"level":30,"msg":"Server listening at http://127.0.0.1:3001"}"#, Some(3001)),
            ("Local: http://localhost:90000/", None),
            ("Local: http://localhost", None),
            ("INFO: Uvicorn started process 1234", None),
        ] {
            assert_eq!(port_after(line, &markers), port, "{line}");
        }
    }

    #[test]
    fn resolve_frames_pelo_caminho_absoluto_ou_pela_pasta_do_servico() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("projeto");
        fs::create_dir_all(root.join("api")).unwrap();
        for path in ["api/main.py", "main.py", "api/server.js", "api/app.go"] {
            fs::write(root.join(path), "x").unwrap();
        }
        let resolve = |profile: &str, cwd: &str, file: &str| resolve_source(&root, cwd, profile, "", file);
        assert_eq!(resolve("python", "api", "main.py").as_deref(), Some("api/main.py"));
        assert_eq!(resolve("node", "", root.join("api/server.js").to_str().unwrap()).as_deref(), Some("api/server.js"));
        assert_eq!(resolve("go", "api", "./app.go").as_deref(), Some("api/app.go"));
        assert_eq!(resolve("python", "api", "../main.py"), None);
        if av_fake_cli::symlink(&root.join("api"), &root.join("link")) {
            assert_eq!(resolve("go", "", "link/app.go"), None);
        }
        let outside = dir.path().join("fora.py");
        fs::write(&outside, "x").unwrap();
        assert_eq!(resolve("python", "", outside.to_str().unwrap()), None);
    }

    #[test]
    fn descoberta_em_repositorio_misto_reserva_leituras_para_cada_perfil() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for i in 0..40 {
            let child = root.join(format!("java-{i}/src/main/java"));
            fs::create_dir_all(&child).unwrap();
            fs::write(root.join(format!("java-{i}/pom.xml")), "<project/>").unwrap();
            for j in 0..25 {
                fs::write(child.join(format!("Tipo{j}.java")), "class Tipo {}").unwrap();
            }
        }
        fs::write(root.join("package.json"), r#"{"scripts":{"start":"node app.js"}}"#).unwrap();
        fs::write(root.join("manage.py"), "DJANGO_SETTINGS_MODULE = 'app.settings'\nexecute_from_command_line()").unwrap();
        fs::write(root.join("go.mod"), "module test.local/servidor").unwrap();
        fs::write(root.join("main.go"), "package main\nfunc main() {}").unwrap();
        let profiles: Vec<_> = suggestions(root).into_iter().map(|s| s.profile).collect();
        assert_eq!(profiles, ["node", "python", "go"]);
    }

    // No Windows a raiz aberta não pode ser renomeada (ver `nofollow`).
    #[cfg(unix)]
    #[test]
    fn pasta_aberta_permanece_confinada_apos_troca_da_raiz_por_link() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("projeto");
        let outside = dir.path().join("fora");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(root.join("package.json"), "interno").unwrap();
        fs::write(outside.join("package.json"), "externo").unwrap();
        let files = ProjectFiles::new(&root).unwrap();
        fs::rename(&root, dir.path().join("projeto-anterior")).unwrap();
        std::os::unix::fs::symlink(&outside, &root).unwrap();
        assert_eq!(files.read("package.json").as_deref(), Some("interno"));
        assert!(ProjectFiles::new(&root).is_none());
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
        assert_eq!(scanner.feed(b"\nStarted App in 2 seconds\n\x1b]0;titulo\x1b\\Netty started on port 7070\n"), Some(7070));
        // Linha comprida demais é descartada inteira.
        let mut long = vec![b'x'; MAX_LINE + 10];
        long.extend_from_slice(b"Tomcat started on port 1234\n");
        assert_eq!(scanner.feed(&long), None);
        assert_eq!(scanner.feed(b"Started App in 2 seconds\nTomcat started on port 1235\n"), Some(1235));
    }

    #[test]
    fn a_porta_de_gerenciamento_nao_troca_a_da_aplicacao() {
        let mut scanner = LogScanner::new(port_markers());
        assert_eq!(scanner.feed(b"Tomcat started on port 8080 (http)\nTomcat started on port 8081 (http)\n"), Some(8080));
        // O devtools reinicia no mesmo processo, e a porta pode ter mudado.
        assert_eq!(scanner.feed(b"Started App in 3.2 seconds (process running for 4)\nTomcat started on port 9090\n"), Some(9090));
        assert_eq!(scanner.feed(b"Tomcat started on port 9091\n :: Spring Boot ::  (v3.3.0)\n"), None, "falhou antes de terminar de subir");
        assert_eq!(scanner.feed(b"Tomcat started on port 8082\n"), Some(8082));
        // Os outros perfis seguem na última porta anunciada.
        assert_eq!(scanner.feed(b"Local: http://localhost:5173/\nLocal: http://localhost:5174/\n"), Some(5174));
    }

    #[test]
    fn projeto_em_latin1_ou_com_bom_tambem_e_lido() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("src/main/java/a")).unwrap();
        fs::write(root.join("pom.xml"), "<project><artifactId>loja</artifactId></project>").unwrap();
        let source = b"package a;\n// configura\xe7\xe3o\nclass Server { public static void main(String[] a) {} }";
        fs::write(root.join("src/main/java/a/Server.java"), source).unwrap();
        fs::write(root.join("package.json"), "\u{feff}{\"scripts\":{\"dev\":\"vite\"}}").unwrap();
        let profiles: Vec<_> = suggestions_posix(root).into_iter().map(|s| s.profile).collect();
        assert_eq!(profiles, ["java", "node"]);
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
    fn padroes_de_stack_trace_dos_novos_perfis_sao_exercitados_no_app() {
        let app_test = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/lib/stack-trace.test.ts");
        let app_test = fs::read_to_string(app_test).unwrap();
        for id in ["node", "python", "go"] {
            let pattern = profile(id).unwrap().stack_frame().unwrap().pattern;
            assert!(app_test.contains(&pattern), "stack-trace.test.ts desatualizado para {id}");
        }
    }

    #[test]
    fn as_pastas_geradas_de_todos_os_perfis_sao_uma_lista_so() {
        for dir in ["node_modules", "target", "build", "dist", "out", "vendor", "venv", "__pycache__"] {
            assert!(is_generated_dir(dir) && skipped_for_services(dir), "{dir}");
        }
        for dir in ["bin", "obj"] {
            assert!(!is_generated_dir(dir) && skipped_for_services(dir), "{dir}: só a busca dos serviços pula");
        }
        assert!(!is_generated_dir("src") && !skipped_for_services("src"));
    }

    #[test]
    fn o_rust_nao_sugere_nem_tira_leituras_dos_outros() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("Cargo.toml"), "[package]\nname = 'app'").unwrap();
        fs::write(dir.path().join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
        let found: Vec<_> = suggestions(dir.path()).into_iter().map(|s| s.profile).collect();
        assert_eq!(found, ["node"]);
        assert_eq!(PROFILES[0].id(), "cargo");
    }

    /// O app recebe os comandos prontos, para a atividade ao vivo não esperar o daemon. O nome casa com o filtro do
    /// `cargo bindings`, que regera o arquivo.
    #[test]
    fn comandos_do_app_core_ts_em_dia() {
        let all = |pick: fn(DevCommands) -> &'static [DevCommand]| {
            let mut out: Vec<&DevCommand> = Vec::new();
            for command in PROFILES.iter().flat_map(|p| pick(p.dev_commands())) {
                if !out.contains(&command) {
                    out.push(command);
                }
            }
            out
        };
        let table = serde_json::json!({ "test": all(|c| c.test), "build": all(|c| c.build) });
        let wanted = format!("{}\n", serde_json::to_string_pretty(&table).unwrap());
        let root = std::env::var_os("CARGO_MANIFEST_DIR").expect("rode pelo cargo");
        let file = Path::new(&root).join("../../app/src/bindings/dev-commands.json");
        if std::env::var_os("CORE_TS_UPDATE").is_some() {
            fs::write(&file, &wanted).unwrap();
        }
        let current = fs::read_to_string(&file).unwrap_or_default().replace("\r\n", "\n");
        assert!(current == wanted, "app/src/bindings/dev-commands.json está desatualizado: rode `cargo bindings` e commite");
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
        let resolve = |symbol: &str, file: &str| resolve_source(&root, "", "java-spring", symbol, file);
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
        assert_eq!(resolve("com.x.Pedido", "Pedido.java"), resolve_source(&root, "", "java-spring", "com.x.Pedido", "Pedido.java"));
        assert_eq!(resolve_source(&root, "", "desconhecido", "com.x.Pedido", "Pedido.java"), None);
        // Link para fora do projeto não é seguido.
        let fora = dir.path().join("fora/com/y");
        fs::create_dir_all(&fora).unwrap();
        fs::write(fora.join("Segredo.java"), "x").unwrap();
        if av_fake_cli::symlink(&dir.path().join("fora"), &root.join("api/src/main/java/link"))
            && av_fake_cli::symlink(&fora, &root.join("api/src/main/java/com/y"))
        {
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
        // Sem o privilégio de link no Windows, `link` não existe e a leitura dá `None` do mesmo jeito.
        av_fake_cli::symlink(&dir.path().join("fora"), &root.join("link"));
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

    #[test]
    fn saida_do_terminal_vira_linhas_de_texto_sem_cores_nem_progresso() {
        let raw = b"\x1b[32mpronto\x1b[0m\r\n\x1b]0;titulo\x07baixando 10%\rbaixando 100%\n\n\x1b(Bfim";
        assert_eq!(plain_lines(raw), ["pronto", "baixando 10%", "baixando 100%", "fim"]);
        // A porta continua achada pelo mesmo leitor.
        let mut scanner = LogScanner::new(port_markers());
        assert_eq!(scanner.feed(b"\x1b[1mTomcat started on port \x1b[0m8081\n"), Some(8081));
    }
}
