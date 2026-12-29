//! Cadastros: agents, modelos, projetos, presets, modelos de tarefa, favoritos, tokens, conexões, skills e CLIs ligadas.

use av_core::AgentInfo;
use chrono::{DateTime, Local, Utc};
use owo_colors::OwoColorize;

use super::{one_line, paint, short, table};

pub fn agent(a: &AgentInfo) {
    let mark = if a.available {
        "✔".green().to_string()
    } else {
        "✘".red().to_string()
    };
    let path = a.path.as_deref().unwrap_or("não encontrado no PATH");
    outln!(
        "{mark} {:<12} {:<8} {}",
        a.kind.as_str(),
        a.binary,
        path.dimmed()
    );
}

/// Relatório de `av config import`: o que foi criado e atualizado, mais os avisos.
pub fn import_text(r: &av_core::bundle::ImportReport) -> String {
    let mut out = format!(
        "presets: {} criado(s), {} atualizado(s)\nmodelos de tarefa: {} criado(s), {} atualizado(s)\n",
        r.presets_created, r.presets_updated, r.templates_created, r.templates_updated
    );
    out.push_str(&format!(
        "projetos: {} atualizado(s)\nregras de etiqueta: {} adicionada(s)\nprompts favoritos: {} adicionado(s)\n",
        r.projects_updated, r.label_rules_added, r.favorites_added
    ));
    if r.connections_created > 0 || r.skills_created > 0 {
        out.push_str(&format!(
            "conexões: {} criada(s), desligadas até você revisar\nskills: {} criada(s)\n",
            r.connections_created, r.skills_created
        ));
    }
    if r.links_created + r.links_updated + r.bots_created + r.bots_updated + r.schedules_created + r.schedules_updated > 0 {
        out.push_str(&format!(
            "vínculos: {} criado(s), {} atualizado(s)\nbots: {} criado(s), {} atualizado(s)\n\
             agendamentos: {} criado(s) (desligados), {} atualizado(s)\n",
            r.links_created, r.links_updated, r.bots_created, r.bots_updated, r.schedules_created, r.schedules_updated
        ));
    }
    for warning in &r.warnings {
        out.push_str(&format!("aviso: {warning}\n"));
    }
    out
}

/// Prompts favoritos numerados (o número é o que `av favorites rm` recebe).
pub fn favorites_text(list: &[String]) -> String {
    if list.is_empty() {
        return "nenhum prompt favorito (av favorites add \"<texto>\")\n".into();
    }
    let width = list.len().to_string().len();
    list.iter()
        .enumerate()
        .map(|(i, prompt)| {
            let prompt = prompt.replace('\n', " ");
            format!("{:>width$}. {prompt}\n", i + 1)
        })
        .collect()
}

/// Uma conexão numa linha: nome, transporte, onde vale e avisos.
pub fn connection_line(c: &av_core::connections::Connection) -> String {
    use av_core::connections::{ConnectionTransport, CredentialSource};
    let transport = match &c.transport {
        ConnectionTransport::Http { url } => url.clone(),
        ConnectionTransport::Stdio { command, .. } => command.join(" "),
    };
    let mut flags = Vec::new();
    if !c.enabled {
        flags.push("desligada".to_owned());
    }
    if c.everywhere {
        flags.push("toda tarefa".to_owned());
    }
    if c.terminal {
        flags.push("terminal".to_owned());
    }
    match c.credential.as_ref().map(|c| &c.source) {
        Some(CredentialSource::Env { var }) => flags.push(format!("credencial ${var}")),
        Some(CredentialSource::Command { command }) => flags.push(format!("credencial: {}", command.join(" "))),
        Some(CredentialSource::Vault { name }) => flags.push(format!("credencial do cofre {name}")),
        None => {}
    }
    let flags = if flags.is_empty() { String::new() } else { format!("  [{}]", flags.join(", ")) };
    let note = c.note.as_deref().map(|n| format!("\n    {n}")).unwrap_or_default();
    format!("{}  {transport}{flags}{note}", c.name)
}

