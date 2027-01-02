//! O que uma tarefa espera do usuário, para avisar fora do app (o plugin de webhook).
//!
//! - **Só o que ainda está aberto**: quem avisa lê isto na hora de mandar, e o que já foi respondido não está mais aqui.
//! - **Nada do que se pede sai**: de uma permissão vai o nome da ferramenta, e de um pedido, o tipo da mudança. Comando, caminho e argumentos
//!   podem levar segredo, e ficam na conversa.
//! - Título e pergunta passam por [`redact`], a mesma regra dos avisos do app.

use super::{Manager, Result};
use crate::assistant::{self, AssistantAction};
use crate::model::{EventKind, Task, TaskStatus, TaskWaitKind, UserWait, WaitReason, asked_at, asks_question};
use crate::redaction::redact;
use crate::store::events::wait_kind;

const TITLE_CHARS: usize = 80;
const QUESTION_CHARS: usize = 300;
/// O evento do pedido é gravado um instante antes de a tarefa ficar em espera.
const JUST_ASKED_SECS: i64 = 10;

impl Manager {
    pub fn user_waits(&self, task: &Task) -> Result<Vec<UserWait>> {
        if task.closed_at.is_some() || task.status == TaskStatus::Cancelled {
            return Ok(Vec::new());
        }
        let title = self.wait_title(task);
        let speaker = self.speaker(task)?;
        let wait = |kind, id: Option<String>, who: &str, text: Option<&str>, tool: Option<String>| UserWait {
            kind,
            id,
            who: who.to_owned(),
            title: title.clone(),
            text: text.map(question_start),
            tool,
        };
        let open: Vec<_> = task.questions.iter().filter(|q| q.is_open()).collect();
        let mut out: Vec<UserWait> =
            open.iter().map(|q| wait(TaskWaitKind::Question, Some(q.number.to_string()), &speaker, Some(&q.text), None)).collect();
        // A resposta final que é a pergunta. A que só repete uma registrada já foi contada.
        if task.status.is_idle()
            && task.asking
            && let Some(asked) = task.summary.as_deref().filter(|s| asks_question(s)).map(final_question)
            && !open.iter().any(|q| same_question(&q.text, &asked))
        {
            out.push(wait(TaskWaitKind::Question, None, &speaker, Some(&asked), None));
        }
        if task.status == TaskStatus::Running {
            let waiting = task.waiting == Some(WaitReason::Permission);
            for event in self.inner.store.undecided_requests(task.id)? {
                let EventKind::PermissionRequest { request_id, tool, input, .. } = event.kind else { continue };
                if !waiting && (chrono::Utc::now() - event.ts).num_seconds() > JUST_ASKED_SECS {
                    continue;
                }
                let kind = wait_kind(&tool);
                let asked = (kind == TaskWaitKind::Question).then(|| input["questions"][0]["question"].as_str().unwrap_or_default());
                let tool = asked.is_none().then(|| assistant::clip(&tool, TITLE_CHARS));
                out.push(wait(kind, Some(request_id), &speaker, asked, tool));
            }
        }
        for item in self.pending_approvals()?.into_iter().filter(|item| item.task.id == task.id) {
            for AssistantAction { id, task_id, tool, .. } in item.actions {
                let who = if task_id == task.id { speaker.as_str() } else { ASSISTANT };
                out.push(wait(TaskWaitKind::Approval, Some(id.to_string()), who, None, Some(assistant::change_name(&tool).to_owned())));
            }
        }
        Ok(out)
    }

    /// O nome que o usuário conhece, como nos avisos do app: o Assistente, o bot, o agent salvo ou, sem nenhum deles, a CLI.
    fn speaker(&self, task: &Task) -> Result<String> {
        if assistant::is_conversation(task) {
            return Ok(ASSISTANT.to_owned());
        }
        if let Some(bot) = task.meta.get("bot.name") {
            return Ok(bot.clone());
        }
        let preset = match task.spec.preset_id {
            Some(id) => self.presets()?.into_iter().find(|p| p.id == id).map(|p| p.name),
            None => None,
        };
        Ok(preset.unwrap_or_else(|| task.spec.agent.label().to_owned()))
    }

    fn wait_title(&self, task: &Task) -> String {
        let named = [task.title.as_deref(), task.spec.role.as_deref()].into_iter().flatten().find(|name| !name.trim().is_empty());
        let prompt = task.spec.shown_prompt();
        assistant::clip(&redact(named.unwrap_or_else(|| prompt.lines().next().unwrap_or_default())), TITLE_CHARS)
    }
}

const ASSISTANT: &str = "Assistente";

/// O começo da pergunta, numa linha. O filtro vem antes do corte, que poderia partir um segredo ao meio.
fn question_start(text: &str) -> String {
    let text = redact(&crate::panels::to_text(text));
    assistant::clip(&text.split_whitespace().collect::<Vec<_>>().join(" "), QUESTION_CHARS)
}

/// O texto depois de "Pergunta:", até as opções ou o fim do parágrafo.
fn final_question(summary: &str) -> String {
    let asked = asked_at(summary).map(|at| summary.lines().skip(at).collect::<Vec<_>>().join("\n"));
    let text = asked.as_deref().and_then(|asked| asked.split_once(':')).map_or(summary, |(_, rest)| rest).trim_start_matches(['*', '_', ' ', '\n']);
    let option = |line: &&str| {
        let line = line.trim_start_matches([' ', '\t', '-', '*', '•', '_']);
        line.strip_prefix('A').is_some_and(|rest| rest.starts_with([')', '.', ':']))
    };
    text.lines().take_while(|line| !line.trim().is_empty() && !option(line)).collect::<Vec<_>>().join(" ")
}

fn same_question(registered: &str, last: &str) -> bool {
    let plain = |text: &str| text.split('?').next().unwrap_or_default().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    plain(registered) == plain(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pergunta_do_fim_sai_sem_as_opcoes_e_a_repetida_e_reconhecida() {
        assert_eq!(final_question("Terminei a API.\n\n**Pergunta:** mesclo agora?\n- A) Sim\n- B) Não"), "mesclo agora?");
        assert_eq!(final_question("Question: which one?\n\nDetalhes longos"), "which one?");
        assert!(same_question("Mesclo  agora?", "mesclo agora? Os testes passam."));
        assert!(!same_question("Mesclo agora?", "apago o cache?"));
    }

    #[test]
    fn a_palavra_pergunta_no_meio_de_uma_frase_nao_e_a_pergunta() {
        let text = "Respondi à sua pergunta: sim, dá para migrar.\n\nPergunta: Posso apagar a tabela antiga?\n- A) Sim\n- B) Não";
        assert_eq!(final_question(text), "Posso apagar a tabela antiga?");
        // O título sozinho, com a pergunta no parágrafo seguinte.
        let text = "Respondi à sua pergunta: sim.\n\n**Pergunta:**\n\nPosso apagar?\n- A) Sim\n- B) Não";
        assert_eq!(final_question(text), "Posso apagar?");
    }

    #[test]
    fn o_comeco_da_pergunta_sai_numa_linha_e_sem_segredo() {
        let text = question_start("Uso a chave\n\n  sk-ant-api03-abcdefghijklmnop ?");
        assert!(text.starts_with("Uso a chave ") && !text.contains("sk-ant"), "{text}");
        assert!(question_start(&"a ".repeat(400)).ends_with('…'));
    }
}
