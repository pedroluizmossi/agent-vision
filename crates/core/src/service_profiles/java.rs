//! Perfil Java/Maven genérico: módulos executáveis **sem** o plugin do Spring Boot (esses são do
//! perfil `java-spring`), como um servidor com `public static void main` empacotado pelo
//! `maven-assembly-plugin`.
//!
//! Fica num perfil à parte, e não dentro do `java-spring`, porque as regras são outras (achar a
//! classe principal no código, montar o classpath, escolher o JDK) e valem para qualquer projeto
//! Maven; o Spring Boot continua com o próprio comando (`spring-boot:run`). Para não sugerir o mesmo
//! módulo duas vezes, este perfil pula todo `pom.xml` que o `java-spring` reconhece
//! ([`super::spring::is_boot_module`]).
//!
//! # Regras
//!
//! - **Módulo executável:** `pom.xml` com `packaging` `jar` (ou sem `packaging`), pasta
//!   `src/main/java` e uma classe com `public static void main(String` nela. Busca os `pom.xml` até
//!   [`MAX_DEPTH`] pastas abaixo da raiz e o código até [`SOURCE_DEPTH`] pastas abaixo de
//!   `src/main/java` (pacotes), lendo no máximo [`MAX_SOURCE_READS`] arquivos por módulo dentro do
//!   orçamento de [`ProjectFiles`]. Lê primeiro as classes com nome terminado em `Application`,
//!   `Server`, `Main` ou `App`; se alguma delas tem `main`, as outras nem são lidas.
//! - **Classe escolhida:** a que chama `SpringApplication.run`, depois as de nome preferido, depois
//!   as outras. Empate na melhor faixa: uma sugestão por classe, até [`MAX_MAINS`], com a classe no
//!   nome. O nome da classe (pacote + arquivo) passa por `main_class` (letras, dígitos, `_` e `.`).
//! - **Comando, sempre numa destas formas, montadas aqui** (nada de texto copiado do `pom.xml`):
//!   - com `maven-assembly-plugin`, descritor `jar-with-dependencies` e `<mainClass>` no manifesto:
//!     `<mvn> -q package -DskipTests && <java> -jar "$(ls -t <saída>/*-jar-with-dependencies.jar | head -n 1)"`.
//!     A saída é o `outputDirectory` do plugin com as propriedades resolvidas (do módulo e dos pais
//!     dentro do projeto, mais `project.build.directory` = `target`) se der uma pasta relativa segura
//!     (`safe_dir`); senão o jar é procurado na hora em `target/` e `target/*/`. `ls -t` pega o mais
//!     novo, para um jar de versão antiga na mesma pasta não ganhar. `appendAssemblyId` falso (jar
//!     sem o sufixo) cai na forma seguinte.
//!   - sem assembly: `<mvn> -q compile dependency:build-classpath -Dmdep.outputFile=target/av-classpath.txt
//!     -Dmdep.includeScope=runtime && <java> -cp "target/classes:$(cat target/av-classpath.txt)" <Classe>`.
//!     Escolhido no lugar do `exec:java` porque roda a classe numa JVM própria, como o IDE, e não
//!     depende da configuração do `exec-maven-plugin` do projeto (um `<mainClass>` no `pom.xml` ganha
//!     do `-Dexec.mainClass` da linha de comando).
//!   - `<mvn>` é o wrapper mais perto (`./mvnw`, `../../mvnw`), da pasta do módulo até a raiz do
//!     projeto, ou `mvn`. `<java>` é `java`, ou `"$JAVA_HOME/bin/java"` quando a sugestão traz
//!     `JAVA_HOME`.
//!   - Na sintaxe do shell do daemon (`crate::shell::Syntax`). No Windows o classpath usa `;`. No
//!     PowerShell: `./mvnw.cmd`, `-D...` entre aspas simples, `; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; `
//!     no lugar do `&&`, o jar mais novo por `Get-ChildItem ... | Sort-Object LastWriteTime -Descending`, o
//!     classpath por `(Get-Content <arquivo> -Raw).Trim()` e `& "$env:JAVA_HOME/bin/java.exe"`. No cmd,
//!     que não tem substituição de comando, este perfil não sugere nada.
//! - **JDK:** a versão vem de `maven.compiler.release`, `maven.compiler.source`,
//!   `maven.compiler.target` ou `java.version`, nessa ordem, no módulo ou nos pais (`<parent>` com
//!   `relativePath`, padrão `../pom.xml`, só dentro do projeto e com o mesmo `artifactId`). Se o JDK do
//!   ambiente do daemon não for dessa versão e houver um instalado que seja
//!   ([`SuggestContext::jdks`]), a sugestão traz `JAVA_HOME` nas variáveis. Sem nenhum, vem com o aviso
//!   [`SuggestionWarning::JdkMissing`].
//! - **Preparação sugerida:** `<mvn> -q generate-sources` na pasta do `pom.xml` mais perto, acima do
//!   módulo, que tenha execução de plugin na fase `generate-sources` (fora de `<pluginManagement>` e de
//!   `<profiles>`) e não seja pai dele (o pai o módulo já herda no próprio build). Sem esse `pom.xml`,
//!   um módulo com pasta `src-gen` ganha a mesma preparação no `pom.xml` mais alto acima dele.
//! - Sem URL de saúde nem porta: não há como saber de um servidor genérico.
//! - **Linhas de log** ([`LOG_LINES`], valem para qualquer Java, por isso também no `java-spring`):
//!   log4j com o nível primeiro e o contexto entre parênteses (`NÍVEL (contexto) [thread] Logger -
//!   mensagem`), o TTCC do log4j e o padrão do Logback (`tempo [thread] NÍVEL logger - mensagem`, com o
//!   tempo em milissegundos ou hora) e o padrão do Spring Boot (`data NÍVEL pid --- [app] [thread]
//!   [rastreamento] logger : mensagem`, com o primeiro e o último colchete opcionais). Os níveis incluem os do `java.util.logging` (`SEVERE`, `FINE`...).

