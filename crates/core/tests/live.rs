//! Sessão viva do Claude Code (ADR 0028) com uma CLI falsa que fala o `stream-json` dos dois lados: lê do stdin as
//! mensagens e os `control_request`, responde o `initialize`, o `interrupt`, o `stop_task` e o `end_session`, e
//! escreve `command_lifecycle`, `result` e o turno que ela abre sozinha quando o segundo plano acaba.
//!
//! A pasta de controle guarda o que a CLI viu: `opens` (uma linha por processo, com os argumentos), `messages`,
//! `controls`, `token` e `exits`. O comportamento sai do texto da mensagem: `espera` segura o turno até o arquivo
//! `go` (ou o `interrupt`), `segundo-plano` deixa um comando vivo até `bg-done` (ou o `stop_task`) e `tarde` abre,
//! depois do `result`, um turno sem mensagem quando aparece `tarde-go`. `solta` escreve, depois do turno e sem abrir outro, a linha que
//! aparecer em `solta-go`. Com `recusar`, o `initialize` falha. Sem
//! `--input-format`, ela roda como no modo por turno.
//!
//! Pedido de ferramenta: `pede` faz a CLI chamar o Bash e mandar um `can_use_tool`; a resposta do host (sempre uma
//! negação) vai para `answers` e decide o resultado da ferramenta.
//!
//! Perguntas (ADR 0030): `pergunta` faz a CLI chamar o `AskUserQuestion` e mandar o `can_use_tool` dele; com `allow`,
//! o resultado da ferramenta repete as respostas que vieram em `updatedInput.answers`. Esperando a resposta,
//! `retirar` faz a CLI desistir do pedido (como um hook que respondeu antes), o `interrupt` também, e `cai` derruba o
//! processo.
//!
//! A resposta é `feito`; com `sem-cota`, o turno acaba com o erro de limite de uso; com `duvida`, termina numa pergunta, e com `relata`, conta o que achou.
//!
//! "Enviar agora" (ADR 0030): a mensagem que chega com um turno no meio fica pendente (`queued`); o `interrupt` com
//! `send_now` a põe no turno em andamento, que acaba com um `result` listando as duas. Sem ele, ela abre o turno
//! seguinte.

mod scene;

use std::collections::HashMap;
use std::time::Duration;

use av_core::manager::{Limits, Manager};
use av_core::{
    AgentKind, Autonomy, EventKind, PermissionAnswer, PermissionBy, Store, Task, TaskSpec, TaskStatus, WaitReason, WatchOutcome};
use scene::until;
use uuid::Uuid;

const CLI: &str = r#"printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> "$ctl/opens"
printf '%s\n' "${CLAUDE_CODE_PROMPT_CACHE_TTL:--}" >> "$ctl/ttl"
case " $* " in
  *" --input-format "*) ;;
  *)
    prompt=$(cat)
    printf '%s\n' "$prompt" >> "$ctl/messages"
    echo '{"type":"system","subtype":"init","session_id":"sessao-viva","model":"fake"}'
    echo '{"type":"result","subtype":"success","is_error":false,"result":"por turno"}'
    exit 0 ;;
esac
printf '%s' "$AV_MCP_TOKEN" > "$ctl/token.tmp" && mv "$ctl/token.tmp" "$ctl/token"
st="$ctl/st-$$"
mkdir -p "$st"
say() { printf '%s\n' "$1"; }
field() { printf '%s' "$2" | sed -n 's/.*"'"$1"'":"\([^"]*\)".*/\1/p'; }
stopped() { [ -f "$st/stop" ] && [ ! -f "$ctl/teimoso" ]; }
background() {
  rm -f "$st/stop"
  while [ ! -f "$ctl/bg-done" ] && ! stopped && [ ! -f "$st/absorbed" ]; do pause 0.02; done
  rm -f "$st/bg-alive"
  [ -f "$st/absorbed" ] && return
  if stopped; then
    say '{"type":"system","subtype":"task_notification","task_id":"bg1","status":"stopped","summary":"parado"}'
    say '{"type":"system","subtype":"background_tasks_changed","tasks":[]}'
    return
  fi
  say '{"type":"system","subtype":"task_notification","task_id":"bg1","status":"completed","summary":"o servidor terminou"}'
  say '{"type":"system","subtype":"background_tasks_changed","tasks":[]}'
  say '{"type":"system","subtype":"init","session_id":"sessao-viva","model":"fake"}'
  say '{"type":"assistant","message":{"model":"fake","content":[{"type":"text","text":"o segundo plano acabou"}]}}'
  if [ -f "$ctl/volta-falha" ]; then
    say '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":'"$(cat "$ctl/limite")"',"rateLimitType":"five_hour"}}'
    say '{"type":"result","subtype":"error_during_execution","is_error":true,"result":"You'"'"'ve hit your usage limit","terminal_reason":"completed","queued_turn_count":0,"origin":{"kind":"task-notification"},"total_cost_usd":0.01}'
    return
  fi
  say '{"type":"result","subtype":"success","is_error":false,"result":"segundo plano visto","terminal_reason":"completed","queued_turn_count":0,"origin":{"kind":"task-notification"},"total_cost_usd":0.01}'
}
late() {
  while [ ! -f "$ctl/tarde-go" ]; do pause 0.02; done
  rm -f "$st/interrupt"
  spontaneous "o build acabou" "voltei sozinha"
  touch "$ctl/tarde-feito"
  if [ -f "$ctl/tarde-sai" ]; then kill $$; fi
}
spontaneous() {
  say '{"type":"system","subtype":"task_notification","task_id":"bg2","status":"completed","summary":"'"$1"'"}'
  say '{"type":"system","subtype":"init","session_id":"sessao-viva","model":"fake"}'
  say '{"type":"assistant","message":{"model":"fake","content":[{"type":"text","text":"'"$2"'"}]}}'
  if [ -f "$ctl/tarde-espera" ]; then
    while [ ! -f "$ctl/go" ] && [ ! -f "$st/interrupt" ]; do pause 0.02; done
  fi
  if [ -f "$st/interrupt" ]; then
    rm -f "$st/interrupt"
    say '{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_tools","queued_turn_count":0,"origin":{"kind":"task-notification"}}'
  else
    say '{"type":"result","subtype":"success","is_error":false,"result":"turno da CLI","terminal_reason":"completed","queued_turn_count":0,"origin":{"kind":"task-notification"},"total_cost_usd":0.01}'
  fi
}
absorbed() {
  u="$1"
  # O turno da mensagem ainda fecha (o `idle` depois do `result`): o turno da CLI só começa depois dele.
  while [ -f "$st/turning" ]; do pause 0.02; done
  touch "$st/absorbed"
  say '{"type":"system","subtype":"task_notification","task_id":"bg1","status":"completed","summary":"o servidor terminou"}'
  say '{"type":"system","subtype":"background_tasks_changed","tasks":[]}'
  say '{"type":"system","subtype":"init","session_id":"sessao-viva","model":"fake"}'
  say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"queued"}'
  say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"started"}'
  say '{"type":"assistant","message":{"model":"fake","content":[{"type":"text","text":"as duas coisas"}]}}'
  say '{"type":"result","subtype":"success","is_error":false,"result":"absorvida","terminal_reason":"completed","queued_turn_count":0,"user_message_uuids":["'"$u"'"],"origin":{"kind":"task-notification"},"total_cost_usd":0.01}'
  say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"completed"}'
}
tool_result() {
  say '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":"'"$1"'","is_error":'"$2"'}]}}'
}
ask() {
  rid="pede-$1"
  say '{"type":"assistant","message":{"model":"fake","content":[{"type":"tool_use","id":"toolu_1","name":"Bash","input":{"command":"npm test"}}]}}'
  say '{"type":"control_request","request_id":"'"$rid"'","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"npm test"},"permission_suggestions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"npm test"}],"behavior":"allow","destination":"localSettings"},{"type":"setMode","mode":"acceptEdits","destination":"localSettings"}],"tool_use_id":"toolu_1"}}'
  while [ ! -f "$st/answer-$rid" ]; do pause 0.02; done
  if grep -q '"behavior":"allow"' "$st/answer-$rid"; then
    tool_result "testes passaram" false
  else
    tool_result "$(sed -n 's/.*"message":"\([^"]*\)".*/\1/p' "$st/answer-$rid")" true
  fi
}
question() {
  rid="pergunta-$1"
  q='{"questions":[{"question":"Chá ou café?","header":"Bebida","options":[{"label":"Chá","description":"quente"},{"label":"Café","description":"forte"}],"multiSelect":false}]}'
  say '{"type":"assistant","message":{"model":"fake","content":[{"type":"tool_use","id":"toolu_1","name":"AskUserQuestion","input":'"$q"'}]}}'
  say '{"type":"control_request","request_id":"'"$rid"'","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":'"$q"',"tool_use_id":"toolu_1","requires_user_interaction":true}}'
  while [ ! -f "$st/answer-$rid" ] && [ ! -f "$st/interrupt" ] && [ ! -f "$ctl/retirar" ] && [ ! -f "$ctl/cai" ]; do pause 0.02; done
  if [ ! -f "$st/answer-$rid" ]; then
    if [ -f "$ctl/cai" ]; then kill $$; exit 0; fi
    # Interrupção, ou um hook do usuário respondeu antes: a CLI desiste do pedido, sem resposta do host.
    say '{"type":"control_cancel_request","request_id":"'"$rid"'"}'
    [ -f "$st/interrupt" ] || tool_result "respondido pelo hook" false
    return
  fi
  if grep -q '"behavior":"allow"' "$st/answer-$rid"; then
    tool_result "respondido: $(sed -n 's/.*"answers":{\([^}]*\)}.*/\1/p' "$st/answer-$rid" | tr -d '"')" false
  else
    tool_result "$(sed -n 's/.*"message":"\([^"]*\)".*/\1/p' "$st/answer-$rid")" true
  fi
}
turn() {
  u="$1"
  rm -f "$st/interrupt"
  touch "$st/busy" "$st/turning"
  say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"queued"}'
  say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"started"}'
  say '{"type":"system","subtype":"init","session_id":"sessao-viva","model":"fake"}'
  say '{"type":"user","isReplay":true,"uuid":"'"$u"'","message":{"role":"user","content":"eco"}}'
  say '{"type":"assistant","message":{"model":"fake","content":[{"type":"text","text":"trabalhando"}]}}'
  case "$2" in *contexto*) say '{"type":"stream_event","event":{"type":"message_delta","usage":{"input_tokens":900,"output_tokens":100}}}' ;; esac
  # Três chamadas ao modelo com uma compactação antes da última.
  case "$2" in *compacta*)
    say '{"type":"stream_event","event":{"type":"message_delta","usage":{"input_tokens":400,"output_tokens":100}}}'
    say '{"type":"stream_event","event":{"type":"message_delta","usage":{"input_tokens":700,"output_tokens":100}}}'
    say '{"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"auto","pre_tokens":950,"post_tokens":60}}'
    say '{"type":"stream_event","event":{"type":"message_delta","usage":{"input_tokens":80,"output_tokens":10}}}' ;;
  esac
  # A chamada feita de dentro de um script fecha uma resposta com o uso zerado.
  case "$2" in *script*)
    say '{"type":"stream_event","event":{"type":"message_delta","usage":{"input_tokens":0,"cache_creation_input_tokens":null,"cache_read_input_tokens":null,"output_tokens":0}}}'
    say '{"type":"assistant","message":{"model":"fake","content":[{"type":"text","text":"script rodando"}]}}' ;;
  esac
  # Um script com um comando demorado: o agent só espera por ele, e volta a falar no meio com `pensa`.
  case "$2" in *aguarda*)
    say '{"type":"assistant","message":{"id":"msg-s","model":"fake","content":[{"type":"tool_use","id":"toolu_cc_1","name":"Bash","input":{"command":"npm test"}}]}}'
    while [ ! -f "$ctl/pensa" ]; do pause 0.02; done
    say '{"type":"assistant","message":{"model":"fake","content":[{"type":"text","text":"pensei"}]}}'
    while [ ! -f "$ctl/go" ]; do pause 0.02; done
    say '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_cc_1","content":"ok"}]}}' ;;
  esac
  case "$2" in *pede*) ask "$u" ;; esac
  case "$2" in *pergunta*) question "$u" ;; esac
  case "$2" in *segundo-plano*)
    rm -f "$st/absorbed"
    touch "$st/bg-alive"
    printf '\033[32mpronto\033[0m na porta 3000\r\n' > "$st/bg1.output"
    say '{"type":"assistant","message":{"model":"fake","content":[{"type":"tool_use","id":"tu-bg","name":"Bash","input":{"command":"npm run dev"}}]}}'
    say '{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"bg1","task_type":"local_bash","description":"servidor"}]}'
    say '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tu-bg","content":"rodando"}]},"tool_use_result":{"backgroundTaskId":"bg1","backgroundOutputPath":"'"$st"'/bg1.output"}}'
    background & ;;
  esac
  case "$2" in *preso*)
    pause 0.3
    touch "$st/holding"
    say '{"type":"system","subtype":"task_started","task_id":"fg1","is_backgrounded":false,"task_type":"local_bash","description":"lento"}'
    while [ -f "$st/holding" ]; do pause 0.02; done ;;
  esac
  case "$2" in *espera*)
    while [ ! -f "$ctl/go" ] && [ ! -f "$st/interrupt" ] && [ ! -f "$st/sendnow" ]; do pause 0.02; done ;;
  esac
  # Entre duas etapas a CLI lê sozinha a mensagem que chegou no meio do turno.
  case "$2" in *etapas*)
    while [ ! -f "$ctl/etapa" ] && [ ! -f "$st/interrupt" ] && [ ! -f "$st/sendnow" ]; do pause 0.02; done
    [ -f "$st/pending-line" ] && [ ! -f "$st/interrupt" ] && touch "$st/sendnow" ;;
  esac
  if [ -f "$st/sendnow" ]; then
    rm -f "$st/sendnow"
    p=$(field uuid "$(cat "$st/pending-line")")
    rm -f "$st/pending-line"
    say '{"type":"command_lifecycle","command_uuid":"'"$p"'","state":"started"}'
    say '{"type":"assistant","message":{"model":"fake","content":[{"type":"text","text":"junto"}]}}'
    say '{"type":"result","subtype":"success","is_error":false,"result":"feito","terminal_reason":"completed","queued_turn_count":0,"user_message_uuids":["'"$u"'","'"$p"'"],"total_cost_usd":0.01}'
    say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"completed"}'
    say '{"type":"command_lifecycle","command_uuid":"'"$p"'","state":"completed"}'
  elif [ -f "$st/interrupt" ]; then
    rm -f "$st/interrupt"
    say '{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_streaming","queued_turn_count":0,"errors":["[ede_diagnostic] interrompido"]}'
    say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"cancelled"}'
  else
    said=feito
    case "$2" in *duvida*) said="Pergunta: qual porta eu uso?" ;; *relata*) said="achei três falhas" ;; esac
    ok='"subtype":"success","is_error":false'
    case "$2" in *sem-cota*) [ -f "$ctl/limite" ] && say '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":'"$(cat "$ctl/limite")"',"rateLimitType":"five_hour"}}' ;; esac
    case "$2" in *sem-cota*) ok='"subtype":"error_during_execution","is_error":true'; said="You've hit your usage limit" ;; esac
    say '{"type":"result",'"$ok"',"result":"'"$said"'","terminal_reason":"completed","queued_turn_count":0,"user_message_uuids":["'"$u"'"],"total_cost_usd":0.01}'
    say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"completed"}'
  fi
  case "$2" in *rajada*) spontaneous "o teste acabou" "logo depois" ;; esac
  rm -f "$st/busy"
  # A mensagem que viu o turno ocupado já gravou a pendência. Se outro turno começou nesta espera (`busy` de novo), a
  # pendência é dele: pegá-la aqui rodaria a mesma mensagem duas vezes.
  sleep 0.05
  if [ ! -f "$st/busy" ] && [ -f "$st/pending-line" ]; then
    pl=$(cat "$st/pending-line")
    rm -f "$st/pending-line"
    turn "$(field uuid "$pl")" "$pl"
    return
  fi
  say '{"type":"system","subtype":"session_state_changed","state":"idle"}'
  rm -f "$st/turning"
  case "$2" in *tarde*) late & ;; esac
  case "$2" in *solta*) { while [ ! -f "$ctl/solta-go" ]; do pause 0.02; done; cat "$ctl/solta-go"; } & ;; esac
}
reply() { say '{"type":"control_response","response":{"subtype":"success","request_id":"'"$1"'","response":'"$2"'}}'; }
while IFS= read -r line; do
  case "$line" in
    *'"control_response"'*)
      rid=$(field request_id "$line")
      printf '%s\n' "$line" >> "$ctl/answers"
      printf '%s\n' "$line" > "$st/answer.tmp" && mv "$st/answer.tmp" "$st/answer-$rid" ;;
    *'"control_request"'*)
      rid=$(field request_id "$line")
      sub=$(field subtype "$line")
      printf '%s\n' "$sub" >> "$ctl/controls"
      printf '%s\n' "$line" >> "$ctl/controls-full"
      case "$sub" in
        initialize)
          if [ -f "$ctl/recusar" ]; then
            say '{"type":"control_response","response":{"subtype":"error","request_id":"'"$rid"'","error":"recusado"}}'
          else
            reply "$rid" '{"account":{"email":"conta@exemplo.com"}}'
          fi ;;
        interrupt)
          case "$line" in
            *'"send_now":true'*) touch "$st/sendnow"; reply "$rid" '{"still_queued":["'"$(field uuid "$(cat "$st/pending-line")")"'"],"send_now":"delivering"}' ;;
            *) touch "$st/interrupt"; reply "$rid" '{"still_queued":[]}' ;;
          esac ;;
        cancel_async_message)
          u=$(field message_uuid "$line")
          if grep -qs "$u" "$st/pending-line"; then
            rm -f "$st/pending-line"
            say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"cancelled"}'
          fi
          reply "$rid" '{}' ;;
        stop_task) touch "$st/stop"; reply "$rid" '{}' ;;
        get_context_usage)
          printf '%s\n' "$sub" >> "$ctl/composicoes"
          [ -f "$ctl/composicao-lenta" ] && pause 1
          if [ -f "$ctl/composicao" ]; then reply "$rid" "$(cat "$ctl/composicao")"; elif [ ! -f "$ctl/composicao-muda" ]; then reply "$rid" '{}'; fi ;;
        mcp_status) if [ -f "$ctl/mcp" ]; then reply "$rid" "$(cat "$ctl/mcp")"; else reply "$rid" '{}'; fi ;;
        background_tasks)
          if [ -f "$st/holding" ]; then
            # A lista sai antes de soltar o turno: o `result` não pode passar na frente dela.
            say '{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"fg1","task_type":"local_bash","description":"lento"}]}'
            rm -f "$st/holding"
          fi
          reply "$rid" '{}' ;;
        end_session) reply "$rid" 'null'; echo fim >> "$ctl/exits"; exit 0 ;;
        *) reply "$rid" '{}' ;;
      esac ;;
    *'"type":"user"'*)
      printf '%s\n' "$line" >> "$ctl/messages"
      # A mensagem depois do `result`, com o segundo plano vivo, entra no turno que a CLI abre quando ele acaba. Vem
      # antes do `busy`: entre o `result` e o fim do turno a CLI falsa ainda se marca ocupada, e numa máquina lenta a
      # mensagem chega nessa janela (a CLI real já não está ocupada).
      if [ -f "$st/bg-alive" ] && [ -f "$ctl/absorver" ]; then
        absorbed "$(field uuid "$line")" &
      elif [ -f "$st/busy" ]; then
        printf '%s' "$line" > "$st/pending-line"
        say '{"type":"command_lifecycle","command_uuid":"'"$(field uuid "$line")"'","state":"queued"}'
      else
        turn "$(field uuid "$line")" "$line" &
      fi ;;
  esac
done
echo fim >> "$ctl/exits""#;

struct Live {
    dir: tempfile::TempDir,
    mgr: Manager,
}

fn limits(sessions: usize) -> Limits {
    Limits { live_sessions: sessions, ..Limits::default() }
}

