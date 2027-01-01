//! Perfil Java/Spring Boot: Maven (`spring-boot-maven-plugin`), Gradle (plugin
//! `org.springframework.boot`) e configurações de execução do IntelliJ (`.run/*.run.xml`).
//!
//! # Regras
//!
//! - O comando sugerido é sempre um destes, montado aqui: `<mvnw|mvn> spring-boot:run` ou
//!   `<gradlew|gradle> bootRun`, com o wrapper (`./mvnw`, `../mvnw`...) quando existe na pasta do
//!   módulo ou acima dela, dentro do projeto. No Gradle, o plugin vale pelo id ou pelo apelido dele no catálogo de versões
//!   mais perto (`alias(libs.plugins.x)`, em `gradle/libs.versions.toml`). De um `.run.xml` só entram, depois de conferidos com um
//!   conjunto de caracteres restrito, perfis do Spring (`-Dspring-boot.run.profiles=`), perfis do
//!   Maven (`-P`), a classe principal (`-Dspring-boot.run.main-class=`) e metas do Maven de uma lista
//!   fechada. Variáveis de ambiente e argumentos de VM do `.run.xml` são ignorados.
//! - Multi-módulo: uma sugestão por módulo que declara o plugin fora do `<pluginManagement>`, com a
//!   pasta do módulo. Busca até [`MAX_DEPTH`] pastas abaixo da raiz e [`MAX_BUILD_FILES`] arquivos.
//! - URL de saúde só com o Actuator (`spring-boot-starter-actuator`) no arquivo de build:
//!   usa porta, HTTPS e caminhos de gerenciamento quando definidos na configuração local.
//!   Porta dinâmica, configuração condicional ou incompleta deixa o campo de saúde vazio.
//! - Stack trace: `at pacote.Classe.metodo(Classe.java:42)`, com prefixo de módulo opcional
//!   (`java.base/`, `app//`). O arquivo é `pacote/como/pasta/Classe.java`, preferindo `src/main/java`.
//!   Frames de biblioteca: os pacotes de [`LIBRARY_PREFIXES`] (JDK, Spring, Apache, Jakarta...).
//! - Linhas de log: as do Java ([`super::java::LOG_LINES`]), que incluem o padrão do Spring Boot.

use std::collections::HashMap;

use super::java::{
    MAVEN_CLEAN_COMPILE, MAVEN_CLEAN_PACKAGE, MAVEN_CLEAN_TEST, MAVEN_COMPILE, MAVEN_PACKAGE, MAVEN_TEST,
};
use super::{
    BuildDir, DevCommand, DevCommands, LanguageProfile, MAX_NAME, PortMarker, ProjectFiles, ServiceSuggestion, SourceQuery, StackFramePattern, SuggestContext, ancestors,
    join, parent_dir,
};
use crate::model::ServiceInput;
use crate::shell::Syntax;

pub struct SpringProfile;

const ID: &str = "java-spring";
const MAX_DEPTH: usize = 4;
const MAX_BUILD_FILES: usize = 40;
const MAVEN_PLUGIN: &str = "spring-boot-maven-plugin";
const GRADLE_PLUGIN: &str = "org.springframework.boot";
const ACTUATOR: &str = "spring-boot-starter-actuator";
/// Pacotes de bibliotecas conhecidas do mundo Java: no log, frames deles ficam mais apagados.
const LIBRARY_PREFIXES: &[&str] = &[
    "java.", "javax.", "jakarta.", "jdk.", "sun.", "com.sun.", "kotlin.", "kotlinx.", "scala.", "groovy.",
    "org.springframework.", "org.apache.", "org.hibernate.", "org.eclipse.", "org.jboss.", "org.glassfish.",
    "org.junit.", "org.mockito.", "org.slf4j.", "org.aspectj.", "org.postgresql.", "ch.qos.logback.",
    "com.fasterxml.", "com.google.", "com.zaxxer.", "com.mysql.", "com.microsoft.sqlserver.", "io.netty.",
    "io.micrometer.", "io.grpc.", "io.undertow.", "io.reactivex.", "reactor.", "feign.", "net.bytebuddy.",
    "software.amazon.", "com.amazonaws.", "okhttp3.", "retrofit2.",
];
/// Metas do Maven aceitas de um `.run.xml`, além de `spring-boot:run`.
const MAVEN_GOALS: &[&str] = &["clean", "compile", "-DskipTests", "-o", "-U", "-q", "-e"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Maven,
    Gradle,
}

/// Um módulo Spring Boot achado num arquivo de build.
#[derive(Debug, Clone)]
struct Module {
    tool: Tool,
    /// Pasta relativa ao projeto (vazia é a raiz).
    dir: String,
    /// `artifactId` (Maven) ou nome da pasta; já limpo.
    name: String,
    actuator: bool,
    source: String,
}

