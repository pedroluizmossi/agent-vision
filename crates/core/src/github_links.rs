//! Os pull requests e as issues do GitHub ligados a uma conversa (ADR 0069): as partes puras. Quem lê os eventos, chama
//! o `gh` e grava é `manager/github_links.rs`.
//!
//! # Regras
//!
//! - **Três origens entram sozinhas**: o que o agent criou, o que o usuário citou numa mensagem dele e as issues que um PR
//!   ligado fecha. O que o agent só leu ou citou na resposta fica de fora.
//! - **"Criado" pede a prova**: a chamada tem `gh pr create`/`gh issue create` e o endereço vem sozinho numa linha da saída,
//!   como o `gh` escreve; ou é a ferramenta de um MCP que cria. Um endereço no meio de um texto não conta.
//! - **Só `github.com`, de qualquer repositório.** O endereço é texto do agent ou do usuário: dono, repositório e número
//!   são conferidos, e só eles são guardados.
//! - **O número é a identidade**: no GitHub, PR e issue do mesmo repositório nunca repetem número.
//! - **O que o usuário tirou não volta** ([`GithubLink::hidden`]), a não ser que ele mesmo o ligue de novo.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bots::{PublishedState, PullRef, pr};
use crate::model::{EventKind, PullChecks};

/// Quantos vínculos uma tarefa guarda, contando os que o usuário tirou.
pub const MAX_LINKS: usize = 50;
const MAX_TITLE_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum GithubLinkKind {
    Pull,
    Issue,
}

/// Por que o vínculo existe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum GithubLinkOrigin {
    /// O agent criou nesta conversa.
    Created,
    /// O usuário citou numa mensagem.
    Cited,
    /// Um PR ligado a fecha quando for mesclado.
    Closes,
    /// O usuário ligou pelo app.
    Added,
}

/// Um pull request ou uma issue do GitHub ligado à conversa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct GithubLink {
    pub kind: GithubLinkKind,
    pub owner: String,
    pub repo: String,
    pub number: u32,
    pub origin: GithubLinkOrigin,
    /// O PR que fecha esta issue, em `closes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub closed_by: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// `None`: ainda não consultado, ou o `gh` não alcança.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub state: Option<PublishedState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub checks: Option<PullChecks>,
    /// O usuário tirou: fica guardado para a detecção não o trazer de volta.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// `dono/repo` em minúsculas (o GitHub não diferencia) e o número.
pub type LinkKey = (String, u32);

impl GithubLink {
    pub fn key(&self) -> LinkKey {
        (self.full_repo().to_ascii_lowercase(), self.number)
    }

    pub fn full_repo(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }

    fn new(kind: GithubLinkKind, found: PullRef, origin: GithubLinkOrigin) -> Self {
        Self { kind, owner: found.owner, repo: found.repo, number: found.number, origin, closed_by: None, title: None, state: None, checks: None, hidden: false }
    }
}

/// O que o GitHub diz de um vínculo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkView {
    pub title: Option<String>,
    pub state: PublishedState,
    pub checks: Option<PullChecks>,
    /// As issues que o PR fecha.
    pub closes: Vec<GithubLink>,
}

/// Os endereços de PR e issue do `github.com` num texto, sem repetir.
pub fn links_in(text: &str, origin: GithubLinkOrigin) -> Vec<GithubLink> {
    const HOST: &str = "github.com/";
    let mut found: Vec<GithubLink> = Vec::new();
    for (at, _) in text.match_indices(HOST) {
        // `api.github.com` e `meugithub.com` são outros endereços.
        let before = text[..at].strip_suffix("www.").unwrap_or(&text[..at]);
        if before.chars().next_back().is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_')) {
            continue;
        }
        let mut parts = text[at + HOST.len()..].splitn(4, '/');
        let (Some(owner), Some(repo), Some(kind), Some(rest)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
        let kind = match kind {
            "pull" => GithubLinkKind::Pull,
            "issues" => GithubLinkKind::Issue,
            _ => continue,
        };
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if rest[digits..].chars().next().is_some_and(|c| c.is_alphanumeric() || matches!(c, '-' | '_')) {
            continue;
        }
        if let Some(found_ref) = pr::build_ref(owner, repo, &rest[..digits]) {
            let link = GithubLink::new(kind, found_ref, origin);
            if !found.iter().any(|other| other.key() == link.key()) {
                found.push(link);
            }
        }
    }
    found
}

