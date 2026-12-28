//! Formatação para terminal.

use std::collections::HashSet;

pub fn plugin_catalog(catalog: &serde_json::Value) -> String {
    let mut out = String::new();
    for item in catalog["plugins"].as_array().into_iter().flatten() {
        let text = |key: &str| item[key].as_str().unwrap_or_default();
        out.push_str(&format!("{}  {}  {}  {}\n", text("id"), text("version"), text("name"), text("description")));
    }
    if out.is_empty() { out.push_str("nenhum plugin oficial nesta versão\n"); }
    out
}

use av_core::{AgentInfo, EventKind, FileChange, FileDiff, Task, TaskEvent, TaskReview, TaskStatus};
use chrono::{DateTime, Local, Utc};
use owo_colors::OwoColorize;
use uuid::Uuid;

pub fn short(id: Uuid) -> String {
    id.to_string()[..8].to_string()
}

pub fn agent(a: &AgentInfo) {
    let mark = if a.available {
        "✔".green().to_string()
    } else {
        "✘".red().to_string()
    };
    let path = a.path.as_deref().unwrap_or("não encontrado no PATH");
    println!(
        "{mark} {:<12} {:<8} {}",
        a.kind.as_str(),
        a.binary,
        path.dimmed()
    );
}

pub fn created(t: &Task) {
    println!(
        "{} {} delegada a {}{}",
        "●".blue(),
        short(t.id).bold(),
        t.spec.agent.label(),
        t.spec
            .role
            .as_deref()
            .map(|r| format!(" como {r}"))
            .unwrap_or_default()
    );
}

fn status_text(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Queued => "na fila",
        TaskStatus::Running => "rodando",
        TaskStatus::Waiting => "aguardando subtarefas",
        TaskStatus::Blocked => "entrega retida",
        TaskStatus::Review => "para revisar",
        TaskStatus::Completed => "concluída",
        TaskStatus::Failed => "falhou",
        TaskStatus::Cancelled => "cancelada",
    }
}

/// Pinta o texto (já com o espaçamento final) na cor do status.
fn status_paint(s: TaskStatus, text: &str) -> String {
    match s {
        TaskStatus::Queued => text.dimmed().to_string(),
        TaskStatus::Running => text.blue().to_string(),
        TaskStatus::Waiting => text.cyan().to_string(),
        TaskStatus::Blocked => text.yellow().to_string(),
        TaskStatus::Review => text.magenta().to_string(),
        TaskStatus::Completed => text.green().to_string(),
        TaskStatus::Failed => text.red().to_string(),
        TaskStatus::Cancelled => text.yellow().to_string(),
    }
}

fn status_label(s: TaskStatus) -> String {
    status_paint(s, status_text(s))
}

fn elapsed(t: &Task) -> String {
    elapsed_at(t, Utc::now())
}

/// Tempo de execução até `now` (ou até o fim, se a tarefa já terminou).
fn elapsed_at(t: &Task, now: DateTime<Utc>) -> String {
    let Some(start) = t.started_at else {
        return "-".into();
    };
    let end = t.finished_at.unwrap_or(now);
    duration_text((end - start).num_seconds())
}

/// `42s`, `3m07s`, `2h05m`.
fn duration_text(secs: i64) -> String {
    match secs.max(0) {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m{:02}s", s / 60, s % 60),
        s => format!("{}h{:02}m", s / 3600, (s % 3600) / 60),
    }
}

fn one_line(s: &str, max: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        // `max` chega a 0 nas linhas muito fundas do `av watch`: sem `saturating_sub`, panic.
        format!("{}…", flat.chars().take(max.saturating_sub(1)).collect::<String>())
    }
}

pub fn task_table(tasks: &[Task], all: bool) {
    if tasks.is_empty() {
        println!(
            "{}",
            if all {
                "nenhuma tarefa"
            } else {
                "nenhuma tarefa ativa (use -a para ver todas)"
            }
            .dimmed()
        );
        return;
    }
    println!(
        "{}",
        format!(
            "{:<8}  {:<11}  {:<14}  {:<21}  {:>7}  {}",
            "ID", "AGENT", "FUNÇÃO", "STATUS", "TEMPO", "PROMPT"
        )
        .bold()
    );
    for t in tasks {
        // Pad antes de colorir para manter o alinhamento.
        let status = status_paint(t.status, &format!("{:<21}", status_text(t.status)));
        println!(
            "{:<8}  {:<11}  {:<14}  {}  {:>7}  {}",
            short(t.id),
            t.spec.agent.label(),
            one_line(t.spec.role.as_deref().unwrap_or("-"), 14),
            status,
            elapsed(t),
            ps_prompt(t, 60)
        );
    }
}

/// Coluna PROMPT do `av ps`: 📌 nas fixadas, `↳` nas subtarefas e as etiquetas no fim
/// (`#bug`), com o prompt cortado para caber em `width` caracteres além das marcas.
pub fn ps_prompt(t: &Task, width: usize) -> String {
    let mut prefix = String::new();
    if t.pinned {
        prefix.push_str("📌 ");
    }
    // Subtarefa delegada por outro agent.
    if t.parent_id.is_some() {
        prefix.push_str("↳ ");
    }
    // Causa provável da falha, curta, para bater o olho na lista.
    if let Some(kind) = t.failure.filter(|_| t.status == av_core::TaskStatus::Failed) {
        let cause = match kind {
            av_core::FailureKind::RateLimit => "limite",
            av_core::FailureKind::Auth => "login",
            av_core::FailureKind::Network => "rede",
            av_core::FailureKind::Context => "contexto",
            av_core::FailureKind::Timeout => "tempo",
        };
        prefix.push_str(&format!("[{cause}] "));
    }
    let labels: String = t.labels.iter().map(|l| format!(" #{l}")).collect();
    let room = width.saturating_sub(prefix.chars().count() + labels.chars().count()).max(12);
    format!("{prefix}{}{labels}", one_line(&t.spec.prompt, room))
}

/// O que a tarefa espera antes de começar (`--after`, `--at`), ou `None` se começa já.
pub fn waiting(t: &Task) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(after) = t.spec.after {
        parts.push(format!("começa quando {} terminar bem", short(after)));
    }
    if let Some(at) = t.spec.start_at {
        let daily = if t.spec.repeat_daily { ", e repete todo dia" } else { "" };
        parts.push(format!("agendada para {}{daily}", local(at)));
    }
    (!parts.is_empty()).then(|| format!("  {}", parts.join("; ")))
}

/// Depois de `av run --also`: o link do app que compara todas lado a lado (até quatro).
pub fn compare_hint(tasks: &[Task]) -> String {
    if tasks.len() < 2 {
        return String::new();
    }
    let ids: Vec<String> = tasks.iter().take(4).map(|t| t.id.to_string()).collect();
    format!("compare no app: #/compare?ids={}\n", ids.join(","))
}

/// Etiquetas de uma tarefa numa linha (`av label <id>` sem argumentos).
pub fn labels_text(t: &Task) -> String {
    if t.labels.is_empty() {
        format!("{} sem etiquetas", short(t.id))
    } else {
        format!("{} {}", short(t.id), t.labels.iter().map(|l| format!("#{l}")).collect::<Vec<_>>().join(" "))
    }
}

