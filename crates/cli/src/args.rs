//! Interpretação de argumentos que não cabem no clap: horário de `--at`, operações de
//! etiquetas (`+bug -refactor`) e as cópias de uma tarefa para `--also`.

use anyhow::bail;
use av_core::{AgentKind, TaskSpec, TaskStatus};
use chrono::{DateTime, Days, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};

/// Formatos de data e hora aceitos em `--at`, no fuso local.
const DATE_TIME_FORMATS: [&str; 6] =
    ["%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S", "%d/%m/%Y %H:%M", "%d/%m/%Y %H:%M:%S"];
const TIME_FORMATS: [&str; 2] = ["%H:%M", "%H:%M:%S"];

/// Converte o `--at` em instante UTC. Aceita RFC 3339, data e hora locais
/// (`2026-11-25 22:00`, `25/11/2026 22:00`) ou só a hora (`22:00`): hoje, ou amanhã se já passou.
pub fn parse_at<Tz: TimeZone>(input: &str, now: &DateTime<Tz>) -> anyhow::Result<DateTime<Utc>> {
    let input = input.trim();
    if let Ok(at) = DateTime::parse_from_rfc3339(input) {
        return future(at.to_utc(), now, input);
    }
    let tz = now.timezone();
    let local = |naive: NaiveDateTime| {
        tz.from_local_datetime(&naive)
            .earliest()
            .map(|d| d.to_utc())
            .ok_or_else(|| anyhow::anyhow!("`{input}` não existe no fuso local (mudança de horário de verão)"))
    };
    if let Some(naive) = DATE_TIME_FORMATS.iter().find_map(|f| NaiveDateTime::parse_from_str(input, f).ok()) {
        return future(local(naive)?, now, input);
    }
    if let Some(time) = TIME_FORMATS.iter().find_map(|f| NaiveTime::parse_from_str(input, f).ok()) {
        let today: NaiveDate = now.date_naive();
        let at = local(today.and_time(time))?;
        if at > now.to_utc() {
            return Ok(at);
        }
        let tomorrow = today.checked_add_days(Days::new(1)).expect("data dentro do intervalo");
        return local(tomorrow.and_time(time));
    }
    bail!("horário inválido: `{input}` (use \"2026-11-25 22:00\" ou \"22:00\")")
}

fn future<Tz: TimeZone>(at: DateTime<Utc>, now: &DateTime<Tz>, input: &str) -> anyhow::Result<DateTime<Utc>> {
    if at <= now.to_utc() {
        bail!("o horário `{input}` já passou");
    }
    Ok(at)
}

/// Aplica os argumentos de `av label` às etiquetas atuais. Com algum `+`/`-`, adiciona e remove
/// (o que vier sem sinal também é adicionado); sem nenhum sinal, a lista passa a ser a dada.
/// Os nomes são normalizados como no daemon, então `-Bug` remove `bug`.
pub fn apply_labels(current: &[String], args: &[String]) -> anyhow::Result<Vec<String>> {
    let normalize = |label: &str| av_core::normalize_label(label).map_err(anyhow::Error::msg);
    let signed = args.iter().any(|a| a.starts_with('+') || a.starts_with('-'));
    let mut labels: Vec<String> = if signed { current.to_vec() } else { Vec::new() };
    for arg in args {
        if let Some(name) = arg.strip_prefix('-') {
            if let Some(name) = normalize(name)? {
                labels.retain(|l| *l != name);
            }
        } else if let Some(name) = normalize(arg.strip_prefix('+').unwrap_or(arg))?
            && !labels.contains(&name)
        {
            labels.push(name);
        }
    }
    Ok(labels)
}

/// As cópias de `--also`: o mesmo pedido para cada outra CLI. Modelo e esforço ficam de fora
/// (são da CLI principal) e todas rodam em worktree, para dar para comparar o resultado.
/// Repetições e a própria CLI principal são ignoradas.
pub fn also_specs(base: &TaskSpec, also: &[AgentKind]) -> Vec<TaskSpec> {
    let mut seen = vec![base.agent];
    let mut out = Vec::new();
    for &agent in also {
        if seen.contains(&agent) {
            continue;
        }
        seen.push(agent);
        // Modelo, esforço e conta são da CLI pedida.
        let account = base.account.clone().filter(|_| agent == AgentKind::ClaudeCode);
        out.push(TaskSpec { agent, model: None, effort: None, account, isolated: true, ..base.clone() });
    }
    out
}

