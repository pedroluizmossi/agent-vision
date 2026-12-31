//! Pesquisar e substituir texto nos arquivos de um projeto (ADR 0097).
//!
//! - **Quais arquivos:** os do `@arquivo` (`git::file_index`), ou seja, sem os que o git ignora. É por isso que um `.env`
//!   ignorado não aparece aqui, nem para quem tem o escopo.
//! - **O `.gitignore` não muda por aqui:** quem troca texto não escolhe o que a pesquisa alcança.
//! - **Linha a linha.** Uma ocorrência nunca passa de uma linha, e `^` e `$` são o começo e o fim dela.
//! - **Cada ocorrência tem um número** dentro do arquivo, na ordem. Quem substitui devolve a revisão e os números que viu:
//!   se o arquivo mudou, nada é trocado nele.
//! - **Tetos:** o texto da resposta precisa caber numa linha do protocolo de plugins (1 MiB). Ao chegar num teto a resposta
//!   vem com `truncated`.
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use regex::{Captures, Regex, RegexBuilder};
use regex_syntax::hir::Look;

use super::*;

/// Acima disto o arquivo não é pesquisado.
const MAX_FILE: usize = 1024 * 1024;
const MAX_MATCHES: usize = 2000;
/// Soma aproximada da resposta depois de escapada duas vezes: uma aqui e outra na resposta do plugin.
const MAX_REPLY: usize = 700 * 1024;
const MAX_QUERY: usize = 2000;
const MAX_TIME: Duration = Duration::from_secs(15);
/// Quantos caracteres da linha acompanham a ocorrência.
const BEFORE: usize = 30;
const HIT: usize = 200;
const AFTER: usize = 120;
/// Quanto do texto novo é montado para a prévia: o bastante para `HIT` caracteres de qualquer tamanho.
const PREVIEW: usize = (HIT + 1) * 4;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    text: String,
    #[serde(default)]
    regex: bool,
    #[serde(default)]
    match_case: bool,
    #[serde(default)]
    whole_word: bool,
    /// Padrões separados por vírgula, como no VS Code: `src`, `*.ts`, `./docs/**`.
    #[serde(default)]
    include: String,
    #[serde(default)]
    exclude: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Replacement {
    text: String,
    #[serde(default)]
    preserve_case: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SearchBody {
    search: Search,
    /// Com ela, cada ocorrência traz também o texto que entraria no lugar.
    replacement: Option<Replacement>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReplaceBody {
    search: Search,
    replacement: Replacement,
    files: Vec<Target>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    path: String,
    revision: String,
    /// Os números das ocorrências a trocar.
    matches: BTreeSet<usize>,
}

#[derive(Debug, Serialize)]
struct Match {
    line: usize,
    before: String,
    hit: String,
    after: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    replaced: Option<String>,
}

#[derive(Debug, Serialize)]
struct Found {
    path: String,
    revision: String,
    matches: Vec<Match>,
}

#[derive(Debug, Default, Serialize)]
struct Results {
    files: Vec<Found>,
    truncated: bool,
    /// Arquivos de texto que ficaram de fora por serem grandes demais ou não serem UTF-8.
    skipped: usize,
}

#[derive(Debug, Default, Serialize)]
struct Replaced {
    files: usize,
    matches: usize,
    failed: Vec<Failure>,
}

#[derive(Debug, Serialize)]
struct Failure {
    path: String,
    error: String,
}

pub(crate) async fn project_search(
    State(state): State<AppState>, RoutePath(id): RoutePath<Uuid>, Json(body): Json<SearchBody>,
) -> Response {
    let (files, cut) = match state.manager.project_file_index(id).await {
        Ok(index) => index,
        Err(err) => return manager_error(err),
    };
    run(state, Scope::Project, id, move |root| {
        let mut results = search(root, &files, &body)?;
        results.truncated |= cut;
        Ok(results)
    }).await
}

pub(crate) async fn project_replace(
    State(state): State<AppState>, RoutePath(id): RoutePath<Uuid>, Json(body): Json<ReplaceBody>,
) -> Response {
    let files = match state.manager.project_file_index(id).await {
        Ok((files, _)) => files,
        Err(err) => return manager_error(err),
    };
    run(state, Scope::Project, id, move |root| replace(root, &files.into_iter().collect(), &body)).await
}

fn search(root: &Path, files: &[String], body: &SearchBody) -> Result<Results, FileError> {
    let find = pattern(&body.search)?;
    let whole = Whole::new(&find, !body.search.match_case);
    let filter = Filter::new(&body.search)?;
    let with = body.replacement.as_ref().map(|r| Substitute::new(r, &find, body.search.regex)).transpose()?;
    let files: Vec<&String> = files.iter().filter(|path| filter.accepts(path)).collect();
    let started = Instant::now();
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let mut results = Results::default();
    let (mut matches, mut size) = (0, 0);
    // Em lotes, para parar cedo quando a resposta enche, e na ordem dos caminhos.
    for batch in files.chunks(workers * 64) {
        if started.elapsed() > MAX_TIME {
            results.truncated = true;
            break;
        }
        let scanned: Vec<Scan> = std::thread::scope(|scope| {
            let (find, whole, with) = (&find, whole.as_ref(), with.as_ref());
            let parts: Vec<_> = batch.chunks(64)
                .map(|part| scope.spawn(move || {
                    // Uma cópia por thread: a memória de trabalho da expressão é disputada quando várias usam a mesma.
                    let (find, whole) = (find.clone(), whole.cloned());
                    let mut folder = Folder::default();
                    part.iter().map(|path| scan(root, path, &mut folder, &find, whole.as_ref(), with)).collect::<Vec<_>>()
                }))
                .collect();
            parts.into_iter().flat_map(|part| part.join().unwrap_or_default()).collect()
        });
        for scan in scanned {
            let mut found = match scan {
                Scan::Nothing => continue,
                Scan::Skipped => {
                    results.skipped += 1;
                    continue;
                }
                Scan::Found(found) => found,
            };
            size += escaped(&found.path) + found.revision.len() + 60;
            let room = found.matches.iter().take_while(|m| {
                matches += 1;
                size += [&m.before, &m.hit, &m.after].into_iter().chain(&m.replaced).map(|t| escaped(t)).sum::<usize>() + 80;
                matches <= MAX_MATCHES && size <= MAX_REPLY
            }).count();
            let full = room < found.matches.len();
            found.matches.truncate(room);
            if room > 0 {
                results.files.push(found);
            }
            if full {
                results.truncated = true;
                return Ok(results);
            }
        }
    }
    Ok(results)
}

/// O tamanho do texto como JSON dentro de JSON.
fn escaped(text: &str) -> usize {
    text.chars().map(|c| match c {
        '"' | '\\' => 4,
        c if c.is_control() => 7,
        c => c.len_utf8(),
    }).sum()
}

#[derive(Debug)]
enum Scan {
    Nothing,
    Skipped,
    Found(Found),
}

/// A última pasta aberta: os caminhos vêm em ordem, e os vizinhos quase sempre estão na mesma.
#[derive(Default)]
struct Folder<'a>(Option<(&'a str, Dir)>);