/// Texto padrão de `av comment`: o mesmo que o app sugere (resultado, branch e custo).
pub fn default_comment(t: &Task) -> String {
    let mut lines = vec![
        format!(
            "Resultado da tarefa do {} ({}) delegada pelo agent-vision:",
            t.spec.agent.label(),
            status_text(t.status)
        ),
        String::new(),
        t.summary
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("(o agent não deixou mensagem final)")
            .to_string(),
    ];
    let extra: Vec<String> = [
        t.worktree.as_ref().map(|w| format!("Branch: {}", w.branch)),
        t.cost_usd.map(|c| format!("Custo: US$ {c:.2}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !extra.is_empty() {
        lines.push(String::new());
        lines.push(extra.join(" · "));
    }
    lines.join("\n")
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
    for skipped in status["skipped"].as_array().into_iter().flatten() {
        let what = skipped["tool"].as_str().or(skipped["source"].as_str()).unwrap_or("?");
        out.push_str(&format!("de fora: {what}: {}\n", skipped["reason"].as_str().unwrap_or("")));
    }
    out
}

#[cfg(test)]
fn strip(s: &str) -> String {
    // Remove sequências ANSI simples (\x1b[...m).
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn local(ts: DateTime<Utc>) -> String {
    ts.with_timezone(&Local).format("%d/%m %H:%M:%S").to_string()
}

pub fn model(m: &av_core::ModelInfo) {
    let default = if m.default { " (padrão)".green().to_string() } else { String::new() };
    let provider = m.provider.as_deref().map(|p| format!(" [{p}]")).unwrap_or_default();
    println!("{:<36} {}{default}{}", m.id, m.name.bold(), provider.dimmed());
    if let Some(d) = &m.description {
        println!("{:<36} {}", "", d.dimmed());
    }
    if !m.efforts.is_empty() {
        let efforts = m
            .efforts
            .iter()
            .map(|e| if m.default_effort.as_ref() == Some(e) { format!("{e}*") } else { e.clone() })
            .collect::<Vec<_>>()
            .join(", ");
        println!("{:<36} {}", "", format!("esforço: {efforts}").dimmed());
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
/// Uma linha por projeto: nome, pasta e o que muda o envio (pausa).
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
        format!("{}  {}{}", p.name.bold(), p.path.dimmed(), marks.yellow())
    } else {
        format!("{}  {}{marks}", p.name, p.path)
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

pub fn preset(p: &av_core::Preset) {
    let autonomy = match p.autonomy {
        av_core::Autonomy::ReadOnly => "read-only",
        av_core::Autonomy::Full => "full",
    };
    let mut config = vec![p.agent.label().to_string(), autonomy.to_string()];
    config.extend(p.model.clone());
    config.extend(p.effort.clone());
    if p.isolated {
        config.push("worktree".into());
    }
    println!("{}  {}", p.name.bold(), config.join(" · ").dimmed());
    if !p.description.is_empty() {
        println!("  {}", p.description);
    }
}

/// O que provavelmente derrubou a tarefa e o que fazer, para o `av show`.
pub fn failure_hint(kind: av_core::FailureKind) -> &'static str {
    match kind {
        av_core::FailureKind::RateLimit => "limite de uso do provedor; tente mais tarde (av retry) ou use tentativas automáticas",
        av_core::FailureKind::Auth => "a CLI não está logada; faça login nela e reenvie",
        av_core::FailureKind::Network => "problema de rede; confira a conexão e reenvie",
        av_core::FailureKind::Context => "a conversa passou do contexto do modelo; comece uma tarefa nova com um resumo",
        av_core::FailureKind::Timeout => "passou do tempo máximo; reenvie com um limite maior (--timeout)",
    }
}

/// O que uma tarefa parada antes de abrir a CLI, ou rodando sem a CLI trabalhar, espera.
pub fn waiting_text(w: av_core::WaitReason) -> &'static str {
    match w {
        av_core::WaitReason::Schedule => "o horário agendado",
        av_core::WaitReason::Dependency => "a tarefa anterior terminar bem",
        av_core::WaitReason::Slot => "uma vaga no projeto",
        av_core::WaitReason::Paused => "o projeto sair da pausa",
        av_core::WaitReason::Subtask => "uma vaga na fila de subtarefas",
        av_core::WaitReason::Background => "os comandos em segundo plano",
        av_core::WaitReason::Permission => "você aprovar ou negar uma ferramenta (responda no app)",
    }
}

/// O detalhe de `av show`. `asks`: os pedidos de permissão abertos ([`open_permissions`]).
pub fn task_detail(t: &Task, model_name: Option<&str>, asks: &[String]) {
    // 13: cabe `delegada por:`, o rótulo mais longo; com menos, a linha dele sai torta.
    let row = |k: &str, v: String| println!("{:<13} {v}", format!("{k}:").dimmed());
    row("id", t.id.to_string());
    row("agent", t.spec.agent.label().to_string());
    row("função", t.spec.role.clone().unwrap_or("-".into()));
    row("status", status_label(t.status));
    if let Some(w) = t.waiting {
        row("esperando", waiting_text(w).to_owned());
    }
    for ask in asks {
        row("pede", ask.yellow().to_string());
    }
    row("diretório", t.spec.cwd.clone());
    if let Some(w) = &t.worktree {
        let state = match w.state {
            av_core::WorktreeState::Active => "ativa",
            av_core::WorktreeState::Merged => "mesclada",
            av_core::WorktreeState::Discarded => "descartada",
        };
        let pending = if w.cleanup_pending { ", falta remover a pasta" } else { "" };
        row("worktree", format!("{} ({state}{pending}) em {}", w.branch, w.path));
    }
    row("autonomia", format!("{:?}", t.spec.autonomy).to_lowercase());
    if let Some(m) = &t.spec.model {
        row("modelo", match model_name {
            Some(name) if name != m => format!("{name} ({m})"),
            _ => m.clone(),
        });
    }
    if let Some(e) = &t.spec.effort {
        row("esforço", e.clone());
    }
    row("criada", local(t.created_at));
    row("duração", elapsed(t));
    if let Some(s) = &t.session_id {
        row("sessão", s.clone());
    }
    if let Some(c) = t.cost_usd {
        let note = if t.cost_estimated { " (estimado pelos tokens)" } else { "" };
        row("custo", format!("US$ {c:.4}{note}"));
    }
    if let Some(c) = t.api_equivalent_usd {
        row("pela API", format!("~US$ {c:.4} (plano por assinatura, não é gasto)"));
    }
    if let Some(tokens) = t.tokens {
        row("tokens", format!("{} de entrada · {} de saída", tokens.input, tokens.output));
    }
    if let Some(secs) = t.spec.timeout_secs {
        row("tempo máx.", format!("{secs} s por turno"));
    }
    if let Some(code) = t.exit_code {
        row("exit code", code.to_string());
    }
    if let Some(hint) = t.failure.map(failure_hint) {
        row("causa", hint.to_owned());
    }
    if let Some(r) = t.retry_of {
        row("reenvio de", short(r));
    }
    if let Some(p) = t.parent_id {
        row("delegada por", short(p));
    }
    println!("\n{}\n{}", "prompt:".dimmed(), t.spec.prompt);
    if let Some(s) = &t.summary {
        println!("\n{}\n{}", "resultado:".dimmed(), av_core::panels::to_text(s));
    }
}

fn tool_summary(name: &str, input: &serde_json::Value) -> String {
    let pick = ["command", "file_path", "path", "pattern", "url", "query", "description"]
        .iter()
        .find_map(|k| input[k].as_str());
    match pick {
        Some(v) => format!("{name} {}", one_line(v, 100)),
        None if input.is_null() => name.to_string(),
        None => format!("{name} {}", one_line(&input.to_string(), 100)),
    }
}

/// A decisão de um pedido de permissão, numa linha.
fn permission_decision(allow: bool, by: av_core::PermissionBy, message: Option<&str>, answers: &std::collections::BTreeMap<String, String>) -> String {
    // A resposta a uma pergunta do agent (ADR 0030): o que o usuário escolheu.
    if allow && !answers.is_empty() {
        let list: Vec<String> = answers.iter().map(|(q, a)| format!("{} → {}", one_line(q, 80), one_line(a, 80))).collect();
        return format!("respondido por você: {}", list.join("; "));
    }
    let text = match (allow, by) {
        (true, _) => "permitido por você".to_owned(),
        (false, av_core::PermissionBy::User) => "negado por você".to_owned(),
        (false, av_core::PermissionBy::Timeout) => "negado: sem resposta no prazo".to_owned(),
        (false, av_core::PermissionBy::Cancelled) => "pedido retirado pela CLI".to_owned(),
        (false, av_core::PermissionBy::Shutdown) => "pedido perdido: o processo fechou".to_owned(),
    };
    let why = message.filter(|_| by == av_core::PermissionBy::User).map(|m| format!(" ({})", one_line(m, 120))).unwrap_or_default();
    format!("permissão: {text}{why}")
}

/// As perguntas de um `AskUserQuestion`, numa linha.
fn questions_summary(input: &serde_json::Value) -> String {
    let list: Vec<&str> = input["questions"].as_array().into_iter().flatten().filter_map(|q| q["question"].as_str()).collect();
    one_line(&list.join(" · "), 160)
}

/// Os pedidos de permissão ainda sem decisão no log (`av show` de uma tarefa esperando você), na ordem: a
/// ferramenta e o que ela vai fazer.
pub fn open_permissions(events: &[TaskEvent]) -> Vec<String> {
    let mut open: Vec<(&str, String)> = Vec::new();
    for e in events {
        match &e.kind {
            EventKind::PermissionRequest { request_id, tool, input, .. } => open.push((request_id, tool_summary(tool, input))),
            EventKind::PermissionDecision { request_id, .. } => open.retain(|(id, _)| id != request_id),
            _ => {}
        }
    }
    open.into_iter().map(|(_, text)| text).collect()
}

fn delivery_line(i: &av_core::model::DeliveryItem) -> String {
    let status = i.status.map_or_else(|| "apagada".dimmed().to_string(), status_label);
    let summary = i.summary.as_deref().map(|s| format!(" {}", one_line(s, 160))).unwrap_or_default();
    format!("{} {} {status}{summary}", "entrega:".magenta().bold(), short(i.child))
}

fn cancelled_by_label(by: av_core::CancelledBy) -> &'static str {
    match by {
        av_core::CancelledBy::User => "por você",
        av_core::CancelledBy::Parent => "por quem delegou",
        av_core::CancelledBy::Terminal => "pelo agent do terminal",
        av_core::CancelledBy::Workflow => "pelo workflow",
        av_core::CancelledBy::Assistant => "pelo assistente",
    }
}

fn setting_change(c: &av_core::SettingChange) -> String {
    let name = match c.setting {
        av_core::TurnSetting::Model => "modelo",
        av_core::TurnSetting::Effort => "esforço",
        av_core::TurnSetting::Autonomy => "autonomia",
    };
    let value = |v: &Option<String>| v.clone().unwrap_or_else(|| "padrão".into());
    format!("{name}: {} → {}", value(&c.from), value(&c.to))
}

pub fn event(ev: &TaskEvent) {
    let time = ev.ts.with_timezone(&Local).format("%H:%M:%S").to_string();
    let time = time.dimmed();
    match &ev.kind {
        EventKind::Status { status, cancelled_by } => {
            let by = cancelled_by.map(|by| format!(" ({})", cancelled_by_label(by))).unwrap_or_default();
            println!("{time} {} {}{}", "●".bold(), status_label(*status), by.dimmed());
        }
        EventKind::Interrupted => println!("{time} {}", "── o daemon parou no meio do turno ──".yellow()),
        EventKind::SettingsChanged { changes } => {
            let list: Vec<String> = changes.iter().map(setting_change).collect();
            println!("{time} {}", format!("── {} ──", list.join("; ")).dimmed());
        }
        EventKind::WorktreeClosed { state, commit } => {
            let what = if *state == av_core::WorktreeState::Merged { "mesclada" } else { "descartada" };
            let commit = commit.as_deref().map(|c| format!(" ({})", c.get(..8).unwrap_or(c))).unwrap_or_default();
            println!("{time} {}", format!("── worktree {what}{commit} ──").dimmed());
        }
        EventKind::Compacted { before, after, .. } => {
            let sizes = match (before, after) {
                (Some(before), Some(after)) => format!(": {before} → {after} tokens"),
                (Some(before), None) => format!(": eram {before} tokens"),
                _ => String::new(),
            };
            println!("{time} {}", format!("── contexto compactado{sizes} ──").dimmed());
        }
        EventKind::Retry { attempt, max, reason, .. } => {
            let count = match (attempt, max) {
                (Some(n), Some(max)) => format!(" {n}/{max}"),
                (Some(n), None) => format!(" {n}"),
                _ => String::new(),
            };
            let why = reason.as_deref().map(|r| format!(": {}", one_line(r, 160))).unwrap_or_default();
            println!("{time} {}", format!("nova tentativa{count}{why}").yellow());
        }
        EventKind::SessionStarted { session_id, model, .. } => println!(
            "{time} {}",
            format!(
                "sessão {session_id}{}",
                model.as_deref().map(|m| format!(" ({m})")).unwrap_or_default()
            )
            .dimmed()
        ),
        EventKind::Message { text } => println!("{time} {}", av_core::panels::to_text(text)),
        EventKind::Delivery { items } => {
            for i in items {
                println!("{time} {}", delivery_line(i));
            }
        }
        EventKind::PanelRefused { problems, attempt, max, .. } => {
            println!("{time} {}", format!("o painel tinha erro; correção pedida ao agent ({attempt} de {max}): {}", one_line(&problems.join(" · "), 200)).yellow());
        }
        EventKind::UserMessage { text, attachments, .. } => {
            println!("{time} {} {}", "você:".magenta().bold(), one_line(text, 200));
            for a in attachments {
                println!("{time} {}", format!("anexo: {}", a.path).dimmed());
            }
        }
        EventKind::Thinking { text } => {
            println!("{time} {}", format!("pensando: {}", one_line(text, 160)).dimmed().italic())
        }
        EventKind::ToolCall { name, input, .. } => {
            println!("{time} {} {}", "→".cyan(), tool_summary(name, input).cyan())
        }
        EventKind::ToolResult {
            output, is_error, images, ..
        } => {
            if !images.is_empty() {
                let label = if images.len() == 1 { "1 imagem".to_owned() } else { format!("{} imagens", images.len()) };
                println!("{time}   {}", format!("[{label}]").dimmed());
            }
            let lines: Vec<&str> = output.lines().take(4).collect();
            let more = output.lines().count().saturating_sub(4);
            for l in &lines {
                let l = one_line(l, 140);
                if *is_error {
                    println!("{time}   {}", l.red());
                } else {
                    println!("{time}   {}", l.dimmed());
                }
            }
            if more > 0 {
                println!("{time}   {}", format!("… +{more} linhas").dimmed());
            }
        }
        EventKind::Result {
            text,
            is_error,
            cost_usd,
            ..
        } => {
            let head = if *is_error {
                "✘ resultado".red().bold().to_string()
            } else {
                "✔ resultado".green().bold().to_string()
            };
            let cost = cost_usd
                .map(|c| format!(" (US$ {c:.4})"))
                .unwrap_or_default();
            println!("{time} {head}{}", cost.dimmed());
            if let Some(t) = text {
                println!("{}", av_core::panels::to_text(t));
            }
        }
        EventKind::Terminal { open } => {
            println!("{time} {}", if *open { "── continuado no terminal ──" } else { "── de volta à conversa ──" }.dimmed());
        }
        EventKind::Rewound { files, .. } => {
            let files = if files.is_empty() { String::new() } else { format!(", com {} arquivo(s)", files.len()) };
            println!("{time} {}", format!("── a conversa voltou a uma mensagem anterior{files} ──").dimmed());
        }
        EventKind::CliTurn { summary } => {
            let why = summary.as_deref().map(|s| format!(": {}", one_line(s, 160))).unwrap_or_default();
            println!("{time} {}", format!("── a CLI voltou sozinha{why} ──").dimmed());
        }
        EventKind::Notice { text } => println!("{time} {}", format!("aviso: {text}").yellow()),
        EventKind::PermissionRequest { tool, input, .. } if tool == av_core::QUESTION_TOOL => {
            println!("{time} {} {} {}", "? pergunta:".yellow().bold(), questions_summary(input), "(responda no app)".dimmed());
        }
        EventKind::PermissionRequest { tool, input, .. } => {
            println!("{time} {} {} {}", "? pede permissão:".yellow().bold(), tool_summary(tool, input), "(responda no app)".dimmed());
        }
        EventKind::PermissionDecision { allow, by, message, answers, .. } => println!("{time} {}", permission_decision(*allow, *by, message.as_deref(), answers)),
        EventKind::Plan { items } => {
            let done = items.iter().filter(|i| i.status == av_core::PlanStatus::Completed).count();
            let now = items.iter().find(|i| i.status == av_core::PlanStatus::InProgress).map(|i| format!(": {}", one_line(&i.text, 100))).unwrap_or_default();
            println!("{time} {}", format!("plano {done}/{}{now}", items.len()).dimmed());
        }
        EventKind::BackgroundTasks { tasks } if tasks.is_empty() => println!("{time} {}", "nada em segundo plano".dimmed()),
        EventKind::BackgroundTasks { tasks } => {
            let list: Vec<String> =
                tasks.iter().map(|t| one_line(t.description.as_deref().unwrap_or(&t.task_id), 80)).collect();
            println!("{time} {}", format!("em segundo plano: {}", list.join("; ")).dimmed());
        }
        EventKind::Stderr { line } => println!("{time} {}", line.yellow()),
        EventKind::Raw { line } => println!("{time} {}", line.dimmed()),
        EventKind::Error { message } => println!("{time} {}", message.red()),
        // O contexto do turno é dado para consulta; o resto não vai para o log (o `Runner` entrega ao `Manager`).
        EventKind::RateLimit { .. } | EventKind::Context { .. } | EventKind::Partial { .. } => {}
    }
}

/// Aplica `f` só quando há cor (saída num terminal); redirecionada, a saída fica em texto puro.
fn paint(color: bool, text: &str, f: impl Fn(&str) -> String) -> String {
    if color { f(text) } else { text.to_string() }
}

fn cost_text(cost: Option<f64>) -> String {
    cost.map(|c| format!("US$ {c:.4}")).unwrap_or_else(|| "-".into())
}

/// Árvore de delegação indentada: status, agent, custo e prompt de cada tarefa, mais o custo
/// total. `focus` é a tarefa pedida pelo usuário, marcada com `◀`.
pub fn tree_text(tasks: &[Task], focus: Uuid, color: bool) -> String {
    let ids: HashSet<Uuid> = tasks.iter().map(|t| t.id).collect();
    let mut out = String::new();
    // Raízes: sem pai, ou com um pai que não veio na resposta.
    for root in tasks.iter().filter(|t| t.parent_id.is_none_or(|p| !ids.contains(&p))) {
        tree_node(&mut out, tasks, root, "", None, focus, color);
    }
    // `fold` a partir de 0.0: o `sum()` de f64 vazio dá -0.0, que sairia "US$ -0.0000".
    let total = tasks.iter().filter_map(|t| t.cost_usd).fold(0.0, |a, b| a + b);
    let summary = format!(
        "{} {}, custo total: US$ {total:.4}",
        tasks.len(),
        if tasks.len() == 1 { "tarefa" } else { "tarefas" }
    );
    out.push_str(&paint(color, &summary, |s| s.bold().to_string()));
    out.push('\n');
    out
}

/// `last`: `None` na raiz; senão, se a tarefa é a última filha do pai.
fn tree_node(out: &mut String, tasks: &[Task], task: &Task, prefix: &str, last: Option<bool>, focus: Uuid, color: bool) {
    let (connector, child_prefix) = match last {
        None => ("", prefix.to_string()),
        Some(true) => ("└─ ", format!("{prefix}   ")),
        Some(false) => ("├─ ", format!("{prefix}│  ")),
    };
    let id = short(task.id);
    let id = if task.id == focus {
        format!(
            "{} {}",
            paint(color, &id, |s| s.bold().to_string()),
            paint(color, "◀", |s| s.cyan().to_string())
        )
    } else {
        id
    };
    let status = format!("{:<21}", status_text(task.status));
    let status = if color { status_paint(task.status, &status) } else { status };
    let role = task
        .spec
        .role
        .as_deref()
        .map(|r| format!(" ({})", one_line(r, 20)))
        .unwrap_or_default();
    let cost = paint(color, &cost_text(task.cost_usd), |s| s.dimmed().to_string());
    out.push_str(&format!(
        "{prefix}{connector}{id}  {status}  {}{role}  {cost}  {}\n",
        task.spec.agent.label(),
        one_line(&task.spec.prompt, 60)
    ));
    let children: Vec<&Task> = tasks.iter().filter(|t| t.parent_id == Some(task.id)).collect();
    let n = children.len();
    for (i, child) in children.into_iter().enumerate() {
        tree_node(out, tasks, child, &child_prefix, Some(i + 1 == n), focus, color);
    }
}

fn change_text(change: FileChange) -> &'static str {
    match change {
        FileChange::Added => "novo",
        FileChange::Modified => "modificado",
        FileChange::Deleted => "apagado",
        FileChange::Renamed => "renomeado",
    }
}

fn file_name(f: &FileDiff) -> String {
    match &f.old_path {
        Some(old) => format!("{old} → {}", f.path),
        None => f.path.clone(),
    }
}

/// Linha final com o total de arquivos e linhas e a branch que recebe o merge.
fn review_summary(r: &TaskReview, color: bool) -> String {
    let files = r.files.len() + r.omitted;
    let target = match &r.target_branch {
        Some(b) => format!("merge vai para {b}"),
        None => "projeto com HEAD destacado".into(),
    };
    format!(
        "{files} {}, {} {} ({target})\n",
        if files == 1 { "arquivo alterado" } else { "arquivos alterados" },
        paint(color, &format!("+{}", r.additions), |s| s.green().to_string()),
        paint(color, &format!("-{}", r.deletions), |s| s.red().to_string()),
    )
}

fn push_line(out: &mut String, line: String) {
    out.push_str(&line);
    out.push('\n');
}

fn omitted_note(out: &mut String, r: &TaskReview, color: bool) {
    if r.omitted > 0 {
        let note = format!("… {} arquivos ficaram de fora do diff", r.omitted);
        push_line(out, paint(color, &note, |s| s.yellow().to_string()));
    }
}

const NO_CHANGES: &str = "nenhuma mudança na worktree\n";

/// Diff unificado da tarefa: cabeçalhos de arquivo em destaque, `+` verde, `-` vermelho.
pub fn diff_text(r: &TaskReview, color: bool) -> String {
    if r.files.is_empty() && r.omitted == 0 {
        return NO_CHANGES.into();
    }
    const HEADERS: [&str; 9] = [
        "index ", "--- ", "+++ ", "new file", "deleted file", "similarity", "rename ", "old mode", "new mode",
    ];
    let mut out = String::new();
    for f in &r.files {
        if f.binary || f.patch.is_empty() {
            let kind = if f.binary { "binário" } else { "sem conteúdo" };
            let note = format!("{} ({}, {kind})", file_name(f), change_text(f.change));
            push_line(&mut out, paint(color, &note, |s| s.bold().yellow().to_string()));
            continue;
        }
        // Dentro de um trecho (`@@`), `--- x` é a linha `-- x` removida, não cabeçalho de arquivo.
        let mut in_hunk = false;
        for line in f.patch.lines() {
            if line.starts_with("diff --git") {
                in_hunk = false;
            } else if line.starts_with("@@") {
                in_hunk = true;
            }
            let painted = if line.starts_with("diff --git") {
                paint(color, line, |s| s.bold().yellow().to_string())
            } else if !in_hunk && HEADERS.iter().any(|p| line.starts_with(p)) {
                paint(color, line, |s| s.bold().to_string())
            } else if line.starts_with("@@") {
                paint(color, line, |s| s.cyan().to_string())
            } else if line.starts_with('+') {
                paint(color, line, |s| s.green().to_string())
            } else if line.starts_with('-') {
                paint(color, line, |s| s.red().to_string())
            } else {
                line.to_string()
            };
            push_line(&mut out, painted);
        }
        if f.truncated {
            push_line(&mut out, paint(color, "… patch cortado (grande demais)", |s| s.yellow().to_string()));
        }
    }
    omitted_note(&mut out, r, color);
    out.push_str(&review_summary(r, color));
    out
}

/// Resumo por arquivo, como o `git diff --stat`.
pub fn diff_stat(r: &TaskReview, color: bool) -> String {
    if r.files.is_empty() && r.omitted == 0 {
        return NO_CHANGES.into();
    }
    const BAR: usize = 40;
    let width = r.files.iter().map(|f| file_name(f).chars().count()).max().unwrap_or(0);
    let biggest = r.files.iter().map(|f| f.additions + f.deletions).max().unwrap_or(0);
    let mut out = String::new();
    for f in &r.files {
        let mark = match f.change {
            FileChange::Added => "A",
            FileChange::Modified => "M",
            FileChange::Deleted => "D",
            FileChange::Renamed => "R",
        };
        let name = file_name(f);
        let pad = " ".repeat(width - name.chars().count());
        let detail = if f.binary {
            "binário".to_string()
        } else {
            let total = f.additions + f.deletions;
            // Escala a barra só quando algum arquivo passa da largura.
            let (plus, minus) = if biggest > BAR {
                let plus = (f.additions * BAR).div_ceil(biggest);
                (plus, (total * BAR).div_ceil(biggest).saturating_sub(plus))
            } else {
                (f.additions, f.deletions)
            };
            format!(
                "{total:>5} {}{}",
                paint(color, &"+".repeat(plus), |s| s.green().to_string()),
                paint(color, &"-".repeat(minus), |s| s.red().to_string()),
            )
        };
        push_line(&mut out, format!("{mark} {name}{pad} | {detail}"));
    }
    omitted_note(&mut out, r, color);
    out.push_str(&review_summary(r, color));
    out
}

/// Resultado de `av merge`.
pub fn merged(t: &Task) -> String {
    let wt = t.worktree.as_ref();
    let commit = wt
        .and_then(|w| w.commit.as_deref())
        .map(|c| &c[..c.len().min(8)])
        .unwrap_or("?");
    format!(
        "{} trabalho de {} mesclado no projeto (commit {commit}); worktree e branch {} removidas",
        "✔".green(),
        short(t.id).bold(),
        wt.map_or("-", |w| w.branch.as_str()),
    )
}

/// Resultado de `av discard`.
pub fn discarded(t: &Task) -> String {
    format!(
        "{} worktree de {} descartada; branch {} apagada",
        "✔".yellow(),
        short(t.id).bold(),
        t.worktree.as_ref().map_or("-", |w| w.branch.as_str()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use av_core::{TaskSpec, TaskWorktree, WorktreeState};

    #[test]
    fn entrega_no_log_mostra_a_subtarefa_e_nao_fala_pelo_usuario() {
        let item = |status, summary: Option<&str>| av_core::model::DeliveryItem {
            delivery: Uuid::from_u128(1), child: Uuid::from_u128(0xab << 120), status, summary: summary.map(str::to_owned),
        };
        let done = strip(&delivery_line(&item(Some(TaskStatus::Completed), Some("primeira\nsegunda"))));
        assert!(done.starts_with("entrega: ab000000 ") && done.contains("primeira") && !done.contains('\n'), "{done}");
        assert!(done.contains(&strip(&status_label(TaskStatus::Completed))), "{done}");
        assert!(!done.contains("você"));
        assert_eq!(strip(&delivery_line(&item(None, None))), "entrega: ab000000 apagada");
    }

    #[test]
    fn aviso_de_versao_so_quando_o_daemon_difere() {
        assert_eq!(version_warning(Some("0.4.1"), "0.4.1"), None);
        let w = version_warning(Some("0.4.0"), "0.4.1").unwrap();
        assert!(w.contains("versão 0.4.0 e a CLI na 0.4.1") && w.contains("av daemon restart"), "{w}");
        assert!(version_warning(None, "0.4.1").unwrap().contains("versão anterior"));
    }

    #[test]
    fn status_do_daemon_com_e_sem_detalhe() {
        assert_eq!(daemon_status("127.0.0.1:7317", None, "0.4.1"), "daemon parado em 127.0.0.1:7317\n");
        let full = serde_json::json!({
            "ok": true, "version": "0.4.1", "uptime_secs": 7500,
            "tasks": { "running": 2, "queued": 1, "processes": 2 }, "terminals": 1, "services": 0,
        });
        assert_eq!(
            daemon_status("127.0.0.1:7317", Some(&full), "0.4.1"),
            "daemon no ar em 127.0.0.1:7317 · versão 0.4.1 · há 2h05m\n\
             tarefas: 2 rodando, 1 na fila · terminais: 1 · serviços: 0\n"
        );
        // Sem o token mestre: só a versão, e o aviso quando ela difere.
        let public = serde_json::json!({ "ok": true, "version": "0.4.0" });
        let text = daemon_status("127.0.0.1:7317", Some(&public), "0.4.1");
        assert!(text.starts_with("daemon no ar em 127.0.0.1:7317 · versão 0.4.0\naviso: o daemon está na versão 0.4.0"), "{text}");
    }

    fn task(n: u128, parent: Option<u128>, status: TaskStatus, cost: Option<f64>, prompt: &str) -> Task {
        let spec: TaskSpec = serde_json::from_value(serde_json::json!({
            "agent": "claude_code",
            "prompt": prompt,
            "cwd": "/tmp",
        }))
        .unwrap();
        Task {
            origin_dir: None,
            id: Uuid::from_u128(n),
            spec,
            status,
            created_at: Utc::now(),
            started_at: None,
            finished_at: None,
            exit_code: None,
            session_id: None,
            cost_usd: cost,
            cost_estimated: false,
            api_equivalent_usd: None,
            model_used: None,
            summary: None,
            retry_of: None,
            turns: 1,
            worktree: None,
            pull: None,
            parent_id: parent.map(Uuid::from_u128),
            root_id: parent.map(|_| Uuid::from_u128(1)),
            tokens: None,
            usage_by_model: Vec::new(),
            context: None,
            retry: None,
            meter: None,
            interrupted: false,
            failure: None,
            asking: false,
            waiting: None,
            pinned: false,
            notes: String::new(),
            labels: Vec::new(),
            meta: Default::default(),
            client_ref: None,
            title: None,
            queue: Vec::new(),
            questions: Vec::new(),
            panel_answers: Vec::new(),
            links: Vec::new(),
            closed_at: None,
            commented_at: None,
            dismissed_plan: None,
            terminal: None,
        }
    }

    fn file(path: &str, change: FileChange, add: usize, del: usize, patch: &str) -> FileDiff {
        FileDiff {
            path: path.into(),
            old_path: None,
            change,
            additions: add,
            deletions: del,
            binary: false,
            truncated: false,
            patch: patch.into(),
        }
    }

    fn review(files: Vec<FileDiff>) -> TaskReview {
        TaskReview {
            additions: files.iter().map(|f| f.additions).sum(),
            deletions: files.iter().map(|f| f.deletions).sum(),
            files,
            omitted: 0,
            target_branch: Some("main".into()),
        }
    }

    const PATCH: &str = "diff --git a/a.rs b/a.rs\nindex 1..2 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -1,2 +1,2 @@\n contexto\n-velho\n+novo\n";

    #[test]
    fn arvore_indenta_subtarefas_e_soma_o_custo() {
        let tasks = vec![
            task(1, None, TaskStatus::Completed, Some(0.5), "tarefa raiz"),
            task(2, Some(1), TaskStatus::Failed, Some(0.25), "primeira filha"),
            task(3, Some(2), TaskStatus::Running, None, "neta"),
            task(4, Some(1), TaskStatus::Queued, Some(0.25), "segunda filha"),
        ];
        let text = tree_text(&tasks, Uuid::from_u128(3), false);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "{text}");
        assert!(lines[0].starts_with("00000000  concluída") && lines[0].contains("US$ 0.5000"), "{}", lines[0]);
        assert!(lines[0].contains("Claude") && lines[0].ends_with("tarefa raiz"));
        assert!(lines[1].starts_with("├─ 00000000  falhou"), "{}", lines[1]);
        assert!(lines[2].starts_with("│  └─ 00000000 ◀  rodando"), "{}", lines[2]);
        assert!(lines[2].ends_with("  -  neta"), "{}", lines[2]);
        assert!(lines[3].starts_with("└─ 00000000  na fila"), "{}", lines[3]);
        assert_eq!(lines[4], "4 tarefas, custo total: US$ 1.0000");
        assert!(!text.contains('\x1b'));
    }

    #[test]
    fn arvore_trata_pai_ausente_como_raiz_e_colore_no_terminal() {
        let tasks = vec![task(5, Some(9), TaskStatus::Completed, None, "órfã")];
        let text = tree_text(&tasks, Uuid::from_u128(1), true);
        assert!(text.contains('\x1b'));
        let plain = strip(&text);
        assert!(plain.starts_with("00000000  concluída"), "{plain}");
        assert!(plain.ends_with("1 tarefa, custo total: US$ 0.0000\n"), "{plain}");
    }

    #[test]
    fn diff_colore_linhas_e_mostra_resumo() {
        let r = review(vec![file("a.rs", FileChange::Modified, 1, 1, PATCH)]);
        let plain = diff_text(&r, false);
        assert!(plain.starts_with(PATCH), "{plain}");
        assert!(plain.ends_with("1 arquivo alterado, +1 -1 (merge vai para main)\n"), "{plain}");

        let colored = diff_text(&r, true);
        assert_eq!(strip(&colored), plain);
        assert!(colored.contains(&"+novo".green().to_string()));
        assert!(colored.contains(&"-velho".red().to_string()));
        assert!(colored.contains(&"@@ -1,2 +1,2 @@".cyan().to_string()));
        assert!(colored.contains(&"diff --git a/a.rs b/a.rs".bold().yellow().to_string()));
        // `---`/`+++` são cabeçalho, não linha removida/adicionada.
        assert!(colored.contains(&"--- a/a.rs".bold().to_string()));
        assert!(colored.contains(&"+++ b/a.rs".bold().to_string()));
    }

    #[test]
    fn diff_pinta_linha_removida_que_parece_cabecalho() {
        let patch = "diff --git a/q.sql b/q.sql\n--- a/q.sql\n+++ b/q.sql\n@@ -1,2 +1,2 @@\n--- comentário\n+++ novo\n";
        let r = review(vec![file("q.sql", FileChange::Modified, 1, 1, patch)]);
        let colored = diff_text(&r, true);
        assert!(colored.contains(&"--- comentário".red().to_string()), "{colored}");
        assert!(colored.contains(&"+++ novo".green().to_string()), "{colored}");
        assert!(colored.contains(&"--- a/q.sql".bold().to_string()));
    }

    #[test]
    fn diff_avisa_binario_cortado_omitido_e_vazio() {
        let mut bin = file("img.png", FileChange::Added, 0, 0, "");
        bin.binary = true;
        let mut big = file("b.rs", FileChange::Modified, 1, 0, "@@ -0,0 +1 @@\n+x\n");
        big.truncated = true;
        let mut r = review(vec![bin, big]);
        r.omitted = 3;
        r.target_branch = None;
        let text = diff_text(&r, false);
        assert!(text.contains("img.png (novo, binário)"), "{text}");
        assert!(text.contains("… patch cortado (grande demais)"));
        assert!(text.contains("… 3 arquivos ficaram de fora do diff"));
        assert!(text.ends_with("5 arquivos alterados, +1 -0 (projeto com HEAD destacado)\n"), "{text}");

        assert_eq!(diff_text(&review(vec![]), false), NO_CHANGES);
        assert_eq!(diff_stat(&review(vec![]), true), NO_CHANGES);
    }

    #[test]
    fn stat_alinha_arquivos_e_escala_a_barra() {
        let mut renamed = file("novo.rs", FileChange::Renamed, 0, 0, "");
        renamed.old_path = Some("velho.rs".into());
        let r = review(vec![
            file("src/longo/arquivo.rs", FileChange::Modified, 3, 2, PATCH),
            file("x", FileChange::Added, 80, 0, ""),
            renamed,
        ]);
        let text = diff_stat(&r, false);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "M src/longo/arquivo.rs |     5 ++-");
        assert_eq!(lines[1], format!("A x{} |    80 {}", " ".repeat(19), "+".repeat(40)));
        assert_eq!(lines[2], "R velho.rs → novo.rs   |     0 ");
        assert_eq!(lines[3], "3 arquivos alterados, +83 -2 (merge vai para main)");
        assert_eq!(strip(&diff_stat(&r, true)), text);
    }

    #[test]
    fn merge_e_descarte_mostram_commit_e_branch() {
        let mut t = task(7, None, TaskStatus::Completed, None, "p");
        t.worktree = Some(TaskWorktree {
            repo: "/r".into(),
            name: "av-7".into(),
            path: "/w".into(),
            dir: "/w".into(),
            branch: "av/00000000".into(),
            base: "abc".into(),
            start: None,
            start_unknown: false,
            trail: Vec::new(),
            published: Vec::new(),
            commit: Some("0123456789abcdef".into()),
            turn_base_tree: None,
            state: WorktreeState::Merged,
            cleanup_pending: false,
        });
        let m = strip(&merged(&t));
        assert!(m.contains("(commit 01234567)") && m.contains("branch av/00000000 removidas"), "{m}");
        let d = strip(&discarded(&t));
        assert!(d.contains("descartada; branch av/00000000 apagada"), "{d}");
    }

    #[test]
    fn ps_mostra_fixada_subtarefa_e_etiquetas() {
        let mut t = task(2, Some(1), TaskStatus::Running, None, "corrigir   o\nlogin");
        assert_eq!(ps_prompt(&t, 60), "↳ corrigir o login");
        t.pinned = true;
        t.labels = vec!["bug".into(), "sprint-12".into()];
        assert_eq!(ps_prompt(&t, 60), "📌 ↳ corrigir o login #bug #sprint-12");
        // As marcas ficam; o prompt é que encolhe.
        let long = task(3, None, TaskStatus::Running, None, &"x".repeat(80));
        let long = Task { labels: vec!["bug".into()], ..long };
        let cell = ps_prompt(&long, 30);
        assert!(cell.ends_with("… #bug") && cell.chars().count() == 30, "{cell}");
        assert_eq!(labels_text(&long), "00000000 #bug");
        assert_eq!(labels_text(&task(4, None, TaskStatus::Queued, None, "p")), "00000000 sem etiquetas");
    }

    #[test]
    fn run_mostra_espera_e_link_de_comparacao() {
        let mut t = task(1, None, TaskStatus::Queued, None, "p");
        assert_eq!(waiting(&t), None);
        t.spec.after = Some(Uuid::from_u128(0xabcdef12 << 96));
        assert_eq!(waiting(&t).unwrap(), "  começa quando abcdef12 terminar bem");
        t.spec.start_at = Some(Utc::now());
        t.spec.repeat_daily = true;
        assert!(waiting(&t).unwrap().contains("; agendada para ") && waiting(&t).unwrap().ends_with(", e repete todo dia"));

        let tasks = [t, task(2, None, TaskStatus::Queued, None, "p"), task(3, None, TaskStatus::Queued, None, "p")];
        let hint = compare_hint(&tasks);
        assert_eq!(hint, format!("compare no app: #/compare?ids={},{},{}\n", tasks[0].id, tasks[1].id, tasks[2].id));
        assert_eq!(compare_hint(&tasks[..1]), "");
    }

    #[test]
    fn comentario_padrao_traz_resultado_branch_e_custo() {
        let mut t = task(5, None, TaskStatus::Completed, Some(0.4567), "p");
        t.summary = Some("  Corrigi o login.\n".into());
        assert_eq!(
            default_comment(&t),
            "Resultado da tarefa do Claude Code (concluída) delegada pelo agent-vision:\n\nCorrigi o login.\n\nCusto: US$ 0.46"
        );
        t.cost_usd = None;
        t.summary = None;
        t.worktree = Some(TaskWorktree {
            repo: "/r".into(),
            name: "av-5".into(),
            path: "/w".into(),
            dir: "/w".into(),
            branch: "av/00000005".into(),
            base: "abc".into(),
            start: None,
            start_unknown: false,
            trail: Vec::new(),
            published: Vec::new(),
            commit: None,
            turn_base_tree: None,
            state: WorktreeState::Active,
            cleanup_pending: false,
        });
        assert!(default_comment(&t).ends_with("(o agent não deixou mensagem final)\n\nBranch: av/00000005"));
    }

    #[test]
    fn importacao_lista_contagens_e_avisos() {
        let report = av_core::bundle::ImportReport {
            presets_created: 2,
            presets_updated: 1,
            templates_created: 0,
            templates_updated: 3,
            projects_updated: 1,
            label_rules_added: 4,
            favorites_added: 2,
            connections_created: 0,
            skills_created: 0,
            warnings: vec!["projeto /x não existe aqui".into()],
            ..Default::default()
        };
        assert_eq!(
            import_text(&report),
            "presets: 2 criado(s), 1 atualizado(s)\nmodelos de tarefa: 0 criado(s), 3 atualizado(s)\n\
             projetos: 1 atualizado(s)\nregras de etiqueta: 4 adicionada(s)\nprompts favoritos: 2 adicionado(s)\n\
             aviso: projeto /x não existe aqui\n"
        );
        let bots = av_core::bundle::ImportReport { bots_created: 1, schedules_created: 2, ..Default::default() };
        assert!(import_text(&bots).contains("bots: 1 criado(s), 0 atualizado(s)\nagendamentos: 2 criado(s) (desligados)"));
    }

    #[test]
    fn favoritos_numerados_e_lista_vazia() {
        assert!(favorites_text(&[]).starts_with("nenhum prompt favorito"));
        let list: Vec<String> = (1..=10).map(|i| format!("p{i}")).collect();
        let text = favorites_text(&list);
        assert!(text.starts_with(" 1. p1\n"));
        assert!(text.ends_with("10. p10\n"));
        assert_eq!(favorites_text(&["linha\noutra".into()]), "1. linha outra\n");
    }
}

/// Aviso de daemon em outra versão que a da CLI, ou `None` se batem. `daemon` vazio: um daemon anterior
/// à 0.4.1, que ainda não mandava a versão em toda resposta.
pub fn version_warning(daemon: Option<&str>, cli: &str) -> Option<String> {
    let daemon = match daemon {
        Some(v) if v == cli => return None,
        Some(v) => format!("na versão {v}"),
        None => "numa versão anterior".to_string(),
    };
    Some(format!(
        "o daemon está {daemon} e a CLI na {cli}; rode `av daemon restart` (se o daemon for o do app, reabra o app)"
    ))
}

/// `av daemon status`: `health` é a resposta de `GET /api/health` (`None` se o daemon não respondeu).
/// Sem o token mestre ela só traz `ok` e `version`, e as linhas de detalhe somem.
pub fn daemon_status(addr: &str, health: Option<&serde_json::Value>, cli_version: &str) -> String {
    let Some(h) = health else {
        return format!("daemon parado em {addr}\n");
    };
    let version = h["version"].as_str();
    let mut out = format!("daemon no ar em {addr} · versão {}", version.unwrap_or("?"));
    if let Some(secs) = h["uptime_secs"].as_i64() {
        out.push_str(&format!(" · há {}", duration_text(secs)));
    }
    out.push('\n');
    if let Some(tasks) = h.get("tasks").filter(|t| t.is_object()) {
        let n = |key: &str| tasks[key].as_u64().unwrap_or(0);
        out.push_str(&format!("tarefas: {} rodando, {} na fila", n("running"), n("queued")));
        if let Some(t) = h["terminals"].as_u64() {
            out.push_str(&format!(" · terminais: {t}"));
        }
        if let Some(s) = h["services"].as_u64() {
            out.push_str(&format!(" · serviços: {s}"));
        }
        out.push('\n');
    }
    if let Some(warning) = version_warning(version, cli_version) {
        out.push_str(&format!("aviso: {warning}\n"));
    }
    out
}

/// Resumo de `av prune`.
pub fn prune_text(report: &av_core::PruneReport, days: u32) -> String {
    let verb = if report.dry_run { "seriam apagadas" } else { "apagadas" };
    let mut out = format!(
        "{} tarefa(s) com mais de {days} dia(s) {verb}, mais {} subtarefa(s)",
        report.tasks, report.subtasks
    );
    if report.skipped > 0 {
        out.push_str(&format!("; {} pulada(s) por ter subtarefa rodando", report.skipped));
    }
    out
}

/// Resultado de `av search`: uma linha por tarefa e os trechos encontrados, com o termo destacado.
pub fn search_text(results: &[av_core::SearchResult], color: bool) -> String {
    use std::fmt::Write;
    if results.is_empty() {
        return "nada encontrado\n".into();
    }
    let (on, off) = if color { ("\x1b[1;33m", "\x1b[0m") } else { ("", "") };
    let mut out = String::new();
    for result in results {
        let task = &result.task;
        let prompt: String = task.spec.prompt.lines().next().unwrap_or("").chars().take(70).collect();
        let _ = writeln!(out, "{}  {:<10} {:<11} {prompt}", short(task.id), task.status.as_str(), task.spec.agent.as_str());
        for hit in &result.hits {
            let snippet = hit
                .snippet
                .replace('\n', " ")
                .replace(av_core::store::MARK_START, on)
                .replace(av_core::store::MARK_END, off);
            let _ = writeln!(out, "    {:<11} {snippet}", hit.kind);
        }
    }
    out
}

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn linha_do_token_com_escopo_nao_mostra_valor() {
        let token = av_core::store::ApiToken {
            id: "abcdef12-0000-0000-0000-000000000000".parse().unwrap(),
            name: "ci".into(),
            scopes: vec!["events:read".into(), "tasks:read".into()],
            created_at: "2026-11-24T00:00:00Z".parse().unwrap(),
            last_used_at: None,
        };
        let line = api_token_line(&token, false);
        assert!(line.starts_with("abcdef12  ci  events:read tasks:read  criado "), "{line}");
        assert!(line.ends_with("nunca usado"), "{line}");
    }

    #[test]
    fn busca_mostra_tarefa_e_trechos_destacados() {
        let task: av_core::Task = serde_json::from_value(serde_json::json!({
            "id": "abcdef12-0000-0000-0000-000000000000", "agent": "codex", "prompt": "corrigir login\nmais",
            "cwd": "/p", "status": "completed", "created_at": "2026-11-24T00:00:00Z", "started_at": null,
            "finished_at": null, "exit_code": null, "session_id": null, "cost_usd": null, "summary": null,
            "retry_of": null
        }))
        .unwrap();
        let results = vec![av_core::SearchResult {
            task,
            hits: vec![av_core::SearchHit { seq: 1, kind: "message".into(), snippet: "o \u{2}login\u{3} quebrou".into() }],
        }];
        let text = search_text(&results, false);
        assert!(text.starts_with("abcdef12  completed  codex       corrigir login\n"));
        assert!(text.contains("message     o login quebrou"));
        assert!(search_text(&results, true).contains("\x1b[1;33mlogin\x1b[0m"));
        assert_eq!(search_text(&[], false), "nada encontrado\n");
    }

    #[test]
    fn limpeza_diz_o_que_foi_ou_seria_apagado() {
        let report = av_core::PruneReport { tasks: 3, subtasks: 2, skipped: 1, dry_run: true };
        assert_eq!(
            prune_text(&report, 30),
            "3 tarefa(s) com mais de 30 dia(s) seriam apagadas, mais 2 subtarefa(s); 1 pulada(s) por ter subtarefa rodando"
        );
    }
}

