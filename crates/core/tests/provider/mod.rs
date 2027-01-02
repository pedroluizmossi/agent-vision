//! Um provedor falso, no nível do contrato (`av_core::providers`): os testes dizem o que ele responde e conferem o que o
//! core pediu. As regras de endereço são as dos manifestos oficiais.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use av_core::integrations::{IntegrationError, ProviderId};
use av_core::providers::rules::{Registered, register};
use av_core::providers::{Capability, ItemFeatures, ProviderHost, ProviderInfo, PullFeatures, Reply, UrlRules};
use serde_json::{Value, json};
use uuid::Uuid;

type Answer = Result<Value, IntegrationError>;

#[derive(Default)]
struct State {
    answers: HashMap<String, Answer>,
    calls: Vec<(String, Value)>,
    files: HashMap<String, Vec<u8>>,
    delay: std::time::Duration,
}

#[derive(Clone)]
pub struct Fake {
    state: Arc<Mutex<State>>,
    list: Arc<Vec<ProviderInfo>>,
}

fn official(text: &str) -> ProviderInfo {
    let manifest: toml::Value = toml::from_str(text).unwrap();
    let provides = manifest["provides"].clone();
    ProviderInfo {
        id: provides["provider"].as_str().unwrap().parse().unwrap(),
        plugin: manifest["id"].as_str().unwrap().into(),
        label: provides["label"].as_str().unwrap().into(),
        capabilities: provides["capabilities"].clone().try_into().unwrap(),
        enabled: true,
        official: true,
        auto_pulls: true,
        cli: None,
        work_items: provides["work_items"].clone().try_into().unwrap(),
        models: provides.get("models").cloned().map(|p| p.try_into().unwrap()).unwrap_or_default(),
        speech: Default::default(),
        pulls: provides.get("pulls").cloned().map(|p| p.try_into().unwrap()).unwrap_or_default(),
        rules: provides.try_into::<UrlRules>().unwrap(),
    }
}

/// O que distingue uma resposta da outra no mesmo método.
fn key(method: &str, params: &Value) -> String {
    let what = match method {
        "pulls/view" | "issues/view" => params["number"].to_string(),
        "pulls/find" => params["branch"].as_str().unwrap_or_default().into(),
        "pulls/list" => params["state"].as_str().unwrap_or_default().into(),
        _ => String::new(),
    };
    format!("{method} {what}").trim().to_owned()
}

impl Fake {
    /// GitHub e Azure DevOps ligados, mais o que vier em `extra`.
    pub fn with(extra: Vec<ProviderInfo>) -> Self {
        let mut list = vec![
            official(include_str!("../../../official-plugins/github/plugin.toml")),
            official(include_str!("../../../official-plugins/azure-devops/plugin.toml")),
        ];
        list.extend(extra);
        register(list.iter().map(|p| Registered { provider: p.id.clone(), rules: p.rules.clone() }).collect());
        Self { state: Arc::default(), list: Arc::new(list) }
    }

    pub fn new() -> Self {
        Self::with(Vec::new())
    }

    /// O mesmo provedor com o GitHub desligado pelo usuário.
    pub fn without_github(self) -> Self {
        let list = self.list.iter().cloned().map(|p| ProviderInfo { enabled: p.id != "github", ..p }).collect();
        Self { list: Arc::new(list), ..self }
    }

    /// Um provedor que publica, mas não edita o texto.
    pub fn without_text(self) -> Self {
        let list = self.list.iter().cloned().map(|p| ProviderInfo { pulls: PullFeatures::default(), ..p }).collect();
        Self { list: Arc::new(list), ..self }
    }

    /// O usuário desligou a publicação sem clique.
    pub fn asking_to_publish(self) -> Self {
        let list = self.list.iter().cloned().map(|p| ProviderInfo { auto_pulls: false, ..p }).collect();
        Self { list: Arc::new(list), ..self }
    }

    /// A resposta de um método; nos de PR, com o número, a branch ou o estado (`pulls/view 7`).
    pub fn respond(&self, key: &str, answer: Value) {
        self.state.lock().unwrap().answers.insert(key.into(), Ok(answer));
    }

    pub fn fail(&self, key: &str, error: IntegrationError) {
        self.state.lock().unwrap().answers.insert(key.into(), Err(error));
    }

    /// Toda resposta passa a demorar isto.
    pub fn slow(&self, delay: std::time::Duration) {
        self.state.lock().unwrap().delay = delay;
    }

    pub fn calls(&self) -> Vec<String> {
        self.state.lock().unwrap().calls.iter().map(|(key, _)| key.clone()).collect()
    }

    /// Os parâmetros do último pedido do método.
    pub fn last(&self, method: &str) -> Value {
        let state = self.state.lock().unwrap();
        state.calls.iter().rev().find(|(key, _)| key.split(' ').next() == Some(method)).map(|(_, params)| params.clone()).unwrap_or_default()
    }

    pub fn clear_calls(&self) {
        self.state.lock().unwrap().calls.clear();
    }

    pub fn stored_files(&self) -> usize {
        self.state.lock().unwrap().files.len()
    }
}

impl ProviderHost for Fake {
    fn providers(&self) -> Arc<Vec<ProviderInfo>> {
        self.list.clone()
    }
    fn serves(&self, _provider: &ProviderId, _project: Option<Uuid>) -> bool {
        true
    }
    fn call<'a>(&'a self, _provider: &'a ProviderId, method: &'a str, mut params: Value) -> Reply<'a> {
        let key = key(method, &params);
        let mut state = self.state.lock().unwrap();
        // O conteúdo dos arquivos entra no registro, para o teste ver o que seria publicado.
        for file in params["files"].as_array_mut().into_iter().flatten() {
            if let Some(bytes) = file["file"].as_str().and_then(|id| state.files.get(id)) {
                file["text"] = json!(String::from_utf8_lossy(bytes));
            }
        }
        state.calls.push((key.clone(), params));
        let answer = state.answers.get(&key).cloned().unwrap_or_else(|| Err(IntegrationError::Service(format!("provedor falso: sem resposta para {key}"))));
        let delay = state.delay;
        Box::pin(async move {
            tokio::time::sleep(delay).await;
            answer
        })
    }
    fn put_file(&self, _provider: &ProviderId, bytes: Vec<u8>) -> String {
        let id = Uuid::new_v4().to_string();
        self.state.lock().unwrap().files.insert(id.clone(), bytes);
        id
    }
    fn take_file(&self, _provider: &ProviderId, id: &str) -> Option<Vec<u8>> {
        self.state.lock().unwrap().files.remove(id)
    }
    fn warn(&self, _provider: &ProviderId, _line: &str) {}
    fn git_helper(&self, _host: &str) -> Option<String> {
        None
    }
}

/// Uma fonte de itens de um plugin de fora, sem `work_items/source`.
pub fn jira(work_items: ItemFeatures) -> ProviderInfo {
    ProviderInfo {
        id: "jira".parse().unwrap(),
        plugin: "jira".into(),
        label: "Jira".into(),
        capabilities: vec![Capability::WorkItems],
        enabled: true,
        official: false,
        auto_pulls: false,
        cli: None,
        work_items,
        models: Default::default(),
        speech: Default::default(),
        pulls: PullFeatures::default(),
        rules: UrlRules::default(),
    }
}

/// Um pull request aberto, como o contrato o devolve.
pub fn pull(number: u32, branch: &str, commit: &str) -> Value {
    json!({ "number": number, "title": format!("PR {number}"), "state": "open", "branch": branch, "commit": commit, "same_repo": true })
}
