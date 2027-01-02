//! Um workflow com passos em outras máquinas (ADR 0130), de ponta a ponta: três daemons inteiros, com TLS, a CLI falsa nos três e nenhum remoto do git.

use std::path::Path;

use super::*;
use crate::TEST_TOKEN;

/// Mais do que passa nos avisos, para o fio emperrar no meio dos commits.
const STALL: u64 = 1_500_000;

/// No pedido: `ESPERA` segura o turno até o arquivo `go`, `GRAVE:<arquivo>=<texto>` grava um arquivo, e `GRANDE` grava um que não comprime. Responde os commits
/// que vê, do mais novo ao mais velho. Quem revisa pede mudança uma vez se houver o arquivo `reprova`. `pedidos` ganha uma linha por turno aberto.
const CLI: &str = r#"case " $* " in *" --safe-mode "*) exit 1 ;; esac
input=$(cat | tr -d '"\\' | tr '\n' ' ')
printf '%s\n' "$input" >> "$ctl/pedidos"
printf '%s' "$AV_MCP_TOKEN" > "$ctl/token"
echo '{"type":"system","subtype":"init","session_id":"s","model":"fake"}'
last() { printf '{"type":"result","subtype":"success","is_error":false,"result":"%s\\n%s"}\n' "$1" "$2"; exit 0; }
case "$input" in *"Revise o trabalho"*|*"O trabalho que você revisou"*)
  if [ -f "$ctl/reprova" ]; then rm "$ctl/reprova"; last 'falta o conserto GRAVE:conserto.txt=ok ' AV_CHANGES; fi
  last 'tudo certo' AV_APPROVED ;; esac
case "$input" in *ESPERA*) while [ ! -f "$ctl/go" ]; do [ -d "$ctl" ] || exit 0; sleep 0.02; done ;; esac
case "$input" in *GRAVE:*) rest=${input#*GRAVE:}; rest=${rest%% *}; printf '%s\n' "${rest#*=}" > "${rest%%=*}" ;; esac
case "$input" in *GRANDE*) head -c 3000000 /dev/urandom > grande.bin ;; esac
last "commits: $(git rev-list HEAD | tr '\n' ' ')" fim"#;

/// Uma das duas máquinas.
struct Side {
    name: &'static str,
    node: Node,
    wire: Wire,
    id: Uuid,
    repo: PathBuf,
    ctl: PathBuf,
}

