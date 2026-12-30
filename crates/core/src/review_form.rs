//! A ficha da revisão: o que o revisor de uma worktree responde em campos, e não só em texto ([`FINISH_REVIEW`]).
//!
//! - **É uma ferramenta, e não um JSON na resposta:** o erro volta na mesma hora para o agent corrigir, a resposta final
//!   continua um texto para a pessoa, e as quatro CLIs a recebem pelo mesmo caminho.
//! - **Vale a última ficha do turno** (`Manager::finish_review`). Sem ficha, vale a última linha da resposta
//!   ([`APPROVED`] ou [`CHANGES`]), para o revisor que não alcançou a ferramenta.
//! - **Aprovar é sem ressalvas:** com achado grave ou médio a ficha é recusada; os leves entram como sugestão.
//! - O texto vem do modelo: vai cortado para as telas e para a coordenadora, sempre como dado.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::orchestration::{Param, ParamKind, Tool};

/// O veredito na última linha da resposta, para quem não registrou a ficha.
pub const APPROVED: &str = "AV_APPROVED";
pub const CHANGES: &str = "AV_CHANGES";

const MAX_FINDINGS: usize = 50;
const MAX_CHECKED: usize = 20;
const MAX_TEXT: usize = 1000;
const MAX_PATH: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum ReviewSeverity {
    High,
    Medium,
    Low,
}

impl ReviewSeverity {
    /// O valor no banco, igual ao do JSON.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::High => "grave",
            Self::Medium => "média",
            Self::Low => "leve",
        }
    }
}

/// Um problema que o revisor achou.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ReviewFinding {
    pub severity: ReviewSeverity,
    pub problem: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub fix: Option<String>,
}

impl ReviewFinding {
    /// O achado em texto, para quem delegou.
    pub(crate) fn note(&self) -> String {
        let place = match (&self.file, self.line) {
            (Some(file), Some(line)) => format!("`{file}:{line}` "),
            (Some(file), None) => format!("`{file}` "),
            _ => String::new(),
        };
        let fix = self.fix.as_deref().map(|fix| format!("\nConserto sugerido: {fix}")).unwrap_or_default();
        format!("{place}{}{fix}", self.problem)
    }
}

/// O resultado de uma revisão.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct ReviewForm {
    pub approved: bool,
    /// Os mais graves primeiro.
    #[serde(default)]
    pub findings: Vec<ReviewFinding>,
    /// O que o revisor conferiu, nas palavras dele.
    #[serde(default)]
    pub checked: Vec<String>,
}

/// Só quem revisa a worktree de outra tarefa a recebe (`TaskSpec::review_of`), com a `changes`.
pub const FINISH_REVIEW: Tool = Tool {
    name: "finish_review",
    doc: "Registra o resultado da sua revisão. Chame uma vez, no fim, antes da resposta final: é isto que aprova a entrega ou a \
          devolve. `approved` só sem problema grave nem médio. Para corrigir a ficha, chame de novo: vale a última. A resposta \
          final continua em texto, para uma pessoa ler.",
    params: &[
        Param { name: "approved", kind: ParamKind::Flag, required: true, doc: "`true` se a entrega pode seguir como está." },
        Param {
            name: "findings",
            kind: ParamKind::Objects(FINDING),
            required: false,
            doc: "Os problemas, um por item. Obrigatório quando `approved` é `false`.",
        },
        Param {
            name: "checked",
            kind: ParamKind::TextList,
            required: true,
            doc: "O que você conferiu de verdade: o comando que rodou e o resultado, ou os arquivos que leu.",
        },
    ],
};

