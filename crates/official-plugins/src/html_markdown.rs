//! HTML de um campo do Azure DevOps (descrição, critérios, comentário) em Markdown.
//!
//! O HTML vem de outras pessoas (editor do Azure, Quill do Zendesk, e-mail colado) e o Markdown vai para a tela
//! e para o prompt dos agents, então nada dele é confiável:
//!
//! - **Texto é texto:** o que vem do texto é escapado e nunca vira sintaxe Markdown nem HTML. Só as tags
//!   conhecidas viram sintaxe; as outras somem e o texto delas fica.
//! - **Links** só http, https e mailto; **imagens** só https.
//! - **Tempo linear e sem recursão:** os containers ficam numa pilha com teto (`MAX_DEPTH`), a entrada é cortada em
//!   `MAX_INPUT` e a saída em `MAX_OUTPUT` (um endereço repetido a cada trecho não multiplica o tamanho). Tag sem fim vira texto; HTML quebrado nunca derruba.
//!
//! Três passos: `Builder` lê as tags e junta blocos (parágrafo, título, código, tabela), cada um com o caminho de
//! citações e itens de lista em que está; `code_runs` troca por um bloco de código o JSON que o editor colou como
//! um item de lista por linha; `render` escreve o Markdown.

use std::collections::HashMap;
use std::ops::Range;

/// Entrada lida, em bytes (as imagens embutidas em base64 contam, e somem).
const MAX_INPUT: usize = 1024 * 1024;
/// Markdown devolvido, em bytes (mais o último bloco cortado).
const MAX_OUTPUT: usize = 64 * 1024;
const MAX_DEPTH: usize = 10;
const MAX_INDENT: usize = 8;
const MAX_URL: usize = 4096;
const MAX_COLUMNS: usize = 20;
const MAX_ROWS: usize = 300;
/// Até onde vai a busca pelo fim de um JSON colado linha a linha.
const MAX_JSON_LINES: usize = 200;
const MAX_JSON_DEPTH: usize = 16;

/// O HTML em Markdown, com os tetos do módulo.
pub fn html_to_markdown(html: &str) -> String {
    html_to_markdown_within(html, MAX_OUTPUT)
}

/// Como `html_to_markdown`, com um teto menor. O corte é entre linhas prontas (o texto longo demais é cortado antes
/// de virar Markdown), para nunca deixar código ou cerca abertos. Passa do teto em uma linha, no máximo.
pub fn html_to_markdown_within(html: &str, max: usize) -> String {
    let (blocks, items) = Builder::default().build(clip(html, MAX_INPUT));
    render(code_runs(blocks, &items), &items, max)
}

/// Campo que já é Markdown na origem: só o teto de tamanho.
pub fn clip_markdown(text: &str) -> String {
    let text = text.trim();
    let cut = clip(text, MAX_OUTPUT);
    if cut.len() < text.len() { format!("{cut}…") } else { cut.to_owned() }
}

fn clip(text: &str, max: usize) -> &str {
    &text[..text.floor_char_boundary(max)]
}

// ------------------------------------------------------------------ o que o HTML vira

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ctx {
    Quote(usize),
    Item(usize),
}

struct Item {
    list: usize,
    level: usize,
    ordered: bool,
    start: u32,
    task: Option<bool>,
    emitted: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
}

#[derive(Clone)]
enum Run {
    /// Texto já sem entidades, o estilo e o link (índice em Builder::links, aqui já o endereço).
    Text(String, Style, Option<std::rc::Rc<str>>),
    Break,
    Image { alt: String, url: String },
}

enum Kind {
    Paragraph(Vec<Run>),
    Heading(usize, Vec<Run>),
    Code { text: String, lang: String },
    Table(Vec<Vec<Vec<Run>>>),
    Rule,
}

struct Block {
    path: Vec<Ctx>,
    kind: Kind,
}

// ------------------------------------------------------------------ leitura das tags

struct Tag<'a> {
    name: String,
    close: bool,
    /// Os atributos crus; `attr` os lê quando a tag interessa.
    attrs: &'a str,
}

enum Token<'a> {
    Text(&'a str),
    Tag(Tag<'a>),
}

struct Tokens<'a> {
    html: &'a str,
    pos: usize,
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        let bytes = self.html.as_bytes();
        while self.pos < bytes.len() {
            let rest = &bytes[self.pos..];
            if rest[0] != b'<' || !tag_starts(rest) {
                let end = (1..rest.len()).find(|&i| rest[i] == b'<' && tag_starts(&rest[i..])).unwrap_or(rest.len());
                let text = &self.html[self.pos..self.pos + end];
                self.pos += end;
                return Some(Token::Text(text));
            }
            if rest[1] == b'!' || rest[1] == b'?' {
                let end = if rest.starts_with(b"<!--") {
                    // `<!-->` e `<!--->` fecham na hora (comentário vazio, como no navegador).
                    let body = &self.html[self.pos + 4..];
                    if body.starts_with('>') {
                        Some(5)
                    } else if body.starts_with("->") {
                        Some(6)
                    } else {
                        body.find("-->").map(|i| i + 7)
                    }
                } else {
                    self.html[self.pos..].find('>').map(|i| i + 1)
                };
                self.pos += end.unwrap_or(rest.len());
                continue;
            }
            let close = rest[1] == b'/';
            let start = 1 + usize::from(close);
            let name_end = (start..rest.len())
                .find(|&i| rest[i].is_ascii_whitespace() || matches!(rest[i], b'>' | b'/'))
                .unwrap_or(rest.len());
            let Some(end) = tag_end(rest, name_end) else {
                // A tag não fecha: o resto inteiro é texto (procurar de novo a cada '<' seria quadrático).
                let text = &self.html[self.pos..];
                self.pos = bytes.len();
                return Some(Token::Text(text));
            };
            let at = self.pos;
            let name: String = self.html[at + start..at + name_end].chars().take(20).collect::<String>().to_ascii_lowercase();
            let tag = Tag { name, close, attrs: &self.html[at + name_end..at + end] };
            self.pos = at + end + 1;
            if !close && matches!(tag.name.as_str(), "script" | "style" | "title" | "textarea" | "iframe" | "noscript" | "svg" | "math" | "template" | "object") {
                self.skip_to_close(&tag.name);
                continue;
            }
            return Some(Token::Tag(tag));
        }
        None
    }
}

impl Tokens<'_> {
    /// Descarta o conteúdo até o fechamento da tag (ou até o fim, se não houver).
    fn skip_to_close(&mut self, name: &str) {
        let bytes = self.html.as_bytes();
        let mut at = self.pos;
        while at < bytes.len() {
            if bytes[at] == b'<'
                && bytes.get(at + 1) == Some(&b'/')
                && bytes.get(at + 2..at + 2 + name.len()).is_some_and(|b| b.eq_ignore_ascii_case(name.as_bytes()))
            {
                self.pos = bytes[at..].iter().position(|&b| b == b'>').map_or(bytes.len(), |i| at + i + 1);
                return;
            }
            at += 1;
        }
        self.pos = bytes.len();
    }
}

fn tag_starts(rest: &[u8]) -> bool {
    match rest.get(1) {
        Some(b'!' | b'?') => true,
        Some(b'/') => rest.get(2).is_some_and(u8::is_ascii_alphabetic),
        Some(b) => b.is_ascii_alphabetic(),
        None => false,
    }
}

/// O '>' que fecha a tag. Aspas só contam logo depois do '=', como no HTML.
fn tag_end(rest: &[u8], from: usize) -> Option<usize> {
    let mut i = from;
    let mut value = false;
    while i < rest.len() {
        match rest[i] {
            b'>' => return Some(i),
            quote @ (b'"' | b'\'') if value => {
                i = i + 1 + rest[i + 1..].iter().position(|&b| b == quote)?;
                value = false;
            }
            b'=' => value = true,
            b if b.is_ascii_whitespace() => {}
            _ => value = false,
        }
        i += 1;
    }
    None
}

