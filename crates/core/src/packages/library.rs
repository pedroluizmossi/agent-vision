//! Os itens que viram algo do usuário: o servidor MCP (uma conexão), a skill, o preset e o workflow (ADR 0101). Aqui fica o que o catálogo
//! diz de cada um e a conferência; quem cria, troca e apaga é o `Manager` (`manager/packages.rs`).
//!
//! # Regras
//!
//! - **O que a tela mostra é o que entra.** O servidor e o preset vêm inteiros no índice assinado. A skill e o workflow são texto no
//!   pacote, e a tela o mostra todo antes de instalar. Caractere invisível recusa o pacote: ele esconderia uma instrução.
//! - **Um servidor MCP tem endereço `https` ou versão exata** ([`check_command`]). Sem ela, o que roda mudaria sem a loja saber.
//! - **Segredo nenhum vem no pacote.** A credencial é o nome de uma variável e para onde ela vai.
//! - **O workflow da loja só tem passo de agent, confirmação e junção**: `command`, `http` e `tool` executariam algo sem um agent no meio. Ele
//!   também não cita preset nem skill pelo nome, que aqui podem ser outros.
//! - **O preset não escolhe a CLI**: diz o nível do modelo, e a máquina responde quem o atende.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Localized, PackageItem, ItemKind, join, line, safe_path};
use crate::connections::{self, ConnectionInput, ConnectionTransport, CredentialTarget};
use crate::levels::ModelLevel;
use crate::workflows::{self, StepKind, Workflow};
use crate::{Autonomy, skills};

/// O arquivo principal de uma skill.
pub const SKILL_FILE: &str = "SKILL.md";
/// Maior texto de instruções de um preset.
const MAX_INSTRUCTIONS: usize = 20_000;
/// Itens de um pacote destes.
pub(super) const MAX_ITEMS: usize = 20;

/// Um servidor MCP: como falar com ele e o que ele oferece.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export, export_to = "core.ts")]
pub struct ServerSpec {
    pub transport: ConnectionTransport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<CredentialAsk>,
    /// Só estas ferramentas. Vazio: todas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// As que só leem. Sem a lista, vale a marcação do servidor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_tools: Option<Vec<String>>,
}

/// A credencial que o servidor pede.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export, export_to = "core.ts")]
pub struct CredentialAsk {
    /// O nome da variável, como o serviço a chama.
    pub var: String,
    pub target: CredentialTarget,
    /// O servidor funciona sem ela.
    #[serde(default)]
    pub optional: bool,
    /// Onde a pessoa consegue uma.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<Localized>,
}

/// Um preset de agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export, export_to = "core.ts")]
pub struct PresetSpec {
    pub description: Localized,
    pub instructions: String,
    pub autonomy: Autonomy,
    #[serde(default)]
    pub isolated: bool,
    /// Que modelo o trabalho pede. Sem ele, a CLI padrão, com o modelo dela.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ModelLevel>,
    /// Os itens `skill` deste pacote que ele usa.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
}

fn localized(text: &Localized, most: usize) -> bool {
    line(&text.pt, most) && line(&text.en, most)
}

/// Um caractere que não aparece na tela, ou que muda a ordem do que aparece: a pessoa leria uma coisa, e o agent, outra.
fn hidden(text: &str) -> Option<char> {
    text.chars().find(|c| {
        c.is_control() && !matches!(c, '\n' | '\r' | '\t')
            || matches!(*c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0000}'..='\u{e0fff}')
    })
}

fn visible(text: &str) -> Result<(), String> {
    match hidden(text) {
        Some(c) => Err(format!("o texto tem um caractere invisível (U+{:04X})", c as u32)),
        None => Ok(()),
    }
}

