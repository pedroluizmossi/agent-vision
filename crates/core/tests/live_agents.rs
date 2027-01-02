//! O meio de um turno nas sessões vivas do Codex, do Oh My Pi e do Antigravity (pela ponte `av agy-hub`), com CLIs falsas que falam o protocolo de cada uma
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
//! - `pergunta` (Codex e Antigravity): o agent pergunta e segura o turno até a resposta.
//!
//! Com `sem-hub`, a ponte do Antigravity não abre. Com `antigo`, o Codex não conhece `thread/backgroundTerminals`.

mod scene;

use std::collections::HashMap;
use std::time::Duration;

use av_core::manager::{Limits, Manager};
use av_core::{AgentKind, EventKind, Store, Task, TaskSpec, TaskStatus, WaitReason};
use scene::until;
use uuid::Uuid;

const CODEX: &str = r#"printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> "$ctl/opens"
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
  note item/commandExecution/outputDelta '"itemId":"c1","delta":"linha 1\n"'
  note item/commandExecution/outputDelta '"itemId":"c1","delta":"linha 2\n"'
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
          ( while [ ! -f "$ctl/go" ]; do pause 0.05; done; kill $cmd 2>/dev/null; end_cmd 0 completed ) & ;;
        *falha*)
          note error '"willRetry":true,"error":{"message":"Reconnecting... 1/3","additionalDetails":"sobrecarga"}'
          note error '"willRetry":true,"error":{"message":"Reconnecting... 2/3","additionalDetails":"sobrecarga"}'
          ( while [ ! -f "$ctl/go" ]; do pause 0.05; done; say voltou; finish completed ) & ;;
        *espera*|*corrida*) mode=$line; usage; say trabalhando ;;
        *'pergunta"'*) usage; aberta=1
          printf '{"id":0,"method":"item/tool/requestUserInput","params":{%s,"turnId":"t%s","itemId":"q%s","isBlocking":false,"questions":[{"id":"cor","header":"Cor","question":"Cor?","isOther":true,"isSecret":false,"options":[{"label":"azul","description":"a"}]}]}}\n' "$T" "$n" "$n" ;;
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
    *'"method":"skills/list"'*) echo '{"id":"av-commands","result":{"data":[{"cwd":"/","skills":[{"name":"eco","path":"/s/eco/SKILL.md","enabled":true}],"errors":[]}]}}' ;;
    *'"method":"thread/compact/start"'*) printf '{"id":"%s","result":{}}\n' "$id"; begin; note item/completed '"item":{"type":"contextCompaction","id":"x1"}'; finish completed ;;
    *'"method":"thread/settings/'*) printf '{"id":"%s","result":{}}\n' "$id" ;;
    *'"result":{"answers"'*) aberta=''; note serverRequest/resolved '"requestId":0'
      case "$line" in *'"cor":{"answers":["azul"]}'*) say respondida ;; *'"answers":{}'*) say pulada ;; *) say outra ;; esac; finish completed ;;
    *'"method":"turn/interrupt"'*) [ -z "$aberta" ] || { aberta=''; note serverRequest/resolved '"requestId":0'; }; printf '{"id":"%s","result":{}}\n' "$id"; usage; finish interrupted ;;
    *backgroundTerminals*)
      if [ -f "$ctl/antigo" ]; then printf '{"id":"%s","error":{"code":-32601,"message":"method not found"}}\n' "$id"
      else kill $cmd 2>/dev/null; printf '{"id":"%s","result":{}}\n' "$id"; end_cmd 143 failed; fi ;;
  esac
done"#;