use std::collections::{BTreeMap, HashMap, HashSet};

use super::spring::{
    clean_name, elements, is_boot_module, main_class, safe_dir, strip_xml_comments, tag_text, without_section,
    wrapper_path,
};
use super::{
    BuildDir, DevCommand, DevCommands, LanguageProfile, Mark, ProjectFiles, ServiceSuggestion, SourceQuery, StackFramePattern, SuggestContext, SuggestionWarning,
    jdk, join, parent_dir,
};
use crate::model::{ServiceInput, ServicePrepare};
use crate::shell::{ShellKind, Syntax};

pub struct JavaProfile;

const ID: &str = "java";
const MAX_DEPTH: usize = 4;
const MAX_BUILD_FILES: usize = 40;
/// Pastas de pacote abaixo de `src/main/java` (`br/com/empresa/produto/modulo/Classe.java` são 5).
const SOURCE_DEPTH: usize = 8;
/// Arquivos `.java` listados por módulo.
const MAX_SOURCES: usize = 2000;
/// Arquivos `.java` lidos por módulo à procura do `main`.
const MAX_SOURCE_READS: usize = 25;
/// Sugestões por módulo quando há várias classes principais empatadas.
const MAX_MAINS: usize = 3;
/// Sugestões deste perfil por projeto.
const MAX_SUGGESTIONS: usize = 10;
/// Pais seguidos a partir de um módulo.
const MAX_PARENTS: usize = 10;
const PREFERRED_SUFFIXES: &[&str] = &["Application", "Server", "Main", "App"];
const CLASSPATH_FILE: &str = "target/av-classpath.txt";
const ASSEMBLY_PLUGIN: &str = "maven-assembly-plugin";
const FAT_JAR: &str = "jar-with-dependencies";
const VERSION_KEYS: &[&str] = &["maven.compiler.release", "maven.compiler.source", "maven.compiler.target", "java.version"];

macro_rules! levels {
    () => {
        r"(?<level>TRACE|DEBUG|INFO|NOTICE|WARN(?:ING)?|ERROR|SEVERE|FATAL|CONFIG|FINE(?:R|ST)?)"
    };
}

/// Formatos de linha de log do Java (ver as regras no topo do módulo). Os testes do app
/// (`app/src/lib/log-format.test.ts`) usam estes mesmos textos; o teste abaixo confere.
pub(super) const LOG_LINES: &[&str] = &[
    // INFO  (:  /  / ) [main] Server - mensagem
    concat!(
        "^",
        levels!(),
        r"\s+(?:(?<context>\([^()]*\))\s+)?(?<thread>\[[^\]]*\])\s+(?<logger>[^\s\[\]()]+)\s+-\s?(?<message>.*)$"
    ),
    // 555  [main] WARN  logger - mensagem   (ou 10:00:00.000 [main] INFO  logger - mensagem)
    concat!(
        r"^(?<time>(?:\d{4}-\d{2}-\d{2}[T ])?\d{2}:\d{2}:\d{2}(?:[.,]\d{1,9})?|\d+)\s+(?<thread>\[[^\]]*\])\s+",
        levels!(),
        r"\s+(?<logger>[^\s\[\]]+)\s+-\s?(?<message>.*)$"
    ),
    // 2024-01-01T10:00:00.000Z  INFO 1234 --- [app] [main] c.e.App : mensagem   (com rastreamento, [trace-span] depois da thread)
    concat!(
        r"^(?<time>\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:[.,]\d{1,9})?(?:Z|[+-]\d{2}:?\d{2})?)\s+",
        levels!(),
        r"\s+(?<pid>\d+)\s+---\s+(?:\[[^\]]*\]\s+)?(?<thread>\[[^\]]*\])(?:\s+\[[^\]]*\])?\s+(?<logger>[^\s\[\]]+)\s*:\s?(?<message>.*)$"
    ),
];

/// O `target` do Maven, também nos projetos Spring. O compilador grava `maven-status`, mas pode trocar só uma classe lá no fundo de um
/// pacote: a procura por mudança recente olha a pasta inteira, que é pequena perto da do Cargo.
pub(super) const BUILD_DIRS: &[BuildDir] =
    &[BuildDir { dir: "target", inside: Mark::Dir("maven-status"), beside: "pom.xml", depth: usize::MAX }];

const fn maven(args: &'static [&'static str]) -> DevCommand {
    DevCommand { programs: &["mvn", "mvnw"], args }
}
pub(super) const MAVEN_TEST: DevCommand = maven(&["test"]);
pub(super) const MAVEN_CLEAN_TEST: DevCommand = maven(&["clean", "test"]);
pub(super) const MAVEN_PACKAGE: DevCommand = maven(&["package"]);
pub(super) const MAVEN_COMPILE: DevCommand = maven(&["compile"]);
pub(super) const MAVEN_CLEAN_PACKAGE: DevCommand = maven(&["clean", "package"]);
pub(super) const MAVEN_CLEAN_COMPILE: DevCommand = maven(&["clean", "compile"]);