/// Uma skill das pastas das CLIs numa linha: de onde vem e como está em relação à biblioteca.
pub fn skill_candidate_line(c: &av_core::skills::SkillCandidate) -> String {
    use av_core::skills::{CandidateStatus, SkillPlace};
    let place = match (c.place, c.place_name.as_deref()) {
        (SkillPlace::Plugin, Some(name)) => format!(", plugin {name}"),
        (SkillPlace::Project, Some(name)) => format!(", projeto {name}"),
        _ => String::new(),
    };
    let from = match &c.library_source {
        Some(s) if s.origin != c.origin || s.path != c.path => format!(", importada de {}", s.origin),
        Some(_) => String::new(),
        None => ", criada no agent-vision".to_owned(),
    };
    let status = match c.status {
        CandidateStatus::New => String::new(),
        CandidateStatus::Same => format!("  (já na biblioteca{from})"),
        CandidateStatus::Updated => "  (versão nova: importe de novo para atualizar)".to_owned(),
        CandidateStatus::Different => format!("  (já na biblioteca com outro conteúdo{from})"),
    };
    let status = match &c.error {
        Some(e) => format!("  (não dá para importar: {e})"),
        None => status,
    };
    let description: String = c.description.chars().take(80).collect();
    format!("{}  [{}{place}]{status}  {description}", c.name, c.origin)
}

/// Uma skill numa linha.
pub fn skill_line(s: &av_core::skills::Skill) -> String {
    let mut flags = Vec::new();
    if s.everywhere {
        flags.push("toda tarefa");
    }
    if s.terminal {
        flags.push("terminal");
    }
    let flags = if flags.is_empty() { String::new() } else { format!("  [{}]", flags.join(", ")) };
    let description: String = s.description.chars().take(100).collect();
    format!("{}{flags}  {description}", s.name)
}

/// O nome da CLI, com a conta quando o daemon a manda (`Claude Code (claude-work)`): só com mais de uma conta.
pub fn cli_name(link: &av_core::cli_link::CliLink) -> String {
    match link.account.as_deref() {
        Some(account) => format!("{} ({account})", link.agent.label()),
        None => link.agent.label().to_owned(),
    }
}

/// O estado das CLIs ligadas ao agent-vision.
pub fn cli_links_text(links: &[av_core::cli_link::CliLink]) -> String {
    // Uma largura para todas as linhas: com conta (`Claude Code (claude-work)`) o nome é maior, e a coluna do
    // estado sairia em outra posição.
    let width = links.iter().map(|l| cli_name(l).chars().count()).max().unwrap_or(0).max(12);
    links
        .iter()
        .map(|l| {
            let state = match (l.available, l.linked) {
                (_, true) => format!("ligada ({})", l.command.as_deref().unwrap_or("av mcp")),
                (true, false) => "não ligada (av mcp install)".to_owned(),
                (false, false) => "CLI não encontrada".to_owned(),
            };
            use av_core::cli_skill::SkillState;
            let skill = match l.skill {
                SkillState::Missing => "não instalada (av mcp install)",
                SkillState::Current => "instalada",
                SkillState::Outdated => "desatualizada (av mcp install)",
                SkillState::Foreign => "editada ou de outra origem (o agent-vision não mexe)",
            };
            let lost = if l.linked && !l.command_found { ", programa não encontrado (av mcp install)" } else { "" };
            let name = cli_name(l);
            format!("{name:<width$} {state}{lost}\n{:<width$} skill: {skill}\n", "")
        })
        .collect()
}

/// O que uma sessão do terminal recebe (`av mcp status`).
pub fn hub_status_text(status: &serde_json::Value) -> String {
    let mut out = String::new();
    match status["project"]["name"].as_str() {
        Some(name) => out.push_str(&format!("projeto: {name}\n")),
        None => out.push_str("projeto: nenhum (a pasta não é de um projeto cadastrado)\n"),
    }
    match status["project"]["delegation"].as_str() {
        Some(level) => out.push_str(&format!("delegação pelo terminal: até {level}\n")),
        None => out.push_str("delegação pelo terminal: desligada (mude na tela do projeto, no app)\n"),
    }
    let tools = status["tools"].as_array().cloned().unwrap_or_default();
    if tools.is_empty() {
        out.push_str("nenhuma ferramenta: marque conexões e skills para o terminal no app ou no projeto\n");
    } else {
        out.push_str(&format!("{} ferramenta(s):\n", tools.len()));
        for tool in &tools {
            out.push_str(&format!("  {}  ({})\n", tool["name"].as_str().unwrap_or("?"), tool["source"].as_str().unwrap_or("?")));
        }
    }
    for source in status["sources"].as_array().into_iter().flatten() {
        let bytes = |key: &str| source[key].as_u64().unwrap_or(0);
        let kb = |n: u64| format!("{:.1} KB", n as f64 / 1000.0).replace('.', ",");
        let name = source["source"].as_str().unwrap_or("?");
        out.push_str(&format!("peso: {name}: {} em definições, {} em instruções\n", kb(bytes("bytes")), kb(bytes("instructions_bytes"))));
    }
    for skipped in status["skipped"].as_array().into_iter().flatten() {
        let what = skipped["tool"].as_str().or(skipped["source"].as_str()).unwrap_or("?");
        out.push_str(&format!("de fora: {what}: {}\n", skipped["reason"].as_str().unwrap_or("")));
    }
    out
}

