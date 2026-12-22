//! O meio de um turno nas sessões vivas do Codex e do Oh My Pi, com CLIs falsas que falam o protocolo de cada uma
//! (`codex app-server` 0.179.0 e `omp --mode rpc` 19.8.6; as linhas são recortes das reais).
//!
//! A pasta de controle guarda `opens` (uma linha por processo) e `messages` (o que a CLI recebeu). O comportamento sai
//! do texto da mensagem:
//!
//! - `comando`: começa um comando de verdade (um `sleep` que depois cria `feito`) e segura o turno.
//! - `fundo`: responde e acaba o turno com o comando rodando, até aparecer o arquivo `go`.
//! - `espera`: segura o turno até chegar uma mensagem no meio dele, que é lida e respondida.
//! - `corrida`: a mensagem do meio encontra o turno acabando, e a CLI não a lê nele.
//! - `falha`: o provedor falha duas vezes e volta.
//!
//! Com `antigo`, o Codex não conhece `thread/backgroundTerminals`.

mod scene;

use std::collections::HashMap;
use std::time::Duration;

use av_core::manager::{Limits, Manager};
use av_core::{AgentKind, EventKind, Store, Task, TaskSpec, TaskStatus, WaitReason};
use scene::until;
use uuid::Uuid;

const CODEX: &str = r#"ctl="CTL"
printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> "$ctl/opens"
T='"threadId":"th-1"'
total=0
n=0
note() { printf '{"method":"%s","params":{%s,%s}}\n' "$1" "$T" "$2"; }
say() { note item/completed '"item":{"type":"agentMessage","id":"m'$n'","text":"'"$1"'"}'; }
usage() { total=$((total + 100)); note thread/tokenUsage/updated '"tokenUsage":{"total":{"inputTokens":'$total',"outputTokens":0},"last":{"inputTokens":100,"outputTokens":0},"modelContextWindow":1000}'; }
begin() { n=$((n + 1)); note turn/started '"turn":{"id":"t'$n'"}'; }
finish() { note turn/completed '"turn":{"id":"t'$n'","status":"'"$1"'"}'; }
start_cmd() {
  ( sleep 3; : > "$ctl/feito" ) & cmd=$!
  note item/started '"item":{"type":"commandExecution","id":"c1","processId":"77","command":"sh -c lento","commandActions":[{"command":"lento"}],"status":"inProgress"}'
}
end_cmd() { note item/completed '"item":{"type":"commandExecution","id":"c1","processId":"77","command":"sh -c lento","aggregatedOutput":"oi","exitCode":'"$1"',"status":"'"$2"'"}'; }
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$ctl/messages"
  id=$(printf '%s' "$line" | sed 's/.*"id":"\([^"]*\)".*/\1/')
  case "$line" in
    *'"method":"initialize"'*) echo '{"id":"av-init","result":{}}' ;;
    *'"method":"thread/'start*|*'"method":"thread/'resume*)
      echo '{"id":"av-thread","result":{"thread":{"id":"th-1"},"model":"gpt-x"}}'
      echo '{"method":"thread/started","params":{"thread":{"id":"th-1"}}}' ;;
    *'"method":"turn/start"'*)
      begin
      case "$line" in
        *comando*) start_cmd ;;
        *fundo*) start_cmd; usage; say 'deixei rodando'; finish completed
          ( while [ ! -f "$ctl/go" ]; do sleep 0.05; done; kill $cmd 2>/dev/null; end_cmd 0 completed ) & ;;
        *falha*)
          note error '"willRetry":true,"error":{"message":"Reconnecting... 1/3","additionalDetails":"sobrecarga"}'
          note error '"willRetry":true,"error":{"message":"Reconnecting... 2/3","additionalDetails":"sobrecarga"}'
          ( while [ ! -f "$ctl/go" ]; do sleep 0.05; done; say voltou; finish completed ) & ;;
        *espera*|*corrida*) mode=$line; usage; say trabalhando ;;
        *) usage
          # Um subagent do Codex na mesma conexão: nada dele é deste turno.
          echo '{"method":"thread/started","params":{"thread":{"id":"sub","parentThreadId":"th-1"}}}'
          echo '{"method":"turn/completed","params":{"threadId":"sub","turn":{"id":"s1","status":"completed"}}}'
          usage; say "resposta $n"; finish completed ;;
      esac ;;
    *'"method":"turn/steer"'*)
      uuid=${id#steer-}
      case "$mode" in
        *corrida*) finish completed; mode=''; printf '{"id":"%s","error":{"code":-32600,"message":"no active turn to steer"}}\n' "$id" ;;
        *) printf '{"id":"%s","result":{"turnId":"t%s"}}\n' "$id" "$n"
          note item/started '"item":{"type":"userMessage","id":"u1","clientId":"'"$uuid"'"}'
          usage; say 'li no meio'; finish completed ;;
      esac ;;
    *'"method":"turn/interrupt"'*) printf '{"id":"%s","result":{}}\n' "$id"; usage; finish interrupted ;;
    *backgroundTerminals*)
      if [ -f "$ctl/antigo" ]; then printf '{"id":"%s","error":{"code":-32601,"message":"method not found"}}\n' "$id"
      else kill $cmd 2>/dev/null; printf '{"id":"%s","result":{}}\n' "$id"; end_cmd 143 failed; fi ;;
  esac
