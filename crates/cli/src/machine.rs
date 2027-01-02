//! `av machine`: ligar outros computadores a este daemon (ADR 0129). No central: `invite`, `list`, `status <máquina>` e `remove`. Na
//! máquina: `join`, `status`, `leave` e o que ela libera para o central (ADR 0126): `share`, `unshare` e `shares`. **O convite é segredo enquanto vale**: o `join` o aceita pela entrada padrão (`-`), para ele não
//! ficar na linha de comando, e nenhuma mensagem daqui o repete.

use std::io::Read;

use anyhow::Context;
use av_core::TaskCounts;
use av_core::remote::{ProjectGrant, RemotePermission};
use chrono::{DateTime, Local, Utc};
use clap::{Subcommand, ValueEnum};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::client::Client;
use crate::{args, print_json, render};

#[derive(Subcommand)]
pub enum MachineAction {
    /// No central: cria um convite de uso único, que vale 10 minutos, e mostra o comando para rodar na outra máquina. Exige `AV_MACHINES_ADDR`.
    Invite {
        /// Endereço deste computador como a outra máquina o alcança (sem a porta, vale a de `AV_MACHINES_ADDR`). Não é o `--addr`, que
        /// diz com que daemon a `av` fala.
        #[arg(long, value_name = "HOST:PORTA")]
        host: Option<String>,
    },
    /// Na outra máquina: entra no central do convite e fica ligada a ele, também depois de reiniciar.
    Join {
        /// O texto de `av machine invite`, ou `-` para ler da entrada padrão e não deixá-lo na linha de comando.
        #[arg(value_name = "CONVITE")]
        invite: String,
    },
    /// No central: lista as máquinas que entraram e se estão em contato.
    List,
    /// Com uma máquina, pergunta a ela como está. Sem nenhuma, mostra a ligação deste computador.
    Status {
        /// Nome da máquina, id ou o começo dele.
        machine: Option<String>,
    },
    /// No central: remove uma máquina. O token dela para de valer e a ligação aberta cai na hora.
    Remove {
        /// Nome da máquina, id ou o começo dele.
        machine: String,
    },
    /// Na outra máquina: desliga do central, apaga o token e tira o que estava liberado para ele.
    Leave,
    /// Na outra máquina: deixa o central criar tarefas num projeto daqui, ler a conversa delas, cancelar e apagar. O resto vai em `--allow`.
    /// Repetir troca o que estava liberado do projeto.
    Share {
        /// Nome, id ou pasta do projeto (`.` é a pasta atual). A pasta que ainda não é projeto é cadastrada.
        #[arg(value_name = "PROJETO")]
        project: String,
        /// O que mais o central pode fazer: `talk` (mandar mensagem e responder perguntas), `review` (ver o diff), `worktree` (mesclar e
        /// descartar, e apagar tarefa com a worktree aberta), `publish` (abrir o pull request com o login deste computador) e `code` (trocar
        /// commits, com o histórico do projeto, para os passos de workflow).
        #[arg(long, value_enum, value_delimiter = ',', value_name = "PERMISSÕES", hide_possible_values = true)]
        allow: Vec<Allow>,
        /// Aceita tarefas em acesso total: o agent roda com a conta que abriu o daemon, sem sandbox, e alcança o que ela alcança. Sem isto, só
        /// leitura.
        #[arg(long)]
        full: bool,
    },
    /// Na outra máquina: o central não cria, não lê nem muda mais nada no projeto. O turno em andamento termina, e nenhum novo começa.
    Unshare {
        /// Nome, id ou pasta do projeto (`.` é a pasta atual).
        #[arg(value_name = "PROJETO")]
        project: String,
    },
    /// Na outra máquina: mostra os projetos liberados e o que cada um permite.
    Shares,
}

/// [`RemotePermission`] na linha de comando.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Allow {
    Talk,
    Review,
    Worktree,
    Publish,
    Code,
}