/// Tabela alinhada por colunas; `true` no cabeçalho alinha a coluna à direita. Linhas sem
/// espaços no fim.
fn table(header: &[(&str, bool)], rows: &[Vec<String>], color: bool) -> String {
    let n = header.len();
    let widths: Vec<usize> = (0..n)
        .map(|i| rows.iter().map(|r| r[i].chars().count()).chain([header[i].0.chars().count()]).max().unwrap_or(0))
        .collect();
    let line = |cells: &[&str]| {
        let mut out = String::new();
        for (i, cell) in cells.iter().enumerate() {
            if i > 0 {
                out.push_str("  ");
            }
            let pad = " ".repeat(widths[i].saturating_sub(cell.chars().count()));
            match (header[i].1, i + 1 == n) {
                (true, _) => out.push_str(&format!("{pad}{cell}")),
                (false, true) => out.push_str(cell),
                (false, false) => out.push_str(&format!("{cell}{pad}")),
            }
        }
        out
    };
    let titles: Vec<&str> = header.iter().map(|(h, _)| *h).collect();
    let mut out = paint(color, line(&titles).trim_end(), |s| s.bold().to_string());
    out.push('\n');
    for row in rows {
        let cells: Vec<&str> = row.iter().map(String::as_str).collect();
        out.push_str(line(&cells).trim_end());
        out.push('\n');
    }
    out
}