done"#;

const OMP: &str = r#"ctl="CTL"
printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> "$ctl/opens"
echo '{"type":"ready"}'
say() { printf '{"type":"message_end","message":{"role":"assistant","model":"m","content":[{"type":"text","text":"%s"}],"usage":{"input":10,"output":1,"totalTokens":11}}}\n' "$1"; }
finish() { echo '{"type":"agent_end","messages":[{"role":"assistant","stopReason":"'"$1"'"}],"isTerminal":true}'; }
result() { echo '{"type":"prompt_result","status":"'"$1"'"}'; echo '{"type":"session_settled"}'; }
mode=''
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$ctl/messages"
  id=$(printf '%s' "$line" | sed 's/.*"id":"\([^"]*\)".*/\1/')
  ok() { printf '{"id":"%s","type":"response","command":"%s","success":true}\n' "$id" "$1"; }
  case "$line" in
    *'"type":"get_state"'*) echo '{"type":"response","command":"get_state","success":true,"data":{"sessionId":"omp-1","model":{"id":"m"},"contextUsage":{"contextWindow":5000}}}' ;;
    *'"type":"prompt"'*)
      ok prompt; echo '{"type":"agent_start"}'
      case "$line" in
        *falha*)
          echo '{"type":"auto_retry_start","attempt":1,"maxAttempts":10,"delayMs":382.8,"errorMessage":"500 fora do ar"}'
          echo '{"type":"auto_retry_start","attempt":2,"maxAttempts":10,"delayMs":992.5,"errorMessage":"500 fora do ar"}'
          ( while [ ! -f "$ctl/go" ]; do sleep 0.05; done; say voltou; finish stop; result completed ) & ;;
        *espera*|*corrida*|*comando*) mode=$line; say trabalhando ;;
        *) say pronto; finish stop; result completed ;;
      esac ;;
    *'"type":"steer"'*)
      ok steer
      case "$mode" in
        *comando*)
          ( sleep 3; : > "$ctl/feito" ) &
          echo '{"type":"tool_execution_start","toolCallId":"c1","toolName":"bash","args":{"command":"lento"}}'
          echo '{"type":"tool_execution_end","toolCallId":"c1","toolName":"bash","result":{"content":[],"details":{"async":{"state":"running","jobId":"j1"}}}}' ;;
        *corrida*) finish stop; echo '{"type":"prompt_result","status":"completed","sessionSettled":false}'; echo '{"type":"agent_start"}' ;;
      esac
      echo '{"type":"message_start","message":{"role":"user","steering":true}}'
      case "$mode" in *comando*) say 'li no meio' ;; *) say 'li no meio'; finish stop; result completed ;; esac ;;
    *'"type":"abort"'*) finish aborted; ok abort; result aborted ;;
  esac
done"#;

struct Cli {
    dir: tempfile::TempDir,
    mgr: Manager,
    agent: AgentKind,
}

