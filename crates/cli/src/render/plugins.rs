//! `av plugin`: catálogo, permissões, validação e log.

use av_core::packages::{self, StorePackage};
use chrono::Local;
use owo_colors::OwoColorize;

/// Os plugins da loja, um por linha, com o id que o `install-official` aceita.
pub fn plugin_catalog(offered: &[StorePackage]) -> String {
    let mut out = String::new();
    for package in offered {
        let Some(plugin) = packages::plugin_of(&package.items) else { continue };
        let state = match (&package.needs_app, &package.installed) {
            (Some(version), _) => format!("  (pede o agent-vision {version} ou mais novo)"),
            (None, Some(version)) if package.update => format!("  (instalado: {version}, há versão nova)"),
            (None, Some(_)) => "  (instalado)".to_owned(),
            (None, None) => String::new(),
        };
        out.push_str(&format!("{}  {}  {}  {}{state}\n", plugin.id, package.version, package.name.pt, package.summary.pt));
    }
    if out.is_empty() {
        out.push_str("nenhum plugin na loja\n");
    }
    out
}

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
        "git_auth" => "login do git",
        "code_insights" => "análise do código",
        "account" => "teste de conexão",
        "models" => "benchmarks e preços de modelos",
        "speech" => "reconhecimento de fala",
        "context_items" => "itens para o `@` da conversa",
        "review_checks" => "conferência das mudanças de uma tarefa, que recebe o diff",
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
    if p.scopes.iter().any(|s| s == "services:control") {
        out.push_str("Atenção: este plugin sobe, para e reinicia os serviços que você cadastrou, com o comando salvo em cada um.\n");
    }
    if !m.secrets.is_empty() {
        let list: Vec<&str> = m.secrets.iter().map(|s| s.label.as_str()).collect();
        out.push_str(&format!("Segredos que você preenche, só para ele: {}\n", list.join(", ")));
    }
    if !m.http.is_empty() {
        let list: Vec<&str> = m.http.iter().map(|s| s.host.as_str()).collect();
        out.push_str(&format!("Sites que o agent-vision chama por ele: {}\n", list.join(", ")));
    }
    let c = &m.contributes;
    let mut offers = Vec::new();
    if c.events {
        offers.push("recebe as mudanças das tarefas".to_owned());
    }
    if c.tools {
        offers.push("ferramentas para os agents".to_owned());
    }
    let names = |list: &[crate::plugin::LabelView]| list.iter().map(|v| v.label.as_str()).collect::<Vec<_>>().join(", ");
    if !c.triggers.is_empty() {
        offers.push(format!("eventos que podem disparar os bots em que você os escolher ({})", names(&c.triggers)));
    }
    if !c.chat_commands.is_empty() {
        offers.push(format!("comandos da conversa, que só você roda ({})", names(&c.chat_commands)));
    }
    if !c.connections.is_empty() {
        offers.push(format!("conexões sugeridas ({})", names(&c.connections)));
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
        "task_details" => "detalhes da tarefa",
        "composer_toolbar" => "barra do campo de mensagem",
        "composer_chip" => "acima do campo de mensagem",
        "chat_header" => "cabeçalho da conversa",
        "chat_banner" => "faixa no topo da conversa",
        "turn_footer" => "rodapé de cada resposta",
        "settings_section" => "página nas configurações",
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