impl<'a> Folder<'a> {
    fn of(&mut self, root: &Path, path: &'a str) -> Result<(&Dir, &'a OsStr), FileError> {
        let (folder, name) = split(path)?;
        if self.0.as_ref().is_none_or(|(open, _)| *open != folder) {
            self.0 = Some((folder, directory(root, folder)?));
        }
        let (_, dir) = self.0.as_ref().expect("aberta acima");
        Ok((dir, name))
    }
}

fn scan<'a>(root: &Path, path: &'a str, folder: &mut Folder<'a>, find: &Regex, whole: Option<&Whole>, with: Option<&Substitute>) -> Scan {
    // Link, pasta de submódulo, arquivo que sumiu ou que está sendo gravado agora: fica de fora.
    let Ok((dir, name)) = folder.of(root, path) else { return Scan::Nothing };
    let Ok((bytes, revision)) = read_once(dir, name, MAX_FILE) else { return Scan::Nothing };
    if bytes.contains(&0) {
        return Scan::Nothing;
    }
    if bytes.len() > MAX_FILE {
        return Scan::Skipped;
    }
    let Ok(text) = String::from_utf8(bytes) else { return Scan::Skipped };
    if whole.is_some_and(|whole| whole.discards(&text)) {
        return Scan::Nothing;
    }
    let mut matches = Vec::new();
    each(find, &text, |number, line, content, _, caps| {
        let hit = caps.get_match();
        matches.push(Match {
            line,
            before: tail(content[..hit.start()].trim_start(), BEFORE),
            hit: head(hit.as_str(), HIT),
            after: head(&content[hit.end()..], AFTER),
            replaced: with.map(|with| head(&with.text(caps, PREVIEW), HIT)),
        });
        // Uma a mais que o teto, para `search` perceber que cortou.
        number < MAX_MATCHES
    });
    // A revisão só importa para quem vai aparecer: é com ela que se substitui.
    if matches.is_empty() || current_revision(dir, name).ok().as_ref() != Some(&revision) {
        Scan::Nothing
    } else {
        Scan::Found(Found { path: path.to_owned(), revision, matches })
    }
}