impl Cli {
    fn new(agent: AgentKind) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("cwd")).unwrap();
        let script = if agent == AgentKind::Codex { CODEX } else { OMP };
        let cli = av_fake_cli::sh(&dir.path().join(agent.binary()), &script.replace("CTL", &av_fake_cli::sh_path(dir.path())));
        let limits = Limits { live_sessions: 2, ..Limits::default() };
        let mgr = Manager::with_limits(Store::open(&dir.path().join("av.db")).unwrap(), HashMap::from([(agent, cli)]), limits).unwrap();
        Self { dir, mgr, agent }
    }

    fn submit(&self, prompt: &str) -> Uuid {
        let spec: TaskSpec = serde_json::from_value(serde_json::json!({
            "agent": self.agent, "prompt": prompt, "cwd": self.dir.path().join("cwd"), "autonomy": "full",
        }))
        .unwrap();
        self.mgr.submit(spec).unwrap().id
    }

    fn mark(&self, name: &str) {
        std::fs::write(self.dir.path().join(name), "").unwrap();
    }

    fn has(&self, name: &str) -> bool {
        self.dir.path().join(name).exists()
    }

    fn lines(&self, file: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join(file)).unwrap_or_default().lines().map(String::from).collect()
    }

    fn events(&self, id: Uuid) -> Vec<EventKind> {
        self.mgr.events(id, None).unwrap().into_iter().map(|e| e.kind).collect()
    }

    fn texts(&self, id: Uuid) -> Vec<String> {
        self.events(id).into_iter().filter_map(|e| match e { EventKind::Message { text } => Some(text), _ => None }).collect()
    }

    async fn wait(&self, ok: impl Fn(&Self) -> bool) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while !ok(self) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a condição não chegou a tempo");
    }

    async fn says(&self, id: Uuid, text: &str) {
        self.wait(|s| s.texts(id).iter().any(|t| t == text)).await;
    }

    async fn settled(&self, id: Uuid, turns: u32) -> Task {
        until(&self.mgr, id, |t| t.turns == turns && t.status.is_settled()).await
    }

    /// Põe a mensagem na fila e manda entregar já.
    fn send_now(&self, id: Uuid, text: &str) {
        let task = self.mgr.queue_message(id, text.into(), Vec::new()).unwrap();
        self.mgr.send_queued_now(id, task.queue.last().unwrap().id).unwrap();
    }

    fn sent(&self, id: Uuid, text: &str) -> usize {
        self.events(id).iter().filter(|e| matches!(e, EventKind::UserMessage { text: t, .. } if t == text)).count()
    }
}

