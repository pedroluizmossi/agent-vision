//! Workflows nativos: um arquivo YAML com passos encadeados, cada um numa CLI, modelo e esforço próprios, com
//! entradas, dependências (`needs`) e confirmação humana.
//!
//! - [`spec`]: os tipos do formato aceito. [`parse`] lê o texto e devolve um [`Workflow`] ou a lista
//!   de problemas, cada um com código, linha e coluna.
//! - [`validate`] confere o que cruza campos (ids, `needs` sem ciclo, referências só a passos anteriores) e
//!   [`Graph`] dá as ondas de execução; [`check_inputs`] confere as entradas de uma execução.
//! - [`interp`]: a interpolação `{{ ... }}` dos textos, com o dado externo entre `<data>` e `</data>`.
//! - [`flow`]: o controle de fluxo (a condição do `when`, as saídas tipadas, o laço e o `reduce`).
//! - [`call`]: os passos `http` e `command`, que o daemon executa pela porta dos passos externos (o core não tem rede).
//! - [`place`]: em que pasta cada passo trabalha e como o trabalho isolado passa de um para o outro.
//! - [`run`]: a execução e cada passo dela como ficam no banco (`store/workflows.rs`) e chegam ao app.
//! - [`schema`]: o JSON da resposta de um passo e a conferência contra o `output.schema`.
//! - [`templates`]: os modelos de partida do app, em português e em inglês.
//! - [`load`] é o caminho de quem executa: lê, valida e só devolve o workflow sem erro; [`check`] devolve todos os
//!   problemas de um texto, para as telas e o MCP.
//!
//! Regras:
//!
//! - **O conteúdo é não confiável** (o arquivo do projeto vem do repositório, que um agent pode ter escrito): a
//!   leitura tem teto de tamanho ([`MAX_FILE_BYTES`]), de profundidade ([`MAX_DEPTH`]) e de itens, e recusa âncora,
//!   alias, tag e chave de mesclagem do YAML. Nada do arquivo vira comando, caminho ou consulta sem passar pelas
//!   regras de quem executa.
//! - **Nada é ignorado em silêncio.** Campo desconhecido é erro, com a sugestão do nome mais parecido; campo do
//!   formato completo que ainda não roda aqui é erro «ainda não suportado» com o nome, nunca descartado.
//! - **O código de um diagnóstico é estável** ([`Rule::code`]): telas, MCP e testes se apoiam nele, não na mensagem.
//!   Nunca renomeie um código que já saiu; acrescente outro.

pub mod call;
pub mod flow;
pub mod interp;
pub(crate) mod parse;
pub mod place;
pub mod run;
pub mod schema;
pub mod spec;
pub mod templates;
mod validate;

use serde::Serialize;

pub use interp::{Context, InterpError, SecretText, StepValue, Template, interpolate};
pub use parse::{MAX_DEPTH, MAX_FILE_BYTES, MAX_NODES, parse, parse_size};
pub use place::Place;
pub use run::{
    AskReason, ReviewPhase, StepRemote, StepRemotePhase, StepReview, WorkflowAsk, WorkflowCall, WorkflowCause, WorkflowNotice, WorkflowProgress, WorkflowRun, WorkflowRunItem, WorkflowRunOrigin, WorkflowRunStatus, WorkflowStepRun,
    WorkflowStepStatus, WorkflowStepUsage,
};
pub use spec::*;
pub use validate::{Graph, MAX_COMMAND_NAME, MAX_INPUTS, MAX_STEPS, check_inputs, validate};

/// Lê e valida. `Ok` traz o workflow e os avisos e dicas; `Err`, todos os problemas, com ao menos um erro.
pub fn load(src: &str) -> Result<(Workflow, Vec<Diagnostic>), Vec<Diagnostic>> {
    let workflow = parse(src)?;
    let diagnostics = validate(&workflow);
    if has_errors(&diagnostics) { Err(diagnostics) } else { Ok((workflow, diagnostics)) }
}

/// Todos os problemas de um texto: os da leitura ou, se ela passar, os da validação.
pub fn check(src: &str) -> Vec<Diagnostic> {
    match parse(src) {
        Ok(workflow) => validate(&workflow),
        Err(diagnostics) => diagnostics,
    }
}

/// Gravidade de um diagnóstico. Só o erro impede o workflow de rodar; o aviso aponta um provável engano e a dica,
/// uma melhoria que dá para ignorar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "WorkflowSeverity")]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Hint,
}

impl Severity {
    /// Como a mensagem escreve: «erro», «aviso» ou «dica».
    pub fn label(self) -> &'static str {
        match self {
            Severity::Error => "erro",
            Severity::Warning => "aviso",
            Severity::Hint => "dica",
        }
    }
}

/// Uma regra de leitura ou de validação: o código estável, a gravidade e como consertar, numa frase curta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub code: &'static str,
    pub severity: Severity,
    pub fix: &'static str,
}

impl Rule {
    pub(crate) const fn error(code: &'static str, fix: &'static str) -> Self {
        Rule { code, severity: Severity::Error, fix }
    }

    pub(crate) const fn warning(code: &'static str, fix: &'static str) -> Self {
        Rule { code, severity: Severity::Warning, fix }
    }

    pub(crate) const fn hint(code: &'static str, fix: &'static str) -> Self {
        Rule { code, severity: Severity::Hint, fix }
    }

    /// O problema que esta regra achou em `pos`, no campo `path`.
    pub(crate) fn at(self, pos: Pos, path: &str, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            code: self.code,
            severity: self.severity,
            message: message.into(),
            fix: self.fix.to_owned(),
            path: path.to_owned(),
            line: pos.line,
            col: pos.col,
        }
    }
}

/// Um problema do arquivo, com a posição e o caminho do campo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts", rename = "WorkflowDiagnostic")]
pub struct Diagnostic {
    /// Código estável da regra (`unknown_field`, `cycle`...).
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    /// Como consertar, numa frase.
    pub fix: String,
    /// Caminho do campo, como `steps[1].prompt`; vazio quando é o arquivo todo.
    pub path: String,
    /// Linha e coluna a partir de 1; 0 quando não se sabe.
    pub line: u32,
    pub col: u32,
}

impl Diagnostic {
    /// Troca o «como consertar» da regra por um próprio do caso (o «troque por `x`»).
    pub(crate) fn with_fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = fix.into();
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

/// `linha:coluna: erro: mensagem (caminho)`, sem o que não se sabe.
impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.line, self.col) {
            (0, _) => {}
            (line, 0) => write!(f, "{line}: ")?,
            (line, col) => write!(f, "{line}:{col}: ")?,
        }
        write!(f, "{}: {}", self.severity.label(), self.message)?;
        if !self.path.is_empty() {
            write!(f, " ({})", self.path)?;
        }
        Ok(())
    }
}

/// Se algum dos diagnósticos é erro.
pub fn has_errors(diagnostics: &[Diagnostic]) -> bool {
    diagnostics.iter().any(Diagnostic::is_error)
}

/// Põe os diagnósticos na ordem do arquivo; os sem posição vão para o fim.
pub(crate) fn sort(diagnostics: &mut [Diagnostic]) {
    diagnostics.sort_by_key(|d| (d.line == 0, d.line, d.col));
}