/// Acha o projeto por `.` (o que contém `cwd`), pasta (também relativa a `cwd`), nome (sem maiúsculas) ou prefixo do id.
/// Um nome repetido é erro: agir no primeiro poderia pausar ou buscar o projeto errado.
pub fn find_project<'a>(projects: &'a [av_core::Project], query: &str, cwd: &str) -> anyhow::Result<&'a av_core::Project> {
    let query = query.trim();
    let found: Vec<&av_core::Project> = if query == "." {
        projects.iter().filter(|p| av_core::paths::is_within(cwd, &p.path)).max_by_key(|p| p.path.len()).into_iter().collect()
    } else if let Some(p) = projects.iter().find(|p| av_core::paths::same(&p.path, query)) {
        vec![p]
    } else {
        let name = query.to_lowercase();
        let named: Vec<&av_core::Project> = projects.iter().filter(|p| p.name.to_lowercase() == name).collect();
        if named.len() > 1 {
            bail!("há {} projetos chamados `{query}`; use o id (veja `av projects`) ou a pasta", named.len());
        }
        let dir = std::path::Path::new(cwd).join(query);
        let dir = av_core::paths::canonicalize(dir).ok().filter(|_| !query.is_empty()).map(|d| d.display().to_string());
        if !named.is_empty() {
            named
        } else if let Some(p) = projects.iter().find(|p| dir.as_deref().is_some_and(|d| av_core::paths::same(&p.path, d))) {
            vec![p]
        } else {
            projects.iter().filter(|p| id_prefix(p.id, query)).collect()
        }
    };
    match found.as_slice() {
        [one] => Ok(one),
        [] => anyhow::bail!("nenhum projeto casa com `{query}` (veja `av projects`)"),
        _ => anyhow::bail!("`{query}` casa com mais de um projeto; use mais letras do id"),
    }
}

/// Acha um item pelo nome (sem diferenciar maiúsculas) ou por um prefixo único do id: bots (`av bot`) e
/// agendamentos (`av schedule`). `what` nomeia o item nos erros e `list` é o comando que lista.
pub fn find_named<'a, T>(
    items: &'a [T],
    query: &str,
    key: impl Fn(&T) -> (&str, uuid::Uuid),
    what: &str,
    list: &str,
) -> anyhow::Result<&'a T> {
    let query = query.trim();
    let lower = query.to_lowercase();
    let by_name: Vec<&T> = items.iter().filter(|i| key(i).0.to_lowercase() == lower).collect();
    match by_name.as_slice() {
        [one] => return Ok(one),
        [] => {}
        _ => anyhow::bail!("há mais de um {what} chamado `{query}`; use o id"),
    }
    let prefix = lower;
    let found: Vec<&T> = items
        .iter()
        .filter(|i| {
            let id = key(i).1;
            id_prefix(id, &prefix)
        })
        .collect();
    match found.as_slice() {
        [one] => Ok(one),
        [] => anyhow::bail!("nenhum {what} chamado `{query}` (veja `{list}`)"),
        _ => anyhow::bail!("`{query}` casa com mais de um {what}; use mais letras do id"),
    }
}

/// Acha o token com escopo pelo id inteiro ou por um prefixo único dele.
pub fn find_api_token<'a>(tokens: &'a [av_core::store::ApiToken], query: &str) -> anyhow::Result<&'a av_core::store::ApiToken> {
    let query = query.trim().to_lowercase();
    let found: Vec<&av_core::store::ApiToken> = tokens
        .iter()
        .filter(|t| id_prefix(t.id, &query))
        .collect();
    match found.as_slice() {
        [one] => Ok(one),
        [] => anyhow::bail!("nenhum token com id começando por `{query}` (veja `av token list`)"),
        _ => anyhow::bail!("`{query}` casa com mais de um token; use mais letras do id"),
    }
}

/// Tipos de evento que `av logs --only` aceita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventFilter {
    User,
    Message,
    Thinking,
    Tool,
    Error,
    Result,
}

pub fn parse_event_kind(text: &str) -> Result<EventFilter, String> {
    Ok(match text.trim() {
        "user" => EventFilter::User,
        "message" => EventFilter::Message,
        "thinking" => EventFilter::Thinking,
        "tool" => EventFilter::Tool,
        "error" => EventFilter::Error,
        "result" => EventFilter::Result,
        other => return Err(format!("tipo desconhecido: {other} (use user, message, thinking, tool, error ou result)")),
    })
}