/// A expressão para olhar o arquivo inteiro de uma vez, o que descarta quase todos sem separar as linhas. Pode deixar passar um
/// arquivo sem ocorrência (`\s` atravessa a quebra de linha), mas nunca descarta um que tenha.
#[derive(Clone)]
struct Whole {
    find: Regex,
    /// Tem `$`, que no arquivo inteiro só vale antes do `\n`: com um `\r` no texto, o fim da linha seria outro.
    ends: bool,
}

impl Whole {
    /// `None` quando o arquivo inteiro daria outra resposta: `\A` e `\z` valem por linha na pesquisa.
    fn new(find: &Regex, ignore_case: bool) -> Option<Self> {
        let hir = regex_syntax::ParserBuilder::new().multi_line(true).build().parse(find.as_str()).ok()?;
        let looks = hir.properties().look_set();
        if !looks.contains_anchor() {
            return Some(Self { find: find.clone(), ends: false });
        }
        if [Look::Start, Look::End, Look::StartCRLF, Look::EndCRLF].into_iter().any(|look| looks.contains(look)) {
            return None;
        }
        let find = RegexBuilder::new(find.as_str()).case_insensitive(ignore_case).multi_line(true).build().ok()?;
        Some(Self { find, ends: looks.contains(Look::EndLF) })
    }

    fn discards(&self, text: &str) -> bool {
        !(self.ends && text.contains('\r')) && !self.find.is_match(text)
    }
}

/// Chama `visit(número, linha, texto da linha, onde a linha começa, ocorrência)` até ele devolver `false`. Ocorrência vazia
/// (`x*`, por exemplo) não conta: não há o que mostrar nem o que trocar.
fn each(find: &Regex, text: &str, mut visit: impl FnMut(usize, usize, &str, usize, &Captures) -> bool) {
    let (mut number, mut start) = (0, 0);
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let content = line.strip_suffix('\n').map_or(line, |l| l.strip_suffix('\r').unwrap_or(l));
        // Separar os grupos custa bem mais que só dizer se há ocorrência, e quase nenhuma linha tem.
        if !find.is_match(content) {
            start += line.len();
            continue;
        }
        for caps in find.captures_iter(content).filter(|c| !c.get_match().is_empty()) {
            if !visit(number, index + 1, content, start, &caps) {
                return;
            }
            number += 1;
        }
        start += line.len();
    }
}

fn head(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_owned(),
    }
}

fn tail(text: &str, max: usize) -> String {
    match text.char_indices().rev().nth(max) {
        Some((cut, c)) => format!("…{}", &text[cut + c.len_utf8()..]),
        None => text.to_owned(),
    }
}