const OMP: &str = r#"printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> "$ctl/opens"
echo '{"type":"ready"}'
say() { printf '{"type":"message_end","message":{"role":"assistant","model":"m","content":[{"type":"text","text":"%s"}],"usage":{"input":10,"output":1,"totalTokens":11}}}\n' "$1"; }
finish() { echo '{"type":"agent_end","messages":[{"role":"assistant","stopReason":"'"$1"'"}],"isTerminal":true}'; }
result() { echo '{"type":"prompt_result","status":"'"$1"'"}'; echo '{"type":"session_settled"}'; }
rest() { echo '{"type":"agent_end","messages":[],"isTerminal":false,"yielded":true,"awaitingAsyncWork":true}'; }
mode=''
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$ctl/messages"
  id=$(printf '%s' "$line" | sed 's/.*"id":"\([^"]*\)".*/\1/')
  ok() { printf '{"id":"%s","type":"response","command":"%s","success":true}\n' "$id" "$1"; }
  case "$line" in
    *'"type":"get_available_commands"'*) printf '{"id":"%s","type":"response","command":"get_available_commands","success":true,"data":{"commands":[{"name":"compact","source":"builtin"},{"name":"skill:eco","source":"skill"}]}}\n' "$id" ;;
    *'"id":"compact-'*) printf '{"id":"%s","type":"response","command":"prompt","success":true,"data":{"agentInvoked":false}}\n' "$id"
      echo '{"type":"manual_compaction_start"}'; echo '{"type":"manual_compaction_end","aborted":false,"result":{"summary":"s","tokensBefore":900}}'; echo '{"type":"command_output","text":"Compactada"}' ;;
    *'"type":"get_state"'*) echo '{"type":"response","command":"get_state","success":true,"data":{"sessionId":"omp-1","model":{"id":"m"},"contextUsage":{"contextWindow":5000}}}' ;;
    *'"type":"get_context_breakdown"'*) printf '{"id":"%s","type":"response","command":"get_context_breakdown","success":true,"data":{"usedTokens":11,"freeTokens":4989,"categories":[{"id":"user-messages","label":"User Messages","tokens":11},{"id":"skills","label":"Skills","tokens":0}]}}\n' "$id" ;;
    *'"type":"prompt"'*)
      ok prompt; echo '{"type":"agent_start"}'
      case "$line" in
        *falha*)
          echo '{"type":"auto_retry_start","attempt":1,"maxAttempts":10,"delayMs":382.8,"errorMessage":"500 fora do ar"}'
          echo '{"type":"auto_retry_start","attempt":2,"maxAttempts":10,"delayMs":992.5,"errorMessage":"500 fora do ar"}'
          ( while [ ! -f "$ctl/go" ]; do pause 0.05; done; say voltou; finish stop; result completed ) & ;;
        *espera*|*corrida*|*comando*) mode=$line; say trabalhando ;;
        *fundo*) mode=$line; case "$line" in *duvida*) say 'Pergunta: qual porta?' ;; *) say 'deixei rodando' ;; esac; rest
          ( while [ ! -f "$ctl/go" ]; do pause 0.05; done; echo '{"type":"agent_start"}'; say acabou; finish stop; result completed ) & ;;
        *) say pronto; finish stop; result completed ;;
      esac ;;
    *'"type":"steer"'*)
      # O comando acaba antes de a CLI ler a mensagem.
      case "$line" in *cruza*) : > "$ctl/go"; pause 0.5 ;; esac
      ok steer
      case "$mode" in
        *fundo*) echo '{"type":"agent_start"}'; echo '{"type":"message_start","message":{"role":"user","steering":true}}'; say 'li parado'
          if [ -f "$ctl/go" ]; then finish stop; result completed; else rest; fi; continue ;;
        *comando*)
          ( sleep 3; : > "$ctl/feito" ) &
          echo '{"type":"tool_execution_start","toolCallId":"c1","toolName":"bash","args":{"command":"lento"}}'
          echo '{"type":"tool_execution_end","toolCallId":"c1","toolName":"bash","result":{"content":[],"details":{"async":{"state":"running","jobId":"j1"}}}}'
          printf '%s\n' '{"type":"tool_execution_update","toolCallId":"c1","toolName":"bash","partialResult":{"content":[{"type":"text","text":"linha 1\n"}]}}' ;;
        *corrida*) finish stop; echo '{"type":"prompt_result","status":"completed","sessionSettled":false}'; echo '{"type":"agent_start"}' ;;
      esac
      echo '{"type":"message_start","message":{"role":"user","steering":true}}'
      case "$mode" in *comando*) say 'li no meio' ;; *) say 'li no meio'; finish stop; result completed ;; esac ;;
    *'"type":"set_thinking_level"'*) ok set_thinking_level ;;
    *'"type":"abort"'*) finish aborted; ok abort; result aborted ;;
  esac
done"#;

