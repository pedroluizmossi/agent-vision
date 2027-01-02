//! Os pedidos à sessão viva fora de um turno (ADR 0059), com CLIs falsas que falam o protocolo de cada uma: a lista de
//! servidores MCP, a pergunta paralela, voltar a uma mensagem e ramificar.
//!
//! A pasta de controle guarda o que a CLI viu: `opens` (uma linha por processo, com os argumentos) e `asked` (cada linha do
//! stdin). `espera` na mensagem segura o turno até o arquivo `go`, e o arquivo `nega` faz a CLI recusar a volta dos arquivos.

mod scene;

use std::collections::HashMap;

use av_core::features::Feature;
use av_core::manager::{Limits, Manager};
use av_core::{AgentKind, EventKind, Store, Task, TaskSpec, TaskStatus};
use scene::until;
use uuid::Uuid;

/// O começo comum: grava o que recebe e sabe ler um campo de texto.
const HEAD: &str = r#"ctl="CTL"
printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> "$ctl/opens"
field() { printf '%s' "$2" | sed -n 's/.*"'"$1"'":"\([^"]*\)".*/\1/p'; }
hold() { case "$1" in *espera*) while [ ! -f "$ctl/go" ]; do sleep 0.02; done ;; esac; }
"#;

const CLAUDE: &str = r#"case " $* " in *" --fork-session "*) sid=copia ;; *) sid=original ;; esac
say() { printf '%s\n' "$1"; }
reply() { say '{"type":"control_response","response":{"subtype":"success","request_id":"'"$1"'","response":'"$2"'}}'; }
turn() {
  u=$(field uuid "$1")
  say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"started"}'
  say '{"type":"system","subtype":"init","session_id":"'"$sid"'","model":"fake"}'
  hold "$1"
  case "$1" in *estoura*)
    say '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":4102444800,"rateLimitType":"five_hour"}}'
    say '{"type":"result","subtype":"success","is_error":true,"result":"Claude AI usage limit reached","queued_turn_count":0,"user_message_uuids":["'"$u"'"]}'
    say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"completed"}'
    return ;;
  esac
  say '{"type":"result","subtype":"success","is_error":false,"result":"feito","terminal_reason":"completed","queued_turn_count":0,"user_message_uuids":["'"$u"'"]}'
  say '{"type":"command_lifecycle","command_uuid":"'"$u"'","state":"completed"}'
}
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$ctl/asked"
  rid=$(field request_id "$line")
  case "$line" in
    *'"type":"user"'*) turn "$line" & ;;
    *'"subtype":"mcp_status"'*) reply "$rid" '{"mcpServers":[{"name":"ok","status":"connected","tools":[{}]},{"name":"caiu","status":"failed","error":"timed out"}]}' ;;
    *'"subtype":"side_question"'*) reply "$rid" '{"response":" ABACATE ","synthetic":false}' ;;
    *'"subtype":"rewind_files"'*)
      if [ -f "$ctl/nega" ]; then reply "$rid" '{"canRewind":false,"error":"sem cópia dos arquivos"}'
      else reply "$rid" '{"canRewind":true,"filesChanged":["/p/a.txt"]}'; fi ;;
    *'"subtype":"rewind_conversation"'*) reply "$rid" '{"rewound":true}' ;;
    *'"subtype":"end_session"'*) reply "$rid" null; exit 0 ;;
    *) reply "$rid" '{}' ;;
  esac
done"#;