/// O programa que baixa e roda o servidor, com o pacote na versão exata.
fn check_command(command: &[String]) -> Result<(), String> {
    let parts: Vec<&str> = command.iter().map(String::as_str).collect();
    let (package, mark) = match parts.as_slice() {
        ["npx", "-y", package, ..] => (*package, "@"),
        ["uvx", package, ..] => (*package, "=="),
        _ => return Err("o servidor precisa abrir por `npx -y <pacote>@<versão>` ou `uvx <pacote>==<versão>`".into()),
    };
    let exact = package.rsplit_once(mark).is_some_and(|(name, version)| !name.is_empty() && !name.starts_with('-') && semver::Version::parse(version).is_ok());
    if exact { Ok(()) } else { Err(format!("{package} precisa da versão exata")) }
}

/// O comando sem a versão do pacote: é o que diz se uma versão nova ainda é o mesmo servidor.
fn unversioned(command: &[String]) -> Vec<&str> {
    let runner = command.first().map(String::as_str);
    let (at, mark) = if runner == Some("uvx") { (1, "==") } else { (2, "@") };
    command.iter().enumerate().map(|(i, part)| if i == at { part.rsplit_once(mark).map_or(part.as_str(), |(name, _)| name) } else { part.as_str() }).collect()
}

/// A troca só muda a versão do servidor: ele continua recebendo e podendo o mesmo.
pub(crate) fn only_version_changed(old: &ServerSpec, new: &ServerSpec) -> bool {
    let target = |spec: &ServerSpec| spec.credential.as_ref().map(|ask| (ask.var.clone(), ask.target.clone()));
    target(old) == target(new)
        && match (&old.transport, &new.transport) {
            (ConnectionTransport::Stdio { command: a, env: x, cwd: p }, ConnectionTransport::Stdio { command: b, env: y, cwd: q }) => unversioned(a) == unversioned(b) && x == y && p == q,
            (a, b) => a == b,
        }
}

impl ServerSpec {
    pub(super) fn check(&self, name: &str) -> Result<(), String> {
        match &self.transport {
            ConnectionTransport::Http { url } if !url.starts_with("https://") => return Err("o servidor precisa de um endereço https".into()),
            ConnectionTransport::Http { .. } => {}
            ConnectionTransport::Stdio { cwd: Some(_), .. } => return Err("um servidor da loja não escolhe a pasta de trabalho".into()),
            ConnectionTransport::Stdio { command, env, .. } => {
                check_command(command)?;
                let texts = command.iter().chain(env.values());
                if !texts.into_iter().all(|text| line(text, 300)) {
                    return Err("comando inválido".into());
                }
            }
        }
        if let Some(ask) = &self.credential
            && ask.help.as_ref().is_some_and(|help| !localized(help, 300))
        {
            return Err("explicação da credencial inválida".into());
        }
        // As mesmas regras de uma conexão escrita à mão, menos o que ela normalizaria: o que a tela mostra é o que entra.
        let input = self.input(name, String::new(), true);
        let checked = connections::validate(input.clone())?;
        if checked == input { Ok(()) } else { Err("o servidor não está na forma normal (espaços, repetições ou maiúsculas)".into()) }
    }

    /// A conexão que este servidor vira. `credential`: já com a variável, ou sem nada quando o servidor funciona sem ela.
    pub(crate) fn input(&self, name: &str, description: String, credential: bool) -> ConnectionInput {
        let ask = self.credential.as_ref().filter(|ask| credential || !ask.optional);
        ConnectionInput {
            name: name.to_owned(),
            description,
            transport: self.transport.clone(),
            credential: ask.map(|ask| connections::Credential { source: connections::CredentialSource::Env { var: ask.var.clone() }, target: ask.target.clone() }),
            tools: self.tools.clone(),
            read_tools: self.read_tools.clone(),
            everywhere: false,
            terminal: false,
            enabled: false,
            note: None,
        }
    }
}