/// Os campos de um achado.
const FINDING: &[Param] = &[
    Param { name: "severity", kind: ParamKind::Text, required: true, doc: "`high` (quebra algo ou não faz o que foi pedido), `medium` (precisa de conserto) ou `low` (sugestão)." },
    Param { name: "problem", kind: ParamKind::Text, required: true, doc: "O problema e quando ele aparece." },
    Param { name: "file", kind: ParamKind::Text, required: false, doc: "O arquivo, a partir da raiz do projeto." },
    Param { name: "line", kind: ParamKind::Number, required: false, doc: "A linha, na versão nova do arquivo." },
    Param { name: "fix", kind: ParamKind::Text, required: false, doc: "Como consertar, em poucas palavras." },
];

/// Um achado na hora em que é confirmado (ADR 0093), para a subtarefa cujo resultado alguém espera
/// ([`crate::Manager::uses_findings`]).
pub const REPORT_FINDING: Tool = Tool {
    name: "report_finding",
    doc: "Manda a quem delegou você um problema que você acabou de confirmar, sem parar o trabalho: ele começa a corrigir enquanto \
          você continua. Numa revisão ou caça a bugs, chame uma vez por problema, assim que tiver certeza, sem juntar para o fim. \
          Só o que você conferiu: suspeita não. O resultado final continua completo, com estes problemas também. Não espere resposta.",
    params: FINDING,
};

/// Orientação do servidor MCP junto com [`REPORT_FINDING`].
pub const FINDING_INSTRUCTIONS: &str = "Mande cada problema com `report_finding` assim que o confirmar, sem juntar para o fim: quem \
delegou já começa a corrigir. Se um arquivo mudar enquanto você revisa, é a correção chegando: confira a versão nova.";

/// O que o prompt de uma revisão diz sobre como terminar.
pub fn how_to_finish() -> String {
    format!(
        "Para terminar, registre o resultado com a ferramenta `finish_review` (aprovada ou não, os problemas e o que você conferiu) e \
         depois responda em texto. Só se você não tiver essa ferramenta, termine a resposta com uma linha só: {APPROVED} se aprova sem \
         ressalvas, {CHANGES} se algo precisa mudar."
    )
}

fn text(value: &Value, max: usize) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.chars().take(max).collect())
}

/// Lê um achado: um item de `findings` ou os argumentos de [`REPORT_FINDING`].
pub fn finding(item: &Value) -> Result<ReviewFinding, String> {
    let severity = serde_json::from_value(item["severity"].clone()).map_err(|_| "`severity` precisa ser `high`, `medium` ou `low`")?;
    let problem = text(&item["problem"], MAX_TEXT).ok_or("falta `problem`")?;
    let line = item["line"].as_f64().filter(|n| *n >= 1.0 && *n <= f64::from(u32::MAX)).map(|n| n as u32);
    Ok(ReviewFinding { severity, problem, file: text(&item["file"], MAX_PATH), line, fix: text(&item["fix"], MAX_TEXT) })
}

/// Lê os argumentos de [`FINISH_REVIEW`]. O erro diz ao agent o que corrigir.
pub fn read(args: &Value) -> Result<ReviewForm, String> {
    let approved = args["approved"].as_bool().ok_or("`approved` precisa ser `true` ou `false`")?;
    // Alguns modelos mandam a lista como texto JSON.
    let parsed = args["findings"].as_str().map(serde_json::from_str::<Value>);
    let list = match parsed {
        Some(Ok(value)) => value,
        Some(Err(_)) => return Err("`findings` precisa ser uma lista de objetos".into()),
        None => args["findings"].clone(),
    };
    let list = match list {
        Value::Null => Vec::new(),
        Value::Array(list) => list,
        _ => return Err("`findings` precisa ser uma lista de objetos".into()),
    };
    if list.len() > MAX_FINDINGS {
        return Err(format!("no máximo {MAX_FINDINGS} itens em `findings`: junte os parecidos"));
    }
    let mut findings = Vec::with_capacity(list.len());
    for (at, item) in list.iter().enumerate() {
        findings.push(finding(item).map_err(|e| format!("findings[{at}]: {e}"))?);
    }
    findings.sort_by_key(|f| f.severity);
    let checked: Vec<String> =
        args["checked"].as_array().into_iter().flatten().filter_map(|v| text(v, MAX_TEXT)).take(MAX_CHECKED).collect();
    if checked.is_empty() {
        return Err("diga em `checked` o que você conferiu".into());
    }
    if approved && findings.iter().any(|f| f.severity != ReviewSeverity::Low) {
        return Err("a entrega não pode ser aprovada com um problema `high` ou `medium`: use `approved: false` ou reveja a gravidade".into());
    }
    if !approved && findings.is_empty() {
        return Err("diga em `findings` o que precisa mudar, ou aprove".into());
    }
    Ok(ReviewForm { approved, findings, checked })
}