/// `av logs -n`: de 1 ao teto de `events?tail=` no daemon, que cortaria um número maior sem avisar.
pub fn parse_tail(text: &str) -> Result<usize, String> {
    const MAX: usize = 1000;
    text.trim()
        .parse()
        .ok()
        .filter(|n| (1..=MAX).contains(n))
        .ok_or_else(|| format!("quantidade inválida: {text} (use de 1 a {MAX}; sem -n saem todos os eventos)"))
}

/// Status que `av ps --status` aceita.
pub fn parse_status(text: &str) -> Result<TaskStatus, String> {
    text.trim().to_ascii_lowercase().parse().map_err(|e| {
        format!("{e} (use queued, running, waiting, blocked, review, completed, failed ou cancelled)")
    })
}

/// Etiqueta de `av ps --label`, normalizada como no daemon. Vazia é erro: o daemon a trataria como sem filtro.
pub fn parse_label(text: &str) -> Result<String, String> {
    av_core::normalize_label(text)?.ok_or_else(|| "a etiqueta está vazia".into())
}

/// Os `n` últimos itens da lista.
pub fn last<T>(mut list: Vec<T>, n: usize) -> Vec<T> {
    list.split_off(list.len().saturating_sub(n))
}

/// Se o evento entra em `av logs`: depois de `since` e de um dos tipos pedidos (vazio: todos).
pub fn keep_event(ev: &av_core::TaskEvent, since: Option<chrono::DateTime<chrono::Utc>>, only: &[EventFilter]) -> bool {
    use av_core::EventKind as K;
    if since.is_some_and(|cutoff| ev.ts < cutoff) {
        return false;
    }
    if only.is_empty() {
        return true;
    }
    let kind = match &ev.kind {
        K::UserMessage { .. } | K::Delivery { .. } => EventFilter::User,
        K::Message { .. } => EventFilter::Message,
        K::Thinking { .. } => EventFilter::Thinking,
        K::ToolCall { .. } | K::ToolResult { .. } | K::Script { .. } => EventFilter::Tool,
        K::Error { .. } | K::Stderr { .. } => EventFilter::Error,
        K::Result { .. } => EventFilter::Result,
        _ => return false,
    };
    only.contains(&kind)
}

/// Onde `av mcp install`/`uninstall` mexe (o Claude Code uma vez por conta). Sem `chosen`: ligar onde a CLI
/// existe e desligar onde há o que tirar. Com `chosen`, só nelas: liga em todas as contas; desliga só nas contas
/// em que há o que tirar, ou na principal (a primeira) quando não há em nenhuma, para dizer que não estava ligada.
pub fn link_targets<'a>(links: &'a [av_core::cli_link::CliLink], chosen: &[AgentKind], on: bool) -> Vec<&'a av_core::cli_link::CliLink> {
    let present = |l: &av_core::cli_link::CliLink| l.linked || l.skill != av_core::cli_skill::SkillState::Missing;
    links
        .iter()
        .enumerate()
        .filter(|(i, l)| {
            if chosen.is_empty() {
                return if on { l.available } else { present(l) };
            }
            if !chosen.contains(&l.agent) {
                return false;
            }
            let main = links.iter().position(|o| o.agent == l.agent) == Some(*i);
            on || present(l) || (main && !links.iter().any(|o| o.agent == l.agent && present(o)))
        })
        .map(|(_, l)| l)
        .collect()
}

