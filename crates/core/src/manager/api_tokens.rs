//! Tokens com escopo da API (tabela `api_tokens`), para sistemas externos. O core só guarda: o valor,
//! o hash (SHA-256) e o que cada escopo alcança são do daemon, que nunca entrega o hash. O valor aparece
//! uma única vez, na resposta da criação.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::store::ApiToken;

use super::{Manager, ManagerError, Result};

/// Quantos tokens com escopo o banco aceita.
pub const MAX_API_TOKENS: usize = 50;
/// Tamanho máximo do nome de um token, em caracteres.
pub const MAX_API_TOKEN_NAME: usize = 64;

impl Manager {
    /// Os tokens com escopo, mais antigos primeiro (sem o hash).
    pub fn api_tokens(&self) -> Result<Vec<ApiToken>> {
        Ok(self.inner.store.list_api_tokens()?)
    }

    /// Grava um token novo com o `hash` do valor. O nome é aparado (de 1 a [`MAX_API_TOKEN_NAME`]
    /// caracteres); os escopos chegam já conferidos pelo daemon e ficam sem repetição, em ordem.
    /// Recusa a partir de [`MAX_API_TOKENS`] tokens.
    pub fn create_api_token(&self, name: &str, mut scopes: Vec<String>, hash: &str) -> Result<ApiToken> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > MAX_API_TOKEN_NAME {
            return Err(ManagerError::Invalid(format!(
                "o nome do token precisa ter de 1 a {MAX_API_TOKEN_NAME} caracteres"
            )));
        }
        if name.chars().any(char::is_control) {
            return Err(ManagerError::Invalid("o nome do token não pode ter caracteres de controle".into()));
        }
        scopes.sort();
        scopes.dedup();
        if scopes.is_empty() {
            return Err(ManagerError::Invalid("informe ao menos um escopo".into()));
        }
        let token = ApiToken {
            id: Uuid::new_v4(),
            name: name.to_owned(),
            scopes,
            created_at: Utc::now(),
            last_used_at: None,
        };
        if !self.inner.store.insert_api_token(&token, hash, MAX_API_TOKENS)? {
            return Err(ManagerError::Invalid(format!(
                "no máximo {MAX_API_TOKENS} tokens; revogue um antes de criar outro"
            )));
        }
        Ok(token)
    }

    /// O token cujo valor tem este hash, se existir.
    pub fn api_token_by_hash(&self, hash: &str) -> Result<Option<ApiToken>> {
        Ok(self.inner.store.api_token_by_hash(hash)?)
    }

    /// Revoga o token. `false` se ele não existia.
    pub fn revoke_api_token(&self, id: Uuid) -> Result<bool> {
        Ok(self.inner.store.delete_api_token(id)?)
    }

    /// Marca o último uso do token (o daemon limita a frequência).
    pub fn touch_api_token(&self, id: Uuid, at: DateTime<Utc>) -> Result<()> {
        Ok(self.inner.store.touch_api_token(id, at)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cria_lista_acha_pelo_hash_e_revoga() {
        let manager = Manager::new(crate::Store::in_memory().unwrap()).unwrap();
        let token = manager
            .create_api_token("  ci  ", vec!["tasks:read".into(), "events:read".into(), "tasks:read".into()], "h1")
            .unwrap();
        assert_eq!(token.name, "ci");
        assert_eq!(token.scopes, ["events:read", "tasks:read"]);
        assert_eq!(manager.api_tokens().unwrap(), vec![token.clone()]);
        assert_eq!(manager.api_token_by_hash("h1").unwrap(), Some(token.clone()));
        assert_eq!(manager.api_token_by_hash("h2").unwrap(), None);
        let at = Utc::now();
        manager.touch_api_token(token.id, at).unwrap();
        let used = manager.api_token_by_hash("h1").unwrap().unwrap().last_used_at.unwrap();
        assert_eq!(used.timestamp(), at.timestamp());
        assert!(manager.revoke_api_token(token.id).unwrap());
        assert!(!manager.revoke_api_token(token.id).unwrap());
        assert_eq!(manager.api_token_by_hash("h1").unwrap(), None);
    }

    #[test]
    fn valida_nome_escopos_e_limite() {
        let manager = Manager::new(crate::Store::in_memory().unwrap()).unwrap();
        let scopes = || vec!["tasks:read".to_owned()];
        assert!(manager.create_api_token(" ", scopes(), "a").is_err());
        assert!(manager.create_api_token(&"x".repeat(65), scopes(), "a").is_err());
        assert!(manager.create_api_token("a\nb", scopes(), "a").is_err());
        assert!(manager.create_api_token("ok", Vec::new(), "a").is_err());
        manager.create_api_token(&"é".repeat(64), scopes(), "a").unwrap();
        for n in 1..MAX_API_TOKENS {
            manager.create_api_token("t", scopes(), &format!("h{n}")).unwrap();
        }
        assert!(manager.create_api_token("demais", scopes(), "outro").is_err());
    }
}