impl ReviewForm {
    /// Os problemas e os consertos em texto, um por linha, até `max` deles. Vazio sem problema.
    pub fn list(&self, max: usize) -> String {
        self.lines(max, true)
    }

    /// Só os problemas, para o aviso na conversa: o resto está na ficha.
    pub fn problems(&self, max: usize) -> String {
        self.lines(max, false)
    }

    fn lines(&self, max: usize, fixes: bool) -> String {
        let mut out = String::new();
        for finding in self.findings.iter().take(max) {
            let place = match (&finding.file, finding.line) {
                (Some(file), Some(line)) => format!(" `{file}:{line}`"),
                (Some(file), None) => format!(" `{file}`"),
                _ => String::new(),
            };
            out.push_str(&format!("\n- [{}]{place} {}", finding.severity.label(), one_line(&finding.problem)));
            if let Some(fix) = finding.fix.as_ref().filter(|_| fixes) {
                out.push_str(&format!(" Conserto: {}", one_line(fix)));
            }
        }
        if self.findings.len() > max {
            out.push_str(&format!("\n- e mais {}", self.findings.len() - max));
        }
        out
    }
}

/// Um problema por linha: o texto do modelo não abre outra, que pareceria outro item.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_ficha_diz_o_que_corrigir_e_ordena_por_gravidade() {
        let error = |args: Value| read(&args).unwrap_err();
        let checked = json!(["cargo test"]);
        assert!(error(json!({ "checked": checked })).contains("`approved`"));
        assert!(error(json!({ "approved": true })).contains("`checked`"));
        assert!(error(json!({ "approved": false, "checked": checked })).contains("`findings`"));
        assert!(error(json!({ "approved": false, "checked": checked, "findings": [{ "severity": "grave", "problem": "x" }] })).contains("findings[0]"));
        assert!(error(json!({ "approved": false, "checked": checked, "findings": [{ "severity": "low", "problem": " " }] })).contains("`problem`"));
        // Aprovar é sem ressalvas; a sugestão não impede.
        assert!(error(json!({ "approved": true, "checked": checked, "findings": [{ "severity": "medium", "problem": "x" }] })).contains("aprovada"));
        assert!(read(&json!({ "approved": true, "checked": checked, "findings": [{ "severity": "low", "problem": "x" }] })).unwrap().approved);

        // A lista também vale como texto JSON, e a linha que não é um número some.
        let findings = json!([
            { "severity": "low", "problem": "nome\nruim" },
            { "severity": "high", "problem": "perde dados", "file": "src/a.rs", "line": 7, "fix": "gravar antes" },
            { "severity": "medium", "problem": "sem teste", "file": "src/b.rs", "line": "x" },
        ]);
        let form = read(&json!({ "approved": false, "checked": checked, "findings": findings.to_string() })).unwrap();
        assert_eq!(form.list(2), "\n- [grave] `src/a.rs:7` perde dados Conserto: gravar antes\n- [média] `src/b.rs` sem teste\n- e mais 1");
        assert_eq!(form.problems(1), "\n- [grave] `src/a.rs:7` perde dados\n- e mais 2");
        assert!(form.list(9).ends_with("- [leve] nome ruim"));
    }
}