impl LanguageProfile for JavaProfile {
    /// O Maven do `PATH`: o `mvnw` de dentro da pasta é conteúdo do projeto, e a suíte recusa executável dali.
    fn test_suite(&self) -> Option<(&'static str, &'static [&'static str])> {
        Some(("mvn", &["-B", "test"]))
    }

    /// O Surefire diz `No tests to run.` quando não acha teste; o resumo sem nenhum teste também não vale. Com vários módulos,
    /// basta um ter rodado testes.
    fn no_tests(&self, output: &str) -> bool {
        let ran = output.lines().any(|l| l.contains("Tests run: ") && !l.contains("Tests run: 0, "));
        !ran && (output.contains("No tests to run.") || output.contains("Tests run: 0, "))
    }

    fn build_dirs(&self) -> &'static [BuildDir] {
        BUILD_DIRS
    }

    fn generated_dirs(&self) -> &'static [&'static str] {
        &["target"]
    }

    fn dev_commands(&self) -> DevCommands {
        DevCommands {
            test: &[MAVEN_TEST, MAVEN_CLEAN_TEST],
            build: &[MAVEN_PACKAGE, MAVEN_COMPILE, MAVEN_CLEAN_PACKAGE, MAVEN_CLEAN_COMPILE],
        }
    }

    fn id(&self) -> &'static str {
        ID
    }

    fn label(&self) -> &'static str {
        "Java / Maven"
    }

    fn manifests(&self) -> &'static [&'static str] {
        &["pom.xml"]
    }

    fn suggest(&self, files: &ProjectFiles, ctx: &SuggestContext) -> Vec<ServiceSuggestion> {
        let poms: Vec<Pom> = files
            .find(&["pom.xml"], MAX_DEPTH, MAX_BUILD_FILES)
            .into_iter()
            .filter_map(|path| files.read(&path).map(|text| Pom::parse(&path, &text)))
            .collect();
        let mut out = Vec::new();
        for pom in &poms {
            if out.len() >= MAX_SUGGESTIONS {
                break;
            }
            if is_boot_module(&pom.text)
                || !matches!(pom.packaging.as_str(), "" | "jar")
                || !files.is_dir(&join(&pom.dir, "src/main/java"))
            {
                continue;
            }
            out.extend(module_suggestions(files, ctx, pom, &poms));
        }
        out.truncate(MAX_SUGGESTIONS);
        out
    }

    // O formato do stack trace de Java e a resolução do arquivo já estão no `java-spring`, e o app
    // aplica os padrões de todos os perfis em todo log: repetir aqui só duplicaria o trabalho.
    fn stack_frame(&self) -> Option<StackFramePattern> {
        None
    }

    fn log_lines(&self) -> &'static [&'static str] {
        LOG_LINES
    }

    fn source_path(&self, _symbol: &str, _file: &str) -> Option<SourceQuery> {
        None
    }
}

/// O que interessa de um `pom.xml` (texto já sem comentários).
#[derive(Debug, Clone)]
struct Pom {
    path: String,
    dir: String,
    text: String,
    artifact_id: Option<String>,
    packaging: String,
    /// `artifactId` do pai e o `relativePath` (`None` se ausente; `Some("")` se vazio, pai do repositório).
    parent: Option<(String, Option<String>)>,
    properties: HashMap<String, String>,
}

impl Pom {
    fn parse(path: &str, raw: &str) -> Pom {
        let text = strip_xml_comments(raw);
        let own = without_section(&text, "parent");
        let parent = elements(&text, "parent").into_iter().next().and_then(|p| {
            let artifact = tag_text(&p.body, "artifactId")?;
            let relative = p.body.contains("<relativePath").then(|| tag_text(&p.body, "relativePath").unwrap_or_default());
            Some((artifact, relative))
        });
        Pom {
            path: path.to_owned(),
            dir: parent_dir(path).to_owned(),
            artifact_id: tag_text(&own, "artifactId"),
            packaging: tag_text(&own, "packaging").unwrap_or_default(),
            parent,
            properties: properties(&text),
            text,
        }
    }

    /// Plugins declarados de fato (fora de `<pluginManagement>` e de `<profiles>`).
    fn active_build(&self) -> String {
        without_section(&without_section(&self.text, "pluginManagement"), "profiles")
    }
}

/// Propriedades simples do bloco `<properties>` de fora dos perfis.
fn properties(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let text = without_section(text, "profiles");
    let Some(section) = elements(&text, "properties").into_iter().next() else { return out };
    let mut rest = section.body.as_str();
    while let Some(at) = rest.find('<') {
        let after = &rest[at + 1..];
        let Some(end) = after.find('>') else { break };
        let name = &after[..end];
        let valid = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        if !valid {
            rest = &after[end + 1..];
            continue;
        }
        let body = &after[end + 1..];
        let close = format!("</{name}>");
        let Some(value_end) = body.find(&close) else { break };
        out.entry(name.to_owned()).or_insert_with(|| body[..value_end].trim().to_owned());
        rest = &body[value_end + close.len()..];
    }
    out
}