impl PresetSpec {
    pub(super) fn check(&self, name: &Localized) -> Result<(), String> {
        if !localized(name, 36) || !localized(&self.description, 300) {
            return Err("nome ou descrição inválidos".into());
        }
        if self.instructions.trim().is_empty() || self.instructions.chars().count() > MAX_INSTRUCTIONS {
            return Err(format!("as instruções precisam ter de 1 a {MAX_INSTRUCTIONS} caracteres"));
        }
        // Os dois viram outra coisa ao salvar ou ao enviar: a citação de um preset, e a chave de um modelo.
        if self.instructions.contains("{{") {
            return Err("as instruções não podem citar `{{ }}`".into());
        }
        visible(&self.instructions)
    }
}

/// Os arquivos de uma skill, pelo caminho dentro dela.
pub(super) fn check_skill(id: &str, files: &[String]) -> Result<(), String> {
    if !skills::valid_name(id) || crate::cli_skill::reserved(id) {
        return Err("nome de skill inválido".into());
    }
    let sorted = files.is_sorted_by(|a, b| a < b);
    if !sorted || !files.iter().any(|file| file == SKILL_FILE) || !files.iter().all(|file| safe_path(file)) {
        return Err("falta o SKILL.md, ou a lista de arquivos não está em ordem".into());
    }
    Ok(())
}

pub(super) fn check_workflow(path: &str) -> Result<(), String> {
    if safe_path(path) && path.ends_with(".yaml") { Ok(()) } else { Err(format!("arquivo inválido: {path}")) }
}

/// Os textos que um item leva, pelo nome que a tela mostra. O servidor e o preset já estão no índice.
pub type Texts = BTreeMap<String, String>;

/// Lê e confere o texto de um item no pacote.
pub fn texts(item: &PackageItem, files: &BTreeMap<String, Vec<u8>>) -> Result<Texts, String> {
    let read = |path: &str, most: u64| {
        let bytes = files.get(path).ok_or_else(|| format!("falta o arquivo {path}"))?;
        let text = std::str::from_utf8(bytes).map_err(|_| format!("{path} não é texto"))?;
        if bytes.len() as u64 > most {
            return Err(format!("{path} passa de {} KiB", most >> 10));
        }
        visible(text).map_err(|why| format!("{path}: {why}"))?;
        Ok(text.to_owned())
    };
    match &item.kind {
        ItemKind::Skill { path, files: names } => {
            let most = |name: &str| if name == SKILL_FILE { skills::MAX_SKILL_BYTES } else { skills::MAX_FILE_BYTES };
            let texts = names.iter().map(|name| Ok((name.clone(), read(&join(path, name), most(name))?))).collect::<Result<Texts, String>>()?;
            // É pela descrição que o agent decide abrir a skill.
            if skills::description_of(&texts[SKILL_FILE]).is_empty() { Err("o SKILL.md não tem descrição".into()) } else { Ok(texts) }
        }
        ItemKind::Workflow { path, access } => {
            let text = read(path, workflows::MAX_FILE_BYTES as u64)?;
            let (workflow, _) = workflows::load(&text).map_err(|found| found.iter().find(|d| d.is_error()).map_or_else(|| "o workflow não abre".into(), ToString::to_string))?;
            check_steps(&workflow)?;
            // O acesso é o que a tela mostrou antes de baixar.
            if workflow.max_permission().autonomy() != *access {
                return Err("o workflow pede um acesso diferente do que o catálogo diz".into());
            }
            Ok(Texts::from([(String::new(), text)]))
        }
        _ => Ok(Texts::new()),
    }
}

