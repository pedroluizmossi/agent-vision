//! `av plugin`: os plugins do daemon pela API (`/api/plugins*`, só com o token mestre) e, para quem escreve
//! um plugin, `validate` (confere uma pasta sem daemon e sem executar nada), `check --run` (abre no sandbox
//! de verdade, numa cópia) e `dev` (copia para a pasta dos plugins, reinicia e segue o log a cada mudança).
//!
//! Regras:
//!
//! - **Nenhum comando liga um plugin sozinho.** `enable` mostra o que ele pede (rede, cada escopo, a
//!   autonomia máxima, o comando e o que oferece) antes de perguntar, e manda de volta exatamente o que
//!   mostrou; o `--yes` pula só a pergunta, não a lista.
//! - **O `dev` também não liga:** com o plugin desligado (ou pedindo outra coisa desde a aprovação), ele
//!   copia e avisa para rodar `av plugin enable`.
//! - A saída é montada pelas funções puras de `render.rs`; aqui ficam a conversa com o daemon e as regras
//!   que a CLI aplica antes de pedir (tipo dos valores da configuração, linhas novas do log).

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, bail};
use av_core::packages::{self, PackageRef, StorePackage, StoreState, StoreView};
use chrono::{DateTime, Utc};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::client::Client;
use crate::render::{self, color};

