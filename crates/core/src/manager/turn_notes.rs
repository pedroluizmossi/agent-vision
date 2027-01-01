//! O que avisar ao agent junto da mensagem do usuário (ADR 0105). Os tipos e o texto estão em [`crate::turn_notes`].
//!
//! - **Só numa mensagem que abre uma resposta**: a do meio do turno, o comando de barra e o turno que o próprio daemon abre não
//!   levam avisos. Quem chama ([`super::runner`]) confere isso.
//! - **Cada aviso sai uma vez**, e volta só se a situação mudar: as marcas ficam em [`crate::model::Task::marks`]. Elas só mudam
//!   quando a CLI recebe a mensagem: numa que não chegou, o agent não soube de nada.
//! - **A branch marcada é a que o agent conhece.** Um turno sem avisos só a muda se a troca foi feita durante ele ([`mark_branch`]).
//! - **Só lê**: do git, a branch; do provedor, o que a vigia dos pull requests já gravou.
//! - A opção desligada ([`super::agent_helpers`]) cala os avisos, e as marcas seguem em dia.

use std::path::Path;
use std::time::Duration;

use super::live::LiveHandle;
use super::Manager;
use crate::adapters::McpState;
use crate::bots::PublishedState;
use crate::conversation_links::{ConversationLink, LinkOrigin};
use crate::git::{self, Place};
use crate::model::{Autonomy, Task, TaskStatus};
use crate::providers::LinkKind;
use crate::providers::pulls::RepoId;
use crate::turn_notes::{MAX_ITEMS, NotedServer, NotedTask, TurnMarks, TurnNote, left_running};

/// Quando perguntar pelos servidores MCP depois de o processo abrir, uma espera depois da outra.
const MCP_CHECKS: [Duration; 3] = [Duration::from_secs(3), Duration::from_secs(10), Duration::from_secs(30)];
/// Eventos lidos do fim do log atrás dos comandos que uma queda deixou.
const INTERRUPTED_TAIL: usize = 400;

/// As respostas dos comandos de plugin que o usuário rodou desde a última mensagem.
fn note_commands(marks: &mut TurnMarks) -> Option<TurnNote> {
    let commands = std::mem::take(&mut marks.commands);
    (!commands.is_empty()).then_some(TurnNote::CommandRan { commands })
}

/// O pull request mesclado da branch atual, entre os da conversa. Um aberto na mesma branch o substitui.
fn merged_pull<'a>(links: &'a [ConversationLink], branch: &str, repo: Option<&RepoId>) -> Option<&'a ConversationLink> {
    let mine = |l: &&ConversationLink| {
        l.kind == LinkKind::Pull && !l.hidden && l.branch.as_deref() == Some(branch)
            // Um citado de outro repositório pode ter uma branch com o mesmo nome.
            && (l.origin == LinkOrigin::Created || repo.is_some_and(|repo| repo.same(&l.repo_id())))
    };
    if links.iter().filter(mine).any(|l| l.state == Some(PublishedState::Open)) {
        return None;
    }
    links.iter().filter(mine).filter(|l| l.state == Some(PublishedState::Merged)).max_by_key(|l| l.number)
}

impl Manager {
    /// Os avisos da mensagem que vai ao agent agora. Atualiza `marks`, que quem chama grava quando a CLI a recebe. Lê banco e disco.
    pub(super) fn turn_notes(&self, id: uuid::Uuid, marks: &mut TurnMarks) -> Vec<TurnNote> {
        // Do banco: a vigia dos pull requests grava ali, e a cópia de quem roda a tarefa pode ser antiga.
        let Ok(task) = self.get_task(id) else { return Vec::new() };
        let place = git::place(Path::new(task.run_dir()));
        let notes: Vec<TurnNote> = [
            self.note_interrupted(&task, marks),
            note_branch(&task, place.as_ref(), marks),
            note_merged(&task, place.as_ref(), marks),
            self.note_sharing(&task, place.as_ref(), marks),
            self.note_mcp(&task, marks),
            note_commands(marks),
        ]
        .into_iter()
        .flatten()
        .collect();
        if self.agent_helpers().turn_notes { notes } else { Vec::new() }
    }

