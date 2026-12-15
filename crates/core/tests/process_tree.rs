//! `av_core::process` no Windows: Job Objects encerrando a árvore inteira e o job das tarefas que o
//! `av mcp` consulta. No Unix, o mesmo comportamento (pelo grupo de processos) é testado nos testes de
//! unidade de `process.rs`; este arquivo roda no CI do Windows (`cargo test -p av-core --test process_tree`).
#![cfg(windows)]

use std::process::Stdio;
use std::time::{Duration, Instant};

use av_core::process::{CappedLines, Line, Spawned, Tree, spawn, spawn_agent, stop_trees};
use tokio::process::Command;

/// Variável que faz o próprio binário de teste rodar como processo auxiliar ([`auxiliar`]).
const AUXILIAR: &str = "AV_TESTE_PROCESSO_AUXILIAR";

/// PowerShell que abre um neto (`ping` longo, no mesmo console), escreve `neto=<pid>` e espera por ele.
/// Com `sai`, não espera: o filho sai e o neto fica.
fn com_neto(sai: bool) -> Command {
    let espera = if sai { "" } else { "; Wait-Process -Id $p.Id" };
    let script = format!(
        "$p = Start-Process -FilePath ping.exe -ArgumentList '-n','300','127.0.0.1' -NoNewWindow -PassThru; \
         Write-Output \"neto=$($p.Id)\"{espera}"
    );
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]).stdin(Stdio::null()).stdout(Stdio::piped()).kill_on_drop(true);
    cmd
}

/// A saída de um filho. Fica aberta enquanto existir: fechar antes faria o neto (que escreve nela) sair
/// sozinho.
struct Saida(CappedLines<tokio::process::ChildStdout>);

impl Saida {
    fn de(child: &mut Spawned) -> Saida {
        Saida(CappedLines::new(child.stdout.take().expect("stdout"), 4096))
    }

    /// A próxima linha, ou `None` no fim da saída.
    async fn linha(&mut self) -> Option<String> {
        let line = tokio::time::timeout(Duration::from_secs(60), self.0.next_line()).await.expect("a saída parou").unwrap();
        match line? {
            Line::Text(text) => Some(text),
            Line::TooLong(_) => Some(String::new()),
        }
    }

    /// Lê até a palavra `chave=valor` e devolve o valor (o libtest escreve `test auxiliar ... ` na mesma
    /// linha).
    async fn valor(&mut self, chave: &str) -> String {
        while let Some(text) = self.linha().await {
            if let Some(valor) = palavra(&text, chave) {
                return valor;
            }
        }
        panic!("a saída acabou sem {chave}=");
    }
}

fn palavra(text: &str, chave: &str) -> Option<String> {
    let prefixo = format!("{chave}=");
    text.split_whitespace().find_map(|palavra| palavra.strip_prefix(&prefixo)).map(str::to_owned)
}

/// O processo `pid` ainda existe? Pelo `tasklist`, independente dos Job Objects.
fn existe(pid: u32) -> bool {
    let out = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .expect("tasklist");
    String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
}