fn replace(root: &Path, known: &BTreeSet<String>, body: &ReplaceBody) -> Result<Replaced, FileError> {
    let find = pattern(&body.search)?;
    let with = Substitute::new(&body.replacement, &find, body.search.regex)?;
    let mut done = Replaced::default();
    for target in &body.files {
        // Um arquivo que não dá para trocar não impede os outros: a resposta diz quais ficaram.
        let result = if !known.contains(&target.path) {
            Err(FileError::Path)
        } else if rules(&target.path) {
            Err(FileError::Search("o `.gitignore` só muda no editor: ele decide o que a pesquisa alcança".into()))
        } else {
            replace_in(root, target, &find, &with)
        };
        match result {
            Ok(0) => {}
            Ok(count) => {
                done.files += 1;
                done.matches += count;
            }
            Err(err) => done.failed.push(Failure { path: target.path.clone(), error: err.to_string() }),
        }
    }
    Ok(done)
}

/// O arquivo que diz o que a pesquisa não vê. Trocá-lo por aqui abriria um `.env` ignorado a quem só tem estes escopos.
fn rules(path: &str) -> bool {
    path.rsplit('/').next().is_some_and(|name| name.eq_ignore_ascii_case(".gitignore"))
}

fn replace_in(root: &Path, target: &Target, find: &Regex, with: &Substitute) -> Result<usize, FileError> {
    let (dir, name) = parent(root, &target.path)?;
    let (bytes, revision) = read_bytes(&dir, name, MAX_FILE)?;
    if revision != target.revision {
        return Err(FileError::Conflict);
    }
    let text = String::from_utf8(bytes).ok().filter(|t| t.len() <= MAX_FILE).ok_or(FileError::Text)?;
    let mut out = String::with_capacity(text.len());
    let (mut copied, mut count) = (0, 0);
    each(find, &text, |number, _, _, start, caps| {
        if target.matches.contains(&number) {
            let hit = caps.get_match();
            out.push_str(&text[copied..start + hit.start()]);
            out.push_str(&with.text(caps, MAX_FILE));
            copied = start + hit.end();
            count += 1;
        }
        out.len() <= MAX_FILE
    });
    out.push_str(&text[copied..]);
    // Um `$0` repetido multiplica o arquivo: acima do teto a pesquisa nem o acharia de novo.
    if out.len() > MAX_FILE {
        return Err(FileError::Search("o arquivo passaria de 1 MiB".into()));
    }
    if out != text {
        write_bytes(&dir, name, out.as_bytes(), &revision)?;
    }
    Ok(count)
}

/// O texto que entra no lugar de uma ocorrência.
struct Substitute {
    parts: Vec<Part>,
    preserve_case: bool,
}

#[derive(Debug, PartialEq)]
enum Part {
    Text(String),
    Group(usize),
}

impl Substitute {
    fn new(from: &Replacement, find: &Regex, regex: bool) -> Result<Self, FileError> {
        if from.text.len() > MAX_QUERY {
            return Err(FileError::Search("o texto novo é longo demais".into()));
        }
        let parts = if regex { template(&from.text, find.captures_len()) } else { vec![Part::Text(from.text.clone())] };
        Ok(Self { parts, preserve_case: from.preserve_case })
    }

    /// Para de montar ao passar de `max` bytes: um grupo grande repetido muitas vezes não cabe na memória.
    fn text(&self, caps: &Captures, max: usize) -> String {
        let mut out = String::new();
        for part in &self.parts {
            out.push_str(match part {
                Part::Text(text) => text,
                Part::Group(group) => caps.get(*group).map_or("", |m| m.as_str()),
            });
            if out.len() > max {
                break;
            }
        }
        if self.preserve_case { like(&caps[0], &out) } else { out }
    }
}

