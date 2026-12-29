//! As regras de endereço que um provedor declara (`[provides]` do manifesto): como reconhecer um remote do git, um
//! link de pull request ou issue, e onde moram os itens dele. Puro: nada aqui fala com o plugin nem com a rede.
//!
//! # Regras
//!
//! - **O core não conhece serviço nenhum pelo nome.** `github.com` e `dev.azure.com` só existem nos manifestos.
//! - **Um padrão é um host e um caminho**, com `{nome}` no lugar de um pedaço. No host, `{nome}` é um rótulo entre
//!   pontos, e `*` sozinho é qualquer host. No caminho, é um segmento inteiro; `{number}` e `{id}` pedem só dígitos.
//! - **O endereço é texto de terceiros**: cada pedaço capturado é conferido ([`valid_part`]) antes de valer.
//! - **Vale a primeira regra que casa**, na ordem dos provedores: os oficiais vêm antes, e um plugin de fora não toma
//!   um host que já é deles.
//! - **As regras valem com o plugin desligado**: um vínculo guardado continua sendo do mesmo lugar.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

use crate::integrations::ProviderId;

/// O tamanho de um pedaço capturado.
const MAX_PART: usize = 100;
/// Quantas regras de cada tipo um manifesto declara.
pub const MAX_RULES: usize = 32;
const MAX_PATTERN: usize = 200;

type Parts = BTreeMap<String, String>;

/// O remote do git de um repositório.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(deny_unknown_fields)]
pub struct RemoteRule {
    pub host: String,
    pub path: String,
    /// O host que vale para o repositório, quando o do endereço é só o do SSH.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub canonical: Option<String>,
    #[serde(default = "owner")]
    pub owner: String,
    #[serde(default = "repo")]
    pub repo: String,
    /// Nome curto para a tela.
    #[serde(default = "label")]
    pub label: String,
    /// A página no navegador.
    #[serde(default = "web")]
    pub web: String,
}

fn owner() -> String {
    "{owner}".into()
}
fn repo() -> String {
    "{repo}".into()
}
fn label() -> String {
    "{owner}/{repo}".into()
}
fn web() -> String {
    "https://{host}/{owner}/{repo}".into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "ConversationLinkKind")]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Pull,
    Issue,
}

/// O endereço de um pull request ou de uma issue, com `{number}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(deny_unknown_fields)]
pub struct LinkRule {
    pub kind: LinkKind,
    pub host: String,
    pub path: String,
    #[serde(default = "owner")]
    pub owner: String,
    #[serde(default = "repo")]
    pub repo: String,
    /// O endereço a partir de `{host}`, `{owner}`, `{repo}` e `{number}`. Vazio: o host e o caminho da regra.
    #[serde(default)]
    pub web: String,
}

/// Onde moram os itens de um endereço: o repositório, a organização. O mesmo número em outro lugar é outro item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(deny_unknown_fields)]
pub struct PlaceRule {
    pub host: String,
    /// O começo do caminho; o resto do endereço não importa.
    pub path: String,
    /// Os começos de endereço equivalentes, com `/` no fim. O primeiro é a chave do lugar.
    pub homes: Vec<String>,
    /// Os endereços de um item, com `{id}`: um caminho inteiro, ou `?parâmetro={id}`.
    #[serde(default)]
    pub items: Vec<String>,
}

/// O comando que cria um pull request ou uma issue, para ligar à conversa o que o agent criou.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(deny_unknown_fields)]
pub struct CreatorRule {
    pub kind: LinkKind,
    pub command: String,
}

/// As regras de um provedor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct UrlRules {
    pub remotes: Vec<RemoteRule>,
    pub links: Vec<LinkRule>,
    pub places: Vec<PlaceRule>,
    pub creators: Vec<CreatorRule>,
    /// Pull requests e issues têm cada um a sua numeração (no GitLab, `!5` e `#5` são coisas diferentes).
    pub separate_numbers: bool,
}

/// O repositório de um remote.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Remote {
    pub provider: ProviderId,
    /// Em minúsculas.
    pub host: String,
    /// O que vem antes do nome; pode ter mais de um pedaço (`org/projeto`).
    pub owner: String,
    pub repo: String,
    pub label: String,
    pub url: String,
}