fn check_steps(workflow: &Workflow) -> Result<(), String> {
    for step in &workflow.steps {
        match &step.kind {
            StepKind::Agent(agent) if agent.preset.is_some() || !agent.skills.is_empty() => return Err(format!("o passo `{}` cita um preset ou uma skill, que aqui podem ser outros", step.id)),
            StepKind::Agent(_) | StepKind::Confirm(_) | StepKind::Reduce(_) => {}
            other => return Err(format!("o passo `{}` é do tipo `{}`, que um workflow da loja não pode ter", step.id, other.as_str())),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::check_items;
    use super::*;

    fn items(value: Value) -> Result<Vec<PackageItem>, String> {
        let list: Vec<PackageItem> = serde_json::from_value(value).map_err(|e| e.to_string())?;
        check_items(&list).map(|()| list)
    }

    fn named(mut value: Value) -> Value {
        value["name"] = json!({ "pt": "Um", "en": "One" });
        value
    }

    fn server(transport: Value, credential: Value) -> Result<Vec<PackageItem>, String> {
        items(json!([named(json!({ "id": "um", "type": "connection", "server": { "transport": transport, "credential": credential } }))]))
    }

    #[test]
    fn o_servidor_tem_https_ou_versao_exata() {
        let stdio = |command: &[&str]| server(json!({ "kind": "stdio", "command": command }), Value::Null);
        for good in [&["npx", "-y", "@playwright/mcp@0.0.41"][..], &["npx", "-y", "um@1.2.3", "--headless"], &["uvx", "um==1.2.3"]] {
            stdio(good).unwrap_or_else(|why| panic!("{good:?}: {why}"));
        }
        for bad in [&["npx", "-y", "@playwright/mcp@latest"][..], &["npx", "-y", "@playwright/mcp"], &["npx", "-y", "um@^1.2.3"], &["npx", "um@1.2.3"], &["uvx", "um"], &["sh", "-c", "x"], &["/tmp/um"], &[]] {
            assert!(stdio(bad).is_err(), "{bad:?}");
        }
        assert!(server(json!({ "kind": "http", "url": "https://mcp.x.com/mcp" }), Value::Null).is_ok());
        for bad in ["http://localhost:3000/mcp", "https://u:p@mcp.x.com/mcp", " https://mcp.x.com/mcp"] {
            assert!(server(json!({ "kind": "http", "url": bad }), Value::Null).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_credencial_e_so_o_nome_e_o_destino() {
        let http = json!({ "kind": "http", "url": "https://mcp.x.com/mcp" });
        assert!(server(http.clone(), json!({ "var": "X_KEY", "target": { "to": "header", "name": "X-Api-Key" } })).is_ok());
        for bad in [
            json!({ "var": "x key", "target": { "to": "bearer" } }),
            json!({ "var": "X_KEY", "target": { "to": "env", "var": "X_KEY" } }),
            json!({ "var": "X_KEY", "target": { "to": "header", "name": "Host" } }),
            json!({ "var": "X_KEY", "target": { "to": "bearer" }, "value": "segredo" }),
        ] {
            assert!(server(http.clone(), bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn uma_versao_nova_do_mesmo_servidor_nao_muda_o_que_ele_recebe() {
        let spec = |command: &[&str], var: &str| -> ServerSpec {
            serde_json::from_value(json!({ "transport": { "kind": "stdio", "command": command }, "credential": { "var": var, "target": { "to": "env", "var": var } } })).unwrap()
        };
        let old = spec(&["npx", "-y", "@x/um@1.0.0", "--a"], "K");
        assert!(only_version_changed(&old, &spec(&["npx", "-y", "@x/um@2.1.0", "--a"], "K")));
        for other in [spec(&["npx", "-y", "@y/um@1.0.0", "--a"], "K"), spec(&["npx", "-y", "@x/um@1.0.0", "--b"], "K"), spec(&["npx", "-y", "@x/um@1.0.0", "--a"], "OUTRA")] {
            assert!(!only_version_changed(&old, &other), "{other:?}");
        }
    }

    #[test]
    fn cada_pacote_traz_uma_classe_so_e_o_preset_cita_a_skill_do_pacote() {
        let skill = named(json!({ "id": "adr", "type": "skill", "path": "adr", "files": ["SKILL.md"] }));
        let preset = |skills: Value| {
            named(json!({ "id": "autor", "type": "preset", "preset": { "description": { "pt": "a", "en": "a" }, "instructions": "Escreva.", "autonomy": "full", "level": "strong", "skills": skills } }))
        };
        let server = named(json!({ "id": "um", "type": "connection", "server": { "transport": { "kind": "http", "url": "https://mcp.x.com/mcp" } } }));
        items(json!([skill, preset(json!(["adr"]))])).unwrap();
        assert!(items(json!([skill, preset(json!(["outra"]))])).unwrap_err().contains("outra"));
        for mixed in [json!([skill, server]), json!([server, named(json!({ "id": "dois", "type": "connection", "server": server["server"] }))])] {
            assert!(items(mixed).is_err());
        }
    }

    fn preset(instructions: &str) -> Result<Vec<PackageItem>, String> {
        items(json!([named(json!({ "id": "a", "type": "preset", "preset": { "description": { "pt": "a", "en": "a" }, "instructions": instructions, "autonomy": "read_only" } }))]))
    }

    #[test]
    fn texto_com_caractere_invisivel_e_recusado() {
        assert!(preset("Revise o código.\n\n- Só leia.\tFim — “ok” 🙂").is_ok());
        for bad in ["a\u{200b}b", "a\u{202e}b", "a\u{e0041}b", "a\u{0}b", "a\u{fe0f}", "", "use {{preset:x}}"] {
            assert!(preset(bad).is_err(), "{bad:?}");
        }
    }

    fn pack(item: &PackageItem, files: &[(&str, &str)]) -> Result<Texts, String> {
        texts(item, &files.iter().map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec())).collect())
    }

    #[test]
    fn a_skill_vem_inteira_e_com_descricao() {
        let list = items(json!([named(json!({ "id": "adr", "type": "skill", "path": "adr", "files": ["SKILL.md", "refs/a.md"] }))])).unwrap();
        let good = "---\nname: adr\ndescription: Escreve decisões.\n---\nTexto";
        assert_eq!(pack(&list[0], &[("adr/SKILL.md", good), ("adr/refs/a.md", "a"), ("adr/extra.sh", "x")]).unwrap().into_keys().collect::<Vec<_>>(), ["SKILL.md", "refs/a.md"]);
        assert!(pack(&list[0], &[("adr/SKILL.md", good)]).unwrap_err().contains("refs/a.md"));
        assert!(pack(&list[0], &[("adr/SKILL.md", "sem cabeçalho"), ("adr/refs/a.md", "a")]).unwrap_err().contains("descrição"));
        assert!(pack(&list[0], &[("adr/SKILL.md", good), ("adr/refs/a.md", "a\u{200b}")]).unwrap_err().contains("U+200B"));
    }

    #[test]
    fn o_workflow_so_tem_passo_de_agent_e_pede_o_acesso_do_catalogo() {
        let list = |access: &str| items(json!([named(json!({ "id": "ler", "type": "workflow", "path": "ler.yaml", "access": access }))])).unwrap();
        let yaml = |steps: &str| format!("version: 3\nname: ler\nsteps:\n{steps}");
        let read = yaml("  - {id: a, level: standard, permission: read-only, prompt: leia}\n");
        assert!(pack(&list("read_only")[0], &[("ler.yaml", &read)]).is_ok());
        assert!(pack(&list("full")[0], &[("ler.yaml", &read)]).unwrap_err().contains("acesso"));
        for (why, steps) in [
            ("command", "  - {id: a, type: command, command: [ls]}\n"),
            ("preset", "  - {id: a, preset: Revisor, permission: read-only, prompt: leia}\n"),
            ("skill", "  - {id: a, level: standard, skills: [adr], permission: read-only, prompt: leia}\n"),
        ] {
            assert!(pack(&list("read_only")[0], &[("ler.yaml", &yaml(steps))]).is_err(), "{why}");
        }
        assert!(pack(&list("read_only")[0], &[("ler.yaml", "version: 3\nname: ler\nsteps: []\n")]).is_err(), "com erro");
    }
}