    fn note_interrupted(&self, task: &Task, marks: &mut TurnMarks) -> Option<TurnNote> {
        if !std::mem::take(&mut marks.interrupted) {
            return None;
        }
        let events = self.inner.store.tail_events(task.id, INTERRUPTED_TAIL).unwrap_or_default();
        Some(TurnNote::Interrupted { commands: left_running(&events) })
    }

    /// As outras tarefas que escrevem nesta pasta. A mãe sabe desta e espera por ela; a só leitura não mexe em nada.
    fn note_sharing(&self, task: &Task, place: Option<&Place>, marks: &mut TurnMarks) -> Option<TurnNote> {
        let mut others = Vec::new();
        if task.spec.autonomy != Autonomy::ReadOnly {
            let root = |task: &Task, place: Option<&Place>| place.map_or_else(|| task.run_dir().to_owned(), |p| p.root.clone());
            let here = root(task, place);
            others = self.inner.store.tasks_with_status(TaskStatus::Running).unwrap_or_default();
            others.retain(|other| {
                other.id != task.id
                    && Some(other.id) != task.parent_id
                    && other.spec.autonomy != Autonomy::ReadOnly
                    && crate::paths::same(&here, &root(other, git::place(Path::new(other.run_dir())).as_ref()))
            });
        }
        let known = std::mem::replace(&mut marks.sharing, others.iter().map(|t| t.id).collect());
        if others.iter().all(|t| known.contains(&t.id)) {
            return None;
        }
        let tasks = others.iter().take(MAX_ITEMS).map(|t| NotedTask { id: t.id, title: super::watch_title(t) }).collect();
        Some(TurnNote::SharedFolder { tasks })
    }

    /// Confere, em segundo plano, os servidores MCP do processo que acabou de abrir: alguns levam um tempo para conectar. O que
    /// não abriu espera a mensagem seguinte. O que pede login fica de fora: é um estado que dura, e não uma falha de agora.
    pub(super) fn watch_mcp(&self, id: uuid::Uuid, handle: LiveHandle) {
        self.inner.mcp_down.lock().unwrap().remove(&id);
        if !self.has_feature(handle.agent(), crate::features::Feature::McpStatus) {
            return;
        }
        let inner = std::sync::Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            for wait in MCP_CHECKS {
                tokio::time::sleep(wait).await;
                let Ok(servers) = super::session_ops::mcp_of(&handle).await else { return };
                let Some(inner) = inner.upgrade() else { return };
                let mgr = Manager { inner };
                if mgr.live_handle(id).is_none_or(|open| open.serial() != handle.serial()) {
                    return;
                }
                let down = servers.iter().filter(|s| s.state == McpState::Failed);
                let down: Vec<NotedServer> = down.map(|s| NotedServer { name: s.name.clone(), error: s.error.clone() }).collect();
                if down.is_empty() {
                    mgr.inner.mcp_down.lock().unwrap().remove(&id);
                } else {
                    mgr.inner.mcp_down.lock().unwrap().insert(id, down);
                }
                if !servers.iter().any(|s| s.state == McpState::Connecting) {
                    return;
                }
            }
        });
    }

    fn note_mcp(&self, task: &Task, marks: &mut TurnMarks) -> Option<TurnNote> {
        // Com o processo fechado, o que ele viu não diz nada do próximo.
        if !self.live_open_for(task.id) {
            return None;
        }
        let down: Vec<NotedServer> = self.inner.mcp_down.lock().unwrap().get(&task.id).cloned().unwrap_or_default();
        let known = std::mem::replace(&mut marks.mcp, down.iter().map(|s| s.name.clone()).collect());
        let mut servers: Vec<NotedServer> = down.into_iter().filter(|s| !known.contains(&s.name)).collect();
        servers.truncate(MAX_ITEMS);
        (!servers.is_empty()).then_some(TurnNote::McpDown { servers })
    }
}

