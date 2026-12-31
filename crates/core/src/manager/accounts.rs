//! Contas do Claude Code, pastas de histórico das CLIs e statusline.

use std::path::{Path, PathBuf};

use crate::model::AgentKind;

use super::{Manager, ManagerError, Result, USAGE_LIMITS_KEY, claude_labels};

/// Pastas das contas do Claude Code escolhidas nas Configurações ([`crate::model::ClaudeAccountsSetting`]).
const CLAUDE_ACCOUNTS_KEY: &str = "claude_accounts";
const MAX_CLAUDE_ACCOUNTS: usize = 20;
/// Prazo do cache de prompt por conta do Claude Code (nome da conta → `5m` ou `1h`, ADR 0028). Chave própria em
/// `settings`, fora de `claude_accounts`: trocar as pastas ou os apelidos não apaga o prazo, e bancos antigos abrem
/// sem ela.
const CACHE_TTL_KEY: &str = "claude_cache_ttl";

impl Manager {
    /// Pastas de histórico das CLIs que o indexador de sessões lê.
    /// As pastas do Claude Code que vierem são as achadas sozinhas; a configuração do usuário
    /// (chave `claude_accounts`) decide se valem elas ou a lista dele.
    pub fn set_session_homes(&self, mut homes: crate::sessions::Homes) {
        *self.inner.claude_detected.lock().unwrap() = homes.claude.clone();
        let setting: crate::model::ClaudeAccountsSetting = self.load_setting(CLAUDE_ACCOUNTS_KEY).unwrap_or_default();
        homes.claude = self.claude_folders(&setting);
        *self.inner.claude_labels.lock().unwrap() = claude_labels(&setting);
        *self.inner.session_homes.write().unwrap() = Some(homes);
        // Limites do Claude gravados antes de existir conta: eram da conta principal.
        let Some(account) = self.default_account(AgentKind::ClaudeCode) else { return };
        let all: Vec<_> = {
            let mut map = self.inner.usage_limits.lock().unwrap();
            let Some(mut old) = map.remove(&(AgentKind::ClaudeCode, None)) else { return };
            old.account = Some(account.clone());
            map.entry((AgentKind::ClaudeCode, Some(account))).or_insert(old);
            map.values().cloned().collect()
        };
        if let Err(e) = self.save_setting(USAGE_LIMITS_KEY, &all) {
            tracing::warn!("falha ao gravar os limites de uso: {e:#}");
        }
    }

    /// Estado das pastas das CLIs, para o leitor de sessões do daemon seguir as mesmas.
    pub fn session_homes_handle(&self) -> crate::sessions::SharedHomes {
        self.inner.session_homes.clone()
    }

    pub(super) fn homes(&self) -> Option<crate::sessions::Homes> {
        self.inner.session_homes.read().unwrap().clone()
    }

    /// Pastas do Claude Code de uma configuração: as achadas sozinhas, ou a principal mais as do usuário.
    fn claude_folders(&self, setting: &crate::model::ClaudeAccountsSetting) -> Vec<PathBuf> {
        let detected = self.inner.claude_detected.lock().unwrap().clone();
        if setting.automatic {
            return detected;
        }
        let Some(primary) = detected.first().cloned() else { return Vec::new() };
        crate::sessions::claude_homes(primary, setting.folders.iter().map(|f| PathBuf::from(&f.path)).collect())
    }