/// O valor de um atributo, com ou sem aspas, sem entidades.
fn attr(attrs: &str, wanted: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() || bytes[i] == b'/' {
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'=' | b'/') {
            i += 1;
        }
        let name = start..i;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value: Range<usize> = 0..0;
        if bytes.get(i) == Some(&b'=') {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if let Some(&quote @ (b'"' | b'\'')) = bytes.get(i) {
                let end = bytes[i + 1..].iter().position(|&b| b == quote).map_or(bytes.len(), |p| i + 1 + p);
                value = i + 1..end;
                i = end + 1;
            } else {
                let end = bytes[i..].iter().position(u8::is_ascii_whitespace).map_or(bytes.len(), |p| i + p);
                value = i..end;
                i = end;
            }
        }
        if bytes[name].eq_ignore_ascii_case(wanted.as_bytes()) {
            return Some(decode(&attrs[value]));
        }
    }
    None
}

/// Troca as entidades pelos caracteres. O que não é entidade conhecida fica como veio.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        // Janela fixa: procurar o ';' no texto todo seria quadrático com muitos '&'.
        let end = tail.bytes().take(12).position(|b| b == b';');
        match end.and_then(|end| entity(&tail[..end]).map(|c| (end, c))) {
            Some((end, c)) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        let code = windows_1252(code);
        return Some(char::from_u32(code).unwrap_or('\u{fffd}'));
    }
    const NAMED: &[(&str, char)] = &[
        ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("nbsp", '\u{a0}'),
        ("ndash", '–'), ("mdash", '—'), ("hellip", '…'), ("bull", '•'), ("middot", '·'), ("rarr", '→'), ("larr", '←'),
        ("lsquo", '‘'), ("rsquo", '’'), ("ldquo", '“'), ("rdquo", '”'), ("laquo", '«'), ("raquo", '»'),
        ("deg", '°'), ("ordf", 'ª'), ("ordm", 'º'), ("sect", '§'), ("euro", '€'), ("copy", '©'), ("reg", '®'),
        ("trade", '™'), ("times", '×'), ("plusmn", '±'), ("ensp", ' '), ("emsp", ' '), ("thinsp", ' '), ("zwnj", '\u{200b}'),
        ("aacute", 'á'), ("eacute", 'é'), ("iacute", 'í'), ("oacute", 'ó'), ("uacute", 'ú'),
        ("Aacute", 'Á'), ("Eacute", 'É'), ("Iacute", 'Í'), ("Oacute", 'Ó'), ("Uacute", 'Ú'),
        ("acirc", 'â'), ("ecirc", 'ê'), ("icirc", 'î'), ("ocirc", 'ô'), ("ucirc", 'û'),
        ("Acirc", 'Â'), ("Ecirc", 'Ê'), ("Ocirc", 'Ô'), ("atilde", 'ã'), ("otilde", 'õ'), ("Atilde", 'Ã'), ("Otilde", 'Õ'),
        ("agrave", 'à'), ("Agrave", 'À'), ("ccedil", 'ç'), ("Ccedil", 'Ç'), ("uuml", 'ü'), ("ouml", 'ö'), ("auml", 'ä'),
        ("ntilde", 'ñ'), ("Ntilde", 'Ñ'), ("szlig", 'ß'), ("Icirc", 'Î'), ("Ucirc", 'Û'), ("igrave", 'ì'), ("ograve", 'ò'), ("ugrave", 'ù'),
        ("Uuml", 'Ü'), ("Ouml", 'Ö'), ("Auml", 'Ä'), ("iuml", 'ï'), ("euml", 'ë'), ("iexcl", '¡'), ("iquest", '¿'),
        ("ge", '≥'), ("le", '≤'), ("ne", '≠'), ("minus", '−'), ("divide", '÷'), ("infin", '∞'), ("micro", 'µ'), ("para", '¶'), ("check", '✓'),
        ("sup1", '¹'), ("sup2", '²'), ("sup3", '³'), ("frac12", '½'), ("frac14", '¼'), ("frac34", '¾'), ("pound", '£'), ("cent", '¢'), ("yen", '¥'),
        ("uarr", '↑'), ("darr", '↓'), ("harr", '↔'), ("sbquo", '‚'), ("bdquo", '„'), ("shy", '\u{200b}'), ("zwj", '\u{200d}'),
    ];
    NAMED.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// `&#128;` a `&#159;` são do windows-1252 (a regra do HTML): como Unicode seriam controles, e sumiriam com as aspas
/// e os travessões do texto. Os cinco que ele não define ficam como estão.
fn windows_1252(code: u32) -> u32 {
    const TABLE: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
        '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    code.checked_sub(0x80).and_then(|at| TABLE.get(at as usize)).map_or(code, |&c| c as u32)
}

/// Controles, espaços de largura zero e marcas de direção: invisíveis, e servem para disfarçar texto.
fn invisible(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
        || matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// O endereço pronto para o Markdown, se o esquema for permitido.
fn safe_url(raw: &str, schemes: &[&str]) -> Option<String> {
    let raw = raw.trim();
    let allowed = schemes.iter().any(|s| raw.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)) && raw.len() > s.len());
    if !allowed || raw.len() > MAX_URL || raw.chars().any(|c| c.is_control() || invisible(c)) {
        return None;
    }
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '(' | ')' | '<' | '>' | '\\' | '"' | '`' | '|' | ' ' | '[' | ']' => out.push_str(&format!("%{:02X}", c as u32)),
            c if c.is_whitespace() => out.push_str("%20"),
            c => out.push(c),
        }
    }
    Some(out)
}

const LINKS: &[&str] = &["https://", "http://", "mailto:"];

// ------------------------------------------------------------------ blocos

struct List {
    id: usize,
    ordered: bool,
    start: u32,
    base: Vec<Ctx>,
    /// Os itens com conteúdo que ainda aceitam filhos, um por nível de recuo do Quill.
    levels: Vec<usize>,
}

enum Container {
    Quote(Vec<Ctx>),
    List(List),
    Item(usize, Vec<Ctx>),
}

#[derive(Default)]
struct Table {
    rows: Vec<Vec<Vec<Run>>>,
    /// Tabelas dentro de uma célula viram texto dela.
    nested: usize,
    in_cell: bool,
    span: usize,
}

struct Pre {
    tag: String,
    depth: usize,
    text: String,
    lang: String,
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    items: Vec<Item>,
    stack: Vec<Container>,
    ids: usize,
    runs: Vec<Run>,
    heading: Option<usize>,
    styles: [u16; 4],
    link: Option<std::rc::Rc<str>>,
    /// O link aberto já tem texto (ou a própria imagem dele).
    link_filled: bool,
    pre: Option<Pre>,
    table: Option<Table>,
}

impl Builder {
    fn build(mut self, html: &str) -> (Vec<Block>, Vec<Item>) {
        for token in (Tokens { html, pos: 0 }) {
            match token {
                Token::Text(text) => self.text(&decode(text)),
                Token::Tag(tag) if self.pre.is_some() => self.pre_tag(&tag),
                Token::Tag(tag) if tag.close => self.close(&tag.name),
                Token::Tag(tag) => self.open(&tag),
            }
        }
        self.close_pre();
        self.close_link();
        self.close_table();
        self.flush();
        (self.blocks, self.items)
    }

    fn id(&mut self) -> usize {
        self.ids += 1;
        self.ids
    }

    fn text(&mut self, text: &str) {
        let text: String = text.chars().filter(|&c| !invisible(c)).collect();
        if let Some(pre) = &mut self.pre {
            pre.text.push_str(&text.replace('\u{a0}', " ").replace("\r\n", "\n"));
            return;
        }
        if self.link.is_some() && !text.trim().is_empty() {
            self.link_filled = true;
        }
        if !text.is_empty() {
            let [bold, italic, strike, code] = self.styles.map(|n| n > 0);
            self.runs.push(Run::Text(text, Style { bold, italic, strike, code }, self.link.clone()));
        }
    }