impl LanguageProfile for SpringProfile {
    fn id(&self) -> &'static str {
        ID
    }

    fn label(&self) -> &'static str {
        "Java / Spring Boot"
    }

    fn manifests(&self) -> &'static [&'static str] {
        &["pom.xml", "build.gradle.kts", "build.gradle", ".run"]
    }

    fn suggest(&self, files: &ProjectFiles, ctx: &SuggestContext) -> Vec<ServiceSuggestion> {
        let modules = modules(files);
        let mut out: Vec<ServiceSuggestion> = modules
            .iter()
            .map(|m| suggestion(files, m, m.name.clone(), command(files, m, &[], ctx.syntax()), m.source.clone()))
            .collect();
        out.extend(run_configurations(files, &modules, ctx.syntax()));
        // Nomes repetidos ganham a pasta entre parênteses, para o usuário distinguir.
        let names: Vec<String> = out.iter().map(|s| s.input.name.to_lowercase()).collect();
        for (i, s) in out.iter_mut().enumerate() {
            if names.iter().filter(|n| **n == names[i]).count() > 1 && !s.input.cwd.is_empty() {
                s.input.name = clean_name(&format!("{} ({})", s.input.name, s.input.cwd)).unwrap_or_default();
            }
        }
        out
    }

    fn port_markers(&self) -> &'static [PortMarker] {
        &[
            PortMarker::Number("Tomcat started on port"),
            PortMarker::Number("Netty started on port"),
            PortMarker::Number("Jetty started on port"),
            PortMarker::Number("Undertow started on port"),
        ]
    }

    fn stack_frame(&self) -> Option<StackFramePattern> {
        Some(StackFramePattern {
            pattern: concat!(
                r"\bat\s+(?:[\w.$-]+(?:@[\w.-]+)?/{1,2})?",
                r"(?<symbol>[A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)*)\.[\w$<>-]+",
                r"\((?<file>[\w$-]+\.(?:java|kt|groovy|scala))(?::(?<line>\d+))?\)"
            )
            .into(),
            library: LIBRARY_PREFIXES.iter().map(|&p| p.to_owned()).collect(),
        })
    }

    fn log_lines(&self) -> &'static [&'static str] {
        super::java::LOG_LINES
    }

    /// Nenhuma própria: um projeto Maven usa a do perfil `java`.
    fn test_suite(&self) -> Option<(&'static str, &'static [&'static str])> {
        None
    }

    fn no_tests(&self, _output: &str) -> bool {
        false
    }

    /// Só o Maven. O `build` do Gradle não tem uma marca que só ele grave.
    fn build_dirs(&self) -> &'static [BuildDir] {
        super::java::BUILD_DIRS
    }

    fn generated_dirs(&self) -> &'static [&'static str] {
        &["target", "build", "out"]
    }

    fn dev_commands(&self) -> DevCommands {
        const GRADLE: &[&str] = &["gradle", "gradlew"];
        DevCommands {
            test: &[
                MAVEN_TEST,
                MAVEN_CLEAN_TEST,
                DevCommand { programs: GRADLE, args: &["test"] },
                DevCommand { programs: GRADLE, args: &["clean", "test"] },
            ],
            build: &[
                MAVEN_PACKAGE,
                MAVEN_COMPILE,
                MAVEN_CLEAN_PACKAGE,
                MAVEN_CLEAN_COMPILE,
                DevCommand { programs: GRADLE, args: &["build"] },
                DevCommand { programs: GRADLE, args: &["clean", "build"] },
            ],
        }
    }

    fn source_path(&self, symbol: &str, file: &str) -> Option<SourceQuery> {
        let ident = |s: &str| {
            !s.is_empty()
                && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        };
        if symbol.len() > 300 || !symbol.split('.').all(ident) {
            return None;
        }
        let (stem, ext) = file.rsplit_once('.')?;
        let stem_ok = !stem.is_empty()
            && stem.len() <= 100
            && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$' || c == '-');
        if !stem_ok || !matches!(ext, "java" | "kt" | "groovy" | "scala") {
            return None;
        }
        let package = symbol.rsplit_once('.').map_or("", |(package, _)| package);
        let suffix = if package.is_empty() { file.to_owned() } else { format!("{}/{file}", package.replace('.', "/")) };
        Some(SourceQuery::Suffix {
            suffix,
            preferred: &["src/main/java", "src/main/kotlin", "src/test/java", "src/test/kotlin"],
        })
    }
}

fn modules(files: &ProjectFiles) -> Vec<Module> {
    let mut modules = Vec::new();
    for pom in files.find(&["pom.xml"], MAX_DEPTH, MAX_BUILD_FILES) {
        let Some(text) = files.read(&pom) else { continue };
        let text = strip_xml_comments(&text);
        if !is_boot_module(&text) {
            continue;
        }
        let dir = parent_dir(&pom).to_owned();
        let name = tag_text(&without_section(&text, "parent"), "artifactId")
            .and_then(|a| clean_name(&a))
            .unwrap_or_else(|| dir_name(files, &dir));
        modules.push(Module { tool: Tool::Maven, actuator: text.contains(ACTUATOR), dir, name, source: pom });
    }
    for build in files.find(&["build.gradle.kts", "build.gradle"], MAX_DEPTH, MAX_BUILD_FILES) {
        let dir = parent_dir(&build).to_owned();
        if modules.iter().any(|m| m.dir == dir) {
            continue;
        }
        let Some(text) = files.read(&build) else { continue };
        if !gradle_applies_boot(&text) && !gradle_alias_applies_boot(files, &dir, &text) {
            continue;
        }
        let name = dir_name(files, &dir);
        modules.push(Module { tool: Tool::Gradle, actuator: text.contains(ACTUATOR), dir, name, source: build });
    }
    modules
}

/// O `pom.xml` (já sem comentários) declara o plugin do Spring Boot fora do `<pluginManagement>`: é
/// um módulo que este perfil sugere (o perfil `java` pula esses).
pub(super) fn is_boot_module(pom: &str) -> bool {
    without_section(pom, "pluginManagement").contains(MAVEN_PLUGIN)
}

/// O plugin aplicado de verdade: o id exato entre aspas, fora de comentário e sem `apply false`.
fn gradle_applies_boot(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim();
        !line.starts_with("//")
            && (line.contains(&format!("'{GRADLE_PLUGIN}'")) || line.contains(&format!("\"{GRADLE_PLUGIN}\"")))
            && !line.contains("apply false")
    })
}

/// O mesmo pelo catálogo de versões: `alias(libs.plugins.spring.boot)`, com o apelido `spring-boot` apontando para o plugin.
fn gradle_alias_applies_boot(files: &ProjectFiles, dir: &str, text: &str) -> bool {
    const ACCESSOR: &str = "libs.plugins.";
    let used: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("alias") && !line.contains("apply false") && !line.contains("apply(false)"))
        .filter_map(|line| line.split_once(ACCESSOR)?.1.split(|c: char| !c.is_ascii_alphanumeric() && c != '.').next())
        .collect();
    if used.is_empty() {
        return false;
    }
    let Some(catalog) = ancestors(dir).find_map(|folder| files.read(&join(folder, "gradle/libs.versions.toml"))) else { return false };
    let Ok(catalog) = toml::from_str::<toml::Table>(&catalog) else { return false };
    let Some(plugins) = catalog.get("plugins").and_then(toml::Value::as_table) else { return false };
    plugins.iter().any(|(alias, plugin)| {
        // `{ id = "...", version = "..." }` ou `"id:versão"`.
        let id = plugin.get("id").and_then(toml::Value::as_str).or_else(|| plugin.as_str()?.split(':').next());
        id == Some(GRADLE_PLUGIN) && used.contains(&alias.replace(['-', '_'], ".").as_str())
    })
}