async fn espera_sumir(pid: u32, o_que: &str) {
    let ate = Instant::now() + Duration::from_secs(10);
    while existe(pid) {
        assert!(Instant::now() < ate, "{o_que} sobreviveu");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn encerrar_alcanca_o_neto() {
    let mut child = spawn(&mut com_neto(false)).unwrap();
    let mut saida = Saida::de(&mut child);
    let neto: u32 = saida.valor("neto").await.parse().unwrap();
    assert!(existe(neto), "o neto não subiu");
    assert!(child.tree().alive());
    child.terminate(Duration::from_secs(5)).await;
    assert!(child.try_wait().unwrap().is_some(), "o filho foi recolhido");
    espera_sumir(neto, "o neto").await;
    assert!(!child.tree().alive());
}

#[tokio::test]
async fn largar_o_filho_fecha_o_job_e_mata_o_que_sobrou() {
    let mut child = spawn(&mut com_neto(true)).unwrap();
    let mut saida = Saida::de(&mut child);
    let neto: u32 = saida.valor("neto").await.parse().unwrap();
    // O filho sai sozinho; enquanto o job está aberto, o neto continua, como no Unix.
    let status = tokio::time::timeout(Duration::from_secs(30), child.wait()).await.expect("o filho não saiu").unwrap();
    assert!(status.success());
    assert!(existe(neto), "o neto não devia morrer com a saída do filho");
    assert!(child.tree().alive());
    drop(child);
    espera_sumir(neto, "o neto, depois de largar o job,").await;
    drop(saida);
}

/// O `kill_on_drop` do tokio só mata o filho. Largar o filho ainda vivo, com outra cópia da árvore aberta (o
/// `children` do `Manager`, quando o runtime cai com um turno no meio), encerra também o neto, e a saída fecha:
/// senão o neto segura o pipe e a leitura dela, no pool bloqueante do tokio, prende o runtime.
#[tokio::test]
async fn largar_o_filho_vivo_com_kill_on_drop_encerra_o_neto_mesmo_com_copia_da_arvore() {
    let mut child = spawn(&mut com_neto(false)).unwrap();
    let mut saida = Saida::de(&mut child);
    let neto: u32 = saida.valor("neto").await.parse().unwrap();
    let copia = child.tree().clone();
    drop(child);
    espera_sumir(neto, "o neto, depois de largar o filho vivo,").await;
    while saida.linha().await.is_some() {}
    assert!(!copia.alive());
}

#[tokio::test]
async fn desligar_encerra_todas_as_arvores() {
    let mut a = spawn(&mut com_neto(false)).unwrap();
    let mut b = spawn_agent(&mut com_neto(false)).unwrap();
    let (mut saida_a, mut saida_b) = (Saida::de(&mut a), Saida::de(&mut b));
    let neto_a: u32 = saida_a.valor("neto").await.parse().unwrap();
    let neto_b: u32 = saida_b.valor("neto").await.parse().unwrap();
    let arvores = [a.tree().clone(), b.tree().clone()];
    stop_trees(&arvores, Duration::from_secs(5)).await;
    assert!(arvores.iter().all(|t| !t.alive()));
    espera_sumir(neto_a, "o neto da primeira árvore").await;
    espera_sumir(neto_b, "o neto da segunda árvore").await;
}

#[tokio::test]
async fn adotar_um_processo_que_ja_roda() {
    let mut child = std::process::Command::new("ping.exe").args(["-n", "300", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
    let tree = Tree::adopt(child.id()).unwrap();
    assert!(tree.alive());
    assert!(!tree.ask_to_stop(), "no Windows não há pedido gentil");
    tree.kill();
    let ate = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < ate, "o processo adotado não morreu");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!tree.alive());
}

/// O próprio binário de teste como processo auxiliar, com `modo` em [`AUXILIAR`].
fn auxiliar_cmd(modo: &str) -> Command {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", "auxiliar", "--nocapture", "--test-threads=1"])
        .env(AUXILIAR, modo)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    cmd
}

/// Roda o auxiliar até o fim e devolve o valor de `chave` que ele escreveu.
async fn pergunta(mut child: Spawned, chave: &str) -> String {
    let mut saida = Saida::de(&mut child);
    let mut achado = None;
    while let Some(text) = saida.linha().await {
        achado = achado.or_else(|| palavra(&text, chave));
    }
    let _ = child.wait().await;
    achado.unwrap_or_else(|| panic!("a saída acabou sem {chave}="))
}

#[tokio::test]
async fn so_descendentes_das_clis_de_agent_estao_no_job_das_tarefas() {
    assert!(!av_core::process::inside_agents_job().unwrap(), "o próprio teste não é uma tarefa");
    assert_eq!(pergunta(spawn(&mut auxiliar_cmd("dentro")).unwrap(), "dentro").await, "false");
    assert_eq!(pergunta(spawn_agent(&mut auxiliar_cmd("dentro")).unwrap(), "dentro").await, "true");
    // Um neto, aberto por um shell no meio, também está: o ambiente não importa.
    let exe = std::env::current_exe().unwrap();
    let mut neto = Command::new("cmd.exe");
    neto.args(["/D", "/C"])
        .arg(&exe)
        .args(["--exact", "auxiliar", "--nocapture", "--test-threads=1"])
        .env(AUXILIAR, "dentro")
        .env_remove("AV_TASK")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    assert_eq!(pergunta(spawn_agent(&mut neto).unwrap(), "dentro").await, "true");
    // Depois de existir o job, quem está fora continua fora.
    assert!(!av_core::process::inside_agents_job().unwrap());
    assert_eq!(pergunta(spawn(&mut auxiliar_cmd("dentro")).unwrap(), "dentro").await, "false");
}

#[tokio::test]
async fn dentro_do_job_ninguem_sai_com_breakaway() {
    assert_eq!(pergunta(spawn_agent(&mut auxiliar_cmd("fuga")).unwrap(), "fuga").await, "recusada");
    assert_eq!(pergunta(spawn(&mut auxiliar_cmd("fuga")).unwrap(), "fuga").await, "recusada");
}

#[tokio::test]
async fn sessao_pelo_processo_pai() {
    let (pai, inicio) = av_core::process::parent_process().expect("o pai do teste");
    assert_ne!(pai, std::process::id());
    assert_eq!(av_core::process::parent_process(), Some((pai, inicio)), "a mesma sessão a cada pergunta");
    // O auxiliar vê este processo como pai.
    let visto: u32 = pergunta(spawn(&mut auxiliar_cmd("pai")).unwrap(), "pai").await.parse().unwrap();
    assert_eq!(visto, std::process::id());
}

/// Não é um teste: o modo auxiliar dos testes acima, ligado por [`AUXILIAR`].
#[test]
fn auxiliar() {
    let Ok(modo) = std::env::var(AUXILIAR) else { return };
    match modo.as_str() {
        "dentro" => println!("dentro={}", av_core::process::inside_agents_job().unwrap()),
        "pai" => println!("pai={}", av_core::process::parent_process().map_or(0, |(pid, _)| pid)),
        "fuga" => {
            const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
            use std::os::windows::process::CommandExt;
            let fuga = std::process::Command::new("cmd.exe")
                .args(["/D", "/C", "exit"])
                .creation_flags(CREATE_BREAKAWAY_FROM_JOB)
                .status();
            println!("fuga={}", if fuga.is_err() { "recusada" } else { "saiu" });
        }
        outro => panic!("modo desconhecido: {outro}"),
    }
}