/// O que a chamada cria, se cria: pelo `gh` num comando, ou pela ferramenta de um MCP do GitHub.
fn creates(name: &str, input: &Value) -> Vec<(GithubLinkKind, bool)> {
    let by_tool = |tool: &str| name.ends_with(tool);
    if by_tool("create_pull_request") {
        return vec![(GithubLinkKind::Pull, false)];
    }
    if by_tool("create_issue") {
        return vec![(GithubLinkKind::Issue, false)];
    }
    let text = input.to_string();
    if !text.contains("gh ") {
        return Vec::new();
    }
    [("pr create", GithubLinkKind::Pull), ("issue create", GithubLinkKind::Issue)]
        .into_iter()
        .filter(|(command, _)| text.contains(command))
        .map(|(_, kind)| (kind, true))
        .collect()
}

fn created_in(creates: &[(GithubLinkKind, bool)], output: &str) -> Vec<GithubLink> {
    let mut out = Vec::new();
    for (kind, by_command) in creates {
        let of_kind = |text: &str| links_in(text, GithubLinkOrigin::Created).into_iter().filter(|l| l.kind == *kind).collect::<Vec<_>>();
        if *by_command {
            for line in output.lines().map(str::trim).filter(|l| l.starts_with("https://github.com/") && !l.contains(char::is_whitespace)) {
                out.extend(of_kind(line));
            }
        } else {
            out.extend(of_kind(output).into_iter().take(1));
        }
    }
    out
}

/// O que a conversa liga: o citado pelo usuário e o criado pelo agent, na ordem em que apareceu.
pub fn detect<'a>(events: impl IntoIterator<Item = &'a EventKind>) -> Vec<GithubLink> {
    let mut calls = std::collections::HashMap::new();
    let mut out = Vec::new();
    for event in events {
        match event {
            EventKind::UserMessage { text, .. } => out.extend(links_in(text, GithubLinkOrigin::Cited)),
            EventKind::ToolCall { id: Some(id), name, input, .. } => {
                let kinds = creates(name, input);
                if !kinds.is_empty() {
                    calls.insert(id.as_str(), kinds);
                }
            }
            EventKind::ToolResult { id: Some(id), output, .. } => {
                if let Some(kinds) = calls.get(id.as_str()) {
                    out.extend(created_in(kinds, output));
                }
            }
            _ => {}
        }
    }
    out
}

/// Junta um achado aos vínculos da tarefa. Devolve se mudou algo.
pub fn merge(links: &mut Vec<GithubLink>, found: GithubLink) -> bool {
    if let Some(known) = links.iter_mut().find(|l| l.key() == found.key()) {
        // Criar diz mais do que citar; o resto fica com o primeiro motivo.
        if found.origin == GithubLinkOrigin::Created && known.origin != GithubLinkOrigin::Created {
            known.origin = GithubLinkOrigin::Created;
            known.kind = found.kind;
            known.closed_by = None;
            return true;
        }
        return false;
    }
    if links.len() >= MAX_LINKS {
        return false;
    }
    links.push(found);
    true
}

/// Põe no vínculo o que o GitHub respondeu. Devolve se mudou algo.
pub fn apply(link: &mut GithubLink, view: &LinkView) -> bool {
    let before = link.clone();
    link.title = view.title.clone().or_else(|| link.title.take());
    link.state = Some(view.state);
    link.checks = view.checks.clone();
    *link != before
}