    fn open(&mut self, tag: &Tag) {
        let name = tag.name.as_str();
        if let Some(index) = style_index(name) {
            self.styles[index] = self.styles[index].saturating_add(1);
            return;
        }
        match name {
            "br" => self.runs.push(Run::Break),
            "img" => {
                if let Some(url) = attr(tag.attrs, "src").and_then(|s| safe_url(&s, &["https://"])) {
                    let alt: String = attr(tag.attrs, "alt").unwrap_or_default().chars().filter(|&c| !invisible(c)).take(200).collect();
                    let alt = alt.split_whitespace().collect::<Vec<_>>().join(" ");
                    if self.link.as_deref() == Some(url.as_str()) {
                        self.link_filled = true;
                    }
                    self.runs.push(Run::Image { alt: if alt.is_empty() { "imagem".into() } else { alt }, url });
                }
            }
            "a" => {
                self.close_link();
                self.link = attr(tag.attrs, "href").and_then(|h| safe_url(&h, LINKS)).map(Into::into);
                self.link_filled = false;
            }
            "table" => match &mut self.table {
                Some(table) => table.nested += 1,
                None => {
                    self.flush();
                    self.table = Some(Table::default());
                }
            },
            "tr" | "td" | "th" => self.row_or_cell(tag),
            // Dentro de uma célula só cabe texto: blocos viram espaço.
            _ if self.table.is_some() => {
                if is_block(name) {
                    self.space();
                }
            }
            "ul" | "ol" => self.open_list(tag),
            "li" => self.open_item(tag),
            "blockquote" => {
                self.flush();
                if self.stack.len() < MAX_DEPTH && self.path().len() < MAX_DEPTH {
                    let id = self.id();
                    let mut path = self.path();
                    path.push(Ctx::Quote(id));
                    self.stack.push(Container::Quote(path));
                }
            }
            "hr" => {
                self.flush();
                self.block(Kind::Rule);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                self.heading = Some(usize::from(name.as_bytes()[1] - b'0'));
            }
            "pre" => self.open_pre(tag),
            "div" if attr(tag.attrs, "class").is_some_and(|c| c.split_whitespace().any(|c| c == "ql-code-block-container")) => {
                self.open_pre(tag);
            }
            _ if is_block(name) => self.flush(),
            _ => {}
        }
    }

    fn close(&mut self, name: &str) {
        if let Some(index) = style_index(name) {
            self.styles[index] = self.styles[index].saturating_sub(1);
            return;
        }
        match name {
            "a" => self.close_link(),
            "table" => match &mut self.table {
                Some(table) if table.nested > 0 => table.nested -= 1,
                _ => self.close_table(),
            },
            _ if self.table.is_some() => match name {
                "tr" | "td" | "th" => {
                    if self.table.as_ref().is_some_and(|t| t.nested == 0) {
                        self.end_cell();
                    } else {
                        self.space();
                    }
                }
                _ if is_block(name) => self.space(),
                _ => {}
            },
            "ul" | "ol" => {
                self.flush();
                if let Some(at) = self.stack.iter().rposition(|c| matches!(c, Container::List(_))) {
                    self.truncate(at);
                }
            }
            "li" => {
                self.flush();
                if let Some(at) = self.stack.iter().rposition(|c| matches!(c, Container::Item(..) | Container::List(_)))
                    && matches!(self.stack[at], Container::Item(..))
                {
                    self.truncate(at);
                }
            }
            "blockquote" => {
                self.flush();
                if let Some(at) = self.stack.iter().rposition(|c| matches!(c, Container::Quote(_))) {
                    self.truncate(at);
                }
            }
            _ if is_block(name) => {
                self.flush();
                if name.len() == 2 && name.as_bytes()[1].is_ascii_digit() {
                    self.heading = None;
                }
            }
            _ => {}
        }
    }

    fn space(&mut self) {
        self.runs.push(Run::Text(" ".into(), Style::default(), None));
    }

    /// Âncora sem texto mostra o próprio endereço.
    fn close_link(&mut self) {
        if let Some(link) = self.link.take()
            && !self.link_filled
        {
            self.runs.push(Run::Text(link.to_string(), Style::default(), Some(link)));
        }
    }

    // ---- listas e citações

    fn path(&self) -> Vec<Ctx> {
        match self.stack.last() {
            Some(Container::Quote(path) | Container::Item(_, path)) => path.clone(),
            Some(Container::List(list)) => list.base.clone(),
            None => Vec::new(),
        }
    }

    /// Fecha os containers acima de at (inclusive). Um item que não teve conteúdo não vira pai de ninguém.
    fn truncate(&mut self, at: usize) {
        while self.stack.len() > at {
            let Some(Container::Item(item, _)) = self.stack.pop() else { continue };
            if !self.items[item].emitted
                && let Some(Container::List(list)) = self.stack.last_mut()
                && list.levels.last() == Some(&item)
            {
                list.levels.pop();
            }
        }
    }

    fn open_list(&mut self, tag: &Tag) {
        self.flush();
        if self.stack.len() >= MAX_DEPTH {
            return;
        }
        // Lista direto dentro de outra: pertence ao item anterior.
        let base = match self.stack.last() {
            Some(Container::List(list)) => {
                let mut base = list.base.clone();
                base.extend(list.levels.iter().map(|&item| Ctx::Item(item)));
                base
            }
            _ => self.path(),
        };
        let start = attr(tag.attrs, "start").and_then(|s| s.trim().parse().ok()).filter(|n| *n < 100_000_000).unwrap_or(1);
        let id = self.id();
        self.stack.push(Container::List(List { id, ordered: tag.name == "ol", start, base, levels: Vec::new() }));
    }

    fn open_item(&mut self, tag: &Tag) {
        self.flush();
        match self.stack.iter().rposition(|c| matches!(c, Container::List(_))) {
            Some(at) => self.truncate(at + 1),
            None if self.stack.len() < MAX_DEPTH => {
                let (id, base) = (self.id(), self.path());
                self.stack.push(Container::List(List { id, ordered: false, start: 1, base, levels: Vec::new() }));
            }
            None => return,
        }
        let indent = attr(tag.attrs, "class")
            .and_then(|class| class.split_whitespace().find_map(|c| c.strip_prefix("ql-indent-")?.parse::<usize>().ok()))
            .unwrap_or(0)
            .min(MAX_INDENT);
        let kind = attr(tag.attrs, "data-list");
        let index = self.items.len();
        let Some(Container::List(list)) = self.stack.last_mut() else { return };
        let level = indent.min(list.levels.len());
        list.levels.truncate(level);
        let mut path = list.base.clone();
        path.extend(list.levels.iter().map(|&item| Ctx::Item(item)));
        if path.len() < MAX_DEPTH {
            path.push(Ctx::Item(index));
        }
        list.levels.push(index);
        let (ordered, task) = match kind.as_deref() {
            Some("ordered") => (true, None),
            Some("bullet") => (false, None),
            Some("checked") => (false, Some(true)),
            Some("unchecked") => (false, Some(false)),
            _ => (list.ordered, None),
        };
        let item = Item { list: list.id, level, ordered, start: if level == 0 { list.start } else { 1 }, task, emitted: false };
        self.items.push(item);
        self.stack.push(Container::Item(index, path));
    }

    // ---- código

    fn open_pre(&mut self, tag: &Tag) {
        self.flush();
        self.pre = Some(Pre { tag: tag.name.clone(), depth: 1, text: String::new(), lang: lang(tag) });
    }

    fn pre_tag(&mut self, tag: &Tag) {
        let Some(pre) = &mut self.pre else { return };
        if tag.name == pre.tag {
            pre.depth = if tag.close { pre.depth - 1 } else { pre.depth + 1 };
            if pre.depth == 0 {
                return self.close_pre();
            }
        }
        // Um bloco começa e termina linha: o Enter num `<pre>` editável cria um `<div>` só para a linha nova.
        let block = matches!(tag.name.as_str(), "div" | "p" | "li" | "tr");
        if tag.name == "br" || (block && !pre.text.is_empty() && !pre.text.ends_with('\n')) {
            pre.text.push('\n');
        }
        if !tag.close && tag.name == "code" && pre.lang.is_empty() {
            pre.lang = lang(tag);
        }
    }

    fn close_pre(&mut self) {
        let Some(Pre { text, mut lang, .. }) = self.pre.take() else { return };
        let text = text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
        let text = text.trim_matches('\n').to_owned();
        if text.trim().is_empty() {
            return;
        }
        if lang.is_empty() && is_json(&text) {
            lang = "json".into();
        }
        if self.table.is_some() {
            let style = Style { code: true, ..Style::default() };
            self.runs.push(Run::Text(text, style, None));
        } else {
            self.block(Kind::Code { text, lang });
        }
    }