// ---------------------------------------------------------------------------------------------
// av watch

/// Tarefas que o `av watch` mostra: as ativas, ou as `limit` mais recentes com `all`.
pub fn watch_select<'a>(tasks: impl IntoIterator<Item = &'a Task>, all: bool, limit: usize) -> Vec<&'a Task> {
    let mut list: Vec<&Task> = tasks.into_iter().filter(|t| all || !t.status.is_settled()).collect();
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
    list.truncate(limit);
    list
}

/// Põe cada subtarefa logo abaixo de quem a delegou, com a profundidade na árvore. Quem não tem o
/// pai na lista vira raiz.
fn family_order<'a>(tasks: &[&'a Task]) -> Vec<(&'a Task, usize)> {
    fn visit<'a>(out: &mut Vec<(&'a Task, usize)>, tasks: &[&'a Task], task: &'a Task, depth: usize) {
        out.push((task, depth));
        for child in tasks.iter().filter(|t| t.parent_id == Some(task.id)) {
            visit(out, tasks, child, depth + 1);
        }
    }
    let ids: HashSet<Uuid> = tasks.iter().map(|t| t.id).collect();
    let mut out = Vec::with_capacity(tasks.len());
    for root in tasks.iter().filter(|t| t.parent_id.is_none_or(|p| !ids.contains(&p))) {
        visit(&mut out, tasks, root, 0);
    }
    out
}

/// O que um evento diz sobre o que o agent está fazendo agora (ferramenta ou mensagem).
pub fn activity(kind: &EventKind) -> Option<String> {
    match kind {
        EventKind::ToolCall { name, input, .. } => Some(format!("→ {}", tool_summary(name, input))),
        EventKind::Message { text } if !text.trim().is_empty() => Some(one_line(text, 200)),
        EventKind::Thinking { .. } => Some("pensando…".into()),
        EventKind::Error { message } => Some(format!("erro: {}", one_line(message, 200))),
        // Esperando você: o `av watch` mostra o que a CLI pede até a decisão.
        EventKind::PermissionRequest { tool, input, .. } if tool == av_core::QUESTION_TOOL => Some(format!("? pergunta: {}", questions_summary(input))),
        EventKind::PermissionRequest { tool, input, .. } => Some(format!("? pede permissão: {}", tool_summary(tool, input))),
        EventKind::PermissionDecision { allow, by, message, answers, .. } => Some(permission_decision(*allow, *by, message.as_deref(), answers)),
        _ => None,
    }
}

const WATCH_ACTIVITY: usize = 40;
const WATCH_PROMPT: usize = 60;

/// Um quadro do `av watch`: cabeçalho com totais e uma linha por tarefa, subtarefas com `↳`.
pub fn watch_frame(
    tasks: &[&Task],
    activity: &std::collections::HashMap<Uuid, String>,
    all: bool,
    now: DateTime<Utc>,
    color: bool,
) -> String {
    let running = tasks.iter().filter(|t| !t.status.is_settled()).count();
    let cost = tasks.iter().filter_map(|t| t.cost_usd).fold(0.0, |a, b| a + b);
    let clock = now.with_timezone(&Local).format("%H:%M:%S");
    let head = if all {
        format!("{} tarefa(s), {running} ativa(s)", tasks.len())
    } else {
        format!("{running} tarefa(s) ativa(s)")
    };
    let mut out = paint(color, &format!("av watch · {head} · US$ {cost:.4} · {clock} · Ctrl+C sai"), |s| {
        s.dimmed().to_string()
    });
    out.push_str("\n\n");
    if tasks.is_empty() {
        let empty = if all { "nenhuma tarefa" } else { "nenhuma tarefa ativa (use -a para ver as recentes)" };
        out.push_str(&paint(color, empty, |s| s.dimmed().to_string()));
        out.push('\n');
        return out;
    }
    let header = format!(
        "{:<8}  {:<21}  {:<11}  {:>7}  {:>10}  {:<WATCH_ACTIVITY$}  PROMPT",
        "ID", "STATUS", "AGENT", "TEMPO", "CUSTO", "ATIVIDADE"
    );
    out.push_str(&paint(color, &header, |s| s.bold().to_string()));
    out.push('\n');
    for (t, depth) in family_order(tasks) {
        let status = format!("{:<21}", status_text(t.status));
        let status = if color { status_paint(t.status, &status) } else { status };
        let doing = activity.get(&t.id).map(|a| one_line(a, WATCH_ACTIVITY)).unwrap_or_default();
        let doing = format!("{doing:<WATCH_ACTIVITY$}");
        let doing = if doing.starts_with('→') { paint(color, &doing, |s| s.cyan().to_string()) } else { doing };
        let prompt = match depth {
            0 => one_line(&t.spec.prompt, WATCH_PROMPT),
            d => format!("{}↳ {}", "  ".repeat(d - 1), one_line(&t.spec.prompt, WATCH_PROMPT.saturating_sub(2 * d))),
        };
        out.push_str(&format!(
            "{:<8}  {status}  {:<11}  {:>7}  {:>10}  {doing}  {prompt}\n",
            short(t.id),
            t.spec.agent.label(),
            elapsed_at(t, now),
            cost_text(t.cost_usd),
        ));
    }
    out
}