fn dir_name(files: &ProjectFiles, dir: &str) -> String {
    let name = if dir.is_empty() { files.root_name() } else { dir.rsplit('/').next().unwrap_or(dir).to_owned() };
    clean_name(&name).unwrap_or_else(|| "Spring Boot".into())
}

fn suggestion(files: &ProjectFiles, module: &Module, name: String, command: String, source: String) -> ServiceSuggestion {
    ServiceSuggestion {
        input: ServiceInput {
            name,
            health_url: module.actuator.then(|| health_url(files, &module.dir, &command)).flatten(),
            command,
            cwd: module.dir.clone(),
            ..ServiceInput::default()
        },
        profile: ID.into(),
        source,
        warning: None,
    }
}

/// `./mvnw spring-boot:run` (ou `mvn`), `./gradlew bootRun` (ou `gradle`), com os argumentos já
/// conferidos, na sintaxe do shell (`mvnw.cmd` e aspas no PowerShell e no cmd: `crate::shell::Syntax`).
fn command(files: &ProjectFiles, module: &Module, extra: &[String], syntax: Syntax) -> String {
    let (wrapper, plain, task) = match module.tool {
        Tool::Maven => ("mvnw", "mvn", "spring-boot:run"),
        Tool::Gradle => ("gradlew", "gradle", "bootRun"),
    };
    let program = wrapper_path(files, &module.dir, wrapper, syntax).unwrap_or_else(|| plain.to_owned());
    let mut parts = vec![program];
    parts.extend(extra.iter().filter(|e| e.starts_with('+')).map(|e| syntax.arg(&e[1..])));
    parts.push(task.to_owned());
    parts.extend(extra.iter().filter(|e| !e.starts_with('+')).map(|e| syntax.arg(e)));
    parts.join(" ")
}

/// O wrapper mais perto, da pasta do módulo para cima, como caminho relativo a ela (`./mvnw`,
/// `../mvnw`; no Windows fora do POSIX, `mvnw.cmd` e `gradlew.bat`: `Syntax::wrapper_file`).
pub(super) fn wrapper_path(files: &ProjectFiles, dir: &str, name: &str, syntax: Syntax) -> Option<String> {
    let name = syntax.wrapper_file(name);
    let mut current = dir.to_owned();
    let mut ups = 0;
    loop {
        if files.is_file(&join(&current, &name)) {
            return Some(syntax.relative(ups, &name));
        }
        if current.is_empty() {
            return None;
        }
        current = parent_dir(&current).to_owned();
        ups += 1;
    }
}

/// `server.port` do `application.properties`/`.yml` do módulo; 8080 se não houver; `None` se for 0.
fn health_url(files: &ProjectFiles, dir: &str, command: &str) -> Option<String> {
    let resources = join(dir, "src/main/resources");
    let mut values = HashMap::new();
    for extension in ["yaml", "yml", "properties"] {
        let path = join(&resources, &format!("application.{extension}"));
        if !files.is_file(&path) {
            continue;
        }
        let text = files.read(&path)?;
        let found = if extension == "properties" { properties(&text)? } else { yaml_scalars(&text)? };
        values.extend(found.into_iter().map(|(key, value)| (relaxed(&key), value)));
    }
    let get = |key: &str| values.get(&relaxed(key)).map(String::as_str);
    let configured = |prefix: &str| values.keys().any(|key| key.starts_with(prefix));
    let profiles = command.split_whitespace().find_map(|arg| {
        // No PowerShell e no cmd o argumento vem entre aspas (`crate::shell::Syntax::arg`).
        let arg = arg.trim_matches(['\'', '"']);
        arg.strip_prefix("-Dspring-boot.run.profiles=")
            .or_else(|| arg.strip_prefix("--args=--spring.profiles.active="))
    }).or_else(|| get("spring.profiles.active"));
    // Pelo começo: a lista de um `.properties` vem como `spring.config.import[0]`.
    if configured("spring.config.import")
        || configured("spring.profiles.include")
        || configured("spring.profiles.active[")
        || profiles.is_some_and(|profiles| profiles.contains('$') || profiles.split(',').any(|profile| {
            ["yaml", "yml", "properties"].iter().any(|ext| {
                files.is_file(&join(&resources, &format!("application-{}.{ext}", profile.trim())))
            })
        }))
        || get("management.endpoint.health.enabled") == Some("false")
        || get("management.endpoint.health.access") == Some("none")
    {
        return None;
    }

    let server = get("server.port").unwrap_or("8080");
    let management = get("management.server.port");
    let port = port_value(management.unwrap_or(server))?;
    let separate = management.is_some_and(|port| port_value(port) != port_value(server));
    // A porta de gerenciamento separada herda o SSL do servidor, se não tem o dela. Com o SSL configurado, `enabled` é `true`.
    let ssl = if separate && configured("management.server.ssl.") { "management.server.ssl." } else { "server.ssl." };
    let scheme = match get(&format!("{ssl}enabled")) {
        Some("true") => "https",
        None if configured(ssl) => "https",
        None | Some("false") => "http",
        _ => return None,
    };
    let context = if separate {
        get("management.server.base-path")
    } else {
        match (get("server.servlet.context-path"), get("spring.webflux.base-path")) {
            (Some(_), Some(_)) => return None,
            (servlet, webflux) => servlet.or(webflux),
        }
    };
    let segments = [context.unwrap_or(""), get("management.endpoints.web.base-path").unwrap_or("/actuator"),
        get("management.endpoints.web.path-mapping.health").unwrap_or("health")];
    let mut path = String::new();
    for segment in segments {
        let segment = segment.trim_matches('/');
        if segment.is_empty() {
            continue;
        }
        if !segment.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        }) {
            return None;
        }
        path.push('/');
        path.push_str(segment);
    }
    Some(format!("{scheme}://localhost:{port}{path}"))
}