    // ---- tabelas

    fn row_or_cell(&mut self, tag: &Tag) {
        let Some(table) = &mut self.table else { return self.flush() };
        if table.nested > 0 {
            return self.space();
        }
        self.end_cell();
        let Some(table) = &mut self.table else { return };
        if tag.name == "tr" || table.rows.is_empty() {
            if table.rows.len() < MAX_ROWS {
                table.rows.push(Vec::new());
            } else {
                // As linhas além do teto somem inteiras.
                table.in_cell = false;
                table.span = 0;
                return;
            }
        }
        if tag.name != "tr" {
            table.in_cell = true;
            table.span = attr(tag.attrs, "colspan").and_then(|s| s.trim().parse().ok()).unwrap_or(1).clamp(1, MAX_COLUMNS);
        }
    }

    fn end_cell(&mut self) {
        let runs = normalize(std::mem::take(&mut self.runs), true);
        let Some(table) = &mut self.table else { return };
        if !std::mem::take(&mut table.in_cell) {
            return;
        }
        if let Some(row) = table.rows.last_mut()
            && row.len() < MAX_COLUMNS
        {
            row.push(runs);
            let empty = (table.span - 1).min(MAX_COLUMNS - row.len());
            row.extend(std::iter::repeat_with(Vec::new).take(empty));
        }
    }

    fn close_table(&mut self) {
        if self.table.is_none() {
            return;
        }
        self.end_cell();
        let Some(mut table) = self.table.take() else { return };
        table.rows.retain(|row| row.iter().any(|cell| !cell.is_empty()));
        let columns = table.rows.iter().map(|row| row.iter().rposition(|c| !c.is_empty()).map_or(0, |i| i + 1)).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        // Tabela de uma coluna só é moldura (e-mail, caixa de aviso): o conteúdo fica como parágrafos.
        if columns == 1 {
            for cell in table.rows.into_iter().filter_map(|row| row.into_iter().next()).filter(|c| !c.is_empty()) {
                self.block(Kind::Paragraph(cell));
            }
            return;
        }
        for row in &mut table.rows {
            row.resize_with(columns, Vec::new);
        }
        self.block(Kind::Table(table.rows));
    }

    // ---- blocos

    fn block(&mut self, kind: Kind) {
        let path = self.path();
        for ctx in &path {
            if let Ctx::Item(item) = ctx {
                self.items[*item].emitted = true;
            }
        }
        self.blocks.push(Block { path, kind });
    }

    /// Fecha o parágrafo (ou título) em andamento. Vazio, some. Duas quebras seguidas separam parágrafos.
    fn flush(&mut self) {
        let heading = self.heading.take();
        if self.table.is_some() {
            return self.space();
        }
        let runs = normalize(std::mem::take(&mut self.runs), heading.is_some());
        if runs.is_empty() {
            // Um bloco dentro do título (`<h2><div>x</div></h2>`): o texto dele ainda vem.
            self.heading = heading;
            return;
        }
        match heading {
            Some(level) => self.block(Kind::Heading(level, runs)),
            None => {
                for part in runs.split(|run| matches!(run, Run::Break)).fold(Vec::<Vec<Run>>::new(), |mut parts, part| {
                    match parts.last_mut() {
                        Some(last) if !last.is_empty() && !part.is_empty() => {
                            if !matches!(last.last(), None | Some(Run::Break)) {
                                last.push(Run::Break);
                            }
                            last.extend_from_slice(part);
                        }
                        _ => parts.push(part.to_vec()),
                    }
                    parts
                }) {
                    if !part.is_empty() {
                        self.block(Kind::Paragraph(part));
                    }
                }
            }
        }
    }
}

fn style_index(name: &str) -> Option<usize> {
    match name {
        "strong" | "b" => Some(0),
        "em" | "i" => Some(1),
        "s" | "del" | "strike" => Some(2),
        "code" | "tt" | "kbd" | "samp" => Some(3),
        _ => None,
    }
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div" | "ul" | "ol" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "blockquote" | "hr" | "section"
            | "article" | "header" | "footer" | "main" | "aside" | "nav" | "figure" | "figcaption" | "details" | "summary"
            | "dl" | "dt" | "dd" | "address" | "center" | "form" | "fieldset" | "body" | "html" | "caption" | "thead" | "tbody"
            | "tfoot" | "tr" | "td" | "th" | "table"
    )
}

fn lang(tag: &Tag) -> String {
    attr(tag.attrs, "class")
        .and_then(|class| class.split_whitespace().find_map(|c| c.strip_prefix("language-").map(str::to_owned)))
        .filter(|l| l.len() <= 20 && l.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'#' | b'-' | b'_')))
        .unwrap_or_default()
}

fn is_json(text: &str) -> bool {
    text.trim_start().starts_with(['{', '[']) && serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok()
}

/// Espaços seguidos viram um, as pontas (e as de cada linha) somem e trechos iguais se juntam. Em uma linha
/// só (título e célula), a quebra vira espaço.
fn normalize(runs: Vec<Run>, single_line: bool) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut space = false;
    // O espaço pendente veio de dentro do mesmo trecho que o texto anterior.
    let mut inside = true;
    let mut line_start = true;
    let push = |out: &mut Vec<Run>, text: &str, style: Style, link: Option<std::rc::Rc<str>>| match out.last_mut() {
        // Dois trechos de código colados viram um: as crases de um encostariam nas do outro.
        Some(Run::Text(last, s, l)) if *l == link && (*s == style || s.code && style.code) => last.push_str(text),
        _ => out.push(Run::Text(text.to_owned(), style, link)),
    };
    for run in runs {
        match run {
            Run::Text(text, style, link) => {
                let mut clean = String::with_capacity(text.len());
                for c in text.chars() {
                    if c.is_whitespace() {
                        if clean.is_empty() {
                            let same = matches!(out.last(), Some(Run::Text(_, s, l)) if *s == style && *l == link);
                            inside = same && (inside || !space);
                        } else {
                            inside = true;
                        }
                        space = true;
                        continue;
                    }
                    if std::mem::take(&mut space) && !line_start {
                        if clean.is_empty() {
                            // O espaço entre dois trechos fica fora do estilo e do link.
                            let same = matches!(out.last(), Some(Run::Text(_, s, l)) if *s == style && *l == link);
                            if same && inside { push(&mut out, " ", style, link.clone()) } else { push(&mut out, " ", Style::default(), None) }
                        } else {
                            clean.push(' ');
                        }
                    }
                    line_start = false;
                    clean.push(c);
                }
                if !clean.is_empty() {
                    push(&mut out, &clean, style, link);
                }
            }
            Run::Image { alt, url } => {
                if std::mem::take(&mut space) && !line_start {
                    push(&mut out, " ", Style::default(), None);
                }
                line_start = false;
                out.push(Run::Image { alt, url });
            }
            Run::Break if single_line => space = true,
            Run::Break => {
                space = false;
                line_start = true;
                if !out.is_empty() {
                    out.push(Run::Break);
                }
            }
        }
    }
    while matches!(out.last(), Some(Run::Break)) {
        out.pop();
    }
    out
}

// ------------------------------------------------------------------ JSON colado como lista

/// A linha de um item só de texto, para reconhecer o JSON.
fn plain_line<'a>(block: &'a Block, items: &[Item]) -> Option<(usize, &'a str)> {
    let Some(Ctx::Item(item)) = block.path.last() else { return None };
    match &block.kind {
        Kind::Paragraph(runs) => match runs.as_slice() {
            [Run::Text(text, style, None)] if !style.bold && !style.italic && !style.strike => Some((items[*item].list, text)),
            _ => None,
        },
        _ => None,
    }
}

