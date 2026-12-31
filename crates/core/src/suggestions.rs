//! O que o agent deixa para o usuário decidir depois: a tarefa que ele sugere (`suggest_task`) e o fecho de um trabalho, com os
//! próximos passos (`wrap_up`). Aqui ficam os tipos e a conferência; quem grava e atende o clique é `manager/suggestions.rs`.
//!
//! - Moram na tarefa, como as perguntas ([`crate::questions`]): somem com ela e chegam ao app pelo mesmo aviso.
//! - **Sugerir não executa nada**: só o clique do usuário abre, guarda ou manda fazer.
//! - Texto longo é cortado, e não recusado, menos o pedido: cortado, ele mandaria fazer pela metade.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Sugestões abertas por tarefa ao mesmo tempo.
pub const MAX_OPEN: usize = 3;
/// Sugestões que a tarefa guarda, com as resolvidas; as resolvidas mais antigas saem primeiro.
pub const MAX_KEPT: usize = 20;
pub const MAX_STEPS: usize = 3;
const MAX_TITLE: usize = 100;
const MAX_REASON: usize = 400;
const MAX_PROMPT: usize = 6_000;
const MAX_SUMMARY: usize = 300;
const MAX_STEP: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum SuggestionState {
    Open,
    /// Virou outra tarefa (`task`).
    Started,
    /// O usuário mandou fazer nesta conversa.
    Here,
    /// Foi para o planejamento do projeto (`item`).
    Saved,
    Dismissed,
}

/// O que o usuário faz com uma sugestão aberta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum SuggestionAction {
    Start,
    Here,
    Save,
    Dismiss,
}

impl SuggestionAction {
    pub fn state(self) -> SuggestionState {
        match self {
            Self::Start => SuggestionState::Started,
            Self::Here => SuggestionState::Here,
            Self::Save => SuggestionState::Saved,
            Self::Dismiss => SuggestionState::Dismissed,
        }
    }
}

/// Uma tarefa fora do pedido, que o agent notou no caminho.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct TaskSuggestion {
    /// Por tarefa, a partir de 1, sem repetir.
    pub number: u32,
    pub title: String,
    /// Por que vale a pena.
    pub reason: String,
    /// O pedido completo, para quem não viu esta conversa.
    pub prompt: String,
    pub state: SuggestionState,
    /// A tarefa que nasceu dela.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub task: Option<Uuid>,
    /// O item do planejamento que nasceu dela.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub item: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

/// O fecho de um trabalho de várias etapas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct WrapUp {
    /// O que ficou pronto, em uma frase.
    pub summary: String,
    /// O que o usuário pode pedir em seguida, já escrito como pedido dele.
    #[serde(default)]
    pub next_steps: Vec<String>,
    /// O turno que ele fecha (`Task.turns`): o app só o mostra enquanto for o último.
    pub turn: u32,
}

fn line(text: &str, max: usize) -> String {
    crate::redaction::clip(&text.split_whitespace().collect::<Vec<_>>().join(" "), max)
}

/// Dois títulos que dizem a mesma coisa para quem lê.
fn same_title(a: &str, b: &str) -> bool {
    let plain = |t: &str| t.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    plain(a) == plain(b)
}

impl TaskSuggestion {
    pub fn new(number: u32, title: &str, reason: &str, prompt: &str) -> Result<Self, String> {
        let (title, reason, prompt) = (line(title, MAX_TITLE), line(reason, MAX_REASON), prompt.trim());
        if title.is_empty() || reason.is_empty() || prompt.is_empty() {
            return Err("a sugestão precisa de `title`, `reason` e `prompt`".into());
        }
        if prompt.chars().count() > MAX_PROMPT {
            return Err(format!("o `prompt` passa de {MAX_PROMPT} caracteres"));
        }
        Ok(Self { number, title, reason, prompt: prompt.to_owned(), state: SuggestionState::Open, task: None, item: None, created_at: Utc::now() })
    }

    pub fn is_open(&self) -> bool {
        self.state == SuggestionState::Open
    }

    /// A repetida, também se o usuário já a dispensou: ele não precisa dizer não duas vezes.
    pub fn repeats(&self, other: &Self) -> bool {
        same_title(&self.title, &other.title)
    }
}

impl WrapUp {
    pub fn new(summary: &str, next_steps: &[&str], turn: u32) -> Result<Self, String> {
        let summary = line(summary, MAX_SUMMARY);
        if summary.is_empty() {
            return Err("o argumento `summary` é obrigatório".into());
        }
        let next_steps: Vec<String> = next_steps.iter().map(|step| line(step, MAX_STEP)).filter(|step| !step.is_empty()).collect();
        if next_steps.len() > MAX_STEPS {
            return Err(format!("mande até {MAX_STEPS} próximos passos"));
        }
        Ok(Self { summary, next_steps, turn })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sugestao_pede_os_tres_textos_e_reconhece_a_repetida() {
        let made = TaskSuggestion::new(1, " Corrigir\no  login ", "quebra no Safari", "Em src/login.ts...").unwrap();
        assert_eq!((made.title.as_str(), made.is_open()), ("Corrigir o login", true));
        assert!(made.repeats(&TaskSuggestion::new(2, "corrigir o login.", "x", "y").unwrap()));
        assert!(!made.repeats(&TaskSuggestion::new(2, "corrigir o logout", "x", "y").unwrap()));
        for (title, reason, prompt) in [("", "x", "y"), ("x", " ", "y"), ("x", "y", "\n")] {
            assert!(TaskSuggestion::new(1, title, reason, prompt).is_err());
        }
        assert!(TaskSuggestion::new(1, "x", "y", &"a".repeat(MAX_PROMPT + 1)).is_err(), "o pedido não é cortado");
    }

    #[test]
    fn fecho_tem_resumo_e_ate_tres_passos() {
        let made = WrapUp::new("Login  corrigido", &["Rode os testes de ponta a ponta", " "], 2).unwrap();
        assert_eq!((made.summary.as_str(), made.next_steps.len()), ("Login corrigido", 1));
        assert!(WrapUp::new(" ", &[], 1).is_err() && WrapUp::new("x", &["a", "b", "c", "d"], 1).is_err());
    }
}