/// Lê o `gh pr view` ou o `gh issue view` de `link`.
pub fn parse_view(link: &GithubLink, json: &Value) -> Result<LinkView, String> {
    let (state, checks) = crate::task_pull::parse_view(json)?;
    let title = json["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(|t| t.chars().take(MAX_TITLE_CHARS).collect());
    let closes = json["closingIssuesReferences"].as_array().map(Vec::as_slice).unwrap_or_default().iter()
        .filter_map(|issue| issue["url"].as_str())
        .flat_map(|url| links_in(url, GithubLinkOrigin::Closes))
        .map(|issue| GithubLink { closed_by: Some(link.number), ..issue })
        .collect();
    Ok(LinkView { title, state, checks: (link.kind == GithubLinkKind::Pull).then_some(checks), closes })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn names(links: &[GithubLink]) -> Vec<String> {
        links.iter().map(|l| format!("{:?} {}#{} {:?}", l.kind, l.full_repo(), l.number, l.origin)).collect()
    }

    fn call(id: &str, name: &str, input: Value) -> EventKind {
        EventKind::ToolCall { id: Some(id.into()), name: name.into(), input, parent: None }
    }

    fn result(id: &str, output: &str) -> EventKind {
        EventKind::ToolResult { id: Some(id.into()), output: output.into(), is_error: false, full_chars: None, parent: None, images: Vec::new() }
    }

    fn user(text: &str) -> EventKind {
        EventKind::UserMessage { text: text.into(), attachments: Vec::new(), message_id: None }
    }

    #[test]
    fn acha_enderecos_de_qualquer_repositorio_e_recusa_os_parecidos() {
        let text = "veja https://github.com/acme/app/pull/12/files, (github.com/Outro/lib.rs/issues/7#issuecomment-1) e \
            https://www.github.com/acme/app/pull/12. Não: https://api.github.com/acme/app/pull/1 https://meugithub.com/a/b/pull/2 \
            https://github.com/acme/app/pull/new/branch https://github.com/acme/app/pull/3abc https://github.com/acme/app/pull/0 \
            https://github.com/-x/app/pull/4 https://gitlab.com/acme/app/pull/5 github.com/";
        assert_eq!(names(&links_in(text, GithubLinkOrigin::Cited)), ["Pull acme/app#12 Cited", "Issue Outro/lib.rs#7 Cited"]);
    }

    #[test]
    fn criado_e_so_a_linha_que_o_gh_escreve() {
        let output = "remote:  https://github.com/acme/app/pull/new/fix\nhttps://github.com/acme/app/pull/202\n\
            hint: gh event listen --resource https://github.com/acme/app/pull/9\nhttps://github.com/acme/app/issues/3";
        let events = [
            call("1", "Bash", json!({ "command": "git push && gh pr create --title x" })), result("1", output),
            call("2", "Bash", json!({ "command": "gh pr view 5" })), result("2", "https://github.com/acme/app/pull/5"),
            call("3", "shell", json!({ "command": ["gh", "issue create"] })), result("3", "sem endereço"),
            call("4", "mcp__github__create_issue", json!({})), result("4", r#"{"html_url":"https://github.com/acme/app/issues/8","body":"https://github.com/a/b/issues/1"}"#),
            call("5", "Bash", json!({ "command": "gh issue create -t y" })), result("5", "Creating issue\n\nhttps://github.com/acme/web/issues/4\n"),
        ];
        assert_eq!(names(&detect(&events)), ["Pull acme/app#202 Created", "Issue acme/app#8 Created", "Issue acme/web#4 Created"]);
    }

    #[test]
    fn citado_so_na_mensagem_do_usuario() {
        let events = [
            user("resolva https://github.com/acme/app/issues/1"),
            EventKind::Message { text: "parecido com https://github.com/acme/app/issues/2".into() },
        ];
        assert_eq!(names(&detect(&events)), ["Issue acme/app#1 Cited"]);
    }

    #[test]
    fn juntar_nao_repete_nao_traz_de_volta_e_tem_teto() {
        let link = |n: u32, origin| links_in(&format!("https://github.com/acme/app/pull/{n}"), origin).remove(0);
        let mut links = Vec::new();
        assert!(merge(&mut links, link(1, GithubLinkOrigin::Cited)));
        assert!(!merge(&mut links, link(1, GithubLinkOrigin::Closes)));
        assert!(merge(&mut links, link(1, GithubLinkOrigin::Created)) && links[0].origin == GithubLinkOrigin::Created);
        links[0].hidden = true;
        assert!(!merge(&mut links, link(1, GithubLinkOrigin::Created)) && links[0].hidden);
        for n in 2..200 {
            merge(&mut links, link(n, GithubLinkOrigin::Cited));
        }
        assert_eq!(links.len(), MAX_LINKS);
    }

    #[test]
    fn le_o_estado_e_as_issues_que_o_pr_fecha() {
        let pull = links_in("https://github.com/acme/app/pull/2", GithubLinkOrigin::Created).remove(0);
        let view = parse_view(&pull, &json!({
            "state": "OPEN", "title": " Corrige ", "statusCheckRollup": [{ "status": "COMPLETED", "conclusion": "SUCCESS" }],
            "closingIssuesReferences": [{ "number": 1, "url": "https://github.com/acme/web/issues/1" }],
        })).unwrap();
        assert_eq!((view.title.as_deref(), view.checks.as_ref().map(|c| c.passed)), (Some("Corrige"), Some(1)));
        assert_eq!((names(&view.closes), view.closes[0].closed_by), (vec!["Issue acme/web#1 Closes".to_owned()], Some(2)));
        let mut link = pull.clone();
        assert!(apply(&mut link, &view) && !apply(&mut link, &view));
        let issue = GithubLink { kind: GithubLinkKind::Issue, ..pull };
        assert!(parse_view(&issue, &json!({ "state": "CLOSED" })).unwrap().checks.is_none());
        assert!(parse_view(&issue, &json!({ "state": "?" })).is_err());
    }
}