fn code_runs(blocks: Vec<Block>, items: &[Item]) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::with_capacity(blocks.len());
    let mut blocks = std::collections::VecDeque::from(blocks);
    while !blocks.is_empty() {
        let Some((len, text)) = json_run(&blocks, items) else {
            out.extend(blocks.pop_front());
            continue;
        };
        let first = blocks.drain(..len).next();
        let Some(Block { path, .. }) = first else { continue };
        // Continua o item de cima, se for da mesma lista; senão, fica no lugar da lista.
        let list = |path: &[Ctx]| match path.last() {
            Some(Ctx::Item(item)) => Some(items[*item].list),
            _ => None,
        };
        let path = match out.last() {
            Some(prev) if list(&prev.path) == list(&path) => prev.path.clone(),
            _ => path[..path.len() - 1].to_vec(),
        };
        out.push(Block { path, kind: Kind::Code { text, lang: "json".into() } });
    }
    out
}

/// Quantos blocos do começo formam um JSON (um item por linha, da abertura sozinha até fechar o par) e o texto
/// dele, recuado. Conservador: só vale se o conjunto for JSON válido.
fn json_run(blocks: &std::collections::VecDeque<Block>, items: &[Item]) -> Option<(usize, String)> {
    let (list, first) = plain_line(blocks.front()?, items)?;
    if !matches!(first, "{" | "[") {
        return None;
    }
    let mut depth = 0usize;
    let mut text = String::new();
    for (index, block) in blocks.iter().take(MAX_JSON_LINES).enumerate() {
        let (same, line) = plain_line(block, items)?;
        if same != list {
            return None;
        }
        let closing = line.chars().take_while(|c| matches!(c, '}' | ']')).count();
        text.push_str(&"  ".repeat(depth.saturating_sub(closing).min(20)));
        text.push_str(line);
        let (mut quoted, mut escaped) = (false, false);
        for c in line.chars() {
            match c {
                _ if escaped => escaped = false,
                '\\' if quoted => escaped = true,
                '"' => quoted = !quoted,
                '{' | '[' if !quoted => depth += 1,
                '}' | ']' if !quoted => depth = depth.checked_sub(1)?,
                _ => {}
            }
        }
        if depth > MAX_JSON_DEPTH {
            return None;
        }
        if depth == 0 {
            return is_json(&text).then_some((index + 1, text));
        }
        text.push('\n');
    }
    None
}

// ------------------------------------------------------------------ escrita

/// O marcador de um item já escrito: a largura do recuo e de que lista ele é.
#[derive(Clone, Copy)]
struct Marker {
    width: usize,
    ordered: bool,
    alternate: bool,
}

fn render(blocks: Vec<Block>, items: &[Item], max: usize) -> String {
    let mut out = String::new();
    let mut markers: HashMap<usize, Marker> = HashMap::new();
    let mut counters: HashMap<(usize, usize, Option<usize>), (u32, bool)> = HashMap::new();
    let mut prev: Option<&Block> = None;
    for block in &blocks {
        let common = prev.map_or(0, |p| p.path.iter().zip(&block.path).take_while(|(a, b)| a == b).count());
        // O prefixo da primeira linha e o das seguintes.
        let (mut first, mut rest) = (String::new(), String::new());
        for (at, ctx) in block.path.iter().enumerate() {
            match ctx {
                Ctx::Quote(_) => {
                    first.push_str("> ");
                    rest.push_str("> ");
                }
                Ctx::Item(index) => {
                    let width = match markers.get(index) {
                        Some(marker) => {
                            first.push_str(&" ".repeat(marker.width));
                            marker.width
                        }
                        None => {
                            let item = &items[*index];
                            let sibling = match prev.and_then(|p| p.path.get(at)) {
                                Some(Ctx::Item(i)) if at <= common => markers.get(i).map(|m| (items[*i].list, *m)),
                                _ => None,
                            };
                            // Listas vizinhas do mesmo tipo trocam de marcador, senão o Markdown as juntaria.
                            let alternate = match sibling {
                                Some((list, m)) if m.ordered == item.ordered => m.alternate ^ (list != item.list),
                                _ => false,
                            };
                            let parent = block.path[..at].iter().rev().find_map(|c| if let Ctx::Item(i) = c { Some(*i) } else { None });
                            let counter = counters.entry((item.list, item.level, parent)).or_insert((item.start, item.ordered));
                            if counter.1 != item.ordered {
                                *counter = (1, item.ordered);
                            }
                            let number = counter.0;
                            counter.0 = counter.0.saturating_add(1);
                            let marker = match (item.ordered, alternate) {
                                (false, false) => "- ".to_owned(),
                                (false, true) => "* ".to_owned(),
                                (true, false) => format!("{number}. "),
                                (true, true) => format!("{number}) "),
                            };
                            markers.insert(*index, Marker { width: marker.len(), ordered: item.ordered, alternate });
                            first.push_str(&marker);
                            match item.task {
                                Some(true) => first.push_str("[x] "),
                                Some(false) => first.push_str("[ ] "),
                                None => {}
                            }
                            marker.len()
                        }
                    };
                    rest.push_str(&" ".repeat(width));
                }
            }
        }
        let body = body(&block.kind, max);
        if let Some(prev) = prev {
            out.push('\n');
            if !tight(prev, block, common, items, &markers) {
                // A linha em branco repete as citações em comum, senão a citação se parte em duas.
                let blank = rest_prefix(&block.path[..common], &markers);
                out.push_str(blank.trim_end());
                out.push('\n');
            }
        }
        let mut cut = false;
        for (at, line) in body.lines().enumerate() {
            if at > 0 {
                if out.len() > max {
                    cut = true;
                    break;
                }
                out.push('\n');
            }
            let line = format!("{}{line}", if at == 0 { &first } else { &rest });
            out.push_str(if line.trim().is_empty() { "" } else if matches!(block.kind, Kind::Code { .. }) { line.trim_end() } else { &line });
        }
        if cut && let Kind::Code { text, .. } = &block.kind {
            out.push_str(&format!("\n{rest}{}", fence(text)));
        }
        let last = blocks.last().is_some_and(|b| std::ptr::eq(b, block));
        if cut || out.len() > max && !last {
            out.push_str("\n\n…");
            break;
        }
        prev = Some(block);
    }
    out.trim_end().to_owned()
}

fn rest_prefix(path: &[Ctx], markers: &HashMap<usize, Marker>) -> String {
    path.iter()
        .map(|ctx| match ctx {
            Ctx::Quote(_) => "> ".to_owned(),
            Ctx::Item(item) => " ".repeat(markers.get(item).map_or(2, |m| m.width)),
        })
        .collect()
}

/// Item seguinte da mesma lista, ou a sublista logo abaixo do texto do item: sem linha em branco.
fn tight(prev: &Block, block: &Block, common: usize, items: &[Item], markers: &HashMap<usize, Marker>) -> bool {
    if !matches!(prev.kind, Kind::Paragraph(_)) {
        return false;
    }
    let Some(Ctx::Item(new)) = block.path.get(common) else { return false };
    match prev.path.get(common) {
        Some(Ctx::Item(old)) => {
            items[*old].list == items[*new].list && markers.get(old).zip(markers.get(new)).is_some_and(|(a, b)| a.ordered == b.ordered)
        }
        Some(Ctx::Quote(_)) => false,
        // Lista numerada que não começa em 1 não interrompe um parágrafo.
        None => common > 0 && matches!(prev.path.last(), Some(Ctx::Item(_))) && (!items[*new].ordered || items[*new].start == 1),
    }
}

fn fence(text: &str) -> String {
    "`".repeat(longest_ticks(text).max(2) + 1)
}

