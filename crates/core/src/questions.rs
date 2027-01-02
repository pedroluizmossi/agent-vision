//! As perguntas que o agent de uma tarefa do usuário deixa sem parar o trabalho (ferramentas `question_*`). Aqui ficam os
//! tipos e a conferência do pedido; quem grava e entrega a resposta é `manager/questions.rs`.
//!
//! - Moram na tarefa ([`crate::Task::questions`]), como a fila de mensagens: somem com ela e chegam ao app pelo mesmo aviso.
//! - O `number` é por tarefa, começa em 1 e não se repete.
//! - Texto longo é cortado, e não recusado: o agent está no meio do trabalho. Só o que não dá para entender é erro.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Perguntas abertas por tarefa ao mesmo tempo.
pub const MAX_OPEN: usize = 5;
/// Perguntas que a tarefa guarda, com as fechadas; as fechadas mais antigas saem primeiro.
pub const MAX_KEPT: usize = 30;
pub const MAX_OPTIONS: usize = 6;
const MAX_TEXT: usize = 300;
const MAX_CONTEXT: usize = 2_000;
const MAX_LABEL: usize = 200;
/// O que a pergunta guarda da resposta escrita. A mensagem leva o texto inteiro.
pub const MAX_ANSWER: usize = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum QuestionState {
    Open,
    Answered,
    /// O agent desistiu de perguntar.
    Cancelled,
    /// O usuário decidiu não responder (ADR 0053). Só ele ignora, pelo app.
    Ignored,
}

/// Uma pergunta do agent ao usuário. As opções são as letras A, B, C..., na ordem.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AgentQuestion {
    pub number: u32,
    pub text: String,
    /// O que o usuário precisa saber para decidir.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub context: Option<String>,
    /// Vazia: só resposta escrita.
    #[serde(default)]
    pub options: Vec<String>,
    /// A letra que o agent recomenda.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub recommended: Option<String>,
    /// Por que ele recomenda.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    pub state: QuestionState,
    /// A resposta do usuário, ou o motivo de o agent ter desistido.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub answer: Option<String>,
    /// Quem escreveu a resposta, se não foi o usuário (ADR 0114).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub author: Option<crate::model::MessageAuthor>,
    /// A mensagem da fila que leva a resposta, se ela não saiu na hora e não tem nada além do que está em `answer`. Na ignorada,
    /// a que avisa o agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub message: Option<Uuid>,
    /// Quando o usuário a ignorou.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ignored_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// O que o agent manda para criar uma pergunta.
#[derive(Debug, Clone, Default)]
pub struct QuestionInput {
    pub text: String,
    pub context: Option<String>,
    pub options: Vec<String>,
    pub recommended: Option<String>,
    pub reason: Option<String>,
}

/// A resposta do usuário: a letra de uma opção ou um texto.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct QuestionAnswer {
    #[serde(default)]
    pub option: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
}

fn cut(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max { text.to_owned() } else { text.chars().take(max - 1).chain(['…']).collect() }
}

fn some(text: Option<String>, max: usize) -> Option<String> {
    text.map(|t| cut(&t, max)).filter(|t| !t.is_empty())
}

