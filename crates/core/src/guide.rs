//! A documentação do app como fonte do assistente: busca por seção e leitura de uma página (ADR 0104). Puro, sem rede.
//!
//! - **O texto é o da versão que roda**: as páginas são embutidas na compilação (`build.rs`).
//! - **A resposta traz os links prontos**: `av:docs/<página>#<seção>` abre a documentação e `av:open/<tela>` abre a tela. O app só
//!   segue os dois formatos (`app/src/lib/app-links.ts`); a tela sai do `routes` do cabeçalho da página, e não de uma lista daqui.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Serialize;

static PAGES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/guide_pages.rs"));

const EXCERPT_CHARS: usize = 420;
/// O máximo de texto que `read` devolve; o que passar pede uma seção.
const PAGE_CHARS: usize = 14_000;
/// Palavras que não dizem o assunto da pergunta.
const COMMON: &[&str] = &[
    "a", "o", "as", "os", "um", "uma", "de", "da", "do", "das", "dos", "e", "em", "no", "na", "nos", "nas", "para", "pra", "por", "com", "sem",
    "que", "se", "eu", "meu", "minha", "como", "onde", "qual", "quais", "quando", "faco", "fazer", "posso", "quero", "ser", "ter", "tem", "isso",
    "the", "an", "of", "to", "in", "on", "for", "and", "or", "is", "are", "how", "do", "i", "my", "can", "what", "where", "when", "with", "it",
];

struct Section {
    page: usize,
    heading: String,
    text: &'static str,
    /// Título, palavras-chave e texto, já sem acento e em minúsculas.
    title_key: String,
    heading_key: String,
    text_key: String,
}

struct Page {
    path: &'static str,
    title: &'static str,
    /// As telas que a página explica, sem as que dependem de um id.
    routes: Vec<String>,
    body: &'static str,
}

struct Library {
    pages: Vec<Page>,
    sections: Vec<Section>,
}

static LIBRARY: LazyLock<Library> = LazyLock::new(|| {
    let mut library = Library { pages: Vec::new(), sections: Vec::new() };
    for (path, raw) in PAGES {
        let (head, body) = split_head(raw);
        let title = body.lines().find_map(|l| l.strip_prefix("# ")).unwrap_or(path).trim();
        let page = library.pages.len();
        let title_key = fold(&format!("{title} {}", list(head, "keywords").join(" ")));
        library.pages.push(Page { path, title, routes: list(head, "routes").into_iter().filter(|r| !r.contains('$')).collect(), body });
        for (heading, text) in sections(body) {
            library.sections.push(Section {
                page,
                // A abertura é o começo do assunto da página: vale pelo título.
                heading_key: fold(if heading.is_empty() { title } else { heading }),
                heading: heading.to_owned(),
                text,
                title_key: title_key.clone(),
                text_key: fold(text),
            });
        }
    }
    library
});

/// Um trecho que responde à busca.
#[derive(Debug, Serialize)]
pub struct Hit {
    pub page: &'static str,
    pub title: &'static str,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub section: &'static str,
    /// O link para a seção, pronto para a resposta.
    pub link: String,
    /// O link para a tela de que a página trata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    pub excerpt: String,
}

/// Uma página inteira, ou uma seção dela.
#[derive(Debug, Serialize)]
pub struct Reading {
    pub page: &'static str,
    pub title: &'static str,
    pub link: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<String>,
    pub text: String,
    /// As outras seções, quando o texto não coube inteiro.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<&'static str>,
}

/// Minúsculas e sem acento, para a busca não depender de como a pessoa escreve.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