/// O quadro do `av watch` sem conexão. Sai sem as tarefas: as da última leitura pareceriam ainda rodando.
pub fn watch_offline(addr: &str) -> String {
    format!("av watch · sem conexão com o daemon em {addr} · tentando de novo · Ctrl+C sai\n")
}

/// Prepara um quadro para redesenhar a tela no lugar: volta o cursor ao início, apaga o resto de
/// cada linha e o que sobrar embaixo (sem limpar a tela inteira, que pisca).
pub fn screen(frame: &str) -> String {
    let mut out = String::from("\x1b[H");
    for line in frame.lines() {
        out.push_str(line);
        out.push_str("\x1b[K\n");
    }
    out.push_str("\x1b[J");
    out
}

/// Uma linha por mudança de status, para quando a saída não é um terminal (logs, `tee`).
pub fn watch_status_line(t: &Task, now: DateTime<Utc>) -> String {
    format!(
        "{} {} {:<21} {:<11} {:>7} {:>10} {}{}",
        now.with_timezone(&Local).format("%H:%M:%S"),
        short(t.id),
        status_text(t.status),
        t.spec.agent.label(),
        elapsed_at(t, now),
        cost_text(t.cost_usd),
        if t.parent_id.is_some() { "↳ " } else { "" },
        one_line(&t.spec.prompt, 80),
    )
}

// ---------------------------------------------------------------------------------------------
// av usage

/// Como agrupar o uso em `av usage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageBy {
    Project,
    Agent,
    Model,
}

/// Uma linha do `av usage` (ou o total).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct UsageGroup {
    pub name: String,
    pub tasks: u64,
    pub failed: u64,
    pub cost_usd: f64,
    pub duration_s: f64,
    /// Quem já entrou em `tasks` e em `failed`, para a mesma tarefa em duas linhas contar uma vez.
    #[serde(skip)]
    counted: std::collections::HashSet<String>,
    #[serde(skip)]
    failed_ids: std::collections::HashSet<String>,
}

impl UsageGroup {
    fn add_row(&mut self, row: &av_core::UsageRow) {
        match &row.subjects {
            Some(ids) => self.add_ids(&ids.counted, &ids.failed),
            // Um daemon de antes não manda os ids.
            None => (self.tasks, self.failed) = (self.tasks + row.tasks, self.failed + row.failed),
        }
        self.cost_usd += row.cost_usd;
        self.duration_s += row.duration_s;
    }

    fn add_group(&mut self, group: &UsageGroup) {
        self.tasks += group.tasks - group.counted.len() as u64;
        self.failed += group.failed - group.failed_ids.len() as u64;
        self.add_ids(&group.counted, &group.failed_ids);
        self.cost_usd += group.cost_usd;
        self.duration_s += group.duration_s;
    }

    fn add_ids<'a>(&mut self, counted: impl IntoIterator<Item = &'a String>, failed: impl IntoIterator<Item = &'a String>) {
        self.tasks += counted.into_iter().filter(|id| self.counted.insert((*id).clone())).count() as u64;
        self.failed += failed.into_iter().filter(|id| self.failed_ids.insert((*id).clone())).count() as u64;
    }
}

/// O projeto mais específico que contém `path` (projetos podem estar um dentro do outro).
pub fn project_for<'a>(path: &str, projects: &'a [av_core::Project]) -> Option<&'a av_core::Project> {
    let path = std::path::Path::new(path);
    projects
        .iter()
        .filter(|p| av_core::paths::path_within(path, std::path::Path::new(&p.path)))
        .max_by_key(|p| std::path::Path::new(&p.path).components().count())
}

/// Soma as linhas do daemon por projeto, agent ou modelo; o mais caro primeiro.
pub fn usage_groups(rows: &[av_core::UsageRow], by: UsageBy, projects: &[av_core::Project]) -> Vec<UsageGroup> {
    let mut groups: Vec<UsageGroup> = Vec::new();
    for row in rows {
        let name = match by {
            UsageBy::Project => {
                match &row.project {
                    Some(project) => project.label.clone(),
                    None => project_for(&row.cwd, projects).map(|p| p.name.clone()),
                }.unwrap_or_else(|| "(fora de projetos)".into())
            }
            UsageBy::Agent => usage_agent_label(row),
            UsageBy::Model => match &row.model {
                Some(m) => m.clone(),
                None => format!("(padrão do {})", usage_agent_label(row)),
            },
        };
        let idx = match groups.iter().position(|g| g.name == name) {
            Some(i) => i,
            None => {
                groups.push(UsageGroup { name, ..Default::default() });
                groups.len() - 1
            }
        };
        groups[idx].add_row(row);
    }
    groups.sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd).then(b.tasks.cmp(&a.tasks)).then(a.name.cmp(&b.name)));
    groups
}

pub fn usage_total(groups: &[UsageGroup]) -> UsageGroup {
    let mut total = UsageGroup { name: "total".into(), ..Default::default() };
    for g in groups {
        total.add_group(g);
    }
    total
}

const USAGE_BAR: usize = 20;

/// Barrinha proporcional a `value / max`; qualquer valor acima de zero ganha ao menos um bloco.
fn bar(value: f64, max: f64) -> String {
    if value <= 0.0 || max <= 0.0 {
        return String::new();
    }
    let n = ((value / max) * USAGE_BAR as f64).ceil().clamp(1.0, USAGE_BAR as f64) as usize;
    "█".repeat(n)
}

/// Resumo de `av usage`: totais e uma tabela agrupada com barra de custo (ou de tarefas, se
/// nada teve custo).
pub fn usage_text(groups: &[UsageGroup], days: u32, by: UsageBy, color: bool) -> String {
    let total = usage_total(groups);
    let mut out = format!(
        "{}: US$ {:.4} · {} tarefa(s) · {} falha(s) · {} de execução\n",
        if days == 1 { "Hoje".to_string() } else { format!("Últimos {days} dias") },
        total.cost_usd,
        total.tasks,
        total.failed,
        duration_text(total.duration_s.round() as i64),
    );
    if groups.is_empty() {
        out.push_str(&paint(color, "nenhuma tarefa no período", |s| s.dimmed().to_string()));
        out.push('\n');
        return out;
    }
    out.push('\n');
    let by_cost = total.cost_usd > 0.0;
    let value = |g: &UsageGroup| if by_cost { g.cost_usd } else { g.tasks as f64 };
    let max = groups.iter().map(value).fold(0.0, f64::max);
    let rows: Vec<Vec<String>> = groups
        .iter()
        .map(|g| {
            vec![
                g.name.clone(),
                format!("US$ {:.4}", g.cost_usd),
                g.tasks.to_string(),
                g.failed.to_string(),
                duration_text(g.duration_s.round() as i64),
                bar(value(g), max),
            ]
        })
        .collect();
    let first = match by {
        UsageBy::Project => "PROJETO",
        UsageBy::Agent => "AGENT",
        UsageBy::Model => "MODELO",
    };
    let header = [(first, false), ("CUSTO", true), ("TAREFAS", true), ("FALHAS", true), ("TEMPO", true), ("", false)];
    let text = table(&header, &rows, color);
    if color {
        // A barra é a última coluna: dá para colorir depois de alinhar.
        out.push_str(&text.replace('█', &"█".cyan().to_string()));
    } else {
        out.push_str(&text);
    }
    out
}

/// O agent de uma linha de uso ou o provedor informado.
fn usage_agent_label(row: &av_core::UsageRow) -> String {
    match (row.agent, &row.provider) {
        (Some(agent), _) => agent.label().to_string(),
        (None, Some(provider)) => provider.clone(),
        (None, None) => "(desconhecido)".to_string(),
    }
}


// ---------------------------------------------------------------------------------------------
// av templates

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

// ---------------------------------------------------------------------------------------------
// av bot / av schedule

/// A distância de `at` até `now`: `agora`, `há 5 min`, `em 2 h`, `há 3 d`.
pub fn relative(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let secs = (at - now).num_seconds();
    let amount = match secs.unsigned_abs() {
        n if n < 60 => return "agora".into(),
        n if n < 3600 => format!("{} min", n / 60),
        n if n < 86_400 => format!("{} h", n / 3600),
        n => format!("{} d", n / 86_400),
    };
    if secs > 0 { format!("em {amount}") } else { format!("há {amount}") }
}

/// `av bot ls`: nome, estado, execuções rodando, a última execução e o próximo agendamento.
pub fn bots_text(bots: &[av_core::bots::BotSummary], now: DateTime<Utc>, color: bool) -> String {
    if bots.is_empty() {
        let empty = "nenhum bot (crie um pelo app, em Bots)";
        return format!("{}\n", paint(color, empty, |s| s.dimmed().to_string()));
    }
    let when = |at: Option<DateTime<Utc>>| at.map_or_else(|| "-".to_owned(), |at| relative(at, now));
    let rows: Vec<Vec<String>> = bots
        .iter()
        .map(|s| {
            vec![
                s.bot.name.clone(),
                if s.bot.paused { "pausado" } else { "ativo" }.to_owned(),
                s.running.to_string(),
                when(s.last_run),
                when(s.next_schedule),
                short(s.bot.id),
            ]
        })
        .collect();
    table(
        &[
            ("NOME", false),
            ("ESTADO", false),
            ("RODANDO", true),
            ("ÚLTIMA", false),
            ("PRÓXIMA AGENDA", false),
            ("ID", false),
        ],
        &rows,
        color,
    )
}

/// De onde veio a execução de um bot (`meta` `bot.source`).
fn bot_source_text(task: &Task) -> String {
    match task.meta.get("bot.source").map(String::as_str) {
        Some("manual") => "pedido".into(),
        Some("schedule") => "agenda".into(),
        Some("pull_opened") => "PR aberto".into(),
        Some("pull_updated") => "commit no PR".into(),
        Some("pull_merged") => "PR mesclado".into(),
        Some("task_failed") => "tarefa que falhou".into(),
        Some("work_item_added") => "item novo".into(),
        Some(other) => other.into(),
        None => "-".into(),
    }
}

/// O título da tarefa, ou o começo do pedido.
fn task_title(task: &Task, max: usize) -> String {
    one_line(task.title.as_deref().filter(|t| !t.trim().is_empty()).unwrap_or(&task.spec.prompt), max)
}

/// `av bot runs`: as execuções do bot, com estado, origem, quando, custo e título.
pub fn bot_runs_text(tasks: &[Task], now: DateTime<Utc>, color: bool) -> String {
    if tasks.is_empty() {
        let empty = "o bot ainda não rodou (peça com `av bot run`)";
        return format!("{}\n", paint(color, empty, |s| s.dimmed().to_string()));
    }
    let rows: Vec<Vec<String>> = tasks
        .iter()
        .map(|t| {
            vec![
                short(t.id),
                status_text(t.status).to_owned(),
                bot_source_text(t),
                relative(t.created_at, now),
                cost_text(t.cost_usd),
                task_title(t, 70),
            ]
        })
        .collect();
    table(
        &[("ID", false), ("STATUS", false), ("ORIGEM", false), ("QUANDO", false), ("CUSTO", true), ("TÍTULO", false)],
        &rows,
        color,
    )
}

/// A linha de uma execução que acabou de abrir (`av bot run`, `av schedule run`).
pub fn run_opened(task: &Task, color: bool) -> String {
    let id = short(task.id);
    format!(
        "{} {}  {}  ({})",
        paint(color, "●", |s| s.blue().to_string()),
        paint(color, &id, |s| s.bold().to_string()),
        task_title(task, 80),
        status_text(task.status)
    )
}

