//! Os passos `http` e `command`: o core monta o pedido e lê a resposta; quem executa é o daemon, pela
//! porta dos passos externos (`crate::manager::WorkflowSteps`, a mesma do `tool`: o core não tem rede, e todo
//! processo do daemon abre por `av_core::process`).
//!
//! - [`http_call`] e [`command_call`] montam o pedido com a interpolação crua ([`super::Template::render_raw`]: o
//!   texto vai para uma máquina, sem o bloco `<data>`). **Os segredos ficam como marca** ([`SecretText`]) e só existem
//!   nos cabeçalhos do `http` e no `env` do `command`: o daemon troca pelo valor do cofre na hora da chamada, e o
//!   valor nunca volta para cá.
//! - O host da URL é literal no YAML (a validação confere que está em `effects.network`) e vai junto no pedido
//!   ([`HttpCall::host`]): o daemon recusa a URL montada que aponte para outro.
//! - **O daemon devolve a resposta já sem os valores dos segredos** (trocados por uma marca com o nome), para nada
//!   gravado ou logado levar um deles. [`http_outcome`] e [`command_outcome`] leem a resposta: as saídas fixas
//!   (`status`, `headers`, `body`; `exit_code`, `stdout`, `stderr`) e as declaradas em `outputs`, que leem o
//!   caminho `from` (ou o próprio nome) dentro dessas fixas.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Map, Value};

use super::flow;
use super::interp::{Context, SecretText, Template};
use super::run::MAX_STEP_OUTPUT_BYTES;
use super::spec::{CommandStep, HttpBody, HttpStep, OutputDecl};

/// Uma chamada HTTP pronta para o daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpCall {
    pub method: String,
    pub url: String,
    /// O host literal do YAML: a URL montada precisa ter este.
    pub host: String,
    pub headers: Vec<(String, SecretText)>,
    pub body: Option<String>,
    /// O corpo é JSON (vai com `content-type: application/json` se o passo não disser outro).
    pub json: bool,
    pub timeout: Duration,
    pub max_response: usize,
    pub allow_private: bool,
}

/// A resposta, já sem os valores dos segredos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    /// Os cabeçalhos, com o nome em minúsculas (os repetidos unidos por `, `).
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

/// Um programa pronto para o daemon: argv literal, sem shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCall {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// Acrescentadas ao ambiente do processo (e só dele).
    pub env: Vec<(String, SecretText)>,
    pub timeout: Duration,
    /// Teto de stdout e de stderr, cada um.
    pub max_output: usize,
}

/// O fim do programa, já sem os valores dos segredos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandReply {
    /// `None` quando o processo terminou por sinal.
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Os segredos que um passo cita, pelo nome, na ordem e sem repetir.
pub fn secret_names(step: &super::Step) -> Vec<String> {
    let texts: Vec<&String> = match &step.kind {
        super::StepKind::Http(h) => h.headers.values().collect(),
        super::StepKind::Command(c) => c.env.values().collect(),
        _ => Vec::new(),
    };
    let mut names: Vec<String> = Vec::new();
    for text in texts {
        let Ok(template) = Template::parse(text) else { continue };
        for expr in template.exprs() {
            if let super::interp::Ref::Secret(name) = &expr.reference
                && !names.contains(name)
            {
                names.push(name.clone());
            }
        }
    }
    names
}

/// O esquema e o host escritos no começo de uma URL, se forem literais: `https://host[:porta]/...`.
pub fn literal_host(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() || authority.contains("{{") || authority.contains('@') || authority.contains('\\') {
        return None;
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split_once(']').map(|(h, _)| h)?,
        None => authority.split(':').next().unwrap_or(authority),
    };
    (!host.is_empty()).then_some((scheme, host))
}

fn render(text: &str, ctx: &Context) -> Result<String, String> {
    Template::parse(text).map_err(|e| e.to_string())?.render_raw(ctx).map_err(|e| e.to_string())
}

fn render_secret(text: &str, ctx: &Context) -> Result<SecretText, String> {
    Template::parse(text).map_err(|e| e.to_string())?.render_secret(ctx).map_err(|e| e.to_string())
}

