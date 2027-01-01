//! A opção de levar os arquivos do `.worktreeinclude` para a worktree das tarefas e a cópia ao criá-la. As regras estão em
//! [`crate::git::include`].

use super::{Manager, Result};
use crate::git::include;
use crate::model::{TaskWorktree, WorktreeIncludeSetting};

/// Chave da tabela `settings`: `true` ou `false`. Ausente é ligado: quem escolhe é o arquivo do projeto.
const KEY: &str = "worktree_include";

impl Manager {
    pub fn worktree_include(&self) -> Result<WorktreeIncludeSetting> {
        Ok(WorktreeIncludeSetting { enabled: self.load_setting::<Option<bool>>(KEY)?.unwrap_or(true) })
    }

    /// Vale para as worktrees criadas daqui em diante.
    pub fn set_worktree_include(&self, enabled: bool) -> Result<WorktreeIncludeSetting> {
        self.save_setting(KEY, &enabled)?;
        self.worktree_include()
    }

    /// Copia os arquivos para a worktree recém-criada e devolve o aviso da conversa. Uma falha não impede a tarefa.
    pub(super) fn include_files(&self, wt: &TaskWorktree) -> Option<String> {
        let done = match self.worktree_include() {
            Ok(setting) if !setting.enabled => return None,
            Ok(_) => include::copy_included(wt).map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        };
        done.map_or_else(
            |e| {
                tracing::warn!(worktree = %wt.path, "falha ao copiar os arquivos do {}: {e}", include::FILE);
                Some(format!("Os arquivos do `{}` não foram copiados para a worktree: {e}", include::FILE))
            },
            |included| included.notice(),
        )
    }
}