impl Live {
    fn new(limits: Limits) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("cwd")).unwrap();
        let cli = av_fake_cli::sh(&dir.path().join("claude"), &scene::controlled(dir.path(), CLI));
        let bins = HashMap::from([(AgentKind::ClaudeCode, cli)]);
        let mgr = Manager::with_limits(Store::open(&dir.path().join("av.db")).unwrap(), bins, limits).unwrap();
        // A CLI falsa age pelas palavras da mensagem, e o aviso da pasta dividida cita o título das outras tarefas.
        mgr.set_agent_helpers(av_core::manager::AgentHelpersPatch { turn_notes: Some(false), ..Default::default() }).unwrap();
        Self { dir, mgr }
    }

    fn spec(&self, prompt: &str) -> TaskSpec {
        serde_json::from_value(serde_json::json!({
            "agent": "claude_code", "prompt": prompt, "cwd": self.dir.path().join("cwd"), "autonomy": "full",
        }))
        .unwrap()
    }

    fn lines(&self, file: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join(file)).unwrap_or_default().lines().map(String::from).collect()
    }

    /// Processos abertos: os da sessão viva e os do modo por turno.
    fn opens(&self) -> (usize, usize) {
        let opens = self.lines("opens");
        let live = opens.iter().filter(|l| l.contains("--input-format")).count();
        (live, opens.len() - live)
    }

    fn mark(&self, name: &str) {
        std::fs::write(self.dir.path().join(name), "").unwrap();
    }

    fn submit(&self, prompt: &str) -> Uuid {
        self.mgr.submit(self.spec(prompt)).unwrap().id
    }

    async fn settled(&self, id: Uuid) -> Task {
        until(&self.mgr, id, |t| t.status.is_settled()).await
    }

    async fn turns(&self, id: Uuid, turns: u32) -> Task {
        until(&self.mgr, id, |t| t.turns == turns && t.status.is_settled()).await
    }

    fn events(&self, id: Uuid) -> Vec<EventKind> {
        self.mgr.events(id, None).unwrap().into_iter().map(|e| e.kind).collect()
    }

    fn context(&self, id: Uuid) -> Vec<av_core::turn_context::ContextTurn> {
        self.mgr.context_history(&Default::default(), None, Some(id), Default::default()).unwrap().turns
    }

    fn user_messages(&self, id: Uuid) -> Vec<String> {
        self.events(id).into_iter().filter_map(|e| match e { EventKind::UserMessage { text, .. } => Some(text), _ => None }).collect()
    }

    /// Espera a CLI escrever a mensagem `text` no log da tarefa.
    async fn says(&self, id: Uuid, text: &str) {
        self.says_times(id, text, 1).await;
    }

    /// Espera a CLI escrever `text` pela `n`-ésima vez: a CLI falsa repete as mesmas falas a cada turno.
    async fn says_times(&self, id: Uuid, text: &str, n: usize) {
        wait(|| self.events(id).iter().filter(|e| matches!(e, EventKind::Message { text: t } if t == text)).count() >= n).await;
    }

    /// Espera a pergunta aberta da tarefa e devolve o id do pedido.
    async fn asked(&self, id: Uuid) -> String {
        let found = || {
            self.events(id).into_iter().rev().find_map(|e| match e {
                EventKind::PermissionRequest { request_id, .. } => Some(request_id),
                _ => None,
            })
        };
        wait(|| found().is_some()).await;
        found().unwrap()
    }

    /// As decisões no log: `(pedido, permitido, quem)`.
    fn decisions(&self, id: Uuid) -> Vec<(String, bool, PermissionBy)> {
        self.events(id)
            .into_iter()
            .filter_map(|e| match e {
                EventKind::PermissionDecision { request_id, allow, by, .. } => Some((request_id, allow, by)),
                _ => None,
            })
            .collect()
    }

    /// As respostas do host que a CLI recebeu para o pedido.
    fn answers(&self, request_id: &str) -> Vec<String> {
        self.lines("answers").into_iter().filter(|l| l.contains(request_id)).collect()
    }
}

fn allow() -> PermissionAnswer {
    PermissionAnswer { allow: true, ..Default::default() }
}

/// Espera a condição, por até 10 s.
async fn wait(ok: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !ok() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a condição não chegou a tempo");
}

/// O arquivo que o agent escreve fica inteiro no histórico (ADR 0120), também quando a chamada chega sem turno.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn arquivo_grande_da_saida_atrasada_fica_inteiro_ao_vivo_e_no_banco() {
    let s = Live::new(limits(4));
    let id = s.submit("solta");
    s.settled(id).await;
    let settled = s.events(id).len();
    let mut bus = s.mgr.subscribe();
    let content = "0123456789\n".repeat(av_core::adapters::tool_output_chars());
    let line = serde_json::json!({ "type": "assistant", "message": { "model": "fake", "content": [
        { "type": "tool_use", "id": "grande", "name": "Write", "input": { "file_path": "/p/a.txt", "content": content } }] } });
    let ready = s.dir.path().join("solta-go.tmp");
    std::fs::write(&ready, format!("{line}\n")).unwrap();
    std::fs::rename(ready, s.dir.path().join("solta-go")).unwrap();

    let whole = |kind: &EventKind| matches!(kind, EventKind::ToolCall { id: Some(call), input, full_content: None, .. } if call == "grande" && input["content"] == content);
    wait(|| s.events(id).len() > settled).await;
    let late = s.events(id).split_off(settled);
    assert!(matches!(&late[..], [only] if whole(only)), "só a chamada, inteira, e nenhum turno novo: {} evento(s)", late.len());
    assert_eq!(s.mgr.get_task(id).unwrap().turns, 1);
    let live = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let av_core::BusMessage::TaskEvent(event) = bus.recv().await.unwrap() { break event.kind }
        }
    }).await.expect("o barramento não avisou");
    assert!(whole(&live), "no barramento");
}