/// Um pull request ou uma issue reconhecida num texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundLink {
    pub provider: ProviderId,
    pub kind: LinkKind,
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub number: u32,
}

/// Um pedaço de endereço que pode ir a um caminho de API, a um comando ou à tela.
pub fn valid_part(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= MAX_PART
        && !matches!(part, "." | "..")
        && !part.starts_with('-')
        && !part.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | '?' | '#' | '"' | '<' | '>' | '{' | '}' | '$' | '*' | '|' | '`'))
}

pub(crate) fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes[at] == b'%').then(|| bytes.get(at + 1..at + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
        out
    })
}

fn capture(pattern: &str) -> Option<&str> {
    pattern.strip_prefix('{')?.strip_suffix('}')
}

/// Casa o host e devolve os pedaços, com `host` entre eles.
fn match_host(pattern: &str, host: &str) -> Option<Parts> {
    let mut parts = Parts::from([("host".to_owned(), host.to_owned())]);
    if pattern == "*" {
        return Some(parts);
    }
    let (wanted, found) = (pattern.split('.').collect::<Vec<_>>(), host.split('.').collect::<Vec<_>>());
    if wanted.len() != found.len() {
        return None;
    }
    for (wanted, found) in wanted.iter().zip(found) {
        match capture(wanted) {
            Some(name) if valid_part(found) => drop(parts.insert(name.to_owned(), found.to_owned())),
            Some(_) => return None,
            None if !wanted.eq_ignore_ascii_case(found) => return None,
            None => {}
        }
    }
    Some(parts)
}

/// Casa o caminho. `prefix`: sobra de segmentos no fim é aceita.
fn match_path(pattern: &str, path: &str, prefix: bool, parts: &mut Parts) -> bool {
    let wanted: Vec<&str> = pattern.split('/').filter(|p| !p.is_empty()).collect();
    let found: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if found.len() < wanted.len() || (!prefix && found.len() != wanted.len()) {
        return false;
    }
    wanted.iter().zip(found).all(|(wanted, found)| match capture(wanted) {
        Some(name @ ("number" | "id")) => {
            // `7,` e `7)` num texto ainda são o número 7; `7abc` não é.
            let digits = found.bytes().take_while(u8::is_ascii_digit).count();
            let clean = found[digits..].chars().next().is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '-' | '_'));
            let ok = (1..=20).contains(&digits) && clean;
            if ok {
                parts.insert(name.to_owned(), found[..digits].to_owned());
            }
            ok
        }
        Some(name) => {
            let found = decode(found);
            valid_part(&found) && {
                parts.insert(name.to_owned(), found);
                true
            }
        }
        None => wanted.eq_ignore_ascii_case(found),
    })
}

fn fill(template: &str, parts: &Parts, escape: bool) -> String {
    let mut out = template.to_owned();
    for (name, value) in parts {
        let value = if escape && name != "host" { encode(value) } else { value.clone() };
        out = out.replace(&format!("{{{name}}}"), &value);
    }
    out
}

/// Host e caminho de um endereço HTTPS ou de um remote do git (URL ou o formato do scp), sem usuário nem porta.
fn split_url(url: &str) -> Option<(String, &str)> {
    let url = url.trim();
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => {
            let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
            (authority.rsplit('@').next()?.split(':').next()?, path)
        }
        // O usuário é opcional (`github.com:dono/repo.git` usa o da config do ssh).
        None => {
            let (authority, path) = url.split_once(':')?;
            (authority.rsplit('@').next()?, path)
        }
    };
    (!host.is_empty()).then(|| (host.to_ascii_lowercase(), path))
}