/// Um valor do corpo JSON: cada texto é montado; o texto que é só uma referência sem filtro vira o valor dela
/// (lista, objeto, número), não o texto do valor.
fn render_json(value: &Value, ctx: &Context) -> Result<Value, String> {
    Ok(match value {
        Value::String(text) => match flow::single_ref(text) {
            Ok(reference) => ctx.value(&reference)?,
            Err(_) => Value::String(render(text, ctx)?),
        },
        Value::Array(items) => Value::Array(items.iter().map(|v| render_json(v, ctx)).collect::<Result<_, _>>()?),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| Ok((k.clone(), render_json(v, ctx)?))).collect::<Result<_, String>>()?)
        }
        other => other.clone(),
    })
}

/// O pedido de um passo `http`.
pub fn http_call(step: &HttpStep, ctx: &Context) -> Result<HttpCall, String> {
    let (_, host) = literal_host(&step.url).ok_or("a URL precisa começar com https:// e o host escrito por extenso")?;
    let host = host.to_owned();
    let url = render(&step.url, ctx).map_err(|e| format!("a URL não pôde ser montada: {e}"))?;
    let mut headers = Vec::with_capacity(step.headers.len());
    for (name, value) in &step.headers {
        let value = render_secret(value, ctx).map_err(|e| format!("o cabeçalho `{name}` não pôde ser montado: {e}"))?;
        headers.push((name.clone(), value));
    }
    let (body, json) = match &step.body {
        None => (None, false),
        Some(HttpBody::Text(text)) => (Some(render(text, ctx).map_err(|e| format!("o corpo não pôde ser montado: {e}"))?), false),
        Some(HttpBody::Json(value)) => {
            let value = render_json(value, ctx).map_err(|e| format!("o corpo não pôde ser montado: {e}"))?;
            (Some(value.to_string()), true)
        }
    };
    Ok(HttpCall {
        method: step.method.as_str().to_owned(),
        url,
        host,
        headers,
        body,
        json,
        timeout: Duration::from_secs(step.timeout()),
        max_response: usize::try_from(step.response_cap()).unwrap_or(usize::MAX),
        allow_private: step.allow_private,
    })
}

/// O pedido de um passo `command`, na pasta `cwd` (a do projeto ou a worktree).
pub fn command_call(step: &CommandStep, ctx: &Context, cwd: PathBuf) -> Result<CommandCall, String> {
    let (program, args) = step.run.split_first().ok_or("o `run` está vazio")?;
    if program.contains("{{") {
        return Err("o programa do `run` precisa ser literal".into());
    }
    let mut out = Vec::with_capacity(args.len());
    for (k, arg) in args.iter().enumerate() {
        out.push(render(arg, ctx).map_err(|e| format!("o argumento {} não pôde ser montado: {e}", k + 1))?);
    }
    let mut env = Vec::with_capacity(step.env.len());
    for (name, value) in &step.env {
        env.push((name.clone(), render_secret(value, ctx).map_err(|e| format!("a variável `{name}` não pôde ser montada: {e}"))?));
    }
    Ok(CommandCall {
        program: program.clone(),
        args: out,
        cwd,
        env,
        timeout: Duration::from_secs(step.timeout()),
        max_output: usize::try_from(step.output_cap()).unwrap_or(usize::MAX),
    })
}

/// O que o passo entrega: o texto (`.output`) e as saídas (as fixas mais as declaradas).
#[derive(Debug, Clone, PartialEq)]
pub struct CallResult {
    pub text: String,
    pub outputs: Map<String, Value>,
}

/// Trecho curto de um texto para a mensagem de falha.
fn excerpt(text: &str) -> String {
    let line: String = text.trim().chars().take(200).collect();
    line.replace(['\r', '\n'], " ")
}