    /// Contas do Claude Code em uso, com apelido e de onde vieram (`GET /api/accounts/claude`).
    pub fn claude_accounts(&self) -> crate::model::ClaudeAccounts {
        let setting: crate::model::ClaudeAccountsSetting = self.load_setting(CLAUDE_ACCOUNTS_KEY).unwrap_or_default();
        let detected = self.inner.claude_detected.lock().unwrap().clone();
        let labels = self.inner.claude_labels.lock().unwrap().clone();
        let folders = self.homes().map(|h| h.claude).unwrap_or_default();
        let limits_dir = self.inner.limits_dir.get().cloned();
        let ttls = self.cache_ttls();
        // Conta com limites do plano registrados é assinatura: o padrão do Claude Code ali é 1 h.
        let subscribed: std::collections::HashSet<String> = self
            .inner
            .usage_limits
            .lock()
            .unwrap()
            .keys()
            .filter(|(agent, _)| *agent == AgentKind::ClaudeCode)
            .filter_map(|(_, account)| account.clone())
            .collect();
        let default_ttl = |name: &String| {
            if subscribed.contains(name) { crate::model::CacheTtl::OneHour } else { crate::model::CacheTtl::FiveMinutes }
        };
        let shell = crate::shell::Shell::current().kind;
        let accounts = folders
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let name = crate::sessions::claude_account(path);
                let limits_at = limits_dir.as_deref().and_then(|dir| crate::statusline::last_reading(dir, &name));
                crate::model::ClaudeAccount {
                    label: labels.get(&name).cloned(),
                    path: path.display().to_string(),
                    primary: i == 0,
                    detected: detected.contains(path),
                    has_sessions: path.join("projects").is_dir(),
                    login: crate::problems::login_command(AgentKind::ClaudeCode, Some(path), shell),
                    statusline: match &limits_dir {
                        Some(dir) => crate::statusline::state(path, dir),
                        None => crate::statusline::StatuslineState::Other,
                    },
                    limits_at,
                    cache_ttl: ttls.get(&name).copied(),
                    cache_ttl_effective: ttls.get(&name).copied().unwrap_or(default_ttl(&name)),
                    cache_ttl_default: default_ttl(&name),
                    name,
                }
            })
            .collect();
        crate::model::ClaudeAccounts { automatic: setting.automatic, accounts }
    }

    /// Troca as pastas das contas do Claude Code (e os apelidos). A principal sempre fica. As
    /// sessões e os limites das contas que saíram deixam de contar. Faz I/O de disco e no banco.
    pub fn set_claude_accounts(&self, input: crate::model::ClaudeAccountsSetting) -> Result<crate::model::ClaudeAccounts> {
        if input.folders.len() > MAX_CLAUDE_ACCOUNTS {
            return Err(ManagerError::Invalid(format!("no máximo {MAX_CLAUDE_ACCOUNTS} pastas")));
        }
        let home = crate::paths::home();
        let mut folders = Vec::with_capacity(input.folders.len());
        for folder in input.folders {
            let raw = folder.path.trim();
            let path = match (crate::paths::strip_tilde(raw), &home) {
                (Some(rest), Some(home)) => home.join(rest),
                _ => PathBuf::from(raw),
            };
            if !path.is_absolute() {
                return Err(ManagerError::Invalid(format!("informe o caminho completo da pasta: {raw}")));
            }
            if !path.is_dir() {
                return Err(ManagerError::Invalid(format!("a pasta não existe: {}", path.display())));
            }
            let label = folder.label.map(|l| l.trim().to_owned()).filter(|l| !l.is_empty());
            if label.as_ref().is_some_and(|l| l.chars().count() > 40) {
                return Err(ManagerError::Invalid("o apelido passa de 40 caracteres".into()));
            }
            folders.push(crate::model::ClaudeFolder { path: path.display().to_string(), label });
        }
        let setting = crate::model::ClaudeAccountsSetting { automatic: input.automatic, folders };
        let list = self.claude_folders(&setting);
        let mut names = std::collections::HashSet::new();
        for path in &list {
            let name = crate::sessions::claude_account(path);
            if !names.insert(name.clone()) {
                return Err(ManagerError::Invalid(format!("duas pastas dariam a mesma conta ({name}); renomeie uma delas")));
            }
        }
        self.save_setting(CLAUDE_ACCOUNTS_KEY, &setting)?;
        *self.inner.claude_labels.lock().unwrap() = claude_labels(&setting);
        if let Some(homes) = self.inner.session_homes.write().unwrap().as_mut() {
            homes.claude = list.clone();
        }
        self.inner.store.forget_claude_sessions_outside(&list)?;
        let removed: Vec<_> = {
            let mut map = self.inner.usage_limits.lock().unwrap();
            map.retain(|(agent, account), _| *agent != AgentKind::ClaudeCode || account.as_ref().is_none_or(|a| names.contains(a)));
            map.values().cloned().collect()
        };
        self.save_setting(USAGE_LIMITS_KEY, &removed)?;
        Ok(self.claude_accounts())
    }

    /// Põe (`on`) ou tira o repasse dos limites do plano no statusline de uma conta do Claude Code:
    /// escreve no `settings.json` da conta, que fica igual no resto (ver [`crate::statusline::install`]).
    /// É a única escrita do daemon nas pastas do Claude, e só a pedido do usuário.
    pub fn set_claude_statusline(&self, account: &str, on: bool) -> Result<crate::model::ClaudeAccounts> {
        let home = self.claude_home_for(account).ok_or_else(|| ManagerError::Invalid(format!("conta do Claude Code desconhecida: {account}")))?;
        let dir = self.inner.limits_dir.get().ok_or_else(|| ManagerError::Invalid("o daemon não tem pasta de limites".into()))?;
        if on {
            crate::statusline::install(&home, dir)
        } else {
            crate::statusline::remove(&home, dir)
        }
        .map_err(|e| ManagerError::Invalid(format!("não deu para mudar o statusline de {account}: {e:#}")))?;
        Ok(self.claude_accounts())
    }

    /// Pasta dos limites que o statusline do Claude Code grava (lida a cada passada do indexador).
    pub fn set_limits_dir(&self, dir: PathBuf) {
        let _ = self.inner.limits_dir.set(dir);
    }

    pub fn limits_dir(&self) -> Option<&Path> {
        self.inner.limits_dir.get().map(PathBuf::as_path)
    }

    /// Pastas do Claude Code que o indexador lê, uma por conta (a principal primeiro).
    pub fn claude_homes(&self) -> Vec<String> {
        self.homes().map(|h| h.claude.iter().map(|p| p.display().to_string()).collect()).unwrap_or_default()
    }

    /// Pasta de configuração de uma conta do Claude Code (só as que o daemon conhece).
    pub fn claude_home_for(&self, account: &str) -> Option<PathBuf> {
        let homes = self.homes()?;
        homes.claude.iter().find(|h| crate::sessions::claude_account(h) == account).cloned()
    }

    /// Conta que o daemon (e as tarefas) usa: no Claude Code, a primeira pasta de configuração
    /// ([`crate::sessions::Homes::claude`]); `None` nas outras CLIs.
    pub(super) fn default_account(&self, agent: AgentKind) -> Option<String> {
        let homes = self.homes()?;
        (agent == AgentKind::ClaudeCode).then(|| homes.claude.first().map(|h| crate::sessions::claude_account(h))).flatten()
    }

    /// Os prazos do cache de prompt escolhidos, pelo nome da conta ([`CACHE_TTL_KEY`]).
    fn cache_ttls(&self) -> std::collections::BTreeMap<String, crate::model::CacheTtl> {
        self.load_setting(CACHE_TTL_KEY).unwrap_or_default()
    }

    /// Escolhe o prazo do cache de prompt de uma conta do Claude Code (`None`: o padrão do Claude Code, sem mexer).
    /// Vale do próximo turno em diante: o processo vivo de uma tarefa dessa conta reabre (`session::reconcile`).
    pub fn set_claude_cache_ttl(&self, account: &str, ttl: Option<crate::model::CacheTtl>) -> Result<crate::model::ClaudeAccounts> {
        if self.claude_home_for(account).is_none() {
            return Err(ManagerError::Invalid(format!("conta do Claude Code desconhecida: {account}")));
        }
        let mut ttls = self.cache_ttls();
        match ttl {
            Some(ttl) => ttls.insert(account.to_owned(), ttl),
            None => ttls.remove(account),
        };
        self.save_setting(CACHE_TTL_KEY, &ttls)?;
        Ok(self.claude_accounts())
    }

    /// O prazo do cache de prompt de uma tarefa: o da conta dela ou, sem conta, o da conta principal (a pasta que a
    /// CLI usa quando o daemon não escolhe). `None`: não mexe (e fora do Claude Code).
    pub(super) fn cache_ttl_for(&self, spec: &crate::model::TaskSpec) -> Option<crate::model::CacheTtl> {
        if spec.agent != AgentKind::ClaudeCode {
            return None;
        }
        let account = spec.account.clone().or_else(|| self.default_account(AgentKind::ClaudeCode))?;
        self.cache_ttls().get(&account).copied()
    }

    /// Pasta do Codex de onde ler os limites de uso das sessões das tarefas.
    pub fn set_codex_home(&self, dir: PathBuf) {
        let _ = self.inner.codex_home.set(dir);
    }
}