impl UrlRules {
    /// Acrescenta os hosts da configuração do provedor (um servidor próprio): cada um repete as regras do primeiro host.
    pub fn with_hosts(mut self, hosts: &[String]) -> Self {
        let Some(main) = self.remotes.first().map(|r| r.host.clone()) else { return self };
        let valid = |host: &&String| {
            // Um rótulo só (`https://github/time/app`) vale: é um servidor da intranet que o usuário escreveu.
            host.len() <= 253 && host.split('.').all(|l| valid_part(l) && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        };
        for host in hosts.iter().filter(valid).take(MAX_RULES) {
            let remotes: Vec<_> = self.remotes.iter().filter(|r| r.host == main).map(|r| RemoteRule { host: host.clone(), ..r.clone() }).collect();
            let links: Vec<_> = self.links.iter().filter(|r| r.host == main).map(|r| LinkRule { host: host.clone(), ..r.clone() }).collect();
            self.remotes.extend(remotes);
            self.links.extend(links);
        }
        self
    }

    /// Confere o que veio de um manifesto de fora.
    pub fn validate(&self) -> Result<(), String> {
        let hosts = self.remotes.iter().map(|r| &r.host).chain(self.links.iter().map(|r| &r.host)).chain(self.places.iter().map(|r| &r.host));
        for host in hosts {
            let literal = host.split('.').filter(|l| capture(l).is_none()).count();
            let ok = host.len() <= MAX_PATTERN && host.split('.').all(|l| capture(l).is_some_and(valid_part) || valid_part(l)) && literal >= 2;
            if !ok {
                return Err(format!("host inválido em `provides`: {}", host.chars().take(80).collect::<String>()));
            }
        }
        let texts = self.remotes.iter().flat_map(|r| [&r.path, &r.owner, &r.repo, &r.label, &r.web])
            .chain(self.links.iter().flat_map(|r| [&r.path, &r.owner, &r.repo]))
            .chain(self.places.iter().flat_map(|r| r.homes.iter().chain(&r.items).chain([&r.path])))
            .chain(self.creators.iter().map(|r| &r.command));
        if texts.into_iter().any(|t| t.len() > MAX_PATTERN || t.chars().any(char::is_control)) {
            return Err("texto longo demais ou com caractere de controle em `provides`".into());
        }
        if [self.remotes.len(), self.links.len(), self.places.len(), self.creators.len()].into_iter().any(|n| n > MAX_RULES) {
            return Err(format!("`provides` aceita até {MAX_RULES} regras de cada tipo"));
        }
        if self.places.iter().any(|p| p.homes.is_empty() || p.homes.iter().any(|h| !h.starts_with("https://") || !h.ends_with('/'))) {
            return Err("cada `homes` de `provides.places` começa com https:// e termina com /".into());
        }
        if self.remotes.iter().any(|r| !r.web.starts_with("https://")) {
            return Err("`web` de `provides.remotes` precisa começar com https://".into());
        }
        Ok(())
    }
}

/// As regras de um provedor registrado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registered {
    pub provider: ProviderId,
    pub rules: UrlRules,
}

static RULES: RwLock<Option<Arc<Vec<Registered>>>> = RwLock::new(None);

/// Troca as regras em vigor: quem hospeda os provedores chama na subida e quando a lista muda.
pub fn register(rules: Vec<Registered>) {
    *RULES.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(rules));
}

fn current() -> Arc<Vec<Registered>> {
    if let Some(rules) = RULES.read().unwrap_or_else(|e| e.into_inner()).clone() {
        return rules;
    }
    #[cfg(test)]
    {
        register(super::testing::official());
        current()
    }
    #[cfg(not(test))]
    Arc::default()
}

/// Lê o endereço de um remote do git (HTTPS, SSH ou o formato do scp).
pub fn parse_remote(url: &str) -> Option<Remote> {
    let (host, path) = split_url(url)?;
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    current().iter().find_map(|registered| {
        registered.rules.remotes.iter().find_map(|rule| {
            let mut parts = match_host(&rule.host, &host)?;
            if !match_path(&rule.path, path, false, &mut parts) {
                return None;
            }
            if let Some(canonical) = &rule.canonical {
                parts.insert("host".into(), fill(canonical, &parts, false).to_ascii_lowercase());
            }
            Some(Remote {
                provider: registered.provider.clone(),
                host: parts["host"].clone(),
                owner: fill(&rule.owner, &parts, false),
                repo: fill(&rule.repo, &parts, false),
                label: fill(&rule.label, &parts, false),
                url: fill(&rule.web, &parts, true),
            })
        })
    })
}

