//! `av usage`: grupos, totais e barras.

use owo_colors::OwoColorize;

use super::{duration_text, paint, table};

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
    /// A pasta do projeto, que separa dois de mesmo nome.
    #[serde(skip)]
    pub(super) path: Option<String>,
    #[serde(skip)]
    pub(super) counted: std::collections::HashSet<String>,
    #[serde(skip)]
    pub(super) failed_ids: std::collections::HashSet<String>,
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

/// Soma as linhas do daemon por projeto, agent ou modelo; o mais caro primeiro. Projetos diferentes de mesmo nome saem
/// separados, com a pasta.
pub fn usage_groups(rows: &[av_core::UsageRow], by: UsageBy, projects: &[av_core::Project]) -> Vec<UsageGroup> {
    let mut groups: Vec<UsageGroup> = Vec::new();
    for row in rows {
        let (name, path) = match by {
            UsageBy::Project => {
                let (name, path) = match &row.project {
                    Some(project) => (project.label.clone(), project.path.clone()),
                    None => project_for(&row.cwd, projects).map(|p| (p.name.clone(), p.path.clone())).unzip(),
                };
                (name.unwrap_or_else(|| "(fora de projetos)".into()), path)
            }
            UsageBy::Agent => (usage_agent_label(row), None),
            UsageBy::Model => match &row.model {
                Some(m) => (m.clone(), None),
                None => (format!("(padrão do {})", usage_agent_label(row)), None),
            },
        };
        let idx = match groups.iter().position(|g| g.name == name && g.path == path) {
            Some(i) => i,
            None => {
                groups.push(UsageGroup { name, path, ..Default::default() });
                groups.len() - 1
            }
        };
        groups[idx].add_row(row);
    }
    let names: Vec<String> = groups.iter().map(|g| g.name.clone()).collect();
    for group in &mut groups {
        if let Some(path) = &group.path
            && names.iter().filter(|name| **name == group.name).count() > 1
        {
            group.name = format!("{} ({path})", group.name);
        }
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