/// A chave como o Spring a compara: `context-path`, `contextPath` e `context_path` são a mesma.
fn relaxed(key: &str) -> String {
    key.chars().filter(|c| !matches!(c, '-' | '_')).flat_map(char::to_lowercase).collect()
}

fn port_value(value: &str) -> Option<u16> {
    let value = value.strip_prefix("${").and_then(|v| v.strip_suffix('}'))
        .and_then(|v| v.rsplit_once(':').map(|(_, default)| default)).unwrap_or(value);
    value.parse::<u16>().ok().filter(|port| *port != 0)
}

/// O valor que só o Spring sabe ler (com escape, ou em várias linhas): conta como dinâmico, igual a um `${...}`, e só
/// deixa a URL em branco se for de uma chave que muda o endereço.
const DYNAMIC: &str = "$";

fn properties(text: &str) -> Option<HashMap<String, String>> {
    let mut values = HashMap::new();
    let mut lines = text.lines().map(str::trim);
    // A linha que termina num número ímpar de `\\` continua na de baixo.
    let continues = |line: &str| (line.len() - line.trim_end_matches('\\').len()) % 2 == 1;
    while let Some(line) = lines.next() {
        if line.is_empty() || line.starts_with(['#', '!']) {
            if matches!(line, "#---" | "!---") {
                return None;
            }
            continue;
        }
        let escaped = line.contains('\\');
        let mut line = line.to_owned();
        while continues(&line) {
            line.pop();
            line.push_str(lines.next().unwrap_or_default());
        }
        let at = line.find(|ch: char| ch.is_ascii_whitespace() || ch == '=' || ch == ':');
        let (key, value) = at.map_or((line.as_str(), ""), |at| {
            let (key, tail) = line.split_at(at);
            let tail = tail.trim_start();
            (key, tail.strip_prefix(['=', ':']).unwrap_or(tail).trim())
        });
        if key.contains('\\') {
            return None;
        }
        values.insert(key.to_owned(), if escaped { DYNAMIC } else { value }.to_owned());
    }
    Some(values)
}

/// Apenas mapas de escalares. Sem interpretar YAML dinâmico ou documentos por perfil.
fn yaml_scalars(text: &str) -> Option<HashMap<String, String>> {
    let mut values = HashMap::new();
    let mut parents = Vec::new();
    let mut first = true;
    let mut list: Option<usize> = None;
    // Estas listas trazem outros arquivos, que podem mudar tudo.
    let brings_files = |path: &str| matches!(path, "spring.config.import" | "spring.profiles" | "spring.profiles.include" | "spring.profiles.active");
    let is_item = |line: &str| line == "-" || line.starts_with("- ");
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "---" && first {
            first = false;
            continue;
        }
        first = false;
        let indent = raw.len() - raw.trim_start().len();
        // Listas (`include:\n  - health`, rotas do gateway) e textos em bloco (`|`, `>`) não mudam nenhum outro escalar:
        // o que vem recuado dentro deles fica de fora, em vez de invalidar o arquivo inteiro.
        if let Some(at) = list {
            if indent > at || (indent == at && is_item(line)) {
                continue;
            }
            list = None;
        }
        if is_item(line) {
            let path = parents.iter().map(|(_, key)| *key).collect::<Vec<_>>().join(".");
            if brings_files(&path) {
                return None;
            }
            list = Some(indent);
            continue;
        }
        let (key, value) = line.split_once(':')?;
        // `"[org.springframework]": DEBUG` é chave de um mapa do usuário: com um nome que nenhuma regra daqui lê.
        let key = key.trim_matches(['"', '\'']);
        if key.is_empty() {
            return None;
        }
        let key = if key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')) { key } else { "?" };
        while parents.last().is_some_and(|(level, _)| *level >= indent) {
            parents.pop();
        }
        let value = value.split_once(" #").map_or(value, |(value, _)| value).trim();
        if value.is_empty() || value.starts_with('#') {
            parents.push((indent, key));
            continue;
        }
        if value.starts_with(['&', '*', '!']) {
            return None;
        }
        let mut path: Vec<_> = parents.iter().map(|(_, key)| *key).collect();
        path.push(key);
        let path = path.join(".");
        if path == "spring.config.activate.on-profile" {
            return None;
        }
        // Lista ou mapa na mesma linha: só o que fecha nela, e o mapa fora do que muda o endereço.
        if value.starts_with('[') {
            if !value.ends_with(']') || brings_files(&path) {
                return None;
            }
            continue;
        }
        if value.starts_with('{') {
            if !value.ends_with('}') || changes_address(&path) {
                return None;
            }
            continue;
        }
        if path == "spring.profiles" {
            return None;
        }
        if value.starts_with(['|', '>']) {
            list = Some(indent);
            values.insert(path, DYNAMIC.to_owned());
            continue;
        }
        values.insert(path, value.trim_matches(['"', '\'']).to_owned());
    }
    Some(values)
}

/// A chave pode mudar a porta, o SSL ou o caminho, ou trazer outro arquivo de configuração.
fn changes_address(path: &str) -> bool {
    let path = relaxed(path);
    let within = |prefix: &str| path.strip_prefix(prefix).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
    path == "spring" || ["server", "management", "spring.profiles", "spring.config", "spring.webflux"].into_iter().any(within)
}

/// Nome legível, sem caracteres de controle.
pub(super) fn clean_name(raw: &str) -> Option<String> {
    let name = decode_entities(raw);
    let name = name.trim();
    let valid = !name.is_empty()
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-' | '(' | ')' | '/'));
    valid.then(|| name.chars().take(MAX_NAME).collect::<String>().trim().to_owned()).filter(|n| !n.is_empty())
}

