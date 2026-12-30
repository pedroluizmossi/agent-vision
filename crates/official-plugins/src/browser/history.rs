//! As páginas visitadas, para a tela inicial e as sugestões da barra de endereço. Ficam na pasta de dados do plugin, que só o dono lê,
//! ao lado do perfil com os logins. Os agents não as veem.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

const FILE: &str = "history.json";
const MAX_PAGES: usize = 500;

#[derive(Debug, Clone, PartialEq)]
struct Page {
    url: String,
    title: String,
    /// Em segundos desde 1970.
    at: u64,
    visits: u64,
}

#[derive(Default)]
pub(super) struct History {
    /// Da mais recente para a mais antiga. "None": ainda não foi lido do disco.
    pages: Option<Vec<Page>>,
}

fn page_of(item: &Value) -> Option<Page> {
    Some(Page {
        url: item["url"].as_str()?.to_owned(),
        title: item["title"].as_str().unwrap_or_default().to_owned(),
        at: item["at"].as_u64().unwrap_or(0),
        visits: item["visits"].as_u64().unwrap_or(1),
    })
}

fn json_of(page: &Page) -> Value {
    json!({ "url": page.url, "title": page.title, "at": page.at, "visits": page.visits })
}

impl History {
    fn pages(&mut self, dir: &Path) -> &mut Vec<Page> {
        self.pages.get_or_insert_with(|| {
            let saved = std::fs::read_to_string(dir.join(FILE)).ok().and_then(|text| serde_json::from_str::<Vec<Value>>(&text).ok());
            saved.unwrap_or_default().iter().filter_map(page_of).take(MAX_PAGES).collect()
        })
    }

    /// Devolve o arquivo novo, ou "None" se nada muda. A mesma página, só com o título novo, não conta outra visita.
    pub(super) fn visit(&mut self, dir: &Path, url: &str, title: &str) -> Option<String> {
        // O fim depois de "#" quase sempre é um ponto da mesma página.
        let url = url.split('#').next().unwrap_or_default();
        if !(url.starts_with("http://") || url.starts_with("https://")) || url.len() > super::MAX_URL {
            return None;
        }
        let title: String = title.chars().take(super::MAX_TITLE).collect();
        let pages = self.pages(dir);
        let old = pages.iter().position(|page| page.url == url);
        if old == Some(0) && (title.is_empty() || pages[0].title == title) {
            return None;
        }
        let before = old.map(|at| pages.remove(at));
        let visits = before.as_ref().map_or(0, |page| page.visits) + u64::from(old != Some(0));
        let title = if title.is_empty() { before.map(|page| page.title).unwrap_or_default() } else { title };
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
        pages.insert(0, Page { url: url.to_owned(), title, at, visits });
        pages.truncate(MAX_PAGES);
        Some(json!(pages.iter().map(json_of).collect::<Vec<_>>()).to_string())
    }

    /// As que têm todas as palavras de "query" no endereço ou no título. Com busca, as mais visitadas vêm antes.
    pub(super) fn find(&mut self, dir: &Path, query: &str, limit: usize) -> Vec<Value> {
        let query = query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let mut found: Vec<&Page> = self.pages(dir).iter().filter(|page| {
            let text = format!("{} {}", page.url, page.title).to_lowercase();
            words.iter().all(|word| text.contains(word))
        }).collect();
        if !words.is_empty() {
            found.sort_by_key(|page| std::cmp::Reverse(page.visits));
        }
        found.into_iter().take(limit).map(json_of).collect()
    }

    pub(super) fn clear(&mut self, dir: &Path) -> std::io::Result<()> {
        self.pages = Some(Vec::new());
        match std::fs::remove_file(dir.join(FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

pub(super) fn file(dir: &Path) -> std::path::PathBuf {
    dir.join(FILE)
}

#[test]
fn a_mesma_pagina_nao_se_repete_e_a_busca_poe_as_mais_visitadas_antes() {
    let dir = Path::new("/nao/existe");
    let mut history = History::default();
    history.visit(dir, "https://a.com/x#topo", "A").unwrap();
    assert_eq!(history.visit(dir, "https://a.com/x", ""), None);
    history.visit(dir, "https://a.com/x", "A de verdade").unwrap();
    history.visit(dir, "https://a.com/outra", "Outra").unwrap();
    history.visit(dir, "https://a.com/x", "").unwrap();
    history.visit(dir, "https://a.com/outra2", "Outra").unwrap();
    for bad in ["about:blank", "data:text/html,x", "file:///etc/passwd"] {
        assert_eq!(history.visit(dir, bad, ""), None);
    }
    let urls = |list: Vec<Value>| list.iter().map(|p| p["url"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(urls(history.find(dir, "", 2)), ["https://a.com/outra2", "https://a.com/x"]);
    let found = history.find(dir, "A.com VERDADE", 5);
    assert_eq!((found.len(), &found[0]["visits"], &found[0]["title"]), (1, &json!(2), &json!("A de verdade")));
    assert_eq!(urls(history.find(dir, "a.com", 5))[0], "https://a.com/x");
    history.clear(dir).unwrap();
    assert!(history.find(dir, "", 5).is_empty());
}
