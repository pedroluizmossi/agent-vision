//! Os pull requests e as issues ligados a uma conversa (ADR 0069): as partes puras. Quem lê os eventos, chama
//! o provedor e grava é `manager/conversation_links.rs`.
//!
//! # Regras
//!
//! - **Três origens entram sozinhas**: o que o agent criou, o que o usuário citou numa mensagem dele e as issues que um PR
//!   ligado fecha. O que o agent só leu ou citou na resposta fica de fora.
//! - **"Criado" pede a prova**: a chamada tem um comando que o provedor declara (`gh pr create`) e o endereço vem sozinho
//!   numa linha da saída, como a CLI escreve; ou é a ferramenta de um MCP que cria. Um endereço no meio de um texto não conta.
//! - **Só os hosts dos provedores, de qualquer repositório** (`provides.links`). O endereço é texto do agent ou do usuário: dono, repositório e número
//!   são conferidos, e só eles são guardados.
//! - **O número é a identidade**: num repositório, PR e issue não repetem número.
//! - **O que o usuário tirou não volta** ([`ConversationLink::hidden`]), a não ser que ele mesmo o ligue de novo.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bots::PublishedState;
use crate::integrations::ProviderId;
use crate::model::{EventKind, PullChecks, PullSize, PullStanding};
use crate::providers::LinkKind;
use crate::providers::pulls::RepoId;
use crate::providers::rules::{self, FoundLink};

/// Quantos vínculos uma tarefa guarda, contando os que o usuário tirou.
pub const MAX_LINKS: usize = 50;

/// Por que o vínculo existe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum LinkOrigin {
    /// O agent criou nesta conversa.
    Created,
    /// O usuário citou numa mensagem.
    Cited,
    /// Um PR ligado a fecha quando for mesclado.
    Closes,
    /// O usuário ligou pelo app.
    Added,
}

/// Um pull request ou uma issue ligado à conversa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ConversationLink {
    pub kind: LinkKind,
    #[serde(default = "crate::providers::legacy::provider")]
    pub provider: ProviderId,
    #[serde(default = "crate::providers::legacy::host")]
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub number: u32,
    pub origin: LinkOrigin,
    /// O PR que fecha esta issue, em `closes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub closed_by: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// `None`: ainda não consultado, ou o provedor não respondeu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub state: Option<PublishedState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub checks: Option<PullChecks>,
    /// A branch de onde o PR sai.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub branch: Option<String>,
    /// Só de um PR, e só se o provedor diz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub standing: Option<PullStanding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size: Option<PullSize>,
    /// O usuário tirou: fica guardado para a detecção não o trazer de volta.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// `host/dono/repo` em minúsculas (os serviços não diferenciam) e o número.
pub type LinkKey = (String, u32);

impl ConversationLink {
    pub fn key(&self) -> LinkKey {
        let repo = format!("{}/{}", self.host, self.full_repo()).to_lowercase();
        let own = self.kind == LinkKind::Issue && rules::separate_numbers(&self.provider);
        (if own { format!("{repo}#issue") } else { repo }, self.number)
    }

    pub fn repo_id(&self) -> RepoId {
        RepoId { provider: self.provider.clone(), host: self.host.clone(), owner: self.owner.clone(), repo: self.repo.clone() }
    }

    pub fn full_repo(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }

    pub fn new(found: FoundLink, origin: LinkOrigin) -> Self {
        let FoundLink { provider, kind, host, owner, repo, number } = found;
        Self { kind, provider, host, owner, repo, number, origin, closed_by: None, title: None, state: None, checks: None, branch: None, standing: None, size: None, hidden: false }
    }
}

/// O que o provedor diz de um vínculo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkView {
    pub title: Option<String>,
    pub state: PublishedState,
    pub checks: Option<PullChecks>,
    pub branch: Option<String>,
    pub standing: Option<PullStanding>,
    pub size: Option<PullSize>,
    /// As issues que o PR fecha.
    pub closes: Vec<ConversationLink>,
}

/// Os endereços de PR e issue num texto, sem repetir.
pub fn links_in(text: &str, origin: LinkOrigin) -> Vec<ConversationLink> {
    let mut found: Vec<ConversationLink> = Vec::new();
    for link in rules::links_in(text) {
        let link = ConversationLink::new(link, origin);
        if !found.iter().any(|other| other.key() == link.key()) {
            found.push(link);
        }
    }
    found
}

/// O que a chamada cria, se cria: por um comando que o provedor declara, ou pela ferramenta de um MCP.
fn creates(name: &str, input: &Value) -> Vec<(LinkKind, bool)> {
    if name.ends_with("create_pull_request") {
        return vec![(LinkKind::Pull, false)];
    }
    // O servidor MCP do GitHub juntou criar e editar em `issue_write`.
    if name.ends_with("create_issue") || (name.ends_with("issue_write") && input["method"] == "create") {
        return vec![(LinkKind::Issue, false)];
    }
    let text = input.to_string();
    let runs = |command: &str| {
        // Pode haver opções no meio (`gh -R x pr create`).
        let (program, rest) = command.split_once(' ').unwrap_or((command, ""));
        text.contains(&format!("{program} ")) && text.contains(rest)
    };
    rules::creators().into_iter().filter(|c| runs(&c.command)).map(|c| (c.kind, true)).collect()
}