/// Perfis (do Spring ou do Maven): letras, dígitos e `_.-`, separados por vírgula (`dev, local` sai sem o espaço).
fn profile_list(raw: &str) -> Option<String> {
    let value = raw.split(',').map(str::trim).collect::<Vec<_>>().join(",");
    let valid = !value.is_empty()
        && value.len() <= 100
        && value.split(',').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')));
    valid.then_some(value)
}

/// Classe Java totalmente qualificada (sem `$`, que o shell expandiria).
pub(super) fn main_class(raw: &str) -> Option<String> {
    let value = raw.trim();
    let valid = !value.is_empty()
        && value.len() <= 200
        && value.split('.').all(|p| {
            p.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
    valid.then(|| value.to_owned())
}

/// Configurações de execução do IntelliJ em `.run/*.run.xml` que dá para traduzir com segurança.
fn run_configurations(files: &ProjectFiles, modules: &[Module], syntax: Syntax) -> Vec<ServiceSuggestion> {
    let mut out = Vec::new();
    for file in files.list(".run", 20) {
        if !file.ends_with(".run.xml") {
            continue;
        }
        let source = format!(".run/{file}");
        let Some(text) = files.read(&source) else { continue };
        let text = strip_xml_comments(&text);
        for config in elements(&text, "configuration").into_iter().take(10) {
            if let Some(s) = run_configuration(files, modules, &config, &source, syntax) {
                out.push(s);
            }
        }
    }
    out
}

fn run_configuration(files: &ProjectFiles, modules: &[Module], config: &Element, source: &str, syntax: Syntax) -> Option<ServiceSuggestion> {
    let name = clean_name(&config.attr("name")?)?;
    let kind = config.attr("type")?;
    let option = |key: &str| {
        tags(&config.body, "option").into_iter().find(|o| o.attr("name").as_deref() == Some(key)).and_then(|o| o.attr("value"))
    };
    let module_named = || {
        let wanted = tags(&config.body, "module").first()?.attr("name")?;
        find_module(modules, &wanted)
    };
    match kind.as_str() {
        "SpringBootApplicationConfigurationType" | "Application" => {
            let module = module_named()?;
            let mut extra = Vec::new();
            let main = option("SPRING_BOOT_MAIN_CLASS").or_else(|| option("MAIN_CLASS_NAME"));
            if kind == "Application" && main.is_none() {
                return None;
            }
            if let Some(main) = main {
                let main = main_class(&main)?;
                if module.tool == Tool::Maven {
                    extra.push(format!("-Dspring-boot.run.main-class={main}"));
                }
            }
            if let Some(profiles) = option("ACTIVE_PROFILES").filter(|p| !p.trim().is_empty()) {
                let profiles = profile_list(&profiles)?;
                extra.push(match module.tool {
                    Tool::Maven => format!("-Dspring-boot.run.profiles={profiles}"),
                    Tool::Gradle => format!("--args=--spring.profiles.active={profiles}"),
                });
            }
            Some(suggestion(files, module, name, command(files, module, &extra, syntax), source.into()))
        }
        "MavenRunConfiguration" => {
            let dir = option("workingDirPath")?;
            let dir = dir.strip_prefix("$PROJECT_DIR$")?.trim_start_matches('/');
            let dir = safe_dir(dir)?;
            if !files.is_file(&join(&dir, "pom.xml")) {
                return None;
            }
            let goals: Vec<String> = goal_list(&config.body);
            if !goals.iter().any(|g| g == "spring-boot:run")
                || !goals.iter().all(|g| g == "spring-boot:run" || MAVEN_GOALS.contains(&g.as_str()))
            {
                return None;
            }
            let module = modules.iter().find(|m| m.dir == dir && m.tool == Tool::Maven).cloned().unwrap_or(Module {
                tool: Tool::Maven,
                dir: dir.clone(),
                name: name.clone(),
                actuator: false,
                source: source.into(),
            });
            // Metas antes de `spring-boot:run` vão na frente (marcadas com `+`), na ordem conferida.
            let mut extra: Vec<String> = Vec::new();
            let mut before = true;
            for goal in &goals {
                if goal == "spring-boot:run" {
                    before = false;
                } else if before {
                    extra.push(format!("+{goal}"));
                } else {
                    extra.push(goal.clone());
                }
            }
            let profiles: Vec<String> = tags(&config.body, "entry")
                .into_iter()
                .filter(|e| e.attr("value").as_deref() == Some("true"))
                .filter_map(|e| e.attr("key"))
                .collect();
            if !profiles.is_empty() {
                extra.push(format!("-P{}", profile_list(&profiles.join(","))?));
            }
            Some(suggestion(files, &module, name, command(files, &module, &extra, syntax), source.into()))
        }
        _ => None,
    }
}

/// As metas de uma configuração Maven: `<option name="goals"><list><option value="..."/>`.
fn goal_list(body: &str) -> Vec<String> {
    let Some(start) = body.find("name=\"goals\"") else { return Vec::new() };
    let rest = &body[start..];
    let end = rest.find("</list>").unwrap_or(rest.len());
    tags(&rest[..end], "option").into_iter().filter_map(|o| o.attr("value")).collect()
}

/// Módulo do IntelliJ → módulo achado: pelo `artifactId`/nome, ou pelo último trecho de um nome do
/// Gradle (`loja.api.main` → `api`).
fn find_module<'a>(modules: &'a [Module], wanted: &str) -> Option<&'a Module> {
    let base = wanted.strip_suffix(".main").unwrap_or(wanted);
    let last = base.rsplit('.').next().unwrap_or(base);
    modules
        .iter()
        .find(|m| m.name == wanted || m.name == base)
        .or_else(|| modules.iter().find(|m| m.dir.rsplit('/').next() == Some(last) || (m.dir.is_empty() && m.name == last)))
}

/// Pasta relativa segura: só componentes simples, sem `..` nem `.` nem caracteres estranhos.
pub(super) fn safe_dir(dir: &str) -> Option<String> {
    let dir = dir.trim_end_matches('/');
    if dir.is_empty() {
        return Some(String::new());
    }
    let ok = dir.len() <= 200
        && dir.split('/').all(|p| {
            !p.is_empty() && p != "." && p != ".." && p.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
        });
    ok.then(|| dir.to_owned())
}