/// O link do começo de `url` (`host/caminho`, sem esquema).
fn link_at(url: &str, rules: &[Registered]) -> Option<FoundLink> {
    let (host, path) = url.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let path = path.split(['?', '#']).next()?;
    rules.iter().find_map(|registered| {
        registered.rules.links.iter().find_map(|rule| {
            let mut parts = match_host(&rule.host, host)?;
            if !match_path(&rule.path, path, true, &mut parts) {
                return None;
            }
            Some(FoundLink {
                provider: registered.provider.clone(),
                kind: rule.kind,
                host: host.to_owned(),
                owner: fill(&rule.owner, &parts, false),
                repo: fill(&rule.repo, &parts, false),
                number: parts.get("number")?.parse().ok().filter(|n| *n > 0)?,
            })
        })
    })
}

fn in_host(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '-' | '_')
}

/// Os pull requests e issues citados num texto, na ordem, sem repetir.
pub fn links_in(text: &str) -> Vec<FoundLink> {
    let rules = current();
    let mut found: Vec<FoundLink> = Vec::new();
    let mut from = 0;
    while let Some(slash) = text[from..].find('/').map(|at| at + from) {
        from = slash + 1;
        // O host é o que vem colado antes da barra; `https://` tem uma barra antes e não conta.
        let start = text[..slash].char_indices().rev().take_while(|(_, c)| in_host(*c)).last().map_or(slash, |(at, _)| at);
        if !text[start..slash].contains('.') {
            continue;
        }
        let end = text[slash..].find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`')).map_or(text.len(), |at| at + slash);
        if let Some(link) = link_at(&text[start..end], &rules)
            && !found.contains(&link)
        {
            found.push(link);
        }
    }
    found
}

/// O endereço inteiro é um link: um texto que só contém ele.
pub fn parse_link(url: &str) -> Option<FoundLink> {
    let url = url.trim();
    let lower = url.get(..8.min(url.len()))?.to_ascii_lowercase();
    let rest = if lower.starts_with("https://") { &url[8..] } else if lower.starts_with("http://") { &url[7..] } else { url };
    if rest.contains("://") || rest.contains(char::is_whitespace) {
        return None;
    }
    link_at(rest, &current())
}

/// O endereço de um pull request ou de uma issue; vazio se o provedor não declara um.
pub fn link_url(provider: &ProviderId, kind: LinkKind, host: &str, owner: &str, repo: &str, number: u32) -> String {
    let rules = current();
    let rule = rules.iter().filter(|r| r.provider == *provider).flat_map(|r| &r.rules.links).find(|r| r.kind == kind && match_host(&r.host, host).is_some());
    let Some(rule) = rule else { return String::new() };
    let owner = owner.split('/').map(encode).collect::<Vec<_>>().join("/");
    let template = if rule.web.is_empty() { format!("https://{{host}}/{}", rule.path) } else { rule.web.clone() };
    [("host", host), ("owner", &owner), ("repo", &encode(repo)), ("number", &number.to_string())]
        .into_iter()
        .fold(template, |out, (name, value)| out.replace(&format!("{{{name}}}"), value))
}

/// O provedor numera pull requests e issues em separado.
pub fn separate_numbers(provider: &ProviderId) -> bool {
    current().iter().any(|r| r.provider == *provider && r.rules.separate_numbers)
}

/// Os comandos que criam um pull request ou uma issue.
pub fn creators() -> Vec<CreatorRule> {
    current().iter().flat_map(|r| r.rules.creators.iter().cloned()).collect()
}

/// Pedaços de texto que aparecem num evento com um link ou com uma criação, para o banco filtrar.
pub fn link_hints() -> Vec<String> {
    let rules = current();
    let hosts = rules.iter().flat_map(|r| r.rules.links.iter()).map(|rule| {
        let literal: Vec<&str> = rule.host.split('.').filter(|l| capture(l).is_none()).collect();
        format!("{}/", literal.join("."))
    });
    // O comando pode ter opções no meio (`gh -R x pr create`): basta o fim dele.
    let commands = rules.iter().flat_map(|r| r.rules.creators.iter()).map(|c| c.command.split_once(' ').map_or(c.command.as_str(), |(_, rest)| rest).to_owned());
    let mut out: Vec<String> = hosts.chain(commands).chain(["create_pull_request".into(), "create_issue".into(), "issue_write".into()]).collect();
    out.sort();
    out.dedup();
    out
}

/// Onde moram os itens de um endereço do provedor: os começos equivalentes, em minúsculas e com `/` no fim.
pub fn item_home(provider: &ProviderId, url: &str) -> Option<Vec<String>> {
    let url = url.trim().to_lowercase();
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    let path = path.split(['?', '#']).next().unwrap_or_default();
    current().iter().filter(|r| r.provider == *provider).find_map(|registered| {
        registered.rules.places.iter().find_map(|rule| {
            let mut parts = match_host(&rule.host, host)?;
            match_path(&rule.path, path, true, &mut parts).then(|| rule.homes.iter().map(|home| fill(home, &parts, true).to_lowercase()).collect())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconhece_remotes_https_ssh_e_scp_dos_provedores() {
        let remote = |url: &str| parse_remote(url).map(|r| (r.provider.to_string(), r.host, r.owner, r.repo, r.label, r.url));
        let github = |host: &str| {
            Some(("github".into(), host.to_owned(), "dono".into(), "app".into(), "dono/app".into(), format!("https://{host}/dono/app")))
        };
        for url in ["https://github.com/dono/app.git", "https://x@github.com/dono/app", "git@github.com:dono/app.git", "github.com:dono/app", "ssh://git@github.com:22/dono/app.git/"] {
            assert_eq!(remote(url), github("github.com"), "{url}");
        }
        assert_eq!(remote("tenant@tenant.ghe.com:dono/app.git"), github("tenant.ghe.com"));
        let azure = Some((
            "azure_devops".into(), "dev.azure.com".into(), "org/Meu Projeto".into(), "app".into(), "org/Meu Projeto".into(),
            "https://dev.azure.com/org/Meu%20Projeto/_workitems".into(),
        ));
        for url in ["https://org@dev.azure.com/org/Meu%20Projeto/_git/app", "git@ssh.dev.azure.com:v3/org/Meu%20Projeto/app", "org@vs-ssh.visualstudio.com:v3/org/Meu%20Projeto/app"] {
            assert_eq!(remote(url), azure, "{url}");
        }
        let old = Some((
            "azure_devops".into(), "org.visualstudio.com".into(), "Projeto".into(), "app".into(), "org/Projeto".into(),
            "https://org.visualstudio.com/Projeto/_workitems".into(),
        ));
        assert_eq!(remote("https://org.visualstudio.com/Projeto/_git/app"), old);
        assert_eq!(remote("https://org.visualstudio.com/DefaultCollection/Projeto/_git/app"), old);
        for url in ["https://gitlab.com/dono/app", "https://github.com/dono", "https://github.com/a/b/c", "https://github.com/../app", "https://git.empresa.com/a/b", "", "github.com"] {
            assert_eq!(remote(url), None, "{url}");
        }
    }

    #[test]
    fn host_proprio_repete_as_regras_do_principal_e_recusa_o_que_nao_e_host() {
        let github = super::super::testing::official().remove(0);
        let rules = github.rules.with_hosts(&["git.empresa.com".into(), "local".into(), "a b.com".into(), "x/y.com".into()]);
        let hosts: Vec<&str> = rules.remotes.iter().map(|r| r.host.as_str()).collect();
        assert_eq!(hosts, ["github.com", "{tenant}.ghe.com", "ssh.github.com", "git.empresa.com", "local"], "o da intranet pode ter um nome só");
        assert_eq!(rules.links.iter().filter(|r| r.host == "git.empresa.com").count(), 2);
    }

    #[test]
    fn acha_links_no_texto_e_recusa_os_parecidos() {
        let text = "veja https://github.com/acme/app/pull/12/files, (github.com/Outro/lib.rs/issues/7#issuecomment-1) e \
            https://www.github.com/acme/app/pull/12. Não: https://api.github.com/acme/app/pull/1 https://meugithub.com/a/b/pull/2 \
            https://github.com/acme/app/pull/new/branch https://github.com/acme/app/pull/3abc https://github.com/acme/app/pull/0 \
            https://github.com/-x/app/pull/4 https://gitlab.com/acme/app/pull/5 github.com/ ação/ñ";
        let found: Vec<String> = links_in(text).iter().map(|l| format!("{:?} {}/{}#{}", l.kind, l.owner, l.repo, l.number)).collect();
        assert_eq!(found, ["Pull acme/app#12", "Issue Outro/lib.rs#7"]);
        assert_eq!(parse_link("HTTPS://github.com/acme/app/pull/12?w=1").unwrap().number, 12);
        assert!(parse_link("https://github.com/acme/app").is_none());
        assert!(parse_link("ftp://github.com/acme/app/pull/1").is_none());
    }

    #[test]
    fn links_do_azure_devops_voltam_ao_mesmo_endereco() {
        let azure = ProviderId::new("azure_devops").unwrap();
        for (url, owner, repo, canonical) in [
            ("https://dev.azure.com/org/Meu%20Projeto/_git/app/pullrequest/7?_a=files", "org/Meu Projeto", "app", "https://dev.azure.com/org/Meu%20Projeto/_git/app/pullrequest/7"),
            ("https://dev.azure.com/org/_git/app/pullrequest/7", "org/app", "app", "https://dev.azure.com/org/app/_git/app/pullrequest/7"),
            ("https://org.visualstudio.com/DefaultCollection/P/_git/app/pullrequest/7", "P", "app", "https://org.visualstudio.com/P/_git/app/pullrequest/7"),
            ("https://org.visualstudio.com/_git/app/pullrequest/7", "app", "app", "https://org.visualstudio.com/app/_git/app/pullrequest/7"),
            ("https://dev.azure.com/org/P/_workitems/edit/7/", "org/P", "P", "https://dev.azure.com/org/P/_workitems/edit/7"),
            ("https://org.visualstudio.com/P/_workitems/edit/7", "P", "P", "https://org.visualstudio.com/P/_workitems/edit/7"),
        ] {
            let link = parse_link(url).unwrap_or_else(|| panic!("{url}"));
            assert_eq!((&link.provider, link.owner.as_str(), link.repo.as_str(), link.number), (&azure, owner, repo, 7), "{url}");
            assert_eq!(link.kind == LinkKind::Issue, url.contains("_workitems"), "{url}");
            assert_eq!(link_url(&azure, link.kind, &link.host, &link.owner, &link.repo, 7), canonical, "{url}");
            // O remote do repositório e o link do PR falam do mesmo lugar.
            if link.kind == LinkKind::Pull {
                let remote = parse_remote(url.split("/pullrequest/").next().unwrap()).unwrap();
                assert_eq!((remote.host, remote.owner, remote.repo), (link.host, link.owner, link.repo), "{url}");
            }
        }
        assert!(separate_numbers(&azure), "o PR 7 e o work item 7 são coisas diferentes");
    }

    #[test]
    fn o_lugar_do_item_e_o_repositorio_ou_a_organizacao() {
        let (github, azure) = (ProviderId::new("github").unwrap(), ProviderId::new("azure_devops").unwrap());
        assert_eq!(item_home(&github, "https://github.com/Dono/App/issues/1").unwrap(), ["https://github.com/dono/app/"]);
        assert_eq!(item_home(&github, "https://git.empresa.com/dono/app").unwrap(), ["https://git.empresa.com/dono/app/"]);
        let homes = ["https://dev.azure.com/org/", "https://org.visualstudio.com/"];
        assert_eq!(item_home(&azure, "https://dev.azure.com/Org/P/_workitems/edit/1").unwrap(), homes);
        assert_eq!(item_home(&azure, "https://org.visualstudio.com/P/_workitems/edit/1").unwrap(), homes);
        assert!(item_home(&azure, "https://github.com/dono/app").is_none());
        assert!(item_home(&ProviderId::new("jira").unwrap(), "https://jira.com/a").is_none());
    }

    #[test]
    fn manifesto_de_fora_nao_pega_qualquer_host() {
        let place = |host: &str, home: &str| UrlRules {
            places: vec![PlaceRule { host: host.into(), path: String::new(), homes: vec![home.into()], items: Vec::new() }],
            ..UrlRules::default()
        };
        assert!(place("jira.empresa.com", "https://jira.empresa.com/").validate().is_ok());
        assert!(place("{time}.atlassian.net", "https://{time}.atlassian.net/").validate().is_ok());
        for host in ["*", "{a}.com", "com", "a..com", "a/b.com"] {
            assert!(place(host, "https://x.com/").validate().is_err(), "{host}");
        }
        assert!(place("jira.empresa.com", "http://jira.empresa.com/").validate().is_err());
    }
}