pub fn model(m: &av_core::ModelInfo) {
    let default = if m.default { " (padrão)".green().to_string() } else { String::new() };
    let provider = m.provider.as_deref().map(|p| format!(" [{p}]")).unwrap_or_default();
    outln!("{:<36} {}{default}{}", m.id, m.name.bold(), provider.dimmed());
    if let Some(d) = &m.description {
        outln!("{:<36} {}", "", d.dimmed());
    }
    if !m.efforts.is_empty() {
        let efforts = m
            .efforts
            .iter()
            .map(|e| if m.default_effort.as_ref() == Some(e) { format!("{e}*") } else { e.clone() })
            .collect::<Vec<_>>()
            .join(", ");
        outln!("{:<36} {}", "", format!("esforço: {efforts}").dimmed());
    }
}

/// O desfecho das entregas planejadas do projeto, uma linha por agent e modelo. É registro, não recomendação.
pub fn deliveries(project: &av_core::Project, groups: &[av_core::model::DeliveryGroup], days: u32, color: bool) -> String {
    let suite = match &project.check {
        Some(check) => project.check_command.clone().unwrap_or_else(|| check.clone()),
        None => "nenhuma".to_owned(),
    };
    let mut out = format!("{}: entregas planejadas dos últimos {days} dias (suíte: {suite})\n", project.name);
    if groups.is_empty() {
        out.push_str("nenhuma tarefa planejada foi entregue no período\n");
        return out;
    }
    let of = |part: u64, whole: u64| if whole == 0 { "-".to_owned() } else { format!("{part}/{whole}") };
    let rows: Vec<Vec<String>> = groups.iter().map(|g| vec![
        g.agent.label().to_owned(),
        g.model.clone().unwrap_or_else(|| "padrão".into()),
        g.delivered.to_string(),
        g.accepted.to_string(),
        of(g.first_try, g.accepted),
        g.returned.to_string(),
        of(g.checks_first, g.checks),
        of(g.reviews_approved, g.reviews),
        match g.accepted_cost.filter(|_| g.accepted > 0) {
            Some(cost) => format!("US$ {:.2}", cost / g.accepted as f64),
            None => "-".into(),
        },
    ]).collect();
    let header = [("AGENT", false), ("MODELO", false), ("ENTREGUES", true), ("ACEITAS", true), ("DE PRIMEIRA", true),
        ("DEVOLVIDAS", true), ("SUÍTE 1ª", true), ("REVISÃO OK", true), ("CUSTO/ACEITA", true)];
    out.push_str(&table(&header, &rows, color));
    out.push_str("com poucas entregas, a diferença entre duas linhas não quer dizer nada\n");
    out
}

/// O que a busca no remoto fez no projeto (`av fetch`).
pub fn pull_text(report: &av_core::git::PullReport) -> String {
    use av_core::git::PullKept;
    let branch = report.branch.as_deref().unwrap_or("HEAD");
    let news = if report.behind == 1 { "1 commit novo".into() } else { format!("{} commits novos", report.behind) };
    match report.kept {
        None if report.updated => format!("{branch} atualizada"),
        None if report.ahead > 0 => format!("nada novo em {branch} ({} por enviar)", report.ahead),
        None => format!("{branch} já estava em dia"),
        Some(PullKept::LocalChanges) => format!("{news} em origin/{branch}; {branch} não mudou porque há mudanças locais"),
        Some(PullKept::Diverged) => format!("{news} em origin/{branch}; {branch} não mudou porque tem commits por enviar"),
        Some(PullKept::Busy) => format!("{news} em origin/{branch}; {branch} não mudou porque uma tarefa trabalha na pasta"),
        Some(PullKept::NoUpstream) => format!("branches do remoto atualizadas; {branch} não tem par nele"),
    }
}

