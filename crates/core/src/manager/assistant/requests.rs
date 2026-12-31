//! O que um bot pede ao usuário (ADR 0109): a mudança que ele não faz sozinho vira um pedido no mesmo registro do assistente.
//!
//! - **Nunca executa sem o clique**, qualquer que seja o nível do assistente. Quem executa é a resposta do usuário
//!   ([`Manager::assistant_decide`]), pela mesma função que já atende o assistente e o app.
//! - **Só o que faz o trabalho andar** ([`assistant::ASKABLE`]), só nos projetos que o bot alcança, e só a execução que ninguém pediu:
//!   a que uma conversa pediu responde a ela.
//! - **O pedido que o usuário vê não muda.** Outro igual é recusado enquanto o primeiro espera, também o de outra execução do mesmo bot.
//! - **A resposta não abre um turno do bot**: ele já acabou, e cada clique custaria uma execução. O que ele mandou delegar volta a ele
//!   como toda subtarefa.
//! - **O trabalho da própria execução só sai depois que ela para**: antes disso o clique é recusado, e o pedido continua lá.
//! - **O que já aconteceu por outro caminho não espera mais ninguém** ([`Manager::request_settled`]): o usuário mescla pela Revisão ou reenvia
//!   pela caixa, e o pedido, de um bot ou do assistente, fecha sozinho.

use super::*;
use crate::assistant::{ASKABLE, PendingApproval};

/// Caracteres do motivo que o bot escreve.
const MAX_WHY_CHARS: usize = 500;

/// Dois pedidos para a mesma coisa: a mesma mudança na mesma tarefa ou, numa tarefa nova, o mesmo pedido no mesmo projeto.
fn same_request(one: &AssistantAction, tool: &str, prepared: &Value) -> bool {
    let fields: &[&str] = if tool == "task_delegate" { &["project", "prompt"] } else { &["id"] };
    one.tool == tool && fields.iter().all(|field| one.arguments[*field] == prepared[*field])
}

impl Manager {
    /// A execução de um bot que pode pedir o clique do usuário.
    pub fn uses_approval_requests(task: &Task) -> bool {
        task.parent_id.is_none() && task.spec.review_of.is_none() && task.meta.contains_key("bot.id")
    }

    /// A conversa `id` tem pedidos que o usuário responde: a do assistente, a orquestração direta ou a execução de um bot.
    pub(super) fn asking_conversation(&self, id: Uuid) -> Result<Task> {
        match self.get_task(id)? {
            task if Self::uses_approval_requests(&task) => Ok(task),
            _ => self.planning_conversation(id),
        }
    }

    /// A `approval_request` da execução `task`: confere, grava e devolve na hora.
    pub fn request_approval(&self, task: Uuid, arguments: &Value) -> Result<String> {
        let run = self.get_task(task)?;
        let bot = match run.meta.get("bot.id").and_then(|id| id.parse().ok()) {
            Some(id) if Self::uses_approval_requests(&run) => self.bot(id)?,
            _ => return Err(invalid("só a execução de um bot pede a aprovação do usuário por aqui")),
        };
        let tool = required(arguments, "action")?;
        if !ASKABLE.contains(&tool) {
            return Err(invalid(format!("`action` é uma destas: {}", ASKABLE.join(", "))));
        }
        let why = required(arguments, "why")?;
        let prepared = self.prepare_request(&run, tool, arguments)?;
        let project = match prepared["project"].as_str().and_then(|id| id.parse().ok()) {
            Some(id) => Some(id),
            None => {
                let target = self.get_task(prepared["id"].as_str().and_then(|id| id.parse().ok()).ok_or_else(|| invalid("pedido sem tarefa"))?)?;
                self.project_for_dir(target.origin())?.map(|p| p.id)
            }
        };
        if !project.is_some_and(|id| bot.reaches(id)) {
            return Err(invalid(format!("o bot {} só pede mudanças nos projetos que ele alcança: o da casa e os dos vínculos dele", bot.name)));
        }
        let now = Utc::now();
        let action = AssistantAction {
            id: Uuid::new_v4(),
            task_id: run.id,
            tool: tool.to_owned(),
            summary: assistant::summarize(tool, &prepared),
            arguments: prepared,
            state: ActionState::Pending,
            guarded: assistant::class_of(tool) == Some(ActionClass::Guarded),
            reason: Some(assistant::clip(why, MAX_WHY_CHARS)),
            result: None,
            decided_by: None,
            created_at: now,
            decided_at: None,
            expires_at: Some(now + assistant::bot_request_ttl()),
        };
        {
            // Duas execuções do mesmo bot podem pedir juntas: a conferência e a gravação ficam sob a trava dele.
            let _claim = self.inner.claims.lock(bot.id);
            let mut waiting = 0;
            for other in self.inner.store.pending_assistant_actions()?.iter().filter(|other| !other.overdue(now)) {
                let same_bot = |id| self.get_task(id).is_ok_and(|t| t.meta.get("bot.id") == run.meta.get("bot.id"));
                if other.task_id != run.id && !same_bot(other.task_id) {
                    continue;
                }
                if same_request(other, tool, &action.arguments) {
                    return Err(invalid("esse pedido já está esperando o usuário: não repita, e diga isso na resposta final"));
                }
                waiting += 1;
            }
            if waiting >= assistant::MAX_PENDING {
                return Err(invalid(format!("o bot já tem {waiting} pedidos esperando o usuário: ele precisa responder antes de receber outro")));
            }
            self.inner.store.add_assistant_action(&action)?;
        }
        self.assistant_notify(run.id);
        let after = match tool {
            "task_delegate" => "Se ele aprovar, o resultado da tarefa chega aqui num turno novo, e você confere",
            _ => "A resposta dele não volta para cá",
        };
        Ok(format!("pedido: \"{}\" espera o usuário em Aguardando você. Nada aconteceu ainda: diga o que pediu e encerre. {after}.", action.summary))
    }