fn longest_ticks(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

fn body(kind: &Kind, max: usize) -> String {
    match kind {
        Kind::Paragraph(runs) => {
            let mut out = String::new();
            for line in runs.split(|r| matches!(r, Run::Break)) {
                if out.len() > max {
                    break;
                }
                // Dois espaços no fim: quebra de linha do Markdown.
                out.push_str(if out.is_empty() { "" } else { "  \n" });
                out.push_str(&line_start(inline(line, false, max)));
            }
            out
        }
        Kind::Heading(level, runs) => {
            let mut text = inline(runs, false, max);
            // Os # do fim seriam o fechamento do título.
            let end = text.trim_end_matches('#').len();
            if end < text.len() {
                text.insert(end, '\\');
            }
            format!("{} {text}", "#".repeat(*level))
        }
        Kind::Code { text, lang } => {
            let fence = fence(text);
            let text = clip(text, max);
            format!("{fence}{lang}\n{text}\n{fence}")
        }
        Kind::Table(rows) => {
            let mut out = String::new();
            for (index, row) in rows.iter().enumerate() {
                if out.len() > max {
                    break;
                }
                let from = out.len();
                out.push('|');
                for cell in row {
                    // A linha sai inteira: célula além do teto fica vazia.
                    let room = max.saturating_sub(out.len() - from);
                    out.push_str(&format!(" {} |", inline(cell, true, room)));
                }
                out.push('\n');
                if index == 0 {
                    out.push_str(&format!("|{}\n", " --- |".repeat(row.len())));
                }
            }
            out
        }
        Kind::Rule => "***".to_owned(),
    }
}

/// Escapa o que só é sintaxe no começo da linha.
fn line_start(mut line: String) -> String {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if line.starts_with(['#', '+', '-', '=']) {
        line.insert(0, '\\');
    } else if digits > 0 && matches!(line.as_bytes().get(digits), Some(b'.' | b')')) {
        line.insert(digits, '\\');
    }
    line
}

/// Um trecho de linha em Markdown. Em cell, o | de código também é escapado (o GFM o lê antes do código).
fn inline(runs: &[Run], cell: bool, max: usize) -> String {
    let mut out = String::new();
    let mut at = 0;
    // O último trecho terminou num marcador de ênfase: outro marcador colado nele seria ambíguo.
    let mut delimited = false;
    while at < runs.len() && out.len() < max {
        match &runs[at] {
            Run::Break => at += 1,
            Run::Image { alt, url } => {
                out.push_str(&format!("![{}]({})", escape(alt, false), destination(url)));
                delimited = false;
                at += 1;
            }
            Run::Text(text, style, None) => {
                styled(&mut out, clip(text, max), *style, runs.get(at + 1), (cell, true), &mut delimited);
                at += 1;
            }
            Run::Text(_, _, Some(link)) => {
                let end = runs[at..]
                    .iter()
                    .position(|r| !matches!(r, Run::Text(_, _, Some(l)) if l == link))
                    .map_or(runs.len(), |n| at + n);
                let mut label = String::new();
                let mut raw = String::new();
                let mut inner = false;
                for (i, run) in runs[at..end].iter().enumerate() {
                    if let Run::Text(text, style, _) = run {
                        raw.push_str(text);
                        let next = runs[at..end].get(i + 1);
                        let room = max.saturating_sub(label.len());
                        styled(&mut label, clip(text, room), *style, next, (cell, false), &mut inner);
                    }
                }
                if raw == **link && autolink(&raw) {
                    out.push_str(&format!("<{raw}>"));
                } else {
                    out.push_str(&format!("[{label}]({})", destination(link)));
                }
                delimited = false;
                at = end;
            }
        }
    }
    out
}

/// Escreve um trecho com o estilo dele. O estilo se perde quando o Markdown não o leria como ênfase (marcador
/// colado em outro, ou entre letra e pontuação): melhor sem negrito do que com asteriscos à vista.
fn styled(out: &mut String, text: &str, style: Style, next: Option<&Run>, (cell, urls): (bool, bool), delimited: &mut bool) {
    let core = text.trim();
    let lead = &text[..text.len() - text.trim_start().len()];
    if !lead.is_empty() {
        out.push(' ');
        *delimited = false;
    }
    if core.is_empty() {
        return;
    }
    let trail = text.len() - text.trim_end().len() > 0;
    let body = if style.code { code_span(core, cell) } else { escape(core, urls) };
    let mut marks = String::new();
    if style.strike {
        marks.push_str("~~");
    }
    marks.push_str(match (style.bold, style.italic) {
        (true, true) => "***",
        (true, false) => "**",
        (false, true) => "*",
        (false, false) => "",
    });
    let punct = |c: char| !c.is_alphanumeric() && !c.is_whitespace();
    let edge = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || punct(c));
    let before = out.chars().next_back();
    let after = match next {
        _ if trail => None,
        Some(Run::Text(text, ..)) => text.chars().next(),
        Some(Run::Image { .. }) => Some('!'),
        Some(Run::Break) | None => None,
    };
    let opens = !body.starts_with(punct) && marks.len() <= 3 && !style.strike || edge(before);
    let closes = !body.ends_with(punct) && !style.strike || edge(after);
    let marked = !marks.is_empty() && opens && closes && !*delimited;
    if marked {
        out.push_str(&marks);
        out.push_str(&body);
        out.extend(marks.chars().rev());
    } else {
        out.push_str(&body);
    }
    *delimited = marked && !trail;
    if trail {
        out.push(' ');
    }
}