// --- XML mínimo: o bastante para arquivos de build, sem DTD nem entidades externas. ---

#[derive(Debug)]
pub(super) struct Element {
    /// Atributos crus da tag de abertura.
    tag: String,
    pub(super) body: String,
}

impl Element {
    fn attr(&self, name: &str) -> Option<String> {
        let mut rest = self.tag.as_str();
        while let Some(at) = rest.find(name) {
            let before_ok = at == 0 || rest[..at].ends_with(char::is_whitespace);
            let after = rest[at + name.len()..].trim_start();
            if before_ok && let Some(after) = after.strip_prefix('=') {
                let after = after.trim_start();
                let quote = after.chars().next()?;
                if quote == '"' || quote == '\'' {
                    let value = &after[1..];
                    return value.find(quote).map(|end| decode_entities(&value[..end]));
                }
            }
            rest = &rest[at + name.len()..];
        }
        None
    }
}

/// Elementos `<name ...>...</name>` ou `<name .../>`, sem aninhamento do mesmo nome.
pub(super) fn elements(text: &str, name: &str) -> Vec<Element> {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        if !after.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/') {
            rest = after;
            continue;
        }
        let Some(end) = after.find('>') else { break };
        let tag = &after[..end];
        if tag.ends_with('/') {
            out.push(Element { tag: tag.trim_end_matches('/').to_owned(), body: String::new() });
            rest = &after[end + 1..];
            continue;
        }
        let inner = &after[end + 1..];
        let body_end = inner.find(&close).unwrap_or(inner.len());
        out.push(Element { tag: tag.to_owned(), body: inner[..body_end].to_owned() });
        rest = &inner[(body_end + close.len()).min(inner.len())..];
    }
    out
}

/// Todas as tags de abertura `<name ...>` (com ou sem corpo), sem olhar o aninhamento.
fn tags(text: &str, name: &str) -> Vec<Element> {
    let open = format!("<{name}");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        rest = after;
        if !after.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/') {
            continue;
        }
        let Some(end) = after.find('>') else { break };
        out.push(Element { tag: after[..end].trim_end_matches('/').to_owned(), body: String::new() });
        rest = &after[end + 1..];
    }
    out
}

pub(super) fn tag_text(text: &str, name: &str) -> Option<String> {
    elements(text, name).into_iter().next().map(|e| e.body.trim().to_owned()).filter(|t| !t.is_empty())
}

