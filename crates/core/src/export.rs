//! Exporta a conversa de uma tarefa em Markdown (`GET /api/tasks/{id}/export.md`, `av export`).

use std::fmt::Write;

use crate::model::{EventKind, MessageOrigin, MessagePart, Task, TaskEvent, attached};

/// Saída de ferramenta maior que isso é cortada: o arquivo é para ler, não para reproduzir.
const MAX_OUTPUT: usize = 4000;

/// Opções da exportação.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExportOptions {
    /// Inclui as chamadas de ferramenta e as saídas delas.
    pub tools: bool,
    /// Inclui o raciocínio que a CLI expõe.
    pub thinking: bool,
}

/// Cerca de código que não colide com crases do conteúdo.
fn fence(text: &str) -> String {
    let longest = text
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

fn code_block(out: &mut String, lang: &str, text: &str) {
    let fence = fence(text);
    let _ = writeln!(out, "{fence}{lang}\n{}\n{fence}\n", text.trim_end());
}

fn cut(text: &str) -> String {
    if text.chars().count() <= MAX_OUTPUT {
        return text.to_owned();
    }
    let head: String = text.chars().take(MAX_OUTPUT).collect();
    format!("{head}\n… (cortado)")
}

/// A pergunta respondida, o texto escrito e, numa lista, o nome do que foi junto: o conteúdo das partes é dado para o agent. É a mesma forma
/// da sessão que o app exporta (`app/src/lib/session-markdown.ts`).
fn write_message(out: &mut String, who: &str, text: &str, parts: &[MessagePart]) {
    let _ = writeln!(out, "## {who}\n");
    for part in parts {
        if let MessagePart::Answer { question, .. } = part {
            for line in question.lines() {
                let _ = writeln!(out, "> {line}");
            }
            let _ = writeln!(out);
        }
    }
    if !text.trim().is_empty() {
        let _ = writeln!(out, "{}\n", text.trim());
    }
    for note in parts {
        if let MessagePart::AgentNote { from, body, .. } = note {
            let _ = writeln!(out, "**{from}**\n\n{}\n", body.trim());
        }
    }
    // A pergunta e o recado já foram escritos.
    let rest: Vec<MessagePart> = parts.iter().filter(|part| !matches!(part, MessagePart::Answer { .. } | MessagePart::AgentNote { .. })).cloned().collect();
    let attached = attached(&rest);
    if !attached.is_empty() {
        let _ = writeln!(out, "Foi com a mensagem:\n");
    }
    for line in &attached {
        let _ = writeln!(out, "- {}", line.replace('\n', " "));
    }
    if !attached.is_empty() {
        let _ = writeln!(out);
    }
}

/// Quem pediu, no título da mensagem.
fn who(origin: Option<MessageOrigin>, plugin: Option<&str>) -> String {
    match (origin.and_then(MessageOrigin::label), plugin) {
        (None, _) => "Você".to_owned(),
        (Some(label), Some(plugin)) => format!("{label} {plugin}"),
        (Some(label), None) => label.to_owned(),
    }
}

pub fn task_markdown(task: &Task, events: &[TaskEvent], options: ExportOptions) -> String {
    let mut out = String::new();
    // O nome que o usuário deu à tarefa vence.
    let prompt = task.spec.shown_prompt();
    let title = [&task.title, &task.spec.role]
        .into_iter()
        .find_map(|name| name.as_deref().map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned))
        .unwrap_or_else(|| prompt.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("").chars().take(80).collect());
    let _ = writeln!(out, "# {title}\n");
    let mut meta = vec![
        format!("- **Agent:** {}", task.spec.agent.label()),
        format!("- **Status:** {}", task.status.as_str()),
        format!("- **Tarefa:** `{}`", task.id),
        format!("- **Pasta:** `{}`", task.spec.cwd),
        format!("- **Criada em:** {}", task.created_at.to_rfc3339()),
    ];
    if let Some(model) = &task.spec.model {
        meta.push(format!("- **Modelo:** {model}"));
    }
    if let Some(cost) = task.cost_usd {
        meta.push(format!("- **Custo:** US$ {cost:.4}"));
    }
    if let Some(wt) = &task.worktree {
        meta.push(format!("- **Branch:** `{}`", wt.branch));
    }
    if let Some(source) = &task.spec.source {
        meta.push(format!("- **Origem:** [{}]({})", source.title, source.url));
    }
    for item in &task.spec.related {
        meta.push(format!("- **Referência:** [{}]({})", item.title, item.url));
    }
    let _ = writeln!(out, "{}\n", meta.join("\n"));

    // Tarefas antigas não gravaram a instrução inicial como evento.
    if !events.iter().any(|e| matches!(e.kind, EventKind::UserMessage { .. })) {
        write_message(&mut out, &who(task.origin, task.origin_plugin.as_deref()), &task.spec.prompt, &task.spec.parts);
    }
    let mut last_speaker = "";
    for event in events {
        match &event.kind {
            EventKind::Terminal { open } => {
                let _ = writeln!(out, "---\n\n*{}*\n", if *open { "Continuado no terminal" } else { "De volta à conversa do app" });
                last_speaker = "";
            }
            EventKind::Delivery { items, notes } => {
                let _ = writeln!(out, "## Entrega de subtarefas\n");
                for i in items {
                    let status = i.status.map_or("apagada", |s| s.as_str());
                    let _ = writeln!(out, "- `{}`: {status}", &i.child.simple().to_string()[..8]);
                    for line in i.summary.iter().flat_map(|s| s.lines()) {
                        let _ = writeln!(out, "  {line}");
                    }
                }
                for n in notes {
                    let kind = if n.severity.is_some() { "achado" } else { "aviso" };
                    let _ = writeln!(out, "- `{}` ({kind}): {}", &n.child.simple().to_string()[..8], n.text.replace('\n', "\n  "));
                }
                let _ = writeln!(out);
                last_speaker = "";
            }
            EventKind::Watched { items } => {
                let _ = writeln!(out, "## Aviso do que a conversa acompanhava\n");
                for i in items {
                    let _ = writeln!(out, "- `{}` {}: {}", &i.target.simple().to_string()[..8], i.title, i.text());
                    for line in i.summary.iter().flat_map(|s| s.lines()) {
                        let _ = writeln!(out, "  {line}");
                    }
                }
                let _ = writeln!(out);
                last_speaker = "";
            }
            EventKind::PanelRefused { problems, .. } => {
                let _ = writeln!(out, "> _O painel tinha erro, e o agent-vision pediu a correção:_");
                for problem in problems {
                    let _ = writeln!(out, "> - {problem}");
                }
                let _ = writeln!(out);
                last_speaker = "";
            }
            EventKind::ChatCommand { command, text, output, .. } => {
                let _ = writeln!(out, "> _O usuário rodou `/{command}`:_ {}", text.replace('\n', " "));
                for line in output.iter().flat_map(|o| o.lines()) {
                    let _ = writeln!(out, "> {line}");
                }
                let _ = writeln!(out);
                last_speaker = "";
            }
            EventKind::TurnNotes { notes } => {
                let _ = writeln!(out, "> _O agent-vision avisou o agent:_");
                for note in notes {
                    let _ = writeln!(out, "> - {}", note.text());
                }
                let _ = writeln!(out);
            }
            EventKind::Rewound { .. } => {
                let _ = writeln!(out, "> _A conversa voltou a uma mensagem anterior: o que veio depois dela, até aqui, saiu do contexto do agent._\n");
                last_speaker = "";
            }
            EventKind::UserMessage { text, parts, origin, plugin, attachments, author, .. } => {
                let who = author.as_ref().map_or_else(|| who(*origin, plugin.as_deref()), |author| author.label());
                write_message(&mut out, &who, text, parts);
                for a in attachments {
                    let _ = writeln!(out, "- anexo: `{}`\n", a.name);
                }
                last_speaker = "user";
            }
            EventKind::Message { text } => {
                if last_speaker != "agent" {
                    let _ = writeln!(out, "## {}\n", task.spec.agent.label());
                    last_speaker = "agent";
                }
                let _ = writeln!(out, "{}\n", crate::panels::to_text(text).trim());
            }
            EventKind::Thinking { text } if options.thinking => {
                let quoted: Vec<String> = text.trim().lines().map(|l| format!("> {l}")).collect();
                let _ = writeln!(out, "> _raciocínio_\n>\n{}\n", quoted.join("\n"));
            }
            EventKind::ToolCall { name, input, full_content, .. } if options.tools => {
                if last_speaker != "agent" {
                    let _ = writeln!(out, "## {}\n", task.spec.agent.label());
                    last_speaker = "agent";
                }
                let _ = writeln!(out, "**Ferramenta `{name}`**\n");
                let input = serde_json::to_string_pretty(input).unwrap_or_default();
                code_block(&mut out, "json", &input);
                if let Some(full) = full_content {
                    let _ = writeln!(out, "_O conteúdo do arquivo foi encurtado: tinha {} caracteres e {} linhas._\n", full.chars, full.lines);
                }
            }
            EventKind::ToolResult { output, is_error, images, .. } if options.tools => {
                let label = if *is_error { "Erro da ferramenta" } else { "Saída" };
                let _ = writeln!(out, "<details><summary>{label}</summary>\n");
                code_block(&mut out, "", &cut(output));
                for image in images {
                    let _ = writeln!(out, "- imagem: `{}`\n", image.name);
                }
                let _ = writeln!(out, "</details>\n");
            }
            EventKind::Error { message } => {
                let _ = writeln!(out, "> **Erro:** {}\n", message.trim());
            }
            EventKind::Result { is_error, cost_usd, duration_ms, .. } => {
                let mut parts = vec![if *is_error { "turno com erro".to_owned() } else { "turno concluído".to_owned() }];
                if let Some(ms) = duration_ms {
                    parts.push(format!("{:.1} s", *ms as f64 / 1000.0));
                }
                if let Some(cost) = cost_usd {
                    parts.push(format!("US$ {cost:.4}"));
                }
                let _ = writeln!(out, "_{}_\n", parts.join(" · "));
            }
            _ => {}
        }
    }
    if let Some(summary) = task.summary.as_deref().filter(|s| !s.trim().is_empty()) {
        let _ = writeln!(out, "## Resultado\n\n{}\n", crate::panels::to_text(summary).trim());
    }
    out.trim_end().to_owned() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task() -> Task {
        serde_json::from_value(serde_json::json!({
            "id": "11111111-2222-3333-4444-555555555555", "agent": "claude_code", "prompt": "liste os arquivos",
            "cwd": "/p", "role": "revisor", "model": "haiku", "status": "completed",
            "created_at": "2026-11-24T00:00:00Z", "started_at": null, "finished_at": null, "exit_code": 0,
            "session_id": "s1", "cost_usd": 0.05, "summary": "Há um arquivo.", "retry_of": null
        }))
        .unwrap()
    }

    fn events() -> Vec<TaskEvent> {
        [
            serde_json::json!({"type": "user_message", "text": "liste os arquivos"}),
            serde_json::json!({"type": "thinking", "text": "vou usar ls"}),
            serde_json::json!({"type": "tool_call", "id": "c1", "name": "Bash", "input": {"command": "ls ```"}}),
            serde_json::json!({"type": "tool_result", "id": "c1", "output": "a.txt", "is_error": false}),
            serde_json::json!({"type": "message", "text": "Há um arquivo."}),
            serde_json::json!({"type": "result", "text": "Há um arquivo.", "is_error": false, "cost_usd": 0.05, "duration_ms": 900}),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, mut e)| {
            e["task_id"] = serde_json::json!("11111111-2222-3333-4444-555555555555");
            e["seq"] = serde_json::json!(i + 1);
            e["ts"] = serde_json::json!("2026-11-24T00:00:01Z");
            serde_json::from_value(e).unwrap()
        })
        .collect()
    }

    #[test]
    fn exporta_conversa_com_metadados_ferramentas_e_resultado() {
        let md = task_markdown(&task(), &events(), ExportOptions { tools: true, thinking: false });
        assert!(md.starts_with("# revisor\n\n- **Agent:** Claude Code\n"));
        assert!(md.contains("- **Modelo:** haiku"));
        assert!(md.contains("## Você\n\nliste os arquivos\n"));
        assert!(md.contains("**Ferramenta `Bash`**"));
        // A cerca é maior que as crases do conteúdo.
        assert!(md.contains("````json\n{\n  \"command\": \"ls ```\"\n}\n````"));
        assert!(md.contains("<details><summary>Saída</summary>"));
        assert!(md.contains("_turno concluído · 0.9 s · US$ 0.0500_"));
        assert!(md.ends_with("## Resultado\n\nHá um arquivo.\n"));
        assert!(!md.contains("vou usar ls"));
    }

    #[test]
    fn entrega_de_subtarefas_tem_secao_propria_e_nao_fala_pelo_usuario() {
        let mut events = events();
        let delivery = |status: Option<&str>, summary: Option<&str>| serde_json::json!({
            "delivery": uuid::Uuid::nil(), "child": "ab000000-0000-0000-0000-000000000000", "status": status, "summary": summary,
        });
        let event = serde_json::json!({
            "task_id": "11111111-2222-3333-4444-555555555555", "seq": 7, "ts": "2026-11-24T00:00:01Z", "type": "delivery",
            "items": [delivery(Some("completed"), Some("um\ndois")), delivery(None, None)],
        });
        events.push(serde_json::from_value(event).unwrap());
        let md = task_markdown(&task(), &events, ExportOptions { tools: false, thinking: false });
        assert!(md.contains("## Entrega de subtarefas\n\n- `ab000000`: completed\n  um\n  dois\n- `ab000000`: apagada\n"), "{md}");
        assert_eq!(md.matches("## Você").count(), 1);
    }

    #[test]
    fn titulo_e_o_nome_dado_a_tarefa_e_senao_a_primeira_linha_escrita() {
        let options = ExportOptions { tools: false, thinking: false };
        let mut task = task();
        task.title = Some("Corrigir o login".into());
        assert!(task_markdown(&task, &[], options).starts_with("# Corrigir o login\n"));
        (task.title, task.spec.role) = (None, None);
        task.spec.prompt = "\n\n  conserte o login\nagora".into();
        assert!(task_markdown(&task, &[], options).starts_with("# conserte o login\n"));
    }

    #[test]
    fn a_mensagem_sai_com_a_pergunta_o_texto_e_o_nome_do_que_foi_junto() {
        let parts: Vec<MessagePart> = serde_json::from_value(serde_json::json!([
            { "type": "answer", "number": 1, "question": "Qual\nbanco?" },
            { "type": "agent_note", "from": "revisor", "body": "achei um erro" },
            { "type": "reference", "kind": "item", "label": "#1 Login", "text": "segredo do item" },
        ])).unwrap();
        let mut out = String::new();
        write_message(&mut out, "Você", "Postgres", &parts);
        assert_eq!(out, "## Você\n\n> Qual\n> banco?\n\nPostgres\n\n**revisor**\n\nachei um erro\n\nFoi com a mensagem:\n\n- referência: #1 Login\n\n");
    }

    #[test]
    fn sem_ferramentas_fica_so_a_conversa() {
        let md = task_markdown(&task(), &events(), ExportOptions { tools: false, thinking: true });
        assert!(!md.contains("Ferramenta"));
        assert!(md.contains("> vou usar ls"));
        assert_eq!(md.matches("## Claude Code").count(), 1);
    }
}