/// O módulo e os pais dele que estão no projeto, do módulo para cima.
fn parent_chain(files: &ProjectFiles, module: &Pom) -> Vec<Pom> {
    let mut chain = vec![module.clone()];
    let mut seen = HashSet::from([module.path.clone()]);
    while chain.len() <= MAX_PARENTS {
        let current = chain.last().unwrap();
        let Some((artifact, relative)) = &current.parent else { break };
        let relative = relative.as_deref().unwrap_or("../pom.xml");
        if relative.is_empty() || relative.starts_with('/') {
            break;
        }
        let relative = if relative.ends_with(".xml") { relative.to_owned() } else { join(relative.trim_end_matches('/'), "pom.xml") };
        let Some(path) = normalize(&current.dir, &relative) else { break };
        if !seen.insert(path.clone()) {
            break;
        }
        let Some(text) = files.read(&path) else { break };
        let pom = Pom::parse(&path, &text);
        if pom.artifact_id.as_deref() != Some(artifact.as_str()) {
            break;
        }
        chain.push(pom);
    }
    chain
}

/// `base/rel` com `..` e `.` resolvidos; `None` se sair da raiz do projeto.
fn normalize(base: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = if base.is_empty() { Vec::new() } else { base.split('/').collect() };
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

/// Troca `${nome}` pelas propriedades da cadeia (o módulo ganha dos pais) e pelas do Maven que dá
/// para saber sem rodar nada. O que não resolve fica como está.
fn resolve(value: &str, chain: &[Pom]) -> String {
    let mut value = value.trim().to_owned();
    for _ in 0..10 {
        let Some(start) = value.find("${") else { break };
        let Some(len) = value[start..].find('}') else { break };
        let key = &value[start + 2..start + len];
        let replacement = match key {
            "project.build.directory" => Some("target".to_owned()),
            "project.basedir" | "basedir" => Some(".".to_owned()),
            _ => chain.iter().find_map(|p| p.properties.get(key).cloned()),
        };
        let Some(replacement) = replacement else { break };
        value.replace_range(start..start + len + 1, &replacement);
    }
    value
}

/// Versão do Java que o módulo pede.
fn required_java(chain: &[Pom]) -> Option<u32> {
    VERSION_KEYS.iter().find_map(|key| {
        let raw = chain.iter().find_map(|p| p.properties.get(*key))?;
        jdk::major_version(&resolve(raw, chain))
    })
}

/// `JAVA_HOME` a usar (se o JDK do ambiente não for da versão pedida) ou o aviso de que não há JDK.
fn pick_jdk(ctx: &SuggestContext, required: Option<u32>) -> (Option<String>, Option<SuggestionWarning>) {
    let Some(required) = required else { return (None, None) };
    let current = ctx.current_jdk().map(|j| j.major);
    if current == Some(required) {
        return (None, None);
    }
    match ctx.jdks().iter().find(|j| j.major == required).and_then(|j| j.home.to_str()) {
        Some(home) => (Some(home.to_owned()), None),
        None => (None, Some(SuggestionWarning::JdkMissing { required, found: current })),
    }
}

/// Uma classe com `main` achada no módulo.
struct MainClass {
    name: String,
    simple: String,
    /// 0: chama `SpringApplication.run`; 1: nome preferido; 2: as outras.
    rank: u8,
}

fn preferred(stem: &str) -> bool {
    PREFERRED_SUFFIXES.iter().any(|s| stem.ends_with(s))
}

fn has_main(text: &str) -> bool {
    // Sem espaço em volta do `(` e sem `final` (`public final static void main (final String[] a)`).
    let flat = text.split_whitespace().filter(|w| *w != "final").collect::<Vec<_>>().join(" ").replace(" (", "(").replace("( ", "(").replace("(final ", "(");
    ["public static void main(String", "static public void main(String"].iter().any(|p| flat.contains(p))
}

fn package_of(text: &str) -> Option<String> {
    // Editores do Windows gravam o BOM no começo, que o `trim` não tira.
    let mut rest = text.trim_start_matches('\u{feff}').trim_start();
    // A licença ou a descrição antes do `package`.
    loop {
        rest = if rest.starts_with("//") {
            rest.split_once('\n')?.1.trim_start()
        } else if rest.starts_with("/*") {
            rest.split_once("*/")?.1.trim_start()
        } else {
            break;
        };
    }
    let name = rest.strip_prefix("package")?.strip_prefix(char::is_whitespace)?;
    // Até o `;`: depois dele pode vir um comentário (`package a.b; // ...`).
    Some(name.split([';', '\n']).next().unwrap_or_default().trim().to_owned())
}

/// As classes principais de melhor faixa do módulo, até [`MAX_MAINS`].
fn main_classes(files: &ProjectFiles, dir: &str) -> Vec<MainClass> {
    let stem = |path: &str| path.rsplit('/').next().unwrap_or(path).trim_end_matches(".java").to_owned();
    let mut sources = files.find_ext(&join(dir, "src/main/java"), "java", SOURCE_DEPTH, MAX_SOURCES);
    sources.sort_by_key(|p| (!preferred(&stem(p)), p.matches('/').count(), p.clone()));
    let mut found: Vec<MainClass> = Vec::new();
    for path in sources.iter().take(MAX_SOURCE_READS) {
        let simple = stem(path);
        if !preferred(&simple) && !found.is_empty() {
            break;
        }
        let Some(text) = files.read(path) else { continue };
        if !has_main(&text) {
            continue;
        }
        let name = match package_of(&text) {
            Some(package) if !package.is_empty() => format!("{package}.{simple}"),
            _ => simple.clone(),
        };
        let Some(name) = main_class(&name) else { continue };
        let rank = if text.contains("SpringApplication.run") { 0 } else if preferred(&simple) { 1 } else { 2 };
        found.push(MainClass { name, simple, rank });
    }
    let best = found.iter().map(|m| m.rank).min();
    found.retain(|m| Some(m.rank) == best);
    found.truncate(MAX_MAINS);
    found
}

/// Como o módulo empacota: `Some(pasta de saída)` com o assembly `jar-with-dependencies` e classe
/// principal no manifesto (`None` dentro: procurar o jar na hora); `None` sem assembly utilizável.
fn assembly_output(module: &Pom, chain: &[Pom]) -> Option<Option<String>> {
    let build = module.active_build();
    let plugin = elements(&build, "plugin")
        .into_iter()
        .find(|p| tag_text(&p.body, "artifactId").as_deref() == Some(ASSEMBLY_PLUGIN))?;
    let usable = plugin.body.contains(FAT_JAR)
        && plugin.body.contains("<mainClass>")
        && tag_text(&plugin.body, "appendAssemblyId").as_deref() != Some("false");
    if !usable {
        return None;
    }
    let dir = tag_text(&plugin.body, "outputDirectory").map(|raw| resolve(&raw, chain)).and_then(|dir| {
        let dir = dir.trim().trim_start_matches("./").trim_end_matches('/');
        if dir.contains("${") || dir.starts_with('/') {
            return None;
        }
        safe_dir(dir).map(|d| if d.is_empty() { ".".to_owned() } else { d })
    });
    Some(dir.or_else(|| tag_text(&plugin.body, "outputDirectory").is_none().then(|| "target".to_owned())))
}

fn mvn(files: &ProjectFiles, dir: &str, syntax: Syntax) -> String {
    wrapper_path(files, dir, "mvnw", syntax).unwrap_or_else(|| "mvn".to_owned())
}

/// Preparação `mvn -q generate-sources` sugerida para o módulo (ver as regras no topo).
fn prepare_for(files: &ProjectFiles, module: &Pom, chain: &[Pom], poms: &[Pom], syntax: Syntax) -> Option<ServicePrepare> {
    let in_chain: HashSet<&str> = chain.iter().map(|p| p.path.as_str()).collect();
    let above = |p: &&Pom| p.dir != module.dir && (p.dir.is_empty() || module.dir.starts_with(&format!("{}/", p.dir)));
    let generator = poms
        .iter()
        .filter(above)
        .filter(|p| !in_chain.contains(p.path.as_str()))
        .filter(|p| p.active_build().contains("<phase>generate-sources</phase>"))
        .max_by_key(|p| p.dir.len());
    let pom = generator.or_else(|| {
        files.is_dir(&join(&module.dir, "src-gen")).then(|| poms.iter().filter(above).min_by_key(|p| p.dir.len())).flatten()
    })?;
    Some(ServicePrepare { command: format!("{} -q generate-sources", mvn(files, &pom.dir, syntax)), cwd: pom.dir.clone(), every_start: true })
}

fn module_suggestions(files: &ProjectFiles, ctx: &SuggestContext, module: &Pom, poms: &[Pom]) -> Vec<ServiceSuggestion> {
    let mains = main_classes(files, &module.dir);
    if mains.is_empty() {
        return Vec::new();
    }
    let chain = parent_chain(files, module);
    let syntax = ctx.syntax();
    // O cmd não tem substituição de comando (`$(...)`): nenhuma das formas funciona nele.
    if syntax.kind == ShellKind::Cmd {
        return Vec::new();
    }
    let powershell = syntax.kind == ShellKind::PowerShell;
    let (java_home, warning) = pick_jdk(ctx, required_java(&chain));
    let java = match (java_home.is_some(), powershell) {
        (true, true) => "& \"$env:JAVA_HOME/bin/java.exe\"",
        (true, false) => "\"$JAVA_HOME/bin/java\"",
        (false, _) => "java",
    };
    let mvn = mvn(files, &module.dir, syntax);
    let base_name = module
        .artifact_id
        .as_deref()
        .and_then(clean_name)
        .or_else(|| clean_name(module.dir.rsplit('/').next().unwrap_or_default()))
        .or_else(|| clean_name(&files.root_name()))
        .unwrap_or_else(|| "Java".into());
    let env: BTreeMap<String, String> = java_home.map(|home| [("JAVA_HOME".to_owned(), home)].into()).unwrap_or_default();
    let prepare = prepare_for(files, module, &chain, poms, syntax);
    let suggestion = |name: String, command: String| ServiceSuggestion {
        input: ServiceInput {
            name,
            command,
            cwd: module.dir.clone(),
            env: env.clone(),
            prepare: prepare.clone(),
            ..ServiceInput::default()
        },
        profile: ID.into(),
        source: module.path.clone(),
        warning: warning.clone(),
    };
    if let Some(output) = assembly_output(module, &chain) {
        let package = format!("{mvn} -q package -DskipTests");
        let run = if powershell {
            let jars = match output {
                Some(dir) => format!("Get-ChildItem {dir}/*-{FAT_JAR}.jar"),
                None => format!("Get-ChildItem target/*-{FAT_JAR}.jar, target/*/*-{FAT_JAR}.jar -ErrorAction SilentlyContinue"),
            };
            format!("{java} -jar ({jars} | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName")
        } else {
            let jar = match output {
                Some(dir) => format!("ls -t {dir}/*-{FAT_JAR}.jar"),
                None => format!("ls -t target/*-{FAT_JAR}.jar target/*/*-{FAT_JAR}.jar 2>/dev/null"),
            };
            format!("{java} -jar \"$({jar} | head -n 1)\"")
        };
        return vec![suggestion(base_name, syntax.and_then(&package, &run))];
    }
    let several = mains.len() > 1;
    // O separador do classpath é o da máquina (o Maven grava o arquivo com ele).
    let separator = if syntax.windows { ';' } else { ':' };
    let classpath = if powershell {
        format!("$((Get-Content {CLASSPATH_FILE} -Raw).Trim())")
    } else {
        format!("$(cat {CLASSPATH_FILE})")
    };
    mains
        .into_iter()
        .map(|main| {
            let build = format!(
                "{mvn} -q compile dependency:build-classpath {} {}",
                syntax.arg(&format!("-Dmdep.outputFile={CLASSPATH_FILE}")),
                syntax.arg("-Dmdep.includeScope=runtime"),
            );
            let run = format!("{java} -cp \"target/classes{separator}{classpath}\" {}", main.name);
            let command = syntax.and_then(&build, &run);
            let name = if several { clean_name(&format!("{base_name} ({})", main.simple)).unwrap_or(base_name.clone()) } else { base_name.clone() };
            suggestion(name, command)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::service_profiles::jdk::JdkLocations;
    use crate::service_profiles::jdk::tests::fake_jdk;

    #[test]
    fn main_com_espaco_ou_final() {
        assert!(has_main("public static void main (String[] args) {}"));
        assert!(has_main("public final static void main(final String... args) {}"));
        assert!(has_main("static public void main(\n  String[] a) {}"));
        assert!(!has_main("public static void mainly(String[] a) {}"));
    }

    #[test]
    fn modulo_sem_testes_nao_apaga_os_do_outro() {
        let ran = "[INFO] Tests run: 12, Failures: 0, Errors: 0, Skipped: 0";
        assert!(!JavaProfile.no_tests(&format!("{ran}\n[INFO] No tests to run.")));
        assert!(JavaProfile.no_tests("[INFO] No tests to run.\n[INFO] BUILD SUCCESS"));
    }

    #[test]
    fn pacote_com_bom_e_comentario() {
        assert_eq!(package_of("\u{feff}package com.x;\nimport a.B;").as_deref(), Some("com.x"));
        assert_eq!(package_of("package com.y; // serviço\nclass A {}").as_deref(), Some("com.y"));
        assert_eq!(package_of("// x\n/*\n * Main class of the server.\n */\npackage com.z;\nclass A {}").as_deref(), Some("com.z"));
        assert_eq!(package_of("/* licença */ package com.w;").as_deref(), Some("com.w"));
        assert_eq!(package_of("import a.B;\nclass A {}"), None);
    }
    use crate::service_profiles::suggestions_with;

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Contexto sem nenhum JDK (nem o do ambiente).
    fn no_jdk() -> SuggestContext {
        SuggestContext::with_jdks(JdkLocations::default())
    }

    const SERVER: &str = "package com.loja.regras;\n\nimport java.util.List;\n\npublic class RegrasServer {\n    public static void main(String[] args) {\n    }\n}\n";

    /// A forma do caso real: uma raiz que só gera artefatos e os módulos em `java/`.
    fn generated_layout(root: &Path) {
        write(
            root,
            "pom.xml",
            "<project><artifactId>regras-gerador</artifactId><packaging>pom</packaging>\
             <properties><maven.compiler.source>17</maven.compiler.source></properties>\
             <build><plugins><plugin><artifactId>gerador-maven-plugin</artifactId><executions><execution>\
             <phase>generate-sources</phase><goals><goal>generate</goal></goals></execution></executions>\
             </plugin></plugins></build></project>",
        );
        write(
            root,
            "java/pom.xml",
            "<project><artifactId>regras-parent</artifactId><packaging>pom</packaging>\
             <properties><maven.compiler.source>17</maven.compiler.source><maven.compiler.target>17</maven.compiler.target></properties>\
             <modules><module>server</module><module>impl</module></modules></project>",
        );
        write(
            root,
            "java/grand-parent/pom.xml",
            "<project><artifactId>regras-grand-parent</artifactId><packaging>pom</packaging><modules><module>..</module></modules>\
             <build><pluginManagement><plugins><plugin><artifactId>maven-assembly-plugin</artifactId></plugin></plugins></pluginManagement></build></project>",
        );
        write(root, "java/server/pom.xml", "<project><parent><artifactId>regras-parent</artifactId></parent><artifactId>regras-server</artifactId></project>");
        write(root, "java/server/src/main/java/com/loja/Api.java", "package com.loja;\npublic interface Api {}\n");
        write(root, "java/server/src-gen/com/loja/Gerado.java", "class Gerado {}");
        write(
            root,
            "java/impl/pom.xml",
            "<project>\n  <artifactId>regras-impl</artifactId>\n  <packaging>jar</packaging>\n\
             <parent><groupId>x</groupId><artifactId>regras-parent</artifactId></parent>\n\
             <properties><main-class>com.loja.regras.RegrasServer</main-class>\
             <docker-dir>${project.build.directory}/docker</docker-dir></properties>\n\
             <build><plugins><plugin><artifactId>maven-assembly-plugin</artifactId><configuration>\
             <finalName>regras</finalName><outputDirectory>${docker-dir}</outputDirectory>\
             <descriptorRefs><descriptorRef>jar-with-dependencies</descriptorRef></descriptorRefs>\
             <archive><manifest><mainClass>${main-class}</mainClass></manifest></archive>\
             </configuration></plugin></plugins></build></project>",
        );
        write(root, "java/impl/src/main/java/com/loja/regras/RegrasServer.java", SERVER);
        write(root, "java/impl/src/main/java/com/loja/regras/util/Datas.java", "package com.loja.regras.util;\nclass Datas {}\n");
    }

    #[test]
    fn raiz_geradora_e_modulo_com_assembly_e_jdk_instalado() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("regras");
        generated_layout(&root);
        let jdks = dir.path().join("jdks");
        fake_jdk(&jdks.join("temurin-17"), "17.0.21");
        fake_jdk(&jdks.join("temurin-21"), "21.0.5");
        let current = dir.path().join("sistema");
        fake_jdk(&current, "25.0.1");
        let ctx = SuggestContext::with_jdks(JdkLocations { dirs: vec![jdks.clone()], java_home: Some(current), path: None });
        let list = suggestions_with(&root, &ctx);
        assert_eq!(list.len(), 1, "{list:#?}");
        let s = &list[0];
        assert_eq!((s.profile.as_str(), s.source.as_str(), s.input.name.as_str()), ("java", "java/impl/pom.xml", "regras-impl"));
        assert_eq!(s.input.cwd, "java/impl");
        assert_eq!(
            s.input.command,
            "mvn -q package -DskipTests && \"$JAVA_HOME/bin/java\" -jar \"$(ls -t target/docker/*-jar-with-dependencies.jar | head -n 1)\""
        );
        let home = jdks.join("temurin-17").display().to_string();
        assert_eq!(s.input.env, [("JAVA_HOME".to_owned(), home)].into());
        assert_eq!(
            s.input.prepare,
            Some(ServicePrepare { command: "mvn -q generate-sources".into(), cwd: String::new(), every_start: true })
        );
        assert_eq!((s.warning.as_ref(), s.input.health_url.as_ref()), (None, None));

        // Com o wrapper na raiz, o módulo e a preparação usam o caminho dele.
        write(&root, "mvnw", "#!/bin/sh");
        let s = &suggestions_with(&root, &ctx)[0];
        assert!(s.input.command.starts_with("../../mvnw -q package -DskipTests && "), "{}", s.input.command);
        assert_eq!(s.input.prepare.as_ref().unwrap().command, "./mvnw -q generate-sources");
    }

    #[test]
    fn jdk_do_ambiente_da_versao_pedida_dispensa_java_home_e_sem_jdk_avisa() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("regras");
        generated_layout(&root);
        let current = dir.path().join("jdk17");
        fake_jdk(&current, "17.0.2");
        let ctx = SuggestContext::with_jdks(JdkLocations { java_home: Some(current), ..Default::default() });
        let s = &suggestions_with(&root, &ctx)[0];
        assert!(s.input.env.is_empty());
        assert!(s.input.command.contains("&& java -jar"), "{}", s.input.command);
        assert_eq!(s.warning, None);

        // Nenhum JDK 17: a sugestão sai, mas avisa (e diz qual o ambiente tem).
        let other = dir.path().join("jdk21");
        fake_jdk(&other, "21.0.1");
        let ctx = SuggestContext::with_jdks(JdkLocations { java_home: Some(other), ..Default::default() });
        let s = &suggestions_with(&root, &ctx)[0];
        assert_eq!(s.warning, Some(SuggestionWarning::JdkMissing { required: 17, found: Some(21) }));
        assert!(s.input.env.is_empty());
        let s = &suggestions_with(&root, &no_jdk())[0];
        assert_eq!(s.warning, Some(SuggestionWarning::JdkMissing { required: 17, found: None }));
    }

    #[test]
    fn sem_assembly_usa_o_classpath_do_maven_e_versao_herdada_do_pai() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "pom.xml", "<project><artifactId>pai</artifactId><packaging>pom</packaging><properties><java.version>11</java.version>\
            <maven.compiler.release>${java.version}</maven.compiler.release></properties></project>");
        // `relativePath` explícito; o pai precisa ter o mesmo `artifactId`.
        write(root, "app/pom.xml", "<project><parent><artifactId>pai</artifactId><relativePath>../pom.xml</relativePath></parent><artifactId>app</artifactId></project>");
        write(root, "app/src/main/java/com/x/Ferramenta.java", "package com.x;\nclass Ferramenta { static public void main(String... a) {} }\n");
        let jdks = dir.path().join("jdks");
        fake_jdk(&jdks.join("jdk-11"), "11.0.20");
        let ctx = SuggestContext::with_jdks(JdkLocations { dirs: vec![jdks.clone()], ..Default::default() });
        let list = suggestions_with(root, &ctx);
        assert_eq!(list.len(), 1, "{list:#?}");
        assert_eq!(
            list[0].input.command,
            "mvn -q compile dependency:build-classpath -Dmdep.outputFile=target/av-classpath.txt -Dmdep.includeScope=runtime \
             && \"$JAVA_HOME/bin/java\" -cp \"target/classes:$(cat target/av-classpath.txt)\" com.x.Ferramenta"
        );
        assert_eq!(list[0].input.env["JAVA_HOME"], jdks.join("jdk-11").display().to_string());
        assert_eq!(list[0].input.prepare, None);

        // Pai com outro `artifactId` não é o pai: a versão não vem dele (e sem versão não há JDK a escolher).
        write(root, "app/pom.xml", "<project><parent><artifactId>outro</artifactId></parent><artifactId>app</artifactId></project>");
        let list = suggestions_with(root, &ctx);
        assert!(list[0].input.env.is_empty() && list[0].warning.is_none());
    }

    #[test]
    fn duas_classes_main_preferem_o_nome_e_empate_vira_duas_sugestoes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "pom.xml", "<project><artifactId>loja</artifactId></project>");
        let main = |pkg: &str, class: &str| format!("package {pkg};\npublic class {class} {{\n  public static void main(String[] args) {{}}\n}}\n");
        write(root, "src/main/java/com/x/Ferramenta.java", &main("com.x", "Ferramenta"));
        write(root, "src/main/java/com/x/LojaApplication.java", &main("com.x", "LojaApplication"));
        write(root, "src/main/java/com/x/AdminServer.java", &main("com.x", "AdminServer"));
        // Nome com `$` (o shell expandiria) não vira sugestão.
        write(root, "src/main/java/com/x/Mal$Main.java", &main("com.x", "Mal$Main"));
        let names: Vec<(String, String)> = suggestions_with(root, &no_jdk())
            .into_iter()
            .map(|s| (s.input.name, s.input.command.rsplit(' ').next().unwrap().to_owned()))
            .collect();
        assert_eq!(
            names,
            [("loja (AdminServer)".into(), "com.x.AdminServer".into()), ("loja (LojaApplication)".into(), "com.x.LojaApplication".into())]
        );

        // Quem chama `SpringApplication.run` ganha sozinho.
        write(
            root,
            "src/main/java/com/x/LojaApplication.java",
            "package com.x;\nclass LojaApplication { public static void main(String[] a) { SpringApplication.run(LojaApplication.class, a); } }",
        );
        let list = suggestions_with(root, &no_jdk());
        assert_eq!(list.len(), 1);
        assert!(list[0].input.command.ends_with(" com.x.LojaApplication"));
        assert_eq!(list[0].input.name, "loja");
    }

    #[test]
    fn spring_boot_continua_com_uma_sugestao_so() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "pom.xml",
            "<project><artifactId>pedidos</artifactId><properties><java.version>17</java.version></properties>\
             <build><plugins><plugin><artifactId>spring-boot-maven-plugin</artifactId></plugin></plugins></build></project>",
        );
        write(
            root,
            "src/main/java/com/x/PedidosApplication.java",
            "package com.x;\npublic class PedidosApplication { public static void main(String[] a) { SpringApplication.run(PedidosApplication.class, a); } }",
        );
        let list = suggestions_with(root, &no_jdk());
        assert_eq!(list.len(), 1, "{list:#?}");
        assert_eq!((list[0].profile.as_str(), list[0].input.command.as_str()), ("java-spring", "mvn spring-boot:run"));
    }

    #[test]
    fn biblioteca_sem_main_e_pom_de_agregacao_nao_sugerem() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "pom.xml", "<project><artifactId>agregador</artifactId><packaging>pom</packaging></project>");
        write(root, "src/main/java/com/x/Main.java", "package com.x;\nclass Main { public static void main(String[] a) {} }");
        write(root, "lib/pom.xml", "<project><artifactId>lib</artifactId></project>");
        write(root, "lib/src/main/java/com/x/Util.java", "package com.x;\nclass Util { void main() {} }");
        write(root, "web/pom.xml", "<project><artifactId>web</artifactId><packaging>war</packaging></project>");
        write(root, "web/src/main/java/com/x/WebMain.java", "package com.x;\nclass WebMain { public static void main(String[] a) {} }");
        assert!(suggestions_with(root, &no_jdk()).is_empty());
    }

    #[test]
    fn saida_do_assembly_que_nao_resolve_procura_o_jar_na_hora() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "pom.xml",
            "<project><artifactId>srv</artifactId><build><plugins><plugin><artifactId>maven-assembly-plugin</artifactId>\
             <configuration><outputDirectory>${env.FORA}/x</outputDirectory><descriptorRefs><descriptorRef>jar-with-dependencies\
             </descriptorRef></descriptorRefs><archive><manifest><mainClass>a.Server</mainClass></manifest></archive>\
             </configuration></plugin></plugins></build></project>",
        );
        write(root, "src/main/java/a/Server.java", "package a;\nclass Server { public static void main(String[] a) {} }");
        let list = suggestions_with(root, &no_jdk());
        assert_eq!(
            list[0].input.command,
            "mvn -q package -DskipTests && java -jar \"$(ls -t target/*-jar-with-dependencies.jar target/*/*-jar-with-dependencies.jar 2>/dev/null | head -n 1)\""
        );
        assert_eq!(normalize("a/b", "../../pom.xml").as_deref(), Some("pom.xml"));
        assert_eq!(normalize("a", "../../pom.xml"), None);
    }

    /// Confere a detecção num projeto real, só lendo: `AV_REAL_PROJECT=/caminho cargo test -p av-core
    /// projeto_real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn projeto_real() {
        let Some(root) = std::env::var_os("AV_REAL_PROJECT") else { return };
        let list = crate::service_profiles::suggestions(Path::new(&root));
        println!("{}", serde_json::to_string_pretty(&list).unwrap());
    }
}