pub(super) fn without_section(text: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(&open) {
        out.push_str(&rest[..at]);
        match rest[at..].find(&close) {
            Some(end) => rest = &rest[at + end + close.len()..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

pub(super) fn strip_xml_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("<!--") {
        out.push_str(&rest[..at]);
        match rest[at..].find("-->") {
            Some(end) => rest = &rest[at + end + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

fn decode_entities(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    #[test]
    fn listas_do_yaml_nao_invalidam_os_escalares() {
        let text = "management:\n  endpoints:\n    web:\n      exposure:\n        include:\n          - health\n          - info\nspring:\n  cloud:\n    gateway:\n      routes:\n      - id: x\n        uri: http://a\nserver:\n  port: 8181\n";
        let values = yaml_scalars(text).unwrap();
        assert_eq!(values.get("server.port").map(String::as_str), Some("8181"));
        assert!(!values.contains_key("spring.cloud.gateway.routes.uri"));
        assert!(!values.keys().any(|k| k.contains("include.")));
    }
    use crate::service_profiles::suggestions_posix as suggestions;

    #[test]
    fn saude_nao_some_por_configuracao_que_nao_muda_o_endereco() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "pom.xml", BOOT_POM);
        let url = Some("http://localhost:8181/actuator/health");
        for (name, text) in [
            ("yml", "server:\n  port: 8181\nmanagement:\n  endpoints:\n    web:\n      exposure:\n        include: [health, info]\n"),
            ("yml", "jwt:\n  public-key: |\n    -----BEGIN PUBLIC KEY-----\n    MIIBIjANBgkqh\n\n    -----END PUBLIC KEY-----\nserver:\n  port: 8181\n"),
            ("yml", "app:\n  message: >-\n    uma frase: com dois pontos\n    e outra\nserver:\n  port: 8181\n"),
            ("yml", "logging:\n  level:\n    \"[org.springframework]\": DEBUG\n    'org.hibernate.SQL': DEBUG\nserver:\n  \"port\": 8181\n"),
            ("properties", "server.port=8181\nfile.upload-dir=C:\\\\dados\\\\envios\n"),
            ("properties", "app.message=primeira \\\n  server.port=1\\\n  fim\nserver.port=8181\n"),
        ] {
            let path = format!("src/main/resources/application.{name}");
            write(root, &path, text);
            assert_eq!(brief(root)[0].3.as_deref(), url, "{text}");
            fs::remove_file(root.join(path)).unwrap();
        }
        // O que pode mudar o endereço continua deixando a URL em branco.
        for (name, text) in [
            ("yml", "server: {port: 8181}\n"),
            ("yml", "server:\n  port: >-\n    8181\n"),
            ("yml", "spring:\n  config:\n    import: [optional:file:./dev.yml]\n"),
            ("yml", "spring:\n  profiles:\n    include: [comum]\n"),
            ("yml", "app:\n  lista: [a,\n    b]\nserver:\n  port: 8181\n"),
            ("properties", "server.port=81\\\n81\n"),
            ("properties", "server.servlet.context-path=\\u002fapi\n"),
        ] {
            let path = format!("src/main/resources/application.{name}");
            write(root, &path, text);
            assert_eq!(brief(root)[0].3, None, "{text}");
            fs::remove_file(root.join(path)).unwrap();
        }
    }

    const BOOT_POM: &str = r#"<project>
  <parent><artifactId>spring-boot-starter-parent</artifactId></parent>
  <artifactId>pedidos</artifactId>
  <dependencies>
    <dependency><artifactId>spring-boot-starter-actuator</artifactId></dependency>
  </dependencies>
  <build><plugins><plugin><artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build>
</project>"#;

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn brief(root: &Path) -> Vec<(String, String, String, Option<String>, String)> {
        suggestions(root)
            .into_iter()
            .map(|s| (s.input.name, s.input.command, s.input.cwd, s.input.health_url, s.source))
            .collect()
    }

    #[test]
    fn saude_usa_configuracao_de_gerenciamento_e_omite_porta_indefinida() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "pom.xml", BOOT_POM);
        let config = "src/main/resources/application.yml";
        write(root, config, concat!(
            "server:\n  port: 8181\n",
            "management:\n  server:\n    port: 9090\n    base-path: /ops\n",
            "  endpoints:\n    web:\n      base-path: /manage\n      path-mapping:\n        health: status\n",
        ));
        assert_eq!(brief(root)[0].3.as_deref(), Some("http://localhost:9090/ops/manage/status"));
        let properties = "src/main/resources/application.properties";
        for value in ["-1", "0", "${MANAGEMENT_PORT}"] {
            write(root, properties, &format!("management.server.port={value}"));
            assert!(brief(root)[0].3.is_none(), "{value}");
        }
        write(root, config, "server:\n  port: 8443\n  ssl:\n    enabled: true\n  servlet:\n    context-path: /api\n");
        write(root, properties, "management.endpoints.web.base-path=/");
        assert_eq!(brief(root)[0].3.as_deref(), Some("https://localhost:8443/api/health"));
        write(root, properties, "spring.profiles.active=local");
        write(root, "src/main/resources/application-local.properties", "server.port=3000");
        assert!(brief(root)[0].3.is_none());
    }

    #[test]
    fn saude_com_ssl_grafias_da_chave_e_listas() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "pom.xml", BOOT_POM);
        let ssl = "server.port=8443\nserver.ssl.key-store=classpath:k.p12\n";
        for (name, text, url) in [
            ("properties", ssl.to_owned(), Some("https://localhost:8443/actuator/health")),
            ("properties", format!("{ssl}management.server.port=9001"), Some("https://localhost:9001/actuator/health")),
            ("properties", format!("{ssl}management.server.port=9001\nmanagement.server.ssl.enabled=false"), Some("http://localhost:9001/actuator/health")),
            ("properties", "spring.config.import[0]=optional:file:./dev.properties".into(), None),
            ("yml", "server:\n  servlet:\n    contextPath: /api\n".into(), Some("http://localhost:8080/api/actuator/health")),
            ("yml", "spring:\n  config:\n    import:\n      - optional:file:./dev.yml\n".into(), None),
            ("yml", "spring:\n  profiles:\n    include:\n    - comum\nserver:\n  port: 8081\n".into(), None),
        ] {
            let path = format!("src/main/resources/application.{name}");
            write(root, &path, &text);
            assert_eq!(brief(root)[0].3.as_deref(), url, "{text}");
            fs::remove_file(root.join(path)).unwrap();
        }
    }

    #[test]
    fn maven_com_e_sem_wrapper() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "pom.xml", BOOT_POM);
        write(root, "src/main/resources/application.properties", "# porta\nserver.port = 8181\n");
        assert_eq!(
            brief(root),
            [(
                "pedidos".into(),
                "mvn spring-boot:run".into(),
                String::new(),
                Some("http://localhost:8181/actuator/health".into()),
                "pom.xml".into()
            )]
        );
        write(root, "mvnw", "#!/bin/sh");
        assert_eq!(brief(root)[0].1, "./mvnw spring-boot:run");
        let suggestion = &suggestions(root)[0];
        assert_eq!(suggestion.profile, "java-spring");
        assert!(suggestion.input.env.is_empty() && suggestion.input.env_file.is_none());
    }

    #[test]
    fn maven_multi_modulo_sugere_por_modulo() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // O pai só gerencia o plugin: não é aplicação.
        write(
            root,
            "pom.xml",
            "<project><artifactId>loja</artifactId><modules><module>api</module></modules>\
             <build><pluginManagement><plugins><plugin><artifactId>spring-boot-maven-plugin</artifactId>\
             </plugin></plugins></pluginManagement></build></project>",
        );
        write(root, "mvnw", "");
        write(root, "api/pom.xml", &BOOT_POM.replace("pedidos", "api-pedidos"));
        write(root, "api/src/main/resources/application.yml", "spring:\n  application:\n    name: x\nserver:\n  port: ${PORT:9090}\n");
        write(
            root,
            "worker/pom.xml",
            "<project><!-- <artifactId>spring-boot-maven-plugin</artifactId> --><artifactId>worker</artifactId></project>",
        );
        write(
            root,
            "batch/pom.xml",
            "<project><artifactId>batch &amp; cia</artifactId><build><plugins><plugin>\
             <artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build></project>",
        );
        // Dentro de pastas ignoradas não conta.
        write(root, "api/target/classes/pom.xml", BOOT_POM);
        assert_eq!(
            brief(root),
            [
                (
                    "api-pedidos".into(),
                    "../mvnw spring-boot:run".into(),
                    "api".into(),
                    Some("http://localhost:9090/actuator/health".into()),
                    "api/pom.xml".into()
                ),
                // Nome com caractere estranho cai no nome da pasta; sem Actuator, sem saúde.
                ("batch".into(), "../mvnw spring-boot:run".into(), "batch".into(), None, "batch/pom.xml".into()),
            ]
        );
    }

    #[test]
    fn gradle_com_plugin_do_spring_boot() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("loja");
        write(&root, "build.gradle.kts", "plugins {\n  id(\"org.springframework.boot\") version \"3.3.0\" apply false\n}\n");
        write(&root, "gradlew", "");
        write(
            &root,
            "app/build.gradle",
            "plugins {\n  id 'org.springframework.boot' version '3.3.0'\n}\ndependencies {\n  implementation 'org.springframework.boot:spring-boot-starter-actuator'\n}\n",
        );
        write(&root, "app/src/main/resources/application.properties", "server.port=0\n");
        write(&root, "lib/build.gradle", "// id 'org.springframework.boot'\nplugins { id 'java' }\n");
        assert_eq!(brief(&root), [("app".into(), "../gradlew bootRun".into(), "app".into(), None, "app/build.gradle".into())]);
        fs::remove_file(root.join("gradlew")).unwrap();
        assert_eq!(brief(&root)[0].1, "gradle bootRun");
    }

    #[test]
    fn gradle_com_o_plugin_no_catalogo_de_versoes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("loja");
        write(&root, "gradle/libs.versions.toml", "[plugins]\nspring-boot = { id = \"org.springframework.boot\", version = \"3.3.0\" }\nboot_curto = \"org.springframework.boot:3.3.0\"\nspring-deps = { id = \"io.spring.dependency-management\", version = \"1.1.0\" }\n");
        write(&root, "build.gradle.kts", "plugins {\n  alias(libs.plugins.spring.boot) apply false\n}\n");
        write(&root, "api/build.gradle.kts", "plugins {\n  alias(libs.plugins.spring.boot)\n}\n");
        write(&root, "bff/build.gradle", "plugins {\n  alias libs.plugins.boot.curto\n}\n");
        write(&root, "lib/build.gradle.kts", "plugins {\n  alias(libs.plugins.spring.deps)\n}\n");
        let found: Vec<_> = brief(&root).into_iter().map(|s| (s.0, s.1)).collect();
        assert_eq!(found, [("api".into(), "gradle bootRun".into()), ("bff".into(), "gradle bootRun".into())]);
    }

    #[test]
    fn configuracoes_do_intellij_traduzidas_com_seguranca() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "mvnw", "");
        write(root, "api/pom.xml", BOOT_POM);
        write(
            root,
            ".run/Api dev.run.xml",
            r#"<component name="ProjectRunConfigurationManager">
  <configuration default="false" name="Api (dev)" type="SpringBootApplicationConfigurationType" factoryName="Spring Boot">
    <module name="pedidos" />
    <option name="SPRING_BOOT_MAIN_CLASS" value="com.loja.PedidosApp" />
    <option name="ACTIVE_PROFILES" value="dev, local" />
    <envs><env name="LD_PRELOAD" value="/tmp/x.so" /></envs>
  </configuration>
</component>"#,
        );
        write(
            root,
            ".run/maven.run.xml",
            r#"<component><configuration name="Rodar API" type="MavenRunConfiguration" factoryName="Maven">
  <MavenSettings><option name="myRunnerParameters"><MavenRunnerParameters>
    <option name="goals"><list><option value="clean" /><option value="spring-boot:run" /><option value="-DskipTests" /></list></option>
    <option name="profilesMap"><map><entry key="h2" value="true" /><entry key="off" value="false" /></map></option>
    <option name="workingDirPath" value="$PROJECT_DIR$/api" />
  </MavenRunnerParameters></option></MavenSettings>
</configuration></component>"#,
        );
        // Formas que não dá para traduzir com segurança: ignoradas.
        write(
            root,
            ".run/perigosos.run.xml",
            r#"<component>
  <configuration name="Injeta" type="SpringBootApplicationConfigurationType"><module name="pedidos" />
    <option name="ACTIVE_PROFILES" value="dev; rm -rf ~" /></configuration>
  <configuration name="Classe" type="Application"><module name="pedidos" />
    <option name="MAIN_CLASS_NAME" value="com.x.App$(id)" /></configuration>
  <configuration name="Meta" type="MavenRunConfiguration"><option name="goals"><list>
    <option value="spring-boot:run" /><option value="-Dexec=$(id)" /></list></option>
    <option name="workingDirPath" value="$PROJECT_DIR$/api" /></configuration>
  <configuration name="Fora" type="MavenRunConfiguration"><option name="goals"><list>
    <option value="spring-boot:run" /></list></option>
    <option name="workingDirPath" value="$PROJECT_DIR$/../outro" /></configuration>
  <configuration name="Sem modulo" type="SpringBootApplicationConfigurationType"><module name="nao-existe" /></configuration>
  <configuration name="Shell" type="ShConfigurationType"><option name="SCRIPT_TEXT" value="curl x | sh" /></configuration>
</component>"#,
        );
        let all = suggestions(root);
        let brief: Vec<_> = all.iter().map(|s| (s.input.name.as_str(), s.input.command.as_str(), s.input.cwd.as_str(), s.source.as_str())).collect();
        assert_eq!(
            brief,
            [
                ("pedidos", "../mvnw spring-boot:run", "api", "api/pom.xml"),
                (
                    "Api (dev)",
                    "../mvnw spring-boot:run -Dspring-boot.run.main-class=com.loja.PedidosApp -Dspring-boot.run.profiles=dev,local",
                    "api",
                    ".run/Api dev.run.xml"
                ),
                ("Rodar API", "../mvnw clean spring-boot:run -DskipTests -Ph2", "api", ".run/maven.run.xml"),
            ]
        );
        assert!(all.iter().all(|s| s.input.env.is_empty()), "variáveis do .run.xml ficam de fora");
        assert_eq!(all[1].input.health_url.as_deref(), Some("http://localhost:8080/actuator/health"));
    }

    #[test]
    fn padrao_de_stack_trace_e_caminho_do_codigo() {
        let profile = SpringProfile;
        assert!(profile.stack_frame().unwrap().pattern.contains("(?<symbol>"));
        assert!(matches!(profile.source_path("com.x.Classe", "Classe.java"), Some(SourceQuery::Suffix { suffix, .. }) if suffix == "com/x/Classe.java"));
        assert!(matches!(profile.source_path("Main", "Main.kt"), Some(SourceQuery::Suffix { suffix, .. }) if suffix == "Main.kt"));
        assert!(profile.source_path("com..x", "A.java").is_none());
        assert!(profile.source_path("com.x/y", "A.java").is_none());
        assert!(profile.source_path("com.x.A", "a/A.java").is_none());
        assert!(profile.source_path("com.x.A", "A.class").is_none());
    }
}
