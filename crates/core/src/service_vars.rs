//! Marcas que um serviço usa para rodar em mais de um lugar (ADR 0037): na pasta do projeto e, ao mesmo
//! tempo, na worktree de cada tarefa, sem disputar porta nem banco.
//!
//! # Regras
//!
//! - As marcas valem **nos valores das variáveis de ambiente e na URL de saúde**, nunca no texto do comando:
//!   o comando é shell do usuário e lê a variável (`vite --port $PORT`), então nada daqui entra entre aspas.
//! - `{port}` é a porta deste serviço; `{port.<nome>}` é a de outro serviço do mesmo projeto, pelo nome, sem
//!   diferenciar maiúsculas. Com `:<número>` (`{port:1420}`, `{port.api:7400}`) a marca tem a porta que vale
//!   na pasta do projeto; na worktree de uma tarefa, quem dá a porta é o daemon. Sem o número, o serviço só
//!   sobe para uma tarefa. O nome pode ter dois-pontos (`{port.dev:api}`): só um número no fim é porta.
//! - `{data}` é uma pasta de dados do daemon, uma por projeto e uma por tarefa, a mesma para todos os
//!   serviços dali (o banco de um e o token que o outro lê ficam juntos).
//! - O que não é exatamente uma dessas marcas fica como está: um valor em JSON continua intacto.
//! - Este módulo só troca texto. Quem escolhe a porta livre e cria a pasta é o daemon
//!   (`crates/daemon/src/service.rs`).

/// Uma marca achada no texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Var<'a> {
    /// `{port}`, `{port:N}`, `{port.nome}` ou `{port.nome:N}`.
    Port { service: Option<&'a str>, default: Option<u16> },
    /// `{data}`.
    Data,
}

/// Tamanho máximo do miolo de uma marca (o nome de um serviço tem até 60 caracteres).
const MAX_INNER: usize = 80;

fn parse(inner: &str) -> Option<Var<'_>> {
    if inner == "data" {
        return Some(Var::Data);
    }
    let rest = inner.strip_prefix("port")?;
    let (target, default) = match rest.rsplit_once(':') {
        Some((target, number)) if number.bytes().all(|b| b.is_ascii_digit()) => {
            (target, Some(number.parse::<u16>().ok().filter(|p| *p > 0)?))
        }
        // O que vem depois dos dois-pontos não é porta: faz parte do nome (`{port.dev:api}`).
        _ => (rest, None),
    };
    let service = match target {
        "" => None,
        named => Some(named.strip_prefix('.').map(str::trim).filter(|n| !n.is_empty())?),
    };
    Some(Var::Port { service, default })
}

/// Troca cada marca de `text` pelo que `resolve` devolve. O erro de `resolve` recusa o texto inteiro.
pub fn expand(text: &str, resolve: &mut dyn FnMut(Var<'_>) -> Result<String, String>) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let var = after
            .find(['{', '}'])
            .filter(|end| *end <= MAX_INNER && after.as_bytes()[*end] == b'}')
            .and_then(|end| parse(&after[..end]).map(|var| (var, end)));
        match var {
            Some((var, end)) => {
                out.push_str(&resolve(var)?);
                rest = &after[end + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

/// O texto tem alguma marca?
pub fn has_vars(text: &str) -> bool {
    let mut found = false;
    let _ = expand(text, &mut |_| {
        found = true;
        Ok(String::new())
    });
    found
}

/// As marcas na pasta do projeto: a porta é a escrita na marca, e `{data}` é `data`.
pub fn in_project(text: &str, data: &str) -> Result<String, String> {
    expand(text, &mut |var| match var {
        Var::Data => Ok(data.to_owned()),
        Var::Port { default: Some(port), .. } => Ok(port.to_string()),
        Var::Port { service: None, default: None } => {
            Err("a marca {port} não diz a porta do serviço na pasta do projeto: escreva {port:<número>}".into())
        }
        Var::Port { service: Some(name), default: None } => Err(format!(
            "a marca {{port.{name}}} não diz a porta na pasta do projeto: escreva {{port.{name}:<número>}}"
        )),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marcas_trocadas_e_o_resto_intacto() {
        let mut seen = Vec::new();
        let out = expand(r#"http://localhost:{port:1420}/x?api={port.API do back:7400}&d={data}&j={"a":{"b":1}}{port}"#, &mut |var| {
            seen.push(format!("{var:?}"));
            Ok(match var {
                Var::Data => "/dados".into(),
                Var::Port { service: None, .. } => "5000".into(),
                Var::Port { service: Some(_), .. } => "6000".into(),
            })
        })
        .unwrap();
        assert_eq!(out, r#"http://localhost:5000/x?api=6000&d=/dados&j={"a":{"b":1}}5000"#);
        assert_eq!(seen.len(), 4);
        assert!(seen[1].contains("API do back") && seen[1].contains("7400"));
    }

    #[test]
    fn o_que_nao_e_marca_fica_como_esta() {
        for text in ["{porta}", "{port:0}", "{port:99999}", "{port.}", "{port.:8080}", "{port x}", "{data:1}", "{", "}{", "{{port", "é {dados} ç"] {
            assert_eq!(expand(text, &mut |_| panic!("{text}")).unwrap(), text, "{text}");
            assert!(!has_vars(text), "{text}");
        }
        assert!(has_vars("PORT={port}") && has_vars("{data}/x.db"));
        // Marca depois de uma chave solta ainda vale.
        assert_eq!(expand("{{port:80}", &mut |_| Ok("1".into())).unwrap(), "{1");
    }

    #[test]
    fn na_pasta_do_projeto_vale_a_porta_escrita() {
        assert_eq!(in_project("{port:1420}|{port.api:7400}|{data}/a.db", "/d").unwrap(), "1420|7400|/d/a.db");
        assert!(in_project("{port}", "/d").unwrap_err().contains("{port:<número>}"));
        assert!(in_project("{port.api}", "/d").unwrap_err().contains("{port.api:<número>}"));
        assert_eq!(in_project("sem marca", "/d").unwrap(), "sem marca");
    }

    #[test]
    fn dois_pontos_no_nome_do_servico() {
        let error = in_project("http://localhost:{port.dev:api}", "/d").unwrap_err();
        assert!(error.contains("{port.dev:api:<número>}"), "{error}");
        assert!(has_vars("{port.dev:api}"));
        assert_eq!(in_project("{port.dev:api:7400}", "/d").unwrap(), "7400");
        let named = expand("{port.dev:api}", &mut |var| {
            assert_eq!(var, Var::Port { service: Some("dev:api"), default: None });
            Ok("6000".into())
        });
        assert_eq!(named.unwrap(), "6000");
        // Porta impossível não vira nome, e sem o ponto não há serviço.
        for text in ["{port.api:0}", "{port.api:99999}", "{port.api:}", "{port:api}"] {
            assert!(!has_vars(text), "{text}");
        }
    }

    #[test]
    fn erro_do_resolvedor_recusa_o_texto() {
        assert_eq!(expand("a{port}b", &mut |_| Err("sem porta".into())).unwrap_err(), "sem porta");
    }
}