    /// Os argumentos conferidos, como serão executados depois do clique. Só passa o que cada mudança usa.
    fn prepare_request(&self, run: &Task, tool: &str, arguments: &Value) -> Result<Value> {
        let own = run.id.to_string();
        let id = text(arguments, "id");
        let asked = match tool {
            "task_delegate" => {
                let home = match text(arguments, "project") {
                    Some(project) => project.to_owned(),
                    None => self.project_for_dir(run.origin())?.ok_or_else(|| invalid("diga em `project` onde a tarefa roda"))?.id.to_string(),
                };
                json!({ "project": home, "prompt": arguments["prompt"], "preset": arguments["preset"], "autonomy": arguments["autonomy"] })
            }
            // Quem aprova lê o texto que sai: ele não pode depender do fim do turno.
            "pull_publish" => json!({ "id": id.unwrap_or(&own), "title": required(arguments, "title")?, "body": required(arguments, "body")? }),
            "worktree_merge" => json!({ "id": id.unwrap_or(&own) }),
            _ => {
                let id = required(arguments, "id")?;
                if self.assistant_task(id)?.id == run.id {
                    return Err(invalid("a tarefa do pedido é outra, e não esta execução"));
                }
                json!({ "id": id, "text": arguments["text"] })
            }
        };
        Ok(self.assistant_prepare(run, tool, &asked)?.0)
    }

    /// O que o pedido queria já aconteceu, ou não dá mais: o motivo, para fechá-lo sem gastar o clique do usuário.
    pub(super) fn request_settled(&self, action: &AssistantAction) -> Option<&'static str> {
        use crate::model::WorktreeState;
        if !matches!(action.tool.as_str(), "worktree_merge" | "worktree_discard" | "pull_publish" | "task_retry") {
            return None;
        }
        let target = match self.get_task(action.arguments["id"].as_str()?.parse().ok()?) {
            Ok(target) => target,
            Err(ManagerError::NotFound(_)) => return Some("a tarefa foi apagada"),
            Err(_) => return None,
        };
        if action.tool == "task_retry" {
            return self.inner.store.was_retried(target.id).unwrap_or(false).then_some("a tarefa já foi reenviada");
        }
        match target.worktree?.state {
            WorktreeState::Merged => Some("o trabalho já foi mesclado"),
            WorktreeState::Discarded => Some("o trabalho já foi descartado"),
            WorktreeState::Active => None,
        }
    }

    /// Recusa o clique que sairia com o trabalho pela metade. O pedido continua esperando.
    pub(super) fn check_run_stopped(&self, run: &Task, action: &AssistantAction) -> Result<()> {
        if Self::uses_approval_requests(run) && action.arguments["id"] == json!(run.id) && !run.status.is_idle() {
            return Err(ManagerError::Conflict("o bot ainda está trabalhando nisso: aprove quando ele terminar".into()));
        }
        Ok(())
    }

    /// Tudo o que espera o clique do usuário, em qualquer conversa aberta: a caixa **Aguardando você**. O pedido da conversa que o
    /// `@assistente` abriu aparece em quem o chamou.
    pub fn pending_approvals(&self) -> Result<Vec<PendingApproval>> {
        let mut asking: Vec<Uuid> = self.inner.store.pending_assistant_actions()?.into_iter().map(|a| a.task_id).collect();
        asking.sort_unstable();
        asking.dedup();
        let mut out: Vec<PendingApproval> = Vec::new();
        for id in asking {
            // Apagada entre a leitura e aqui: não há o que responder.
            let Ok(mut task) = self.get_task(id) else { continue };
            // A leitura da conversa também vence o que passou do prazo.
            let actions: Vec<AssistantAction> = match self.assistant_actions(id) {
                Ok(list) => list.into_iter().filter(|a| a.state == ActionState::Pending).collect(),
                Err(e) => {
                    tracing::debug!(task = %id, "pedidos fora da caixa: {e}");
                    continue;
                }
            };
            if let Some(parent) = task.parent_id.filter(|_| matches!(assistant::reach_of(&task), Some(Reach::Project(_)))) {
                task = self.get_task(parent)?;
            }
            if actions.is_empty() || task.closed_at.is_some() || task.status == TaskStatus::Cancelled {
                continue;
            }
            match out.iter_mut().find(|known| known.task.id == task.id) {
                Some(known) => known.actions.extend(actions),
                None => out.push(PendingApproval { task, actions }),
            }
        }
        for item in &mut out {
            item.actions.sort_by_key(|action| action.created_at);
        }
        // O pedido mais novo primeiro, como o resto da caixa.
        out.sort_by_key(|item| std::cmp::Reverse(item.actions.last().map(|action| action.created_at)));
        Ok(out)
    }
}
