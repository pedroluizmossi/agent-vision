//! Onde o agent está, quando a CLI o levou para outra worktree no meio da conversa (o `EnterWorktree` do Claude Code).
//!
//! - **Só para mostrar.** [`crate::model::Task::run_dir`], a worktree da tarefa, as subtarefas, o terminal e **Mesclar** e
//!   **Descartar** seguem na pasta em que a tarefa começou: esta worktree é do agent, e não do agent-vision.
//! - **Qualquer CLI informa do mesmo jeito**: o adapter emite [`crate::model::EventKind::AgentFolder`], e [`locate`] decide se é
//!   outro lugar. Hoje só o Claude Code o faz.
//! - **Um `cd` não conta.** A CLI também informa a pasta do shell, e ela só vale se for outra worktree do mesmo repositório.
//! - A branch é lida do git, e não do que a CLI disse ao entrar: o agent pode trocá-la ou renomeá-la ali.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{git, paths};

/// A pasta em que o agent está, fora da pasta da tarefa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct AgentFolder {
    pub dir: String,
    /// Ausente com o HEAD destacado, ou fora de um repositório.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub branch: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Seen {
    /// Na pasta da tarefa, ou dentro dela.
    Home,
    Away(AgentFolder),
    /// Um lugar que não diz nada sobre a conversa: vale o que já se sabia.
    Elsewhere,
}

/// O que `dir` é para a tarefa que roda em `home`. `moved`: uma ferramenta da CLI levou o agent até lá.
pub(crate) fn locate(home: &str, dir: &str, moved: bool) -> Seen {
    let (ours, there) = (git::place(Path::new(home)), git::place(Path::new(dir)));
    match there {
        Some(there) => match ours {
            Some(ours) if paths::same(&ours.root, &there.root) => Seen::Home,
            ours if moved || ours.as_ref().is_some_and(|ours| ours.common == there.common) => Seen::Away(AgentFolder { dir: there.root, branch: there.branch }),
            _ => Seen::Elsewhere,
        },
        None if paths::is_within(dir, home) => Seen::Home,
        // Uma worktree de outro controle de versão, aberta por um hook da CLI.
        None if moved => Seen::Away(AgentFolder { dir: dir.to_owned(), branch: None }),
        None => Seen::Elsewhere,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(dir: &Path) -> git2::Repository {
        std::fs::create_dir_all(dir).unwrap();
        let repo = git2::Repository::init(dir).unwrap();
        let sig = git2::Signature::now("t", "t@t").unwrap();
        let tree = repo.index().unwrap().write_tree().unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "início", &repo.find_tree(tree).unwrap(), &[]).unwrap();
        drop(sig);
        repo
    }

    #[test]
    fn so_outra_worktree_do_repositorio_conta_sem_a_cli_ter_movido_o_agent() {
        let temp = tempfile::tempdir().unwrap();
        let base = paths::canonicalize(temp.path()).unwrap();
        let (home, other, tree) = (base.join("projeto"), base.join("outro"), base.join("arvore"));
        let ours = repo(&home);
        repo(&other);
        ours.worktree("arvore", &tree, None).unwrap();
        for dir in [home.join("sub"), tree.join("sub"), base.join("solta")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let at = |dir: &Path, moved| locate(home.to_str().unwrap(), dir.to_str().unwrap(), moved);
        let away = || Seen::Away(AgentFolder { dir: tree.to_str().unwrap().into(), branch: Some("arvore".into()) });
        for moved in [false, true] {
            assert_eq!(at(&home, moved), Seen::Home);
            assert_eq!(at(&home.join("sub"), moved), Seen::Home, "um `cd` dentro do projeto");
            assert_eq!(at(&tree.join("sub"), moved), away(), "a worktree, e não a subpasta dela");
        }
        assert_eq!(at(&other, false), Seen::Elsewhere);
        assert_eq!(at(&base.join("solta"), false), Seen::Elsewhere);
        assert!(matches!(at(&other, true), Seen::Away(_)));
        assert_eq!(at(&base.join("solta"), true), Seen::Away(AgentFolder { dir: base.join("solta").to_str().unwrap().into(), branch: None }));
    }
}