/// A recorrência em frase: `todo dia às 09:00`, `dias úteis às 09:00`, `a cada 30 min`...
pub fn recurrence_text(r: &av_core::schedules::Recurrence) -> String {
    use av_core::schedules::Recurrence;
    const DAYS: [&str; 7] = ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"];
    match r {
        Recurrence::Once { at } => format!("uma vez, {}", at.with_timezone(&Local).format("%d/%m/%Y %H:%M")),
        Recurrence::Interval { minutes } => match minutes {
            m if m % (24 * 60) == 0 => format!("a cada {} d", m / (24 * 60)),
            m if m % 60 == 0 => format!("a cada {} h", m / 60),
            m => format!("a cada {m} min"),
        },
        Recurrence::Daily { time, weekdays } => {
            let mut days = weekdays.clone();
            days.sort_unstable();
            days.dedup();
            let when = match days.as_slice() {
                [] | [1, 2, 3, 4, 5, 6, 7] => "todo dia".to_owned(),
                [1, 2, 3, 4, 5] => "dias úteis".to_owned(),
                [6, 7] => "fins de semana".to_owned(),
                list => list
                    .iter()
                    .filter_map(|d| DAYS.get(usize::from(*d).wrapping_sub(1)))
                    .copied()
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            format!("{when} às {time}")
        }
        Recurrence::Monthly { day, time } => format!("todo dia {day} às {time}"),
    }
}

/// `av schedule ls`: nome, estado, recorrência, a próxima, o alvo e a última; os erros da última vez vão embaixo.
pub fn schedules_text(
    schedules: &[av_core::schedules::Schedule],
    bots: &[av_core::bots::Bot],
    projects: &[av_core::Project],
    now: DateTime<Utc>,
    color: bool,
) -> String {
    use av_core::schedules::ScheduleTarget;
    if schedules.is_empty() {
        let empty = "nenhum agendamento (crie um pelo app, em Agendamentos)";
        return format!("{}\n", paint(color, empty, |s| s.dimmed().to_string()));
    }
    let when = |at: Option<DateTime<Utc>>| at.map_or_else(|| "-".to_owned(), |at| relative(at, now));
    let rows: Vec<Vec<String>> = schedules
        .iter()
        .map(|s| {
            let target = match &s.target {
                ScheduleTarget::Bot { bot_id, .. } => {
                    let name = bots.iter().find(|b| b.id == *bot_id).map_or("(apagado)", |b| b.name.as_str());
                    format!("bot {name}")
                }
                ScheduleTarget::Task { project_id, .. } => {
                    let name = projects.iter().find(|p| p.id == *project_id).map_or("(apagado)", |p| p.name.as_str());
                    format!("tarefa em {name}")
                }
            };
            let last = match (s.last_run, &s.last_error) {
                (Some(at), Some(_)) => format!("{} (!)", relative(at, now)),
                (at, _) => when(at),
            };
            vec![
                s.name.clone(),
                if s.enabled { "ligado" } else { "desligado" }.to_owned(),
                recurrence_text(&s.recurrence),
                when(s.next_run.filter(|_| s.enabled)),
                target,
                last,
                short(s.id),
            ]
        })
        .collect();
    let mut out = table(
        &[
            ("NOME", false),
            ("ESTADO", false),
            ("QUANDO", false),
            ("PRÓXIMA", false),
            ("ALVO", false),
            ("ÚLTIMA", false),
            ("ID", false),
        ],
        &rows,
        color,
    );
    for s in schedules {
        if let Some(error) = &s.last_error {
            let line = format!("(!) {}: {}", s.name, one_line(error, 200));
            out.push_str(&paint(color, &line, |s| s.yellow().to_string()));
            out.push('\n');
        }
    }
    out
}

/// Depois de `av schedule on|off`.
pub fn schedule_toggled(s: &av_core::schedules::Schedule, now: DateTime<Utc>) -> String {
    match (s.enabled, s.next_run) {
        (true, Some(next)) => format!("{} ligado; a próxima execução é {}", s.name, relative(next, now)),
        (true, None) => format!("{} ligado, sem próxima execução", s.name),
        (false, _) => format!("{} desligado", s.name),
    }
}

#[cfg(test)]
mod bot_tests {
    use super::*;
    use av_core::schedules::{Recurrence, Schedule, ScheduleTarget};
    use chrono::Duration;

    fn now() -> DateTime<Utc> {
        "2026-12-06T12:00:00Z".parse().unwrap()
    }

    fn bot(n: u128, name: &str, paused: bool) -> av_core::bots::Bot {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(n << 96), "name": name, "paused": paused,
            "created_at": now(), "updated_at": now(),
        }))
        .unwrap()
    }

    fn task(n: u128, status: TaskStatus, source: Option<&str>, title: Option<&str>, minutes_ago: i64) -> Task {
        let mut t: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(n << 96), "agent": "claude_code", "prompt": "revise\no PR", "cwd": "/p",
            "status": status, "created_at": now(), "started_at": null, "finished_at": null,
            "exit_code": null, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null
        }))
        .unwrap();
        t.created_at = now() - Duration::minutes(minutes_ago);
        if let Some(source) = source {
            t.meta.insert("bot.source".into(), source.into());
        }
        t.title = title.map(Into::into);
        t
    }

    fn schedule(n: u128, name: &str, enabled: bool, recurrence: Recurrence, target: ScheduleTarget) -> Schedule {
        Schedule {
            id: Uuid::from_u128(n << 96),
            name: name.into(),
            enabled,
            recurrence,
            target,
            catch_up: false,
            skip_if_running: true,
            next_run: Some(now() + Duration::hours(3)),
            last_run: None,
            last_task: None,
            last_status: None,
            last_error: None,
            created_at: now(),
            updated_at: now(),
        }
    }

    #[test]
    fn tempo_relativo_no_passado_e_no_futuro() {
        assert_eq!(relative(now() + Duration::seconds(20), now()), "agora");
        assert_eq!(relative(now() - Duration::minutes(5), now()), "há 5 min");
        assert_eq!(relative(now() + Duration::hours(2), now()), "em 2 h");
        assert_eq!(relative(now() - Duration::days(3), now()), "há 3 d");
    }

    #[test]
    fn lista_de_bots_mostra_estado_contagens_e_datas() {
        let summary = |bot, running, last: Option<i64>, next: Option<i64>| av_core::bots::BotSummary {
            bot,
            running,
            last_run: last.map(|m| now() - Duration::minutes(m)),
            next_schedule: next.map(|h| now() + Duration::hours(h)),
            recent: Vec::new(),
        };
        let list = [summary(bot(0xab, "Revisor", false), 2, Some(10), Some(3)), summary(bot(0xcd, "Docs", true), 0, None, None)];
        let text = bots_text(&list, now(), false);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "NOME     ESTADO   RODANDO  ÚLTIMA     PRÓXIMA AGENDA  ID");
        assert_eq!(lines[1], "Revisor  ativo          2  há 10 min  em 3 h          000000ab");
        assert_eq!(lines[2], "Docs     pausado        0  -          -               000000cd");
        assert!(bots_text(&[], now(), false).starts_with("nenhum bot"));
    }

    #[test]
    fn execucoes_do_bot_mostram_origem_e_titulo() {
        let list = [
            task(1, TaskStatus::Running, Some("schedule"), Some("Revisor: execução agendada"), 30),
            task(2, TaskStatus::Completed, Some("manual"), None, 120),
        ];
        let text = bot_runs_text(&list, now(), false);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "ID        STATUS     ORIGEM  QUANDO     CUSTO  TÍTULO");
        assert_eq!(lines[1], "00000001  rodando    agenda  há 30 min      -  Revisor: execução agendada");
        assert_eq!(lines[2], "00000002  concluída  pedido  há 2 h         -  revise o PR");
        assert!(bot_runs_text(&[], now(), false).contains("av bot run"));
        let opened = run_opened(&list[0], false);
        assert_eq!(opened, "● 00000001  Revisor: execução agendada  (rodando)");
    }

    #[test]
    fn recorrencia_em_frase() {
        let daily = |days: Vec<u8>| Recurrence::Daily { time: "09:00".into(), weekdays: days };
        assert_eq!(recurrence_text(&daily(vec![])), "todo dia às 09:00");
        assert_eq!(recurrence_text(&daily(vec![5, 4, 3, 2, 1])), "dias úteis às 09:00");
        assert_eq!(recurrence_text(&daily(vec![6, 7])), "fins de semana às 09:00");
        assert_eq!(recurrence_text(&daily(vec![1, 3, 5])), "seg, qua, sex às 09:00");
        assert_eq!(recurrence_text(&Recurrence::Interval { minutes: 30 }), "a cada 30 min");
        assert_eq!(recurrence_text(&Recurrence::Interval { minutes: 120 }), "a cada 2 h");
        assert_eq!(recurrence_text(&Recurrence::Interval { minutes: 2 * 24 * 60 }), "a cada 2 d");
        assert_eq!(recurrence_text(&Recurrence::Monthly { day: 5, time: "18:30".into() }), "todo dia 5 às 18:30");
        let at = now();
        let expected = format!("uma vez, {}", at.with_timezone(&Local).format("%d/%m/%Y %H:%M"));
        assert_eq!(recurrence_text(&Recurrence::Once { at }), expected);
    }

    #[test]
    fn agendamentos_mostram_alvo_proxima_e_erro() {
        let bots = [bot(0xab, "Revisor", false)];
        let projects = [av_core::Project {
            id: Uuid::from_u128(7),
            name: "mono".into(),
            path: "/w/mono".into(),
            created_at: now(),
            instructions: String::new(),
            defaults: Default::default(),
            paused: false,
            connections: Vec::new(),
            skills: Vec::new(),
            check: None, check_command: None,
            origin: None,
        }];
        let mut report = schedule(
            1,
            "Relatório",
            true,
            Recurrence::Daily { time: "09:00".into(), weekdays: vec![1, 2, 3, 4, 5] },
            ScheduleTarget::Bot { bot_id: bots[0].id, prompt: String::new() },
        );
        report.last_run = Some(now() - Duration::hours(1));
        report.last_error = Some("pulado: a anterior ainda roda".into());
        let off = schedule(
            2,
            "Limpeza",
            false,
            Recurrence::Interval { minutes: 60 },
            ScheduleTarget::Task { project_id: Uuid::from_u128(7), preset_id: None, prompt: "limpe".into() },
        );
        let gone = schedule(
            3,
            "Órfão",
            true,
            Recurrence::Interval { minutes: 15 },
            ScheduleTarget::Task { project_id: Uuid::from_u128(9), preset_id: None, prompt: "x".into() },
        );
        let text = schedules_text(&[report.clone(), off.clone(), gone], &bots, &projects, now(), false);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "NOME       ESTADO     QUANDO               PRÓXIMA  ALVO                 ÚLTIMA      ID");
        assert_eq!(lines[1], "Relatório  ligado     dias úteis às 09:00  em 3 h   bot Revisor          há 1 h (!)  00000001");
        assert_eq!(lines[2], "Limpeza    desligado  a cada 1 h           -        tarefa em mono       -           00000002");
        assert_eq!(lines[3], "Órfão      ligado     a cada 15 min        em 3 h   tarefa em (apagado)  -           00000003");
        assert_eq!(lines[4], "(!) Relatório: pulado: a anterior ainda roda");
        assert!(schedules_text(&[], &[], &[], now(), false).starts_with("nenhum agendamento"));
        assert_eq!(schedule_toggled(&report, now()), "Relatório ligado; a próxima execução é em 3 h");
        assert_eq!(schedule_toggled(&off, now()), "Limpeza desligado");
    }
}

#[cfg(test)]
mod cli_tests {
    use super::*;
    use av_core::{AgentKind, Project, TaskTemplate, TemplateInput, UsageRow};
    use std::collections::HashMap;