/// O central (`c`) e as máquinas `x` e `y`, cada um com a sua cópia do projeto `site`.
struct Three {
    dir: tempfile::TempDir,
    addr: SocketAddr,
    central: Option<Node>,
    project: Uuid,
    repo: PathBuf,
    x: Side,
    y: Side,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git").args(args).current_dir(dir).output().unwrap();
    assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

async fn boot(dir: &Path, name: &'static str, machines_addr: Option<SocketAddr>) -> Node {
    let ctl = dir.join(format!("ctl-{name}"));
    std::fs::create_dir_all(&ctl).unwrap();
    let claude = av_fake_cli::sh(&ctl.join("claude"), &format!("ctl=\"{}\"\n{CLI}", av_fake_cli::sh_path(&ctl)));
    let mut binaries: HashMap<AgentKind, PathBuf> = AgentKind::ALL.iter().map(|kind| (*kind, PathBuf::from("/nao/existe"))).collect();
    binaries.insert(AgentKind::ClaudeCode, claude);
    let data = dir.join(format!("dados-{name}"));
    std::fs::create_dir_all(&data).unwrap();
    // Sem o relógio de reserva, que esconderia um aviso perdido.
    let machines_tuning = crate::machines::Tuning { poll: Duration::from_secs(600), ..tuning(name) };
    Node::start_config(Config { db_path: db_in(&data), machines_addr, machines_tuning, binaries: Some(binaries), ..Config::for_tests() }).await
}

/// Cadastra a pasta como `site`.
async fn add_project(node: &Node, folder: &Path) -> Uuid {
    let (status, project) = node.call("POST", "/api/projects", json!({ "path": folder, "name": "site" })).await;
    assert!(status < 300, "{project}");
    serde_json::from_value(project["id"].clone()).unwrap()
}

/// O texto de um arquivo que a CLI escreve, uma linha por turno.
fn turns(ctl: &Path) -> Vec<String> {
    std::fs::read_to_string(ctl.join("pedidos")).unwrap_or_default().lines().map(str::to_owned).collect()
}

impl Side {
    /// Entra no central, com o projeto liberado por inteiro.
    async fn join(dir: &Path, central: &Node, addr: SocketAddr, name: &'static str) -> Side {
        let (wire, node) = (Wire::to(addr).await, boot(dir, name, None).await);
        join(central, &node, &wire).await;
        let repo = dir.join(format!("projeto-{name}"));
        git(dir, &["-c", "core.autocrlf=false", "clone", "--quiet", "projeto-c", &format!("projeto-{name}")]);
        git(&repo, &["remote", "remove", "origin"]);
        identify(&repo);
        let project = add_project(&node, &repo).await;
        let (status, grant) = node.call("PUT", &format!("/api/machine-grants/{project}"), json!({ "permissions": ["talk", "review", "code"], "full": true })).await;
        assert_eq!(status, 200, "{grant}");
        let id = serde_json::from_value(node.overview().await["identity"]["machine_id"].clone()).unwrap();
        let side = Side { name, node, wire, id, repo, ctl: dir.join(format!("ctl-{name}")) };
        for _ in 0..1000 {
            let catalog = central.call("GET", &format!("/api/machines/{}/catalog", side.id), json!({})).await.1;
            if catalog["catalog"]["projects"][0]["full"] == true {
                return side;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("o catálogo de {name} não chegou");
    }

    fn go(&self) {
        std::fs::write(self.ctl.join("go"), "").unwrap();
    }

    /// A única tarefa de lá, quando ela passar em `ok`.
    async fn until(&self, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..1500 {
            let tasks = there(&self.node).await;
            assert!(tasks.len() <= 1, "nunca duas: {tasks:#?}");
            if let Some(task) = tasks.into_iter().next().filter(&ok) {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("esperava {what} em {}: {:#?}", self.name, there(&self.node).await);
    }

    /// O commit em que o trabalho de lá ficou.
    async fn tip(&self) -> String {
        let task = self.until("a worktree", |t| t["worktree"]["path"].is_string()).await;
        git(Path::new(task["worktree"]["path"].as_str().unwrap()), &["rev-parse", "HEAD"])
    }
}

fn identify(repo: &Path) {
    for (key, value) in [("user.name", "x"), ("user.email", "x@example.com"), ("core.autocrlf", "false")] {
        git(repo, &["config", key, value]);
    }
}

impl Three {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("projeto-c");
        std::fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "--quiet"]);
        identify(&repo);
        std::fs::write(repo.join("a.txt"), "a\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "--quiet", "-m", "um"]);
        let central = boot(dir.path(), "c", any()).await;
        let addr = central.machines_addr().await;
        let project = add_project(&central, &repo).await;
        let x = Side::join(dir.path(), &central, addr, "x").await;
        let y = Side::join(dir.path(), &central, addr, "y").await;
        for repo in [&repo, &x.repo, &y.repo] {
            assert_eq!(git(repo, &["remote"]), "", "o código só passa pela ligação");
        }
        Three { dir, addr, central: Some(central), project, repo, x, y }
    }

    fn central(&self) -> &Node {
        self.central.as_ref().unwrap()
    }

    fn ctl(&self) -> PathBuf {
        self.dir.path().join("ctl-c")
    }

    /// Um commit grande só no central, que a próxima execução tem de mandar.
    fn heavy(&self) {
        let noise: Vec<u8> = (0..200_000).flat_map(|_| *Uuid::new_v4().as_bytes()).collect();
        std::fs::write(self.repo.join("pesado.bin"), noise).unwrap();
        git(&self.repo, &["add", "."]);
        git(&self.repo, &["commit", "--quiet", "-m", "pesado"]);
    }

    /// Grava o workflow e o começa. `machine: x` e `machine: y` viram o id de cada uma: as três têm o nome deste computador.
    async fn start(&self, steps: &str) -> Uuid {
        let steps = steps.replace("machine: x", &format!("machine: {}", self.x.id)).replace("machine: y", &format!("machine: {}", self.y.id));
        let source = format!("version: 3\nname: partes\nsteps:\n{steps}");
        let (status, text) = self.central().call("POST", "/api/workflows", json!({ "name": "partes", "source": source })).await;
        assert_eq!((status, &text["diagnostics"]), (201, &json!([])), "{text}");
        let (status, run) = self.central().call("POST", "/api/workflows/partes/run", json!({ "project": self.project })).await;
        assert_eq!(status, 201, "{run}");
        serde_json::from_value(run["id"].clone()).unwrap()
    }

    async fn run(&self, run: Uuid) -> Value {
        self.central().call("GET", &format!("/api/workflow-runs/{run}"), json!({})).await.1
    }

    async fn until(&self, run: Uuid, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..2000 {
            let now = self.run(run).await;
            if ok(&now) {
                return now;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("esperava {what}: {:#}", self.run(run).await);
    }

    async fn succeeded(&self, run: Uuid) -> Value {
        let end = self.until(run, "o fim", |r| !r["run"]["finished_at"].is_null()).await;
        assert_eq!(end["run"]["status"], "succeeded", "{end:#}");
        end
    }

    async fn phase(&self, run: Uuid, id: &str, phase: &str) -> Value {
        self.until(run, phase, |r| step(r, id)["remote"]["phase"] == phase).await
    }

    /// O central cai, `meanwhile` acontece, e ele volta no mesmo endereço.
    async fn restart(&mut self, meanwhile: impl AsyncFnOnce(&Side)) {
        self.central.take().unwrap().stop().await;
        meanwhile(&self.x).await;
        self.central = Some(boot(self.dir.path(), "c", Some(self.addr)).await);
    }

    /// A pasta da worktree daqui com o trabalho do passo.
    async fn work(&self, run: Uuid, id: &str) -> PathBuf {
        let owner = step(&self.run(run).await, id)["worktrees"][0].as_str().unwrap().to_owned();
        let task = self.central().call("GET", &format!("/api/tasks/{owner}"), json!({})).await.1;
        let path = PathBuf::from(task["worktree"]["path"].as_str().unwrap());
        assert!(path.is_dir(), "a worktree de {id} sumiu: {task:#}");
        path
    }

    async fn stop(self) {
        self.x.node.stop().await;
        self.y.node.stop().await;
        self.central.unwrap().stop().await;
    }
}

fn step<'a>(run: &'a Value, id: &str) -> &'a Value {
    run["steps"].as_array().unwrap().iter().find(|s| s["step"] == id).unwrap_or(&Value::Null)
}

#[tokio::test(flavor = "multi_thread")]
async fn contrato_aqui_api_e_tela_em_duas_maquinas_teste_e_integracao_com_os_mesmos_commits() {
    let t = Three::new().await;
    let before = git(&t.repo, &["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads"]);
    let run = t
        .start(
            "  - {id: contrato, agent: claude, permission: full, worktree: true, needs: [], prompt: \"GRAVE:contrato.txt=v1 \"}
  - {id: api, agent: claude, machine: x, permission: full, needs: [contrato], prompt: \"ESPERA GRAVE:api.txt=x \"}
  - {id: tela, agent: claude, machine: y, permission: full, needs: [contrato], prompt: \"ESPERA GRAVE:tela.txt=y \"}
  - {id: teste, agent: claude, permission: full, worktree: true, needs: [api, tela], prompt: teste}
  - {id: integrar, agent: claude, permission: full, worktree: true, needs: [teste], prompt: \"GRAVE:junto.txt=sim \"}
",
        )
        .await;
    // As duas trabalham ao mesmo tempo, mesmo sem dizer onde: nenhuma acaba antes do `go`.
    for side in [&t.x, &t.y] {
        side.until("o agent trabalhando", |task| task["status"] == "running").await;
    }
    let now = t.run(run).await;
    assert_eq!((&step(&now, "api")["status"], &step(&now, "tela")["status"], &step(&now, "teste")["status"]), (&json!("running"), &json!("running"), &json!("pending")));
    t.x.go();
    t.y.go();
    let end = t.succeeded(run).await;
    let (api, tela) = (t.x.tip().await, t.y.tip().await);
    assert_ne!(api, tela);
    for id in ["teste", "integrar"] {
        let saw = step(&end, id)["output"].as_str().unwrap();
        assert!(saw.contains(&api) && saw.contains(&tela), "{id} recebe os mesmos commits: {api} e {tela} em {saw}");
    }
    // O contrato feito aqui chegou às duas sem mudar de commit.
    let work = t.work(run, "integrar").await;
    let contract = git(&work, &["log", "-1", "--format=%H", "--", "contrato.txt"]);
    for (side, tip) in [(&t.x, &api), (&t.y, &tela)] {
        assert_eq!(git(&side.repo, &["rev-parse", &format!("{tip}^")]), contract, "parte do commit do contrato, e não do trabalho da outra");
        assert_eq!(turns(&side.ctl).len(), 1);
    }
    for file in ["contrato.txt", "api.txt", "tela.txt"] {
        assert!(work.join(file).exists(), "falta {file}");
    }
    // Nada mexe na pasta do projeto nem na branch dele.
    assert_eq!(git(&t.repo, &["status", "--porcelain"]), "");
    let after = git(&t.repo, &["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads"]);
    assert!(before.lines().all(|line| after.lines().any(|now| now == line)), "{before} / {after}");
    let list = t.central().call("GET", "/api/remote-tasks", json!({})).await.1;
    let of: Vec<&Value> = list.as_array().unwrap().iter().map(|task| &task["workflow"]).collect();
    assert!(of.len() == 2 && of.iter().all(|of| of["run"] == json!(run)), "{list:#}");
    t.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn as_duas_entregas_em_conflito_param_a_juncao_e_ficam_guardadas() {
    let t = Three::new().await;
    let run = t
        .start(
            "  - {id: api, agent: claude, machine: x, permission: full, needs: [], prompt: \"GRAVE:a.txt=x \"}
  - {id: tela, agent: claude, machine: y, permission: full, needs: [], prompt: \"GRAVE:a.txt=y \"}
  - {id: junta, agent: claude, permission: full, worktree: true, needs: [api, tela], prompt: junte}
",
        )
        .await;
    let end = t.until(run, "o fim", |r| !r["run"]["finished_at"].is_null()).await;
    assert_eq!(end["run"]["status"], "failed", "{end:#}");
    assert!(end["run"]["error"].as_str().unwrap().contains("a.txt"), "diz o arquivo: {end:#}");
    assert!(turns(&t.ctl()).is_empty(), "a junção não abre agent");
    for (id, side) in [("api", &t.x), ("tela", &t.y)] {
        assert_eq!(git(&t.work(run, id).await, &["rev-parse", "HEAD"]), side.tip().await, "o trabalho de {id} fica aqui");
    }
    t.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn o_conflito_acertado_na_conversa_de_la_entra_na_execucao_retomada() {
    let t = Three::new().await;
    let run = t
        .start(
            "  - {id: api, agent: claude, machine: x, permission: full, needs: [], prompt: \"GRAVE:a.txt=x \"}
  - {id: tela, agent: claude, machine: y, permission: full, needs: [], prompt: \"GRAVE:a.txt=y \"}
  - {id: junta, agent: claude, permission: full, worktree: true, needs: [api, tela], prompt: junte}
",
        )
        .await;
    let failed = t.until(run, "o conflito", |r| !r["run"]["finished_at"].is_null()).await;
    assert_eq!(failed["run"]["status"], "failed", "{failed:#}");
    let id: Uuid = serde_json::from_value(step(&failed, "api")["remote"]["task"].clone()).unwrap();
    let (status, acted) = act(t.central(), id, json!({ "type": "message", "text": "GRAVE:a.txt=y " })).await;
    assert_eq!(status, 200, "{acted}");
    // Retomar logo depois de pedir, sem esperar o agent de lá.
    let (status, again) = t.central().call("POST", &format!("/api/workflow-runs/{run}/resume"), json!({})).await;
    assert!(status < 300, "{again}");
    let again: Uuid = serde_json::from_value(again["id"].clone()).unwrap();
    let end = t.succeeded(again).await;
    let tip = t.x.until("o acerto", |task| task["turns"] == 2 && task["status"] == "review").await;
    let tip = git(Path::new(tip["worktree"]["path"].as_str().unwrap()), &["rev-parse", "HEAD"]);
    assert!(step(&end, "junta")["output"].as_str().unwrap().contains(&tip), "a junção recebe o commit do acerto: {end:#}");
    assert_eq!((turns(&t.x.ctl).len(), turns(&t.y.ctl).len()), (2, 1), "os passos não rodam de novo");
    assert_eq!(t.run(run).await["run"], failed["run"], "a execução antiga não reabre");
    t.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn o_que_se_pede_la_depois_do_fim_chega_a_worktree_daqui() {
    let t = Three::new().await;
    let run = t.start("  - {id: api, agent: claude, machine: x, permission: full, needs: [], prompt: \"GRAVE:b.txt=1 \"}\n").await;
    let end = t.until(run, "o fim", |r| !r["run"]["finished_at"].is_null()).await;
    let id: Uuid = serde_json::from_value(step(&end, "api")["remote"]["task"].clone()).unwrap();
    let work = t.work(run, "api").await;
    act(t.central(), id, json!({ "type": "message", "text": "GRAVE:c.txt=2 " })).await;
    t.until(run, "o trabalho de depois", |_| work.join("c.txt").exists()).await;
    let now = t.until(run, "a linha sossegar", |r| step(r, "api")["remote"].get("later").is_none()).await;
    assert_eq!((&now["run"], &step(&now, "api")["output"]), (&end["run"], &step(&end, "api")["output"]));
    t.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn o_prazo_do_passo_para_o_agent_de_la_sem_esperar_a_consulta_de_rotina() {
    // Nestes daemons, a consulta de rotina só sai a cada dez minutos.
    let t = Three::new().await;
    let run = t.start("  - {id: api, agent: claude, machine: x, permission: full, timeout: 1s, prompt: ESPERA}\n").await;
    t.x.until("o agent trabalhando", |task| task["status"] == "running").await;
    t.x.until("o fim do prazo", |task| task["status"] == "cancelled").await;
    let end = t.until(run, "o fim", |r| !r["run"]["finished_at"].is_null()).await;
    assert_eq!(end["run"]["status"], "failed", "{end:#}");
    t.stop().await;
}

const HEAVY: &str = "  - {id: api, agent: claude, machine: x, permission: full, prompt: \"ESPERA GRANDE \"}\n";

#[tokio::test(flavor = "multi_thread")]
async fn a_ligacao_cai_na_ida_e_na_volta_e_o_passo_acaba_uma_vez_so() {
    let t = Three::new().await;
    t.heavy();
    t.x.wire.to_machine.stall_after(STALL);
    let run = t.start(HEAVY).await;
    t.x.wire.to_machine.stalled().await;
    let now = t.run(run).await;
    assert_eq!(step(&now, "api")["remote"]["phase"], "sending", "{now:#}");
    assert!(there(&t.x.node).await.is_empty(), "nada é pedido antes de o código chegar");
    t.x.wire.on();
    t.x.until("o agent trabalhando", |task| task["status"] == "running").await;

    t.x.wire.to_central.stall_after(STALL);
    t.x.go();
    t.x.wire.to_central.stalled().await;
    let now = t.run(run).await;
    assert_eq!((&step(&now, "api")["remote"]["phase"], &step(&now, "api")["status"]), (&json!("receiving"), &json!("running")), "só acaba com o trabalho aqui");
    t.x.wire.on();
    t.succeeded(run).await;
    let work = t.work(run, "api").await;
    assert_eq!(git(&work, &["rev-parse", "HEAD"]), t.x.tip().await);
    assert!(work.join("pesado.bin").exists() && work.join("grande.bin").exists());
    assert_eq!((turns(&t.x.ctl).len(), there(&t.x.node).await.len()), (1, 1));
    t.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn o_central_reinicia_em_cada_fase_e_nada_se_repete() {
    let mut t = Three::new().await;
    t.heavy();
    t.x.wire.to_machine.stall_after(STALL);
    let run = t.start(HEAVY).await;
    t.x.wire.to_machine.stalled().await;
    t.phase(run, "api", "sending").await;
    t.restart(async |x| x.wire.on()).await;
    t.x.until("o agent trabalhando", |task| task["status"] == "running").await;
    t.phase(run, "api", "running").await;
    // O agent acaba sem ninguém do outro lado, e a volta emperra no meio.
    t.restart(async |x| {
        x.go();
        x.until("o fim lá", |task| task["status"] == "review").await;
        x.wire.to_central.stall_after(STALL);
    })
    .await;
    t.x.wire.to_central.stalled().await;
    t.phase(run, "api", "receiving").await;
    t.restart(async |x| x.wire.on()).await;
    t.succeeded(run).await;
    assert_eq!(git(&t.work(run, "api").await, &["rev-parse", "HEAD"]), t.x.tip().await);
    assert_eq!((turns(&t.x.ctl).len(), there(&t.x.node).await.len()), (1, 1));
    let kept = t.central().call("GET", "/api/tasks", json!({})).await.1;
    assert_eq!(kept.as_array().unwrap().len(), 1, "uma worktree só: {kept:#}");
    t.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revisao_daqui_pede_mudanca_e_a_segunda_entrega_chega() {
    let t = Three::new().await;
    std::fs::write(t.ctl().join("reprova"), "").unwrap();
    let run = t
        .start(
            "  - {id: api, agent: claude, machine: x, permission: full, prompt: \"GRAVE:api.txt=x \", review: {agent: claude}}
  - {id: depois, agent: claude, permission: full, prompt: veja}
",
        )
        .await;
    let end = t.succeeded(run).await;
    assert_eq!(step(&end, "api")["review"]["rounds"], 1, "{end:#}");
    assert_eq!(turns(&t.x.ctl).len(), 2, "o pedido e a correção, na mesma conversa");
    t.x.until("uma tarefa só", |task| task["turns"] == 2).await;
    let tip = t.x.tip().await;
    assert!(step(&end, "depois")["output"].as_str().unwrap().contains(&tip), "{end:#}");
    let work = t.work(run, "api").await;
    assert!(work.join("api.txt").exists() && work.join("conserto.txt").exists());
    t.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pergunta_de_la_espera_a_pessoa_e_a_resposta_continua_o_passo() {
    let t = Three::new().await;
    let run = t.start("  - {id: api, agent: claude, machine: x, permission: full, prompt: ESPERA a cor}\n").await;
    let task = t.x.until("o agent trabalhando", |task| task["status"] == "running").await;
    for _ in 0..1000 {
        if std::fs::read_to_string(t.x.ctl.join("token")).is_ok_and(|token| token.len() == 64) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // O agent pergunta pelo MCP da máquina, como uma CLI de verdade.
    let token = std::fs::read_to_string(t.x.ctl.join("token")).unwrap();
    assert_ne!(token, TEST_TOKEN);
    let arguments = json!({ "text": "Qual cor?", "options": ["GRAVE:cor.txt=azul ", "GRAVE:cor.txt=verde "] });
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "question_create", "arguments": arguments } });
    let url = format!("http://{}/mcp/{}", t.x.node.addr, task["id"].as_str().unwrap());
    let reply: Value = t.x.node.http.post(url).header("host", "127.0.0.1").bearer_auth(token).json(&body).send().await.unwrap().json().await.unwrap();
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    let id: Uuid = serde_json::from_value(step(&t.run(run).await, "api")["remote"]["task"].clone()).unwrap();
    until(t.central(), id, "a pergunta aqui", |task| task["task"]["questions"][0]["state"] == "open").await;
    let asked = |r: &Value| !r["run"]["waiting_since"].is_null();
    assert!(!asked(&t.run(run).await), "com o agent ainda trabalhando, o prazo corre");
    // Acabar o turno sem a resposta não acaba o passo.
    t.x.go();
    let now = t.until(run, "a espera pela pessoa", asked).await;
    assert_eq!((&step(&now, "api")["question"], &step(&now, "api")["status"]), (&json!(id), &json!("running")), "{now:#}");
    let (status, acted) = act(t.central(), id, json!({ "type": "answer", "number": 1, "option": "B" })).await;
    assert_eq!(status, 200, "{acted}");
    let end = t.succeeded(run).await;
    assert!(!asked(&end));
    assert_eq!(std::fs::read_to_string(t.work(run, "api").await.join("cor.txt")).unwrap().trim(), "verde");
    assert_eq!(turns(&t.x.ctl).len(), 2);
    t.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelar_com_uma_maquina_fora_do_ar_diz_qual_falta_e_ela_para_quando_volta() {
    let t = Three::new().await;
    let run = t
        .start(
            "  - {id: api, agent: claude, machine: x, permission: full, needs: [], prompt: ESPERA}
  - {id: tela, agent: claude, machine: y, permission: full, needs: [], prompt: ESPERA}
",
        )
        .await;
    for side in [&t.x, &t.y] {
        side.until("o agent trabalhando", |task| task["status"] == "running").await;
    }
    t.phase(run, "api", "running").await;
    t.phase(run, "tela", "running").await;
    t.y.wire.off();
    let off = json!(t.y.id);
    t.central().until("a queda", |o| o["machines"].as_array().unwrap().iter().any(|m| m["id"] == off && m["connected"] == false)).await;
    let (status, cancelled) = t.central().call("POST", &format!("/api/workflow-runs/{run}/cancel"), json!({})).await;
    assert_eq!((status, &cancelled["status"]), (200, &json!("cancelled")), "{cancelled}");
    t.x.until("o cancelamento", |task| task["status"] == "cancelled").await;
    let missing = |r: &Value| r["run"]["error"].as_str().unwrap_or_default().to_owned();
    let now = t.until(run, "só faltar a que está fora", |r| !missing(r).contains("`api`")).await;
    assert!(missing(&now).contains("`tela`"), "{now:#}");
    assert!(step(&now, "tela")["remote"]["task"].is_string());
    assert_eq!(there(&t.y.node).await[0]["status"], "running");
    t.y.wire.on();
    t.y.until("o cancelamento na volta", |task| task["status"] == "cancelled").await;
    t.until(run, "a confirmação", |r| !missing(r).contains("`tela`")).await;
    t.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sem_machine_as_maquinas_nem_ficam_sabendo() {
    let t = Three::new().await;
    let run = t
        .start(
            "  - {id: um, agent: claude, permission: full, worktree: true, prompt: \"GRAVE:um.txt=1 \"}
  - {id: dois, agent: claude, permission: full, prompt: \"GRAVE:dois.txt=2 \"}
",
        )
        .await;
    let end = t.succeeded(run).await;
    for id in ["um", "dois"] {
        let row = step(&end, id);
        assert!(row.get("remote").is_none_or(Value::is_null) && row["task"].is_string(), "{row:#}");
        assert_eq!(t.central().call("GET", &format!("/api/tasks/{}", row["task"].as_str().unwrap()), json!({})).await.1["session_id"], "s");
    }
    let work = t.work(run, "um").await;
    assert!(work.join("um.txt").exists() && work.join("dois.txt").exists(), "os dois na mesma worktree");
    assert_eq!(t.central().call("GET", "/api/remote-tasks", json!({})).await.1, json!([]));
    assert!(there(&t.x.node).await.is_empty() && there(&t.y.node).await.is_empty());
    t.stop().await;
}