/// Tarefas em CSV (RFC 4180, separador `sep`), uma linha por tarefa, para planilhas.
/// Texto livre numa célula: a planilha leria como fórmula o que começa por `=`, `+`, `-` ou `@` (um prompt que é uma
/// lista, um rótulo com `+`...), e o apóstrofo diz que é texto.
pub(crate) fn csv_text(value: &str) -> String {
    if value.trim_start_matches(' ').starts_with(['=', '+', '-', '@', '\t', '\r', '\n']) { format!("'{value}") } else { value.to_owned() }
}

pub fn tasks_csv(tasks: &[Task], sep: char) -> String {
    let cell = |value: &str| {
        if value.contains(sep) || value.contains('"') || value.contains('\n') || value.contains('\r') {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value.to_owned()
        }
    };
    let decimal = |n: f64| {
        let text = format!("{n:.4}");
        if sep == ';' { text.replace('.', ",") } else { text }
    };
    let header = [
        "id", "created_at", "status", "agent", "model", "role", "prompt", "cwd", "cost_usd", "duration_s", "turns",
        "branch", "labels", "parent_id",
    ];
    let mut out = header.join(&sep.to_string());
    out.push_str("\r\n");
    for t in tasks {
        let duration = match (t.started_at, t.finished_at) {
            (Some(a), Some(b)) => decimal((b - a).num_milliseconds() as f64 / 1000.0),
            _ => String::new(),
        };
        let row = [
            t.id.to_string(),
            t.created_at.to_rfc3339(),
            t.status.as_str().to_owned(),
            t.spec.agent.as_str().to_owned(),
            csv_text(t.spec.model.as_deref().unwrap_or_default()),
            csv_text(t.spec.role.as_deref().unwrap_or_default()),
            csv_text(&t.spec.shown_prompt()),
            csv_text(&t.spec.cwd),
            t.cost_usd.map(decimal).unwrap_or_default(),
            duration,
            t.turns.to_string(),
            csv_text(t.worktree.as_ref().map(|w| w.branch.as_str()).unwrap_or_default()),
            csv_text(&t.labels.join(" ")),
            t.parent_id.map(|p| p.to_string()).unwrap_or_default(),
        ];
        out.push_str(&row.iter().map(|v| cell(v)).collect::<Vec<_>>().join(&sep.to_string()));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod csv_tests {
    use super::*;

    #[test]
    fn csv_escapa_e_usa_virgula_decimal_com_ponto_e_virgula() {
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": "11111111-2222-3333-4444-555555555555", "agent": "codex", "prompt": "linha 1\nlinha \"2\"; fim",
            "cwd": "/p", "status": "completed", "created_at": "2026-11-24T00:00:00Z", "started_at": "2026-11-24T00:00:00Z",
            "finished_at": "2026-11-24T00:01:30Z", "exit_code": 0, "session_id": null, "cost_usd": 0.5, "summary": null,
            "retry_of": null, "labels": ["bug", "ui"]
        }))
        .unwrap();
        let semi = tasks_csv(std::slice::from_ref(&task), ';');
        let mut lines = semi.split("\r\n");
        assert!(lines.next().unwrap().starts_with("id;created_at;status"));
        let row = lines.next().unwrap();
        assert!(row.contains(";\"linha 1\nlinha \"\"2\"\"; fim\";"), "{row}");
        assert!(row.contains(";0,5000;90,0000;1;"), "{row}");
        assert!(row.contains(";bug ui;"), "{row}");
        assert!(tasks_csv(&[task], ',').contains(",0.5000,90.0000,1,"));
    }

    #[test]
    fn csv_de_tarefas_nao_deixa_a_planilha_ler_texto_como_formula() {
        let task: Task = serde_json::from_value(serde_json::json!({
            "id": "11111111-2222-3333-4444-555555555555", "agent": "codex",
            "prompt": "- corrigir o login\n- rodar os testes", "role": "=HYPERLINK(\"http://x\")",
            "cwd": "/p", "status": "completed", "created_at": "2026-11-24T00:00:00Z", "started_at": null,
            "finished_at": null, "exit_code": 0, "session_id": null, "cost_usd": null, "summary": null,
            "retry_of": null, "labels": ["+urgente"]
        }))
        .unwrap();
        let row = tasks_csv(&[task], ';');
        assert!(row.contains(";\"'- corrigir o login\n- rodar os testes\";"), "{row}");
        assert!(row.contains(";\"'=HYPERLINK(\"\"http://x\"\")\";"), "{row}");
        assert!(row.contains(";'+urgente;"), "{row}");
    }
}