    fn task(n: u128, parent: Option<u128>, status: TaskStatus, prompt: &str, minutes_ago: i64) -> Task {
        let mut t: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(n), "agent": "claude_code", "prompt": prompt, "cwd": "/p",
            "status": status, "created_at": Utc::now(), "started_at": null, "finished_at": null,
            "exit_code": null, "session_id": null, "cost_usd": null, "summary": null, "retry_of": null
        }))
        .unwrap();
        t.created_at = Utc::now() - chrono::Duration::minutes(minutes_ago);
        t.parent_id = parent.map(Uuid::from_u128);
        t
    }

    fn project(n: u128, name: &str, path: &str) -> Project {
        Project { id: Uuid::from_u128(n), name: name.into(), path: path.into(), created_at: Utc::now(), instructions: String::new(), defaults: Default::default(), paused: false, connections: Vec::new(), skills: Vec::new(), check: None, check_command: None, origin: None }
    }

    fn row(agent: AgentKind, model: Option<&str>, cwd: &str, tasks: u64, failed: u64, cost: f64, secs: f64) -> UsageRow {
        UsageRow {
            day: "2026-11-24".into(),
            agent: Some(agent),
            model: model.map(Into::into),
            cwd: cwd.into(),
            tasks,
            failed,
            cancelled: 0,
            cost_usd: cost,
            duration_s: secs,
            tokens_in: 0,
            tokens_out: 0,
            api_equivalent_usd: 0.0,
            estimated_usd: 0.0,
            source: Default::default(),
            unpriced_tokens: 0,
            provider: None,
            project: None,
            subjects: None,
        }
    }

    #[test]
    fn uso_conta_uma_vez_a_tarefa_que_aparece_em_duas_linhas() {
        let ids = |list: &[&str]| list.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        let of = |model, day: &str, counted: &[&str], failed: &[&str]| UsageRow {
            day: day.into(),
            subjects: Some(av_core::UsageSubjects { counted: ids(counted), failed: ids(failed) }),
            ..row(AgentKind::ClaudeCode, Some(model), "/p", counted.len() as u64, failed.len() as u64, 1.0, 10.0)
        };
        // Uma tarefa que falhou com dois modelos, num deles em dois dias, e outra que só usou o segundo.
        let rows = [of("opus", "2026-11-24", &["a"], &["a"]), of("haiku", "2026-11-24", &["a", "b"], &["a"]), of("haiku", "2026-11-25", &["a"], &["a"])];
        let by_model = usage_groups(&rows, UsageBy::Model, &[]);
        let counts = |g: &UsageGroup| (g.tasks, g.failed);
        assert_eq!(by_model.iter().map(|g| (g.name.as_str(), counts(g))).collect::<Vec<_>>(), [("haiku", (2, 1)), ("opus", (1, 1))]);
        let total = usage_total(&by_model);
        assert_eq!((counts(&total), total.cost_usd, total.duration_s), ((2, 1), 3.0, 30.0));
        assert_eq!(counts(&usage_groups(&rows, UsageBy::Agent, &[])[0]), (2, 1));
    }

    #[test]
    fn watch_mostra_ativas_ou_recentes() {
        let tasks = [
            task(1, None, TaskStatus::Completed, "a", 1),
            task(2, None, TaskStatus::Running, "b", 2),
            task(3, None, TaskStatus::Queued, "c", 3),
        ];
        let ids = |v: Vec<&Task>| v.iter().map(|t| t.id.as_u128()).collect::<Vec<_>>();
        assert_eq!(ids(watch_select(&tasks, false, 10)), [2, 3]);
        assert_eq!(ids(watch_select(&tasks, true, 2)), [1, 2]);
    }

    #[test]
    fn quadro_do_watch_poe_subtarefas_sob_o_pai_com_atividade() {
        let now = Utc::now();
        let mut pai = task(1, None, TaskStatus::Running, "tarefa pai", 5);
        pai.started_at = Some(now - chrono::Duration::seconds(65));
        pai.cost_usd = Some(0.5);
        let mut filha = task(2, Some(1), TaskStatus::Running, "subtarefa", 1);
        filha.cost_usd = Some(0.25);
        let outra = task(3, None, TaskStatus::Queued, "outra", 0);
        // A mais recente vem primeiro, mas a filha fica embaixo do pai.
        let list = [&outra, &filha, &pai];
        let activity = HashMap::from([(pai.id, "→ Bash cargo test".to_string())]);
        let text = watch_frame(&list, &activity, false, now, false);
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].starts_with("av watch · 3 tarefa(s) ativa(s) · US$ 0.7500"), "{}", lines[0]);
        assert!(lines[2].starts_with("ID        STATUS"), "{}", lines[2]);
        assert!(lines[3].contains("na fila") && lines[3].ends_with("outra"), "{}", lines[3]);
        assert!(lines[4].contains("rodando") && lines[4].contains("1m05s"), "{}", lines[4]);
        assert!(lines[4].contains("US$ 0.5000  → Bash cargo test") && lines[4].ends_with("tarefa pai"), "{}", lines[4]);
        assert!(lines[5].ends_with("↳ subtarefa"), "{}", lines[5]);
        assert!(!text.contains('\x1b'));
        assert_eq!(strip(&watch_frame(&list, &activity, false, now, true)), text);
    }

    #[test]
    fn quadro_do_watch_vazio_explica_o_a() {
        let text = watch_frame(&[], &HashMap::new(), false, Utc::now(), false);
        assert!(text.ends_with("nenhuma tarefa ativa (use -a para ver as recentes)\n"), "{text}");
    }

    #[test]
    fn atividade_vem_de_ferramenta_ou_mensagem() {
        let tool: EventKind = serde_json::from_value(serde_json::json!({
            "type": "tool_call", "name": "Read", "input": { "file_path": "src/a.rs" }
        }))
        .unwrap();
        assert_eq!(activity(&tool).as_deref(), Some("→ Read src/a.rs"));
        assert_eq!(activity(&EventKind::Message { text: "feito\n\nok".into() }).as_deref(), Some("feito ok"));
        assert_eq!(activity(&EventKind::Status { status: TaskStatus::Running, cancelled_by: None }), None);
    }

    #[test]
    fn pedido_de_permissao_aberto_aparece_ate_a_decisao() {
        let ev = |seq: u64, kind: serde_json::Value| TaskEvent {
            task_id: Uuid::nil(), seq, ts: Utc::now(), kind: serde_json::from_value(kind).unwrap(),
        };
        let ask = |id: &str, command: &str| {
            serde_json::json!({ "type": "permission_request", "request_id": id, "tool": "Bash", "input": { "command": command } })
        };
        let events = vec![
            ev(1, ask("a", "npm test")),
            ev(2, ask("b", "rm -rf build")),
            ev(3, serde_json::json!({ "type": "permission_decision", "request_id": "a", "allow": true, "by": "user" })),
        ];
        assert_eq!(open_permissions(&events), ["Bash rm -rf build"]);
        assert_eq!(activity(&events[0].kind).as_deref(), Some("? pede permissão: Bash npm test"));
        assert_eq!(activity(&events[2].kind).as_deref(), Some("permissão: permitido por você"));
        let none = Default::default();
        assert_eq!(permission_decision(false, av_core::PermissionBy::Timeout, Some("sem resposta do usuário"), &none), "permissão: negado: sem resposta no prazo");
        assert_eq!(permission_decision(false, av_core::PermissionBy::User, Some("não"), &none), "permissão: negado por você (não)");
        // A resposta a uma pergunta do agent mostra a escolha.
        let answers = [("Chá ou café?".to_owned(), "Café".to_owned())].into();
        assert_eq!(permission_decision(true, av_core::PermissionBy::User, None, &answers), "respondido por você: Chá ou café? → Café");
        assert_eq!(waiting_text(av_core::WaitReason::Permission), "você aprovar ou negar uma ferramenta (responda no app)");
    }

    #[test]
    fn tela_redesenha_no_lugar() {
        assert_eq!(screen("a\nb\n"), "\x1b[Ha\x1b[K\nb\x1b[K\n\x1b[J");
    }

    #[test]
    fn linha_de_status_sem_terminal() {
        let mut t = task(0xabcdef12 << 96, Some(1), TaskStatus::Failed, "quebrou\ntudo", 0);
        t.cost_usd = Some(0.1);
        let line = watch_status_line(&t, Utc::now());
        assert!(line.contains(&format!(" abcdef12 {:<21} Claude Code ", "falhou")) && line.ends_with("US$ 0.1000 ↳ quebrou tudo"), "{line}");
    }

    #[test]
    fn projeto_mais_especifico_ganha() {
        let projects = [project(1, "mono", "/w/mono"), project(2, "web", "/w/mono/web"), project(3, "x", "/w/monolito")];
        let id = |path| project_for(path, &projects).map(|p| p.id.as_u128());
        assert_eq!(id("/w/mono/web/src"), Some(2));
        assert_eq!(id("/w/mono/api"), Some(1));
        assert_eq!(id("/w/mono"), Some(1));
        assert_eq!(id("/w/outro"), None);
    }

    #[test]
    fn uso_agrupa_por_projeto_agent_e_modelo() {
        let projects = [project(1, "mono", "/w/mono"), project(2, "web", "/w/mono/web")];
        let rows = [
            row(AgentKind::ClaudeCode, Some("opus"), "/w/mono/web", 2, 1, 1.0, 60.0),
            row(AgentKind::Codex, None, "/w/mono", 1, 0, 0.5, 30.0),
            row(AgentKind::ClaudeCode, Some("opus"), "/w/mono/web/app", 1, 0, 0.25, 30.0),
            row(AgentKind::ClaudeCode, None, "/tmp", 3, 0, 0.0, 0.0),
        ];
        let names = |by| {
            usage_groups(&rows, by, &projects).into_iter().map(|g| (g.name, g.tasks)).collect::<Vec<(String, u64)>>()
        };
        let pairs = |v: &[(&str, u64)]| v.iter().map(|(n, t)| (n.to_string(), *t)).collect::<Vec<_>>();
        assert_eq!(names(UsageBy::Project), pairs(&[("web", 3), ("mono", 1), ("(fora de projetos)", 3)]));
        assert_eq!(names(UsageBy::Agent), pairs(&[("Claude Code", 6), ("Codex", 1)]));
        assert_eq!(
            names(UsageBy::Model),
            pairs(&[("opus", 3), ("(padrão do Codex)", 1), ("(padrão do Claude Code)", 3)])
        );
        let total = usage_total(&usage_groups(&rows, UsageBy::Agent, &projects));
        assert_eq!((total.tasks, total.failed, total.cost_usd, total.duration_s), (7, 1, 1.75, 120.0));
    }


    #[test]
    fn texto_de_uso_tem_totais_tabela_e_barras() {
        let groups = vec![
            UsageGroup { name: "web".into(), tasks: 3, failed: 1, cost_usd: 1.0, duration_s: 3700.0, ..Default::default() },
            UsageGroup { name: "mono".into(), tasks: 1, failed: 0, cost_usd: 0.25, duration_s: 30.0, ..Default::default() },
            UsageGroup { name: "grátis".into(), tasks: 1, failed: 0, cost_usd: 0.0, duration_s: 0.0, ..Default::default() },
        ];
        let text = usage_text(&groups, 30, UsageBy::Project, false);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Últimos 30 dias: US$ 1.2500 · 5 tarefa(s) · 1 falha(s) · 1h02m de execução");
        assert_eq!(lines[2], "PROJETO       CUSTO  TAREFAS  FALHAS  TEMPO");
        assert_eq!(lines[3], format!("web      US$ 1.0000        3       1  1h01m  {}", "█".repeat(20)));
        assert_eq!(lines[4], format!("mono     US$ 0.2500        1       0    30s  {}", "█".repeat(5)));
        assert_eq!(lines[5], "grátis   US$ 0.0000        1       0     0s");
        assert_eq!(strip(&usage_text(&groups, 30, UsageBy::Project, true)), text);
        assert!(usage_text(&[], 1, UsageBy::Agent, false).starts_with("Hoje: US$ 0.0000 · 0 tarefa(s)"));
    }

    #[test]
    fn lista_de_modelos_mostra_agent_projeto_e_prompt() {
        let projects = [project(1, "mono", "/w/mono")];
        let tpl = |n: u128, name: &str, project_id: Option<u128>, model: Option<&str>| TaskTemplate {
            id: Uuid::from_u128(n << 96),
            input: TemplateInput {
                name: name.into(),
                agent: AgentKind::Codex,
                prompt: "rode os\ntestes".into(),
                project_id: project_id.map(Uuid::from_u128),
                preset_id: None,
                role: None,
                model: model.map(Into::into),
                effort: None,
                autonomy: Default::default(),
                isolated: false,
            },
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        let list = [tpl(0xab, "testes", Some(1), Some("gpt-5")), tpl(0xcd, "x", Some(9), None)];
        let text = templates_text(&list, &projects, &[], false);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "NOME    AGENT          PROJETO    ID        PROMPT");
        assert_eq!(lines[1], "testes  Codex · gpt-5  mono       000000ab  rode os testes");
        assert_eq!(lines[2], "x       Codex          (apagado)  000000cd  rode os testes");
        assert!(templates_text(&[], &[], &[], false).starts_with("nenhum modelo"));
    }

    #[test]
    fn linha_do_projeto_mostra_pausa_e_teto() {
        let mut project: av_core::Project = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::new_v4(), "name": "app", "path": "/w/app", "created_at": "2026-11-24T00:00:00Z"
        }))
        .unwrap();
        assert_eq!(project_line(&project, false), "app  /w/app");
        project.paused = true;
        assert_eq!(project_line(&project, false), "app  /w/app  [pausado]");
        project.check = Some("custom".into());
        project.check_command = Some("pnpm test".into());
        assert_eq!(project_line(&project, false), "app  /w/app  [pausado, suíte: pnpm test]");

        let group: av_core::model::DeliveryGroup = serde_json::from_value(serde_json::json!({
            "agent": "codex", "model": null, "delivered": 5, "accepted": 4, "first_try": 3, "returned": 2,
            "checks": 4, "checks_first": 1, "reviews": 0, "reviews_approved": 0, "accepted_cost": 6.0,
        })).unwrap();
        let text = deliveries(&project, &[group], 30, false);
        assert!(text.starts_with("app: entregas planejadas dos últimos 30 dias (suíte: pnpm test)\n"), "{text}");
        let line = text.lines().find(|line| line.starts_with("Codex")).unwrap();
        assert_eq!(line.split_whitespace().skip(1).collect::<Vec<_>>(), ["padrão", "5", "4", "3/4", "2", "1/4", "-", "US$", "1.50"]);
        assert!(deliveries(&project, &[], 7, false).contains("nenhuma tarefa planejada"));
    }

    #[test]
    fn ps_marca_a_causa_da_falha() {
        let mut t: Task = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "agent": "codex", "prompt": "corrigir o login", "cwd": "/p", "status": "failed",
            "created_at": "2026-11-24T00:00:00Z", "started_at": null, "finished_at": null, "exit_code": 1,
            "session_id": null, "cost_usd": null, "summary": null, "retry_of": null, "failure": "rate_limit"
        }))
        .unwrap();
        assert_eq!(ps_prompt(&t, 60), "[limite] corrigir o login");
        t.status = av_core::TaskStatus::Completed;
        assert_eq!(ps_prompt(&t, 60), "corrigir o login");
    }

    #[test]
    fn causa_da_falha_diz_o_que_fazer() {
        assert!(failure_hint(av_core::FailureKind::RateLimit).contains("mais tarde"));
        assert!(failure_hint(av_core::FailureKind::Timeout).contains("--timeout"));
    }
}

// ------------------------------------------------------------------ plugins (`av plugin`)

/// Estado do plugin (`status` de `GET /api/plugins`) em português.
fn plugin_status_text(status: &str) -> &str {
    match status {
        "invalid" => "inválido",
        "disabled" => "desligado",
        "needs_approval" => "precisa de aprovação",
        "enabled" => "ligado",
        other => other,
    }
}

/// Estado de execução (`runtime`) em português.
fn plugin_runtime_text(runtime: &str) -> &str {
    match runtime {
        "not_started" => "não iniciado",
        "starting" => "iniciando",
        "running" => "rodando",
        "blocked" => "bloqueado",
        "crashed" => "caiu",
        "stopped" => "parado",
        other => other,
    }
}

fn plugin_autonomy_text(autonomy: &str) -> &str {
    match autonomy {
        "read_only" => "só leitura",
        // `edit` e `ask`: nomes de antes da ADR 0050, num manifesto antigo.
        "full" | "edit" | "ask" => "total (sem sandbox nem aprovações)",
        other => other,
    }
}

/// Uma linha por plugin: id, versão, estado e, ligado, o estado de execução; o motivo quando há um.
pub fn plugin_line(p: &crate::plugin::PluginEntry, color: bool) -> String {
    let version = p.manifest.as_ref().map(|m| m.version.as_str()).unwrap_or("-");
    let status = plugin_status_text(&p.status);
    let status = match (color, p.status.as_str()) {
        (false, _) => status.to_owned(),
        (true, "enabled") => status.green().to_string(),
        (true, "invalid" | "needs_approval") => status.red().to_string(),
        (true, _) => status.dimmed().to_string(),
    };
    let digest = p.digest.as_deref().map(av_daemon::plugin_dev::short_digest).unwrap_or_else(|| "-".into());
    let mut line = format!("{:<20} {:<10} {digest:<19} {status}", p.id, version);
    if p.status == "enabled" {
        line.push_str(&format!(" · {}", plugin_runtime_text(&p.runtime)));
    }
    let reason = match p.status.as_str() {
        "invalid" => p.error.clone(),
        "needs_approval" if !p.changes.is_empty() => Some(format!("mudou: {}", p.changes.join(", "))),
        "enabled" => p.runtime_reason.clone(),
        _ => None,
    };
    if let Some(reason) = reason {
        line.push_str(&format!(": {}", reason.replace('\n', " ")));
    }
    if p.content_changed {
        line.push_str(" (o conteúdo mudou desde a aprovação)");
    }
    line
}

/// `av plugin ls`.
pub fn plugins_text(list: &[crate::plugin::PluginEntry], color: bool) -> String {
    list.iter().map(|p| format!("{}\n", plugin_line(p, color))).collect()
}

fn capability_text(name: &str) -> &str {
    match name {
        "work_items" => "itens de trabalho",
        "pulls" => "pull requests e CI",
        "repo_status" => "estado do repositório",
        "links" => "vínculos da conversa",
        "account" => "teste de conexão",
        other => other,
    }
}

/// O que o plugin pede, antes de ligar: rede, cada escopo com a descrição, a autonomia máxima (com o
/// aviso de que pode executar código), o comando e o que oferece. `changes`: o que mudou desde a última
/// aprovação.
pub fn plugin_permissions(m: &crate::plugin::ManifestView, changes: &[String], scopes: &[(&str, &str)]) -> String {
    plugin_permissions_for_host(m, changes, scopes, false)
}

pub fn plugin_permissions_for_host(m: &crate::plugin::ManifestView, changes: &[String], scopes: &[(&str, &str)], windows: bool) -> String {
    let mut out = format!("{} ({}) {}\n", m.name, m.id, m.version);
    if let Some(description) = &m.description {
        for line in description.lines() {
            out.push_str(&format!("  {line}\n"));
        }
    }
    if !changes.is_empty() {
        out.push_str(&format!("Mudou desde a última aprovação: {}\n", changes.join(", ")));
    }
    let p = &m.permissions;
    if windows {
        out.push_str("Rede: sem restrição pelo AV\n");
    } else {
        out.push_str(&format!("Rede: {}\n", if p.network { "ligada (a internet, a rede local e os serviços desta máquina)" } else { "desligada" }));
    }
    if p.scopes.is_empty() {
        out.push_str("Escopos da API: nenhum\n");
    } else {
        out.push_str("Escopos da API:\n");
        for scope in &p.scopes {
            let description = scopes.iter().find(|(name, _)| name == scope).map(|(_, d)| *d).unwrap_or("escopo desconhecido");
            out.push_str(&format!("  {scope}: {description}\n"));
        }
    }
    if let Some(autonomy) = &p.max_autonomy {
        out.push_str(&format!("Autonomia máxima das tarefas que ele cria: {}\n", plugin_autonomy_text(autonomy)));
    }
    if p.scopes.iter().any(|s| matches!(s.as_str(), "tasks:write" | "workflows:run")) {
        out.push_str(&format!(
            "Atenção: este plugin pode executar código. As tarefas que ele cria rodam agents fora do sandbox, com até \"{}\".\n",
            plugin_autonomy_text(p.max_autonomy.as_deref().unwrap_or("read_only"))
        ));
    }
    let c = &m.contributes;
    let mut offers = Vec::new();
    if c.events {
        offers.push("recebe as mudanças das tarefas".to_owned());
    }
    if c.tools {
        offers.push("ferramentas para os agents".to_owned());
    }
    if let Some(w) = &c.work_items {
        offers.push(format!("fonte de work items ({})", w.label));
    } else if let Some(p) = &m.provides {
        let list: Vec<&str> = p.capabilities.iter().map(|c| capability_text(c)).collect();
        offers.push(format!("integração com {} ({})", p.label, list.join(", ")));
    }
    out.push_str(&format!("Oferece: {}\n", if offers.is_empty() { "nada além de rodar".to_owned() } else { offers.join("; ") }));
    let mode = if windows { "sem sandbox" } else { "no sandbox" };
    out.push_str(&format!("Comando ({mode}): {}\n", m.command.join(" ")));
    out
}