/// A branch da pasta agora. Com o HEAD destacado não há o que comparar depois.
pub(super) fn branch_now(task: &Task) -> Option<String> {
    git::place(Path::new(task.run_dir())).and_then(|place| place.branch)
}

/// O agent parou, num turno que começou na branch `start`. A troca feita durante o turno é dele; a de antes, que ninguém contou,
/// espera a mensagem seguinte.
pub(super) fn mark_branch(task: &mut Task, start: Option<&str>) {
    let now = branch_now(task);
    if task.marks.branch.is_none() || now.as_deref() != start {
        task.marks.branch = now;
    }
}

/// Só na pasta do projeto: a da worktree é do agent-vision.
fn note_branch(task: &Task, place: Option<&Place>, marks: &mut TurnMarks) -> Option<TurnNote> {
    let to = place?.branch.clone()?;
    let from = marks.branch.replace(to.clone())?;
    (from != to && task.worktree.is_none()).then_some(TurnNote::BranchChanged { from, to })
}

fn note_merged(task: &Task, place: Option<&Place>, marks: &mut TurnMarks) -> Option<TurnNote> {
    let key = |host: &str, repo: &str, number: u32| format!("{host}/{repo}#{number}").to_lowercase();
    let own = task.pull.as_ref().filter(|p| p.state == PublishedState::Merged && task.has_open_worktree());
    let (key, note) = if let Some(pull) = own {
        let repo = format!("{}/{}", pull.owner, pull.repo);
        (key(&pull.host, &repo, pull.number), TurnNote::PullMerged { repo, number: pull.number, branch: pull.branch.clone(), worktree: true })
    } else {
        let place = place?;
        let branch = place.branch.as_deref()?;
        let remote = crate::providers::detect(Path::new(&place.root)).ok().flatten();
        let link = merged_pull(&task.links, branch, remote.as_ref().map(RepoId::from).as_ref())?;
        let note = TurnNote::PullMerged { repo: link.full_repo(), number: link.number, branch: branch.to_owned(), worktree: false };
        (key(&link.host, &link.full_repo(), link.number), note)
    };
    if marks.pulls.contains(&key) {
        return None;
    }
    marks.pulls.push(key);
    Some(note)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation_links::links_in;

    fn link(number: u32, origin: LinkOrigin, branch: &str, state: PublishedState) -> ConversationLink {
        let mut link = links_in(&format!("https://github.com/acme/app/pull/{number}"), origin).remove(0);
        link.branch = Some(branch.into());
        link.state = Some(state);
        link
    }

    #[test]
    fn so_o_pr_mesclado_da_branch_atual_conta() {
        use PublishedState::{Closed, Merged, Open};
        let found = |links: &[ConversationLink]| merged_pull(links, "fix", None).map(|l| l.number);
        let created = |n, branch, state| link(n, LinkOrigin::Created, branch, state);
        assert_eq!(found(&[created(1, "fix", Merged), created(2, "fix", Merged)]), Some(2));
        assert_eq!(found(&[created(1, "fix", Merged), created(2, "fix", Open)]), None, "a mesma branch já tem um aberto");
        assert_eq!(found(&[created(1, "outra", Merged), created(2, "fix", Closed)]), None);
        let mut hidden = created(1, "fix", Merged);
        hidden.hidden = true;
        assert_eq!(found(&[hidden]), None);
    }

    #[test]
    fn citado_so_vale_no_repositorio_da_pasta() {
        let links = [link(1, LinkOrigin::Cited, "main", PublishedState::Merged)];
        let here = links[0].repo_id();
        let other = RepoId { repo: "web".into(), ..here.clone() };
        assert!(merged_pull(&links, "main", Some(&here)).is_some());
        assert!(merged_pull(&links, "main", Some(&other)).is_none() && merged_pull(&links, "main", None).is_none());
    }
}