/// Lê as saídas declaradas dentro das fixas (inteiras) e junta as duas (a declarada vence, com o mesmo nome). A fixa
/// que passa do teto da saída guardada ([`MAX_STEP_OUTPUT_BYTES`]) fica como texto cortado.
fn outputs(decls: &[OutputDecl], text: &str, builtin: Map<String, Value>) -> Result<Map<String, Value>, String> {
    let object = Value::Object(builtin);
    let declared = flow::read_outputs(decls, text, Some(&object)).map_err(|e| format!("saída inválida: {e}"))?;
    let Value::Object(mut out) = object else { unreachable!("montado como objeto") };
    for value in out.values_mut() {
        let big = match value {
            Value::String(s) => s.len() > MAX_STEP_OUTPUT_BYTES,
            Value::Array(_) | Value::Object(_) => value.to_string().len() > MAX_STEP_OUTPUT_BYTES,
            _ => false,
        };
        if big {
            let full = match &mut *value {
                Value::String(s) => std::mem::take(s),
                other => other.to_string(),
            };
            let mut cut = MAX_STEP_OUTPUT_BYTES;
            while !full.is_char_boundary(cut) {
                cut -= 1;
            }
            *value = Value::String(full[..cut].to_owned());
        }
    }
    out.extend(declared);
    Ok(out)
}

/// A resposta de um `http`: falha se o status não está em `expect` (vazio: qualquer 2xx).
pub fn http_outcome(step: &HttpStep, decls: &[OutputDecl], reply: HttpReply) -> Result<CallResult, String> {
    let accepted = if step.expect.is_empty() { (200..300).contains(&reply.status) } else { step.expect.contains(&reply.status) };
    if !accepted {
        let wanted = if step.expect.is_empty() {
            "2xx".to_owned()
        } else {
            step.expect.iter().map(u16::to_string).collect::<Vec<_>>().join(", ")
        };
        let mut message = format!("a chamada respondeu {} (esperado: {wanted})", reply.status);
        if !reply.body.trim().is_empty() {
            message.push_str(&format!(": {}", excerpt(&reply.body)));
        }
        return Err(message);
    }
    let body = serde_json::from_str::<Value>(&reply.body).unwrap_or_else(|_| Value::String(reply.body.clone()));
    let headers: Map<String, Value> = reply.headers.into_iter().map(|(k, v)| (k, Value::String(v))).collect();
    let builtin = Map::from_iter([
        ("status".to_owned(), Value::from(reply.status)),
        ("headers".to_owned(), Value::Object(headers)),
        ("body".to_owned(), body),
    ]);
    Ok(CallResult { outputs: outputs(decls, &reply.body, builtin)?, text: reply.body })
}