/// Do jeito do VS Code: `$1`, `$&` e `$0` (a ocorrência inteira), `$$`, `\n` e `\t`. `$10` é o grupo 10 se a expressão tiver tantos;
/// senão, o grupo 1 seguido de `0`. Um grupo que não existe fica como foi escrito. `groups` conta a ocorrência inteira.
fn template(text: &str, groups: usize) -> Vec<Part> {
    let mut parts = vec![];
    let mut plain = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let group = match (c, chars.peek().copied()) {
            ('$', Some('$')) => {
                chars.next();
                plain.push('$');
                continue;
            }
            ('$', Some('&' | '0')) => {
                chars.next();
                0
            }
            ('$', Some(d)) if d.is_ascii_digit() => {
                chars.next();
                let first = d as usize - '0' as usize;
                let both = chars.peek().and_then(|d| d.to_digit(10)).map(|d| first * 10 + d as usize);
                match both.filter(|group| *group < groups) {
                    Some(group) => {
                        chars.next();
                        group
                    }
                    None if first < groups => first,
                    None => {
                        plain.extend(['$', d]);
                        continue;
                    }
                }
            }
            ('\\', Some(e @ ('n' | 't' | '\\'))) => {
                chars.next();
                plain.push(match e { 'n' => '\n', 't' => '\t', _ => '\\' });
                continue;
            }
            _ => {
                plain.push(c);
                continue;
            }
        };
        if !plain.is_empty() {
            parts.push(Part::Text(std::mem::take(&mut plain)));
        }
        parts.push(Part::Group(group));
    }
    if !plain.is_empty() {
        parts.push(Part::Text(plain));
    }
    parts
}

/// "Preservar maiúsculas" do VS Code: o texto novo copia o jeito do encontrado (`FOO`, `foo`, `Foo` ou `fooBar`).
fn like(found: &str, new: &str) -> String {
    let (upper, lower) = (found.to_uppercase(), found.to_lowercase());
    if upper == lower {
        return new.to_owned();
    }
    if found == upper {
        return new.to_uppercase();
    }
    if found == lower {
        return new.to_lowercase();
    }
    let mut rest = new.chars();
    match (found.chars().next(), rest.next()) {
        (Some(model), Some(first)) if model.is_uppercase() => first.to_uppercase().chain(rest).collect(),
        (Some(model), Some(first)) if model.is_lowercase() => first.to_lowercase().chain(rest).collect(),
        _ => new.to_owned(),
    }
}

fn pattern(search: &Search) -> Result<Regex, FileError> {
    if search.text.is_empty() || search.text.len() > MAX_QUERY {
        return Err(FileError::Search("escreva o que pesquisar, em até 2.000 caracteres".into()));
    }
    let mut source = if search.regex { format!("(?:{})", search.text) } else { regex::escape(&search.text) };
    if search.whole_word {
        // Num texto que começa ou acaba em símbolo, o limite de palavra ali nunca bateria (`foo(`).
        let word = |c: Option<char>| search.regex || c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        let (first, last) = (word(search.text.chars().next()), word(search.text.chars().last()));
        source = format!("{}{source}{}", if first { r"\b" } else { "" }, if last { r"\b" } else { "" });
    }
    RegexBuilder::new(&source).case_insensitive(!search.match_case).build().map_err(|err| {
        let text = err.to_string();
        let reason = text.lines().last().unwrap_or_default().trim_start_matches("error: ");
        FileError::Search(format!("expressão regular inválida: {reason}"))
    })
}

struct Filter {
    include: Option<Regex>,
    exclude: Option<Regex>,
}

impl Filter {
    fn new(search: &Search) -> Result<Self, FileError> {
        Ok(Self { include: globs(&search.include)?, exclude: globs(&search.exclude)? })
    }

    fn accepts(&self, path: &str) -> bool {
        self.include.as_ref().is_none_or(|r| r.is_match(path)) && !self.exclude.as_ref().is_some_and(|r| r.is_match(path))
    }
}

/// Os padrões de "incluir" e "excluir" numa expressão só. Como no VS Code, `src` vale para a pasta em qualquer nível e tudo o
/// que há nela, `*.ts` para qualquer pasta, e `./src` só para a da raiz. Vazio: nenhum filtro.
fn globs(list: &str) -> Result<Option<Regex>, FileError> {
    if list.len() > MAX_QUERY {
        return Err(FileError::Search("a lista de arquivos é longa demais".into()));
    }
    let mut depth = 0;
    let parts = list.split(|c| {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        c == ',' && depth <= 0
    });
    let sources: Vec<String> = parts.map(|p| p.trim().trim_end_matches('/')).filter(|p| !p.is_empty()).map(|part| {
        let (anywhere, part) = part.strip_prefix("./").map_or(("(?:.*/)?", part), |rest| ("", rest));
        format!("{anywhere}{}(?:/.*)?", glob(part))
    }).collect();
    if sources.is_empty() {
        return Ok(None);
    }
    RegexBuilder::new(&format!("^(?:{})$", sources.join("|"))).case_insensitive(cfg!(windows)).build().map(Some)
        .map_err(|_| FileError::Search(format!("padrão de arquivos inválido: {list}")))
}