fn results(events: &[EventKind]) -> usize {
    events.iter().filter(|e| matches!(e, EventKind::Result { .. })).count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_o_codex_encerra_o_comando_e_a_conversa_segue_na_mesma_sessao() {
    let s = Cli::new(AgentKind::Codex);
    let id = s.submit("comando");
    // O comando aparece quando começa, e não quando acaba.
    s.wait(|s| s.events(id).iter().any(|e| matches!(e, EventKind::ToolCall { name, .. } if name == "shell"))).await;
    s.mgr.cancel(id).unwrap();
    let task = s.settled(id, 1).await;
    assert_eq!(task.status, TaskStatus::Cancelled);
    // O turno cancelado conta o que gastou.
    assert_eq!(task.tokens.unwrap().input, 100);
    // O mesmo processo atende a mensagem seguinte, na mesma sessão.
    s.mgr.send_message(id, "oi".into()).unwrap();
    let task = s.settled(id, 2).await;
    assert_eq!((task.status, task.session_id.as_deref()), (TaskStatus::Completed, Some("th-1")));
    assert_eq!(s.lines("opens").len(), 1);
    tokio::time::sleep(Duration::from_millis(3300)).await;
    assert!(!s.has("feito"), "o comando cancelado chegou ao fim");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn codex_que_nao_encerra_o_comando_perde_o_processo_e_retoma_a_sessao() {
    let s = Cli::new(AgentKind::Codex);
    s.mark("antigo");
    let id = s.submit("comando");
    s.wait(|s| s.events(id).iter().any(|e| matches!(e, EventKind::ToolCall { .. }))).await;
    s.mgr.cancel(id).unwrap();
    assert_eq!(s.settled(id, 1).await.status, TaskStatus::Cancelled);
    s.mgr.send_message(id, "oi".into()).unwrap();
    assert_eq!(s.settled(id, 2).await.status, TaskStatus::Completed);
    assert_eq!(s.lines("opens").len(), 2);
    assert!(s.lines("messages").iter().any(|l| l.contains("thread/resume") && l.contains("th-1")));
    tokio::time::sleep(Duration::from_millis(3300)).await;
    assert!(!s.has("feito"), "o comando cancelado chegou ao fim");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn comando_que_o_codex_deixa_rodando_segura_a_tarefa() {
    let s = Cli::new(AgentKind::Codex);
    let id = s.submit("fundo");
    let waiting = until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    assert_eq!(waiting.status, TaskStatus::Running);
    let lists = |s: &Cli| -> Vec<Vec<String>> {
        s.events(id)
            .into_iter()
            .filter_map(|e| match e {
                EventKind::BackgroundTasks { tasks } => Some(tasks.into_iter().filter_map(|t| t.description).collect()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(lists(&s), [vec!["lento".to_owned()]]);
    s.mark("go");
    let task = s.settled(id, 1).await;
    assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("deixei rodando")));
    assert_eq!(lists(&s), [vec!["lento".to_owned()], vec![]]);
    // Uma chamada só, completada pelo resultado que veio depois do turno.
    let calls = s.events(id).iter().filter(|e| matches!(e, EventKind::ToolCall { .. })).count();
    let done = s.events(id).iter().filter(|e| matches!(e, EventKind::ToolResult { output, .. } if output == "oi")).count();
    assert_eq!((calls, done), (1, 1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parar_pelo_app_o_comando_que_o_codex_deixou_assenta_a_tarefa() {
    let s = Cli::new(AgentKind::Codex);
    let id = s.submit("fundo");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    s.mgr.stop_background(id, "c1").await.unwrap();
    assert_eq!(s.settled(id, 1).await.status, TaskStatus::Completed);
    assert!(s.lines("messages").iter().any(|l| l.contains("backgroundTerminals/terminate") && l.contains("\"77\"")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tokens_do_codex_somam_as_chamadas_do_turno_sem_contar_duas_vezes() {
    let s = Cli::new(AgentKind::Codex);
    let id = s.submit("oi");
    assert_eq!(s.settled(id, 1).await.tokens.unwrap().input, 200);
    s.mgr.send_message(id, "de novo".into()).unwrap();
    let task = s.settled(id, 2).await;
    assert_eq!(task.tokens.unwrap().input, 400);
    assert_eq!(task.context.map(|c| (c.used, c.window)), Some((100, Some(1000))));
    // O fim do turno de um subagent, na mesma conexão, não acabou o nosso.
    assert_eq!(s.texts(id), ["resposta 1", "resposta 2"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn enviar_agora_entra_no_turno_do_codex_e_do_oh_my_pi() {
    for agent in [AgentKind::Codex, AgentKind::Omp] {
        let s = Cli::new(agent);
        let id = s.submit("espera");
        s.says(id, "trabalhando").await;
        s.send_now(id, "olha isto");
        let task = s.settled(id, 1).await;
        assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("li no meio")), "{agent:?}");
        assert!(task.queue.is_empty());
        // Um turno só, sem cancelar nada, e a mensagem uma vez.
        assert_eq!((s.sent(id, "olha isto"), results(&s.events(id))), (1, 1), "{agent:?}");
        assert!(!s.lines("messages").iter().any(|l| l.contains("interrupt") || l.contains("abort")), "{agent:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sem_a_sessao_viva_a_fila_diz_que_a_mensagem_sai_no_fim_do_turno() {
    for live in [true, false] {
        let mut s = Cli::new(AgentKind::Omp);
        if !live {
            let cli = s.dir.path().join(AgentKind::Omp.binary());
            // Um processo por turno, que só acaba quando o teste deixa.
            let script = r#"echo '{"type":"session","id":"omp-1"}'
while [ ! -f "CTL/go" ]; do sleep 0.05; done
echo '{"type":"agent_end","messages":[{"role":"assistant","stopReason":"stop"}]}'"#;
            let cli = av_fake_cli::sh(&cli, &script.replace("CTL", &av_fake_cli::sh_path(s.dir.path())));
            let limits = Limits { live_sessions: 0, ..Limits::default() };
            s.mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::Omp, cli)]), limits).unwrap();
        }
        let id = s.submit("espera");
        if live {
            s.says(id, "trabalhando").await;
        } else {
            until(&s.mgr, id, |t| t.session_id.is_some()).await;
        }
        let queued = s.mgr.queue_message(id, "olha isto".into(), Vec::new()).unwrap();
        let task = s.mgr.send_queued_now(id, queued.queue[0].id).unwrap();
        assert_eq!(task.queue.first().is_some_and(|q| q.at_turn_end), !live);
        s.mark("go");
        until(&s.mgr, id, |t| t.queue.is_empty() && t.status.is_settled()).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn enviar_agora_que_cruza_com_o_fim_do_turno_abre_o_seguinte_uma_vez() {
    for (agent, answer) in [(AgentKind::Codex, "resposta 2"), (AgentKind::Omp, "li no meio")] {
        let s = Cli::new(agent);
        let id = s.submit("corrida");
        s.says(id, "trabalhando").await;
        s.send_now(id, "olha isto");
        let task = s.settled(id, 1).await;
        assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some(answer)), "{agent:?}");
        assert_eq!((s.sent(id, "olha isto"), results(&s.events(id))), (1, 2), "{agent:?}");
        // O Codex recusa e o daemon manda como mensagem comum; o Oh My Pi guarda e abre o turno sozinho.
        let again = s.lines("messages").iter().filter(|l| l.contains("olha isto")).count();
        assert_eq!(again, if agent == AgentKind::Codex { 2 } else { 1 }, "{agent:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_o_oh_my_pi_encerra_o_que_foi_para_o_segundo_plano_e_conta_um_fim_so() {
    let s = Cli::new(AgentKind::Omp);
    let id = s.submit("comando");
    s.says(id, "trabalhando").await;
    s.send_now(id, "olha isto");
    s.says(id, "li no meio").await;
    s.mgr.cancel(id).unwrap();
    assert_eq!(s.settled(id, 1).await.status, TaskStatus::Cancelled);
    s.mgr.send_message(id, "oi".into()).unwrap();
    let task = s.settled(id, 2).await;
    assert_eq!(task.status, TaskStatus::Completed);
    // A janela do modelo veio do `get_state`.
    assert_eq!(task.context.map(|c| (c.used, c.window)), Some((11, Some(5000))));
    // O `agent_end` e o `prompt_result` do cancelamento são o mesmo fim.
    assert_eq!(results(&s.events(id)), 2);
    // Não há pedido para encerrar o comando: o processo caiu e a sessão foi retomada noutro.
    let opens: Vec<_> = s.lines("opens").into_iter().filter(|l| l.contains("--mode")).collect();
    assert!(opens.len() == 2 && opens[1].contains("--resume=omp-1"), "{opens:?}");
    tokio::time::sleep(Duration::from_millis(3300)).await;
    assert!(!s.has("feito"), "o comando cancelado chegou ao fim");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nova_tentativa_fica_na_tarefa_e_some_quando_o_modelo_responde() {
    for (agent, max, reason) in [(AgentKind::Codex, 3, "sobrecarga"), (AgentKind::Omp, 10, "500 fora do ar")] {
        let s = Cli::new(agent);
        let id = s.submit("falha");
        let task = until(&s.mgr, id, |t| t.retry.as_ref().is_some_and(|r| r.attempt == Some(2))).await;
        let retry = task.retry.unwrap();
        assert_eq!((retry.max, retry.reason.as_deref()), (Some(max), Some(reason)), "{agent:?}");
        assert_eq!(retry.next_at.is_some(), agent == AgentKind::Omp);
        // Um aviso só, fora do log: a conversa não enche.
        assert!(!s.events(id).iter().any(|e| matches!(e, EventKind::Error { .. } | EventKind::Retry { .. })), "{agent:?}");
        s.mark("go");
        let task = s.settled(id, 1).await;
        assert_eq!((task.status, task.retry, task.summary.as_deref()), (TaskStatus::Completed, None, Some("voltou")), "{agent:?}");
    }
}