/// O texto sem o negrito, a caixa e as quebras, para comparar duas perguntas.
fn plain(text: &str) -> String {
    text.replace("**", "").replace("__", "").replace('`', "").to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `a`, `A)` e `"A"` são a mesma letra.
fn letter(text: &str) -> Option<char> {
    let mut chars = text.trim().chars();
    let first = chars.next()?.to_ascii_uppercase();
    (first.is_ascii_uppercase() && chars.all(|c| !c.is_alphanumeric())).then_some(first)
}

/// O modelo às vezes repete a letra no texto da opção ("A) Manter").
fn label(text: &str, at: usize) -> String {
    let text = text.trim();
    let rest = (at < 26)
        .then(|| text.strip_prefix((b'A' + at as u8) as char).and_then(|t| t.strip_prefix([')', '.', ':'])))
        .flatten()
        .unwrap_or(text);
    cut(rest, MAX_LABEL)
}

impl AgentQuestion {
    pub fn new(number: u32, input: QuestionInput) -> Result<Self, String> {
        let text = cut(&input.text, MAX_TEXT);
        if text.is_empty() {
            return Err("a pergunta está vazia".into());
        }
        let raw: Vec<&str> = input.options.iter().map(String::as_str).filter(|o| !o.trim().is_empty()).collect();
        if raw.len() == 1 || raw.len() > MAX_OPTIONS {
            return Err(format!("mande de 2 a {MAX_OPTIONS} opções, ou nenhuma para uma resposta escrita"));
        }
        let options: Vec<String> = raw.iter().enumerate().map(|(i, o)| label(o, i)).filter(|o| !o.is_empty()).collect();
        if options.len() != raw.len() {
            return Err("há uma opção vazia depois da letra".into());
        }
        let mut question = Self {
            number,
            text,
            context: some(input.context, MAX_CONTEXT),
            options,
            recommended: None,
            reason: None,
            state: QuestionState::Open,
            answer: None,
            author: None,
            message: None,
            ignored_at: None,
            created_at: Utc::now(),
        };
        if let Some(option) = input.recommended.filter(|o| !o.trim().is_empty()) {
            question.recommend(&option, input.reason)?;
        }
        Ok(question)
    }

    pub fn is_open(&self) -> bool {
        self.state == QuestionState::Open
    }

    fn option(&self, wanted: &str) -> Result<(String, &str), String> {
        letter(wanted)
            .and_then(|l| Some((l.to_string(), self.options.get((l as usize).checked_sub('A' as usize)?)?.as_str())))
            .ok_or_else(|| format!("a pergunta #{} não tem a opção `{}`", self.number, wanted.trim()))
    }

    pub fn recommend(&mut self, option: &str, reason: Option<String>) -> Result<(), String> {
        let (letter, _) = self.option(option)?;
        self.recommended = Some(letter);
        self.reason = some(reason, MAX_TEXT);
        Ok(())
    }

    /// A resposta como o agent a lê: `A) Manter` ou o texto do usuário.
    pub fn answer_text(&self, answer: &QuestionAnswer) -> Result<String, String> {
        if let Some(option) = answer.option.as_deref().map(str::trim).filter(|o| !o.is_empty()) {
            return self.option(option).map(|(letter, label)| format!("{letter}) {label}"));
        }
        match answer.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            Some(text) => Ok(text.to_owned()),
            None => Err("escolha uma opção ou escreva a resposta".into()),
        }
    }

    /// A resposta escrita à mão, como a pergunta a entende: a letra de uma opção, o texto dela ou um texto livre.
    pub fn answer_from(&self, said: &str) -> QuestionAnswer {
        let said = said.trim();
        let by_text = self.options.iter().position(|option| option.eq_ignore_ascii_case(said)).map(|at| char::from(b'A' + at as u8).to_string());
        match by_text.or_else(|| self.option(said).ok().map(|(letter, _)| letter)) {
            Some(letter) => QuestionAnswer { option: Some(letter), text: None },
            None => QuestionAnswer { option: None, text: Some(said.to_owned()) },
        }
    }

    /// Se a resposta final `text`, que termina perguntando, só repete esta pergunta, inteira ou abreviada. A mesma regra do app
    /// (`repeats`, em `lib/asked-question.ts`).
    pub(crate) fn repeated_by(&self, text: &str) -> bool {
        let Some(asked) = crate::model::asked_text(text).map(|t| plain(&t)) else { return false };
        let own = plain(&self.text);
        let own = own.trim_end_matches('?').trim_end();
        let (first, more) = asked.split_once('?').map_or((asked.as_str(), None), |(first, more)| (first, Some(more)));
        if first.is_empty() || more.is_some_and(|more| more.contains('?')) {
            return false;
        }
        first == own || (self.options.is_empty() && more.is_some() && first.split(' ').count() >= 6 && own.starts_with(&format!("{first} ")))
    }

    /// A resposta saiu da fila sem chegar ao agent: a pergunta volta a esperar uma.
    pub(crate) fn reopen(&mut self) {
        self.state = QuestionState::Open;
        (self.answer, self.author, self.message) = (None, None, None);
    }

    /// Fecha a pergunta com a resposta. `false`: o texto não coube inteiro, e só a mensagem o tem.
    pub(crate) fn answered(&mut self, text: &str) -> bool {
        let kept = cut(text, MAX_ANSWER);
        let whole = kept == text;
        self.state = QuestionState::Answered;
        self.answer = Some(kept);
        whole
    }
}

/// A resposta que fecha uma pergunta. Vai com a mensagem que a leva, para as duas ficarem gravadas juntas ou nenhuma.
#[derive(Debug, Clone, PartialEq)]
pub struct Closing {
    pub(crate) number: u32,
    pub(crate) text: String,
    pub(crate) author: Option<crate::model::MessageAuthor>,
    /// A mensagem leva mais do que a pergunta guarda (anexo, esforço, nota).
    pub(crate) extra: bool,
}

impl Closing {
    /// O que a mensagem da fila guarda dela.
    pub(crate) fn queued(&self) -> crate::model::QueuedAnswer {
        crate::model::QueuedAnswer { number: self.number, text: cut(&self.text, MAX_ANSWER) }
    }