fn glob(pattern: &str) -> String {
    let pattern = if cfg!(windows) { pattern.replace('\\', "/") } else { pattern.to_owned() };
    let mut out = String::new();
    let mut rest = pattern.trim_start_matches('/');
    let mut braces = 0;
    while let Some(c) = rest.chars().next() {
        let (piece, used) = match c {
            _ if rest.starts_with("**/") => ("(?:.*/)?".to_owned(), 3),
            _ if rest.starts_with("**") => (".*".to_owned(), 2),
            '*' => ("[^/]*".to_owned(), 1),
            '?' => ("[^/]".to_owned(), 1),
            '{' => {
                braces += 1;
                ("(?:".to_owned(), 1)
            }
            '}' if braces > 0 => {
                braces -= 1;
                (")".to_owned(), 1)
            }
            ',' if braces > 0 => ("|".to_owned(), 1),
            c => (regex::escape(c.encode_utf8(&mut [0; 4])), c.len_utf8()),
        };
        out.push_str(&piece);
        rest = &rest[used..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(text: &str) -> Search {
        Search { text: text.into(), regex: false, match_case: false, whole_word: false, include: String::new(), exclude: String::new() }
    }

    fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, Vec<String>) {
        let root = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        (root, files.iter().map(|(path, _)| path.to_string()).collect())
    }

    fn lines(root: &Path, files: &[String], search: Search) -> Vec<(String, usize)> {
        let found = search_all(root, files, search, None);
        found.files.into_iter().flat_map(|f| f.matches.into_iter().map(move |m| (f.path.clone(), m.line))).collect()
    }

    fn search_all(root: &Path, files: &[String], text: Search, replacement: Option<Replacement>) -> Results {
        search(root, files, &SearchBody { search: text, replacement }).unwrap()
    }

    #[test]
    fn acha_por_texto_palavra_maiusculas_e_expressao() {
        let (root, files) = project(&[("a.txt", "Foo bar\r\nfoobar FOO\n"), ("b.txt", "nada\na.c abc")]);
        let at = |search: Search| lines(root.path(), &files, search);
        assert_eq!(at(query("foo")).len(), 3);
        assert_eq!(at(Search { match_case: true, ..query("Foo") }), [("a.txt".into(), 1)]);
        assert_eq!(at(Search { whole_word: true, ..query("foo") }).len(), 2);
        assert_eq!(at(query("a.c")).len(), 1);
        assert_eq!(at(Search { regex: true, ..query("a.c") }).len(), 2);
        // O fim da linha vem antes do `\r`, e ocorrência vazia não conta.
        assert_eq!(at(Search { regex: true, ..query("bar$") }), [("a.txt".into(), 1)]);
        assert!(at(Search { regex: true, ..query("z*") }).is_empty());
        for bad in [Search { regex: true, ..query("(") }, query("")] {
            assert!(matches!(search(root.path(), &files, &SearchBody { search: bad, replacement: None }), Err(FileError::Search(_))));
        }
    }

    /// Descartar o arquivo inteiro não pode perder o que a busca linha a linha acha.
    #[test]
    fn olhar_o_arquivo_inteiro_nao_perde_ocorrencia() {
        let texts = ["foo\nbar\n", "foo\r\nbar\r\n", "a foo\n\nfoo b", "x\rfoo\ny\r", "Foo", "um\n  foo \n", "ação\r\nfoo.", "\n", ""];
        let patterns = [
            "foo", "^foo", "foo$", "^foo$", "^$", r"\Afoo", r"foo\z", r"\Afoo\z", r"\bfoo\b", r"^\s*foo\s*$", "(?-m)^foo$", "(?m)^foo$", "(?mR)^foo$",
            "(?R)foo.", "(?s)x.foo", "x.foo", "foo[^x]*b", r"foo\W+bar", "^(foo|bar)$", "(?-i)foo", r"(?-u:\b)foo", r"o\b{end}", "y.$", ".$",
        ];
        for find in patterns {
            for match_case in [false, true] {
                let search = Search { regex: true, match_case, ..query(find) };
                let find = pattern(&search).unwrap();
                let whole = Whole::new(&find, !match_case);
                for text in texts {
                    let mut hits = 0;
                    each(&find, text, |_, _, _, _, _| {
                        hits += 1;
                        true
                    });
                    assert!(hits == 0 || !whole.as_ref().is_some_and(|w| w.discards(text)), "{find} em {text:?}");
                }
            }
        }
        let discards = |find: &str, text: &str| Whole::new(&pattern(&Search { regex: true, ..query(find) }).unwrap(), true).is_some_and(|w| w.discards(text));
        // E descarta de fato, também com `^` e `$`.
        assert!(discards("zz", "foo") && discards("^bar", "a bar\n") && discards("foo$", "foo b\n") && !discards(r"\Abar", "foo"));
    }

    #[test]
    fn filtra_pelos_padroes_de_arquivos_do_vscode() {
        let accepts = |include: &str, exclude: &str, path: &str| {
            Filter::new(&Search { include: include.into(), exclude: exclude.into(), ..query("x") }).unwrap().accepts(path)
        };
        assert!(accepts("", "", "a/b.ts"));
        assert!(accepts("*.ts", "", "a/b.ts") && !accepts("*.ts", "", "a/b.tsx"));
        assert!(accepts("src", "", "app/src/x/y.rs") && !accepts("./src", "", "app/src/x.rs") && accepts("./src/", "", "src/x.rs"));
        assert!(accepts("*.{ts,tsx}, docs", "", "a.tsx") && accepts("*.{ts,tsx}, docs", "", "docs/a.md"));
        assert!(accepts("app/**/test", "", "app/a/b/test/x") && accepts("app/**/test", "", "app/test"));
        assert!(!accepts("", "node_modules, *.lock", "Cargo.lock") && !accepts("", "node_modules", "a/node_modules/b.js"));
        assert!(matches!(globs("{a"), Err(FileError::Search(_))));
    }

    #[test]
    fn mostra_o_trecho_em_volta_e_corta_a_linha_longa() {
        let long = format!("  {}ação{}", "á".repeat(50), "b".repeat(500));
        let (root, files) = project(&[("a.txt", &long)]);
        let found = search_all(root.path(), &files, query("AÇÃO"), Some(Replacement { text: "novo".into(), preserve_case: false }));
        let m = &found.files[0].matches[0];
        assert_eq!((m.before.chars().count(), m.hit.as_str(), m.after.chars().count()), (BEFORE + 1, "ação", AFTER + 1));
        assert_eq!(m.replaced.as_deref(), Some("novo"));
    }

    #[test]
    fn para_no_teto_e_conta_os_arquivos_que_nao_leu() {
        let (root, mut files) = project(&[("a.txt", &"x\n".repeat(MAX_MATCHES + 5)), ("b.txt", "x"), ("grande.txt", &"y".repeat(MAX_FILE + 1))]);
        std::fs::write(root.path().join("latin1.txt"), b"caf\xe9 x").unwrap();
        std::fs::write(root.path().join("binario"), b"x\0").unwrap();
        files.extend(["latin1.txt".into(), "binario".into(), "sumiu".into()]);
        let all = search_all(root.path(), &files, query("x"), None);
        assert!(all.truncated);
        assert_eq!((all.files.len(), all.files[0].matches.len()), (1, MAX_MATCHES));
        let rest = search_all(root.path(), &files[1..], query("x"), None);
        assert_eq!((rest.files.len(), rest.skipped, rest.truncated), (1, 2, false));
        // Linhas cheias de aspas: o teto vale para o tamanho já escapado.
        let (root, files) = project(&[("a.txt", &format!("{}x{}\n", "\"".repeat(100), "\"".repeat(200)).repeat(1900))]);
        let quoted = search_all(root.path(), &files, query("x"), None);
        assert!(quoted.truncated);
        let twice = serde_json::to_string(&serde_json::to_string(&quoted).unwrap()).unwrap();
        assert!(twice.len() < 1024 * 1024, "{}", twice.len());
    }

    #[test]
    fn substitui_so_as_ocorrencias_pedidas_e_recusa_o_arquivo_que_mudou() {
        let (root, files) = project(&[("a.txt", "um dois um\r\num\r\n"), ("b.txt", "um"), ("ignorado", "um")]);
        let read = |path: &str| std::fs::read_to_string(root.path().join(path)).unwrap();
        let found = search_all(root.path(), &files, query("um"), None);
        let target = |index: usize, matches: &[usize]| Target {
            path: found.files[index].path.clone(), revision: found.files[index].revision.clone(), matches: matches.iter().copied().collect(),
        };
        std::fs::write(root.path().join("b.txt"), "um mudou").unwrap();
        let body = ReplaceBody {
            search: query("um"),
            replacement: Replacement { text: "$1".into(), preserve_case: false },
            files: vec![target(0, &[1, 2]), target(1, &[0]), target(2, &[0])],
        };
        let done = replace(root.path(), &files[..2].iter().cloned().collect(), &body).unwrap();
        assert_eq!((done.files, done.matches), (1, 2));
        // Sem expressão regular, `$1` é texto. As quebras de linha ficam como eram.
        assert_eq!(read("a.txt"), "um dois $1\r\n$1\r\n");
        assert_eq!((read("b.txt"), read("ignorado")), ("um mudou".into(), "um".into()));
        assert_eq!(done.failed.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["b.txt", "ignorado"]);
    }

    #[test]
    fn monta_o_texto_novo_com_grupos_e_maiusculas() {
        let with = |find: &str, text: &str, new: &str, preserve_case: bool| {
            let find = pattern(&Search { regex: true, ..query(find) }).unwrap();
            let with = Substitute::new(&Replacement { text: new.into(), preserve_case }, &find, true).unwrap();
            with.text(&find.captures(text).unwrap(), MAX_FILE)
        };
        assert_eq!(with(r"(\w+)-(\w+)", "ab-cd", r"$2x_$1 $& $$ $ \n\\n", false), "cdx_ab ab-cd $ $ \n\\n");
        for (found, new) in [("FOO", "BAR BAZ"), ("foo", "bar baz"), ("Foo", "Bar baz"), ("fOo", "bar baz")] {
            assert_eq!(with("foo", found, "bar baz", true), new);
        }
        assert_eq!(with(r"\d+", "12", "Bar", true), "Bar");
        // Sem o grupo 10, `$10` é o grupo 1 e um zero, como no VS Code.
        assert_eq!(with(r"(\w+): (\d+)", "width: 42", "$1: $100 $3 $0", false), "width: width00 $3 width: 42");
        assert_eq!(with(&"(.)".repeat(10), "abcdefghij", "$10$1", false), "ja");
    }

    #[test]
    fn um_grupo_repetido_nao_multiplica_a_memoria_nem_o_arquivo() {
        let (root, files) = project(&[("a.txt", &"x".repeat(100_000))]);
        let search = || Search { regex: true, ..query("x+") };
        let replacement = || Replacement { text: "$0".repeat(1000), preserve_case: false };
        let find = pattern(&search()).unwrap();
        let (with, text) = (Substitute::new(&replacement(), &find, true).unwrap(), "x".repeat(100_000));
        assert_eq!(with.text(&find.captures(&text).unwrap(), PREVIEW).len(), 100_000);

        let found = search_all(root.path(), &files, search(), Some(replacement()));
        assert_eq!(found.files[0].matches[0].replaced.as_ref().unwrap().chars().count(), HIT + 1);
        let target = Target { path: "a.txt".into(), revision: found.files[0].revision.clone(), matches: [0].into() };
        let body = ReplaceBody { search: search(), replacement: replacement(), files: vec![target] };
        let done = replace(root.path(), &files.iter().cloned().collect(), &body).unwrap();
        assert_eq!((done.matches, done.failed.len()), (0, 1));
        assert_eq!(std::fs::read_to_string(root.path().join("a.txt")).unwrap(), text);
    }
}