/// O servidor MCP que não abriu é contado na mensagem seguinte, uma vez, e o que só pede login não (ADR 0105).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn servidor_mcp_que_nao_abriu_vai_na_mensagem_seguinte() {
    let s = Live::new(limits(4));
    s.mgr.set_agent_helpers(av_core::manager::AgentHelpersPatch { turn_notes: Some(true), ..Default::default() }).unwrap();
    std::fs::write(s.dir.path().join("mcp"), r#"{"mcpServers":[{"name":"notas","status":"failed","error":"fetch failed"},{"name":"agenda","status":"needs-auth"},{"name":"av","status":"connected"}]}"#).unwrap();
    let id = s.submit("oi");
    s.settled(id).await;
    wait(|| s.lines("controls").iter().any(|c| c == "mcp_status")).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    for text in ["e agora", "de novo"] {
        s.mgr.send_message(id, text.into()).unwrap();
        s.settled(id).await;
    }
    let notes: Vec<_> = s.events(id).into_iter().filter_map(|e| if let EventKind::TurnNotes { notes } = e { Some(notes) } else { None }).collect();
    let server = av_core::turn_notes::NotedServer { name: "notas".into(), error: Some("fetch failed".into()) };
    assert_eq!(notes, [[av_core::turn_notes::TurnNote::McpDown { servers: vec![server] }]]);
    assert!(s.lines("messages").iter().any(|m| m.contains("e agora") && m.contains("fetch failed")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dois_turnos_no_mesmo_processo() {
    let s = Live::new(limits(4));
    let id = s.submit("oi");
    assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
    s.mgr.send_message(id, "de novo".into()).unwrap();
    let task = s.turns(id, 2).await;
    assert_eq!(task.status, TaskStatus::Completed);
    assert_eq!(s.opens(), (1, 0), "o segundo turno usou o mesmo processo");
    assert_eq!(s.lines("messages").len(), 2);
    assert_eq!(s.mgr.live_sessions(), 1);
    // A resposta do `initialize` (com a conta) não vai para o log.
    let log = serde_json::to_string(&s.events(id)).unwrap();
    assert!(!log.contains("conta@exemplo.com"), "{log}");
    assert_eq!(s.lines("controls"), ["initialize"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_interrompe_e_o_processo_segue_para_a_proxima_mensagem() {
    let s = Live::new(limits(4));
    let id = s.submit("espera");
    s.says(id, "trabalhando").await;
    s.mgr.cancel(id).unwrap();
    assert_eq!(s.settled(id).await.status, TaskStatus::Cancelled);
    assert!(s.lines("controls").contains(&"interrupt".to_string()));
    assert!(s.events(id).iter().any(|e| matches!(e, EventKind::Result { stop: Some(av_core::StopReason::Aborted), .. })));
    s.mgr.send_message(id, "oi".into()).unwrap();
    assert_eq!(s.turns(id, 2).await.status, TaskStatus::Completed);
    assert_eq!(s.opens(), (1, 0), "o interrupt não fechou o processo");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_no_meio_de_um_script_nao_zera_o_contexto() {
    let s = Live::new(limits(4));
    let id = s.submit("contexto script espera");
    s.says(id, "script rodando").await;
    let used = |t: Task| t.context.map(|c| c.used);
    assert_eq!(used(s.mgr.get_task(id).unwrap()), Some(1000), "com o script rodando, vale o último uso do modelo");
    s.mgr.cancel(id).unwrap();
    let task = s.settled(id).await;
    assert_eq!((task.status, used(task)), (TaskStatus::Cancelled, Some(1000)));
    let history: Vec<_> = s.events(id).into_iter().filter_map(|e| match e { EventKind::Context { used, .. } => Some(used), _ => None }).collect();
    assert_eq!(history, [Some(1000)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_contexto_de_cada_turno_vai_para_o_historico_com_a_composicao() {
    let s = Live::new(limits(4));
    std::fs::write(s.dir.path().join("composicao"), r#"{"categories":[{"id":"messages","name":"Messages","tokens":90,"kind":"used"},{"id":"free_space","name":"Free space","tokens":900,"kind":"free"}]}"#).unwrap();
    let id = s.submit("contexto");
    s.settled(id).await;
    s.mgr.send_message(id, "compacta".into()).unwrap();
    s.turns(id, 2).await;
    // Sem medida, o turno não tem linha, e nada é perguntado à CLI.
    s.mgr.send_message(id, "oi".into()).unwrap();
    s.turns(id, 3).await;
    // Cancelado depois de medir.
    s.mgr.send_message(id, "contexto espera".into()).unwrap();
    until(&s.mgr, id, |t| t.turns == 4 && t.status == TaskStatus::Running).await;
    s.says_times(id, "trabalhando", 4).await;
    s.mgr.cancel(id).unwrap();
    assert_eq!(s.settled(id).await.status, TaskStatus::Cancelled);
    // Com falha depois de medir.
    s.mgr.send_message(id, "contexto sem-cota".into()).unwrap();
    assert_eq!(s.turns(id, 5).await.status, TaskStatus::Failed);

    // A composição entra na linha depois do fim do turno.
    wait(|| s.context(id).iter().all(|t| t.context.groups.is_some())).await;
    let rows = s.context(id);
    let seen: Vec<_> = rows.iter().map(|t| (t.context.turn, t.context.start, t.context.peak, t.context.end, t.context.measures, t.break_reason)).collect();
    use av_core::turn_context::{ContextBreak, ContextPart};
    assert_eq!(seen, [
        (1, Some(1000), Some(1000), Some(1000), Some(1), Some(ContextBreak::First)),
        (2, Some(500), Some(950), Some(90), Some(3), Some(ContextBreak::Compacted)),
        (4, Some(1000), Some(1000), Some(1000), Some(1), Some(ContextBreak::Gap)),
        (5, Some(1000), Some(1000), Some(1000), Some(1), None),
    ]);
    for row in &rows {
        let groups = row.context.groups.as_ref().unwrap();
        assert_eq!(groups.iter().map(|g| (g.kind, g.tokens)).collect::<Vec<_>>(), [(ContextPart::Messages, 90)]);
        assert_eq!(row.context.session_id.as_deref(), Some("sessao-viva"));
    }
    assert_eq!(s.lines("composicoes").len(), 4);
    let log = serde_json::to_string(&s.events(id)).unwrap();
    assert!(!log.contains("Free space"), "a resposta não entra na conversa");
}

/// Numa máquina lenta a resposta demora: o turno não a espera, e ela ainda entra na linha dele.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_composicao_que_demora_ainda_entra_na_linha_do_turno() {
    let s = Live::new(limits(4));
    s.mark("composicao-lenta");
    std::fs::write(s.dir.path().join("composicao"), r#"{"categories":[{"id":"messages","name":"Messages","tokens":90,"kind":"used"}]}"#).unwrap();
    let id = s.submit("contexto");
    s.settled(id).await;
    wait(|| s.context(id).first().is_some_and(|t| t.context.groups.is_some())).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cli_que_nao_diz_a_composicao_nao_segura_nem_falha_o_turno() {
    let s = Live::new(limits(4));
    std::fs::write(s.dir.path().join("composicao-muda"), "").unwrap();
    let id = s.submit("contexto");
    let started = std::time::Instant::now();
    assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(s.context(id)[0].context.groups, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_enquanto_a_cli_diz_a_composicao_vale_e_a_fila_espera() {
    let s = Live::new(limits(4));
    s.mark("composicao-muda");
    let id = s.submit("contexto espera");
    s.says(id, "trabalhando").await;
    s.mgr.queue_message(id, "etapas".into(), Vec::new()).unwrap();
    s.mgr.queue_message(id, "etapas de novo".into(), Vec::new()).unwrap();
    s.mark("go");
    wait(|| s.lines("composicoes").len() == 1).await;
    // O turno já acabou: o pedido aceito pega o fim dele ou o turno que a fila abriu, e nunca se perde.
    wait(|| s.mgr.cancel(id).is_ok()).await;
    let turns = s.settled(id).await.turns;
    tokio::time::sleep(Duration::from_millis(800)).await;
    let task = s.mgr.get_task(id).unwrap();
    assert_eq!((task.status, task.turns), (TaskStatus::Cancelled, turns), "a fila espera o usuário");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn desligar_enquanto_a_cli_diz_a_composicao_nao_interrompe_o_turno_que_acabou() {
    let s = Live::new(limits(4));
    s.mark("composicao-muda");
    let id = s.submit("contexto");
    wait(|| s.lines("composicoes").len() == 1).await;
    let started = std::time::Instant::now();
    s.mgr.shutdown().await;
    assert!(started.elapsed() < Duration::from_secs(3));
    wait(|| !s.context(id).is_empty()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    // O que a próxima subida acharia no banco.
    let task = s.mgr.get_task(id).unwrap();
    assert_eq!((task.status, task.failure), (TaskStatus::Completed, None));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn esperando_so_o_comando_do_script_o_agent_esta_livre() {
    let s = Live::new(limits(4));
    with_account(&s);
    let dir = s.dir.path().join("claude-home/projects/-cwd");
    std::fs::create_dir_all(&dir).unwrap();
    // O histórico que a CLI grava: `calls` `Poll`s, todas respondidas menos a última quando `open`.
    let history = |calls: usize, open: bool| {
        let rows: String = (1..=calls)
            .map(|n| {
                let call = format!("{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"tool_use\",\"id\":\"poll-{n}\",\"name\":\"Poll\",\"input\":{{}}}}]}}}}\n");
                let answer = format!("{{\"type\":\"user\",\"message\":{{\"content\":[{{\"type\":\"tool_result\",\"tool_use_id\":\"poll-{n}\"}}]}}}}\n");
                if open && n == calls { call } else { call + &answer }
            })
            .collect();
        std::fs::write(dir.join("sessao-viva.jsonl"), rows).unwrap();
    };
    let waiting = |id| s.mgr.get_task(id).unwrap().waiting;

    // Com a espera respondida, o agent ainda trabalha, mesmo com o comando rodando há mais de 3 segundos.
    history(1, false);
    let id = s.submit("aguarda");
    wait(|| s.events(id).iter().any(|e| matches!(e, EventKind::ToolCall { script: Some(_), .. }))).await;
    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert_eq!(waiting(id), None);

    history(2, true);
    let task = until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    assert_eq!(task.status, TaskStatus::Running);

    // Ele voltou a falar: o estado sai na hora, e volta quando ele espera de novo.
    history(2, false);
    s.mark("pensa");
    s.says(id, "pensei").await;
    until(&s.mgr, id, |t| t.waiting.is_none()).await;
    history(3, true);
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;

    s.mark("go");
    let task = s.settled(id).await;
    assert_eq!((task.status, task.waiting), (TaskStatus::Completed, None));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn segundo_plano_assenta_uma_vez_e_entrega_uma_vez_ao_pai() {
    let s = Live::new(limits(4));
    let parent = s.submit("espera");
    s.says(parent, "trabalhando").await;
    let child = s.mgr.delegate(parent, scene::delegation("segundo-plano")).unwrap().id;
    // O turno da CLI acabou com o comando vivo: a tarefa segue rodando, esperando o segundo plano.
    let waiting = until(&s.mgr, child, |t| t.waiting == Some(WaitReason::Background)).await;
    assert_eq!(waiting.status, TaskStatus::Running);
    assert!(s.mgr.deliveries(parent).unwrap().iter().all(|d| d.state != av_core::DeliveryState::Ready));
    s.mark("bg-done");
    let done = s.settled(child).await;
    assert_eq!((done.status, done.turns, done.waiting), (TaskStatus::Completed, 1, None));
    assert_eq!(done.summary.as_deref(), Some("segundo plano visto"));
    let events = s.events(child);
    let settled = events.iter().filter(|e| matches!(e, EventKind::Status { status, .. } if status.is_settled())).count();
    assert_eq!(settled, 1, "{events:?}");
    assert!(events.iter().any(|e| matches!(e, EventKind::CliTurn { summary: Some(s) } if s == "o servidor terminou")));
    assert_eq!(s.mgr.deliveries(parent).unwrap().len(), 1, "uma entrega ao pai");
    s.mark("go");
    s.settled(parent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_falha_da_resposta_aparece_antes_de_o_segundo_plano_acabar() {
    let s = Live::new(limits(4));
    let id = s.submit("segundo-plano sem-cota");
    let waiting = until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    assert_eq!((waiting.status, waiting.failure), (TaskStatus::Running, Some(av_core::model::FailureKind::RateLimit)));
    // O turno que a CLI abre com o fim do comando deu certo: a falha de antes não fica.
    s.mark("bg-done");
    let done = s.settled(id).await;
    assert_eq!((done.status, done.failure), (TaskStatus::Completed, None));

    let s = Live::new(limits(4));
    let id = s.submit("segundo-plano sem-cota");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    s.mgr.stop_background(id, "bg1").await.unwrap();
    let done = s.settled(id).await;
    assert_eq!((done.status, done.failure), (TaskStatus::Failed, Some(av_core::model::FailureKind::RateLimit)));
}

/// Parada no limite, com a renovação daqui a uma hora e o comando do segundo plano ainda rodando.
async fn held_by_limit(option: bool) -> (Live, Uuid) {
    let s = Live::new(limits(4));
    s.mgr.set_agent_helpers(av_core::manager::AgentHelpersPatch { resume_on_limit: Some(option), ..Default::default() }).unwrap();
    std::fs::write(s.dir.path().join("limite"), (chrono::Utc::now() + chrono::Duration::hours(1)).timestamp().to_string()).unwrap();
    let id = s.submit("segundo-plano sem-cota");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background) && (!option || t.limit_resume.is_some())).await;
    (s, id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_limite_renova_com_o_segundo_plano_rodando_e_a_conversa_continua_sem_parar_o_comando() {
    let (s, id) = held_by_limit(true).await;
    let at = s.mgr.get_task(id).unwrap().limit_resume.unwrap().at;
    assert_eq!(s.mgr.resume_limited(at - chrono::Duration::seconds(1)), 0);
    assert_eq!(s.mgr.resume_limited(at), 1);
    let back = until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background) && t.failure.is_none()).await;
    assert_eq!((back.status, back.limit_resume, back.queue.len(), back.marks.limit_resumes), (TaskStatus::Running, None, 0, 1));
    assert_eq!(s.user_messages(id).last().map(String::as_str), Some(av_core::manager::LIMIT_MESSAGE));
    assert_eq!(s.mgr.resume_limited(at), 0);
    s.mark("bg-done");
    assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
    assert_eq!(s.opens(), (1, 0), "o mesmo processo, com o comando de pé");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_volta_marcada_com_o_segundo_plano_sobrevive_ao_fim_dele_e_o_cancelamento_tambem() {
    let (s, id) = held_by_limit(true).await;
    let planned = s.mgr.get_task(id).unwrap().limit_resume;
    s.mgr.stop_background(id, "bg1").await.unwrap();
    let failed = s.settled(id).await;
    assert_eq!((failed.status, &failed.limit_resume), (TaskStatus::Failed, &planned));
    // O comando acabou depois da renovação: a volta sai na primeira conferência.
    assert_eq!(s.mgr.resume_limited(planned.unwrap().at + chrono::Duration::hours(3)), 1);
    assert_eq!(s.turns(id, 2).await.status, TaskStatus::Completed);

    let (s, id) = held_by_limit(true).await;
    assert!(s.mgr.cancel_limit_resume(id).unwrap().limit_resume.is_none());
    s.mgr.stop_background(id, "bg1").await.unwrap();
    assert_eq!(s.settled(id).await.limit_resume, None, "cancelada, não é marcada de novo");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_conversa_pede_a_volta_com_a_opcao_desligada() {
    let (s, id) = held_by_limit(false).await;
    assert!(s.mgr.get_task(id).unwrap().limit_resume.is_none());
    let asked = s.mgr.ask_limit_resume(id).unwrap().limit_resume.unwrap();
    assert!(asked.asked);
    // Desligar a opção geral não mexe no que foi pedido.
    s.mgr.set_agent_helpers(av_core::manager::AgentHelpersPatch { resume_on_limit: Some(true), ..Default::default() }).unwrap();
    s.mgr.set_agent_helpers(av_core::manager::AgentHelpersPatch { resume_on_limit: Some(false), ..Default::default() }).unwrap();
    s.mgr.stop_background(id, "bg1").await.unwrap();
    assert_eq!(s.settled(id).await.limit_resume.as_ref(), Some(&asked));
    assert_eq!(s.mgr.resume_limited(asked.at), 1);
    let done = s.turns(id, 2).await;
    assert_eq!((done.status, done.limit_resume), (TaskStatus::Completed, None));
    assert!(matches!(s.mgr.ask_limit_resume(id), Err(av_core::ManagerError::Conflict(_))), "só uma parada no limite");
}

/// O comando acaba sozinho, a CLI abre um turno para comentar, e ele também para no limite: vale o que o usuário escolheu na pausa.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_que_o_usuario_escolheu_na_pausa_vale_se_o_turno_da_cli_para_no_limite_de_novo() {
    let fails_again = |s: &Live| {
        s.mark("volta-falha");
        s.mark("bg-done");
    };
    // Pediu a volta, com a opção geral desligada.
    let (s, id) = held_by_limit(false).await;
    let asked = s.mgr.ask_limit_resume(id).unwrap().limit_resume.unwrap();
    fails_again(&s);
    let failed = s.settled(id).await;
    assert_eq!((failed.status, failed.limit_resume.as_ref()), (TaskStatus::Failed, Some(&asked)));
    assert_eq!(s.mgr.resume_limited(asked.at), 1);
    s.turns(id, 2).await;

    // Cancelou a volta, com a opção ligada.
    let (s, id) = held_by_limit(true).await;
    s.mgr.cancel_limit_resume(id).unwrap();
    fails_again(&s);
    let failed = s.settled(id).await;
    assert_eq!((failed.status, failed.limit_resume), (TaskStatus::Failed, None));

    // Continuou com outro agent: a conversa antiga não volta para a mesma pasta.
    let (s, id) = held_by_limit(true).await;
    s.mgr.cancel_session_resume(AgentKind::ClaudeCode, "sessao-viva");
    fails_again(&s);
    assert_eq!(s.settled(id).await.limit_resume, None);

    // Não mexeu em nada: a volta é marcada como sempre.
    let (s, id) = held_by_limit(true).await;
    fails_again(&s);
    assert!(s.settled(id).await.limit_resume.is_some_and(|resume| !resume.asked));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sessao_aberta_com_segundo_plano_nao_e_retomada_em_outra_tarefa() {
    let (s, id) = held_by_limit(true).await;
    assert!(matches!(s.mgr.continue_session(s.spec("continue"), "sessao-viva".into()), Err(av_core::ManagerError::Conflict(_))));
    s.mgr.cancel_session_resume(AgentKind::ClaudeCode, "sessao-viva");
    assert!(s.mgr.get_task(id).unwrap().limit_resume.is_none(), "foi para outro agent: não volta sozinha");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn prazo_do_segundo_plano_encerra_o_comando_e_assenta() {
    let s = Live::new(Limits { live_background_secs: 1, ..limits(4) });
    let id = s.submit("segundo-plano");
    let task = s.settled(id).await;
    assert_eq!((task.status, task.waiting), (TaskStatus::Completed, None));
    assert!(s.lines("controls").contains(&"stop_task".to_string()));
    let notice = s.events(id).into_iter().find_map(|e| match e {
        EventKind::Notice { text } => Some(text),
        _ => None,
    });
    assert!(notice.as_deref().is_some_and(|t| t.contains("servidor")), "{notice:?}");
    // A lista do segundo plano vai ao log a cada mudança (ADR 0032): o comando entrou e saiu.
    let lists: Vec<Vec<String>> = s
        .events(id)
        .into_iter()
        .filter_map(|e| match e {
            EventKind::BackgroundTasks { tasks } => Some(tasks.into_iter().map(|t| t.description.unwrap_or_default()).collect()),
            _ => None,
        })
        .collect();
    assert_eq!(lists, [vec!["servidor".to_string()], Vec::new()]);
    // O processo continua, e a mensagem seguinte vai nele.
    s.mgr.send_message(id, "oi".into()).unwrap();
    s.turns(id, 2).await;
    assert_eq!(s.opens(), (1, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parar_um_comando_do_segundo_plano_pelo_app_assenta_a_tarefa() {
    let s = Live::new(limits(4));
    let id = s.submit("segundo-plano");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    let seen = s.mgr.background_command(id, "bg1").unwrap();
    assert_eq!((seen.command.as_deref(), seen.output.as_deref(), seen.cut), (Some("npm run dev"), Some("pronto na porta 3000\n"), false));
    s.mgr.stop_background(id, "bg1").await.unwrap();
    assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
    assert!(s.lines("controls").contains(&"stop_task".to_string()));
    assert!(matches!(s.mgr.stop_background(id, " ").await, Err(av_core::ManagerError::Invalid(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_esperando_o_segundo_plano_para_o_comando_e_assenta() {
    let s = Live::new(limits(4));
    let id = s.submit("segundo-plano");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    s.mgr.cancel(id).unwrap();
    assert_eq!(s.settled(id).await.status, TaskStatus::Cancelled);
    // Sem turno da CLI aberto, não há o que interromper: só o `stop_task`, que não precisa de resposta.
    wait(|| s.lines("controls").contains(&"stop_task".to_string())).await;
    assert!(!s.lines("controls").contains(&"interrupt".to_string()), "{:?}", s.lines("controls"));
    // O comando parado não abre turno.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(s.mgr.get_task(id).unwrap().turns, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fila_vai_pelo_stdin_sem_reabrir_o_processo() {
    let s = Live::new(limits(4));
    // No fim do turno.
    let id = s.submit("espera");
    s.says(id, "trabalhando").await;
    s.mgr.queue_message(id, "segunda".into(), Vec::new()).unwrap();
    s.mark("go");
    assert_eq!(s.turns(id, 2).await.status, TaskStatus::Completed);
    // Depois de um `result`, com o segundo plano vivo: vai no mesmo turno da tarefa.
    s.mgr.send_message(id, "segundo-plano".into()).unwrap();
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    s.mgr.queue_message(id, "durante".into(), Vec::new()).unwrap();
    wait(|| s.lines("messages").iter().any(|m| m.contains("durante"))).await;
    // A CLI lê a mensagem um instante antes de ela sair da fila.
    let task = until(&s.mgr, id, |t| t.queue.is_empty()).await;
    assert_eq!(task.status, TaskStatus::Running);
    s.mark("bg-done");
    let task = s.turns(id, 3).await;
    assert_eq!(task.status, TaskStatus::Completed);
    assert_eq!(s.opens(), (1, 0));
    let messages = s.lines("messages");
    assert_eq!(messages.len(), 4, "{messages:?}");
    assert!(messages[1].contains("segunda") && messages[3].contains("durante"));
}

/// O caso do relato: a conversa começou sem anexo, e a imagem chega com um comando em segundo plano.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn imagem_e_esforco_vao_com_o_comando_em_segundo_plano_sem_reabrir() {
    let s = Live::new(limits(4));
    let id = s.submit("segundo-plano");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    let png = [&[0x89u8, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..], &[0; 16]].concat();
    let image = s.mgr.save_attachment(id, Some("tela.png"), "image/png", &png).unwrap();
    s.mgr.queue_message_with(id, "olha a imagem".into(), vec![image], Some("high".into())).unwrap();
    wait(|| s.lines("messages").iter().any(|m| m.contains("olha a imagem"))).await;
    let task = until(&s.mgr, id, |t| t.queue.is_empty() && t.spec.effort.is_some()).await;
    assert_eq!((task.status, task.spec.effort.as_deref()), (TaskStatus::Running, Some("high")));
    assert!(s.lines("controls-full").iter().any(|c| c.contains("apply_flag_settings") && c.contains(r#""effortLevel":"high""#)));
    s.mark("bg-done");
    assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
    // A mudança fica no log, antes da mensagem.
    let events = s.events(id);
    let changed = events.iter().position(|e| matches!(e, EventKind::SettingsChanged { .. })).unwrap();
    let sent = events.iter().position(|e| matches!(e, EventKind::UserMessage { text, .. } if text == "olha a imagem")).unwrap();
    assert!(changed < sent);
    // O turno seguinte já encontra o esforço no processo: não pede de novo nem reabre.
    s.mgr.send_message(id, "oi".into()).unwrap();
    s.turns(id, 2).await;
    assert_eq!(s.opens(), (1, 0));
    assert_eq!(s.lines("controls").iter().filter(|c| *c == "apply_flag_settings").count(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mensagem_que_pede_outro_processo_diz_que_sai_no_fim_do_turno() {
    let s = Live::new(limits(4));
    let mut spec = s.spec("segundo-plano");
    spec.effort = Some("low".into());
    let id = s.mgr.submit(spec).unwrap().id;
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    // Voltar ao padrão não tem controle: só outro processo.
    s.mgr.queue_message_with(id, "no padrão".into(), Vec::new(), Some(String::new())).unwrap();
    until(&s.mgr, id, |t| t.queue.first().is_some_and(|q| q.at_turn_end)).await;
    s.mark("bg-done");
    let task = s.turns(id, 2).await;
    assert_eq!((task.status, task.spec.effort), (TaskStatus::Completed, None));
    assert_eq!(s.opens(), (2, 0));
    assert!(s.mgr.queue_message_with(id, "x".into(), Vec::new(), Some("muito alto!".into())).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_comando_que_segura_o_agent_vai_para_o_segundo_plano() {
    let s = Live::new(limits(4));
    let id = s.submit("preso");
    s.says(id, "trabalhando").await;
    // Pedido antes de a CLI registrar o comando: espera, em vez de se perder.
    s.mgr.move_to_background(id).await.unwrap();
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    assert_eq!(s.lines("controls").iter().filter(|c| *c == "background_tasks").count(), 1);
    // Nada mais segura o agent.
    assert!(matches!(s.mgr.move_to_background(id).await, Err(av_core::ManagerError::Invalid(_))));
    s.mgr.cancel(id).unwrap();
    s.settled(id).await;
    assert!(matches!(s.mgr.move_to_background(id).await, Err(av_core::ManagerError::NotRunning(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn enviar_agora_entra_no_turno_em_andamento_e_a_fila_segue_depois() {
    let s = Live::new(limits(4));
    let id = s.submit("espera");
    s.says(id, "trabalhando").await;
    s.mgr.queue_message(id, "primeira".into(), Vec::new()).unwrap();
    let item = s.mgr.queue_message(id, "agora".into(), Vec::new()).unwrap().queue[1].id;
    s.mgr.send_queued_now(id, item).unwrap();
    // Entra no turno em andamento, sem esperar o `go`.
    s.says(id, "junto").await;
    assert!(s.lines("controls-full").iter().any(|c| c.contains(r#""send_now":true"#)), "{:?}", s.lines("controls-full"));
    // O turno acaba uma vez com as duas mensagens; a outra da fila sai depois, no turno seguinte.
    let task = s.turns(id, 2).await;
    assert_eq!(task.status, TaskStatus::Completed);
    assert!(task.queue.is_empty());
    let messages = s.lines("messages");
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert!(messages[1].contains("agora") && messages[2].contains("primeira"), "{messages:?}");
    assert_eq!(s.opens(), (1, 0));
    let users: Vec<String> = s.events(id).into_iter().filter_map(|e| match e {
        EventKind::UserMessage { text, .. } => Some(text),
        _ => None,
    }).collect();
    assert_eq!(users, ["espera", "agora", "primeira"]);
}

fn entering() -> av_core::MessageOptions {
    av_core::MessageOptions { enter_turn: true, ..Default::default() }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_mensagem_entra_sozinha_no_turno_sem_interromper_nada() {
    let s = Live::new(limits(4));
    let id = s.submit("etapas");
    s.says(id, "trabalhando").await;
    let task = s.mgr.queue_message_opts(id, "olha isto".into(), entering()).unwrap();
    assert!(!task.queue[0].at_turn_end);
    // Escrita na CLI, ela segue na fila até o modelo a ler.
    wait(|| s.lines("messages").len() == 2).await;
    assert_eq!(s.mgr.get_task(id).unwrap().queue.len(), 1);
    assert_eq!(s.user_messages(id), ["etapas"]);
    s.mark("etapa");
    let task = s.settled(id).await;
    assert_eq!((task.status, task.turns, task.queue.len()), (TaskStatus::Completed, 1, 0));
    assert_eq!(s.user_messages(id), ["etapas", "olha isto"]);
    assert_eq!(s.lines("messages").len(), 2);
    assert!(!s.lines("controls").iter().any(|c| c == "interrupt"), "{:?}", s.lines("controls"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_mensagem_do_central_sem_a_conversa_liberada_nao_entra_no_turno() {
    use av_core::machines::{Central, SecretPlace};
    use av_core::remote::{ActParams, CreateParams, ProjectGrant, RemoteAction, RemotePermission};
    let s = Live::new(limits(4));
    let central = Central {
        addr: "a:1".into(), fingerprint: "ab".into(), id: Uuid::new_v4(), name: "casa".into(), joined_at: chrono::Utc::now(), token: SecretPlace::File, stopped: None,
    };
    s.mgr.set_machine_central(Some(&central)).unwrap();
    let project = s.mgr.add_project(&s.spec("x").cwd, None).unwrap().id;
    let share = |permissions: &[RemotePermission]| {
        s.mgr.set_machine_grant(ProjectGrant { project_id: project, permissions: permissions.to_vec(), full: true }).unwrap().unwrap()
    };
    share(&[RemotePermission::Talk]);
    let spec = serde_json::from_value(serde_json::json!({ "project_id": project, "prompt": "etapas", "autonomy": "full", "agent": "claude_code" })).unwrap();
    let id = s.mgr.inbox_create(central.owner(), CreateParams { client_ref: Uuid::new_v4(), spec }).await.unwrap().task_id;
    s.says(id, "trabalhando").await;
    let action = RemoteAction::Message { text: "do central".into() };
    s.mgr.inbox_act(central.owner(), ActParams { task_id: id, action_id: Uuid::new_v4(), action }).await.unwrap();
    share(&[]);
    // A daqui não espera por ela.
    s.mgr.queue_message_opts(id, "olha isto".into(), entering()).unwrap();
    wait(|| s.lines("messages").len() == 2).await;
    s.mark("etapa");
    let task = s.settled(id).await;
    assert_eq!((task.turns, task.queue.len()), (1, 1));
    assert_eq!(s.user_messages(id), ["etapas", "olha isto"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_mensagem_no_meio_do_turno_so_tira_a_marca_do_usuario() {
    // (o turno é do usuário, a mensagem é do usuário) → o que vale antes de o modelo a ler e no fim.
    for (turn, message, left) in [(true, false, false), (false, true, false), (true, true, true)] {
        let s = Live::new(limits(4));
        let options = av_core::SubmitOptions { from_user: turn, ..Default::default() };
        let id = s.mgr.submit_with(s.spec("etapas"), options).unwrap().0.id;
        s.says(id, "trabalhando").await;
        assert_eq!(s.mgr.get_task(id).unwrap().asked_by_user, turn);
        s.mgr.queue_message_opts(id, "olha isto".into(), av_core::MessageOptions { from_user: message, ..entering() }).unwrap();
        wait(|| s.lines("messages").len() == 2).await;
        assert_eq!(s.mgr.get_task(id).unwrap().asked_by_user, left, "{turn} {message}: escrita, o modelo já pode ler");
        s.mark("etapa");
        let task = s.settled(id).await;
        assert_eq!((task.turns, task.asked_by_user), (1, left), "{turn} {message}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn depois_do_resultado_a_mensagem_do_usuario_abre_uma_resposta_dele() {
    let s = Live::new(limits(4));
    let id = s.submit("segundo-plano");
    wait(|| s.events(id).iter().any(|e| matches!(e, EventKind::Result { .. }))).await;
    // Com o comando vivo, o turno da tarefa segue aberto e a fila entra nele.
    for (n, from_user) in [(2, true), (3, false)] {
        s.mgr.queue_message_opts(id, "oi".into(), av_core::MessageOptions { from_user, ..Default::default() }).unwrap();
        wait(|| s.lines("messages").len() == n && s.mgr.get_task(id).unwrap().queue.is_empty()).await;
        wait(|| s.mgr.get_task(id).unwrap().asked_by_user == from_user).await;
        wait(|| s.events(id).iter().filter(|e| matches!(e, EventKind::Result { .. })).count() >= n).await;
    }
    assert_eq!(s.mgr.get_task(id).unwrap().turns, 1);
    s.mark("bg-done");
    s.settled(id).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_mensagem_que_cruza_com_o_fim_do_turno_abre_o_seguinte_uma_vez() {
    let s = Live::new(limits(4));
    let id = s.submit("espera");
    s.says(id, "trabalhando").await;
    s.mgr.queue_message_opts(id, "olha isto".into(), entering()).unwrap();
    wait(|| s.lines("messages").len() == 2).await;
    s.mark("go");
    let task = s.settled(id).await;
    assert_eq!((task.status, task.queue.len()), (TaskStatus::Completed, 0));
    assert_eq!(s.user_messages(id), ["espera", "olha isto"]);
    assert_eq!(s.lines("messages").len(), 2);
    let events = s.events(id);
    assert_eq!(events.iter().filter(|e| matches!(e, EventKind::Result { .. })).count(), 2);
    assert!(!events.iter().any(|e| matches!(e, EventKind::CliTurn { .. })), "{events:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parar_o_turno_guarda_na_fila_a_mensagem_que_o_agent_nao_leu() {
    let s = Live::new(limits(4));
    let id = s.submit("espera");
    s.says(id, "trabalhando").await;
    s.mgr.queue_message_opts(id, "olha isto".into(), entering()).unwrap();
    wait(|| s.lines("messages").len() == 2).await;
    s.mgr.cancel(id).unwrap();
    let task = s.settled(id).await;
    assert_eq!((task.status, task.queue.len()), (TaskStatus::Cancelled, 1));
    // A CLI a esquece antes de ser interrompida: sem isso, abriria um turno com ela.
    let controls: Vec<String> = s.lines("controls").into_iter().filter(|c| c == "interrupt" || c == "cancel_async_message").collect();
    assert_eq!(controls, ["cancel_async_message", "interrupt"]);
    assert_eq!(s.user_messages(id), ["espera"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tirar_da_fila_a_mensagem_ja_escrita_faz_a_cli_a_esquecer() {
    let s = Live::new(limits(4));
    let id = s.submit("etapas");
    s.says(id, "trabalhando").await;
    let item = s.mgr.queue_message_opts(id, "olha isto".into(), entering()).unwrap().queue[0].id;
    wait(|| s.lines("messages").len() == 2).await;
    s.mgr.unqueue_message(id, item).unwrap();
    wait(|| s.lines("controls").iter().any(|c| c == "cancel_async_message")).await;
    s.mark("etapa");
    assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
    assert_eq!(s.user_messages(id), ["etapas"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn enviar_agora_apressa_a_mensagem_que_ja_ia_entrar_sem_repetir() {
    let s = Live::new(limits(4));
    let id = s.submit("etapas");
    s.says(id, "trabalhando").await;
    let item = s.mgr.queue_message_opts(id, "olha isto".into(), entering()).unwrap().queue[0].id;
    wait(|| s.lines("messages").len() == 2).await;
    s.mgr.send_queued_now(id, item).unwrap();
    let task = s.settled(id).await;
    assert_eq!((task.status, task.turns), (TaskStatus::Completed, 1));
    assert_eq!((s.lines("messages").len(), s.user_messages(id).len()), (2, 2));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn enviar_agora_com_a_tarefa_parada_manda_na_hora_e_mover_muda_a_ordem() {
    let s = Live::new(limits(4));
    let id = s.submit("espera");
    s.says(id, "trabalhando").await;
    s.mgr.queue_message(id, "a".into(), Vec::new()).unwrap();
    s.mgr.queue_message(id, "b".into(), Vec::new()).unwrap();
    let task = s.mgr.queue_message(id, "c".into(), Vec::new()).unwrap();
    let c = task.queue[2].id;
    let task = s.mgr.move_queued(id, c, 0).unwrap();
    assert_eq!(task.queue.iter().map(|q| q.text.as_str()).collect::<Vec<_>>(), ["c", "a", "b"]);
    assert!(s.mgr.move_queued(id, Uuid::new_v4(), 0).is_err());
    // Cancelado o turno, a fila fica; "enviar agora" de uma do meio a manda assim mesmo.
    s.mgr.cancel(id).unwrap();
    s.settled(id).await;
    let b = s.mgr.get_task(id).unwrap().queue[2].id;
    s.mgr.send_queued_now(id, b).unwrap();
    // "b" vai primeiro; com o turno dela acabando bem, a fila volta a andar na ordem.
    let task = s.turns(id, 4).await;
    assert!(task.queue.is_empty());
    let users: Vec<String> = s.events(id).into_iter().filter_map(|e| match e {
        EventKind::UserMessage { text, .. } => Some(text),
        _ => None,
    }).collect();
    assert_eq!(users, ["espera", "b", "c", "a"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn turno_aberto_pela_cli_sem_turno_do_daemon_vira_turno_da_tarefa() {
    let s = Live::new(limits(4));
    let id = s.submit("tarde");
    assert_eq!(s.settled(id).await.turns, 1);
    s.mark("tarde-go");
    let task = s.turns(id, 2).await;
    assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("turno da CLI")));
    let events = s.events(id);
    assert!(events.iter().any(|e| matches!(e, EventKind::CliTurn { summary: Some(s) } if s == "o build acabou")), "{events:?}");
    assert_eq!(events.iter().filter(|e| matches!(e, EventKind::UserMessage { .. })).count(), 1);
    assert_eq!(s.opens(), (1, 0));
}

/// O projeto deixou de ser liberado para o central que pediu a tarefa (ADR 0126): a CLI que volta a trabalhar sozinha é encerrada.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_turno_que_a_cli_abre_depois_da_revogacao_fecha_o_processo() {
    use av_core::remote::{CreateParams, ProjectGrant};
    let s = Live::new(limits(4));
    let central = Uuid::new_v4();
    let joined = serde_json::json!({ "addr": "a:1", "fingerprint": "ab", "id": central, "name": "casa", "joined_at": "2027-01-01T10:00:00Z", "token": "file", "stopped": null });
    let joined: av_core::machines::Central = serde_json::from_value(joined).unwrap();
    s.mgr.set_machine_central(Some(&joined)).unwrap();
    let project_id = s.mgr.add_project(s.dir.path().join("cwd").to_str().unwrap(), None).unwrap().id;
    s.mgr.set_machine_grant(ProjectGrant { project_id, permissions: Vec::new(), full: false }).unwrap();
    let spec = serde_json::from_value(serde_json::json!({ "project_id": project_id, "prompt": "tarde", "autonomy": "read_only" })).unwrap();
    let id = s.mgr.inbox_create(joined.owner(), CreateParams { client_ref: Uuid::new_v4(), spec }).await.unwrap().task_id;
    s.settled(id).await;
    assert_eq!(s.mgr.live_sessions(), 1);
    s.mgr.remove_machine_grant(project_id).unwrap();
    s.mark("tarde-espera");
    s.mark("tarde-go");
    wait(|| s.mgr.live_sessions() == 0).await;
    assert_eq!(s.mgr.get_task(id).unwrap().turns, 1, "nenhum turno novo");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fecha_por_ociosidade_e_reabre_com_resume() {
    let s = Live::new(Limits { live_idle_secs: 1, ..limits(4) });
    let id = s.submit("oi");
    s.settled(id).await;
    wait(|| s.mgr.live_sessions() == 0).await;
    wait(|| s.lines("exits").len() == 1).await;
    assert!(s.lines("controls").contains(&"end_session".to_string()));
    s.mgr.send_message(id, "de novo".into()).unwrap();
    s.turns(id, 2).await;
    let opens = s.lines("opens");
    assert_eq!(opens.len(), 2);
    assert!(opens[1].contains("--resume sessao-viva"), "{}", opens[1]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mesclar_fecha_tambem_a_sessao_de_quem_revisou() {
    let s = Live::new(limits(4));
    let sig = git2::Signature::now("Teste", "teste@example.com").unwrap();
    let repo = git2::Repository::init(s.dir.path().join("cwd")).unwrap();
    let tree = repo.find_tree(repo.index().unwrap().write_tree().unwrap()).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
    let input = serde_json::from_value(serde_json::json!({
        "name": "Revisor da sessão viva", "agent": "claude_code", "autonomy": "full",
    }))
    .unwrap();
    let reviewer = s.mgr.create_preset(input).unwrap().id;
    let outside = s.submit("oi");
    s.settled(outside).await;
    let id = s.mgr.submit(TaskSpec { isolated: true, review_with: Some(reviewer), ..s.spec("espera") }).unwrap().id;
    wait(|| s.lines("messages").len() == 2).await;
    let worktree = s.mgr.get_task(id).unwrap().worktree.unwrap();
    std::fs::write(std::path::Path::new(&worktree.path).join("novo.txt"), "x").unwrap();
    s.mark("go");
    s.settled(id).await;
    wait(|| s.mgr.children(id).unwrap().first().is_some_and(|t| t.status.is_settled())).await;
    assert_eq!(s.mgr.live_sessions(), 3, "a de fora, a da tarefa e a do revisor");

    let merged = s.mgr.merge_worktree(id).await.unwrap().worktree.unwrap();
    assert!(!merged.cleanup_pending && !std::path::Path::new(&worktree.path).exists());
    let left: Vec<Uuid> = s.mgr.list_live_sessions().iter().map(|l| l.task_id).collect();
    assert_eq!(left, [outside], "só sobra quem não roda na worktree");
    assert_eq!(s.lines("exits").len(), 2, "o merge esperou os processos saírem");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn teto_fecha_o_ocioso_mais_antigo_e_com_todos_ocupados_roda_por_turno() {
    let s = Live::new(limits(1));
    let a = s.submit("oi");
    s.settled(a).await;
    let b = s.submit("oi");
    s.settled(b).await;
    assert_eq!(s.opens(), (2, 0));
    wait(|| s.lines("exits").len() == 1).await;
    assert_eq!(s.mgr.live_sessions(), 1);
    // `b` ocupa a única vaga: `a` roda no modo por turno. O "trabalhando" do primeiro turno de `b` já está no log:
    // espera o do segundo, senão `a` pode chegar antes de `b` ocupar o processo e despejá-lo, ocioso, com razão.
    s.mgr.send_message(b, "espera".into()).unwrap();
    s.says_times(b, "trabalhando", 2).await;
    s.mgr.send_message(a, "de novo".into()).unwrap();
    assert_eq!(s.turns(a, 2).await.status, TaskStatus::Completed);
    assert_eq!(s.opens(), (2, 1), "{:?}", s.lines("opens"));
    s.mark("go");
    s.turns(b, 2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn initialize_recusado_cai_no_modo_por_turno_e_avisa() {
    let s = Live::new(limits(4));
    s.mark("recusar");
    let id = s.submit("oi");
    let task = s.settled(id).await;
    assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("por turno")));
    assert_eq!(s.opens(), (1, 1));
    assert_eq!(s.mgr.live_sessions(), 0);
    let notice = s.events(id).into_iter().find_map(|e| match e {
        EventKind::Notice { text } => Some(text),
        _ => None,
    });
    assert!(notice.as_deref().is_some_and(|t| t.contains("recusado") && t.contains("modo por turno")), "{notice:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sem_sessoes_vivas_cada_turno_abre_um_processo() {
    let s = Live::new(limits(0));
    let id = s.submit("oi");
    s.settled(id).await;
    s.mgr.send_message(id, "de novo".into()).unwrap();
    s.turns(id, 2).await;
    assert_eq!(s.opens(), (0, 2));
    assert_eq!(s.mgr.live_sessions(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn abrir_o_terminal_fecha_o_processo_vivo() {
    let s = Live::new(limits(4));
    let id = s.submit("oi");
    s.settled(id).await;
    assert_eq!(s.mgr.live_sessions(), 1);
    let mgr = s.mgr.clone();
    let turn = tokio::task::spawn_blocking(move || mgr.begin_terminal_turn(id)).await.unwrap().unwrap();
    assert!(turn.is_some());
    // Fechado antes do PTY: o `end_session` chegou e o processo saiu.
    assert_eq!(s.mgr.live_sessions(), 0);
    assert_eq!(s.lines("exits").len(), 1);
    s.mgr.end_terminal_turn(id, Some(0), false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn token_do_mcp_vale_entre_turnos_e_cai_com_o_processo() {
    let s = Live::new(Limits { live_idle_secs: 2, ..limits(4) });
    s.mgr.enable_orchestration("http://127.0.0.1:7317/mcp/");
    let id = s.mgr.submit(TaskSpec { autonomy: Autonomy::Full, ..s.spec("oi") }).unwrap().id;
    s.settled(id).await;
    let token = std::fs::read_to_string(s.dir.path().join("token")).unwrap();
    assert_eq!(token.len(), 64, "{token}");
    assert!(s.mgr.task_token_matches(id, &token), "o processo segue vivo e o token dele vale");
    s.mgr.send_message(id, "de novo".into()).unwrap();
    s.turns(id, 2).await;
    assert!(s.mgr.task_token_matches(id, &token), "o segundo turno usa o token do processo");
    assert_eq!(s.opens(), (1, 0));
    wait(|| s.mgr.live_sessions() == 0).await;
    assert!(!s.mgr.task_token_matches(id, &token), "o token cai com o processo");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn trocar_a_autonomia_ou_tirar_o_esforco_reabre_com_resume() {
    let s = Live::new(limits(4));
    let id = s.submit("oi");
    s.settled(id).await;
    let only_read = av_core::MessageOptions { autonomy: Some(Autonomy::ReadOnly), ..Default::default() };
    s.mgr.send_message_with(id, "leia".into(), only_read).unwrap();
    s.turns(id, 2).await;
    let opens = s.lines("opens");
    assert!(opens[1].contains("--permission-mode plan") && opens[1].contains("--resume sessao-viva"), "{opens:?}");
    let effort = |level: &str| av_core::MessageOptions { effort: Some(level.into()), ..Default::default() };
    // Um nível vai por controle; voltar ao padrão, só num processo novo.
    s.mgr.send_message_with(id, "pense".into(), effort("high")).unwrap();
    s.turns(id, 3).await;
    assert_eq!(s.lines("opens").len(), 2);
    s.mgr.send_message_with(id, "menos".into(), effort("")).unwrap();
    s.turns(id, 4).await;
    let opens = s.lines("opens");
    assert_eq!(opens.len(), 3);
    assert!(!opens[2].contains("--effort") && opens[2].contains("--resume sessao-viva"), "{}", opens[2]);
    assert_eq!(s.lines("exits").len(), 2, "o processo anterior fechou antes do novo abrir");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn voltar_ao_modelo_da_abertura_manda_o_controle_de_novo() {
    let s = Live::new(limits(4));
    let id = s.mgr.submit(TaskSpec { model: Some("haiku".into()), ..s.spec("oi") }).unwrap().id;
    s.settled(id).await;
    let with = |model: &str| av_core::MessageOptions { model: Some(model.into()), ..Default::default() };
    s.mgr.send_message_with(id, "pense".into(), with("sonnet")).unwrap();
    s.turns(id, 2).await;
    // O processo abriu com o Haiku e está com o Sonnet: voltar ao Haiku é uma troca, e não "igual à abertura".
    s.mgr.send_message_with(id, "resuma".into(), with("haiku")).unwrap();
    s.turns(id, 3).await;
    let models: Vec<String> = s.lines("controls-full").iter()
        .filter_map(|l| l.split("\"model\":\"").nth(1).and_then(|m| m.split('"').next()).map(String::from))
        .collect();
    assert_eq!(models, ["sonnet", "haiku"]);
    assert_eq!(s.opens(), (1, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mensagem_que_entra_no_turno_aberto_pela_cli_assenta() {
    let s = Live::new(limits(4));
    let id = s.submit("segundo-plano");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    // A mensagem da fila cai no turno que a CLI abre quando o segundo plano acaba: um `result` atende as duas.
    s.mark("absorver");
    s.mgr.queue_message(id, "durante".into(), Vec::new()).unwrap();
    let task = s.settled(id).await;
    assert_eq!((task.status, task.turns, task.summary.as_deref()), (TaskStatus::Completed, 1, Some("absorvida")));
    assert_eq!(s.mgr.live_sessions(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_o_turno_aberto_pela_cli_interrompe() {
    let s = Live::new(limits(4));
    let id = s.submit("tarde");
    s.settled(id).await;
    s.mark("tarde-espera");
    s.mark("tarde-go");
    until(&s.mgr, id, |t| t.turns == 2 && t.status == TaskStatus::Running).await;
    s.mgr.cancel(id).unwrap();
    assert_eq!(s.settled(id).await.status, TaskStatus::Cancelled);
    assert!(s.lines("controls").contains(&"interrupt".to_string()), "{:?}", s.lines("controls"));
    wait(|| s.events(id).iter().any(|e| matches!(e, EventKind::Result { stop: Some(av_core::StopReason::Aborted), .. }))).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_enquanto_o_daemon_encerra_o_segundo_plano_cancela() {
    let s = Live::new(Limits { live_background_secs: 1, ..limits(4) });
    // O comando não para com o `stop_task`: o daemon espera a lista esvaziar até o prazo.
    s.mark("teimoso");
    let id = s.submit("segundo-plano");
    wait(|| s.events(id).iter().any(|e| matches!(e, EventKind::Notice { .. }))).await;
    s.mgr.cancel(id).unwrap();
    assert_eq!(s.settled(id).await.status, TaskStatus::Cancelled);
}

/// A tarefa num projeto pausado, com uma mensagem esperando o projeto voltar, enquanto a CLI abre um turno sozinha
/// (o `tarde`): o turno da tarefa está aberto, então o da CLI espera. Devolve o projeto.
async fn cli_turn_while_queued(s: &Live, id: Uuid) -> Uuid {
    let project = s.mgr.add_project(s.dir.path().join("cwd").to_str().unwrap(), None).unwrap();
    s.mgr.set_project_paused(project.id, true).unwrap();
    s.mgr.send_message(id, "segunda".into()).unwrap();
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Paused)).await;
    s.mark("tarde-go");
    wait(|| s.dir.path().join("tarde-feito").exists()).await;
    // O processo leu o turno da CLI.
    tokio::time::sleep(Duration::from_millis(300)).await;
    project.id
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn turno_da_cli_entregue_ao_turno_do_daemon_nao_toma_a_resposta_da_mensagem() {
    let s = Live::new(limits(4));
    let id = s.submit("tarde");
    s.settled(id).await;
    let project = cli_turn_while_queued(&s, id).await;
    s.mgr.set_project_paused(project, false).unwrap();
    let task = s.turns(id, 2).await;
    assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("feito")));
    let events = s.events(id);
    assert!(events.iter().any(|e| matches!(e, EventKind::CliTurn { summary: Some(s) } if s == "o build acabou")), "{events:?}");
    // Um assentamento por turno da tarefa: o turno da CLI não assentou à parte.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let settled = s.events(id).iter().filter(|e| matches!(e, EventKind::Status { status, .. } if status.is_settled())).count();
    assert_eq!((settled, s.mgr.get_task(id).unwrap().turns), (2, 2));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn turno_da_cli_abrindo_segura_o_processo_no_teto() {
    let s = Live::new(limits(1));
    let id = s.submit("tarde");
    s.settled(id).await;
    let project = cli_turn_while_queued(&s, id).await;
    // Outra tarefa, fora do projeto pausado, não tira o processo que está no meio de um turno da CLI.
    std::fs::create_dir(s.dir.path().join("outro")).unwrap();
    let other: TaskSpec = TaskSpec { cwd: s.dir.path().join("outro").display().to_string(), ..s.spec("oi") };
    let other = s.mgr.submit(other).unwrap().id;
    s.settled(other).await;
    assert_eq!(s.opens(), (1, 1), "a outra rodou no modo por turno");
    s.mgr.set_project_paused(project, false).unwrap();
    assert_eq!(s.turns(id, 2).await.summary.as_deref(), Some("feito"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn turno_da_cli_que_ninguem_le_vai_para_o_log_quando_o_processo_sai() {
    let s = Live::new(limits(4));
    let id = s.submit("tarde");
    s.settled(id).await;
    s.mark("tarde-sai");
    let project = cli_turn_while_queued(&s, id).await;
    wait(|| s.mgr.live_sessions() == 0).await;
    s.mgr.set_project_paused(project, false).unwrap();
    s.turns(id, 2).await;
    // A fala da CLI no turno que ela abriu entra no log, sem abrir turno, depois do turno da tarefa.
    wait(|| s.events(id).iter().any(|e| matches!(e, EventKind::Message { text } if text == "voltei sozinha"))).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn turno_da_cli_que_abre_depois_da_ociosidade_ainda_e_lido() {
    let s = Live::new(Limits { live_idle_secs: 1, ..limits(4) });
    let id = s.submit("tarde");
    s.settled(id).await;
    cli_turn_while_queued(&s, id).await;
    // Passa o prazo da ociosidade com o turno da CLI esperando; a mensagem desiste e o turno da CLI abre.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    s.mgr.cancel(id).unwrap();
    let task = s.turns(id, 3).await;
    assert_eq!((task.status, task.summary.as_deref()), (TaskStatus::Completed, Some("turno da CLI")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn continuar_a_sessao_de_uma_tarefa_fecha_o_processo_vivo_dela() {
    let s = Live::new(limits(4));
    let id = s.submit("oi");
    s.settled(id).await;
    let next = s.mgr.continue_session(s.spec("continue"), "sessao-viva".into()).unwrap();
    assert_eq!(s.lines("exits").len(), 1, "o processo da tarefa fechou antes da nova abrir");
    s.settled(next.id).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn turno_que_a_cli_abre_logo_depois_do_fim_nao_se_perde() {
    let s = Live::new(limits(4));
    let id = s.submit("rajada");
    let task = s.turns(id, 2).await;
    assert_eq!(task.summary.as_deref(), Some("turno da CLI"));
    assert!(s.events(id).iter().any(|e| matches!(e, EventKind::CliTurn { summary: Some(s) } if s == "o teste acabou")));
}

// ------------------------------------------------------------------------------------- pedidos abertos

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pedido_sem_resposta_no_prazo_e_negado() {
    let s = Live::new(Limits { permission_timeout_secs: 1, ..limits(4) });
    let id = s.submit("pergunta");
    let rid = s.asked(id).await;
    assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
    assert_eq!(s.decisions(id), [(rid.clone(), false, PermissionBy::Timeout)]);
    // A CLI recebe o motivo em texto; a decisão no log não leva `message`: o `by` diz, e o app traduz.
    assert!(s.answers(&rid)[0].contains("sem resposta do usuário"), "{:?}", s.answers(&rid));
    let message = s.events(id).into_iter().find_map(|e| match e {
        EventKind::PermissionDecision { message, .. } => Some(message),
        _ => None,
    });
    assert_eq!(message, Some(None));
    assert_eq!(s.mgr.answer_permission(id, &rid, allow()).await.unwrap_err().code(), "permission_not_open");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pedido_retirado_pela_cli_fica_sem_resposta() {
    let s = Live::new(limits(4));
    let id = s.submit("pergunta");
    let rid = s.asked(id).await;
    // Um hook do usuário respondeu antes: a CLI cancela o pedido e segue.
    s.mark("retirar");
    assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
    assert_eq!(s.decisions(id), [(rid.clone(), false, PermissionBy::Cancelled)]);
    assert!(s.answers(&rid).is_empty(), "o host não respondeu ao pedido cancelado");
    assert_eq!(s.mgr.answer_permission(id, &rid, allow()).await.unwrap_err().code(), "permission_not_open");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_com_pedido_aberto_interrompe_e_cancela_o_pedido() {
    let s = Live::new(limits(4));
    let id = s.submit("pergunta");
    let rid = s.asked(id).await;
    s.mgr.cancel(id).unwrap();
    let task = s.settled(id).await;
    assert_eq!((task.status, task.waiting), (TaskStatus::Cancelled, None));
    assert!(s.lines("controls").contains(&"interrupt".to_string()));
    assert_eq!(s.decisions(id), [(rid.clone(), false, PermissionBy::Cancelled)]);
    assert!(s.answers(&rid).is_empty());
    // O processo segue para a próxima mensagem.
    s.mgr.send_message(id, "oi".into()).unwrap();
    assert_eq!(s.turns(id, 2).await.status, TaskStatus::Completed);
    assert_eq!(s.opens(), (1, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn processo_que_cai_com_pedido_aberto_encerra_o_pedido() {
    let s = Live::new(limits(4));
    let id = s.submit("pergunta");
    let rid = s.asked(id).await;
    s.mark("cai");
    let task = s.settled(id).await;
    assert_eq!((task.status, task.waiting), (TaskStatus::Failed, None));
    assert_eq!(s.decisions(id), [(rid.clone(), false, PermissionBy::Shutdown)]);
    assert_eq!(s.mgr.answer_permission(id, &rid, allow()).await.unwrap_err().code(), "permission_not_open");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pedido_de_ferramenta_e_negado_na_hora() {
    let s = Live::new(limits(4));
    for autonomy in [Autonomy::ReadOnly, Autonomy::Full] {
        let id = s.mgr.submit(TaskSpec { autonomy, ..s.spec("pede") }).unwrap().id;
        assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
        let events = s.events(id);
        assert!(!events.iter().any(|e| matches!(e, EventKind::PermissionRequest { .. } | EventKind::PermissionDecision { .. })), "{events:?}");
        assert!(events.iter().any(|e| matches!(e, EventKind::ToolResult { output, is_error: true, .. } if output.contains("não aprova ferramentas"))));
    }
    // Os pedidos vão ao host pelas perguntas (ADR 0030), mas o resto continua negado na hora.
    assert!(s.lines("opens").iter().all(|o| o.contains("--permission-prompt-tool stdio")), "{:?}", s.lines("opens"));
    assert_eq!(s.lines("answers").len(), 2);
}

// --------------------------------------------------------------------------------- perguntas (ADR 0030)

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pergunta_espera_o_usuario_e_volta_com_as_respostas() {
    let s = Live::new(limits(4));
    let id = s.submit("pergunta");
    let rid = s.asked(id).await;
    let task = until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Permission)).await;
    assert_eq!((task.status, task.spec.autonomy), (TaskStatus::Running, Autonomy::Full));
    let answer = |pairs: &[(&str, &str)]| PermissionAnswer {
        answers: pairs.iter().map(|(q, a)| (q.to_string(), a.to_string())).collect(),
        ..allow()
    };
    // Sem resposta, com pergunta que não é do pedido ou com resposta vazia: recusado, e o pedido segue aberto.
    for wrong in [answer(&[]), answer(&[("Outra?", "Sim")]), answer(&[("Chá ou café?", "  ")])] {
        assert_eq!(s.mgr.answer_permission(id, &rid, wrong).await.unwrap_err().code(), "invalid");
    }
    let no = PermissionAnswer { allow: false, ..answer(&[("Chá ou café?", "Café")]) };
    assert_eq!(s.mgr.answer_permission(id, &rid, no).await.unwrap_err().code(), "invalid");
    s.mgr.answer_permission(id, &rid, answer(&[("Chá ou café?", " Café ")])).await.unwrap();
    assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
    // A CLI recebeu as perguntas de volta com as respostas; o log guarda a resposta limpa.
    let sent = &s.answers(&rid)[0];
    assert!(sent.contains(r#""answers":{"Chá ou café?":"Café"}"#) && sent.contains(r#""questions":"#), "{sent}");
    let answers = s.events(id).into_iter().find_map(|e| match e {
        EventKind::PermissionDecision { allow: true, by: PermissionBy::User, answers, .. } => Some(answers),
        _ => None,
    });
    assert_eq!(answers, Some([("Chá ou café?".to_owned(), "Café".to_owned())].into()));
    assert!(s.events(id).iter().any(|e| matches!(e, EventKind::ToolResult { output, .. } if output == "respondido: Chá ou café?:Café")));
}

/// O que se conta fora do app (o webhook): a pergunta enquanto ela espera, e mais nada depois da resposta.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pergunta_no_meio_do_turno_e_uma_espera_ate_a_resposta() {
    let s = Live::new(limits(4));
    let id = s.submit("pergunta");
    let rid = s.asked(id).await;
    let waits = s.mgr.user_waits(&s.mgr.get_task(id).unwrap()).unwrap();
    assert_eq!(waits.len(), 1, "{waits:?}");
    let open = &waits[0];
    assert_eq!((open.kind, open.id.as_deref(), open.text.as_deref(), open.tool.as_deref()), (av_core::TaskWaitKind::Question, Some(rid.as_str()), Some("Chá ou café?"), None));
    let told: Vec<_> = s.mgr.changes_with_waits(0, 100).unwrap().changes.into_iter().filter_map(|c| c.wait).collect();
    assert_eq!(told, [av_core::TaskWait { kind: av_core::TaskWaitKind::Question, id: rid.clone() }]);
    s.mgr.answer_permission(id, &rid, PermissionAnswer::default()).await.unwrap();
    // Quem grava a decisão é o turno, um instante depois de a resposta chegar à CLI.
    wait(|| !s.decisions(id).is_empty()).await;
    assert!(s.mgr.user_waits(&s.mgr.get_task(id).unwrap()).unwrap().is_empty());
    s.settled(id).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn fechar_a_pergunta_avisa_o_modelo_e_resposta_escrita_vai_como_dele() {
    let s = Live::new(limits(4));
    for (message, said) in [
        (None, "O usuário preferiu não responder a estas perguntas; siga pelo seu melhor julgamento ou pergunte na resposta."),
        (Some("nenhum dos dois, água"), "O usuário não escolheu entre as opções e respondeu: nenhum dos dois, água"),
    ] {
        let id = s.submit("pergunta");
        let rid = s.asked(id).await;
        let skip = PermissionAnswer { allow: false, message: message.map(String::from), ..Default::default() };
        s.mgr.answer_permission(id, &rid, skip).await.unwrap();
        s.settled(id).await;
        assert!(s.events(id).iter().any(|e| matches!(e, EventKind::ToolResult { output, is_error: true, .. } if output == said)), "{:?}", s.events(id));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sem_ninguem_para_responder_a_pergunta_e_negada_na_hora() {
    let s = Live::new(limits(4));
    // A subtarefa responde a quem delegou, pelo fim do turno (ADR 0026): o processo dela abre sem a flag.
    let parent = s.submit("espera");
    s.says(parent, "trabalhando").await;
    let child = s.mgr.delegate(parent, scene::delegation("pergunta")).unwrap();
    assert_eq!(s.settled(child.id).await.status, TaskStatus::Completed);
    let opens = s.lines("opens");
    assert!(opens[0].contains("--permission-prompt-tool stdio") && !opens[1].contains("--permission-prompt-tool"), "{opens:?}");
    let events = s.events(child.id);
    assert!(!events.iter().any(|e| matches!(e, EventKind::PermissionRequest { .. })), "{events:?}");
    assert!(events.iter().any(|e| matches!(e, EventKind::ToolResult { output, is_error: true, .. } if output.contains("não aprova ferramentas"))));
    s.mark("go");
    s.settled(parent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tempo_maximo_nao_corre_esperando_a_resposta() {
    let s = Live::new(limits(4));
    // O prazo corre antes do pedido (abrir a CLI, a primeira saída) e depois da resposta: sob carga, com a CLI
    // falsa no `sh`, isso passa de 1 s. Com 4 s de prazo e a espera maior que ele, só o relógio parado salva o turno.
    let id = s.mgr.submit(TaskSpec { timeout_secs: Some(4), ..s.spec("pergunta") }).unwrap().id;
    let rid = s.asked(id).await;
    tokio::time::sleep(Duration::from_millis(4500)).await;
    let task = s.mgr.get_task(id).unwrap();
    assert_eq!((task.status, task.waiting), (TaskStatus::Running, Some(WaitReason::Permission)));
    s.mgr.answer_permission(id, &rid, PermissionAnswer::default()).await.unwrap();
    assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
}

// ------------------------------------------------------------------------- fase 3: cache, modelo e aquecer

/// Uma conta do Claude Code (a pasta principal) para a tarefa sem conta; devolve o nome dela.
fn with_account(s: &Live) -> String {
    let home = s.dir.path().join("claude-home");
    std::fs::create_dir_all(&home).unwrap();
    s.mgr.set_session_homes(av_core::sessions::Homes { claude: vec![home], codex: s.dir.path().join("codex"), omp: s.dir.path().join("omp"), agy: s.dir.path().join("agy") });
    s.mgr.claude_accounts().accounts[0].name.clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mensagem_de_uma_conta_que_saiu_nao_prende_o_lugar_de_outra_sessao() {
    let s = Live::new(limits(1));
    let homes = ["claude-home", "claude-work"].map(|name| s.dir.path().join(name));
    homes.iter().for_each(|home| std::fs::create_dir_all(home).unwrap());
    s.mgr.set_session_homes(av_core::sessions::Homes { claude: homes.to_vec(), codex: s.dir.path().join("codex"), omp: s.dir.path().join("omp"), agy: s.dir.path().join("agy") });
    let account = s.mgr.claude_accounts().accounts[1].name.clone();
    let id = s.mgr.submit(TaskSpec { account: Some(account), ..s.spec("oi") }).unwrap().id;
    s.settled(id).await;
    assert!(s.mgr.close_idle_live_session(id).unwrap());
    s.mgr.set_claude_accounts(av_core::ClaudeAccountsSetting { automatic: false, folders: Vec::new() }).unwrap();
    s.mgr.send_message(id, "de novo".into()).unwrap();
    assert_eq!(s.turns(id, 2).await.status, TaskStatus::Failed);
    // A única vaga continua livre: a tarefa seguinte abre a sessão viva.
    let other = s.submit("oi");
    s.settled(other).await;
    assert_eq!(s.opens(), (2, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn prazo_do_cache_da_conta_vai_no_ambiente_e_trocar_reabre() {
    use av_core::CacheTtl::{FiveMinutes, OneHour};
    let s = Live::new(limits(4));
    let account = with_account(&s);
    // Sem escolha: o daemon não mexe, e o prazo em vigor é o padrão do CLI (5 min sem limites de plano registrados).
    let listed = s.mgr.claude_accounts().accounts[0].clone();
    assert_eq!((listed.cache_ttl, listed.cache_ttl_effective, listed.cache_ttl_default), (None, FiveMinutes, FiveMinutes));
    let listed = s.mgr.set_claude_cache_ttl(&account, Some(OneHour)).unwrap().accounts[0].clone();
    // O padrão do CLI continua o mesmo com a escolha: é o rótulo da opção de não mexer.
    assert_eq!((listed.cache_ttl, listed.cache_ttl_effective, listed.cache_ttl_default), (Some(OneHour), OneHour, FiveMinutes));
    assert!(s.mgr.set_claude_cache_ttl("nao-existe", Some(OneHour)).is_err());

    // A tarefa sem conta usa a da pasta principal.
    let id = s.submit("oi");
    s.settled(id).await;
    assert_eq!(s.lines("ttl"), ["1h"]);
    // Trocar o prazo muda o ambiente: o processo reabre com `--resume`.
    s.mgr.set_claude_cache_ttl(&account, Some(FiveMinutes)).unwrap();
    s.mgr.send_message(id, "de novo".into()).unwrap();
    s.turns(id, 2).await;
    assert_eq!(s.lines("ttl"), ["1h", "5m"]);
    assert_eq!(s.lines("exits").len(), 1, "o processo anterior fechou antes");
    // Sem mudança, o processo fica.
    s.mgr.send_message(id, "outra".into()).unwrap();
    s.turns(id, 3).await;
    assert_eq!(s.opens(), (2, 0));
    // De volta ao padrão: a variável sai, e reabre de novo.
    s.mgr.set_claude_cache_ttl(&account, None).unwrap();
    s.mgr.send_message(id, "padrão".into()).unwrap();
    s.turns(id, 4).await;
    assert_eq!(s.lines("ttl"), ["1h", "5m", "-"]);

    // No modo por turno também.
    let off = Live::new(limits(0));
    let account = with_account(&off);
    off.mgr.set_claude_cache_ttl(&account, Some(OneHour)).unwrap();
    let id = off.submit("oi");
    off.settled(id).await;
    assert_eq!((off.opens(), off.lines("ttl")), ((0, 1), vec!["1h".to_owned()]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn code_mode_nasce_com_a_sessao_e_a_opcao_nao_mexe_na_conversa_aberta() {
    for (enabled, recorded) in [(true, true), (false, false), (true, false)] {
        let s = Live::new(limits(4));
        with_account(&s);
        s.mgr.set_code_mode(enabled).unwrap();
        let id = s.submit("espera");
        s.says(id, "trabalhando").await;
        // O que a CLI grava ao abrir. No último caso ela recusou o modo pedido.
        let dir = s.dir.path().join("claude-home/projects/-cwd");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sessao-viva.jsonl"), format!("{{\"type\":\"repl-mode\",\"replMode\":{recorded},\"sessionId\":\"sessao-viva\"}}\n")).unwrap();

        // Mudar no meio do turno não o derruba, e a conversa segue no mesmo processo.
        s.mgr.set_code_mode(!enabled).unwrap();
        s.mark("go");
        assert_eq!(s.settled(id).await.status, TaskStatus::Completed);
        s.mgr.send_message(id, "de novo".into()).unwrap();
        assert_eq!(s.turns(id, 2).await.status, TaskStatus::Completed);
        assert_eq!(s.opens(), (1, 0), "opção {enabled}, sessão {recorded}");
        let on = r#"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"1""#;
        assert_eq!(s.lines("opens")[0].contains(on), enabled);

        // Reaberta, retoma no modo da sessão, não no da opção.
        s.mgr.set_compaction(AgentKind::ClaudeCode, Some(120_000)).unwrap();
        s.mgr.send_message(id, "outra vez".into()).unwrap();
        s.turns(id, 3).await;
        assert_eq!((s.opens(), s.lines("opens")[1].contains(on)), ((2, 0), recorded));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn limite_de_compactacao_vale_na_conversa_aberta_e_aparece_no_contexto() {
    use av_core::{AgentKind::ClaudeCode, CompactionLimit};
    let s = Live::new(limits(4));
    let account = with_account(&s);
    std::fs::write(s.dir.path().join("claude-home/settings.json"), r#"{"autoCompactWindow":150000}"#).unwrap();
    let limit = |id| s.mgr.get_task(id).unwrap().context.and_then(|c| c.limit);

    // Sem escolha, o da CLI: o daemon só o mostra.
    let claude = s.mgr.compaction_settings().remove(0);
    assert_eq!((claude.agent, claude.tokens, claude.inherited[0].tokens), (ClaudeCode, None, Some(150_000)));
    assert_eq!(claude.inherited[0].account.as_deref(), Some(account.as_str()));
    let id = s.submit("contexto");
    s.settled(id).await;
    assert_eq!(limit(id), Some(CompactionLimit { tokens: 150_000, inherited: true }));

    // A escolha vale para a conversa que já existe: o processo reabre.
    assert!(s.mgr.set_compaction(ClaudeCode, Some(99_999)).is_err());
    assert_eq!(s.mgr.set_compaction(ClaudeCode, Some(120_000)).unwrap()[0].tokens, Some(120_000));
    s.mgr.send_message(id, "contexto de novo".into()).unwrap();
    s.turns(id, 2).await;
    assert_eq!(s.opens(), (2, 0));
    assert_eq!(limit(id), Some(CompactionLimit { tokens: 120_000, inherited: false }));

    // De volta a herdar.
    assert_eq!(s.mgr.set_compaction(ClaudeCode, None).unwrap()[0].tokens, None);
    s.mgr.send_message(id, "contexto outra vez".into()).unwrap();
    s.turns(id, 3).await;
    assert_eq!((s.opens(), limit(id)), ((3, 0), Some(CompactionLimit { tokens: 150_000, inherited: true })));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn trocar_o_modelo_pela_mensagem_vai_por_controle() {
    let s = Live::new(limits(4));
    let id = s.submit("oi");
    s.settled(id).await;
    let model = |m: &str| av_core::MessageOptions { model: Some(m.into()), ..Default::default() };
    s.mgr.send_message_with(id, "agora com o haiku".into(), model("haiku")).unwrap();
    s.turns(id, 2).await;
    assert_eq!(s.opens(), (1, 0), "trocar o modelo não reabre");
    assert!(s.lines("controls-full").iter().any(|l| l.contains(r#""subtype":"set_model","model":"haiku""#)), "{:?}", s.lines("controls-full"));
    // De volta ao padrão da conta: o `set_model` sem modelo não foi conferido, então reabre sem `--model`.
    s.mgr.send_message_with(id, "padrão".into(), model("")).unwrap();
    s.turns(id, 3).await;
    let opens = s.lines("opens");
    assert_eq!(opens.len(), 2);
    assert!(!opens[1].contains("--model") && opens[1].contains("--resume sessao-viva"), "{}", opens[1]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn aquecer_abre_o_processo_sem_mensagem_e_o_turno_seguinte_o_usa() {
    use av_core::WarmOutcome::*;
    let s = Live::new(Limits { live_idle_secs: 3, ..limits(4) });
    let id = s.submit("oi");
    let before = s.settled(id).await;
    assert_eq!(s.mgr.warm_session(id).await.unwrap(), AlreadyOpen);
    wait(|| s.mgr.live_sessions() == 0).await;
    let events = s.events(id);
    assert_eq!(s.mgr.warm_session(id).await.unwrap(), Opened);
    // Um processo novo, retomando a sessão, sem mensagem nem mudança na tarefa.
    assert_eq!((s.mgr.live_sessions(), s.opens()), (1, (2, 0)));
    assert!(s.lines("opens")[1].contains("--resume sessao-viva"));
    assert_eq!(s.lines("messages").len(), 1);
    let after = s.mgr.get_task(id).unwrap();
    assert_eq!((after.status, after.turns, after.finished_at), (before.status, before.turns, before.finished_at));
    assert_eq!(s.events(id), events, "aquecer não grava evento");
    // A mensagem usa o processo aquecido.
    s.mgr.send_message(id, "de novo".into()).unwrap();
    assert_eq!(s.turns(id, 2).await.status, TaskStatus::Completed);
    assert_eq!(s.opens(), (2, 0));
    // E ele fecha pela ociosidade de sempre.
    wait(|| s.mgr.live_sessions() == 0).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn aquecer_nao_despeja_ninguem_nem_mexe_em_tarefa_ocupada() {
    use av_core::WarmOutcome::*;
    let s = Live::new(limits(1));
    let a = s.submit("oi");
    s.settled(a).await;
    // `b` tira `a` do teto e fica ocupada.
    let b = s.submit("espera");
    s.says(b, "trabalhando").await;
    assert_eq!(s.mgr.warm_session(b).await.unwrap(), Busy);
    assert_eq!(s.mgr.warm_session(a).await.unwrap(), NoSlot);
    s.mark("go");
    s.settled(b).await;
    // `b` ociosa ocupa a única vaga: aquecer `a` não a despeja.
    assert_eq!(s.mgr.warm_session(a).await.unwrap(), NoSlot);
    // Só o despejo de `a` pela abertura de `b` fechou processo; aquecer não abriu nem fechou nada.
    wait(|| s.lines("exits").len() == 1).await;
    assert_eq!((s.mgr.live_sessions(), s.opens()), (1, (2, 0)));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(s.lines("exits").len(), 1);
    // Sem sessão viva, nada a aquecer.
    let off = Live::new(limits(0));
    let id = off.submit("oi");
    off.settled(id).await;
    assert_eq!(off.mgr.warm_session(id).await.unwrap(), Unsupported);
}

/// Fumaça com o Claude Code de verdade (custo real, abaixo de US$ 0,10 com o Haiku): dois turnos no mesmo processo,
/// um `interrupt` e a mensagem seguinte. Fora da suíte: `cargo test -p av-core --test live fumaca -- --ignored
/// --nocapture`, com o `claude` no PATH (ou `AV_CLAUDE_BIN`) e logado. Roda numa pasta temporária, com `full`: no
/// `read_only` (`--permission-mode plan`) o Claude Code 2.1.334 responde com o Sonnet no lugar do Haiku.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "chama o Claude Code de verdade e gasta"]
async fn fumaca_com_o_claude_code_real() {
    let dir = tempfile::tempdir().unwrap();
    let bin = std::env::var_os("AV_CLAUDE_BIN").map(std::path::PathBuf::from).unwrap_or_else(|| "claude".into());
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin)]);
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, limits(1)).unwrap();
    let spec: TaskSpec = serde_json::from_value(serde_json::json!({
        "agent": "claude_code", "prompt": "Responda só com a palavra: um", "cwd": dir.path(),
        "autonomy": "full", "model": "haiku",
    }))
    .unwrap();
    let id = mgr.submit(spec).unwrap().id;
    let long = Duration::from_secs(120);
    let settled = |turns: u32| {
        let mgr = mgr.clone();
        async move {
            tokio::time::timeout(long, async {
                loop {
                    let task = mgr.get_task(id).unwrap();
                    if task.turns == turns && task.status.is_settled() {
                        return task;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .expect("o turno não acabou")
        }
    };
    let first = settled(1).await;
    println!("turno 1: {:?} {:?} US$ {:?}", first.status, first.summary, first.cost_usd);
    assert_eq!(mgr.live_sessions(), 1);
    mgr.send_message(id, "Agora responda só com a palavra: dois".into()).unwrap();
    let second = settled(2).await;
    println!("turno 2: {:?} {:?} US$ {:?}", second.status, second.summary, second.cost_usd);
    assert_eq!(mgr.live_sessions(), 1);
    mgr.send_message(id, "Escreva os números de 1 a 300 por extenso, um por linha, sem mais nada.".into()).unwrap();
    // Espera o modelo começar a escrever e interrompe.
    let mut bus = mgr.subscribe();
    tokio::time::timeout(long, async {
        loop {
            if let Ok(av_core::BusMessage::TaskPartial(p)) = bus.recv().await
                && p.task_id == id
                && p.text.len() > 40
            {
                return;
            }
        }
    })
    .await
    .expect("a resposta não começou");
    let asked = std::time::Instant::now();
    mgr.cancel(id).unwrap();
    let third = settled(3).await;
    println!("turno 3 (interrompido em {:?}): {:?} US$ {:?}", asked.elapsed(), third.status, third.cost_usd);
    assert_eq!(third.status, TaskStatus::Cancelled);
    assert_eq!(mgr.live_sessions(), 1, "o interrupt não fechou o processo");
    mgr.send_message(id, "Responda só com a palavra: quatro".into()).unwrap();
    let fourth = settled(4).await;
    println!("turno 4: {:?} {:?} US$ {:?}", fourth.status, fourth.summary, fourth.cost_usd);
    assert_eq!(mgr.live_sessions(), 1);
    for e in mgr.events(id, None).unwrap() {
        match e.kind {
            EventKind::Result { text, is_error, stop, cost_usd, by_model, .. } => {
                println!("  result: {text:?} erro={is_error} {stop:?} US$ {cost_usd:?}");
                for m in by_model {
                    println!("    {}: {:?} US$ {:?}", m.model, m.tokens, m.cost_usd);
                }
            }
            EventKind::Notice { text } => println!("  notice: {text}"),
            EventKind::Status { status, .. } => println!("  status: {status:?}"),
            EventKind::UserMessage { text, .. } => println!("  mensagem: {text}"),
            EventKind::Stderr { line } => println!("  stderr: {line}"),
            _ => {}
        }
    }
    // Com assinatura o gasto é zero: o que conta é o preço de lista que a CLI informa em cada `result`.
    let cost: f64 = mgr
        .events(id, None)
        .unwrap()
        .into_iter()
        .filter_map(|e| match e.kind {
            EventKind::Result { cost_usd, .. } => cost_usd,
            _ => None,
        })
        .sum();
    println!("preço de lista dos turnos: US$ {cost:.4} (gasto gravado: {:?}, equivalente em API: {:?})", fourth.cost_usd, fourth.api_equivalent_usd);
    assert!(cost < 0.30, "custou US$ {cost}");
    mgr.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn agy_reaproveita_processo_entre_turnos_e_mede_duracao_real() {
    let dir = tempfile::tempdir().unwrap();
    let ctl = dir.path().join("ctl");
    std::fs::create_dir_all(&ctl).unwrap();
    let script = format!(
        r#"ctl="{}"
[ "$1" = "agy-hub" ] || exit 1
printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> "$ctl/opens"
echo '{{"event":"init","conversation_id":"agy-live-1"}}'
echo '{{"event":"hub","hub":{{"type":"ready"}}}}'
n=0
while IFS= read -r line; do
  n=$((n + 1))
  printf '%s\n' "$line" >> "$ctl/messages"
  if [ "$n" -eq 1 ]; then
    echo '{{"event":"step_update","step_index":1,"step_update":{{"step_type":"planner_response","state":"DONE","planner_response":{{"response":"primeira resposta"}}}}}}'
    echo '{{"event":"result","result":{{"status":"SUCCESS","response":"primeira resposta","duration_seconds":4.2,"usage":{{"input_tokens":100,"output_tokens":10}}}}}}'
  else
    echo '{{"event":"step_update","step_index":2,"step_update":{{"step_type":"planner_response","state":"DONE","planner_response":{{"response":"segunda resposta"}}}}}}'
    echo '{{"event":"result","result":{{"status":"SUCCESS","response":"segunda resposta","duration_seconds":99.9,"usage":{{"input_tokens":150,"output_tokens":20,"cache_read_tokens":80}}}}}}'
  fi
done"#,
        av_fake_cli::sh_path(&ctl)
    );
    let cli = av_fake_cli::sh(&dir.path().join("agy"), &script);
    let mut bins = HashMap::new();
    bins.insert(AgentKind::Agy, cli.clone());
    let limits = Limits { live_sessions: 2, live_idle_secs: 60, ..Default::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, limits).unwrap();
    // A mesma CLI falsa faz a ponte (`av agy-hub`); chamada de outro jeito, ela falha.
    mgr.set_agy_bridge(cli);

    let spec: TaskSpec = serde_json::from_value(serde_json::json!({
        "agent": "agy", "prompt": "oi", "cwd": dir.path(), "autonomy": "full",
    })).unwrap();
    let id = mgr.submit(spec).unwrap().id;
    let first = until(&mgr, id, |t| t.status == TaskStatus::Completed && t.turns == 1).await;
    assert_eq!(first.session_id.as_deref(), Some("agy-live-1"));
    assert_eq!(mgr.live_sessions(), 1);

    mgr.send_message(id, "em nada".into()).unwrap();
    let second = until(&mgr, id, |t| t.status == TaskStatus::Completed && t.turns == 2).await;
    assert_eq!(second.summary.as_deref(), Some("segunda resposta"));
    assert_eq!(mgr.live_sessions(), 1);

    let opens = std::fs::read_to_string(ctl.join("opens")).unwrap();
    assert_eq!(opens.lines().count(), 1, "abriu mais de um processo agy: {opens}");

    let durations: Vec<u64> = mgr
        .events(id, None)
        .unwrap()
        .into_iter()
        .filter_map(|e| match e.kind {
            EventKind::Result { duration_ms, .. } => duration_ms,
            _ => None,
        })
        .collect();
    assert_eq!(durations.len(), 2);
    // O `duration_seconds: 99.9` acumulado da CLI foi descartado em favor do tempo real do turno.
    assert!(durations[1] < 5_000, "durou {:?} ms (não descartou duration_seconds acumulado)", durations[1]);

    mgr.shutdown().await;
}

/// O Antigravity só diz o caminho da imagem que leu: o daemon copia o arquivo na hora, e o de fora fica de fora.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn imagem_lida_pelo_agy_vira_anexo_da_tarefa() {
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("projeto");
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::write(cwd.join("tela.gif"), b"GIF89a dentro").unwrap();
    std::fs::write(root.path().join("fora.gif"), b"GIF89a fora").unwrap();
    let step = |index: u32, path: std::path::PathBuf| serde_json::json!({ "event": "step_update", "step_update": {
        "step_index": index, "step_type": "tool", "state": "DONE", "tool_name": "read_file",
        "tool_info": { "name": "read_file", "parameters": { "Path": path.display().to_string().replace('\\', "/") }, "output": null },
    } });
    let cwd = av_core::paths::canonicalize(&cwd).unwrap();
    let lines = root.path().join("linhas");
    std::fs::write(&lines, format!(
        "{}\n{}\n{}\n{}\n",
        r#"{"event":"init","conversation_id":"agy-imagem"}"#,
        step(1, cwd.join("tela.gif")),
        step(2, cwd.parent().unwrap().join("fora.gif")),
        r#"{"event":"result","result":{"status":"SUCCESS","response":"vi"}}"#,
    )).unwrap();
    let script = format!("[ \"$1\" = usage ] && exit 1\ncat > /dev/null\ncat \"{}\"", av_fake_cli::sh_path(&lines));
    let bins = HashMap::from([(AgentKind::Agy, av_fake_cli::sh(&root.path().join("agy"), &script))]);
    let mgr = Manager::with_binaries(Store::in_memory().unwrap(), bins).unwrap();
    mgr.set_attachments_dir(root.path().join("anexos"));

    let spec: TaskSpec = serde_json::from_value(serde_json::json!({ "agent": "agy", "prompt": "olhe", "cwd": cwd })).unwrap();
    let id = mgr.submit(spec).unwrap().id;
    until(&mgr, id, |t| t.status == TaskStatus::Completed).await;
    let images: Vec<Vec<_>> = mgr.events(id, None).unwrap().into_iter().filter_map(|e| match e.kind {
        EventKind::ToolResult { images, .. } => Some(images),
        _ => None,
    }).collect();
    assert_eq!(images.iter().map(Vec::len).collect::<Vec<_>>(), [1, 0], "{images:?}");
    assert_eq!(images[0][0].mime, "image/gif");
    // A cópia não depende mais do arquivo do agent.
    std::fs::remove_file(cwd.join("tela.gif")).unwrap();
    let (copy, _) = mgr.attachment_file(id, &images[0][0].name).unwrap();
    assert_eq!(std::fs::read(copy).unwrap(), b"GIF89a dentro");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn omp_reaproveita_processo_entre_turnos_no_modo_rpc() {
    let dir = tempfile::tempdir().unwrap();
    let ctl = dir.path().join("ctl");
    std::fs::create_dir_all(&ctl).unwrap();
    let script = format!(
        r#"ctl="{}"
[ "$1" = "usage" ] && exit 1
printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> "$ctl/opens"
echo '{{"type":"ready","protocolVersion":1}}'
n=0
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$ctl/messages"
  case "$line" in
    *'"type":"prompt"'*)
      n=$((n + 1))
      echo '{{"type":"response","command":"prompt","success":true}}'
      if [ "$n" -eq 1 ]; then
        echo '{{"type":"session","id":"omp-live-1"}}'
        echo '{{"type":"message_end","message":{{"role":"assistant","model":"fake","content":[{{"type":"text","text":"omp um"}}],"usage":{{"input":50,"output":5,"cacheRead":0,"cacheWrite":0,"cost":{{"total":0.01}}}}}}}}'
        echo '{{"type":"agent_end","messages":[{{"role":"assistant","stopReason":"stop"}}]}}'
        echo '{{"type":"prompt_result","status":"completed"}}'
      else
        echo '{{"type":"message_end","message":{{"role":"assistant","model":"fake","content":[{{"type":"text","text":"omp dois"}}],"usage":{{"input":60,"output":6,"cacheRead":40,"cacheWrite":0,"cost":{{"total":0.01}}}}}}}}'
        echo '{{"type":"agent_end","messages":[{{"role":"assistant","stopReason":"stop"}}]}}'
        echo '{{"type":"prompt_result","status":"completed"}}'
      fi
      ;;
  esac
done"#,
        av_fake_cli::sh_path(&ctl)
    );
    let cli = av_fake_cli::sh(&dir.path().join("omp"), &script);
    let mut bins = HashMap::new();
    bins.insert(AgentKind::Omp, cli);
    let limits = Limits { live_sessions: 2, live_idle_secs: 60, ..Default::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, limits).unwrap();

    let spec: TaskSpec = serde_json::from_value(serde_json::json!({
        "agent": "omp", "prompt": "um", "cwd": dir.path(), "autonomy": "full",
    })).unwrap();
    let id = mgr.submit(spec).unwrap().id;
    let first = until(&mgr, id, |t| t.status == TaskStatus::Completed && t.turns == 1).await;
    assert_eq!(first.session_id.as_deref(), Some("omp-live-1"));
    assert_eq!(mgr.live_sessions(), 1);

    mgr.send_message(id, "dois".into()).unwrap();
    let second = until(&mgr, id, |t| t.status == TaskStatus::Completed && t.turns == 2).await;
    assert_eq!(second.summary.as_deref(), Some("omp dois"));
    assert_eq!(mgr.live_sessions(), 1);

    let opens = std::fs::read_to_string(ctl.join("opens")).unwrap();
    assert_eq!(opens.lines().count(), 1, "abriu mais de um processo omp: {opens}");
    assert!(opens.contains("--mode rpc"), "não abriu em --mode rpc: {opens}");

    mgr.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_reaproveita_processo_entre_turnos_no_app_server() {
    let dir = tempfile::tempdir().unwrap();
    let ctl = dir.path().join("ctl");
    std::fs::create_dir_all(&ctl).unwrap();
    let script = format!(
        r#"ctl="{}"
[ "$1" = "usage" ] && exit 1
printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> "$ctl/opens"
n=0
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$ctl/messages"
  case "$line" in
    *'"method":"initialize"'*)
      echo '{{"id":"av-init","result":{{"userAgent":"fake","codexHome":"/tmp"}}}}'
      ;;
    *'"method":"thread/start"'*)
      echo '{{"id":"av-thread","result":{{"thread":{{"id":"codex-live-1"}},"model":"gpt-6.2-sol"}}}}'
      echo '{{"method":"thread/started","params":{{"thread":{{"id":"codex-live-1"}}}}}}'
      ;;
    *'"method":"turn/start"'*)
      n=$((n + 1))
      echo '{{"method":"turn/started","params":{{"threadId":"codex-live-1","turn":{{"id":"turn-'"$n"'"}}}}}}'
      echo '{{"method":"item/agentMessage/delta","params":{{"delta":"codex '"$n"'","itemId":"i1","threadId":"codex-live-1","turnId":"turn-'"$n"'"}}}}'
      echo '{{"method":"item/completed","params":{{"threadId":"codex-live-1","turnId":"turn-'"$n"'","completedAtMs":1000,"item":{{"type":"agentMessage","id":"i1","text":"codex '"$n"'"}}}}}}'
      echo '{{"method":"thread/tokenUsage/updated","params":{{"threadId":"codex-live-1","turnId":"turn-'"$n"'","tokenUsage":{{"modelContextWindow":200000,"last":{{"inputTokens":120,"outputTokens":15,"cachedInputTokens":90,"cacheWriteInputTokens":0,"reasoningOutputTokens":0,"totalTokens":135}}}}}}}}'
      echo '{{"method":"turn/completed","params":{{"threadId":"codex-live-1","turn":{{"id":"turn-'"$n"'","status":"completed","durationMs":320}}}}}}'
      ;;
  esac
done"#,
        av_fake_cli::sh_path(&ctl)
    );
    let cli = av_fake_cli::sh(&dir.path().join("codex"), &script);
    let mut bins = HashMap::new();
    bins.insert(AgentKind::Codex, cli);
    let limits = Limits { live_sessions: 2, live_idle_secs: 60, ..Default::default() };
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, limits).unwrap();

    let spec: TaskSpec = serde_json::from_value(serde_json::json!({
        "agent": "codex", "prompt": "um", "cwd": dir.path(), "autonomy": "full",
    })).unwrap();
    let id = mgr.submit(spec).unwrap().id;
    let first = until(&mgr, id, |t| t.status == TaskStatus::Completed && t.turns == 1).await;
    assert_eq!(first.session_id.as_deref(), Some("codex-live-1"));
    assert_eq!(mgr.live_sessions(), 1);

    mgr.send_message(id, "dois".into()).unwrap();
    let second = until(&mgr, id, |t| t.status == TaskStatus::Completed && t.turns == 2).await;
    assert_eq!(second.summary.as_deref(), Some("codex 2"));
    assert_eq!(mgr.live_sessions(), 1);

    let opens = std::fs::read_to_string(ctl.join("opens")).unwrap();
    assert_eq!(opens.lines().count(), 1, "abriu mais de um processo codex: {opens}");
    assert!(opens.contains("app-server"), "não abriu em app-server: {opens}");

    mgr.shutdown().await;
}

/// A CLI de verdade demora a abrir: `demora-init` segura a resposta do `initialize` até `init-go`.
fn slow_init(limits: Limits) -> Live {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("cwd")).unwrap();
    let cli = CLI.replace(
        "initialize)\n",
        "initialize)\n          echo $$ >> \"$ctl/abrindo\"\n          while [ -f \"$ctl/demora-init\" ] && [ ! -f \"$ctl/init-go\" ]; do pause 0.02; done\n",
    );
    let cli = av_fake_cli::sh(&dir.path().join("claude"), &scene::controlled(dir.path(), &cli));
    let bins = HashMap::from([(AgentKind::ClaudeCode, cli)]);
    let mgr = Manager::with_limits(Store::open(&dir.path().join("av.db")).unwrap(), bins, limits).unwrap();
    Live { dir, mgr }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_enquanto_a_sessao_abre_nao_manda_a_mensagem() {
    let s = slow_init(limits(1));
    s.mark("demora-init");
    let id = s.submit("oi");
    wait(|| s.lines("abrindo").len() == 1).await;
    let asked = std::time::Instant::now();
    s.mgr.cancel(id).unwrap();
    assert_eq!(s.settled(id).await.status, TaskStatus::Cancelled);
    assert!(asked.elapsed() < Duration::from_secs(5), "levou {:?}", asked.elapsed());
    assert_eq!(s.mgr.live_sessions(), 0, "o processo que abria foi encerrado");
    s.mark("init-go");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.lines("messages").is_empty(), "o pedido cancelado não vai ao modelo");
    // A vaga voltou: com o teto de uma sessão, a próxima ainda abre viva.
    let next = s.submit("oi");
    assert_eq!(s.settled(next).await.status, TaskStatus::Completed);
    assert_eq!(s.opens(), (2, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mensagem_depois_de_cancelar_a_primeira_abre_uma_sessao_nova_com_o_que_foi_pedido() {
    let s = slow_init(limits(1));
    s.mark("demora-init");
    let id = s.submit("primeiro pedido");
    wait(|| s.lines("abrindo").len() == 1).await;
    s.mgr.cancel(id).unwrap();
    let cancelled = s.settled(id).await;
    assert_eq!((cancelled.status, cancelled.session_id), (TaskStatus::Cancelled, None));
    s.mark("init-go");

    s.mgr.send_message(id, "segundo pedido".into()).unwrap();
    let done = s.turns(id, 2).await;
    assert_eq!((done.status, done.session_id.as_deref()), (TaskStatus::Completed, Some("sessao-viva")));
    assert_eq!(s.opens(), (2, 0), "abre sem `--resume`");
    let sent = s.lines("messages").join("\n");
    assert!(sent.contains("segundo pedido") && sent.contains("primeiro pedido"), "{sent}");
    // O log guarda só o que o usuário escreveu.
    let asked: Vec<_> = s.mgr.events(id, None).unwrap().into_iter()
        .filter_map(|e| match e.kind { EventKind::UserMessage { text, .. } => Some(text), _ => None })
        .collect();
    assert_eq!(asked, ["primeiro pedido", "segundo pedido"]);

    // Com a sessão registrada, o contexto não se repete.
    s.mgr.send_message(id, "terceiro pedido".into()).unwrap();
    s.turns(id, 3).await;
    assert_eq!(s.lines("messages").join("\n").matches("primeiro pedido").count(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn aquecer_termina_mesmo_se_quem_pediu_desistir() {
    let s = slow_init(Limits { live_idle_secs: 1, ..limits(1) });
    let id = s.submit("oi");
    s.settled(id).await;
    wait(|| s.mgr.live_sessions() == 0).await;
    s.mark("demora-init");
    let warming = tokio::time::timeout(Duration::from_millis(500), s.mgr.warm_session(id)).await;
    assert!(warming.is_err(), "a CLI ainda abria");
    s.mark("init-go");
    wait(|| s.mgr.list_live_sessions().iter().any(|l| !l.busy)).await;
    // Ociosa, ela fecha sozinha como qualquer outra.
    wait(|| s.mgr.live_sessions() == 0).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn desligar_nao_abre_a_cli_de_quem_esperava_vaga() {
    let s = Live::new(Limits { max_running: Some(1), ..limits(4) });
    let a = s.submit("espera");
    s.says(a, "trabalhando").await;
    let b = s.submit("oi");
    until(&s.mgr, b, |t| t.waiting == Some(WaitReason::Slot)).await;
    s.mgr.shutdown().await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(s.opens(), (1, 0), "nenhuma CLI abre depois do desligamento");
    assert_eq!(s.mgr.live_sessions(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn desligar_no_meio_da_abertura_nao_cai_no_modo_por_turno() {
    let s = slow_init(limits(4));
    s.mark("demora-init");
    s.submit("oi");
    wait(|| s.lines("abrindo").len() == 1).await;
    s.mgr.shutdown().await;
    s.mark("init-go");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!((s.opens(), s.mgr.live_sessions()), ((1, 0), 0));
}

/// A CLI que cai deixando um filho com a saída dela aberta: o turno acaba na queda, e não no fim do filho.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn queda_da_cli_com_um_filho_segurando_a_saida_acaba_o_turno() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("cwd")).unwrap();
    let cli = CLI.replace("turn() {\n", "turn() {\n  case \"$2\" in *orfao*) sleep 9 & sleep 0.3; kill -9 $$; exit 0 ;; esac\n");
    let cli = av_fake_cli::sh(&dir.path().join("claude"), &scene::controlled(dir.path(), &cli));
    let bins = HashMap::from([(AgentKind::ClaudeCode, cli)]);
    let mgr = Manager::with_limits(Store::open(&dir.path().join("av.db")).unwrap(), bins, limits(4)).unwrap();
    let s = Live { dir, mgr };
    let start = std::time::Instant::now();
    let id = s.submit("orfao");
    assert_eq!(s.settled(id).await.status, TaskStatus::Failed);
    assert!(start.elapsed() < Duration::from_secs(6), "levou {:?}", start.elapsed());
}

/// O que segue em segundo plano continua trabalhando mesmo sem ter gravado nada neste turno: a CLI abre um turno quando o
/// primeiro subagente acaba, com os outros no meio. O que ficou de um turno anterior, não.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn subagente_quieto_so_trabalha_se_a_cli_o_tem_em_segundo_plano() {
    use av_core::sessions::subagents::CliSubagentState::{Running, Stopped};
    let s = Live::new(limits(4));
    let root = s.dir.path().join("contas");
    s.mgr.set_session_homes(av_core::sessions::Homes { claude: vec![root.join("claude")], codex: root.join("codex"), omp: root.join("omp"), agy: root.join("agy") });
    let dir = root.join("claude/projects/-proj");
    std::fs::create_dir_all(dir.join("sessao-viva/subagents")).unwrap();
    std::fs::write(dir.join("sessao-viva.jsonl"), "{}\n").unwrap();
    for id in ["bg1", "velho"] {
        std::fs::write(
            dir.join(format!("sessao-viva/subagents/agent-{id}.jsonl")),
            "{\"type\":\"user\",\"isSidechain\":true,\"timestamp\":\"2026-12-25T10:00:01Z\",\"message\":{\"role\":\"user\",\"content\":\"vá\"}}\n",
        )
        .unwrap();
    }
    let id = s.submit("segundo-plano");
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
    let states = || s.mgr.cli_subagents(id).unwrap().into_iter().map(|one| (one.id, one.state)).collect::<Vec<_>>();
    assert_eq!(states(), [("bg1".to_owned(), Running), ("velho".to_owned(), Stopped)]);
    s.mark("bg-done");
    s.settled(id).await;
    assert!(states().iter().all(|(_, state)| *state == Stopped));
}

/// A mensagem que entra sozinha no turno (ADR 0073), e a que o turno parado deixa na fila, com a CLI de verdade:
/// `cargo test -p av-core --test live fumaca_da_mensagem -- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "chama o Claude Code de verdade e gasta"]
async fn fumaca_da_mensagem_no_meio_do_turno() {
    let dir = tempfile::tempdir().unwrap();
    let bin = std::env::var_os("AV_CLAUDE_BIN").map(std::path::PathBuf::from).unwrap_or_else(|| "claude".into());
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::from([(AgentKind::ClaudeCode, bin)]), limits(2)).unwrap();
    let open = || {
        let spec = serde_json::json!({
            "agent": "claude_code", "cwd": dir.path(), "autonomy": "full", "model": "haiku",
            "prompt": "Rode com o Bash, em primeiro plano, `sleep 8; echo ok`. Depois responda em uma frase curta.",
        });
        mgr.submit(serde_json::from_value(spec).unwrap()).unwrap().id
    };
    let events = |id| mgr.events(id, None).unwrap().into_iter().map(|e| e.kind).collect::<Vec<_>>();
    let until = |id, done: fn(&Task, &[EventKind]) -> bool| {
        let (mgr, events) = (mgr.clone(), &events);
        async move {
            tokio::time::timeout(Duration::from_secs(60), async {
                while !done(&mgr.get_task(id).unwrap(), &events(id)) {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("{:?}", events(id)))
        }
    };
    let (reads, stopped) = (open(), open());
    for id in [reads, stopped] {
        until(id, |_, events| events.iter().any(|e| matches!(e, EventKind::ToolCall { .. }))).await;
        mgr.queue_message_opts(id, "Inclua também a palavra BANANA na resposta.".into(), entering()).unwrap();
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    mgr.cancel(stopped).unwrap();
    until(stopped, |task, _| task.status.is_settled()).await;
    until(reads, |task, _| task.status.is_settled()).await;
    let task = mgr.get_task(reads).unwrap();
    assert_eq!((task.status, task.queue.len()), (TaskStatus::Completed, 0));
    assert!(task.summary.unwrap_or_default().contains("BANANA"), "{:?}", events(reads));
    assert_eq!(events(reads).iter().filter(|e| matches!(e, EventKind::Result { .. })).count(), 1);
    // Parada, a mensagem segue na fila e nenhum turno abre com ela.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let task = mgr.get_task(stopped).unwrap();
    assert_eq!((task.status, task.queue.len(), task.turns), (TaskStatus::Cancelled, 1, 1));
    mgr.shutdown().await;
}

/// Quem acompanha a tarefa (ADR 0079) sabe da pergunta no meio do turno, que para o trabalho sem acabar o turno.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pergunta_no_meio_do_turno_avisa_quem_acompanha() {
    let s = Live::new(limits(4));
    let watching = tokio::spawn(s.mgr.clone().run_watches());
    let waiter = s.submit("oi");
    s.settled(waiter).await;
    // Dois alvos: um já parado na pergunta quando a espera é pedida, e outro que ainda chega nela.
    let asked = s.submit("pergunta");
    until(&s.mgr, asked, |t| t.waiting == Some(WaitReason::Permission)).await;
    let av_core::manager::Watching::Already(item) = s.mgr.watch(waiter, &asked.to_string(), None).unwrap() else { panic!("ficou esperando") };
    assert_eq!((item.outcome, item.status, item.summary.as_deref()), (WatchOutcome::Question, Some(TaskStatus::Running), Some("Chá ou café?")));

    let first = s.submit("espera");
    let later = s.mgr.submit(TaskSpec { after: Some(first), ..s.spec("pergunta") }).unwrap().id;
    assert!(matches!(s.mgr.watch(waiter, &later.to_string(), None).unwrap(), av_core::manager::Watching::Waiting(_)));
    s.mark("go");
    let told = || s.events(waiter).into_iter().find_map(|e| if let EventKind::Watched { items } = e { items.into_iter().next() } else { None });
    wait(|| told().is_some()).await;
    let item = told().unwrap();
    assert_eq!((item.target, item.outcome, item.summary.as_deref()), (later, WatchOutcome::Question, Some("Chá ou café?")));
    // Respondida, a tarefa acaba sem avisar de novo.
    let request = s.asked(later).await;
    s.mgr.answer_permission(later, &request, PermissionAnswer::default()).await.unwrap();
    s.settled(later).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(s.mgr.get_task(waiter).unwrap().turns, 2);
    watching.abort();
}

/// O que chegou das subtarefas ao turno da tarefa (ADR 0093): `(resultados, avisos)` de cada mensagem.
fn mail(s: &Live, id: Uuid) -> Vec<(usize, usize)> {
    s.events(id).iter().filter_map(|e| match e { EventKind::Delivery { items, notes } => Some((items.len(), notes.len())), _ => None }).collect()
}

fn delegate(s: &Live, parent: Uuid, prompt: &str) -> Uuid {
    s.mgr.delegate(parent, scene::delegation(prompt)).unwrap().id
}

fn received(s: &Live, text: &str) -> usize {
    s.lines("messages").iter().filter(|l| l.contains(text)).count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_aviso_da_subtarefa_entra_no_turno_de_quem_delegou() {
    let s = Live::new(limits(4));
    let options = av_core::manager::SubmitOptions { from_user: true, ..Default::default() };
    let parent = s.mgr.submit_with(s.spec("etapas pai"), options).unwrap().0.id;
    s.says(parent, "trabalhando").await;
    let child = delegate(&s, parent, "espera filha");
    s.says(child, "trabalhando").await;
    s.mgr.notify_parent(child, "mudei a API de login", false).unwrap();
    wait(|| received(&s, "mudei a API de login") == 1).await;
    // Escrita, mas ainda não lida pelo modelo.
    assert!(mail(&s, parent).is_empty() && s.mgr.task_notes(parent).unwrap()[0].read_at.is_none());
    s.mark("etapa");
    let task = until(&s.mgr, parent, |t| t.status == TaskStatus::Waiting).await;
    assert_eq!((task.turns, mail(&s, parent)), (1, vec![(0, 1)]), "nenhum turno a mais");
    assert!(s.mgr.task_notes(parent).unwrap()[0].read_at.is_some());
    assert!(task.asked_by_user, "o turno continua sendo do usuário");
    assert_eq!(s.user_messages(parent).len(), 1, "o aviso não é uma mensagem do usuário");
    assert!(!s.lines("controls").contains(&"interrupt".to_string()));
    s.mark("go");
    s.turns(parent, 2).await;
    assert_eq!((mail(&s, parent), received(&s, "mudei a API de login")), (vec![(0, 1), (1, 0)], 1), "o aviso lido não se repete");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_resultado_da_subtarefa_entra_no_turno_e_nao_abre_outro() {
    let s = Live::new(limits(4));
    let parent = s.submit("etapas pai");
    s.says(parent, "trabalhando").await;
    let child = delegate(&s, parent, "oi");
    s.settled(child).await;
    wait(|| received(&s, "Subtarefas que você delegou terminaram") == 1).await;
    s.mark("etapa");
    let task = s.settled(parent).await;
    assert_eq!((task.status, task.turns, mail(&s, parent)), (TaskStatus::Completed, 1, vec![(1, 0)]));
    assert_eq!(s.mgr.deliveries(parent).unwrap()[0].state, av_core::DeliveryState::Delivered);
    // Já visto: o `wait` não o devolve de novo.
    let (done, _) = s.mgr.wait_first(&av_core::manager::Reader::Task(parent), &[child], Duration::ZERO).await.unwrap();
    assert!(done.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelar_o_turno_devolve_o_aviso_que_o_modelo_nao_leu() {
    let s = Live::new(limits(4));
    let parent = s.submit("etapas pai");
    s.says(parent, "trabalhando").await;
    let child = delegate(&s, parent, "espera filha");
    s.says(child, "trabalhando").await;
    s.mgr.notify_parent(child, "mudei a API", false).unwrap();
    wait(|| received(&s, "mudei a API") == 1).await;
    s.mgr.cancel(parent).unwrap();
    assert_eq!(s.settled(parent).await.status, TaskStatus::Cancelled);
    assert!(s.lines("controls").contains(&"cancel_async_message".to_string()));
    assert!(mail(&s, parent).is_empty() && s.mgr.task_notes(parent).unwrap()[0].read_at.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn com_um_wait_aberto_o_achado_sai_nele_e_nao_tambem_no_turno() {
    use av_core::orchestration::{call, report_finding};
    let s = Live::new(limits(4));
    let parent = s.submit("etapas pai");
    s.says(parent, "trabalhando").await;
    let child = delegate(&s, parent, "espera filha");
    s.says(child, "trabalhando").await;
    let waiting = {
        let mgr = s.mgr.clone();
        tokio::spawn(async move { call(&mgr, parent, "wait", &serde_json::json!({ "timeout_seconds": 60 })).await.unwrap() })
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    let finding = serde_json::json!({ "severity": "medium", "problem": "divide por zero", "file": "a.rs", "line": 3 });
    report_finding(&s.mgr, child, &finding).await.unwrap();
    let read = tokio::time::timeout(Duration::from_secs(5), waiting).await.expect("o achado acorda o wait").unwrap();
    assert!(read.contains("`a.rs:3` divide por zero") && read.contains(r#""finding":"medium""#), "{read}");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(received(&s, "divide por zero"), 0);
    s.mgr.cancel(parent).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn esperando_so_o_segundo_plano_o_achado_grave_abre_uma_resposta_e_o_medio_nao() {
    use av_core::orchestration::report_finding;
    let s = Live::new(limits(4));
    let parent = s.submit("segundo-plano");
    let child = {
        wait(|| s.events(parent).iter().any(|e| matches!(e, EventKind::BackgroundTasks { tasks } if !tasks.is_empty()))).await;
        delegate(&s, parent, "espera filha")
    };
    until(&s.mgr, parent, |t| t.waiting == Some(WaitReason::Background)).await;
    s.says(child, "trabalhando").await;
    let report = |severity: &str| serde_json::json!({ "severity": severity, "problem": format!("problema {severity}") });
    report_finding(&s.mgr, child, &report("medium")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(received(&s, "problema medium"), 0);
    report_finding(&s.mgr, child, &report("high")).await.unwrap();
    wait(|| mail(&s, parent) == [(0, 2)]).await;
    assert_eq!(s.mgr.get_task(parent).unwrap().turns, 1);
    s.mgr.cancel(parent).unwrap();
}

/// Os avisos de espera que entraram na conversa (ADR 0113), com o alvo de cada um.
fn watched(s: &Live, id: Uuid) -> Vec<Uuid> {
    let items = |e| if let EventKind::Watched { items } = e { items } else { Vec::new() };
    s.events(id).into_iter().flat_map(items).map(|i| i.target).collect()
}

/// Uma tarefa em andamento que `waiter` acompanha. O nome não tem palavra que a CLI falsa obedeça: o aviso o cita.
async fn watch_other(s: &Live, waiter: Uuid) -> Uuid {
    let _ = std::fs::remove_file(s.dir.path().join("go"));
    let target = s.submit("espera");
    s.mgr.rename_task(target, Some("alvo".into())).unwrap();
    s.says(target, "trabalhando").await;
    assert!(matches!(s.mgr.watch(waiter, &target.to_string(), None).unwrap(), av_core::manager::Watching::Waiting(_)));
    target
}

async fn paused(s: &Live, id: Uuid) -> Task {
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_aviso_da_espera_entra_na_conversa_que_so_espera_um_servidor() {
    let s = Live::new(limits(4));
    let watching = tokio::spawn(s.mgr.clone().run_watches());
    let waiter = s.submit("segundo-plano");
    paused(&s, waiter).await;
    let target = watch_other(&s, waiter).await;
    s.mark("go");
    wait(|| !watched(&s, waiter).is_empty()).await;
    s.says_times(waiter, "trabalhando", 2).await;
    let task = paused(&s, waiter).await;
    assert_eq!((task.status, task.turns, task.asked_by_user), (TaskStatus::Running, 1, false));
    // O servidor segue vivo, e o aviso não se repete.
    assert!(!s.lines("controls").contains(&"stop_task".to_string()));
    assert_eq!(s.mgr.background_command(waiter, "bg1").unwrap().command.as_deref(), Some("npm run dev"));
    for _ in 0..3 {
        s.mgr.sweep_watches(None);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(s.mgr.watches(waiter).unwrap().is_empty());
    s.mark("bg-done");
    let done = s.settled(waiter).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!((done.turns, watched(&s, waiter), received(&s, "pediu para acompanhar")), (1, vec![target], 1));
    assert_eq!((s.mgr.get_task(waiter).unwrap().turns, s.opens()), (1, (2, 0)));
    watching.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_aviso_da_espera_nao_responde_a_pergunta_feita_antes_da_pausa() {
    let s = Live::new(limits(4));
    let watching = tokio::spawn(s.mgr.clone().run_watches());
    let waiter = s.submit("segundo-plano duvida");
    paused(&s, waiter).await;
    let target = watch_other(&s, waiter).await;
    s.mark("go");
    s.settled(target).await;
    for _ in 0..3 {
        s.mgr.sweep_watches(None);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(watched(&s, waiter).is_empty() && received(&s, "pediu para acompanhar") == 0);
    assert_eq!(s.mgr.watches(waiter).unwrap().len(), 1, "o aviso continua guardado");
    // Respondida, o aviso sai sozinho, depois da mensagem do usuário.
    s.mgr.queue_message(waiter, "a 8080".into(), Vec::new()).unwrap();
    wait(|| watched(&s, waiter) == [target]).await;
    assert_eq!((received(&s, "a 8080"), s.mgr.get_task(waiter).unwrap().turns), (1, 1));
    s.mgr.cancel(waiter).unwrap();
    watching.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cada_aviso_na_pausa_conta_no_teto_e_a_mensagem_do_usuario_recomeca() {
    let s = Live::new(limits(4));
    let watching = tokio::spawn(s.mgr.clone().run_watches());
    let waiter = s.submit("segundo-plano");
    paused(&s, waiter).await;
    for n in 1..=10 {
        watch_other(&s, waiter).await;
        s.mark("go");
        wait(|| watched(&s, waiter).len() == n).await;
        s.says_times(waiter, "trabalhando", n + 1).await;
        paused(&s, waiter).await;
    }
    assert_eq!(s.mgr.get_task(waiter).unwrap().turns, 1);
    let _ = std::fs::remove_file(s.dir.path().join("go"));
    let other = s.submit("espera");
    let refused = s.mgr.watch(waiter, &other.to_string(), None).unwrap_err().to_string();
    assert!(refused.contains("sem mensagem do usuário"), "{refused}");
    s.mgr.queue_message(waiter, "pode seguir".into(), Vec::new()).unwrap();
    s.says_times(waiter, "trabalhando", 12).await;
    paused(&s, waiter).await;
    assert!(s.mgr.watch(waiter, &other.to_string(), None).is_ok());
    s.mark("go");
    s.mgr.cancel(waiter).unwrap();
    watching.abort();
}

/// O daemon caiu e subiu de novo com o mesmo banco.
async fn restarted(s: Live, limits: Limits) -> Live {
    s.mgr.shutdown().await;
    let Live { dir, mgr } = s;
    drop(mgr);
    let bins = HashMap::from([(AgentKind::ClaudeCode, av_fake_cli::program(&dir.path().join("claude")))]);
    // O `Runner` ainda segura a trava do banco por um instante.
    wait(|| Store::open(&dir.path().join("av.db")).is_ok()).await;
    let mgr = Manager::with_limits(Store::open(&dir.path().join("av.db")).unwrap(), bins, limits).unwrap();
    Live { dir, mgr }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_queda_do_daemon_nao_perde_o_que_a_subtarefa_ja_tinha_respondido() {
    // Com o pai parado, a entrega abre um turno nele; com o pai também cortado, ela sai depois do turno seguinte dele.
    for parent_running in [false, true] {
        let s = Live::new(limits(4));
        let parent = s.submit("espera");
        s.says(parent, "trabalhando").await;
        let (answered, cut) = (delegate(&s, parent, "segundo-plano relata"), delegate(&s, parent, "preso"));
        paused(&s, answered).await;
        s.says(cut, "trabalhando").await;
        if !parent_running {
            s.mark("go");
            until(&s.mgr, parent, |t| t.status == TaskStatus::Waiting).await;
        }
        let s = restarted(s, limits(4)).await;
        let child = s.mgr.get_task(answered).unwrap();
        assert_eq!((child.status, child.summary.as_deref()), (TaskStatus::Failed, Some("interrompida: o daemon foi reiniciado")));
        s.mark("go");
        s.mgr.resume_deliveries();
        if parent_running {
            s.mgr.send_message(parent, "oi".into()).unwrap();
        }
        wait(|| mail(&s, parent).iter().map(|(items, _)| items).sum::<usize>() == 2).await;
        let sent = || s.lines("messages").into_iter().filter(|l| l.contains("Subtarefas que você delegou")).collect::<String>();
        wait(|| sent().matches("interrompida: o daemon foi reiniciado").count() == 2).await;
        let sent = sent();
        assert_eq!((sent.matches("achei três falhas").count(), sent.matches("possivelmente parcial").count()), (1, 1), "{sent}");
        let short = &answered.simple().to_string()[..8];
        assert!(sent.contains(&format!("{short} antes da queda")), "{sent}");
        // Quem lê pela ferramenta também a recebe.
        let read = av_core::orchestration::call(&s.mgr, parent, "result", &serde_json::json!({ "id": answered })).await.unwrap();
        let read: serde_json::Value = serde_json::from_str(&read).unwrap();
        assert_eq!((read["status"].as_str(), read["partial_answer"]["text"].as_str()), (Some("failed"), Some("achei três falhas")));
        let read = av_core::orchestration::call(&s.mgr, parent, "result", &serde_json::json!({ "id": cut })).await.unwrap();
        assert!(!read.contains("partial_answer"), "{read}");
        s.mgr.shutdown().await;
    }
}

/// O pedido que ainda esperava vaga na segunda queda não teve resposta: a do turno anterior não é dele.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_segunda_queda_nao_traz_a_resposta_do_turno_anterior() {
    use av_core::orchestration::call;
    let s = Live::new(limits(4));
    let parent = s.submit("espera pai");
    s.says(parent, "trabalhando").await;
    let child = delegate(&s, parent, "segundo-plano relata");
    paused(&s, child).await;
    let one = Limits { max_active: 1, ..limits(4) };
    let s = restarted(s, one).await;
    let read = async |s: &Live| call(&s.mgr, parent, "result", &serde_json::json!({ "id": child })).await.unwrap();
    assert!(read(&s).await.contains("achei três falhas"));
    s.mgr.send_message(parent, "espera de novo".into()).unwrap();
    s.says_times(parent, "trabalhando", 2).await;
    let busy = delegate(&s, parent, "espera irmã");
    s.says(busy, "trabalhando").await;
    call(&s.mgr, parent, "send", &serde_json::json!({ "id": child, "message": "outro pedido" })).await.unwrap();
    assert_eq!(s.mgr.get_task(child).unwrap().status, TaskStatus::Queued);
    let s = restarted(s, one).await;
    let task = s.mgr.get_task(child).unwrap();
    assert_eq!((task.turns, task.summary.as_deref()), (2, Some("interrompida: o daemon foi reiniciado")));
    let read = read(&s).await;
    assert!(!read.contains("partial_answer") && !read.contains("achei três falhas"), "{read}");
    s.mgr.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wait_e_result_dizem_que_a_subtarefa_ja_respondeu_e_so_falta_um_comando() {
    use av_core::orchestration::call;
    let s = Live::new(limits(4));
    let parent = s.submit("espera pai");
    s.says(parent, "trabalhando").await;
    let (answered, busy) = (delegate(&s, parent, "segundo-plano relata"), delegate(&s, parent, "espera filha"));
    paused(&s, answered).await;
    s.says(busy, "trabalhando").await;
    let read: serde_json::Value =
        serde_json::from_str(&call(&s.mgr, parent, "wait", &serde_json::json!({ "timeout_seconds": 1 })).await.unwrap()).unwrap();
    assert_eq!((read["tasks"].as_array().map(Vec::len), read["pending"].as_u64()), (Some(0), Some(2)), "a parcial não é o resultado");
    let row = |id: Uuid| read["waiting"].as_array().unwrap().iter().find(|t| t["id"] == serde_json::json!(id)).unwrap().clone();
    let result: serde_json::Value =
        serde_json::from_str(&call(&s.mgr, parent, "result", &serde_json::json!({ "id": answered })).await.unwrap()).unwrap();
    for seen in [row(answered), result] {
        assert_eq!((seen["status"].as_str(), &seen["only_waits"]["commands"]), (Some("running"), &serde_json::json!(["servidor"])), "{seen}");
        assert!(seen["only_waits"]["seconds"].as_u64().is_some_and(|secs| secs < 60), "{seen}");
        assert!(seen["only_waits"]["note"].as_str().unwrap().contains("ainda pode mudar"), "{seen}");
    }
    assert!(row(busy).get("only_waits").is_none(), "{read}");
    // O comando acabou e a resposta mudou: agora sim é o resultado.
    s.mark("bg-done");
    s.settled(answered).await;
    let read = call(&s.mgr, parent, "result", &serde_json::json!({ "id": answered })).await.unwrap();
    assert!(read.contains("segundo plano visto") && !read.contains("only_waits"), "{read}");
    s.mgr.cancel(parent).unwrap();
}

/// O aviso entra no turno e o achado grave acorda o pai parado, com o Claude Code de verdade no pai e uma filha falsa.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "chama o Claude Code de verdade e gasta"]
async fn fumaca_do_aviso_da_subtarefa_no_turno_do_pai() {
    use av_core::orchestration::report_finding;
    let dir = tempfile::tempdir().unwrap();
    let bin = std::env::var_os("AV_CLAUDE_BIN").map(std::path::PathBuf::from).unwrap_or_else(|| "claude".into());
    // Recusa a sessão viva na hora: sem isto a abertura dela só cairia no prazo, com o turno do pai já no fim.
    let body = r#"case "$*" in *app-server*) exit 1 ;; esac
echo '{"type":"thread.started","thread_id":"t"}'
while [ ! -f "$ctl/go" ]; do pause 0.05; done
echo '{"type":"turn.completed","usage":{"input_tokens":1,"cached_input_tokens":0,"output_tokens":1}}'"#;
    let child = av_fake_cli::sh(&dir.path().join("codex"), &scene::controlled(dir.path(), body));
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin), (AgentKind::Codex, child)]);
    let mut limits = Limits { finding_group_ms: 500, ..limits(2) };
    limits.live_idle_secs = 600;
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, limits).unwrap();
    let spec = serde_json::json!({
        "agent": "claude_code", "cwd": dir.path(), "autonomy": "full", "model": "haiku",
        "prompt": "Rode com o Bash, em primeiro plano, `sleep 12; echo ok`. Depois responda em uma frase curta, citando literalmente o \
                   texto de qualquer aviso de subtarefa que tiver chegado.",
    });
    let parent = mgr.submit(serde_json::from_value(spec).unwrap()).unwrap().id;
    let wait_for = |id: Uuid, ok: fn(&Task, &[EventKind]) -> bool| {
        let mgr = mgr.clone();
        async move {
            let events = || mgr.events(id, None).unwrap().into_iter().map(|e| e.kind).collect::<Vec<_>>();
            tokio::time::timeout(Duration::from_secs(90), async {
                while !ok(&mgr.get_task(id).unwrap(), &events()) {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("{:?}", events()));
            mgr.get_task(id).unwrap()
        }
    };
    wait_for(parent, |_, events| events.iter().any(|e| matches!(e, EventKind::ToolCall { .. }))).await;
    let child = mgr.delegate(parent, av_core::Delegation { agent: Some(AgentKind::Codex), ..scene::delegation("revise") }).unwrap().id;
    wait_for(child, |t, _| t.status == TaskStatus::Running).await;
    mgr.notify_parent(child, "o arquivo BANANA mudou de lugar", false).unwrap();
    let task = wait_for(parent, |t, _| t.status == TaskStatus::Waiting).await;
    let events = mgr.events(parent, None).unwrap();
    assert_eq!(task.turns, 1);
    assert!(task.summary.as_deref().unwrap_or_default().contains("BANANA"), "{:#?}",
        events.iter().filter(|e| !matches!(e.kind, EventKind::SessionStarted { .. })).map(|e| format!("{} {:?}", e.ts.format("%T%.3f"), e.kind)).collect::<Vec<_>>());
    let finding = serde_json::json!({ "severity": "high", "problem": "a função ABACAXI divide por zero", "file": "a.rs", "line": 3 });
    let at = std::time::Instant::now();
    report_finding(&mgr, child, &finding).await.unwrap();
    let task = wait_for(parent, |t, _| t.turns == 2 && t.status == TaskStatus::Waiting).await;
    println!("turno do achado: {:?}, resposta: {:?}", at.elapsed(), task.summary);
    assert!(mgr.task_notes(parent).unwrap().iter().all(|n| n.read_at.is_some()));
    std::fs::write(dir.path().join("go"), "").unwrap();
    wait_for(parent, |t, _| t.turns == 3 && t.status.is_settled()).await;
    mgr.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_send_entra_no_turno_da_subtarefa_e_o_resultado_e_um_so() {
    let s = Live::new(limits(4));
    let parent = s.submit("espera pai");
    s.says(parent, "trabalhando").await;
    let child = delegate(&s, parent, "etapas filha");
    s.says(child, "trabalhando").await;
    let args = serde_json::json!({ "id": child, "message": "use a porta 8080" });
    let answer = av_core::orchestration::call(&s.mgr, parent, "send", &args).await.unwrap();
    assert!(answer.contains("entra entre duas etapas"), "{answer}");
    wait(|| received(&s, "use a porta 8080") == 1).await;
    s.mark("etapa");
    let done = s.settled(child).await;
    assert_eq!((done.status, done.turns, done.queue.len()), (TaskStatus::Completed, 1, 0));
    let from = s.events(child).into_iter().find_map(|e| match e { EventKind::UserMessage { text, from, .. } if text.contains("8080") => from, _ => None });
    assert_eq!(from, Some(parent));
    assert!(!s.lines("controls").contains(&"interrupt".to_string()));
    s.mark("go");
    s.settled(parent).await;
    assert_eq!(s.mgr.deliveries(parent).unwrap().len(), 1);
    // A comunicação mostra as duas instruções e um relatório.
    let tags: Vec<_> = s.mgr.task_comms(child).unwrap().messages.into_iter().map(|m| m.tag).collect();
    assert_eq!(tags, [Some(av_core::comms::MessageTag::Instruction), Some(av_core::comms::MessageTag::Instruction), None]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_send_num_turno_que_o_usuario_abriu_traz_o_resultado_a_quem_mandou() {
    let s = Live::new(limits(4));
    let parent = s.submit("espera pai");
    s.says(parent, "trabalhando").await;
    let child = delegate(&s, parent, "oi");
    s.settled(child).await;
    // Antes de sair, o resultado do primeiro turno voltaria a esperar, e a mesma entrega valeria para o do usuário.
    wait(|| s.mgr.deliveries(parent).unwrap()[0].state == av_core::DeliveryState::Sending).await;
    s.mgr.send_message(child, "etapas do usuário".into()).unwrap();
    s.says_times(child, "trabalhando", 2).await;
    let args = serde_json::json!({ "id": child, "message": "mais isto" });
    av_core::orchestration::call(&s.mgr, parent, "send", &args).await.unwrap();
    // Sem chegar à CLI antes do fim da etapa, ela abriria o turno 3.
    wait(|| received(&s, "mais isto") == 1).await;
    s.mark("etapa");
    s.turns(child, 2).await;
    let turns: Vec<u32> = s.mgr.deliveries(parent).unwrap().iter().map(|d| d.child_turn).collect();
    assert_eq!(turns, [1, 2]);
    s.mark("go");
    s.settled(parent).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn o_aviso_da_irma_entra_no_turno_como_dado() {
    let s = Live::new(limits(4));
    let parent = s.submit("espera pai");
    s.says(parent, "trabalhando").await;
    let (a, b) = (delegate(&s, parent, "espera a"), delegate(&s, parent, "etapas b"));
    s.says(b, "trabalhando").await;
    let list = av_core::orchestration::sibling(&s.mgr, a, "list_siblings", &serde_json::json!({})).unwrap();
    assert!(list.contains(&b.to_string()) && !list.contains(&a.to_string()) && list.contains("etapas b"), "{list}");
    let args = serde_json::json!({ "id": &b.to_string()[..8], "text": "`login` agora pede o token" });
    av_core::orchestration::sibling(&s.mgr, a, "notify_sibling", &args).unwrap();
    wait(|| received(&s, "Outra subtarefa de quem delegou você") == 1).await;
    s.mark("etapa");
    assert_eq!(s.settled(b).await.turns, 1);
    assert_eq!(mail(&s, b), [(0, 1)]);
    let notes = s.mgr.task_notes(b).unwrap();
    assert!(notes[0].sibling && notes[0].read_at.is_some());
    assert!(s.mgr.task_notes(parent).unwrap().is_empty(), "lido, não volta a quem delegou");
    s.mark("go");
    s.settled(parent).await;
}

/// A instrução do pai muda a resposta da filha e o aviso da irmã chega como dado, com o Claude Code de verdade na filha.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "chama o Claude Code de verdade e gasta"]
async fn fumaca_do_send_e_do_aviso_da_irma_no_turno_da_filha() {
    let dir = tempfile::tempdir().unwrap();
    let bin = std::env::var_os("AV_CLAUDE_BIN").map(std::path::PathBuf::from).unwrap_or_else(|| "claude".into());
    let body = r#"case "$*" in *app-server*) exit 1 ;; esac
echo '{"type":"thread.started","thread_id":"t"}'
while [ ! -f "$ctl/go" ]; do pause 0.05; done
echo '{"type":"turn.completed","usage":{"input_tokens":1,"cached_input_tokens":0,"output_tokens":1}}'"#;
    let fake = av_fake_cli::sh(&dir.path().join("codex"), &scene::controlled(dir.path(), body));
    let bins = HashMap::from([(AgentKind::ClaudeCode, bin), (AgentKind::Codex, fake)]);
    let mgr = Manager::with_limits(Store::in_memory().unwrap(), bins, limits(2)).unwrap();
    let spec = serde_json::json!({ "agent": "codex", "cwd": dir.path(), "autonomy": "full", "prompt": "coordene" });
    let parent = mgr.submit(serde_json::from_value(spec).unwrap()).unwrap().id;
    until(&mgr, parent, |t| t.status == TaskStatus::Running).await;
    let codex = || av_core::Delegation { agent: Some(AgentKind::Codex), ..scene::delegation("outra parte") };
    let sibling = mgr.delegate(parent, codex()).unwrap().id;
    let prompt = "Rode com o Bash, em primeiro plano, `sleep 12; echo ok`. Depois responda em uma frase curta.";
    let child = mgr.delegate(parent, av_core::Delegation { model: Some("haiku".into()), ..scene::delegation(prompt) }).unwrap().id;
    let events = || mgr.events(child, None).unwrap().into_iter().map(|e| e.kind).collect::<Vec<_>>();
    let long = |ok: Box<dyn Fn() -> bool>| async move {
        tokio::time::timeout(Duration::from_secs(90), async {
            while !ok() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .is_ok()
    };
    let m = mgr.clone();
    assert!(long(Box::new(move || m.events(child, None).unwrap().iter().any(|e| matches!(e.kind, EventKind::ToolCall { .. })))).await, "{:?}", events());
    let args = serde_json::json!({ "id": child, "message": "Mudou: inclua a palavra BANANA na resposta final." });
    av_core::orchestration::call(&mgr, parent, "send", &args).await.unwrap();
    mgr.notify_sibling(sibling, child, "o arquivo ABACAXI.md mudou de lugar").unwrap();
    let m = mgr.clone();
    assert!(long(Box::new(move || m.get_task(child).unwrap().status.is_settled())).await, "{:?}", events());
    let done = mgr.get_task(child).unwrap();
    println!("resposta: {:?}", done.summary);
    assert_eq!((done.status, done.turns), (TaskStatus::Completed, 1));
    assert!(done.summary.as_deref().unwrap_or_default().contains("BANANA"), "{:?}", done.summary);
    assert!(mgr.task_notes(child).unwrap()[0].read_at.is_some());
    std::fs::write(dir.path().join("go"), "").unwrap();
    until(&mgr, parent, |t| t.status.is_settled()).await;
    mgr.shutdown().await;
}

/// Uma conversa do assistente na mesma CLI falsa, e o projeto da pasta das tarefas.
async fn assistant(s: &Live) -> Uuid {
    use av_core::assistant::{META_ROLE, ROLE_CONVERSATION};
    s.mgr.add_project(s.dir.path().join("cwd").to_str().unwrap(), Some("App".into())).unwrap();
    // O resultado que volta à conversa diz "espera", e a CLI falsa seguraria o turno dela.
    s.mark("go");
    let options = av_core::SubmitOptions { meta: [(META_ROLE.to_owned(), ROLE_CONVERSATION.to_owned())].into(), ..Default::default() };
    let mut spec = s.spec("oi");
    spec.chat = true;
    let id = s.mgr.submit_with(spec, options).unwrap().0.id;
    s.settled(id).await;
    id
}

/// `task_message` do assistente, com o clique do usuário quando ela o pede. Devolve o resultado da ferramenta.
async fn assistant_message(s: &Live, chat: Uuid, id: Uuid, text: &str) -> serde_json::Value {
    use av_core::assistant::ActionState;
    let mut reply = s.mgr.assistant_call(chat, "task_message", &serde_json::json!({ "id": id, "text": text })).await.unwrap();
    if reply.starts_with("pendente") {
        let asked = s.mgr.assistant_actions(chat).unwrap().into_iter().find(|a| a.state == ActionState::Pending).unwrap();
        let done = s.mgr.assistant_decide(chat, asked.id, true).await.unwrap();
        assert_eq!(done.state, ActionState::Done, "{done:?}");
        reply = done.result.unwrap();
    }
    serde_json::from_str(&reply).unwrap()
}

/// Uma tarefa do usuário (`own` falso) ou uma que a conversa delegou.
async fn assistant_target(s: &Live, chat: Uuid, own: bool, prompt: &str) -> Uuid {
    let id = if own {
        let args = serde_json::json!({ "project": "App", "prompt": prompt });
        let reply = s.mgr.assistant_call(chat, "task_delegate", &args).await.unwrap();
        serde_json::from_str::<serde_json::Value>(&reply).unwrap()["id"].as_str().unwrap().parse().unwrap()
    } else {
        s.submit(prompt)
    };
    // O que volta à conversa cita o título, e a CLI falsa dela agiria pelas palavras do pedido.
    s.mgr.rename_task(id, Some("alvo".into())).unwrap();
    id
}

/// O resultado da subtarefa chega uma vez à conversa que a delegou, e o de uma tarefa alheia, nunca.
async fn assistant_got(s: &Live, chat: Uuid, id: Uuid, own: bool) {
    if own {
        wait(|| scene::delivered(&s.mgr, chat) == [[id]]).await;
    }
    s.settled(chat).await;
    assert_eq!(scene::delivered(&s.mgr, chat).len(), usize::from(own));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_mensagem_do_assistente_entra_no_turno_de_uma_tarefa_rodando() {
    for own in [false, true] {
        let s = Live::new(limits(4));
        let chat = assistant(&s).await;
        let id = assistant_target(&s, chat, own, "etapas").await;
        s.says(id, "trabalhando").await;
        let sent = assistant_message(&s, chat, id, "olha isto").await;
        assert_eq!((&sent["delivery"], &sent["status"]), (&"enters_turn".into(), &"running".into()), "{own}: {sent}");
        // O resultado da ação aprovada também cita o texto, vai para a conversa e pode chegar à CLI falsa antes da mensagem da tarefa.
        let read = || s.lines("messages").into_iter().find(|m| m.contains("olha isto") && !m.contains("[agent-vision] O usuário aprovou: "));
        wait(|| read().is_some()).await;
        s.mark("etapa");
        let task = s.settled(id).await;
        assert_eq!((task.status, task.turns, task.queue.len()), (TaskStatus::Completed, 1, 0), "{own}");
        assert_eq!(s.user_messages(id), ["etapas", "olha isto"], "{own}");
        // Quem escreveu fica no log. A CLI lê isso antes do texto, menos na tarefa que a conversa delegou, que já responde a ela.
        let (from, author) = s.events(id).into_iter().rev().find_map(|e| match e { EventKind::UserMessage { from, author, .. } => Some((from, author)), _ => None }).unwrap();
        let author = author.unwrap();
        assert_eq!((from, author.task, author.approved), (own.then_some(chat), chat, !own));
        let read = read().unwrap();
        assert_eq!(read.contains("O usuário aprovou o envio"), !own, "{read}");
        assistant_got(&s, chat, id, own).await;
    }
}

/// A resposta falhou e só o comando segue rodando: a fila espera o usuário, e o assistente não diz que a mensagem será lida.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_mensagem_do_assistente_espera_na_fila_de_uma_tarefa_que_falhou() {
    let s = Live::new(limits(4));
    let chat = assistant(&s).await;
    let id = assistant_target(&s, chat, false, "segundo-plano sem-cota").await;
    until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background) && t.failure.is_some()).await;
    let sent = assistant_message(&s, chat, id, "olha isto").await;
    assert_eq!(sent["delivery"], "queued", "{sent}");
    assert!(sent["note"].as_str().unwrap().contains("falhou"), "{sent}");
    assert_eq!(s.mgr.get_task(id).unwrap().queue.len(), 1);
}

/// O caso do relato: a resposta já saiu, e o chat segue rodando por um servidor em segundo plano.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_mensagem_do_assistente_nao_espera_nem_derruba_o_comando_em_segundo_plano() {
    for own in [false, true] {
        let s = Live::new(limits(4));
        let chat = assistant(&s).await;
        let id = assistant_target(&s, chat, own, "segundo-plano").await;
        until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
        let sent = assistant_message(&s, chat, id, "olha isto").await;
        assert_eq!(sent["delivery"], "enters_turn", "{own}: {sent}");
        assert!(sent["note"].as_str().unwrap().contains("segundo plano"), "{own}: {sent}");
        // O agent a lê e responde com o comando ainda vivo.
        wait(|| s.user_messages(id) == ["segundo-plano", "olha isto"]).await;
        wait(|| s.events(id).iter().filter(|e| matches!(e, EventKind::Result { .. })).count() == 2).await;
        let task = until(&s.mgr, id, |t| t.waiting == Some(WaitReason::Background)).await;
        assert_eq!((task.status, task.turns, task.queue.len()), (TaskStatus::Running, 1, 0), "{own}");
        assert!(!s.lines("controls").iter().any(|c| c == "stop_task" || c == "interrupt"), "{own}: {:?}", s.lines("controls"));
        s.mark("bg-done");
        assert_eq!(s.settled(id).await.status, TaskStatus::Completed, "{own}");
        assistant_got(&s, chat, id, own).await;
    }
}