#[derive(Subcommand)]
pub enum PluginAction {
    /// Lista os plugins que a loja oferece, com a versão instalada aqui.
    Catalog,
    /// Instala um plugin da loja, sem ligar. Se ele já está instalado, passa para a versão da loja, com os dados e a configuração.
    InstallOfficial {
        /// Id do plugin ou do pacote dele (veja `av plugin catalog`).
        id: String,
    },
    /// Mostra a política JSON de um plugin ligado ou substitui as concessões após confirmação.
    Extensions {
        id: String,
        /// Arquivo JSON com a política completa. Use só referências a segredos.
        #[arg(long, conflicts_with = "revoke")]
        apply: Option<PathBuf>,
        /// Remove todas as concessões adicionais.
        #[arg(long)]
        revoke: bool,
        /// Confirma a alteração sem perguntar.
        #[arg(short, long)]
        yes: bool,
    },
    /// Lista os plugins da pasta do daemon: estado, estado de execução, versão e o motivo quando estão
    /// inválidos, bloqueados ou caídos.
    Ls,
    /// Liga um plugin: mostra o que ele pede (rede, cada escopo, a autonomia máxima, o comando e o que
    /// oferece) e pede confirmação. Liga com exatamente as permissões mostradas; se o manifesto mudar no
    /// meio, o daemon recusa.
    Enable {
        /// Id do plugin (o nome da pasta; veja `av plugin ls`).
        id: String,
        /// Não pergunta (as permissões continuam sendo mostradas antes).
        #[arg(short, long)]
        yes: bool,
        /// Liga sem liberar as ações de interface do manifesto (onde o plugin aparece no app); dá para
        /// liberar depois com `av plugin extensions`.
        #[arg(long)]
        no_actions: bool,
        /// No Windows, aceita executar esta versão sem sandbox, com acesso aos arquivos e à rede do usuário.
        #[arg(long)]
        trust_windows: bool,
    },
    /// Reinicia o processo de um plugin ligado (também tira do estado "caiu"). O que só sobe sob demanda
    /// volta na próxima chamada.
    Restart {
        /// Id do plugin (o nome da pasta; veja `av plugin ls`).
        id: String,
    },
    /// Desliga um plugin e encerra o processo dele (a configuração e a pasta `data` ficam).
    Disable {
        /// Id do plugin (o nome da pasta; veja `av plugin ls`).
        id: String,
    },
    /// Mostra o log do plugin (as últimas 500 linhas desde que o daemon subiu).
    Logs {
        /// Id do plugin (o nome da pasta; veja `av plugin ls`).
        id: String,
        /// Continua mostrando as linhas novas até Ctrl+C.
        #[arg(short, long)]
        follow: bool,
    },
    /// Lê ou muda a configuração de um plugin (o formulário gerado do esquema dele, no app).
    Config {
        #[command(subcommand)]
        action: PluginConfigAction,
    },
    /// Confere uma pasta de plugin sem daemon e sem executar nada: o `plugin.toml`, o esquema das
    /// configurações e se o sandbox aceita o interpretador (com a saída, quando não aceita). Sai com código 1
    /// se algo impede o plugin de rodar.
    Validate {
        /// Pasta do plugin (a de origem pode ter outro nome que não o id).
        dir: PathBuf,
    },
    /// Confere a pasta como o `validate` e, com `--run`, abre o plugin no sandbox de verdade (numa cópia
    /// temporária, sem daemon) e faz `initialize`, `tools/list` (se ele oferece ferramentas) e `shutdown`,
    /// relatando o que falhou. Sem sandbox disponível, diz isso e sai com erro.
    Check {
        /// Pasta do plugin.
        dir: PathBuf,
        /// Abre o plugin no sandbox (sem isto, só confere).
        #[arg(long)]
        run: bool,
    },
    /// Gera a pasta de um plugin novo a partir de um modelo embutido: `plugin.toml`, o esquema das
    /// configurações, o código (sobre o SDK) e um README. O resultado passa no `av plugin validate`.
    New {
        /// Id do plugin (`^[a-z][a-z0-9-]{1,31}$`), que também é o nome da pasta criada.
        id: String,
        /// Linguagem do código gerado.
        #[arg(long, value_enum, default_value = "rust")]
        lang: crate::plugin_new::Lang,
        /// O que o plugin oferece, separado por vírgula (events, tools, work-items, screen).
        #[arg(long, value_enum, value_delimiter = ',', default_value = "tools")]
        contributes: Vec<crate::plugin_new::Contribution>,
        /// Pasta onde criar `<id>/` (padrão: a atual).
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Instala um plugin de uma pasta ou de um `.tar.gz`: copia sem seguir links (um arquivo com link,
    /// caminho absoluto ou `..` é recusado), valida e mostra o que ele pede. Nunca liga. Sobre um id já
    /// instalado, mostra o que mudou no manifesto, pergunta e preserva a `data` e a configuração.
    Install {
        /// Pasta do plugin ou arquivo `.tar.gz`/`.tgz`.
        path: PathBuf,
        /// Não pergunta antes de substituir o instalado.
        #[arg(short, long)]
        yes: bool,
    },
    /// Remove um plugin: desliga e apaga a pasta dele inteira, com a `data` (não dá para desfazer). A
    /// configuração guardada no banco fica e volta se o plugin voltar.
    Rm {
        /// Id do plugin (o nome da pasta; veja `av plugin ls`).
        id: String,
        /// Não pergunta.
        #[arg(short, long)]
        yes: bool,
    },
    /// Ciclo de desenvolvimento: valida a pasta, copia para a pasta dos plugins do daemon (sem seguir links;
    /// a `data` instalada fica), reinicia o plugin e segue o log; a cada mudança nos arquivos da pasta,
    /// repete. Não liga o plugin: desligado, avisa para ligar com `av plugin enable`. Ctrl+C para.
    Dev {
        /// Pasta de origem do plugin.
        dir: PathBuf,
    },
}

#[derive(Subcommand)]
pub enum PluginConfigAction {
    /// Mostra os valores (com os padrões do esquema) e os campos que o plugin aceita.
    Get {
        /// Id do plugin (o nome da pasta; veja `av plugin ls`).
        id: String,
    },
    /// Muda valores: `chave=valor`, conferidos contra o esquema (número, `true`/`false`, uma das opções).
    /// `chave=` volta ao padrão.
    Set {
        /// Id do plugin (o nome da pasta; veja `av plugin ls`).
        id: String,
        /// `chave=valor`; repita para mudar mais de um.
        #[arg(required = true, value_name = "CHAVE=VALOR", value_parser = parse_assignment)]
        values: Vec<(String, String)>,
    },
}

// ------------------------------------------------------------------ o que a API devolve

/// Um plugin de `GET /api/plugins`. O que a CLI não usa fica em `extra`, para o `--json` sair inteiro.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginEntry {
    pub id: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub dir: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<ManifestView>,
    #[serde(default)]
    pub has_settings: bool,
    /// Já vem com o app: não tem pasta, aprovação nem remoção.
    #[serde(default)]
    pub embedded: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub changes: Vec<String>,
    /// Resumo do conteúdo da pasta (`sha256:...`, sem `data/`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// O conteúdo mudou desde a aprovação (o manifesto pode ser o mesmo).
    #[serde(default)]
    pub content_changed: bool,
    #[serde(default)]
    pub runtime: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_reason: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// O manifesto validado, como o daemon o mostra (textos de terceiros, já limitados por ele).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ManifestView {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub contributes: ContributesView,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provides: Option<ProvidesView>,
    #[serde(default)]
    pub permissions: PermissionsView,
    /// Os segredos que o usuário preenche para ele.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<LabelView>,
    /// Os sites que o daemon chama por ele.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub http: Vec<SiteView>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SiteView {
    pub host: String,
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

/// O serviço que o plugin integra e o que ele atende (`[provides]`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProvidesView {
    pub label: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContributesView {
    #[serde(default)]
    pub events: bool,
    #[serde(default)]
    pub tools: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_items: Option<WorkItemsView>,
    /// As ações de interface que o manifesto declara (onde o plugin aparece no app).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<ActionView>,
    /// Os eventos que ele avisa, para os gatilhos dos bots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<LabelView>,
    /// As conexões MCP que ele sugere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<LabelView>,
    /// Os comandos da conversa que ele oferece.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chat_commands: Vec<LabelView>,
}

/// O nome de algo que o manifesto declara; o resto segue como veio na saída em JSON.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LabelView {
    pub label: String,
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActionView {
    pub id: String,
    pub label: String,
    pub location: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkItemsView {
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionsView {
    #[serde(default)]
    pub network: bool,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub max_autonomy: Option<String>,
}

impl ManifestView {
    /// O manifesto que o `validate` leu, no mesmo formato do que a API devolve.
    pub fn from_manifest(manifest: &av_daemon::plugin_dev::Manifest) -> Self {
        serde_json::to_value(manifest).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }

    /// O corpo de `POST /api/plugins/{id}/enable`: exatamente o que foi mostrado.
    pub fn approval(&self) -> Value {
        json!({
            "network": self.permissions.network,
            "scopes": self.permissions.scopes,
            "max_autonomy": self.permissions.max_autonomy,
            "command": self.command,
        })
    }
}

/// `GET`/`PUT /api/plugins/{id}/config`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginConfig {
    #[serde(default)]
    pub schema: Option<SettingsSchemaView>,
    #[serde(default)]
    pub values: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsSchemaView {
    pub fields: Vec<SettingFieldView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingFieldView {
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub options: Vec<SelectOptionView>,
    #[serde(default)]
    pub default: Option<Value>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectOptionView {
    pub value: String,
    pub label: String,
}

/// Uma linha de `GET /api/plugins/{id}/logs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginLogLine {
    pub at: DateTime<Utc>,
    pub stream: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    pub line: String,
}

// ------------------------------------------------------------------ comandos

/// Os pacotes da loja que são plugins. Com a loja fora do alcance e nada guardado, o erro é o motivo.
fn store_plugins(store: StoreView) -> anyhow::Result<Vec<StorePackage>> {
    match store.state {
        StoreState::Off => bail!("a loja está desligada neste daemon (AV_STORE_URL=0)"),
        StoreState::Unpublished => bail!("a loja ainda não está disponível nesta versão"),
        StoreState::Ready => {}
    }
    if let Some(why) = &store.error {
        if store.packages.is_empty() {
            bail!("a loja não respondeu: {why}");
        }
        eprintln!("A loja não respondeu ({why}): este é o último catálogo recebido.");
    }
    Ok(store.packages.into_iter().filter(|package| packages::plugin_of(&package.items).is_some()).collect())
}

/// O pacote pelo id do plugin ou pelo dele, com o id do plugin.
fn find_plugin<'a>(offered: &'a [StorePackage], id: &str) -> Option<(&'a StorePackage, &'a str)> {
    let mut plugins = offered.iter().filter_map(|package| Some((package, packages::plugin_of(&package.items)?.id.as_str())));
    plugins.find(|(package, plugin)| *plugin == id || package.id == id)
}

/// Roda um `av plugin ...`.
pub async fn run(client: &Client, action: PluginAction, json_out: bool) -> anyhow::Result<ExitCode> {
    match action {
        PluginAction::Catalog => {
            client.ensure_daemon().await?;
            let offered = store_plugins(client.store().await?)?;
            if json_out { print_json(&offered)?; } else { print!("{}", render::plugin_catalog(&offered)); }
        }
        PluginAction::InstallOfficial { id } => {
            client.ensure_daemon().await?;
            let offered = store_plugins(client.store().await?)?;
            let (package, plugin) = find_plugin(&offered, &id).with_context(|| format!("a loja não tem o plugin {id} (veja `av plugin catalog`)"))?;
            client.install_package(&PackageRef { id: package.id.clone(), sha256: package.sha256.clone() }).await?;
            let item = client.plugins().await?.into_iter().find(|item| item.id == plugin).context("o plugin foi instalado, mas não apareceu na lista")?;
            if json_out {
                print_json(&item)?;
            } else {
                println!("{}", render::plugin_line(&item, color()));
                if item.status != "enabled" {
                    eprintln!("Para conferir o que ele pede e ligar: av plugin enable {plugin}");
                }
            }
        }
        PluginAction::Extensions { id, apply, revoke, yes } => {
            client.ensure_daemon().await?;
            let update = if let Some(path) = apply {
                let value: Value = serde_json::from_slice(&std::fs::read(&path).context("erro ao abrir a política")?)?;
                if !value.is_object() { bail!("a política precisa ser um objeto JSON") }
                Some(value)
            } else { revoke.then(|| json!({})) };
            if let Some(policy) = &update {
                eprintln!("Nova política de {id} (comandos de credencial rodam fora do sandbox):\n{}", serde_json::to_string_pretty(policy)?);
                if !confirm("Substituir as concessões e reiniciar o plugin?", yes)? {
                    return Ok(ExitCode::FAILURE);
                }
            }
            print_json(&client.plugin_extensions(&id, update.as_ref()).await?)?;
        }
        PluginAction::Validate { dir } => {
            let validation = av_daemon::plugin_dev::validate(&dir);
            if json_out {
                print_json(&validation)?;
            } else {
                print!("{}", render::plugin_validation(&validation, color()));
            }
            return Ok(if validation.ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE });
        }
        PluginAction::Ls => {
            client.ensure_daemon().await?;
            let list = client.plugins().await?;
            if json_out {
                print_json(&list)?;
            } else if list.is_empty() {
                let system = client.system_info().await.unwrap_or_default();
                let dir = system["plugins_dir"].as_str().unwrap_or("a pasta dos plugins");
                println!("nenhum plugin em {dir}");
            } else {
                print!("{}", render::plugins_text(&list, color()));
            }
        }
        PluginAction::Enable { id, yes, no_actions, trust_windows } => {
            client.ensure_daemon().await?;
            let entry = find(client, &id).await?;
            let Some(manifest) = entry.manifest.as_ref().filter(|_| entry.status != "invalid") else {
                bail!("o manifesto de {id} é inválido: {}", entry.error.as_deref().unwrap_or("sem detalhe"));
            };
            let windows = client.system_info().await?["windows_plugin_trust"] == true;
            if trust_windows && !windows {
                bail!("o daemon não aceita --trust-windows");
            }
            if entry.status == "enabled" && !trust_windows {
                eprintln!("{} já está ligado", manifest.name);
                if json_out {
                    print_json(&entry)?;
                }
                return Ok(ExitCode::SUCCESS);
            }
            if entry.embedded {
                // É código do próprio app: não há permissão a aprovar.
                let info = client.enable_plugin(&id, &manifest.approval()).await?;
                if json_out {
                    print_json(&info)?;
                } else {
                    println!("{}", render::plugin_line(&info, color()));
                }
                return Ok(ExitCode::SUCCESS);
            }
            eprint!("{}", render::plugin_permissions_for_host(manifest, &entry.changes, av_daemon::plugin_dev::scope_descriptions(), windows));
            if let Some(digest) = &entry.digest {
                eprintln!("Conteúdo da pasta (SHA-256, sem data/): {digest}");
            }
            if windows {
                eprintln!("ATENÇÃO: sem sandbox, este plugin pode ler e alterar arquivos, acessar credenciais, executar programas e usar a rede com os privilégios da sua conta. Ele pode reiniciar com o daemon.");
                if !trust_windows {
                    bail!("para confiar nesta versão, confira o código e use --trust-windows. --yes sozinho não autoriza a execução");
                }
                if entry.digest.is_none() {
                    bail!("não foi possível verificar o conteúdo do plugin");
                }
            }
            let actions = if no_actions { &[][..] } else { &manifest.contributes.actions[..] };
            if !actions.is_empty() && entry.digest.is_none() {
                bail!("o resumo da pasta do plugin está indisponível. Use --no-actions para ligar sem liberar ações de interface");
            }
            eprint!("{}", render::plugin_granted_actions(actions, manifest.contributes.actions.len()));
            if !confirm(&format!("Aprovar estas permissões e ligar {}?", manifest.name), yes)? {
                eprintln!("nada mudou");
                return Ok(ExitCode::FAILURE);
            }
            let mut approval = manifest.approval();
            approval["digest"] = json!(entry.digest);
            if windows { approval["windows_trusted"] = json!(true); }
            if !actions.is_empty() {
                approval["actions"] = json!(actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>());
            }
            let info = client.enable_plugin(&id, &approval).await.map_err(|e| {
                e.context("não deu para ligar (se o manifesto mudou enquanto você lia, rode de novo)")
            })?;
            if json_out {
                print_json(&info)?;
            } else {
                println!("{}", render::plugin_line(&info, color()));
            }
        }
        PluginAction::Restart { id } => {
            client.ensure_daemon().await?;
            let info = client.restart_plugin(&id).await?;
            if json_out {
                print_json(&info)?;
            } else {
                println!("{}", render::plugin_line(&info, color()));
            }
        }
        PluginAction::Check { dir, run } => {
            let validation = av_daemon::plugin_dev::validate(&dir);
            if !json_out {
                print!("{}", render::plugin_validation(&validation, color()));
            }
            if !validation.ok() || !run {
                if json_out {
                    print_json(&json!({ "validation": validation }))?;
                } else if validation.ok() {
                    eprintln!("para abrir no sandbox: av plugin check --run {}", crate::plugin_new::quoted(&dir));
                }
                return Ok(if validation.ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE });
            }
            let report = av_daemon::plugin_dev::check_run(&dir).await.map_err(anyhow::Error::msg)?;
            if json_out {
                print_json(&json!({ "validation": validation, "run": report }))?;
            } else {
                print!("{}", render::plugin_check_report(&report, color()));
            }
            return Ok(if report.ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE });
        }
        PluginAction::Dev { dir } => {
            client.ensure_daemon().await?;
            let plugins_dir = plugins_dir(client).await?;
            dev(client, &dir, &plugins_dir, json_out).await?;
        }
        PluginAction::New { id, lang, contributes, dir } => {
            let parent = match dir {
                Some(dir) => dir,
                None => std::env::current_dir()?,
            };
            let created = crate::plugin_new::generate(&parent, &id, lang, &contributes)?;
            let validation = av_daemon::plugin_dev::validate(&created);
            if json_out {
                print_json(&json!({ "dir": created, "validation": validation }))?;
            } else {
                print!("{}", crate::plugin_new::next_steps(&created, &id, lang));
                for warning in &validation.warnings {
                    eprintln!("aviso: {warning}");
                }
            }
        }
        PluginAction::Install { path, yes } => {
            client.ensure_daemon().await?;
            let plugins_dir = plugins_dir(client).await?;
            let installed = install(&path, &plugins_dir, yes).await?;
            let Some(installed) = installed else {
                eprintln!("nada mudou");
                return Ok(ExitCode::FAILURE);
            };
            if json_out {
                print_json(&installed)?;
            } else {
                print!("{}", render::plugin_installed(&installed));
            }
            after_install(client, &installed.manifest.id, installed.replaced.is_some()).await?;
        }
        PluginAction::Rm { id, yes } => {
            client.ensure_daemon().await?;
            let plugins_dir = plugins_dir(client).await?;
            let entry = find(client, &id).await?;
            if entry.embedded {
                bail!("{id} já vem com o app e não tem pasta para apagar: use `av plugin disable {id}` para desligá-lo");
            }
            eprintln!(
                "Isto apaga {} inteira, inclusive data/ (o estado do plugin), e os segredos dele no chaveiro. Não dá para desfazer. A configuração no banco fica.",
                entry.dir
            );
            if !confirm(&format!("Remover o plugin {id}?"), yes)? {
                eprintln!("nada mudou");
                return Ok(ExitCode::FAILURE);
            }
            if entry.enabled {
                // Desligado antes: o processo para, e um plugin que volte para a pasta não sobe sozinho.
                client.disable_plugin(&id).await?;
            }
            let plugin = id.clone();
            let dir = tokio::task::spawn_blocking(move || av_daemon::plugin_dev::remove_installed(&plugins_dir, &id))
                .await?
                .map_err(anyhow::Error::msg)?;
            if let Err(e) = client.forget_plugin_secrets(&plugin).await {
                eprintln!("os segredos de {plugin} podem ter ficado no chaveiro: {e:#}");
            }
            if json_out {
                print_json(&json!({ "removed": dir }))?;
            } else {
                println!("{} removido", dir.display());
            }
        }
        PluginAction::Disable { id } => {
            client.ensure_daemon().await?;
            let info = client.disable_plugin(&id).await?;
            if json_out {
                print_json(&info)?;
            } else {
                println!("{}", render::plugin_line(&info, color()));
            }
        }
        PluginAction::Logs { id, follow } => {
            client.ensure_daemon().await?;
            let mut seen = client.plugin_logs(&id).await?;
            for line in &seen {
                print_log(line, json_out)?;
            }
            if follow {
                loop {
                    tokio::time::sleep(LOG_POLL).await;
                    let current = client.plugin_logs(&id).await?;
                    for line in new_log_lines(&seen, &current) {
                        print_log(line, json_out)?;
                    }
                    seen = current;
                }
            }
        }
        PluginAction::Config { action: PluginConfigAction::Get { id } } => {
            client.ensure_daemon().await?;
            let config = client.plugin_config(&id).await?;
            if json_out {
                print_json(&config)?;
            } else {
                print!("{}", render::plugin_config_text(&config));
            }
        }
        PluginAction::Config { action: PluginConfigAction::Set { id, values } } => {
            client.ensure_daemon().await?;
            let current = client.plugin_config(&id).await?;
            let merged = apply_settings(&current, &values)?;
            let saved = client.set_plugin_config(&id, &merged).await?;
            if json_out {
                print_json(&saved)?;
            } else {
                print!("{}", render::plugin_config_text(&saved));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// De quanto em quanto tempo o `logs -f` relê o log (o daemon não manda as linhas pelo barramento).
const LOG_POLL: Duration = Duration::from_secs(1);
/// De quanto em quanto tempo o `dev` olha a pasta de origem.
const WATCH_POLL: Duration = Duration::from_millis(500);
/// Depois de perceber uma mudança, quanto o `dev` espera a pasta parar de mudar (um editor grava em partes).
const SETTLE: Duration = Duration::from_millis(300);

/// A pasta dos plugins do daemon (`plugins_dir` de `GET /api/system`), onde o `dev` e o `install` copiam.
async fn plugins_dir(client: &Client) -> anyhow::Result<PathBuf> {
    let system = client.system_info().await?;
    let Some(dir) = system["plugins_dir"].as_str() else {
        bail!("o daemon não tem pasta de plugins (banco em memória?)");
    };
    Ok(PathBuf::from(dir))
}

/// Instala de uma pasta ou de um `.tar.gz`. Mostra o que o plugin pede e, sobre um instalado, o que mudou no
/// manifesto, perguntando antes de substituir. `None`: o usuário desistiu.
async fn install(
    path: &std::path::Path,
    plugins_dir: &std::path::Path,
    yes: bool,
) -> anyhow::Result<Option<av_daemon::plugin_dev::Installed>> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let archive = path.is_file() && (name.ends_with(".tar.gz") || name.ends_with(".tgz"));
    if path.is_file() && !archive {
        bail!("{} não é uma pasta nem um .tar.gz", path.display());
    }
    // O `.tar.gz` é extraído numa pasta oculta ao lado da pasta dos plugins (apagada no fim).
    let extracted = if archive {
        let (file, to) = (path.to_owned(), plugins_dir.to_owned());
        Some(tokio::task::spawn_blocking(move || av_daemon::plugin_dev::extract_archive(&file, &to)).await?.map_err(anyhow::Error::msg)?)
    } else {
        None
    };
    let source = extracted.as_ref().map(|e| e.root.clone()).unwrap_or_else(|| path.to_owned());
    let validation = av_daemon::plugin_dev::validate(&source);
    if !validation.ok() {
        eprint!("{}", render::plugin_validation(&validation, false));
        bail!("o plugin não passa no validate: nada foi instalado");
    }
    let manifest = validation.manifest.as_ref().expect("validação ok tem manifesto");
    let view = ManifestView::from_manifest(manifest);
    eprint!("{}", render::plugin_permissions(&view, &[], av_daemon::plugin_dev::scope_descriptions()));
    if let Some(existing) = av_daemon::plugin_dev::installed_manifest(plugins_dir, &manifest.id) {
        let changes = match &existing {
            Ok(old) => av_daemon::plugin_dev::manifest_changes(old, manifest),
            Err(e) => vec![format!("o instalado é inválido ({e})")],
        };
        if changes.is_empty() {
            eprintln!("Já existe {} instalado com o mesmo manifesto: os arquivos são substituídos.", manifest.id);
        } else {
            eprintln!("Já existe {} instalado; muda no manifesto:", manifest.id);
            for change in &changes {
                eprintln!("  {change}");
            }
        }
        if !confirm(&format!("Substituir o {} instalado (a data e a configuração ficam)?", manifest.id), yes)? {
            return Ok(None);
        }
    }
    let (from, to) = (source.clone(), plugins_dir.to_owned());
    let installed = tokio::task::spawn_blocking(move || av_daemon::plugin_dev::install_dir(&from, &to))
        .await?
        .map_err(anyhow::Error::msg)?;
    drop(extracted);
    Ok(Some(installed))
}

/// Depois de instalar: reinicia o que já estava ligado (o código mudou) e diz o que falta para ligar.
async fn after_install(client: &Client, id: &str, replaced: bool) -> anyhow::Result<()> {
    let entry = find(client, id).await?;
    match entry.status.as_str() {
        "enabled" if replaced => {
            let info = client.restart_plugin(id).await?;
            eprintln!("estava ligado: reiniciado ({})", render::plugin_line(&info, false));
        }
        "enabled" => {}
        "invalid" => eprintln!("o daemon vê {id} como inválido: {}", entry.error.as_deref().unwrap_or("sem detalhe")),
        status => eprintln!("{}", waiting_notice(id, status == "needs_approval", in_task())),
    }
    Ok(())
}

/// Este `av` foi chamado por um agent, de dentro de uma tarefa do agent-vision.
pub fn in_task() -> bool {
    std::env::var_os(av_core::adapters::TASK_ENV).is_some()
}

/// A linha que a conversa do app troca pelo cartão **Revisar e ligar** (`app/src/lib/plugin-review.ts`).
const REVIEW_MARK: &str = "agent-vision:plugin-review";

/// O que falta para o plugin instalado rodar. Numa tarefa, quem liga é o usuário, pelo cartão.
fn waiting_notice(id: &str, changed: bool, in_task: bool) -> String {
    let state = if changed { "código ou permissões mudaram desde a aprovação" } else { "instalado e desligado" };
    if in_task {
        return format!("{state}: o usuário revisa e liga pelo cartão desta conversa, ou em Configurações → Plugins\n{REVIEW_MARK} {id}");
    }
    if changed {
        format!("{state}: aprove de novo com `av plugin enable {id}`")
    } else {
        format!("{state}: ligue com `av plugin enable {id}`, que mostra as permissões antes")
    }
}

/// O laço do `av plugin dev`: copia, reinicia e segue o log; repete a cada mudança na pasta de origem.
async fn dev(client: &Client, dir: &std::path::Path, plugins_dir: &std::path::Path, json_out: bool) -> anyhow::Result<()> {
    let source = dir.canonicalize().with_context(|| format!("não deu para abrir {}", dir.display()))?;
    eprintln!("copiando {} para {} a cada mudança (Ctrl+C para parar)", source.display(), plugins_dir.display());
    loop {
        let snapshot = av_daemon::plugin_dev::source_snapshot(&source);
        let (id, mut seen) = match dev_cycle(client, &source, plugins_dir).await {
            Ok(found) => found,
            Err(e) => {
                eprintln!("erro: {e:#}");
                (None, Vec::new())
            }
        };
        let mut last_poll = std::time::Instant::now();
        loop {
            tokio::time::sleep(WATCH_POLL).await;
            if let Some(id) = &id
                && last_poll.elapsed() >= LOG_POLL
            {
                last_poll = std::time::Instant::now();
                if let Ok(current) = client.plugin_logs(id).await {
                    for line in new_log_lines(&seen, &current) {
                        print_log(line, json_out)?;
                    }
                    seen = current;
                }
            }
            if av_daemon::plugin_dev::source_snapshot(&source) != snapshot {
                // Espera a pasta parar de mudar.
                let mut last = av_daemon::plugin_dev::source_snapshot(&source);
                loop {
                    tokio::time::sleep(SETTLE).await;
                    let now = av_daemon::plugin_dev::source_snapshot(&source);
                    if now == last {
                        break;
                    }
                    last = now;
                }
                eprintln!("a pasta mudou: copiando de novo");
                break;
            }
        }
    }
}

/// Uma volta do `dev`: valida, copia e reinicia o plugin ligado. Devolve o id e o log de antes do reinício
/// (o que vier depois é mostrado).
async fn dev_cycle(
    client: &Client,
    source: &std::path::Path,
    plugins_dir: &std::path::Path,
) -> anyhow::Result<(Option<String>, Vec<PluginLogLine>)> {
    let validation = av_daemon::plugin_dev::validate(source);
    if !validation.ok() {
        eprint!("{}", render::plugin_validation(&validation, false));
        bail!("a pasta não passa no validate: corrija e salve, que o dev tenta de novo");
    }
    let (from, to) = (source.to_owned(), plugins_dir.to_owned());
    let installed = tokio::task::spawn_blocking(move || av_daemon::plugin_dev::install_dir(&from, &to))
        .await?
        .map_err(anyhow::Error::msg)?;
    eprint!("{}", render::plugin_installed(&installed));
    let id = installed.manifest.id.clone();
    let seen = client.plugin_logs(&id).await.unwrap_or_default();
    let entry = find(client, &id).await?;
    match entry.status.as_str() {
        "enabled" => {
            let info = client.restart_plugin(&id).await?;
            eprintln!("reiniciado: {}", render::plugin_line(&info, false));
        }
        "needs_approval" => eprintln!(
            "{id} pede outra coisa desde a aprovação ({}): aprove de novo com `av plugin enable {id}`",
            entry.changes.join(", ")
        ),
        "invalid" => eprintln!("o daemon vê {id} como inválido: {}", entry.error.as_deref().unwrap_or("sem detalhe")),
        _ => eprintln!("{id} não está ligado: ligue com `av plugin enable {id}` (o dev não liga sozinho); as próximas mudanças também são copiadas"),
    }
    Ok((Some(id), seen))
}

async fn find(client: &Client, id: &str) -> anyhow::Result<PluginEntry> {
    client
        .plugins()
        .await?
        .into_iter()
        .find(|p| p.id == id)
        .with_context(|| format!("plugin não encontrado: {id} (veja `av plugin ls`)"))
}

fn print_log(line: &PluginLogLine, json_out: bool) -> anyhow::Result<()> {
    if json_out {
        println!("{}", serde_json::to_string(line)?);
    } else {
        println!("{}", render::plugin_log_line(line, color()));
    }
    Ok(())
}

fn print_json(value: &impl Serialize) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

/// Pergunta sim ou não no terminal. Com `yes`, sim sem perguntar; sem terminal e sem `yes`, erro (nada de
/// aprovar por uma entrada que ninguém lê).
pub fn confirm(question: &str, yes: bool) -> anyhow::Result<bool> {
    use std::io::{BufRead, IsTerminal, Write};
    if yes {
        return Ok(true);
    }
    if !std::io::stdin().is_terminal() {
        bail!("sem terminal para confirmar: rode num terminal ou passe --yes");
    }
    eprint!("{question} [s/N] ");
    std::io::stderr().flush()?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    Ok(is_yes(&answer))
}

fn is_yes(answer: &str) -> bool {
    matches!(answer.trim().to_lowercase().as_str(), "s" | "sim" | "y" | "yes")
}

/// `chave=valor` da linha de comando.
fn parse_assignment(text: &str) -> Result<(String, String), String> {
    let (key, value) = text.split_once('=').ok_or_else(|| format!("{text}: use chave=valor"))?;
    let key = key.trim();
    if key.is_empty() {
        return Err(format!("{text}: falta a chave (use chave=valor)"));
    }
    Ok((key.to_owned(), value.to_owned()))
}

/// Os valores atuais com as mudanças pedidas, cada uma convertida pelo tipo do campo. O daemon confere de
/// novo ao salvar; aqui a mensagem já diz o que o campo aceita.
fn apply_settings(current: &PluginConfig, assignments: &[(String, String)]) -> anyhow::Result<Map<String, Value>> {
    let Some(schema) = &current.schema else { bail!("este plugin não tem configurações") };
    let mut values = current.values.clone();
    for (key, text) in assignments {
        let Some(field) = schema.fields.iter().find(|f| &f.key == key) else {
            let keys: Vec<&str> = schema.fields.iter().map(|f| f.key.as_str()).collect();
            bail!("configuração desconhecida: {key} (o plugin aceita: {})", keys.join(", "));
        };
        if text.is_empty() {
            values.remove(key);
            continue;
        }
        values.insert(key.clone(), setting_value(field, text)?);
    }
    Ok(values)
}

fn setting_value(field: &SettingFieldView, text: &str) -> anyhow::Result<Value> {
    let key = &field.key;
    Ok(match field.kind.as_str() {
        "number" => {
            // `inf` e `nan` são números para o Rust e `null` no JSON: o daemon voltaria ao padrão sem avisar.
            let number = text.trim().parse::<f64>().ok().filter(|n| n.is_finite());
            let number = number.with_context(|| format!("{key}: esperado um número, veio {text:?}"))?;
            if number.fract() == 0.0 && number.abs() < 9e15 {
                json!(number as i64)
            } else {
                json!(number)
            }
        }
        "boolean" => match text.trim().to_lowercase().as_str() {
            "true" | "sim" | "s" | "1" | "on" => json!(true),
            "false" | "não" | "nao" | "n" | "0" | "off" => json!(false),
            _ => bail!("{key}: esperado true ou false, veio {text:?}"),
        },
        "select" => {
            if !field.options.iter().any(|o| o.value == text) {
                let options: Vec<&str> = field.options.iter().map(|o| o.value.as_str()).collect();
                bail!("{key}: {text:?} não é uma das opções ({})", options.join(", "));
            }
            json!(text)
        }
        _ => json!(text),
    })
}

/// As linhas de `current` que vieram depois das de `seen`. O log é uma janela das últimas linhas: acha a
/// última linha vista em `current` e devolve o que vem depois; se ela saiu da janela, tudo é novo.
pub fn new_log_lines<'a>(seen: &[PluginLogLine], current: &'a [PluginLogLine]) -> &'a [PluginLogLine] {
    let Some(last) = seen.last() else { return current };
    // Linhas iguais no mesmo instante: conta quantas iguais à última havia no fim de `seen`.
    let repeated = seen.iter().rev().take_while(|l| *l == last).count();
    match current.iter().rposition(|l| l == last) {
        Some(end) => {
            let start = current[..=end].iter().rev().take_while(|l| *l == last).count();
            // Se `current` tem mais cópias da última do que `seen`, as que sobram são novas.
            let skip = end + 1 - start.saturating_sub(repeated);
            &current[skip.min(current.len())..]
        }
        // Saiu da janela (ou o daemon subiu de novo, com o log da memória zerado): tudo é novo.
        None => current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numa_tarefa_o_aviso_leva_a_marca_do_cartao_e_nao_ensina_a_ligar() {
        for changed in [false, true] {
            let notice = waiting_notice("contador", changed, true);
            assert_eq!(notice.lines().last(), Some("agent-vision:plugin-review contador"));
            assert!(!notice.contains("enable"));
            let terminal = waiting_notice("contador", changed, false);
            assert!(terminal.contains("av plugin enable contador") && !terminal.contains(REVIEW_MARK));
        }
    }

    fn line(secs: i64, text: &str) -> PluginLogLine {
        PluginLogLine {
            at: DateTime::from_timestamp(1_800_000_000 + secs, 0).unwrap(),
            stream: "plugin".into(),
            level: Some("info".into()),
            line: text.into(),
        }
    }

    fn view(packages: Value, extra: Value) -> StoreView {
        let mut view = json!({ "state": "ready", "packages": packages, "generated_at": null, "checked_at": null, "error": null });
        view.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(view).unwrap()
    }

    fn package(id: &str, item: Value, extra: Value) -> Value {
        let both = |text: &str| json!({ "pt": text, "en": text });
        let mut package = json!({
            "id": id, "version": "1.1.0", "sha256": "ab", "size": 1, "name": both("My TODO"), "summary": both("pendências"), "author": "a",
            "license": "MIT", "items": [item], "needs_app": null, "installed": null, "update": false,
        });
        package.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        package
    }

    fn todo(extra: Value) -> Value {
        let asks = json!({ "network": false, "scopes": [], "max_autonomy": null, "command": ["/usr/bin/node", "../main.ts"] });
        package("todo-plugin", json!({ "id": "todo", "name": { "pt": "My TODO", "en": "My TODO" }, "type": "plugin", "path": "plugin", "asks": asks }), extra)
    }

    #[test]
    fn o_catalogo_da_loja_acha_o_plugin_pelo_id_dele_ou_do_pacote() {
        let offered = store_plugins(view(json!([todo(json!({}))]), json!({}))).unwrap();
        for id in ["todo", "todo-plugin"] {
            assert_eq!(find_plugin(&offered, id).map(|(package, plugin)| (package.id.as_str(), plugin)), Some(("todo-plugin", "todo")));
        }
        assert!(find_plugin(&offered, "outro").is_none());
        assert_eq!(render::plugin_catalog(&offered), "todo  1.1.0  My TODO  pendências\n");
        for (extra, end) in [
            (json!({ "installed": "1.1.0" }), "(instalado)\n"),
            (json!({ "installed": "1.0.0", "update": true }), "(instalado: 1.0.0, há versão nova)\n"),
            (json!({ "needs_app": "9.0.0" }), "(pede o agent-vision 9.0.0 ou mais novo)\n"),
        ] {
            let offered = store_plugins(view(json!([todo(extra)]), json!({}))).unwrap();
            assert!(render::plugin_catalog(&offered).ends_with(end));
        }
        assert_eq!(render::plugin_catalog(&[]), "nenhum plugin na loja\n");
    }

    #[test]
    fn a_loja_fora_do_ar_diz_por_que_e_o_catalogo_guardado_ainda_serve() {
        let why = |packages, extra| store_plugins(view(packages, extra)).unwrap_err().to_string();
        assert!(why(json!([]), json!({ "error": "sem conexão" })).contains("sem conexão"));
        assert!(why(json!([]), json!({ "state": "off" })).contains("AV_STORE_URL=0"));
        assert_eq!(store_plugins(view(json!([todo(json!({}))]), json!({ "error": "sem conexão" }))).unwrap().len(), 1);
    }

    #[test]
    fn linhas_novas_do_log_sem_repetir() {
        let a = [line(1, "a"), line(2, "b")];
        let b = [line(1, "a"), line(2, "b"), line(3, "c")];
        assert_eq!(new_log_lines(&a, &b), &b[2..]);
        assert!(new_log_lines(&b, &b).is_empty());
        assert_eq!(new_log_lines(&[], &b), &b[..]);
        // A janela andou: a última vista ainda está lá.
        let c = [line(2, "b"), line(3, "c"), line(4, "d")];
        assert_eq!(new_log_lines(&b, &c), &c[2..]);
        // A última vista saiu da janela e tudo é mais novo.
        let d = [line(5, "e"), line(6, "f")];
        assert_eq!(new_log_lines(&b, &d), &d[..]);
        // Mesma linha duas vezes no mesmo instante: a segunda é nova.
        let e = [line(1, "a"), line(2, "b"), line(2, "b")];
        assert_eq!(new_log_lines(&a, &e), &e[2..]);
    }

    fn config() -> PluginConfig {
        serde_json::from_value(json!({
            "schema": { "fields": [
                { "key": "limit", "label": "Limite", "type": "number", "default": 3 },
                { "key": "dry", "label": "Simular", "type": "boolean" },
                { "key": "board", "label": "Quadro", "type": "select", "options": [{ "value": "a", "label": "A" }, { "value": "b", "label": "B" }] },
                { "key": "prefix", "label": "Prefixo", "type": "text" }
            ]},
            "values": { "limit": 3, "board": "a" }
        }))
        .unwrap()
    }

    #[test]
    fn configuracao_converte_pelo_tipo_do_campo() {
        let set = |pairs: &[(&str, &str)]| {
            let pairs: Vec<(String, String)> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            apply_settings(&config(), &pairs)
        };
        let values = set(&[("limit", "7"), ("dry", "sim"), ("board", "b"), ("prefix", "x=y")]).unwrap();
        assert_eq!(Value::Object(values), json!({ "limit": 7, "dry": true, "board": "b", "prefix": "x=y" }));
        assert_eq!(set(&[("limit", "2.5")]).unwrap()["limit"], json!(2.5));
        assert!(!set(&[("limit", "")]).unwrap().contains_key("limit"), "vazio volta ao padrão");
        assert!(set(&[("limit", "muitos")]).unwrap_err().to_string().contains("número"));
        assert!(set(&[("limit", "inf")]).is_err() && set(&[("limit", "NaN")]).is_err() && set(&[("limit", "1e999")]).is_err());
        assert!(set(&[("dry", "talvez")]).unwrap_err().to_string().contains("true ou false"));
        assert!(set(&[("board", "z")]).unwrap_err().to_string().contains("a, b"));
        assert!(set(&[("senha", "x")]).unwrap_err().to_string().contains("limit, dry, board, prefix"));
        let sem = PluginConfig { schema: None, values: Map::new() };
        assert!(apply_settings(&sem, &[("a".into(), "1".into())]).is_err());
    }

    #[test]
    fn chave_valor_da_linha_de_comando() {
        assert_eq!(parse_assignment("a=b=c").unwrap(), ("a".into(), "b=c".into()));
        assert_eq!(parse_assignment("a=").unwrap(), ("a".into(), String::new()));
        assert!(parse_assignment("a").is_err() && parse_assignment("=b").is_err());
        assert!(is_yes("S\n") && is_yes("sim") && !is_yes("") && !is_yes("n"));
    }

    /// Um plugin só de ferramentas (sobe sob demanda: ligar não abre processo) na pasta do daemon de teste.
    fn instalar(plugins: &std::path::Path) {
        let dir = plugins.join("fluxo");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin/plugin"), "").unwrap();
        std::fs::write(
            dir.join("plugin.toml"),
            "id = \"fluxo\"\nname = \"Fluxo\"\nversion = \"1\"\napi = 1\ncommand = [\"bin/plugin\"]\n\
             [contributes]\ntools = true\nsettings = \"s.json\"\n[permissions]\nscopes = [\"tasks:read\"]\n",
        )
        .unwrap();
        std::fs::write(dir.join("s.json"), r#"{"fields": [{"key": "limit", "label": "Limite", "type": "number", "default": 2}]}"#).unwrap();
    }

    /// O estado do plugin de teste; os que vêm no app também estão na lista.
    async fn status(client: &Client) -> String {
        client.plugins().await.unwrap().into_iter().find(|p| p.id == "fluxo").expect("fluxo na lista").status
    }

    #[tokio::test]
    async fn ligar_configurar_e_desligar_pelo_av_plugin() {
        let tmp = tempfile::tempdir().unwrap();
        instalar(&tmp.path().join("plugins"));
        let manifest = tmp.path().join("plugins/fluxo/plugin.toml");
        let text = std::fs::read_to_string(&manifest).unwrap();
        let text = text.replace("tools = true", "tools = true\nactions = [{id=\"resumo\",label=\"Resumo\",location=\"screen\"}]");
        std::fs::write(manifest, text).unwrap();
        let config = av_daemon::Config { db_path: tmp.path().join("agent-vision.db"), ..av_daemon::Config::for_tests() };
        let (client, daemon, stop) = crate::client::tests::test_daemon(config).await;

        assert_eq!(status(&client).await, "disabled");
        let enable = PluginAction::Enable { id: "fluxo".into(), yes: true, trust_windows: cfg!(windows), no_actions: false };
        assert_eq!(run(&client, enable, true).await.unwrap(), ExitCode::SUCCESS);
        assert_eq!(status(&client).await, "enabled");
        assert!(tmp.path().join("plugins/fluxo/data").is_dir());
        let extensions = client.plugin_extensions("fluxo", None).await.unwrap();
        assert_eq!(extensions["actions"], json!([{"id":"resumo","label":"Resumo","location":"screen"}]));

        assert_eq!(run(&client, PluginAction::Disable { id: "fluxo".into() }, true).await.unwrap(), ExitCode::SUCCESS);
        let enable = PluginAction::Enable { id: "fluxo".into(), yes: true, trust_windows: cfg!(windows), no_actions: true };
        assert_eq!(run(&client, enable, true).await.unwrap(), ExitCode::SUCCESS);
        let extensions = client.plugin_extensions("fluxo", None).await.unwrap();
        assert_eq!(extensions["actions"], json!([]));

        let policy = tmp.path().join("policy.json");
        std::fs::write(&policy, r#"{"interval_secs":120}"#).unwrap();
        for revoke in [false, true] {
            let cmd = PluginAction::Extensions { id: "fluxo".into(), apply: (!revoke).then(||policy.clone()), revoke, yes:true };
            assert_eq!(run(&client,cmd,true).await.unwrap(), ExitCode::SUCCESS);
            assert_eq!(client.plugin_extensions("fluxo",None).await.unwrap()["interval_secs"],json!((!revoke).then_some(120)));
        }
        let set = PluginConfigAction::Set { id: "fluxo".into(), values: vec![("limit".into(), "5".into())] };
        assert_eq!(run(&client, PluginAction::Config { action: set }, true).await.unwrap(), ExitCode::SUCCESS);
        assert_eq!(client.plugin_config("fluxo").await.unwrap().values["limit"], json!(5));
        let set = PluginConfigAction::Set { id: "fluxo".into(), values: vec![("limit".into(), "x".into())] };
        assert!(run(&client, PluginAction::Config { action: set }, true).await.is_err());

        assert_eq!(run(&client, PluginAction::Disable { id: "fluxo".into() }, true).await.unwrap(), ExitCode::SUCCESS);
        assert_eq!(status(&client).await, "disabled");
        let err = run(&client, PluginAction::Enable { id: "nada".into(), yes: true, trust_windows: cfg!(windows), no_actions: false }, true).await.unwrap_err();
        assert!(err.to_string().contains("plugin não encontrado: nada"), "{err}");
        let _ = stop.send(());
        daemon.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn dev_copia_e_so_reinicia_o_que_ja_esta_ligado() {
        let tmp = tempfile::tempdir().unwrap();
        // A origem, com outro nome, fora da pasta dos plugins.
        instalar(&tmp.path().join("origem"));
        let source = tmp.path().join("origem/fluxo");
        let config = av_daemon::Config { db_path: tmp.path().join("agent-vision.db"), ..av_daemon::Config::for_tests() };
        let (client, daemon, stop) = crate::client::tests::test_daemon(config).await;
        let plugins_dir = plugins_dir(&client).await.unwrap();
        assert_eq!(plugins_dir, tmp.path().join("plugins"));

        // Só o desenvolvimento sem privilégios recarrega sem pedir nova aprovação.
        let manifest = source.join("plugin.toml");
        let text = std::fs::read_to_string(&manifest).unwrap();
        std::fs::write(manifest, text.replace("[\"tasks:read\"]","[]")).unwrap();
        let (id, _) = dev_cycle(&client, &source, &plugins_dir).await.unwrap();
        assert_eq!(id.as_deref(), Some("fluxo"));
        assert!(plugins_dir.join("fluxo/plugin.toml").is_file());
        // Copiou, mas não ligou.
        assert_eq!(status(&client).await, "disabled");

        assert_eq!(run(&client, PluginAction::Enable { id: "fluxo".into(), yes: true, trust_windows: cfg!(windows), no_actions: false }, true).await.unwrap(), ExitCode::SUCCESS);
        std::fs::write(source.join("novo.txt"), "x").unwrap();
        dev_cycle(&client, &source, &plugins_dir).await.unwrap();
        assert!(plugins_dir.join("fluxo/novo.txt").is_file());
        // No Windows, o modo sem sandbox exige nova aprovação mesmo sem escopos sensíveis.
        let expected = if cfg!(windows) { "needs_approval" } else { "enabled" };
        assert_eq!(status(&client).await, expected);
        let log = client.plugin_logs("fluxo").await.unwrap();
        assert_eq!(log.iter().any(|l| l.line.contains("reiniciando a pedido do usuário")), !cfg!(windows), "{log:?}");

        // Uma origem inválida não é copiada.
        std::fs::write(source.join("plugin.toml"), "id = \"fluxo\"\n").unwrap();
        assert!(dev_cycle(&client, &source, &plugins_dir).await.is_err());
        assert!(plugins_dir.join("fluxo/novo.txt").is_file());
        let _ = stop.send(());
        daemon.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn install_nao_liga_reinstala_preservando_data_e_rm_apaga() {
        let tmp = tempfile::tempdir().unwrap();
        instalar(&tmp.path().join("origem"));
        let source = tmp.path().join("origem/fluxo");
        let config = av_daemon::Config { db_path: tmp.path().join("agent-vision.db"), ..av_daemon::Config::for_tests() };
        let (client, daemon, stop) = crate::client::tests::test_daemon(config).await;
        let installed = tmp.path().join("plugins/fluxo");

        let install = |yes: bool| PluginAction::Install { path: source.clone(), yes };
        assert_eq!(run(&client, install(false), true).await.unwrap(), ExitCode::SUCCESS);
        assert!(installed.join("plugin.toml").is_file());
        assert_eq!(status(&client).await, "disabled", "instalar nunca liga");

        // Ligado, com estado em `data` e configuração: a reinstalação (que pergunta; aqui `--yes`) preserva.
        assert_eq!(run(&client, PluginAction::Enable { id: "fluxo".into(), yes: true, trust_windows: cfg!(windows), no_actions: false }, true).await.unwrap(), ExitCode::SUCCESS);
        std::fs::write(installed.join("data/estado"), "meu").unwrap();
        let set = PluginConfigAction::Set { id: "fluxo".into(), values: vec![("limit".into(), "9".into())] };
        assert_eq!(run(&client, PluginAction::Config { action: set }, true).await.unwrap(), ExitCode::SUCCESS);
        // Sem terminal e sem `--yes`, substituir é recusado.
        assert!(run(&client, install(false), true).await.unwrap_err().to_string().contains("--yes"));
        std::fs::write(source.join("novo.txt"), "x").unwrap();
        assert_eq!(run(&client, install(true), true).await.unwrap(), ExitCode::SUCCESS);
        assert!(installed.join("novo.txt").is_file());
        assert_eq!(std::fs::read_to_string(installed.join("data/estado")).unwrap(), "meu");
        assert_eq!(client.plugin_config("fluxo").await.unwrap().values["limit"], json!(9));
        assert_eq!(status(&client).await, "needs_approval");

        // Não é pasta nem .tar.gz.
        let solto = tmp.path().join("solto.txt");
        std::fs::write(&solto, "x").unwrap();
        assert!(run(&client, PluginAction::Install { path: solto, yes: true }, true).await.is_err());

        assert!(run(&client, PluginAction::Rm { id: "fluxo".into(), yes: false }, true).await.is_err(), "sem terminal, pede --yes");
        assert!(installed.exists());
        assert_eq!(run(&client, PluginAction::Rm { id: "fluxo".into(), yes: true }, true).await.unwrap(), ExitCode::SUCCESS);
        assert!(!installed.exists());
        assert!(client.plugins().await.unwrap().iter().all(|p| p.embedded), "só sobram os que vêm no app");
        let _ = stop.send(());
        daemon.await.unwrap().unwrap();
    }

    #[test]
    fn aprovacao_leva_exatamente_o_que_o_manifesto_pede() {
        let manifest: ManifestView = serde_json::from_value(json!({
            "id": "fluxo", "name": "Fluxo", "version": "1", "command": ["bin/plugin", "--x"],
            "contributes": { "events": true },
            "permissions": { "network": true, "scopes": ["tasks:read", "tasks:write"], "max_autonomy": "full" }
        }))
        .unwrap();
        assert_eq!(
            manifest.approval(),
            json!({ "network": true, "scopes": ["tasks:read", "tasks:write"], "max_autonomy": "full", "command": ["bin/plugin", "--x"] })
        );
    }
}