/// `av plugin enable`: as ações de interface do manifesto que ficam liberadas ao ligar (`granted`), de
/// `declared` no total.
pub fn plugin_granted_actions(granted: &[crate::plugin::ActionView], declared: usize) -> String {
    if declared == 0 {
        return String::new();
    }
    if granted.is_empty() {
        return "Onde aparece no app: nada liberado agora (libere depois com `av plugin extensions`)\n".to_owned();
    }
    let mut out = "Onde aparece no app (liberado ao ligar; tire com --no-actions):\n".to_owned();
    for action in granted {
        out.push_str(&format!("  {} ({})\n", action.label, plugin_location_text(&action.location)));
    }
    out
}

fn plugin_location_text(location: &str) -> &str {
    match location {
        "screen" => "tela própria",
        "dashboard" => "visão geral",
        "chat" => "painel na conversa",
        "message" => "menu da mensagem",
        "palette" => "paleta de comandos",
        "task" => "menu da tarefa",
        "project" => "menu do projeto",
        "file" => "menu do arquivo",
        "session" => "menu da sessão",
        other => other,
    }
}

/// `av plugin validate`.
pub fn plugin_validation(v: &av_daemon::plugin_dev::Validation, color: bool) -> String {
    let ok = |text: &str| if color { format!("{} {text}", "✔".green()) } else { format!("ok: {text}") };
    let fail = |text: &str| if color { format!("{} {text}", "✘".red()) } else { format!("erro: {text}") };
    let mut out = format!("{}\n", v.dir.display());
    if let Some(error) = &v.error {
        out.push_str(&format!("{}\n", fail(&format!("manifesto inválido: {error}"))));
    }
    if let Some(manifest) = &v.manifest {
        out.push_str(&format!("{}\n", ok("manifesto e esquema das configurações válidos")));
        let view = crate::plugin::ManifestView::from_manifest(manifest);
        for line in plugin_permissions(&view, &[], av_daemon::plugin_dev::scope_descriptions()).lines() {
            out.push_str(&format!("  {line}\n"));
        }
    }
    if let Some(interpreter) = &v.interpreter {
        let path = interpreter.path.display();
        let from = if interpreter.from == "shebang" { " (da linha #!)" } else { "" };
        match &interpreter.refused {
            None => out.push_str(&format!("{}\n", ok(&format!("o sandbox aceita o executável {path}{from}")))),
            Some(reason) => {
                out.push_str(&format!("{}\n", fail(&format!("o sandbox recusa o executável{from}: {reason}"))));
                if let Some(hint) = &interpreter.hint {
                    out.push_str(&format!("  {hint}\n"));
                }
            }
        }
    }
    for warning in &v.warnings {
        out.push_str(&format!("aviso: {warning}\n"));
    }
    out
}

/// Uma linha do log do plugin, na hora local.
pub fn plugin_log_line(l: &crate::plugin::PluginLogLine, color: bool) -> String {
    let at = l.at.with_timezone(&Local).format("%H:%M:%S");
    let level = l.level.as_deref().map(|level| format!(" {level}")).unwrap_or_default();
    let head = format!("{at} [{}]{level}", l.stream);
    let head = if color { head.dimmed().to_string() } else { head };
    format!("{head} {}", l.line)
}

/// `av plugin config get`: os valores e o que cada campo aceita.
pub fn plugin_config_text(c: &crate::plugin::PluginConfig) -> String {
    let Some(schema) = &c.schema else { return "este plugin não tem configurações\n".into() };
    let mut out = String::new();
    for field in &schema.fields {
        let value = c.values.get(&field.key).map(|v| match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        });
        let accepts = match field.kind.as_str() {
            "select" => field.options.iter().map(|o| o.value.as_str()).collect::<Vec<_>>().join(" | "),
            "boolean" => "true | false".into(),
            other => other.to_owned(),
        };
        out.push_str(&format!("{} = {}   ({}; {accepts})\n", field.key, value.as_deref().unwrap_or("(vazio)"), field.label));
        if let Some(description) = &field.description {
            out.push_str(&format!("    {}\n", description.replace('\n', " ")));
        }
    }
    out
}

/// `av plugin check --run`: cada passo, a saída de erro e o que o plugin registrou.
pub fn plugin_check_report(r: &av_daemon::plugin_dev::CheckReport, color: bool) -> String {
    let mut out = String::from("no sandbox:\n");
    for step in &r.steps {
        let mark = match (color, step.ok) {
            (true, true) => "✔".green().to_string(),
            (true, false) => "✘".red().to_string(),
            (false, true) => "ok:".to_owned(),
            (false, false) => "erro:".to_owned(),
        };
        out.push_str(&format!("{mark} {} ({} ms): {}\n", step.name, step.millis, step.detail));
    }
    if !r.log.is_empty() {
        out.push_str("log do plugin:\n");
        for line in &r.log {
            out.push_str(&format!("  {line}\n"));
        }
    }
    if !r.stderr.is_empty() {
        out.push_str("saída de erro:\n");
        for line in &r.stderr {
            out.push_str(&format!("  {line}\n"));
        }
    }
    out
}

/// Depois de copiar para a pasta dos plugins (`av plugin dev`, `av plugin install`).
pub fn plugin_installed(i: &av_daemon::plugin_dev::Installed) -> String {
    let mut out = format!("{} {} instalado em {} ({} arquivos)\n", i.manifest.id, i.manifest.version, i.dir.display(), i.files);
    match &i.replaced {
        Some(changes) if changes.is_empty() => out.push_str("substituiu o instalado; o manifesto é o mesmo\n"),
        Some(changes) => {
            out.push_str("substituiu o instalado; mudou no manifesto:\n");
            for change in changes {
                out.push_str(&format!("  {change}\n"));
            }
        }
        None => {}
    }
    if i.kept_data {
        out.push_str("a pasta data do instalado foi mantida\n");
    }
    if !i.skipped.is_empty() {
        out.push_str(&format!("ficou de fora: {}\n", i.skipped.join("; ")));
    }
    out
}

#[cfg(test)]
mod plugin_tests {
    use super::*;
    use crate::plugin::{ManifestView, PluginConfig, PluginEntry, PluginLogLine};
    use serde_json::json;

    fn manifest() -> ManifestView {
        serde_json::from_value(json!({
            "id": "fluxo", "name": "Fluxo", "version": "0.2.0", "description": "Move as tarefas.",
            "command": ["bin/plugin", "--stdio"],
            "contributes": { "events": true, "tools": true, "work_items": { "label": "Jira" } },
            "permissions": { "network": false, "scopes": ["tasks:read", "tasks:write"], "max_autonomy": "edit" }
        }))
        .unwrap()
    }

    fn entry(status: &str, runtime: &str) -> PluginEntry {
        serde_json::from_value(json!({
            "id": "fluxo", "status": status, "dir": "/p/fluxo", "manifest": manifest(), "enabled": status == "enabled",
            "digest": format!("sha256:{}", "ab".repeat(32)),
            "changes": if status == "needs_approval" { json!(["network"]) } else { json!([]) },
            "runtime": runtime, "runtime_reason": if runtime == "blocked" { json!("sandbox indisponível") } else { json!(null) },
            "approved": { "network": false }
        }))
        .unwrap()
    }

    #[test]
    fn permissoes_mostram_cada_escopo_a_autonomia_e_o_aviso_de_codigo() {
        let text = plugin_permissions(&manifest(), &["scopes".into()], &[("tasks:read", "Ler tarefas"), ("tasks:write", "Criar tarefas")]);
        assert!(text.starts_with("Fluxo (fluxo) 0.2.0\n  Move as tarefas.\n"), "{text}");
        assert!(text.contains("Mudou desde a última aprovação: scopes\n"));
        assert!(text.contains("Rede: desligada\n"));
        assert!(text.contains("  tasks:read: Ler tarefas\n  tasks:write: Criar tarefas\n"));
        assert!(text.contains("Autonomia máxima das tarefas que ele cria: total (sem sandbox nem aprovações)\n"));
        assert!(text.contains("pode executar código"));
        assert!(text.contains("Oferece: recebe as mudanças das tarefas; ferramentas para os agents; fonte de work items (Jira)\n"));
        assert!(text.ends_with("Comando (no sandbox): bin/plugin --stdio\n"));

        let mut m = manifest();
        m.permissions = Default::default();
        m.contributes = Default::default();
        m.provides = Some(crate::plugin::ProvidesView { label: "GitLab".into(), capabilities: vec!["work_items".into(), "pulls".into()] });
        assert!(plugin_permissions(&m, &[], &[]).contains("Oferece: integração com GitLab (itens de trabalho, pull requests e CI)\n"));
        m.provides = None;
        let text = plugin_permissions(&m, &[], &[]);
        assert!(text.contains("Escopos da API: nenhum\n") && text.contains("Oferece: nada além de rodar\n"));
        assert!(!text.contains("executar código") && !text.contains("Autonomia"));

        // `workflows:run` também executa código e precisa exibir o aviso.
        let mut wf = manifest();
        wf.permissions.scopes = vec!["workflows:run".into()];
        wf.permissions.max_autonomy = Some("full".into());
        let text = plugin_permissions(&wf, &[], &[("workflows:run", "Rodar workflows")]);
        assert!(text.contains("pode executar código"), "{text}");
        assert!(text.contains("total (sem sandbox nem aprovações)"), "{text}");
    }

    #[test]
    fn acoes_liberadas_ao_ligar_mostram_onde_aparecem() {
        let acao = |id: &str, label: &str, location: &str| crate::plugin::ActionView { id: id.into(), label: label.into(), location: location.into() };
        let todas = [acao("agenda", "Meus TODOs", "screen"), acao("capture", "Criar TODO", "palette")];
        let text = plugin_granted_actions(&todas, 2);
        assert!(text.contains("  Meus TODOs (tela própria)\n  Criar TODO (paleta de comandos)\n"), "{text}");
        assert!(plugin_granted_actions(&[], 2).contains("nada liberado"));
        assert_eq!(plugin_granted_actions(&[], 0), "");
    }

    #[test]
    fn linha_do_plugin_com_estado_e_motivo() {
        assert_eq!(plugin_line(&entry("disabled", "not_started"), false), "fluxo                0.2.0      sha256:abababababab desligado");
        assert_eq!(plugin_line(&entry("enabled", "running"), false), "fluxo                0.2.0      sha256:abababababab ligado · rodando");
        let mut changed = entry("enabled", "running");
        changed.content_changed = true;
        assert!(plugin_line(&changed, false).ends_with("ligado · rodando (o conteúdo mudou desde a aprovação)"));
        assert!(plugin_line(&entry("enabled", "blocked"), false).ends_with("ligado · bloqueado: sandbox indisponível"));
        assert!(plugin_line(&entry("needs_approval", "not_started"), false).ends_with("precisa de aprovação: mudou: network"));
        let mut invalid = entry("invalid", "not_started");
        invalid.manifest = None;
        invalid.error = Some("api\nerrada".into());
        invalid.digest = None;
        assert_eq!(plugin_line(&invalid, false), "fluxo                -          -                   inválido: api errada");
        // O que a CLI não usa continua no `--json`.
        assert_eq!(serde_json::to_value(entry("enabled", "running")).unwrap()["approved"], json!({ "network": false }));
    }

    #[test]
    fn configuracao_mostra_valor_e_o_que_o_campo_aceita() {
        let config: PluginConfig = serde_json::from_value(json!({
            "schema": { "fields": [
                { "key": "board", "label": "Quadro", "type": "select", "options": [{ "value": "a", "label": "A" }, { "value": "b", "label": "B" }] },
                { "key": "dry", "label": "Simular", "type": "boolean", "description": "Não faz nada." },
                { "key": "prefix", "label": "Prefixo", "type": "text" }
            ]},
            "values": { "board": "a", "dry": false }
        }))
        .unwrap();
        assert_eq!(
            plugin_config_text(&config),
            "board = a   (Quadro; a | b)\ndry = false   (Simular; true | false)\n    Não faz nada.\nprefix = (vazio)   (Prefixo; text)\n"
        );
        assert_eq!(plugin_config_text(&PluginConfig { schema: None, values: Default::default() }), "este plugin não tem configurações\n");
    }

    #[test]
    fn linha_do_log_com_fluxo_e_nivel() {
        let line = PluginLogLine { at: Utc::now(), stream: "plugin".into(), level: Some("warn".into()), line: "cuidado".into() };
        assert!(plugin_log_line(&line, false).ends_with(" [plugin] warn cuidado"));
        let line = PluginLogLine { level: None, stream: "stderr".into(), ..line };
        assert!(plugin_log_line(&line, false).ends_with(" [stderr] cuidado"));
    }

    #[test]
    fn relatorio_do_check_e_da_instalacao() {
        let report: av_daemon::plugin_dev::CheckReport = serde_json::from_value(json!({
            "steps": [
                { "name": "initialize", "ok": true, "detail": "respondeu", "millis": 12 },
                { "name": "shutdown", "ok": false, "detail": "não saiu", "millis": 2000 }
            ],
            "stderr": ["no ar"], "log": ["[info] oi"]
        }))
        .unwrap();
        assert_eq!(
            plugin_check_report(&report, false),
            "no sandbox:\nok: initialize (12 ms): respondeu\nerro: shutdown (2000 ms): não saiu\nlog do plugin:\n  [info] oi\nsaída de erro:\n  no ar\n"
        );
    }

    #[test]
    fn validacao_mostra_o_erro_ou_o_que_o_plugin_pede() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("fluxo");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin/plugin"), "#!/bin/sh\n").unwrap();
        std::fs::write(dir.join("plugin.toml"), "id = \"fluxo\"\nname = \"Fluxo\"\nversion = \"1\"\napi = 9\ncommand = [\"bin/plugin\"]\n").unwrap();
        let text = plugin_validation(&av_daemon::plugin_dev::validate(&dir), false);
        assert!(text.contains("erro: manifesto inválido: `api` = 9"), "{text}");

        std::fs::write(dir.join("plugin.toml"), "id = \"fluxo\"\nname = \"Fluxo\"\nversion = \"1\"\napi = 1\ncommand = [\"bin/plugin\"]\n").unwrap();
        let text = plugin_validation(&av_daemon::plugin_dev::validate(&dir), false);
        assert!(text.contains("ok: manifesto e esquema das configurações válidos\n"), "{text}");
        assert!(text.contains("  Comando (no sandbox): bin/plugin\n"), "{text}");
        #[cfg(target_os = "linux")]
        assert!(text.contains("ok: o sandbox aceita o executável"), "{text}");
    }
}