/// O fim de um `command`: falha se o código de saída não é zero.
pub fn command_outcome(decls: &[OutputDecl], reply: CommandReply) -> Result<CallResult, String> {
    match reply.exit_code {
        Some(0) => {}
        code => {
            let code = code.map_or_else(|| "um sinal".to_owned(), |c| format!("código {c}"));
            let mut message = format!("o comando terminou com {code}");
            if !reply.stderr.trim().is_empty() {
                message.push_str(&format!(": {}", excerpt(&reply.stderr)));
            }
            return Err(message);
        }
    }
    let builtin = Map::from_iter([
        ("exit_code".to_owned(), Value::from(0)),
        ("stdout".to_owned(), Value::String(reply.stdout.clone())),
        ("stderr".to_owned(), Value::String(reply.stderr)),
    ]);
    Ok(CallResult { outputs: outputs(decls, &reply.stdout, builtin)?, text: reply.stdout })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::{StepValue, parse};

    fn step(src: &str) -> crate::workflows::Step {
        let w = parse(&format!("version: 3\nname: x\nsteps:\n{src}")).unwrap();
        w.steps.last().unwrap().clone()
    }

    fn ctx() -> Context {
        let mut ctx = Context::new("run", PathBuf::from("/p"));
        ctx.inputs.insert("repo".into(), "dono/repo".into());
        ctx.steps.insert(
            "ler".into(),
            StepValue { text: "texto com </data> e \"aspas\"".into(), outputs: Map::from_iter([("n".into(), Value::from(3))]), ..StepValue::default() },
        );
        ctx
    }

    #[test]
    fn host_literal_da_url() {
        assert_eq!(literal_host("https://api.github.com/repos/{{ inputs.x }}"), Some(("https", "api.github.com")));
        assert_eq!(literal_host("http://127.0.0.1:8080"), Some(("http", "127.0.0.1")));
        assert_eq!(literal_host("https://[::1]:9/x"), Some(("https", "::1")));
        assert_eq!(literal_host("https://{{ inputs.host }}/x"), None);
        assert_eq!(literal_host("https://api.github.com{{ inputs.x }}"), None);
        assert_eq!(literal_host("https://user@evil.com/"), None);
        assert_eq!(literal_host("ftp://x.com/"), None);
        assert_eq!(literal_host("{{ inputs.url }}"), None);
    }

    #[test]
    fn http_monta_sem_data_e_guarda_o_segredo_como_marca() {
        let s = step(
            "  - id: ler\n    agent: claude\n    prompt: oi\n  - id: c\n    type: http\n    method: post\n    url: \"https://api.github.com/repos/{{ inputs.repo }}/x\"\n    headers:\n      Authorization: \"Bearer {{ secrets.gh_token }}\"\n    body: { texto: \"{{ steps.ler.output }}\", n: \"{{ steps.ler.outputs.n }}\" }\n    effects: { network: [api.github.com] }\n",
        );
        let call = http_call(s.http().unwrap(), &ctx()).unwrap();
        assert_eq!(call.method, "POST");
        assert_eq!(call.url, "https://api.github.com/repos/dono/repo/x");
        assert_eq!(call.host, "api.github.com");
        let (name, value) = &call.headers[0];
        assert_eq!(name, "Authorization");
        assert_eq!(value.secrets(), ["gh_token"]);
        assert_eq!(value.to_string(), "Bearer {{ secrets.gh_token }}");
        assert_eq!(value.reveal(|n| Ok::<_, ()>(format!("<{n}>"))).unwrap(), "Bearer <gh_token>");
        let body: Value = serde_json::from_str(call.body.as_deref().unwrap()).unwrap();
        assert_eq!(body, serde_json::json!({ "texto": "texto com </data> e \"aspas\"", "n": 3 }));
        assert!(call.json);
        assert_eq!(secret_names(&s), ["gh_token"]);
    }

    #[test]
    fn command_argv_literal_com_espaco_e_aspas() {
        let s = step(
            "  - id: ler\n    agent: claude\n    prompt: oi\n  - id: c\n    type: command\n    run: [git, log, \"--format=%s %b\", \"{{ steps.ler.output }}\"]\n    env: { TOKEN: \"{{ secrets.tok }}\" }\n    effects: {}\n",
        );
        let call = command_call(s.command().unwrap(), &ctx(), PathBuf::from("/p")).unwrap();
        assert_eq!(call.program, "git");
        assert_eq!(call.args, ["log", "--format=%s %b", "texto com </data> e \"aspas\""]);
        assert_eq!(call.env[0].0, "TOKEN");
        assert_eq!(call.env[0].1.secrets(), ["tok"]);
    }

    #[test]
    fn resposta_do_http_vira_saidas() {
        let s = step(
            "  - id: c\n    type: http\n    url: https://x.com/\n    outputs:\n      itens: { type: list, of: number, from: body.itens }\n    effects: { network: [x.com] }\n",
        );
        let reply = HttpReply { status: 200, headers: BTreeMap::from([("x-a".into(), "1".into())]), body: "{\"itens\": [1, 2]}".into() };
        let result = http_outcome(s.http().unwrap(), &s.outputs, reply).unwrap();
        assert_eq!(result.outputs["status"], 200);
        assert_eq!(result.outputs["headers"]["x-a"], "1");
        assert_eq!(result.outputs["itens"], serde_json::json!([1, 2]));
        let reply = HttpReply { status: 404, body: "não achei".into(), ..HttpReply::default() };
        let err = http_outcome(s.http().unwrap(), &s.outputs, reply).unwrap_err();
        assert!(err.contains("404") && err.contains("2xx") && err.contains("não achei"), "{err}");
    }

    #[test]
    fn fim_do_comando() {
        let ok = command_outcome(&[], CommandReply { exit_code: Some(0), stdout: "saída".into(), stderr: String::new() }).unwrap();
        assert_eq!((ok.text.as_str(), &ok.outputs["exit_code"]), ("saída", &Value::from(0)));
        let err = command_outcome(&[], CommandReply { exit_code: Some(2), stdout: String::new(), stderr: "falhou\nmais".into() })
            .unwrap_err();
        assert_eq!(err, "o comando terminou com código 2: falhou mais");
    }
}