/// O prompt do primeiro turno leva as instruções da tarefa na frente: o que vale é o fim dele.
const AGY: &str = r#"[ "$1" = "agy-hub" ] || exit 1
printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> "$ctl/opens"
hub() { printf '{"event":"hub","hub":{%s}}\n' "$1"; }
if [ -f "$ctl/sem-hub" ]; then hub '"type":"ready","error":"versão antiga"'; exit 1; fi
echo '{"event":"init","conversation_id":"agy-1"}'
hub '"type":"ready"'
hub '"type":"window","tokens":5000'
hub '"type":"commands","commands":[{"name":"plan","description":"Planeja"}]'
n=0
step() { printf '{"event":"step_update","step_update":{%s}}\n' "$1"; }
say() { step '"step_index":1,"step_type":"agent_response","state":"DONE","text":"'"$1"'","usage":{"input_tokens":100,"output_tokens":1}'; }
finish() { printf '{"event":"result","result":{"status":"%s","response":"%s","usage_by_model":{"m":{"input_tokens":100,"output_tokens":1}}}}\n' "$1" "$2"; aberto=0; }
tool() { step '"step_index":2,"step_type":"tool","state":"'"$1"'","call_id":"step-2","first":'"$2"',"tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"lento"},"output":"oi"}'; }
tasks() { hub '"type":"background","tasks":['"$1"']'; }
ended() { hub '"type":"task_ended","task_id":"c/task-2","status":"'"$1"'","summary":"lento"'; }
start_cmd() { ( sleep 3; : > "$ctl/feito" ) & cmd=$!; tool ACTIVE true; }
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$ctl/messages"
  id=$(printf '%s' "$line" | sed 's/.*"id":"\([^"]*\)".*/\1/')
  case "$line" in
    *'"type":"user"'*)
      n=$((n + 1)); mode=$line; aberto=1
      case "$line" in
        *'comando"'*) start_cmd ;;
        *'fundo"'*) start_cmd; tasks '{"task_id":"c/task-2","task_type":"run_command","description":"lento"}'; say 'deixei rodando'; finish SUCCESS 'deixei rodando'
          ( while [ ! -f "$ctl/go" ]; do pause 0.05; done; kill $cmd 2>/dev/null; tool DONE false; ended completed; tasks ''
            hub '"type":"turn_started"'; say acabou; finish SUCCESS acabou ) & waiter=$! ;;
        *'falha"'*)
          hub '"type":"retry","attempt":1,"reason":"sobrecarga"'; hub '"type":"retry","attempt":2,"reason":"sobrecarga"'
          ( while [ ! -f "$ctl/go" ]; do pause 0.05; done; say voltou; finish SUCCESS voltou ) & ;;
        *'pergunta"'*) hub '"type":"question","request_id":"agy-3","call_id":"step-3","input":{"questions":[{"question":"Cor?","options":[{"label":"azul"}],"multiSelect":false}]}' ;;
        *'espera"'*|*'corrida"'*) say trabalhando ;;
        *) say "resposta $n"; finish SUCCESS "resposta $n" ;;
      esac ;;
    *'"type":"steer"'*)
      uuid=$(printf '%s' "$line" | sed 's/.*"uuid":"\([^"]*\)".*/\1/')
      case "$mode" in *'corrida"'*) finish SUCCESS trabalhando ;; esac
      hub '"type":"steer","uuid":"'"$uuid"'","accepted":true'
      case "$mode" in *'corrida"'*) hub '"type":"turn_started"' ;; esac
      hub '"type":"steer_read","uuid":"'"$uuid"'"'; say 'li no meio'; finish SUCCESS 'li no meio' ;;
    *'"type":"effort"'*) hub '"type":"response","id":"'"$id"'"' ;;
    *'"type":"context"'*) hub '"type":"response","id":"'"$id"'","data":{"groups":[{"name":"Chat Messages","type":"TOKEN_TYPE_CHAT_MESSAGES","numTokens":11}]}' ;;
    *'"type":"interrupt"'*) kill $cmd $waiter 2>/dev/null; hub '"type":"response","id":"'"$id"'"'
      if [ "$aberto" = 1 ]; then finish CANCELLED ''; fi ;;
    *'"type":"stop_task"'*) kill $cmd $waiter 2>/dev/null; hub '"type":"response","id":"'"$id"'"'; tool DONE false; ended stopped; tasks '' ;;
    *control_response*) case "$line" in *'"Cor?":"azul"'*) say respondida; finish SUCCESS respondida ;; esac ;;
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
        let script = match agent {
            AgentKind::Codex => CODEX,
            AgentKind::Agy => AGY,
            _ => OMP,
        };
        let cli = av_fake_cli::sh(&dir.path().join(agent.binary()), &scene::controlled(dir.path(), script));
        let limits = Limits { live_sessions: 2, ..Limits::default() };
        let mgr = Manager::with_limits(Store::open(&dir.path().join("av.db")).unwrap(), HashMap::from([(agent, cli.clone())]), limits).unwrap();
        // A CLI falsa age pelas palavras da mensagem, e o aviso da pasta dividida cita o título das outras tarefas.
        mgr.set_agent_helpers(av_core::manager::AgentHelpersPatch { turn_notes: Some(false), ..Default::default() }).unwrap();
        if agent == AgentKind::Agy {
            mgr.set_agy_bridge(cli);
        }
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
    let seen = s.mgr.background_command(id, "c1").unwrap();
    assert_eq!((seen.command.as_deref(), seen.output.as_deref(), seen.cut), (Some("lento"), Some("linha 1\nlinha 2\n"), false));
    // O que não está rodando volta vazio.
    assert_eq!(s.mgr.background_command(id, "outro").unwrap(), Default::default());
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
async fn enviar_agora_entra_no_turno_em_andamento() {
    for agent in [AgentKind::Codex, AgentKind::Omp, AgentKind::Agy] {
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
async fn a_mensagem_entra_sozinha_no_turno_em_andamento() {
    for agent in [AgentKind::Codex, AgentKind::Omp, AgentKind::Agy] {
        let s = Cli::new(agent);
        let id = s.submit("espera");
        s.says(id, "trabalhando").await;
        let options = av_core::MessageOptions { enter_turn: true, ..Default::default() };
        s.mgr.queue_message_opts(id, "olha isto".into(), options).unwrap();
        let task = s.settled(id, 1).await;
        assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("li no meio")), "{agent:?}");
        assert_eq!((s.sent(id, "olha isto"), results(&s.events(id)), task.queue.len()), (1, 1, 0), "{agent:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_aviso_da_subtarefa_entra_no_turno_em_andamento() {
    for agent in [AgentKind::Codex, AgentKind::Omp, AgentKind::Agy] {
        let s = Cli::new(agent);
        let id = s.submit("espera");
        s.says(id, "trabalhando").await;
        let child = s.mgr.delegate(id, av_core::Delegation { agent: Some(agent), ..scene::delegation("espera") }).unwrap().id;
        s.says(child, "trabalhando").await;
        s.mgr.notify_parent(child, "mudei a API", false).unwrap();
        let task = until(&s.mgr, id, |t| t.status == TaskStatus::Waiting).await;
        assert_eq!((task.turns, task.summary.as_deref()), (1, Some("li no meio")), "{agent:?}");
        let notes: usize = s.events(id).iter().map(|e| match e { EventKind::Delivery { notes, .. } => notes.len(), _ => 0 }).sum();
        assert_eq!((notes, results(&s.events(id))), (1, 1), "{agent:?}");
        assert!(s.mgr.task_notes(id).unwrap()[0].read_at.is_some(), "{agent:?}");
        s.mgr.cancel(id).unwrap();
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
while [ ! -f "$ctl/go" ]; do pause 0.05; done
echo '{"type":"agent_end","messages":[{"role":"assistant","stopReason":"stop"}]}'"#;
            let cli = av_fake_cli::sh(&cli, &scene::controlled(s.dir.path(), script));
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
    for (agent, answer) in [(AgentKind::Codex, "resposta 2"), (AgentKind::Omp, "li no meio"), (AgentKind::Agy, "li no meio")] {
        let s = Cli::new(agent);
        let id = s.submit("corrida");
        s.says(id, "trabalhando").await;
        s.send_now(id, "olha isto");
        let task = s.settled(id, 1).await;
        assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some(answer)), "{agent:?}");
        assert_eq!((s.sent(id, "olha isto"), results(&s.events(id))), (1, 2), "{agent:?}");
        // O Codex recusa e o daemon manda como mensagem comum; o Oh My Pi e o Antigravity guardam e abrem o turno sozinhos.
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
    let seen = s.mgr.background_command(id, "j1").unwrap();
    assert_eq!((seen.command.as_deref(), seen.output.as_deref()), (Some("lento"), Some("linha 1\n")));
    s.mgr.cancel(id).unwrap();
    assert_eq!(s.settled(id, 1).await.status, TaskStatus::Cancelled);
    // A lista que o app mostrava esvazia com o processo.
    let lists: Vec<usize> = s.events(id).iter().filter_map(|e| match e { EventKind::BackgroundTasks { tasks } => Some(tasks.len()), _ => None }).collect();
    assert_eq!(lists, [1, 0]);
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
async fn o_contexto_do_turno_tem_a_composicao_na_cli_que_a_informa() {
    use av_core::turn_context::ContextPart;
    let parts = Some(vec![(ContextPart::Messages, 11)]);
    // O Codex falso repete a medida da chamada, e a CLI não tem a composição.
    for (agent, used, window, measures, parts) in [(AgentKind::Codex, 100, 1000, 2, None), (AgentKind::Omp, 11, 5000, 1, parts.clone()), (AgentKind::Agy, 101, 5000, 1, parts)] {
        let s = Cli::new(agent);
        let id = s.submit("oi");
        s.settled(id, 1).await;
        let rows = || s.mgr.context_history(&Default::default(), None, Some(id), Default::default()).unwrap().turns;
        // A composição entra na linha depois do fim do turno.
        s.wait(|_| rows().first().is_some_and(|row| row.context.groups.is_some() == parts.is_some())).await;
        let by = |origin: &str| {
            let filter = av_core::store::HistoryFilter { origin: origin.parse().unwrap(), ..Default::default() };
            s.mgr.context_history(&filter, None, Some(id), Default::default()).unwrap().turns.len()
        };
        let asked = rows().remove(0).origin.map_or("unknown", |origin| origin.as_str());
        assert_eq!((by(asked), by("system")), (1, 0), "{agent:?}: o recorte por origem");
        let row = rows().remove(0).context;
        assert_eq!((row.start, row.end, row.window, row.measures), (Some(used), Some(used), Some(window), Some(measures)), "{agent:?}");
        assert_eq!(row.groups.map(|groups| groups.iter().map(|g| (g.kind, g.tokens)).collect::<Vec<_>>()), parts, "{agent:?}");
        // O pedido não é uma mensagem nem um turno.
        assert_eq!(s.events(id).iter().filter(|e| matches!(e, EventKind::UserMessage { .. } | EventKind::Raw { .. })).count(), 1, "{agent:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nova_tentativa_fica_na_tarefa_e_some_quando_o_modelo_responde() {
    for (agent, max, reason) in [(AgentKind::Codex, Some(3), "sobrecarga"), (AgentKind::Omp, Some(10), "500 fora do ar"), (AgentKind::Agy, None, "sobrecarga")] {
        let s = Cli::new(agent);
        let id = s.submit("falha");
        let task = until(&s.mgr, id, |t| t.retry.as_ref().is_some_and(|r| r.attempt == Some(2))).await;
        let retry = task.retry.unwrap();
        assert_eq!((retry.max, retry.reason.as_deref()), (max, Some(reason)), "{agent:?}");
        assert_eq!(retry.next_at.is_some(), agent == AgentKind::Omp);
        // Cada tentativa vai para o log, sem virar erro na conversa. O log é gravado logo depois da tarefa.
        s.wait(|s| s.events(id).iter().any(|e| matches!(e, EventKind::Retry { attempt: Some(2), .. }))).await;
        let log = s.events(id);
        assert!(!log.iter().any(|e| matches!(e, EventKind::Error { .. })), "{agent:?}");
        s.mark("go");
        let task = s.settled(id, 1).await;
        assert_eq!((task.status, task.retry, task.summary.as_deref()), (TaskStatus::Completed, None, Some("voltou")), "{agent:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_o_antigravity_encerra_o_comando_e_mantem_o_processo() {
    let s = Cli::new(AgentKind::Agy);
    let id = s.submit("comando");
    s.wait(|s| s.events(id).iter().any(|e| matches!(e, EventKind::ToolCall { .. }))).await;
    s.mgr.cancel(id).unwrap();
    let task = s.settled(id, 1).await;
    assert_eq!((task.status, task.tokens.unwrap().input), (TaskStatus::Cancelled, 100));
    s.mgr.send_message(id, "oi".into()).unwrap();
    let task = s.settled(id, 2).await;
    // O uso de cada turno soma: a ponte não manda o total da conversa.
    assert_eq!((task.status, task.session_id.as_deref(), task.tokens.unwrap().input), (TaskStatus::Completed, Some("agy-1"), 200));
    assert_eq!(task.context.and_then(|c| c.window), Some(5000));
    assert_eq!(s.lines("opens").len(), 1);
    tokio::time::sleep(Duration::from_millis(3300)).await;
    assert!(!s.has("feito"), "o comando cancelado chegou ao fim");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn comando_em_segundo_plano_do_antigravity_segura_a_tarefa_ate_ele_voltar_a_falar() {
    let s = Cli::new(AgentKind::Agy);
    let id = s.submit("fundo");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    s.mark("go");
    let task = s.settled(id, 1).await;
    assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("acabou")));
    assert!(s.events(id).iter().any(|e| matches!(e, EventKind::CliTurn { summary: Some(s) } if s == "lento")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parar_pelo_app_o_comando_do_antigravity_assenta_a_tarefa() {
    let s = Cli::new(AgentKind::Agy);
    let id = s.submit("fundo");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    s.mgr.stop_background(id, "c/task-2").await.unwrap();
    let task = s.settled(id, 1).await;
    assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("deixei rodando")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pergunta_do_codex_para_o_turno_ate_o_usuario_decidir() {
    use av_core::PermissionAnswer;
    let s = Cli::new(AgentKind::Codex);
    let id = s.submit("pergunta");
    let decisions = |s: &Cli| s.events(id).into_iter().filter_map(|e| match e { EventKind::PermissionDecision { allow, by, .. } => Some((allow, by)), _ => None }).collect::<Vec<_>>();
    let answer = PermissionAnswer { allow: true, answers: [("Cor?".to_owned(), "azul".to_owned())].into(), ..Default::default() };
    let written = PermissionAnswer { message: Some("tanto faz".into()), ..Default::default() };
    // O id do Codex é sempre 0, mas cada pergunta tem o seu no log.
    for (turn, reply, said) in [(1, answer, "respondida"), (2, PermissionAnswer::default(), "pulada"), (3, written, "outra")] {
        if turn > 1 {
            s.mgr.send_message(id, "pergunta".into()).unwrap();
        }
        until(&s.mgr, id, |t| t.turns == turn && t.waiting == Some(WaitReason::Permission)).await;
        s.mgr.answer_permission(id, &format!("q{turn}-0"), reply).await.unwrap();
        let task = s.settled(id, turn).await;
        assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some(said)));
    }
    // Cancelar com a pergunta aberta a fecha, e a conversa segue no mesmo processo.
    s.mgr.send_message(id, "pergunta".into()).unwrap();
    until(&s.mgr, id, |t| t.turns == 4 && t.waiting == Some(WaitReason::Permission)).await;
    s.mgr.cancel(id).unwrap();
    assert_eq!(s.settled(id, 4).await.status, TaskStatus::Cancelled);
    use av_core::PermissionBy::{Cancelled, User};
    assert_eq!(decisions(&s), [(true, User), (false, User), (false, User), (false, Cancelled)]);
    s.mgr.send_message(id, "oi".into()).unwrap();
    assert_eq!(s.settled(id, 5).await.status, TaskStatus::Completed);
    assert_eq!(s.lines("opens").len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pergunta_do_antigravity_espera_a_resposta_do_usuario() {
    let s = Cli::new(AgentKind::Agy);
    let id = s.submit("pergunta");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Permission)).await;
    let answer = av_core::manager::PermissionAnswer { allow: true, answers: [("Cor?".to_owned(), "azul".to_owned())].into(), ..Default::default() };
    s.mgr.answer_permission(id, "agy-3", answer).await.unwrap();
    let task = s.settled(id, 1).await;
    assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("respondida")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sem_o_hub_o_antigravity_roda_no_modo_por_turno_e_diz_por_que() {
    let mut s = Cli::new(AgentKind::Agy);
    s.mark("sem-hub");
    let per_turn = r#"read line
echo '{"event":"init","conversation_id":"agy-1"}'
echo '{"event":"result","result":{"status":"SUCCESS","response":"por turno","usage":{"input_tokens":10,"output_tokens":1}}}'"#;
    let bridge = av_fake_cli::program(&s.dir.path().join(AgentKind::Agy.binary()));
    let agy = av_fake_cli::sh(&s.dir.path().join("agy-por-turno"), per_turn);
    for bridged in [true, false] {
        let limits = Limits { live_sessions: 2, ..Limits::default() };
        s.mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::Agy, agy.clone())]), limits).unwrap();
        if bridged {
            s.mgr.set_agy_bridge(bridge.clone());
        }
        let id = s.submit("oi");
        let task = s.settled(id, 1).await;
        assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("por turno")));
        // Sem o av para a ponte, é o modo normal dele: não há o que avisar.
        let warned = s.events(id).iter().any(|e| matches!(e, EventKind::Notice { text } if text.contains("versão antiga")));
        assert_eq!(warned, bridged);
    }
}

/// O subagent do Antigravity não está na lista do segundo plano: só o fim de tudo o para.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn encerrar_a_espera_do_segundo_plano_do_antigravity_para_a_conversa_inteira() {
    let interrupts = |s: &Cli| s.lines("messages").iter().filter(|l| l.contains(r#""type":"interrupt""#)).count();
    let s = Cli::new(AgentKind::Agy);
    let id = s.submit("fundo");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    s.mgr.cancel(id).unwrap();
    assert_eq!(s.settled(id, 1).await.status, TaskStatus::Cancelled);
    assert_eq!(interrupts(&s), 1);
    // O processo segue, e a conversa também.
    s.mgr.send_message(id, "oi".into()).unwrap();
    assert_eq!(s.settled(id, 2).await.status, TaskStatus::Completed);
    assert_eq!(s.lines("opens").len(), 1);

    // O mesmo quando é o prazo do segundo plano que acaba.
    let mut s = Cli::new(AgentKind::Agy);
    let bridge = av_fake_cli::program(&s.dir.path().join(AgentKind::Agy.binary()));
    let limits = Limits { live_sessions: 2, live_background_secs: 1, ..Limits::default() };
    s.mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::Agy, bridge.clone())]), limits).unwrap();
    s.mgr.set_agy_bridge(bridge);
    let id = s.submit("fundo");
    assert_eq!(s.settled(id, 1).await.status, TaskStatus::Completed);
    assert_eq!(interrupts(&s), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_fila_anda_com_o_comando_em_segundo_plano_e_leva_o_esforco_no_mesmo_processo() {
    for (agent, wanted) in [(AgentKind::Codex, "thread/settings/update"), (AgentKind::Omp, "set_thinking_level"), (AgentKind::Agy, r#""type":"effort""#)] {
        let s = Cli::new(agent);
        let id = s.submit("fundo");
        until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
        s.mgr.queue_message_with(id, "mais isto".into(), Vec::new(), Some("high".into())).unwrap();
        let task = until(&s.mgr, id, |t| t.queue.is_empty() && t.spec.effort.is_some()).await;
        assert_eq!((task.turns, task.spec.effort.as_deref()), (1, Some("high")), "{agent:?}");
        s.wait(|s| s.lines("messages").iter().any(|l| l.contains("mais isto"))).await;
        // O esforço vai antes da mensagem.
        let lines = s.lines("messages");
        let at = |text: &str| lines.iter().position(|l| l.contains(text)).unwrap_or_else(|| panic!("{agent:?}: {text}"));
        assert!(at(wanted) < at("mais isto"), "{agent:?}");
        // O comando só acaba depois da resposta: a CLI falsa não ordena as duas saídas.
        s.says(id, if agent == AgentKind::Omp { "li parado" } else { "resposta 2" }).await;
        until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
        s.mark("go");
        assert_eq!(s.settled(id, 1).await.status, TaskStatus::Completed, "{agent:?}");
        s.mgr.send_message(id, "oi".into()).unwrap();
        s.settled(id, 2).await;
        // O Oh My Pi também é aberto para listar os modelos.
        let opens = s.lines("opens").iter().filter(|l| agent != AgentKind::Omp || l.contains("--mode")).count();
        assert_eq!(opens, 1, "{agent:?}");
    }
}

/// O turno do Oh My Pi segue aberto enquanto o comando roda: mais de uma mensagem passa por ele.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn oh_my_pi_parado_num_comando_atende_uma_mensagem_de_cada_vez() {
    let s = Cli::new(AgentKind::Omp);
    let id = s.submit("fundo");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    for text in ["um", "dois"] {
        s.mgr.queue_message(id, text.into(), Vec::new()).unwrap();
    }
    s.wait(|s| s.texts(id).iter().filter(|t| *t == "li parado").count() == 2).await;
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background) && t.queue.is_empty()).await;
    s.mark("go");
    let task = s.settled(id, 1).await;
    assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("acabou")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mensagem_que_cruza_com_o_fim_do_comando_do_oh_my_pi_nao_prende_a_tarefa() {
    let s = Cli::new(AgentKind::Omp);
    let id = s.submit("fundo");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    s.mgr.queue_message(id, "cruza".into(), Vec::new()).unwrap();
    s.says(id, "li parado").await;
    let task = s.settled(id, 1).await;
    assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("li parado")));
    assert_eq!(s.sent(id, "cruza"), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn uma_mensagem_solta_o_comando_que_segura_o_agent() {
    for agent in [AgentKind::Codex, AgentKind::Omp] {
        let s = Cli::new(agent);
        let id = s.submit("espera");
        s.says(id, "trabalhando").await;
        s.mgr.move_to_background(id).await.unwrap();
        let task = s.settled(id, 1).await;
        assert_eq!((task.status, task.queue.len()), (TaskStatus::Completed, 0), "{agent:?}");
        let sent = s.events(id).iter().filter(|e| matches!(e, EventKind::UserMessage { text, .. } if text.contains("segundo plano"))).count();
        assert_eq!(sent, 1, "{agent:?}");
    }
    let s = Cli::new(AgentKind::Agy);
    let id = s.submit("espera");
    s.says(id, "trabalhando").await;
    assert!(matches!(s.mgr.move_to_background(id).await, Err(av_core::ManagerError::Invalid(_))));
    s.mgr.cancel(id).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mensagem_da_fila_no_segundo_plano_nao_repete_as_instrucoes() {
    let s = Cli::new(AgentKind::Agy);
    // Sem onde gravar as regras, as instruções abrem a primeira mensagem, e só ela.
    let file = s.dir.path().join("arquivo");
    std::fs::write(&file, "").unwrap();
    s.mgr.set_attachments_dir(file);
    let id = s.submit("fundo");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    s.mgr.queue_message(id, "mais isto".into(), Vec::new()).unwrap();
    s.wait(|s| s.lines("messages").len() == 2).await;
    let sent: Vec<serde_json::Value> = s.lines("messages").iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert!(sent[0]["text"].as_str().unwrap().len() > "fundo".len(), "a primeira leva as instruções");
    assert_eq!(sent[1]["text"], "mais isto");
    s.mgr.cancel(id).unwrap();
    s.settled(id, 1).await;
}

#[tokio::test]
async fn a_espera_da_cli_falsa_termina_quando_a_pasta_de_controle_some() {
    let dir = tempfile::tempdir().unwrap();
    let ctl = tempfile::tempdir().unwrap();
    let script = scene::controlled(ctl.path(), r#"while [ ! -f "$ctl/go" ]; do pause 0.02; done; exit 1"#);
    let cli = av_fake_cli::sh(&dir.path().join("espera"), &script);
    let mut child = av_core::process::spawn(tokio::process::Command::new(cli).kill_on_drop(true)).unwrap();
    ctl.close().unwrap();
    let status = tokio::time::timeout(std::time::Duration::from_secs(5), child.wait())
        .await
        .expect("a CLI ficou esperando um sinal que não pode mais chegar")
        .unwrap();
    assert!(status.success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conversa_ganha_os_comandos_da_cli_uma_vez() {
    for (agent, first) in [(AgentKind::Codex, "compact"), (AgentKind::Omp, "compact"), (AgentKind::Agy, "plan")] {
        let cli = Cli::new(agent);
        let id = cli.submit("oi");
        cli.settled(id, 1).await;
        cli.mgr.send_message(id, "de novo".into()).unwrap();
        cli.settled(id, 2).await;
        let lists: Vec<Vec<String>> = cli.events(id).into_iter().filter_map(|e| match e { EventKind::SessionStarted { commands, command_details, .. } if !commands.is_empty() => { assert_eq!(command_details.len(), commands.len()); Some(commands) } _ => None }).collect();
        assert_eq!(lists.len(), 1, "{agent:?}: {lists:?}");
        assert_eq!(lists[0][0], first, "{agent:?}");
    }
}

/// Também quando é o comando que abre o processo: a lista chega antes de a mensagem sair.
#[tokio::test(flavor = "multi_thread")]
async fn compact_compacta_e_fecha_o_turno_no_codex_e_no_oh_my_pi() {
    for agent in [AgentKind::Codex, AgentKind::Omp] {
        let cli = Cli::new(agent);
        let id = cli.submit("/compact");
        let task = cli.settled(id, 1).await;
        assert_eq!(task.status, TaskStatus::Completed, "{agent:?}");
        assert!(cli.events(id).iter().any(|e| matches!(e, EventKind::Compacted { .. })), "{agent:?}");
        cli.mgr.send_message(id, "segue".into()).unwrap();
        cli.settled(id, 2).await;
        assert_eq!(results(&cli.events(id)), 2, "{agent:?}");
    }
}

/// O aviso de uma espera (ADR 0079) abre o turno na sessão viva de cada CLI, como uma mensagem.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_aviso_de_uma_espera_abre_um_turno_em_cada_cli() {
    for agent in [AgentKind::Codex, AgentKind::Omp, AgentKind::Agy] {
        let s = Cli::new(agent);
        let watching = tokio::spawn(s.mgr.clone().run_watches());
        let (waiter, target) = (s.submit("oi"), s.submit("espera"));
        s.settled(waiter, 1).await;
        s.says(target, "trabalhando").await;
        // O aviso leva o nome do alvo, e a CLI falsa segura o turno de quem diz `espera`.
        s.mgr.rename_task(target, Some("alvo".into())).unwrap();
        let reply = s.mgr.watch(waiter, &target.to_string(), None).unwrap();
        assert!(matches!(reply, av_core::manager::Watching::Waiting(_)), "{agent:?}: {reply:?}");
        s.send_now(target, "olha isto");
        let task = s.settled(waiter, 2).await;
        assert_eq!(task.status, TaskStatus::Completed, "{agent:?}");
        assert!(s.mgr.watches(waiter).unwrap().is_empty(), "{agent:?}");
        let told: Vec<Uuid> =
            s.events(waiter).into_iter().filter_map(|e| if let EventKind::Watched { items } = e { Some(items) } else { None }).flatten().map(|i| i.target).collect();
        assert_eq!(told, [target], "{agent:?}");
        let sent = s.lines("messages").into_iter().find(|l| l.contains("terminou bem")).unwrap();
        assert!(sent.contains("li no meio") && sent.contains("não é uma mensagem do usuário"), "{agent:?}: {sent}");
        watching.abort();
    }
}

/// Com um comando em segundo plano vivo, o aviso entra no mesmo turno (ADR 0113), também na CLI que o deixa aberto.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_aviso_de_uma_espera_entra_na_pausa_de_cada_cli() {
    for (agent, prompt) in [(AgentKind::Codex, "fundo"), (AgentKind::Omp, "fundo"), (AgentKind::Agy, "fundo"), (AgentKind::Omp, "fundo duvida")] {
        let s = Cli::new(agent);
        let watching = tokio::spawn(s.mgr.clone().run_watches());
        let (waiter, target) = (s.submit(prompt), s.submit("espera"));
        until(&s.mgr, waiter, |t| t.waiting == Some(WaitReason::Background)).await;
        s.says(target, "trabalhando").await;
        s.mgr.rename_task(target, Some("alvo".into())).unwrap();
        s.mgr.watch(waiter, &target.to_string(), None).unwrap();
        s.send_now(target, "olha isto");
        s.settled(target, 1).await;
        let told = || s.events(waiter).iter().filter(|e| matches!(e, EventKind::Watched { .. })).count();
        if prompt.contains("duvida") {
            s.mgr.sweep_watches(None);
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert_eq!(told(), 0, "{agent:?}: a pergunta espera o usuário");
            s.mgr.cancel(waiter).unwrap();
        } else {
            // Só o Oh My Pi espera sem fechar a resposta (`adapters::live::rests_mid_turn`).
            assert_eq!(results(&s.events(waiter)) > 0, agent != AgentKind::Omp, "{agent:?}");
            s.wait(|_| told() == 1).await;
            s.says(waiter, if agent == AgentKind::Omp { "li parado" } else { "resposta 2" }).await;
            let task = until(&s.mgr, waiter, |t| t.waiting == Some(WaitReason::Background)).await;
            assert_eq!((task.status, task.turns), (TaskStatus::Running, 1), "{agent:?}");
            s.mark("go");
            assert_eq!(s.settled(waiter, 1).await.status, TaskStatus::Completed, "{agent:?}");
            assert!(told() == 1 && s.mgr.watches(waiter).unwrap().is_empty(), "{agent:?}");
        }
        watching.abort();
    }
}

/// Os hooks do usuário leem a mensagem como texto dele: as instruções vão por fora, na pasta da tarefa.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_antigravity_recebe_so_a_mensagem_e_cada_tarefa_tem_as_proprias_regras() {
    let s = Cli::new(AgentKind::Agy);
    let files = tempfile::tempdir().unwrap();
    s.mgr.set_attachments_dir(files.path().to_path_buf());
    let submit = |role: &str| {
        let spec: TaskSpec = serde_json::from_value(serde_json::json!({
            "agent": "agy", "prompt": "oi", "cwd": s.dir.path().join("cwd"), "autonomy": "full", "role": role,
        }))
        .unwrap();
        s.mgr.submit(spec).unwrap().id
    };
    let rules = |id: Uuid| std::fs::read_to_string(s.mgr.attachments_dir(id).join(".agents/rules/agent-vision-01.md"));
    let (a, b) = (submit("função A"), submit("função B"));
    for id in [a, b] {
        assert_eq!(s.settled(id, 1).await.status, TaskStatus::Completed);
    }
    s.mgr.send_message(a, "de novo".into()).unwrap();
    s.settled(a, 2).await;
    assert!(rules(a).unwrap().contains("função A") && !rules(a).unwrap().contains("função B"));
    assert!(rules(b).unwrap().contains("função B"));
    let sent = s.lines("messages").join("\n");
    assert!(sent.contains("de novo") && !sent.contains("função") && !sent.contains("agent-vision para"), "{sent}");
    // O processo serve para a segunda mensagem: um por tarefa.
    assert_eq!(s.lines("opens").len(), 2);
    assert!(std::fs::read_dir(s.dir.path().join("cwd")).unwrap().next().is_none(), "nada na pasta do projeto");
    s.mgr.delete_task(a).unwrap();
    assert!(rules(a).is_err() && rules(b).is_ok(), "as regras somem com a tarefa");
}