/// `model_name`: nome amigável do modelo, se o catálogo já for conhecido.
/// Uma linha por projeto: o começo do id (para quando o nome se repete), nome, pasta e o que muda o envio (pausa).
pub fn project_line(p: &av_core::Project, color: bool) -> String {
    let mut marks = Vec::new();
    if p.paused {
        marks.push("pausado".to_owned());
    }
    if let Some(check) = &p.check {
        marks.push(format!("suíte: {}", p.check_command.as_deref().unwrap_or(check)));
    }
    let marks = if marks.is_empty() { String::new() } else { format!("  [{}]", marks.join(", ")) };
    if color {
        format!("{}  {}  {}{}", short(p.id).dimmed(), p.name.bold(), p.path.dimmed(), marks.yellow())
    } else {
        format!("{}  {}  {}{marks}", short(p.id), p.name, p.path)
    }
}

/// Uma linha por token com escopo: id curto, nome, escopos, criação e último uso (nunca o valor).
pub fn api_token_line(t: &av_core::store::ApiToken, color: bool) -> String {
    let short = &t.id.simple().to_string()[..8];
    let when = |at: DateTime<Utc>| at.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string();
    let used = t.last_used_at.map_or_else(|| "nunca usado".to_owned(), |at| format!("usado {}", when(at)));
    let dates = format!("criado {}, {used}", when(t.created_at));
    let scopes = t.scopes.join(" ");
    if color {
        format!("{}  {}  {}  {}", short.dimmed(), t.name.bold(), scopes.cyan(), dates.dimmed())
    } else {
        format!("{short}  {}  {scopes}  {dates}", t.name)
    }
}

/// A autonomia como `--autonomy` a recebe.
pub fn autonomy_text(autonomy: av_core::Autonomy) -> &'static str {
    match autonomy {
        av_core::Autonomy::ReadOnly => "read-only",
        av_core::Autonomy::Full => "full",
    }
}

pub fn preset(p: &av_core::Preset) {
    let mut config = vec![p.agent.label().to_string(), autonomy_text(p.autonomy).to_string()];
    config.extend(p.model.clone());
    config.extend(p.effort.clone());
    if p.isolated {
        config.push("worktree".into());
    }
    outln!("{}  {}", p.name.bold(), config.join(" · ").dimmed());
    if !p.description.is_empty() {
        outln!("  {}", p.description);
    }
}

/// Lista de modelos de tarefa: nome, agent (com preset ou modelo), projeto padrão, id e prompt.
pub fn templates_text(
    templates: &[av_core::TaskTemplate],
    projects: &[av_core::Project],
    presets: &[av_core::Preset],
    color: bool,
) -> String {
    if templates.is_empty() {
        let empty = "nenhum modelo de tarefa (crie um pelo app, no Delegar)";
        return format!("{}\n", paint(color, empty, |s| s.dimmed().to_string()));
    }
    let rows: Vec<Vec<String>> = templates
        .iter()
        .map(|t| {
            let input = &t.input;
            let preset = input.preset_id.and_then(|id| presets.iter().find(|p| p.id == id));
            let mut agent = input.agent.label().to_string();
            if let Some(p) = preset {
                agent.push_str(&format!(" · {}", p.name));
            } else if let Some(m) = &input.model {
                agent.push_str(&format!(" · {m}"));
            }
            let project = match input.project_id {
                Some(id) => projects.iter().find(|p| p.id == id).map_or_else(|| "(apagado)".into(), |p| p.name.clone()),
                None => "-".into(),
            };
            vec![input.name.clone(), agent, project, short(t.id), one_line(&input.prompt, 60)]
        })
        .collect();
    table(
        &[("NOME", false), ("AGENT", false), ("PROJETO", false), ("ID", false), ("PROMPT", false)],
        &rows,
        color,
    )
}