/// A âncora de um título, no formato que a central de documentação entende.
fn slug(heading: &str) -> String {
    let folded = fold(heading);
    folded.split(|c: char| !c.is_ascii_alphanumeric()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
}

fn split_head(raw: &'static str) -> (&'static str, &'static str) {
    let Some(rest) = raw.strip_prefix("---\n").or_else(|| raw.strip_prefix("---\r\n")) else { return ("", raw) };
    match rest.find("\n---") {
        Some(end) => (&rest[..end], rest[end + 4..].trim_start_matches(['\r', '\n'])),
        None => ("", raw),
    }
}

/// Uma lista do cabeçalho, escrita numa linha só (`routes: ["/bots"]`).
fn list(head: &str, field: &str) -> Vec<String> {
    let line = head.lines().find_map(|l| l.strip_prefix(field)?.strip_prefix(':'));
    line.map(|l| l.trim().trim_matches(['[', ']']).split(',').map(|i| i.trim().trim_matches(['"', '\'']).to_owned()).filter(|i| !i.is_empty()).collect())
        .unwrap_or_default()
}

/// As seções de uma página (`##` e `###`), com a abertura primeiro. Um `#` dentro de um bloco de código não é título.
fn sections(body: &'static str) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    let (mut heading, mut start, mut at, mut fenced) = ("", 0, 0, false);
    for line in body.split_inclusive('\n') {
        let text = line.trim_end();
        if text.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced && let Some(next) = text.strip_prefix("## ").or_else(|| text.strip_prefix("### ")) {
            out.push((heading, body[start..at].trim()));
            (heading, start) = (next.trim(), at + line.len());
        }
        at += line.len();
    }
    out.push((heading, body[start..].trim()));
    out.retain(|(heading, text)| !(heading.is_empty() && text.is_empty()));
    out
}

fn doc_link(path: &str, heading: &str) -> String {
    if heading.is_empty() { format!("av:docs/{path}") } else { format!("av:docs/{path}#{}", slug(heading)) }
}

fn open_link(route: &str) -> String {
    format!("av:open{route}")
}

/// O trecho em volta da primeira palavra achada.
fn excerpt(section: &Section, terms: &[String]) -> String {
    let found = terms.iter().filter_map(|t| section.text_key.find(t.as_str())).min().unwrap_or(0);
    // `fold` troca letra por letra: a posição em caracteres é a mesma nos dois textos.
    let before = section.text_key[..found].chars().count();
    let from = before.saturating_sub(EXCERPT_CHARS / 4);
    let piece: String = section.text.chars().skip(from).take(EXCERPT_CHARS).collect();
    let more = section.text.chars().count() > from + EXCERPT_CHARS;
    format!("{}{}{}", if from > 0 { "…" } else { "" }, piece.trim(), if more { "…" } else { "" })
}

/// As seções que melhor respondem à pergunta, no máximo duas por página.
pub fn search(query: &str, limit: usize) -> Vec<Hit> {
    let library = &*LIBRARY;
    let folded = fold(query);
    let mut terms: Vec<String> = Vec::new();
    for word in folded.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1 && !COMMON.contains(w)) {
        // Só o começo da palavra: "agendo" acha "agendamento", e o plural acha o singular.
        let term: String = word.chars().take(word.chars().count().saturating_sub(3).max(5)).collect();
        if !terms.contains(&term) {
            terms.push(term);
        }
    }
    if terms.is_empty() {
        return Vec::new();
    }
    let total = library.sections.len() as f64;
    // A palavra que está em toda parte pesa pouco.
    let weights: Vec<f64> = terms
        .iter()
        .map(|t| {
            let with = library.sections.iter().filter(|s| s.text_key.contains(t.as_str()) || s.heading_key.contains(t.as_str()) || s.title_key.contains(t.as_str())).count();
            (total / (with as f64 + 1.0)).ln().max(0.1)
        })
        .collect();
    let mut found: Vec<(f64, &Section)> = library
        .sections
        .iter()
        .filter_map(|section| {
            let (mut score, mut matched) = (0.0, 0);
            for (term, weight) in terms.iter().zip(&weights) {
                let times = section.text_key.matches(term.as_str()).take(4).count() as f64;
                let points = times
                    + if section.heading_key.contains(term.as_str()) { 6.0 } else { 0.0 }
                    + if section.title_key.contains(term.as_str()) { 5.0 } else { 0.0 };
                if points > 0.0 {
                    matched += 1;
                    score += points * weight;
                }
            }
            // Quem casa mais palavras da pergunta vem antes; o guia vem antes da referência, que é mais seca.
            let guide = if library.pages[section.page].path.starts_with("guias/") { 1.25 } else { 1.0 };
            (matched > 0).then_some((score * guide * (matched as f64 / terms.len() as f64), section))
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut by_page: HashMap<usize, usize> = HashMap::new();
    found
        .into_iter()
        .filter(|(_, section)| {
            let seen = by_page.entry(section.page).or_default();
            *seen += 1;
            *seen <= 2
        })
        .take(limit)
        .map(|(_, section)| {
            let page = &library.pages[section.page];
            Hit {
                page: page.path,
                title: page.title,
                section: section_heading(section),
                link: doc_link(page.path, &section.heading),
                open: page.routes.first().map(|r| open_link(r)),
                excerpt: excerpt(section, &terms),
            }
        })
        .collect()
}

fn section_heading(section: &'static Section) -> &'static str {
    &section.heading
}

/// Lê uma página pelo caminho (`guias/app/bots.md`), ou só uma seção dela, pelo título ou pela âncora.
pub fn read(path: &str, section: Option<&str>) -> Result<Reading, String> {
    let library = &*LIBRARY;
    let wanted = path.trim().trim_start_matches("av:docs/").trim_start_matches("docs/").trim_start_matches('/');
    let (wanted, anchor) = wanted.split_once('#').map_or((wanted, None), |(page, anchor)| (page, Some(anchor)));
    let index = library
        .pages
        .iter()
        .position(|p| p.path == wanted)
        .ok_or_else(|| format!("a página {wanted} não existe: use o `page` que `guide_search` devolveu"))?;
    let page = &library.pages[index];
    let open = page.routes.iter().map(|r| open_link(r)).collect();
    let inside: Vec<&'static Section> = library.sections.iter().filter(|s| s.page == index).collect();
    let titles = || inside.iter().map(|s| section_heading(s)).filter(|h| !h.is_empty()).collect::<Vec<_>>();
    if let Some(wanted) = section.or(anchor).map(slug).filter(|s| !s.is_empty()) {
        let found = inside.iter().find(|s| slug(&s.heading) == wanted).ok_or_else(|| format!("a página não tem essa seção. As que tem: {}", titles().join("; ")))?;
        return Ok(Reading { page: page.path, title: page.title, link: doc_link(page.path, &found.heading), open, text: clip(found.text), sections: Vec::new() });
    }
    let long = page.body.chars().count() > PAGE_CHARS;
    Ok(Reading { page: page.path, title: page.title, link: doc_link(page.path, ""), open, text: clip(page.body), sections: if long { titles() } else { Vec::new() } })
}

fn clip(text: &str) -> String {
    if text.chars().count() <= PAGE_CHARS {
        return text.to_owned();
    }
    let cut: String = text.chars().take(PAGE_CHARS).collect();
    format!("{cut}\n\n[texto cortado: leia o resto por `section`]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pergunta_acha_a_pagina_do_assunto_com_os_links() {
        for (question, page) in [
            ("como agendo uma tarefa para toda segunda?", "guias/app/agendamentos.md"),
            ("como crio um workflow", "guias/app/workflows.md"),
            ("instalar plugin pela loja", "guias/app/loja.md"),
            ("limite de subtarefas", "guias/orquestracao.md"),
        ] {
            let hits = search(question, 6);
            assert!(hits.iter().any(|h| h.page == page), "{question}: {:?}", hits.iter().map(|h| (h.page, h.section)).collect::<Vec<_>>());
        }
        let hit = search("agendamentos", 1).remove(0);
        assert_eq!(hit.open.as_deref(), Some("av:open/schedules"));
        assert!(hit.link.starts_with("av:docs/guias/app/agendamentos.md"), "{}", hit.link);
    }

    #[test]
    fn acento_e_maiuscula_nao_mudam_a_busca_e_pergunta_vazia_nao_acha_nada() {
        let pages = |q: &str| search(q, 5).into_iter().map(|h| h.link).collect::<Vec<_>>();
        assert_eq!(pages("Notificações"), pages("notificacoes"));
        assert!(search("como faço para o", 5).is_empty());
        assert!(search("", 5).is_empty());
    }

    #[test]
    fn le_a_pagina_ou_a_secao_e_explica_o_que_nao_existe() {
        let hit = search("agendamentos", 5).into_iter().find(|h| !h.section.is_empty()).unwrap();
        let by_title = read(hit.page, Some(hit.section)).unwrap();
        let by_link = read(&hit.link, None).unwrap();
        assert_eq!(by_title.text, by_link.text);
        assert!(read("guias/app/bots.md", None).unwrap().text.contains("# "));
        assert!(read("../segredo.md", None).unwrap_err().contains("guide_search"));
        assert!(read("guias/app/bots.md", Some("não existe")).unwrap_err().contains("As que tem"));
    }

    #[test]
    fn titulo_dentro_de_codigo_nao_abre_secao_e_o_adr_fica_de_fora() {
        let found = sections("# A\n\nabre\n```sh\n## nada\n```\n## B\ntexto\n");
        assert_eq!(found.iter().map(|s| s.0).collect::<Vec<_>>(), ["", "B"]);
        assert!(PAGES.iter().all(|(path, _)| !path.starts_with("contribuir/")));
    }
}