fn code_span(text: &str, cell: bool) -> String {
    let ticks = "`".repeat(longest_ticks(text) + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') { " " } else { "" };
    let text = if cell { text.replace('|', "\\|") } else { text.to_owned() };
    format!("{ticks}{pad}{text}{pad}{ticks}")
}

/// O endereço no destino de um link: sem entidades para o Markdown decodificar.
fn destination(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for (i, c) in url.char_indices() {
        if c == '&' && entity_like(&url[i + 1..]) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn entity_like(rest: &str) -> bool {
    rest.bytes().take(40).position(|b| !(b.is_ascii_alphanumeric() || b == b'#')).is_some_and(|end| end > 0 && rest.as_bytes()[end] == b';')
}

/// Serve entre < e >, onde nada é escapado.
fn autolink(url: &str) -> bool {
    LINKS[..2].iter().any(|s| url.starts_with(s) && url.len() > s.len())
        && !url.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '|' | '\\' | '`' | '&'))
        || url.contains('&') && autolink(&url.replace('&', "")) && !url.match_indices('&').any(|(i, _)| entity_like(&url[i + 1..]))
}

/// O texto sem nada que o Markdown ou o HTML leia como sintaxe. Com urls, um endereço solto vira link.
fn escape(text: &str, urls: bool) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut prev: Option<char> = None;
    let mut skip_to = 0;
    for (i, c) in text.char_indices() {
        if i < skip_to {
            prev = Some(c);
            continue;
        }
        let rest = &text[i + c.len_utf8()..];
        if urls && c == 'h' && !prev.is_some_and(char::is_alphanumeric) && LINKS[..2].iter().any(|s| text[i..].starts_with(s)) {
            // Janela fixa: um texto só de endereços que não servem seria quadrático.
            let window = clip(&text[i..], MAX_URL);
            let end = window.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`' | '|' | '\\')).unwrap_or(window.len());
            let mut url = &text[i..i + end];
            // O `)` que fecha um `(` do próprio endereço é dele (`Rust_(linguagem)`).
            let mut unpaired = url.bytes().fold(0isize, |n, b| n + isize::from(b == b')') - isize::from(b == b'('));
            while let Some(c) = url.chars().next_back().filter(|c| ".,;:!?'*_~)]".contains(*c)) {
                if c == ')' {
                    if unpaired <= 0 {
                        break;
                    }
                    unpaired -= 1;
                }
                url = &url[..url.len() - 1];
            }
            if autolink(url) {
                out.push_str(&format!("<{url}>"));
                skip_to = i + url.len();
                prev = Some(c);
                continue;
            }
        }
        let next = rest.chars().next();
        let special = match c {
            '\\' | '`' | '*' | '[' | ']' | '<' | '>' | '|' | '~' => true,
            // No meio de uma palavra o _ não é ênfase.
            '_' => !(prev.is_some_and(char::is_alphanumeric) && next.is_some_and(char::is_alphanumeric)),
            // Colado no que vem depois, faria de um link uma imagem.
            '!' => next.is_none_or(|n| n == '['),
            '&' => entity_like(rest),
            _ => false,
        };
        if special {
            out.push('\\');
        }
        out.push(c);
        prev = Some(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn md(html: &str) -> String {
        html_to_markdown(html)
    }

    #[test]
    fn titulos_paragrafos_e_estilos() {
        assert_eq!(
            md("<h1>Modelo </h1><p>&nbsp; </p><H2>Parte</H2><p>O <b>total</b> <i>dobra</i>, <s>não</s> <code>a_b</code>.<br>Fim</p><div>x</div>"),
            "# Modelo\n\n## Parte\n\nO **total** *dobra*, ~~não~~ `a_b`.  \nFim\n\nx"
        );
        assert_eq!(md("<p>um</p><p></p><p>dois</p>"), "um\n\ndois");
        assert_eq!(md("um<br><br>dois<br>"), "um\n\ndois");
        assert_eq!(md("sem tags"), "sem tags");
        // O espaço das pontas sai de dentro da ênfase; ênfase vazia some.
        assert_eq!(md("<p><strong>Nome: </strong>Ana<b> </b>!!</p>"), "**Nome:** Ana !\\!");
        // Um bloco dentro do título não o desfaz, e um título vazio não marca o parágrafo seguinte.
        assert_eq!(md("<h2><div>Parte</div></h2><p>x</p>"), "## Parte\n\nx");
        assert_eq!(md("<h2><br></h2><p>x</p>"), "x");
        // Onde o Markdown não leria a ênfase, o texto fica sem ela.
        assert_eq!(md("a<b>(x)</b>b"), "a(x)b");
        assert_eq!(md("<b>a</b><i>b</i>"), "**a**b");
        assert_eq!(md("<b><i>a</i></b>"), "***a***");
    }

    #[test]
    fn comentario_vazio_fecha_na_hora() {
        assert_eq!(md("<p>a<!-->b</p><p>c<!--->d</p>"), "ab\n\ncd");
    }

    #[test]
    fn entidades() {
        assert_eq!(md("a&nbsp;b &lt;tag&gt; &#233; &#x41; &foo; &eacute; &#0;x &amp;lt;"), "a b \\<tag\\> é A \\&foo; é x \\&lt;");
        assert_eq!(md("&ge; 10 e &le; 20 m&sup2;, si&shy;lada"), "≥ 10 e ≤ 20 m², silada");
        // Referências de 128 a 159 (HTML velho, do Word e do Outlook) são do windows-1252, como no navegador.
        assert_eq!(md("don&#146;t &#147;citado&#148; &#150; 5&#x80;&#133;"), "don’t “citado” – 5€…");
        // O que o windows-1252 não define segue sem aparecer.
        assert_eq!(md("a&#129;b"), "ab");
    }

    #[test]
    fn texto_nunca_vira_sintaxe() {
        assert_eq!(md("<h2>[######### IDENTIFICAÇÃO #########] </h2>"), "## \\[######### IDENTIFICAÇÃO #########\\]");
        assert_eq!(md("<h2>C #</h2>"), "## C \\#");
        assert_eq!(md("<p># não é título</p>"), "\\# não é título");
        for (html, expected) in [
            ("- item", "\\- item"),
            ("+ item", "\\+ item"),
            ("1. item", "1\\. item"),
            ("12) item", "12\\) item"),
            ("===", "\\==="),
            ("---", "\\---"),
            ("a<br># b", "a  \n\\# b"),
            ("*a* _b_ c_d ~~e~~", "\\*a\\* \\_b\\_ c_d \\~\\~e\\~\\~"),
            ("`a`", "\\`a\\`"),
            ("a | b", "a \\| b"),
            ("&gt; citação", "\\> citação"),
            ("&lt;img src=x onerror=y&gt;", "\\<img src=x onerror=y\\>"),
            ("[x](https://e.example)", "\\[x\\](<https://e.example>)"),
            ("![x](http:a)", "\\!\\[x\\](http:a)"),
        ] {
            assert_eq!(md(html), expected, "{html}");
        }
        // O ! colado num link não faz dele uma imagem.
        assert_eq!(md("Olá!<a href='https://e.example/x.png'>x</a>"), "Olá\\![x](https://e.example/x.png)");
        // Invisíveis e marcas de direção somem.
        assert_eq!(md("a\u{200b}b\u{202e}c\u{0}d"), "abcd");
    }

    #[test]
    fn links_e_imagens() {
        assert_eq!(md("<a href=\"https://e.example/a?b=1&amp;c=2\" target=_blank>doc</a>"), "[doc](https://e.example/a?b=1&c=2)");
        assert_eq!(md("<a href=https://e.example/a_b>https://e.example/a_b</a>"), "<https://e.example/a_b>");
        assert_eq!(md("<a href='mailto:ana@e.example'>Ana</a>"), "[Ana](mailto:ana@e.example)");
        // Sem texto: o próprio endereço. Sem endereço: some.
        assert_eq!(md("<p>ver <a href='https://e.example/a b(1)'> </a></p>"), "ver <https://e.example/a%20b%281%29>");
        assert_eq!(md("x<a href=''></a><a></a>"), "x");
        for href in ["javascript:alert(1)", " JaVaScRiPt:x", "data:text/html,x", "file:///etc", "/rel", "java\nscript:x"] {
            assert_eq!(md(&format!("<a href=\"{href}\">texto</a>")), "texto");
        }
        // Tentativa de sair do destino.
        assert_eq!(md("<a href='https://e.example/) [x](y'>t</a>"), "[t](https://e.example/%29%20%5Bx%5D%28y)");
        assert_eq!(
            md("<p><img src=\"https://e.example/i.png?x=1&amp;y=2\" alt=\"tela] de\nlogin\"></p>"),
            "![tela\\] de login](https://e.example/i.png?x=1&y=2)"
        );
        assert_eq!(md("<img src='https://e.example/?a=1&amp;lt;b'>"), "![imagem](https://e.example/?a=1\\&lt;b)");
        assert_eq!(md("a<img src=http://e.example/i.png><img src='data:image/png;base64,AAAA'><img>"), "a");
        // A imagem dentro do link para ela mesma fica só a imagem.
        assert_eq!(md("<a href='https://e.example/i.png'><img src='https://e.example/i.png'></a>"), "![imagem](https://e.example/i.png)");
        assert_eq!(md("Veja https://e.example/a_b_c. Fim"), "Veja <https://e.example/a_b_c>. Fim");
        // O parêntese que fecha um do próprio endereço fica; o da frase, não.
        assert_eq!(md("(ver https://e.example/Rust_(x)), e fim"), "(ver <https://e.example/Rust_(x)>), e fim");
    }

    #[test]
    fn listas_aninhadas_e_do_quill() {
        assert_eq!(
            md("<p>a</p><ul><li>um</li><li>dois<ul><li>filho</li></ul></li><li>&nbsp; </li><li>três</li></ul><ol><li>x</li><li></li><li>y</li></ol>"),
            "a\n\n- um\n- dois\n  - filho\n- três\n\n1. x\n2. y"
        );
        // Atributo sem aspas, recuo por classe.
        assert_eq!(
            md("<ul><li>pai </li><li class=ql-indent-1><code>f1</code> </li><li class=ql-indent-1>f2</li><li class=\"x ql-indent-2\">n</li><li>fim</li> </ul>"),
            "- pai\n  - `f1`\n  - f2\n    - n\n- fim"
        );
        // Recuo sem pai, ou cujo pai era vazio, sobe de nível.
        assert_eq!(md("<ul><li class=ql-indent-3>a</li><li> </li><li class=ql-indent-1>b</li></ul>"), "- a\n- b");
        // Quill 2: o tipo está no item.
        assert_eq!(
            md("<ol><li data-list=\"bullet\">a</li><li data-list=bullet class=ql-indent-1>b</li><li data-list=ordered>c</li><li data-list=checked>d</li></ol>"),
            "- a\n  - b\n\n1. c\n\n- [x] d"
        );
        // Sublista direto dentro da lista, e listas vizinhas.
        assert_eq!(md("<ul><li>a</li><ul><li>b</li></ul></ul><ul><li>c</li></ul>"), "- a\n  - b\n\n* c");
        assert_eq!(md("<ol start=3><li>a</li><li><p>b</p><p>c</p></li></ol>"), "3. a\n4. b\n\n   c");
        assert_eq!(md("<li>solto<li>outro"), "- solto\n- outro");
    }

    #[test]
    fn citacao_e_regua() {
        assert_eq!(
            md("<blockquote><p>a</p><p>b</p><ul><li>c</li></ul></blockquote><hr><p>d</p>"),
            "> a\n>\n> b\n>\n> - c\n\n***\n\nd"
        );
        assert_eq!(md("<ul><li><blockquote>x</blockquote></li></ul>"), "- > x");
    }

    #[test]
    fn codigo() {
        assert_eq!(
            md("<pre class=ql-syntax spellcheck=false>// a &amp;&amp; b\n&nbsp; &nbsp; if (x) {\n\n}\n</pre>"),
            "```\n// a && b\n    if (x) {\n\n}\n```"
        );
        assert_eq!(md("<pre><code class=\"language-rust\">a```b</code></pre>"), "````rust\na```b\n````");
        assert_eq!(
            md("<div class=ql-code-block-container><div class=ql-code-block>a</div><div class=ql-code-block>b</div></div>fim"),
            "```\na\nb\n```\n\nfim"
        );
        assert_eq!(md("<ul><li>a<pre>x\ny</pre></li></ul>"), "- a\n\n  ```\n  x\n  y\n  ```");
        assert_eq!(md("<pre>{\"a\": 1}</pre>"), "```json\n{\"a\": 1}\n```");
        assert_eq!(md("<code>a`b</code> <code>`</code> <code> </code><code>&lt;b&gt; *x*</code>"), "``a`b`` `` ` `` `<b> *x*`");
        assert_eq!(md("<pre> </pre>a<pre>sem fim"), "a\n\n```\nsem fim\n```");
        // O que o navegador grava ao dar Enter dentro do código.
        assert_eq!(md("<pre>a<div>b</div><div>c</div></pre>"), "```\na\nb\nc\n```");
        // Negrito no meio do código: um trecho só.
        assert_eq!(md("<code>minha<b>Variavel</b>Aqui</code>"), "`minhaVariavelAqui`");
    }

    #[test]
    fn json_colado_linha_a_linha_vira_codigo() {
        let html = "<ul><li>Retorno: </li><li>&nbsp; </li><li>{ </li><li>&quot;errorCode&quot;:&quot;418&quot;, </li>\
                    <li>&quot;lista&quot;:[ </li><li>1 </li><li>] </li><li>} </li><li class=ql-indent-1>&nbsp; </li><li>Depois</li></ul>";
        assert_eq!(
            md(html),
            "- Retorno:\n\n  ```json\n  {\n    \"errorCode\":\"418\",\n    \"lista\":[\n      1\n    ]\n  }\n  ```\n\n- Depois"
        );
        // Sem item antes, o bloco fica no lugar da lista.
        assert_eq!(md("<ul><li>[</li><li>1</li><li>]</li></ul>"), "```json\n[\n  1\n]\n```");
        // Não fecha, não é JSON ou atravessa listas: fica a lista.
        assert_eq!(md("<ul><li>{</li><li>a</li></ul>"), "- {\n- a");
        assert_eq!(md("<ul><li>{</li><li>a: 1</li><li>}</li></ul>"), "- {\n- a: 1\n- }");
        assert_eq!(md("<ul><li>{</li></ul><ol><li>}</li></ol>"), "- {\n\n1. }");
    }

    #[test]
    fn tabelas() {
        assert_eq!(
            md("<table><thead><tr><th>Campo</th><th>Valor</th></tr></thead><tbody><tr><td>a|b</td><td><code>x|y</code><br><p>z</p></td></tr><tr><td>só</td></tr></tbody></table>fim"),
            "| Campo | Valor |\n| --- | --- |\n| a\\|b | `x\\|y` z |\n| só |  |\n\nfim"
        );
        assert_eq!(md("<table><tr><td colspan=2>a</td><td>b</td></tr></table>"), "| a |  | b |\n| --- | --- | --- |");
        // Moldura de uma coluna, e tabela dentro de célula.
        assert_eq!(md("<table><tr><td>a</td></tr><tr><td>b</td></tr></table>"), "a\n\nb");
        assert_eq!(md("<table><tr><td>a</td><td><table><tr><td>x</td><td>y</td></tr></table></td></tr></table>"), "| a | x y |\n| --- | --- |");
        assert_eq!(md("<table><tr><td>a<td><ul><li>b<li>c</ul>"), "| a | b c |\n| --- | --- |");
    }

    #[test]
    fn descarta_o_que_nao_e_conteudo() {
        assert_eq!(md("a<!-- <b>x</b> --><script>alert('<p>')</script><STYLE>p{}</STYLE><svg><text>t</text></svg>b"), "ab");
        assert_eq!(md("a<script>sem fim"), "a");
        assert_eq!(md("a<!-- sem fim"), "a");
        assert_eq!(md("<p title='a>b' data-x=\"<b>\">x</p>"), "x");
    }

    #[test]
    fn html_quebrado_nao_derruba() {
        assert_eq!(md("1 < 2 e 3 > 2 <"), "1 \\< 2 e 3 \\> 2 \\<");
        assert_eq!(md("a</ul></li></table></blockquote></b></a>b"), "a\n\nb");
        assert_eq!(md("oi <a href=\"sem fim"), "oi \\<a href=\"sem fim");
        assert_eq!(md(""), "");
        // Pedaços em toda combinação, inclusive cortados no meio: só não pode dar pânico.
        let parts = [
            "<ul>", "<ol start=9>", "<li class=ql-indent-3>", "</li>", "</ul>", "<table>", "<tr>", "<td colspan=9>", "</table>",
            "<pre>", "</pre>", "<b>", "</b>", "<a href=https://e.example/é>", "</a>", "<blockquote>", "</blockquote>", "é{", "&#xD800;",
            "<img src=https://e.example/é>", "<br>", "<h3>", "</h3>", "`", "<code>", "<!--", "-->", "<div class=ql-code-block-container>", "</div>",
        ];
        let mut seed = 7usize;
        for _ in 0..4000 {
            let mut html = String::new();
            for _ in 0..24 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
                html.push_str(parts[(seed >> 8) % parts.len()]);
            }
            md(&html);
            md(clip(&html, (seed >> 4) % html.len()));
        }
    }

    #[test]
    fn tamanho_e_tempo_com_teto() {
        let start = std::time::Instant::now();
        for part in [
            "<ul><li>", "<blockquote>", "<", "&", "<a \"", "<a x=\"", "<!--", "<script>", "</script", "<li>{</li>", "<table>", "<td>", "`",
            "<b>a", "<a href=https://e.example>", "http://", "http://&amp;lt;", "<ul><li>a", "<pre>", "\u{a0}", "[", "&a", "<ul><li>{", "<br>",
        ] {
            let out = md(&part.repeat(MAX_INPUT / part.len() + 1));
            assert!(out.len() < MAX_OUTPUT * 8, "{part}: {}", out.len());
        }
        assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
        // Um link longo repetido em cada linha não multiplica o tamanho.
        let link = format!("<a href=https://e.example/{}>", "a".repeat(4000));
        for part in ["x<br>", "<p>x", "x<img src=https://e.example>", "<table><td>x"] {
            assert!(md(&format!("{link}{}", part.repeat(50_000))).len() < MAX_OUTPUT * 3, "{part}");
        }
        assert_eq!(html_to_markdown_within("<p>aaaa</p><pre>b\nc\nd</pre><p>e</p>", 12), "aaaa\n\n```\nb\nc\n```\n\n…");
        assert!(html_to_markdown_within(&format!("<code>{}</code>", "a&lt;b&gt;".repeat(9000)), 50).ends_with('`'));
        let long = md(&"<p>palavra</p>".repeat(20_000));
        assert!(long.len() < MAX_OUTPUT + 64 && long.ends_with('…'));
        let code = md(&format!("<pre>{}</pre>", "linha\n".repeat(50_000)));
        assert!(code.len() < MAX_OUTPUT + 64 && code.ends_with("```\n\n…"), "{}", &code[code.len() - 20..]);
        assert_eq!(clip_markdown(" # a <b> "), "# a <b>");
        assert!(clip_markdown(&"é".repeat(MAX_OUTPUT)).len() <= MAX_OUTPUT + 3);
    }
}