const CODEX: &str = r#"[ "$1" = "app-server" ] || exit 1
ok() { printf '{"id":"%s","result":%s}\n' "$(field id "$1")" "$2"; }
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$ctl/asked"
  case "$line" in
    *'"method":"initialize"'*) ok "$line" '{}' ;;
    *'"method":"thread/start"'*) ok "$line" '{"thread":{"id":"original"}}'; echo '{"method":"thread/started","params":{"thread":{"id":"original"}}}' ;;
    *'"method":"thread/resume"'*) t=$(field threadId "$line"); ok "$line" '{"thread":{"id":"'"$t"'"}}'; echo '{"method":"thread/started","params":{"thread":{"id":"'"$t"'"}}}' ;;
    *'"method":"thread/fork"'*)
      case "$line" in *'"ephemeral":true'*) t=lado ;; *) t=copia ;; esac
      echo '{"method":"thread/started","params":{"thread":{"id":"'"$t"'"}}}'; ok "$line" '{"thread":{"id":"'"$t"'"}}' ;;
    *'"method":"turn/start"'*)
      t=$(field threadId "$line"); u=$(field clientUserMessageId "$line")
      ok "$line" '{"turn":{"id":"t-'"$u"'"}}'
      if [ "$t" = lado ]; then
        echo '{"method":"item/completed","params":{"threadId":"lado","item":{"type":"agentMessage","text":"ABACATE"}}}'
        echo '{"method":"turn/completed","params":{"threadId":"lado","turn":{"id":"x","status":"completed"}}}'
      else
        printf '%s\n' "$u" >> "$ctl/turns"
        ( echo '{"method":"turn/started","params":{"threadId":"'"$t"'","turn":{"id":"t-'"$u"'"}}}'; hold "$line"
          echo '{"method":"item/completed","params":{"threadId":"'"$t"'","item":{"type":"agentMessage","text":"feito"}}}'
          echo '{"method":"turn/completed","params":{"threadId":"'"$t"'","turn":{"id":"t-'"$u"'","status":"completed"}}}' ) &
      fi ;;
    *'"method":"thread/turns/list"'*)
      list=$(sed 's/.*/{"id":"t-&","items":[{"type":"userMessage","clientId":"&"}]}/' "$ctl/turns" | paste -sd, -)
      ok "$line" '{"data":['"$list"']}' ;;
    *'"method":"thread/revert"'*) ok "$line" '{"thread":{"id":"original"}}' ;;
    *'"method":"mcpServerStatus/list"'*) ok "$line" '{"data":[{"name":"caiu","runtimeStatus":"failed","tools":{},"toolsError":"timed out"}]}' ;;
  esac
done"#;

const OMP: &str = r#"case " $* " in *" --resume=copia "*) sid=copia ;; *) sid=original ;; esac
echo '{"type":"ready"}'
ok() { printf '{"id":"%s","type":"response","command":"x","success":true,"data":%s}\n' "$(field id "$1")" "$2"; }
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$ctl/asked"
  case "$line" in
    *'"type":"get_state"'*) printf '{"id":"%s","type":"response","command":"get_state","success":true,"data":{"sessionId":"%s","model":{"id":"m"}}}\n' "$(field id "$line")" "$sid" ;;
    *'"type":"get_entries"'*) ok "$line" '{"leafId":"e4","entries":[
{"type":"message","id":"e1","parentId":null,"message":{"role":"user","content":"um"}},{"type":"message","id":"e2","parentId":"e1","message":{"role":"assistant","content":"ok"}},{"type":"message","id":"e3","parentId":"e2","message":{"role":"user","content":"dois"}},{"type":"message","id":"e4","parentId":"e3","message":{"role":"assistant","content":"ok"}}]}' ;;
    *'"type":"fork"'*) sid=copia; ok "$line" '{"cancelled":false}' ;;
    *'"type":"prompt"'*) ok "$line" '{}'
      echo '{"type":"message_end","message":{"role":"assistant","model":"m","content":[{"type":"text","text":"feito"}],"usage":{"input":10,"output":1,"totalTokens":11}}}'
      echo '{"type":"agent_end","messages":[{"role":"assistant","stopReason":"stop"}],"isTerminal":true}'
      echo '{"type":"prompt_result","status":"completed"}'; echo '{"type":"session_settled"}' ;;
  esac
done"#;

struct Cli {
    dir: tempfile::TempDir,
    mgr: Manager,
    agent: AgentKind,
}

impl Cli {
    fn new(agent: AgentKind) -> Self {
        Self::with(agent, |body| body)
    }