fn created_in(creates: &[(LinkKind, bool)], output: &str) -> Vec<ConversationLink> {
    let mut out = Vec::new();
    for (kind, by_command) in creates {
        let of_kind = |text: &str| links_in(text, LinkOrigin::Created).into_iter().filter(|l| l.kind == *kind).collect::<Vec<_>>();
        if *by_command {
            for line in output.lines().map(str::trim).filter(|l| l.starts_with("https://") && !l.contains(char::is_whitespace)) {
                out.extend(of_kind(line));
            }
        } else {
            out.extend(of_kind(output).into_iter().take(1));
        }
    }
    out
}

/// O que a conversa liga: o citado pelo usuário e o criado pelo agent, na ordem em que apareceu.
pub fn detect<'a>(events: impl IntoIterator<Item = &'a EventKind>) -> Vec<ConversationLink> {
    let mut calls = std::collections::HashMap::new();
    let mut out = Vec::new();
    for event in events {
        match event {
            // O endereço de uma referência conta como o escrito: foi o usuário quem a citou.
            EventKind::UserMessage { text, parts, .. } => out.extend(links_in(&crate::model::compose(text, parts), LinkOrigin::Cited)),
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
pub fn merge(links: &mut Vec<ConversationLink>, found: ConversationLink) -> bool {
    if let Some(known) = links.iter_mut().find(|l| l.key() == found.key()) {
        // Criar diz mais do que citar; o resto fica com o primeiro motivo.
        if found.origin == LinkOrigin::Created && known.origin != LinkOrigin::Created {
            known.origin = LinkOrigin::Created;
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

/// Põe no vínculo o que o provedor respondeu. Devolve se mudou algo.
pub fn apply(link: &mut ConversationLink, view: &LinkView) -> bool {
    let before = link.clone();
    link.title = view.title.clone().or_else(|| link.title.take());
    link.state = Some(view.state);
    link.checks = view.checks.clone();
    link.branch = view.branch.clone().or_else(|| link.branch.take());
    link.standing = view.standing;
    // O tamanho que uma resposta não trouxe não deixou de existir.
    link.size = view.size.or(link.size);
    *link != before
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn names(links: &[ConversationLink]) -> Vec<String> {
        links.iter().map(|l| format!("{:?} {}#{} {:?}", l.kind, l.full_repo(), l.number, l.origin)).collect()
    }

    fn call(id: &str, name: &str, input: Value) -> EventKind {
        EventKind::ToolCall { id: Some(id.into()), name: name.into(), input, parent: None, script: None, full_content: None }
    }

    fn result(id: &str, output: &str) -> EventKind {
        EventKind::ToolResult { id: Some(id.into()), output: output.into(), is_error: false, full_chars: None, parent: None, images: Vec::new(), patch: None }
    }

    fn user(text: &str) -> EventKind {
        EventKind::said(text)
    }

    #[test]
    fn acha_enderecos_de_qualquer_repositorio_e_recusa_os_parecidos() {
        let text = "veja https://github.com/acme/app/pull/12/files, (github.com/Outro/lib.rs/issues/7#issuecomment-1) e \
            https://www.github.com/acme/app/pull/12. Não: https://api.github.com/acme/app/pull/1 https://meugithub.com/a/b/pull/2 \
            https://github.com/acme/app/pull/new/branch https://github.com/acme/app/pull/3abc https://github.com/acme/app/pull/0 \
            https://github.com/-x/app/pull/4 https://gitlab.com/acme/app/pull/5 github.com/";
        assert_eq!(names(&links_in(text, LinkOrigin::Cited)), ["Pull acme/app#12 Cited", "Issue Outro/lib.rs#7 Cited"]);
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
            call("6", "mcp__github__issue_write", json!({ "method": "create" })), result("6", r#"{"id":"1","url":"https://github.com/acme/app/issues/10"}"#),
            call("7", "mcp__github__issue_write", json!({ "method": "update" })), result("7", r#"{"id":"1","url":"https://github.com/acme/app/issues/11"}"#),
            call("5", "Bash", json!({ "command": "gh issue create -t y" })), result("5", "Creating issue\n\nhttps://github.com/acme/web/issues/4\n"),
        ];
        assert_eq!(names(&detect(&events)), ["Pull acme/app#202 Created", "Issue acme/app#8 Created", "Issue acme/app#10 Created", "Issue acme/web#4 Created"]);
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
        assert!(merge(&mut links, link(1, LinkOrigin::Cited)));
        assert!(!merge(&mut links, link(1, LinkOrigin::Closes)));
        assert!(merge(&mut links, link(1, LinkOrigin::Created)) && links[0].origin == LinkOrigin::Created);
        links[0].hidden = true;
        assert!(!merge(&mut links, link(1, LinkOrigin::Created)) && links[0].hidden);
        for n in 2..200 {
            merge(&mut links, link(n, LinkOrigin::Cited));
        }
        assert_eq!(links.len(), MAX_LINKS);
    }

    #[test]
    fn o_estado_entra_no_vinculo_uma_vez() {
        let mut link = links_in("https://github.com/acme/app/pull/2", LinkOrigin::Created).remove(0);
        let view = LinkView { title: Some("Corrige".into()), state: PublishedState::Open, checks: None, branch: None, standing: None, size: None, closes: Vec::new() };
        assert!(apply(&mut link, &view) && !apply(&mut link, &view));
        assert!(!apply(&mut link, &LinkView { title: None, ..view }), "sem título, fica o de antes");
    }
}