impl From<Allow> for RemotePermission {
    fn from(allow: Allow) -> Self {
        match allow {
            Allow::Talk => Self::Talk,
            Allow::Review => Self::Review,
            Allow::Worktree => Self::Worktree,
            Allow::Publish => Self::Publish,
            Allow::Code => Self::Code,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Shares {
    central: Option<SharedWith>,
    grants: Vec<Share>,
}

#[derive(Debug, Deserialize)]
struct SharedWith {
    name: String,
}

#[derive(Debug, Deserialize)]
struct Share {
    name: String,
    #[serde(flatten)]
    grant: ProjectGrant,
}

fn grant_text(grant: &ProjectGrant) -> String {
    let can = |permission: &RemotePermission| match permission {
        RemotePermission::Talk => "conversar",
        RemotePermission::Review => "ver o diff",
        RemotePermission::Worktree => "mesclar e descartar",
        RemotePermission::Publish => "publicar o pull request",
        RemotePermission::Code => "trocar commits",
    };
    let level = if grant.full { "acesso total" } else { "só leitura" };
    let basics = "criar, ler, cancelar e apagar";
    [level, basics].into_iter().chain(grant.permissions.iter().map(can)).collect::<Vec<_>>().join(" · ")
}

fn shares_text(shares: &Shares) -> String {
    let Some(central) = &shares.central else {
        return "este computador não está ligado a um central (entre com `av machine join`)\n".into();
    };
    if shares.grants.is_empty() {
        return format!("nenhum projeto liberado para {} (libere com `av machine share <projeto>`)\n", central.name);
    }
    let width = shares.grants.iter().map(|s| s.name.chars().count()).max().unwrap_or_default();
    let lines: String = shares.grants.iter().map(|s| format!("  {:width$}  {}\n", s.name, grant_text(&s.grant))).collect();
    format!("liberado para {}:\n{lines}", central.name)
}

/// O que quem libera precisa saber, na hora em que libera.
fn share_warning(grant: &ProjectGrant) -> String {
    let mut text = "O central recebe os caminhos das pastas do projeto e da worktree das tarefas que ele pedir.\n\
                    A conversa dessas tarefas vai para ele como está, com os caminhos e as saídas que aparecerem nela.\n\
                    Só leitura impede o agent de escrever, mas ele ainda pode ler fora da pasta do projeto."
        .to_owned();
    if grant.permissions.contains(&RemotePermission::Code) {
        text += "\nTrocando commits, o central recebe o histórico do projeto até onde as tarefas dele chegarem, e manda commits para este repositório. Nenhuma branch muda.";
    }
    if grant.full {
        text += "\nEm acesso total, o agent roda com a conta que abriu o daemon, sem sandbox: ele alcança os arquivos, a rede e os logins dela.";
    }
    text
}

/// O projeto a fechar, achado como [`project_to_share`] o acha. Nunca cadastra.
async fn project_to_unshare(client: &Client, query: &str) -> anyhow::Result<(Uuid, String)> {
    let projects = client.projects().await?;
    let cwd = std::env::current_dir()?;
    match args::project_or_folder(&projects, query, &cwd.to_string_lossy())? {
        args::ProjectTarget::Known(found) => Ok((found.id, found.name.clone())),
        args::ProjectTarget::Folder(dir) => anyhow::bail!("a pasta {} não é um projeto cadastrado (veja `av machine shares`)", dir.display()),
    }
}

/// O projeto a liberar. Uma pasta que ainda não é projeto é cadastrada: sem tela, não há outro jeito de cadastrar a que já existe.
async fn project_to_share(client: &Client, query: &str) -> anyhow::Result<(Uuid, String)> {
    let projects = client.projects().await?;
    let cwd = std::env::current_dir()?;
    let dir = match args::project_or_folder(&projects, query, &cwd.to_string_lossy())? {
        args::ProjectTarget::Known(found) => return Ok((found.id, found.name.clone())),
        args::ProjectTarget::Folder(dir) => dir,
    };
    // Fora de um central, liberar falharia depois de a pasta já estar cadastrada.
    if client.machine_grants().await?["central"].is_null() {
        anyhow::bail!("este computador não está em nenhum central; entre num com `av machine join` antes de liberar um projeto");
    }
    let added = client.add_project(&dir.display().to_string()).await?;
    eprintln!("pasta cadastrada como o projeto {}: {}", added.name, added.path);
    Ok((added.id, added.name))
}

#[derive(Debug, Deserialize)]
struct Overview {
    identity: Option<Identity>,
    name: String,
    listener: Listener,
    machines: Vec<Machine>,
    central: Option<Central>,
}

#[derive(Debug, Deserialize)]
struct Identity {
    machine_id: Uuid,
}

#[derive(Debug, Deserialize)]
struct Listener {
    configured: Option<String>,
    addr: Option<String>,
    fingerprint: Option<String>,
    error: Option<String>,
    warning: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Machine {
    id: Uuid,
    name: String,
    os: String,
    version: String,
    last_seen_at: Option<DateTime<Utc>>,
    connected: bool,
}

#[derive(Debug, Deserialize)]
struct Central {
    addr: String,
    name: String,
    state: String,
    since: DateTime<Utc>,
    reason: Option<String>,
    warning: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Answer {
    machine_id: Uuid,
    name: String,
    status: Status,
}

#[derive(Debug, Deserialize)]
struct Status {
    version: String,
    os: String,
    uptime_secs: u64,
    agents: Vec<Agent>,
    tasks: TaskCounts,
}

#[derive(Debug, Deserialize)]
struct Agent {
    label: String,
    installed: bool,
}

fn when(at: DateTime<Utc>) -> String {
    at.with_timezone(&Local).format("%d/%m/%Y %H:%M").to_string()
}

fn list_text(machines: &[Machine]) -> String {
    if machines.is_empty() {
        return "nenhuma máquina (crie um convite com `av machine invite`)\n".into();
    }
    let width = machines.iter().map(|m| m.name.chars().count()).max().unwrap_or_default();
    let line = |m: &Machine| {
        let contact = match (m.connected, m.last_seen_at) {
            (true, _) => "em contato".to_owned(),
            (false, Some(at)) => format!("sem contato desde {}", when(at)),
            (false, None) => "sem contato desde que entrou".to_owned(),
        };
        format!("{}  {:width$}  {} · av {} · {contact}\n", render::short(m.id), m.name, m.os, m.version)
    };
    machines.iter().map(line).collect()
}

fn central_text(central: &Central) -> String {
    let mut text = match central.state.as_str() {
        "connected" => format!("central: ligada a {} ({}) desde {}\n", central.name, central.addr, when(central.since)),
        "connecting" => format!("central: ligando a {} ({})\n", central.name, central.addr),
        "stopped" => format!("central: {} ({}) não aceita mais esta máquina\n", central.name, central.addr),
        _ => format!("central: sem contato com {} ({}) desde {}\n", central.name, central.addr, when(central.since)),
    };
    if let Some(reason) = &central.reason {
        text += &format!("  {reason}\n");
    }
    if let Some(warning) = &central.warning {
        text += &format!("  aviso: {warning}\n");
    }
    text
}

fn overview_text(o: &Overview) -> String {
    let mut text = match &o.identity {
        Some(identity) => format!("este computador: {} ({})\n", o.name, render::short(identity.machine_id)),
        None => format!("este computador: {}\n", o.name),
    };
    let l = &o.listener;
    text += &match (&l.addr, &l.error, &l.configured) {
        (Some(addr), ..) => format!("recebe máquinas em {addr} · {} em contato de {}\n", o.machines.iter().filter(|m| m.connected).count(), o.machines.len()),
        (None, Some(error), _) => format!("recebe máquinas: a porta não abriu: {error}\n"),
        (None, None, Some(addr)) => format!("recebe máquinas: abrindo {addr}\n"),
        (None, None, None) => "recebe máquinas: não (AV_MACHINES_ADDR está vazia)\n".into(),
    };
    if let Some(fingerprint) = &l.fingerprint {
        text += &format!("  impressão do certificado: {fingerprint}\n");
    }
    if let Some(warning) = &l.warning {
        text += &format!("  aviso: {warning}\n");
    }
    text + &o.central.as_ref().map_or_else(|| "central: nenhum\n".into(), central_text)
}

fn answer_text(a: &Answer) -> String {
    let s = &a.status;
    let (hours, minutes) = (s.uptime_secs / 3600, s.uptime_secs % 3600 / 60);
    let installed: Vec<&str> = s.agents.iter().filter(|a| a.installed).map(|a| a.label.as_str()).collect();
    let t = &s.tasks;
    let counts = [
        (t.running, "rodando"),
        (t.queued, "na fila"),
        (t.waiting, "esperando"),
        (t.blocked, "bloqueadas"),
        (t.review, "em revisão"),
        (t.completed, "concluídas"),
        (t.failed, "com falha"),
        (t.cancelled, "canceladas"),
    ];
    let tasks: Vec<String> = counts.iter().filter(|(n, _)| *n > 0).map(|(n, label)| format!("{n} {label}")).collect();
    let or = |list: Vec<String>, none: &str| if list.is_empty() { none.to_owned() } else { list.join(", ") };
    format!(
        "{} ({})\n{} · av {} · no ar há {hours} h {minutes} min\nCLIs: {}\ntarefas: {}\n",
        a.name,
        render::short(a.machine_id),
        s.os,
        s.version,
        or(installed.into_iter().map(str::to_owned).collect(), "nenhuma instalada"),
        or(tasks, "nenhuma"),
    )
}

async fn overview(client: &Client) -> anyhow::Result<(Overview, Value)> {
    let raw = client.machines().await?;
    Ok((serde_json::from_value(raw.clone())?, raw))
}

pub(crate) async fn find(client: &Client, query: &str) -> anyhow::Result<(Uuid, String)> {
    let machines = overview(client).await?.0.machines;
    let found = args::find_named(&machines, query, |m| (m.name.as_str(), m.id), "computador", "av machine list")?;
    Ok((found.id, found.name.clone()))
}

/// O convite do argumento ou, com `-`, da entrada padrão.
fn read_invite(argument: String, mut input: impl Read) -> anyhow::Result<String> {
    if argument != "-" {
        return Ok(argument);
    }
    let mut text = String::new();
    input.by_ref().take(64 * 1024).read_to_string(&mut text).context("não deu para ler o convite da entrada padrão")?;
    anyhow::ensure!(!text.trim().is_empty(), "a entrada padrão veio vazia; mande nela o texto de `av machine invite`");
    Ok(text)
}

pub async fn run(client: &Client, action: MachineAction, json: bool) -> anyhow::Result<()> {
    client.ensure_daemon().await?;
    match action {
        MachineAction::Invite { host } => {
            let created = client.machine_invite(host.as_deref()).await?;
            if json {
                return print_json(&created);
            }
            let text = |key: &str| created[key].as_str().unwrap_or_default().to_owned();
            let until = text("expires_at").parse::<DateTime<Utc>>().map(|at| at.with_timezone(&Local).format("%H:%M").to_string()).unwrap_or_default();
            eprintln!("Rode na outra máquina, até as {until}. O convite vale uma vez, e quem o tiver entra:\n");
            println!("av machine join {}", text("invite"));
            eprintln!("\nEla vai ligar para {}.", text("addr"));
        }
        MachineAction::Join { invite } => {
            let central = client.machine_join(&read_invite(invite, std::io::stdin())?).await?;
            if json {
                return print_json(&central);
            }
            print!("{}", central_text(&serde_json::from_value(central)?));
            eprintln!("Nenhum projeto está liberado ainda: escolha um com `av machine share <projeto>`.");
        }
        MachineAction::List => {
            let (overview, raw) = overview(client).await?;
            if json {
                return print_json(&raw["machines"]);
            }
            print!("{}", list_text(&overview.machines));
        }
        MachineAction::Status { machine: None } => {
            let (overview, raw) = overview(client).await?;
            if json {
                return print_json(&raw);
            }
            print!("{}", overview_text(&overview));
        }
        MachineAction::Status { machine: Some(query) } => {
            let answer = client.machine_status(find(client, &query).await?.0).await?;
            if json {
                return print_json(&answer);
            }
            print!("{}", answer_text(&serde_json::from_value(answer)?));
        }
        MachineAction::Remove { machine } => {
            let (id, name) = find(client, &machine).await?;
            client.machine_remove(id).await?;
            eprintln!("{name} removida: o token dela não vale mais");
        }
        MachineAction::Leave => {
            client.machine_leave().await?;
            eprintln!("este computador saiu do central; lá, apague-o da lista com `av machine remove`");
        }
        MachineAction::Share { project: query, allow, full } => {
            let (id, name) = project_to_share(client, &query).await?;
            let permissions: Vec<RemotePermission> = allow.into_iter().map(Into::into).collect();
            let grant = client.machine_share(id, &permissions, full).await?;
            if json {
                return print_json(&grant);
            }
            let grant: ProjectGrant = serde_json::from_value(grant)?;
            println!("{name}: {}", grant_text(&grant));
            eprintln!("\n{}", share_warning(&grant));
        }
        MachineAction::Unshare { project: query } => {
            let (id, name) = project_to_unshare(client, &query).await?;
            client.machine_unshare(id).await?;
            eprintln!("{name} não está mais liberado; um turno em andamento termina, e nenhum novo começa");
        }
        MachineAction::Shares => {
            let shares = client.machine_grants().await?;
            if json {
                return print_json(&shares);
            }
            print!("{}", shares_text(&serde_json::from_value(shares)?));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::Path;
    use axum::http::StatusCode;
    use axum::routing::{delete, get};
    use axum::{Json, Router};
    use serde_json::json;

    fn sample() -> Value {
        json!({
            "identity": { "machine_id": "11111111-0000-4000-8000-000000000000", "generation": Uuid::nil() }, "name": "casa",
            "listener": { "configured": "0.0.0.0:7318", "addr": "0.0.0.0:7318", "fingerprint": "ab", "error": null, "warning": null },
            "machines": [
                { "id": "aaaaaaaa-0000-4000-8000-000000000000", "generation": Uuid::nil(), "name": "servidor", "os": "linux x86_64", "version": "1",
                  "created_at": "2027-01-01T10:00:00Z", "last_seen_at": "2027-01-01T10:00:00Z", "connected": true, "connected_since": null },
                { "id": "bbbbbbbb-0000-4000-8000-000000000000", "generation": Uuid::nil(), "name": "pc", "os": "windows x86_64", "version": "1",
                  "created_at": "2027-01-01T10:00:00Z", "last_seen_at": "2027-01-01T10:00:00Z", "connected": false, "connected_since": null },
            ],
            "central": null,
        })
    }

    #[test]
    fn textos() {
        let overview: Overview = serde_json::from_value(sample()).unwrap();
        let list = list_text(&overview.machines);
        assert!(list.contains("aaaaaaaa  servidor  linux x86_64 · av 1 · em contato\n"), "{list}");
        assert!(list.contains("bbbbbbbb  pc        windows x86_64 · av 1 · sem contato desde 01/01/2027"), "{list}");
        assert!(list_text(&[]).contains("av machine invite"));
        let text = overview_text(&overview);
        assert!(text.contains("recebe máquinas em 0.0.0.0:7318 · 1 em contato de 2") && text.contains("central: nenhum"), "{text}");
        let stopped = central_text(
            &serde_json::from_value(json!({
                "addr": "a:1", "name": "casa", "state": "stopped", "since": "2027-01-01T10:00:00Z", "reason": "peça um convite novo", "warning": "arquivo",
            }))
            .unwrap(),
        );
        assert_eq!(stopped, "central: casa (a:1) não aceita mais esta máquina\n  peça um convite novo\n  aviso: arquivo\n");
    }

    #[test]
    fn textos_do_que_esta_liberado() {
        let none: Shares = serde_json::from_value(json!({ "central": null, "grants": [] })).unwrap();
        assert!(shares_text(&none).contains("av machine join"));
        let empty: Shares = serde_json::from_value(json!({ "central": { "id": Uuid::nil(), "name": "casa" }, "grants": [] })).unwrap();
        assert!(shares_text(&empty).contains("av machine share"));
        let some: Shares = serde_json::from_value(json!({ "central": { "id": Uuid::nil(), "name": "casa" }, "grants": [
            { "project_id": Uuid::nil(), "name": "api", "permissions": ["talk", "publish", "code"], "full": true },
            { "project_id": Uuid::nil(), "name": "site", "permissions": [], "full": false },
        ] }))
        .unwrap();
        assert_eq!(
            shares_text(&some),
            "liberado para casa:\n  api   acesso total · criar, ler, cancelar e apagar · conversar · publicar o pull request · trocar commits\n  \
             site  só leitura · criar, ler, cancelar e apagar\n"
        );
        let warning = |n: usize| share_warning(&some.grants[n].grant);
        assert!(warning(1).contains("caminhos das pastas do projeto e da worktree"));
        for text in ["sem sandbox", "histórico do projeto"] {
            assert!(warning(0).contains(text) && !warning(1).contains(text), "{text}");
        }
    }

    #[tokio::test]
    async fn liberar_uma_pasta_cadastra_a_que_falta_e_so_num_central() {
        use std::sync::{Arc, Mutex};
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("site novo");
        std::fs::create_dir(&folder).unwrap();
        // As pastas cadastradas, e se este computador está num central.
        let (added, joined) = (Arc::new(Mutex::new(Vec::<String>::new())), Arc::new(Mutex::new(false)));
        let project = |path: &str| {
            json!({ "id": Uuid::nil(), "name": "site novo", "path": path, "created_at": "2027-01-01T10:00:00Z", "instructions": "", "defaults": {} })
        };
        let (list, post, central) = (added.clone(), added.clone(), joined.clone());
        let app = Router::new()
            .route("/api/health", get(|| async { Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })) }))
            .route(
                "/api/projects",
                get(move || async move { Json(list.lock().unwrap().iter().map(|path| project(path)).collect::<Vec<_>>()) }).post(
                    move |Json(body): Json<Value>| async move {
                        let path = body["path"].as_str().unwrap().to_owned();
                        post.lock().unwrap().push(path.clone());
                        (StatusCode::CREATED, Json(project(&path)))
                    },
                ),
            )
            .route(
                "/api/machine-grants",
                get(move || async move {
                    let central = central.lock().unwrap().then(|| json!({ "id": Uuid::nil(), "name": "casa" }));
                    Json(json!({ "central": central, "grants": [] }))
                }),
            )
            .route(
                "/api/machine-grants/{id}",
                axum::routing::put(|| async { Json(json!({ "project_id": Uuid::nil(), "permissions": [], "full": false })) }),
            );
        let (client, server) = crate::client::tests::mock_client(app).await;
        let share = async |path: &std::path::Path| {
            run(&client, MachineAction::Share { project: path.display().to_string(), allow: Vec::new(), full: false }, false).await
        };
        assert!(share(&folder).await.unwrap_err().to_string().contains("av machine join"));
        *joined.lock().unwrap() = true;
        assert!(share(&dir.path().join("nada")).await.unwrap_err().to_string().contains("não existe"));
        assert!(added.lock().unwrap().is_empty(), "nada foi cadastrado");
        share(&folder).await.unwrap();
        share(&folder).await.expect("já cadastrada");
        let real = av_core::paths::canonicalize(&folder).unwrap().display().to_string();
        assert_eq!(*added.lock().unwrap(), [real]);
        server.abort();
    }

    #[tokio::test]
    async fn retirar_entende_os_mesmos_caminhos_que_liberar_e_nunca_cadastra() {
        use std::sync::{Arc, Mutex};
        let cwd = av_core::paths::canonicalize(std::env::current_dir().unwrap()).unwrap();
        let home = av_core::paths::canonicalize(av_core::paths::home().unwrap()).unwrap();
        let (here, house) = (Uuid::new_v4(), Uuid::new_v4());
        let project = |id: Uuid, name: &str, path: &std::path::Path| {
            json!({ "id": id, "name": name, "path": path.display().to_string(), "created_at": "2027-01-01T10:00:00Z", "instructions": "", "defaults": {} })
        };
        let projects = json!([project(here, "aqui", &cwd), project(house, "casa", &home)]);
        // O que chegou ao daemon, na ordem. Cadastrar não tem rota: seria um erro.
        let closed = Arc::new(Mutex::new(Vec::new()));
        let seen = closed.clone();
        let app = Router::new()
            .route("/api/health", get(|| async { Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })) }))
            .route("/api/projects", get(move || async move { Json(projects) }))
            .route(
                "/api/machine-grants/{id}",
                delete(move |Path(id): Path<Uuid>| async move {
                    seen.lock().unwrap().push(id);
                    StatusCode::NO_CONTENT
                }),
            );
        let (client, server) = crate::client::tests::mock_client(app).await;
        let unshare = async |project: &str| run(&client, MachineAction::Unshare { project: project.into() }, false).await;
        let relative = format!("../{}", cwd.file_name().unwrap().to_string_lossy());
        for (path, id) in [("~", house), ("~/", house), ("~/.", house), (".", here), ("./", here), (relative.as_str(), here), ("aqui", here)] {
            unshare(path).await.unwrap_or_else(|e| panic!("{path}: {e}"));
            assert_eq!(closed.lock().unwrap().pop(), Some(id), "{path}");
        }
        assert!(unshare("./src").await.unwrap_err().to_string().contains("não é um projeto cadastrado"));
        assert!(unshare("./nada").await.unwrap_err().to_string().contains("não existe"));
        assert!(closed.lock().unwrap().is_empty());
        server.abort();
    }

    #[test]
    fn o_convite_vem_do_argumento_ou_da_entrada() {
        assert_eq!(read_invite("avm1.x".into(), &b"outro"[..]).unwrap(), "avm1.x");
        assert_eq!(read_invite("-".into(), &b"avm1.y\n"[..]).unwrap(), "avm1.y\n");
        assert!(read_invite("-".into(), &b" \n"[..]).is_err());
    }

    #[tokio::test]
    async fn acha_pelo_nome_ou_pelo_comeco_do_id_e_mostra_o_erro_do_daemon() {
        let app = Router::new()
            .route("/api/health", get(|| async { Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })) }))
            .route("/api/machines", get(|| async { Json(sample()) }))
            .route("/api/machines/{id}", delete(|Path(id): Path<String>| async move { if id.starts_with("bbbb") { StatusCode::NO_CONTENT } else { StatusCode::NOT_FOUND } }))
            .route("/api/machines/{id}/status", get(|| async { (StatusCode::CONFLICT, Json(json!({ "error": "pc está sem contato desde ontem", "code": "machine_offline" }))) }));
        let (client, server) = crate::client::tests::mock_client(app).await;
        assert_eq!(find(&client, "SERVIDOR").await.unwrap().1, "servidor");
        assert!(find(&client, "nada").await.unwrap_err().to_string().contains("av machine list"));
        run(&client, MachineAction::Remove { machine: "bbbb".into() }, false).await.unwrap();
        let error = run(&client, MachineAction::Status { machine: Some("pc".into()) }, false).await.unwrap_err();
        assert!(error.to_string().contains("sem contato desde"), "{error}");
        server.abort();
    }
}