    /// `message`: a da fila, se a resposta não saiu na hora.
    pub(crate) fn apply(&self, questions: &mut [AgentQuestion], message: Option<Uuid>) {
        if let Some(question) = questions.iter_mut().find(|q| q.number == self.number) {
            let whole = question.answered(&self.text);
            question.author = self.author.clone();
            question.message = message.filter(|_| whole && !self.extra);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(options: &[&str]) -> QuestionInput {
        QuestionInput { text: " Manter a coluna? ".into(), options: options.iter().map(|o| (*o).to_owned()).collect(), ..Default::default() }
    }

    #[test]
    fn a_resposta_vale_pela_letra_pelo_texto_da_opcao_ou_livre() {
        let question = AgentQuestion::new(1, input(&["Manter", "Remover"])).unwrap();
        for (said, expected) in [("b", "B) Remover"), (" A) ", "A) Manter"), ("remover", "B) Remover"), ("Só depois da 2.0", "Só depois da 2.0"), ("z", "z")] {
            assert_eq!(question.answer_text(&question.answer_from(said)).unwrap(), expected);
        }
        assert!(question.answer_text(&question.answer_from("  ")).is_err());
    }

    #[test]
    fn a_resposta_final_que_so_repete_a_pergunta_e_reconhecida() {
        let question = AgentQuestion::new(1, input(&[])).unwrap();
        for (text, same) in [
            ("Pergunta: Manter a coluna?", true),
            ("**Pergunta:** manter a **coluna**?\n\nEla ainda é lida.", true),
            ("Já fiz o resto.\n\nPergunta: Manter a coluna?\n- A) Sim\n- B) Não", true),
            ("Pergunta: Manter a tabela?", false),
            ("Pergunta: Manter a coluna? E a tabela?", false),
            ("Mantive a coluna.", false),
        ] {
            assert_eq!(question.repeated_by(text), same, "{text}");
        }
        let long = AgentQuestion::new(1, QuestionInput { text: "Qual conta do servidor devo usar para publicar a versão nova?".into(), ..Default::default() }).unwrap();
        assert!(long.repeated_by("Pergunta: Qual conta do servidor devo usar?"));
    }

    #[test]
    fn opcoes_viram_letras_e_a_recomendada_precisa_existir() {
        let made = AgentQuestion::new(1, QuestionInput { recommended: Some("b)".into()), reason: Some("mais simples".into()), ..input(&["A) Manter", "Remover"]) }).unwrap();
        assert_eq!((made.text.as_str(), made.options.as_slice()), ("Manter a coluna?", &["Manter".to_owned(), "Remover".to_owned()][..]));
        assert_eq!((made.recommended.as_deref(), made.reason.as_deref()), (Some("B"), Some("mais simples")));
        assert!(AgentQuestion::new(1, QuestionInput { recommended: Some("C".into()), ..input(&["x", "y"]) }).is_err());
        assert!(AgentQuestion::new(1, input(&["só uma"])).is_err());
        assert!(AgentQuestion::new(1, input(&["o"; MAX_OPTIONS + 1])).is_err());
        assert!(AgentQuestion::new(1, QuestionInput::default()).is_err());
        assert!(AgentQuestion::new(1, input(&[])).unwrap().options.is_empty());
        // Texto longo é cortado, não recusado.
        assert_eq!(AgentQuestion::new(1, QuestionInput { text: "x".repeat(900), ..Default::default() }).unwrap().text.chars().count(), MAX_TEXT);
    }

    #[test]
    fn resposta_por_letra_ou_por_texto() {
        let made = AgentQuestion::new(1, input(&["Manter", "Remover"])).unwrap();
        let by = |option: Option<&str>, text: Option<&str>| made.answer_text(&QuestionAnswer { option: option.map(Into::into), text: text.map(Into::into) });
        assert_eq!(by(Some("a"), None).unwrap(), "A) Manter");
        assert_eq!(by(None, Some(" depende ")).unwrap(), "depende");
        for bad in [by(Some("C"), None), by(Some("1"), None), by(Some("AB"), None), by(None, Some(" ")), by(None, None)] {
            assert!(bad.is_err());
        }
        // `option` vazio ou só com espaços cai na resposta escrita.
        assert_eq!(by(Some(""), Some("depende")).unwrap(), "depende");
        assert_eq!(by(Some("   "), Some("outro")).unwrap(), "outro");
        // Uma mensagem longa da conversa também responde; a pergunta guarda só o começo.
        let long = "x".repeat(MAX_ANSWER + 1);
        assert_eq!(by(None, Some(&long)).unwrap(), long);
        let mut kept = made.clone();
        assert!(!kept.answered(&long));
        assert_eq!(kept.answer.unwrap().chars().count(), MAX_ANSWER);
    }

    #[test]
    fn muitas_opcoes_nao_entram_em_panico_e_prefixo_sem_texto_e_recusado() {
        // 200 opções não podem causar overflow de u8 em `label` antes da checagem de MAX_OPTIONS.
        assert!(AgentQuestion::new(1, input(&["opcao"; 200])).is_err());
        // Opção que só tem o prefixo da letra ("A)") não pode virar opção vazia.
        assert!(AgentQuestion::new(1, input(&["A)", "B) Manter"])).is_err());
        assert!(AgentQuestion::new(1, input(&["A.", "B:"])).is_err());
    }
}