    /// Com o script da CLI falsa trocado por `edit`.
    fn with(agent: AgentKind, edit: impl FnOnce(String) -> String) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("cwd")).unwrap();
        // O `get_entries` do Oh My Pi vai numa linha só, como a CLI manda.
        let body = match agent {
            AgentKind::ClaudeCode => CLAUDE.to_owned(),
            AgentKind::Codex => CODEX.to_owned(),
            _ => OMP.replace("[\n{", "[{"),
        };
        let script = format!("{HEAD}{}", edit(body)).replace("CTL", &av_fake_cli::sh_path(dir.path()));
        let cli = av_fake_cli::sh(&dir.path().join(agent.binary()), &script);
        let limits = Limits { live_sessions: 3, ..Limits::default() };
        let mgr = Manager::with_limits(Store::open(&dir.path().join("av.db")).unwrap(), HashMap::from([(agent, cli)]), limits).unwrap();
        Self { dir, mgr, agent }
    }

    /// Uma conversa parada, com uma mensagem por texto.
    async fn talk(&self, texts: &[&str]) -> Task {
        let spec: TaskSpec = serde_json::from_value(serde_json::json!({
            "agent": self.agent, "prompt": texts[0], "cwd": self.dir.path().join("cwd"), "autonomy": "full",
        }))
        .unwrap();
        let mut task = self.mgr.submit(spec).unwrap();
        task = self.settled(task.id, 1).await;
        for (i, text) in texts.iter().enumerate().skip(1) {
            self.mgr.send_message(task.id, (*text).into()).unwrap();
            task = self.settled(task.id, i as u32 + 1).await;
        }
        task
    }

    async fn settled(&self, id: Uuid, turns: u32) -> Task {
        until(&self.mgr, id, |t| t.turns == turns && t.status.is_settled()).await
    }

    fn lines(&self, file: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join(file)).unwrap_or_default().lines().map(String::from).collect()
    }

    fn asked(&self, what: &str) -> usize {
        self.lines("asked").iter().filter(|l| l.contains(what)).count()
    }

    /// O `seq` da mensagem do usuário com este texto.
    fn seq(&self, id: Uuid, wanted: &str) -> u64 {
        let events = self.mgr.events(id, None).unwrap();
        events.iter().rfind(|e| matches!(&e.kind, EventKind::UserMessage { text, .. } if text == wanted)).unwrap().seq
    }

    fn rewound(&self, id: Uuid) -> Vec<(u64, Vec<String>)> {
        let events = self.mgr.events(id, None).unwrap();
        events.into_iter().filter_map(|e| match e.kind { EventKind::Rewound { to, files } => Some((to, files)), _ => None }).collect()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pergunta_paralela_responde_no_meio_do_turno_e_nao_entra_na_conversa() {
    for agent in [AgentKind::ClaudeCode, AgentKind::Codex] {
        let s = Cli::new(agent);
        let id = s.talk(&["um"]).await.id;
        s.mgr.send_message(id, "espera".into()).unwrap();
        until(&s.mgr, id, |t| t.status == TaskStatus::Running).await;
        assert_eq!(s.mgr.ask_aside(id, "qual era a palavra?").await.unwrap(), "ABACATE", "{agent:?}");
        assert_eq!(s.mgr.get_task(id).unwrap().status, TaskStatus::Running, "{agent:?}: o turno segue");
        std::fs::write(s.dir.path().join("go"), "").unwrap();
        let task = s.settled(id, 2).await;
        assert_eq!((task.summary.as_deref(), task.session_id.as_deref()), (Some("feito"), Some("original")), "{agent:?}");
        let log = serde_json::to_string(&s.mgr.events(id, None).unwrap()).unwrap();
        assert!(!log.contains("ABACATE") && !log.contains("qual era"), "{agent:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn servidor_mcp_que_nao_conectou_aparece_com_o_motivo() {
    for agent in [AgentKind::ClaudeCode, AgentKind::Codex] {
        let s = Cli::new(agent);
        let id = s.talk(&["um"]).await.id;
        let servers = s.mgr.task_mcp(id).await.unwrap();
        assert_eq!((servers[0].name.as_str(), servers[0].error.as_deref()), ("caiu", Some("timed out")), "{agent:?}");
    }
    let s = Cli::new(AgentKind::Omp);
    let id = s.talk(&["um"]).await.id;
    assert!(s.mgr.task_mcp(id).await.is_err(), "a CLI que não informa recusa, em vez de dizer que está tudo certo");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn voltar_no_claude_desfaz_os_arquivos_antes_da_conversa_e_reabre_no_ponto() {
    let s = Cli::new(AgentKind::ClaudeCode);
    let id = s.talk(&["um", "dois", "três"]).await.id;
    let at = s.seq(id, "dois");
    let preview = s.mgr.rewind_preview(id, at).await.unwrap();
    assert_eq!((preview.text.as_str(), preview.files), ("dois", Some(vec!["/p/a.txt".to_owned()])));
    assert_eq!(s.asked("rewind_conversation"), 0, "a prévia não muda nada");
    assert_eq!(s.mgr.rewind(id, at, true).await.unwrap().text, "dois");
    assert_eq!(s.rewound(id), [(at, vec!["/p/a.txt".to_owned()])]);
    // O id que voltou é o que foi mandado com a mensagem.
    let asked = s.lines("asked");
    let sent = asked.iter().find(|l| l.contains(r#""type":"user""#) && l.contains("dois")).unwrap();
    let back = asked.iter().find(|l| l.contains("rewind_conversation")).unwrap();
    let uuid = serde_json::from_str::<serde_json::Value>(sent).unwrap()["uuid"].as_str().unwrap().to_owned();
    assert!(back.contains(&format!(r#""target_message_uuid":"{uuid}""#)), "{back}");
    let files = asked.iter().rposition(|l| l.contains("rewind_files")).unwrap();
    assert!(files < asked.iter().position(|l| l.contains("rewind_conversation")).unwrap());
    // As desfeitas não são mais um ponto de volta, e a conversa segue num processo novo.
    assert!(s.mgr.rewind(id, s.seq(id, "três"), false).await.is_err());
    let opens = s.lines("opens").len();
    s.mgr.send_message(id, "quatro".into()).unwrap();
    s.settled(id, 4).await;
    assert_eq!(s.lines("opens").len(), opens + 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn voltar_desmarca_a_volta_do_limite_e_repete_o_aviso_que_saiu_da_conversa() {
    let s = Cli::new(AgentKind::ClaudeCode);
    let head = s.dir.path().join("cwd/.git/HEAD");
    git2::Repository::init(s.dir.path().join("cwd")).unwrap();
    std::fs::write(&head, "ref: refs/heads/fix\n").unwrap();
    s.mgr.set_agent_helpers(av_core::manager::AgentHelpersPatch { resume_on_limit: Some(true), ..Default::default() }).unwrap();
    let id = s.talk(&["um"]).await.id;
    std::fs::write(&head, "ref: refs/heads/outra\n").unwrap();
    s.mgr.send_message(id, "estoura".into()).unwrap();
    assert!(s.settled(id, 2).await.limit_resume.is_some());
    s.mgr.rewind(id, s.seq(id, "estoura"), false).await.unwrap();
    assert!(s.mgr.get_task(id).unwrap().limit_resume.is_none());
    s.mgr.send_message(id, "reescrita".into()).unwrap();
    s.settled(id, 3).await;
    let told = s.lines("asked").into_iter().filter(|l| l.contains("era `fix`, agora é `outra`")).collect::<Vec<_>>();
    assert!(told.len() == 2 && told[1].contains("reescrita"), "{told:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn arquivos_que_nao_voltam_deixam_a_conversa_inteira() {
    let s = Cli::new(AgentKind::ClaudeCode);
    let id = s.talk(&["um", "dois"]).await.id;
    std::fs::write(s.dir.path().join("nega"), "").unwrap();
    let error = s.mgr.rewind(id, s.seq(id, "dois"), true).await.unwrap_err().to_string();
    assert!(error.contains("sem cópia dos arquivos"), "{error}");
    assert_eq!((s.asked("rewind_conversation"), s.rewound(id).len()), (0, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn voltar_no_codex_usa_o_turno_da_mensagem_e_nao_promete_arquivos() {
    let s = Cli::new(AgentKind::Codex);
    let id = s.talk(&["um", "dois"]).await.id;
    let at = s.seq(id, "dois");
    assert_eq!(s.mgr.rewind_preview(id, at).await.unwrap().files, None);
    assert!(s.mgr.rewind(id, at, true).await.is_err(), "sem o recurso, pedir os arquivos é recusado");
    s.mgr.rewind(id, at, false).await.unwrap();
    let second = s.lines("turns")[1].clone();
    assert_eq!(s.asked(&format!(r#""beforeTurnId":"t-{second}""#)), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn voltar_no_oh_my_pi_passa_a_tarefa_para_a_sessao_nova() {
    let s = Cli::new(AgentKind::Omp);
    let task = s.talk(&["um", "dois"]).await;
    assert_eq!(task.session_id.as_deref(), Some("original"));
    s.mgr.rewind(task.id, s.seq(task.id, "dois"), false).await.unwrap();
    // A cópia vai até a entrada anterior à mensagem, inclusive.
    assert_eq!(s.asked(r#""entryId":"e2""#), 1);
    assert_eq!(s.mgr.get_task(task.id).unwrap().session_id.as_deref(), Some("copia"));
    s.mgr.send_message(task.id, "três".into()).unwrap();
    s.settled(task.id, 3).await;
    assert!(s.lines("opens").iter().any(|l| l.contains("--resume=copia")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ramificar_abre_uma_copia_e_a_original_segue_na_sessao_dela() {
    for agent in [AgentKind::ClaudeCode, AgentKind::Codex, AgentKind::Omp] {
        let s = Cli::new(agent);
        let id = s.talk(&["um"]).await.id;
        let branch = s.mgr.fork_task(id, "outro caminho".into()).await.unwrap();
        let branch = s.settled(branch.id, 1).await;
        assert_eq!(branch.session_id.as_deref(), Some("copia"), "{agent:?}");
        assert_eq!(branch.meta.get("fork.task"), Some(&id.to_string()), "{agent:?}");
        // A segunda mensagem do ramo continua a cópia, sem copiar de novo.
        s.mgr.send_message(branch.id, "segue".into()).unwrap();
        assert_eq!(s.settled(branch.id, 2).await.session_id.as_deref(), Some("copia"), "{agent:?}");
        assert!(s.lines("opens").iter().filter(|l| l.contains("--fork-session")).count() <= 1, "{agent:?}");
        s.mgr.send_message(id, "volta".into()).unwrap();
        assert_eq!(s.settled(id, 2).await.session_id.as_deref(), Some("original"), "{agent:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn com_um_turno_em_andamento_nao_volta_nem_ramifica() {
    let s = Cli::new(AgentKind::ClaudeCode);
    let id = s.talk(&["um", "dois"]).await.id;
    let at = s.seq(id, "dois");
    s.mgr.send_message(id, "espera".into()).unwrap();
    until(&s.mgr, id, |t| t.status == TaskStatus::Running).await;
    assert!(s.mgr.rewind(id, at, false).await.is_err());
    assert!(s.mgr.fork_task(id, "x".into()).await.is_err());
    std::fs::write(s.dir.path().join("go"), "").unwrap();
    s.settled(id, 3).await;
    assert_eq!(s.asked("rewind_conversation"), 0);
}

#[tokio::test]
async fn sem_a_sessao_viva_o_app_nao_oferece_o_que_depende_dela() {
    let features = |sessions: usize| {
        let limits = Limits { live_sessions: sessions, ..Limits::default() };
        let mgr = Manager::with_limits(Store::in_memory().unwrap(), HashMap::new(), limits).unwrap();
        mgr.agents().into_iter().find(|a| a.kind == AgentKind::ClaudeCode).unwrap().features
    };

    for feature in [Feature::McpStatus, Feature::SideQuestion, Feature::RewindConversation, Feature::RewindFiles] {
        assert!(features(1).contains(&feature) && !features(0).contains(&feature), "{feature:?}");
    }
}

/// Quem pediu some no meio (a aba recarregou, e o servidor larga o pedido): a volta termina e fica no log.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn voltar_e_ramificar_terminam_mesmo_se_quem_pediu_desistir() {
    use std::time::Duration;
    async fn wait(ok: impl Fn() -> bool) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while !ok() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("a condição não chegou a tempo");
    }
    let c = Cli::with(AgentKind::Codex, |body| {
        let slow = "while [ -f \"$ctl/segura\" ]; do sleep 0.02; done; ok \"$line\"";
        body.replace("*'\"method\":\"thread/revert\"'*) ok \"$line\"", &format!("*'\"method\":\"thread/revert\"'*) {slow}"))
            .replace("case \"$line\" in *'\"ephemeral\":true'*)", "while [ -f \"$ctl/segura\" ]; do sleep 0.02; done; case \"$line\" in *'\"ephemeral\":true'*)")
    });
    let hold = c.dir.path().join("segura");
    let task = c.talk(&["um", "dois"]).await;
    let seq = c.mgr.events(task.id, None).unwrap().iter().filter(|e| matches!(e.kind, EventKind::UserMessage { .. })).nth(1).unwrap().seq;
    std::fs::write(&hold, "").unwrap();
    assert!(tokio::time::timeout(Duration::from_millis(500), c.mgr.rewind(task.id, seq, false)).await.is_err());
    std::fs::remove_file(&hold).unwrap();
    let rewound = || c.mgr.events(task.id, None).unwrap().iter().any(|e| matches!(e.kind, EventKind::Rewound { .. }));
    wait(rewound).await;
    wait(|| c.mgr.live_sessions() == 0).await;

    std::fs::write(&hold, "").unwrap();
    assert!(tokio::time::timeout(Duration::from_millis(500), c.mgr.fork_task(task.id, "outro".into())).await.is_err());
    std::fs::remove_file(&hold).unwrap();
    let copies = || c.mgr.list_tasks(10, None, &Default::default()).unwrap().into_iter().filter(|t| t.id != task.id).count();
    wait(|| copies() == 1).await;
    wait(|| c.mgr.list_live_sessions().iter().all(|l| l.task_id != task.id)).await;
}

/// O preset apagado não impede o ramo, e a recusa não deixa uma cópia da sessão na CLI.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ramificar_aceita_plugin_padrao_e_preset_apagado() {
    let c = Cli::new(AgentKind::Codex);
    let task = c.talk(&["um"]).await;
    c.mgr.set_default_plugins(std::sync::Arc::new(|_| vec!["fluxo".into()]));
    let with_plugin = c.mgr.submit(task.spec.clone()).unwrap();
    let with_plugin = c.settled(with_plugin.id, 1).await;
    assert_eq!(with_plugin.spec.plugin_tools, ["fluxo"]);
    let copy = c.mgr.fork_task(with_plugin.id, "outro".into()).await.unwrap();
    assert_eq!(c.settled(copy.id, 1).await.status, TaskStatus::Completed);

    let preset = c.mgr.create_preset(serde_json::from_value(serde_json::json!({ "name": "Meu", "agent": "codex", "autonomy": "full" })).unwrap()).unwrap();
    let from_preset = c.mgr.submit(TaskSpec { preset_id: Some(preset.id), ..task.spec.clone() }).unwrap();
    c.settled(from_preset.id, 1).await;
    c.mgr.delete_preset(preset.id).unwrap();
    let copy = c.mgr.fork_task(from_preset.id, "outro".into()).await.unwrap();
    assert_eq!(copy.spec.preset_id, None);
}