/// Os nomes pedidos que `known` não reconhece, na ordem e sem repetir.
pub fn missing(names: &[String], known: impl Fn(&str) -> bool) -> Vec<&String> {
    let mut out: Vec<&String> = Vec::new();
    for name in names.iter().filter(|name| !known(name)) {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// Código de saída do `av wait`: 0 todas terminaram bem, 1 alguma falhou ou foi cancelada, 2 alguma não terminou.
pub fn wait_code(tasks: &[av_core::Task]) -> i32 {
    if tasks.iter().any(|t| !t.status.is_settled()) {
        2
    } else if tasks.iter().all(|t| t.status.succeeded()) {
        0
    } else {
        1
    }
}

/// Duração em segundos, até 24 h: "90s", "30m", "2h" ou só o número (minutos).
pub fn parse_duration(text: &str) -> Result<u32, String> {
    let secs = duration_secs(text)?;
    if secs == 0 || secs > 86_400 {
        return Err("o tempo máximo precisa ficar entre 1 segundo e 24 horas".into());
    }
    Ok(secs)
}

/// O intervalo de `av logs --since`: como [`parse_duration`], mais "7d", até 365 dias. A CLI lê todos os eventos e corta aqui.
pub fn parse_since(text: &str) -> Result<u32, String> {
    const DAY: u32 = 86_400;
    let secs = match text.trim().strip_suffix('d') {
        Some(days) => days.trim().parse::<u32>().ok().map(|days| days.saturating_mul(DAY)),
        None => duration_secs(text).ok(),
    };
    let secs = secs.ok_or_else(|| format!("tempo inválido: {text} (use 90s, 30m, 2h ou 7d)"))?;
    if secs == 0 || secs > 365 * DAY {
        return Err("o intervalo precisa ficar entre 1 segundo e 365 dias".into());
    }
    Ok(secs)
}

fn duration_secs(text: &str) -> Result<u32, String> {
    let text = text.trim();
    let (number, unit) = match text.char_indices().find(|(_, c)| !c.is_ascii_digit()) {
        Some((i, _)) => text.split_at(i),
        None => (text, "m"),
    };
    let n: u32 = number.parse().map_err(|_| format!("tempo inválido: {text}"))?;
    match unit.trim() {
        "s" => Ok(n),
        "m" | "min" => Ok(n.saturating_mul(60)),
        "h" => Ok(n.saturating_mul(3600)),
        _ => Err(format!("tempo inválido: {text} (use 90s, 30m ou 2h)")),
    }
}

/// Uma variável de modelo em `--var nome=valor` (o valor pode ter `=`).
pub fn parse_var(text: &str) -> Result<(String, String), String> {
    let (name, value) = text.split_once('=').ok_or_else(|| format!("variável sem valor: {text} (use nome=valor)"))?;
    let name = name.trim();
    if name.is_empty() {
        return Err(format!("variável sem nome: {text} (use nome=valor)"));
    }
    Ok((name.to_owned(), value.to_owned()))
}

/// Os valores das variáveis `{{nome}}` do prompt de um modelo, conferidos antes de pedir ao daemon:
/// nome repetido, variável que o modelo não tem e variável que ficou sem valor viram erro, com os
/// nomes que o modelo espera.
pub fn template_values(prompt: &str, vars: &[(String, String)]) -> anyhow::Result<std::collections::HashMap<String, String>> {
    let expected = av_core::template_vars::variables(prompt);
    let listed = || if expected.is_empty() { "nenhuma".to_owned() } else { expected.join(", ") };
    let mut values = std::collections::HashMap::new();
    for (name, value) in vars {
        if !expected.contains(name) {
            bail!("o modelo não tem a variável {name} (variáveis do modelo: {})", listed());
        }
        if values.insert(name.clone(), value.clone()).is_some() {
            bail!("a variável {name} apareceu mais de uma vez");
        }
    }
    let missing: Vec<&str> = expected
        .iter()
        .filter(|name| values.get(*name).is_none_or(|v: &String| v.trim().is_empty()))
        .map(String::as_str)
        .collect();
    if !missing.is_empty() {
        let hint: Vec<String> = missing.iter().map(|n| format!("--var {n}=...")).collect();
        bail!("faltam valores para: {} (use {})", missing.join(", "), hint.join(" "));
    }
    Ok(values)
}

/// O id começa com `query`, com ou sem hífens (`av projects --json` mostra com, o resto da CLI sem).
/// Consulta vazia não casa com nada.
pub fn id_prefix(id: uuid::Uuid, query: &str) -> bool {
    let query = query.to_ascii_lowercase();
    !query.is_empty() && (id.to_string().starts_with(&query) || id.simple().to_string().starts_with(&query))
}

#[cfg(test)]
mod tests {
    #[test]
    fn prefixo_do_id_casa_com_e_sem_hifens() {
        let id = uuid::Uuid::parse_str("3f2a1b4c-9d8e-4000-8000-000000000001").unwrap();
        assert!(id_prefix(id, "3f2a1b4c-9d"));
        assert!(id_prefix(id, "3F2A1B4C9D8E"));
        assert!(!id_prefix(id, ""));
        assert!(!id_prefix(id, "3f2b"));
    }


    #[test]
    fn desligar_so_mexe_nas_contas_ligadas() {
        use av_core::cli_link::CliLink;
        use av_core::cli_skill::SkillState;
        let link = |agent, account: Option<&str>, linked| CliLink {
            agent,
            account: account.map(str::to_owned),
            available: true,
            linked,
            command: None,
            config: String::new(),
            command_found: linked,
            skill: SkillState::Missing,
            skill_path: String::new(),
            session_hooks: None,
        };
        let links = [
            link(AgentKind::ClaudeCode, Some("claude"), false),
            link(AgentKind::ClaudeCode, Some("claude-work"), true),
            link(AgentKind::Codex, None, false),
        ];
        let names = |targets: Vec<&CliLink>| targets.iter().map(|l| (l.agent, l.account.clone())).collect::<Vec<_>>();
        let work = (AgentKind::ClaudeCode, Some("claude-work".to_owned()));
        let main = (AgentKind::ClaudeCode, Some("claude".to_owned()));
        assert_eq!(names(link_targets(&links, &[AgentKind::ClaudeCode], false)), std::slice::from_ref(&work));
        assert_eq!(names(link_targets(&links, &[], false)), std::slice::from_ref(&work));
        // Ligar pelo nome vale em todas as contas.
        assert_eq!(names(link_targets(&links, &[AgentKind::ClaudeCode], true)), [main, work]);
        // Nada a tirar em conta nenhuma: tenta uma vez, para dizer que não estava ligada.
        assert_eq!(names(link_targets(&links, &[AgentKind::Codex], false)), [(AgentKind::Codex, None)]);
    }

    #[test]
    fn token_pelo_id_ou_prefixo_unico() {
        let token = |id: &str| av_core::store::ApiToken {
            id: id.parse().unwrap(),
            name: "t".into(),
            scopes: vec!["tasks:read".into()],
            created_at: chrono::Utc::now(),
            last_used_at: None,
        };
        let tokens = [token("abcdef12-0000-0000-0000-000000000000"), token("abd00000-0000-0000-0000-000000000000")];
        assert_eq!(super::find_api_token(&tokens, "abcd").unwrap().id, tokens[0].id);
        assert_eq!(super::find_api_token(&tokens, "ABD").unwrap().id, tokens[1].id);
        assert_eq!(super::find_api_token(&tokens, "abd00000-0000-0000-0000-000000000000").unwrap().id, tokens[1].id);
        assert!(super::find_api_token(&tokens, "ab").is_err(), "ambíguo");
        assert!(super::find_api_token(&tokens, "ff").is_err());
        assert!(super::find_api_token(&tokens, "").is_err());
    }

    #[test]
    fn bot_e_agendamento_pelo_nome_ou_prefixo_do_id() {
        let items = [
            ("Revisor", uuid::Uuid::parse_str("abcdef12-0000-0000-0000-000000000000").unwrap()),
            ("Relatório", uuid::Uuid::parse_str("abd00000-0000-0000-0000-000000000000").unwrap()),
            ("abd", uuid::Uuid::parse_str("12000000-0000-0000-0000-000000000000").unwrap()),
        ];
        let find = |query: &str| super::find_named(&items, query, |i| (i.0, i.1), "bot", "av bot ls").map(|i| i.0);
        assert_eq!(find("revisor").unwrap(), "Revisor");
        assert_eq!(find(" RELATÓRIO ").unwrap(), "Relatório");
        assert_eq!(find("abcd").unwrap(), "Revisor");
        // O nome ganha do prefixo do id.
        assert_eq!(find("abd").unwrap(), "abd");
        let err = find("ab").unwrap_err().to_string();
        assert!(err.contains("mais de um bot"), "{err}");
        let err = find("ff").unwrap_err().to_string();
        assert!(err.contains("nenhum bot chamado `ff`") && err.contains("av bot ls"), "{err}");
        assert!(find("").is_err());
        let twins = [("Igual", uuid::Uuid::from_u128(1)), ("igual", uuid::Uuid::from_u128(2))];
        assert!(super::find_named(&twins, "igual", |i| (i.0, i.1), "bot", "av bot ls").unwrap_err().to_string().contains("use o id"));
    }

    #[test]
    fn var_separa_nome_e_valor_no_primeiro_igual() {
        assert_eq!(parse_var("ticket=AB-12").unwrap(), ("ticket".into(), "AB-12".into()));
        assert_eq!(parse_var(" filtro = a=b").unwrap(), ("filtro".into(), " a=b".into()));
        assert_eq!(parse_var("vazio=").unwrap(), ("vazio".into(), String::new()));
        assert!(parse_var("sem-igual").is_err());
        assert!(parse_var("=valor").is_err());
    }

    #[test]
    fn valores_do_modelo_conferem_nomes_repetidos_desconhecidos_e_faltando() {
        let prompt = "Revise {{ticket}} no módulo {{modulo}}; depois {{ticket}} de novo.";
        let var = |n: &str, v: &str| (n.to_owned(), v.to_owned());
        let ok = template_values(prompt, &[var("ticket", "AB-12"), var("modulo", "core")]).unwrap();
        assert_eq!(ok.len(), 2);
        assert_eq!(ok["modulo"], "core");

        let falta = template_values(prompt, &[var("ticket", "AB-12")]).unwrap_err().to_string();
        assert!(falta.contains("faltam valores para: modulo") && falta.contains("--var modulo=..."), "{falta}");
        let em_branco = template_values(prompt, &[var("ticket", " "), var("modulo", "core")]).unwrap_err();
        assert!(em_branco.to_string().contains("ticket"));
        let desconhecida = template_values(prompt, &[var("outra", "x")]).unwrap_err().to_string();
        assert!(desconhecida.contains("não tem a variável outra") && desconhecida.contains("ticket, modulo"), "{desconhecida}");
        let repetida = template_values(prompt, &[var("ticket", "a"), var("ticket", "b")]).unwrap_err();
        assert!(repetida.to_string().contains("mais de uma vez"));

        // Modelo sem variáveis: nada a pedir, e qualquer --var é erro.
        assert!(template_values("sem variáveis", &[]).unwrap().is_empty());
        assert!(template_values("sem variáveis", &[var("x", "1")]).unwrap_err().to_string().contains("nenhuma"));
    }
    use super::*;
    use chrono::FixedOffset;

    /// 24/11/2026 15:30 em UTC-3.
    fn now() -> DateTime<FixedOffset> {
        FixedOffset::west_opt(3 * 3600).unwrap().with_ymd_and_hms(2026, 11, 24, 15, 30, 0).unwrap()
    }

    fn utc(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    #[test]
    fn at_aceita_data_e_hora_locais() {
        assert_eq!(parse_at("2026-11-25 22:00", &now()).unwrap(), utc("2026-11-26T01:00:00Z"));
        assert_eq!(parse_at("2026-11-25T22:00", &now()).unwrap(), utc("2026-11-26T01:00:00Z"));
        assert_eq!(parse_at("25/11/2026 22:00:30", &now()).unwrap(), utc("2026-11-26T01:00:30Z"));
        assert_eq!(parse_at("2026-11-25T22:00:00Z", &now()).unwrap(), utc("2026-11-25T22:00:00Z"));
    }

    #[test]
    fn at_so_com_hora_e_hoje_ou_amanha() {
        assert_eq!(parse_at("22:00", &now()).unwrap(), utc("2026-11-25T01:00:00Z"));
        assert_eq!(parse_at(" 09:15 ", &now()).unwrap(), utc("2026-11-25T12:15:00Z"));
        // A hora exata de agora já passou: fica para amanhã.
        assert_eq!(parse_at("15:30", &now()).unwrap(), utc("2026-11-25T18:30:00Z"));
    }

    #[test]
    fn at_recusa_passado_e_formato_desconhecido() {
        assert!(parse_at("2026-11-24 10:00", &now()).unwrap_err().to_string().contains("já passou"));
        assert!(parse_at("amanhã", &now()).unwrap_err().to_string().contains("horário inválido"));
        assert!(parse_at("25:00", &now()).is_err());
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn etiquetas_com_sinal_adicionam_e_removem() {
        let current = strings(&["refactor", "ui"]);
        let out = apply_labels(&current, &strings(&["+bug", "-refactor", "sprint-12"])).unwrap();
        assert_eq!(out, strings(&["ui", "bug", "sprint-12"]));
        // Normaliza antes de comparar e não repete.
        let out = apply_labels(&current, &strings(&["-UI", "+Refactor", "+novo item"])).unwrap();
        assert_eq!(out, strings(&["refactor", "novo-item"]));
    }

    #[test]
    fn etiquetas_sem_sinal_substituem_a_lista() {
        let out = apply_labels(&strings(&["velha"]), &strings(&["Bug", "bug", "sprint-12"])).unwrap();
        assert_eq!(out, strings(&["bug", "sprint-12"]));
        assert!(apply_labels(&[], &strings(&["com/barra"])).is_err());
    }

    #[test]
    fn projeto_por_ponto_pasta_nome_ou_id() {
        let project = |name: &str, path: &str| -> av_core::Project {
            serde_json::from_value(serde_json::json!({
                "id": uuid::Uuid::new_v4(), "name": name, "path": path, "created_at": "2026-11-24T00:00:00Z"
            }))
            .unwrap()
        };
        let list = [project("app", "/w/app"), project("Site", "/w/app/site"), project("api", "/w/api")];
        assert_eq!(find_project(&list, ".", "/w/app/site/src").unwrap().name, "Site");
        assert_eq!(find_project(&list, ".", "/w/app/lib").unwrap().name, "app");
        assert!(find_project(&list, ".", "/outro").is_err());
        assert_eq!(find_project(&list, "/w/api/", "/").unwrap().name, "api");
        assert_eq!(find_project(&list, "site", "/").unwrap().name, "Site");
        let prefix = &list[2].id.simple().to_string()[..8];
        assert_eq!(find_project(&list, prefix, "/").unwrap().name, "api");
        assert!(find_project(&list, "nada", "/").is_err());
        assert!(find_project(&list, "", "/").is_err());
    }

    #[test]
    fn projeto_por_pasta_relativa_acento_e_nome_repetido() {
        let root = tempfile::tempdir().unwrap();
        let root = av_core::paths::canonicalize(root.path()).unwrap();
        let project = |name: &str, dir: &str| -> av_core::Project {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            serde_json::from_value(serde_json::json!({
                "id": uuid::Uuid::new_v4(), "name": name, "path": root.join(dir).display().to_string(), "created_at": "2026-11-24T00:00:00Z"
            }))
            .unwrap()
        };
        let list = [project("api", "um"), project("API", "dois"), project("Área Web", "web")];
        let cwd = root.join("web").display().to_string();
        assert_eq!(find_project(&list, "../dois", &cwd).unwrap().id, list[1].id);
        assert_eq!(find_project(&list, "./", &cwd).unwrap().id, list[2].id);
        assert_eq!(find_project(&list, "área web", "/").unwrap().id, list[2].id);
        let err = find_project(&list, "api", &cwd).unwrap_err().to_string();
        assert!(err.contains("2 projetos") && err.contains("id") && err.contains("pasta"), "{err}");
    }

    #[test]
    fn logs_filtram_por_tempo_e_tipo() {
        let ev = |kind: serde_json::Value, ts: &str| -> av_core::TaskEvent {
            let mut v = kind;
            v["task_id"] = serde_json::json!(uuid::Uuid::nil());
            v["seq"] = serde_json::json!(1);
            v["ts"] = serde_json::json!(ts);
            serde_json::from_value(v).unwrap()
        };
        let tool = ev(serde_json::json!({"type": "tool_call", "id": "c", "name": "Bash", "input": {}}), "2026-11-24T10:00:00Z");
        let err = ev(serde_json::json!({"type": "stderr", "line": "falhou"}), "2026-11-24T10:05:00Z");
        let msg = ev(serde_json::json!({"type": "message", "text": "oi"}), "2026-11-24T10:06:00Z");
        let cutoff = Some("2026-11-24T10:01:00Z".parse().unwrap());
        assert!(keep_event(&tool, None, &[]));
        assert!(!keep_event(&tool, cutoff, &[]));
        assert!(keep_event(&err, cutoff, &[EventFilter::Error]));
        assert!(!keep_event(&msg, cutoff, &[EventFilter::Error, EventFilter::Tool]));
        assert!(keep_event(&tool, None, &[EventFilter::Tool]));
        assert!(parse_event_kind("nada").is_err());
    }

    #[test]
    fn cauda_vai_de_um_ao_teto_do_daemon() {
        assert_eq!(parse_tail("20"), Ok(20));
        assert_eq!(parse_tail("1000"), Ok(1000));
        for bad in ["0", "1001", "-3", "x"] {
            assert!(parse_tail(bad).unwrap_err().contains("de 1 a 1000"), "{bad}");
        }
        assert_eq!(last(vec![1, 2, 3], 2), [2, 3]);
        assert_eq!(last(vec![1], 5), [1]);
    }

    #[test]
    fn status_e_etiqueta_invalidos_dizem_o_que_vale() {
        assert_eq!(parse_status("Failed"), Ok(TaskStatus::Failed));
        let err = parse_status("done").unwrap_err();
        assert!(err.contains("done") && err.contains("completed"), "{err}");
        assert_eq!(parse_label("Novo Item").unwrap(), "novo-item");
        assert!(parse_label(" ").unwrap_err().contains("vazia"));
        assert!(parse_label("com/barra").is_err());
    }

    #[test]
    fn wait_sai_com_codigo_conforme_os_estados() {
        let task = |status: &str| -> av_core::Task {
            serde_json::from_value(serde_json::json!({
                "id": uuid::Uuid::new_v4(), "agent": "codex", "prompt": "x", "cwd": "/p", "status": status,
                "created_at": "2026-11-24T00:00:00Z", "started_at": null, "finished_at": null, "exit_code": null,
                "session_id": null, "cost_usd": null, "summary": null, "retry_of": null
            }))
            .unwrap()
        };
        assert_eq!(wait_code(&[task("completed"), task("completed")]), 0);
        assert_eq!(wait_code(&[task("completed"), task("failed")]), 1);
        assert_eq!(wait_code(&[task("cancelled")]), 1);
        assert_eq!(wait_code(&[task("completed"), task("running")]), 2);
        assert_eq!(wait_code(&[task("completed"), task("review")]), 0);
        assert_eq!(wait_code(&[task("review"), task("waiting")]), 2);
        assert_eq!(wait_code(&[task("blocked")]), 2);
    }

    #[test]
    fn duracao_aceita_segundos_minutos_e_horas() {
        assert_eq!(parse_duration("90s"), Ok(90));
        assert_eq!(parse_duration("30m"), Ok(1800));
        assert_eq!(parse_duration("2h"), Ok(7200));
        assert_eq!(parse_duration("15"), Ok(900));
        assert!(parse_duration("0m").is_err());
        assert!(parse_duration("2d").is_err());
        assert!(parse_duration("25h").is_err());
    }

    #[test]
    fn since_aceita_dias() {
        assert_eq!(parse_since("7d"), Ok(604_800));
        assert_eq!(parse_since("48h"), Ok(172_800));
        assert_eq!(parse_since("15"), Ok(900));
        assert!(parse_since("0d").is_err());
        assert!(parse_since("366d").unwrap_err().contains("365 dias"));
        assert!(parse_since("ontem").unwrap_err().contains("7d"));
    }

    #[test]
    fn also_copia_o_pedido_para_as_outras_clis_em_worktree() {
        let base = TaskSpec {
            shared_dirs: Vec::new(),
            panels: false,
            agent: AgentKind::ClaudeCode,
            prompt: "corrige o login".into(),
            cwd: "/w".into(),
            role: Some("revisor".into()),
            model: Some("opus".into()),
            effort: Some("high".into()),
            autonomy: Default::default(),
            isolated: true,
            source: None,
            related: Vec::new(),
            preset_id: None,
            instructions: None,
            delegates_to: None,
            after: None,
            start_at: None,
            repeat_daily: false,
            auto_retry: 0,
            review_with: None,
            review_of: None,
            criteria: Vec::new(),
            timeout_secs: None,
            chat: false,
            chat_kind: Default::default(),
            mcp_servers: Vec::new(),
            plugin_tools: Vec::new(),
            connections: None,
            skills: None,
            account: None,
            chosen_by: None,
        };
        let specs = also_specs(&base, &[AgentKind::Codex, AgentKind::ClaudeCode, AgentKind::Omp, AgentKind::Codex]);
        let agents: Vec<AgentKind> = specs.iter().map(|s| s.agent).collect();
        assert_eq!(agents, [AgentKind::Codex, AgentKind::Omp]);
        for spec in &specs {
            assert!(spec.isolated && spec.model.is_none() && spec.effort.is_none());
            assert_eq!((spec.prompt.as_str(), spec.role.as_deref()), ("corrige o login", Some("revisor")));
        }
    }
}
