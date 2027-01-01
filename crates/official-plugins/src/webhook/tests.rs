use super::*;
use crate::testing::{ask_configured, ask_daemon};

fn config(extra: Value) -> Value {
    let mut config = json!({
        "enabled": true, "url": "https://hooks.slack.com/x", "format": "text", "completed": true, "review": true, "failed": true,
        "cancelled": false, "subtasks": false, "projects": [], "labels": [],
    });
    config.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    config
}

fn brief(extra: Value) -> Value {
    let mut brief = json!({
        "id": "t1", "agent": "codex", "agent_label": "Codex", "title": "corrigir o login", "role": null, "prompt": "corrigir o login\nmais",
        "cwd": "/p", "projects": ["p1", "p2"], "labels": ["urgente"], "parent_id": null, "status": "completed", "failure": null,
        "cost_usd": 0.5, "summary": "feito", "branch": null,
    });
    brief.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    brief
}

fn change(seq: u64, from: &str, to: &str) -> Value {
    json!({ "seq": seq, "task_id": "t1", "kind": "status", "from_status": from, "to_status": to, "at": Utc::now().to_rfc3339() })
}

fn batch(changes: &[Value]) -> (&'static str, Value) {
    ("changes", json!({ "changes": changes, "next": changes.last().unwrap()["seq"], "reset": false }))
}

/// Uma sessão com o serviço respondendo `statuses` na ordem (depois, 200). Devolve as respostas do plugin e os textos mandados.
fn session(config: Value, task: Value, asked: &[(&str, Value)], statuses: &[u64]) -> (Vec<Value>, Vec<String>) {
    let (mut sent, mut statuses) = (Vec::new(), statuses.iter());
    let replies = ask_configured(&OFFICIAL, config, asked, |method, params| match method {
        "api" => {
            assert_eq!(params["path"], "/api/tasks/t1/brief");
            Ok(json!({ "status": 200, "body": task }))
        }
        "server/post" => {
            sent.push(params["body"].as_str().unwrap().to_owned());
            Ok(json!({ "status": statuses.next().unwrap_or(&200), "retry_after": null }))
        }
        other => panic!("{other}"),
    });
    (replies, sent)
}

#[test]
fn avisa_so_no_fim_e_respeita_as_escolhas() {
    let event = |from: &str, to: &str, extra: Value| event_of(&change(1, from, to), config(extra).as_object().unwrap());
    assert_eq!(event("running", "completed", json!({})), Some("completed"));
    assert_eq!(event("running", "review", json!({})), Some("review"));
    assert_eq!(event("waiting", "failed", json!({})), Some("failed"));
    // Já terminada antes, ainda trabalhando ou não escolhida.
    for (from, to) in [("completed", "completed"), ("review", "completed"), ("running", "waiting"), ("running", "blocked"), ("running", "cancelled")] {
        assert_eq!(event(from, to, json!({})), None, "{from} → {to}");
    }
    assert_eq!(event("running", "cancelled", json!({ "cancelled": true })), Some("cancelled"));
    assert_eq!(event_of(&json!({ "kind": "deleted", "to_status": "failed" }), config(json!({})).as_object().unwrap()), None);

    let passes = |task: Value, extra: Value| wanted(&brief(task), config(extra).as_object().unwrap());
    assert!(passes(json!({}), json!({})));
    assert!(!passes(json!({ "parent_id": "x" }), json!({})) && passes(json!({ "parent_id": "x" }), json!({ "subtasks": true })));
    assert!(passes(json!({}), json!({ "projects": ["p2"] })) && !passes(json!({}), json!({ "projects": ["/apagado"] })));
    assert!(passes(json!({}), json!({ "labels": ["infra", "urgente"] })) && !passes(json!({ "labels": [] }), json!({ "labels": ["urgente"] })));
}

#[test]
fn o_corpo_tem_o_texto_do_slack_e_do_discord_e_os_dados_da_tarefa() {
    let (kind, body) = payload("completed", &brief(json!({ "status": "running" })), "json");
    let value: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(kind, "application/json");
    assert_eq!(value["text"], "Tarefa do Codex concluiu: corrigir o login (US$ 0.50)\nfeito");
    assert_eq!(value["content"], value["text"]);
    assert_eq!((&value["event"], &value["task"]["id"], &value["task"]["status"]), (&json!("completed"), &json!("t1"), &json!("completed")));
    assert!(value["task"].get("agent_label").is_none(), "os campos são os de sempre");
    assert_eq!((&value["task"]["title"], &value["task"]["labels"], &value["task"]["parent_id"], &value["task"]["failure"]), (&json!("corrigir o login"), &json!(["urgente"]), &Value::Null, &Value::Null));
    let long = text("completed", &brief(json!({ "summary": "a".repeat(SUMMARY_CHARS + 1) })));
    assert!(long.ends_with("a…") && text("completed", &brief(json!({ "summary": "a".repeat(SUMMARY_CHARS) }))).ends_with('a'), "o corte aparece");
    let (kind, body) = payload("failed", &brief(json!({ "failure": "rate_limit", "cost_usd": null, "summary": null })), "text");
    assert_eq!((kind, body.as_str()), ("text/plain; charset=utf-8", "Tarefa do Codex falhou: corrigir o login [causa: limite de uso]"));
}

#[test]
fn o_lote_repetido_nao_avisa_duas_vezes_e_desligado_so_passa() {
    let asked = [batch(&[change(5, "running", "completed")]), batch(&[change(5, "running", "completed"), change(6, "running", "failed")])];
    let (replies, sent) = session(config(json!({})), brief(json!({ "status": "failed" })), &asked, &[]);
    assert_eq!(replies, [json!({}), json!({})]);
    assert_eq!(sent.len(), 2, "{sent:?}");
    let (replies, sent) = session(config(json!({ "enabled": false })), brief(json!({})), &asked, &[]);
    assert_eq!((replies.len(), sent.len()), (2, 0));
    let mut old = change(5, "running", "completed");
    old["at"] = json!((Utc::now() - chrono::Duration::hours(25)).to_rfc3339());
    assert!(session(config(json!({})), brief(json!({})), &[batch(&[old])], &[]).1.is_empty(), "mudança velha");
}

#[test]
fn a_tarefa_que_nao_deu_para_ler_agora_ainda_e_avisada() {
    let go = |status: u64| {
        let (mut sent, mut reads) = (0, 0);
        let lot = batch(&[change(5, "running", "completed")]);
        let replies = ask_configured(&OFFICIAL, config(json!({})), &[lot.clone(), lot], |method, _| Ok(match method {
            "api" => {
                reads += 1;
                if reads == 1 { json!({ "status": status, "body": null }) } else { json!({ "status": 200, "body": brief(json!({})) }) }
            }
            "server/post" => {
                sent += 1;
                json!({ "status": 200 })
            }
            _ => json!({}),
        }));
        (replies, sent)
    };
    assert_eq!(go(500), (vec![json!({ "confirmed": 4 }), json!({})], 1), "o banco ocupado");
    assert_eq!(go(404), (vec![json!({}), json!({})], 0), "a tarefa apagada");
}

#[test]
fn a_falha_de_quem_voltou_a_trabalhar_nao_avisa() {
    let failed = change(1, "running", "failed");
    let count = |status: &str, changes: &[Value]| session(config(json!({})), brief(json!({ "status": status })), &[batch(changes)], &[]).1.len();
    assert_eq!(count("running", std::slice::from_ref(&failed)), 0, "já voltou");
    assert_eq!(count("completed", &[failed.clone(), change(2, "failed", "queued"), change(3, "running", "completed")]), 1, "só o fim de verdade");
    assert_eq!(count("failed", &[failed]), 1);
}

/// As tentativas, com os tempos curtos.
fn attempts(statuses: &[u64], pace: Pace, rounds: usize) -> (Vec<Value>, usize) {
    // O plugin é montado aqui para trocar os tempos.
    static PACE: Mutex<Option<Pace>> = Mutex::new(None);
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    *PACE.lock().unwrap() = Some(pace);
    const QUICK: Official = Official {
        run: |input, output| {
            let pace = PACE.lock().unwrap().clone().unwrap();
            av_plugin_sdk::run_with(Webhook { pace, ..Webhook::default() }, input, output)
        },
        ..OFFICIAL
    };
    static OFFICIAL_QUICK: Official = QUICK;
    let (mut sent, mut statuses) = (0, statuses.iter());
    let asked = vec![batch(&[change(1, "running", "waiting"), change(2, "running", "completed"), change(3, "waiting", "completed")]); rounds];
    let replies = ask_configured(&OFFICIAL_QUICK, config(json!({})), &asked, |method, _| Ok(match method {
        "api" => {
            // O tempo de um pedido de verdade: sem ele, os lotes voltariam todos antes da hora da nova tentativa.
            std::thread::sleep(Duration::from_millis(60));
            json!({ "status": 200, "body": brief(json!({})) })
        }
        _ => {
            sent += 1;
            json!({ "status": statuses.next().unwrap_or(&200), "retry_after": 0 })
        }
    }));
    (replies, sent)
}

#[test]
fn tenta_tres_vezes_e_o_que_nao_cabe_no_lote_fica_para_o_proximo() {
    let quick = Pace { delays: [Duration::from_millis(5), Duration::from_millis(10)], ..Pace::default() };
    assert_eq!(attempts(&[500, 429, 200], quick.clone(), 1), (vec![json!({})], 4), "o primeiro na terceira tentativa, e o seguinte");
    assert_eq!(attempts(&[503; 3], quick.clone(), 1).1, 4, "três e desiste");
    assert_eq!(attempts(&[404], quick, 1).1, 2, "404 não se repete");
    // O lote acaba antes da segunda tentativa: responde até onde foi, e o mesmo aviso continua dali.
    let short = Pace { delays: [Duration::from_millis(300), Duration::from_millis(5)], batch: Duration::from_millis(200), ..Pace::default() };
    let (replies, sent) = attempts(&[500], short, 12);
    assert_eq!(replies[0], json!({ "confirmed": 1 }));
    assert_eq!((replies.last().unwrap(), sent), (&json!({}), 3));
}

#[test]
fn testar_manda_um_exemplo_com_o_que_esta_na_tela() {
    let go = |url: &str, status: u64| ask_daemon(&OFFICIAL, "account/test", json!({ "config": config(json!({ "url": url })) }), |method, params| {
        assert_eq!((method, params["config"]["url"].as_str()), ("server/post", Some(url)));
        assert!(params["body"].as_str().unwrap().contains("o webhook funciona"));
        Ok(json!({ "status": status }))
    });
    assert!(go("https://a.b/c", 204)["note"].is_string());
    assert!(go("https://a.b/c", 404)["error"]["message"].as_str().unwrap().contains("404"));
    let refused = ask_daemon(&OFFICIAL, "account/test", json!({ "config": { "url": "ftp://x" } }), |_, _| panic!("não chega a mandar"));
    assert_eq!(refused["error"]["code"], codes::INVALID);
}

#[test]
fn ligado_sem_endereco_a_configuracao_e_recusada() {
    let check = |change: Value| ask_daemon(&OFFICIAL, "config/check", json!({ "config": config(change) }), |_, _| panic!("não sai da máquina"));
    assert_eq!(check(json!({ "url": "" }))["error"]["code"], codes::INVALID);
    assert_eq!(check(json!({ "url": "", "enabled": false })), json!({}));
    assert_eq!(check(json!({})), json!({}));
}

fn wait(kind: &str, id: Value, extra: Value) -> Value {
    let mut wait = json!({ "kind": kind, "id": id, "who": "Vigia", "title": "corrigir o login", "text": null, "tool": null });
    wait.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    wait
}

fn waiting(seq: u64, kind: &str, id: &str) -> Value {
    json!({ "seq": seq, "task_id": "t1", "kind": "waiting", "from_status": null, "to_status": null, "at": Utc::now().to_rfc3339(), "wait": { "kind": kind, "id": id } })
}

#[test]
fn o_que_espera_o_usuario_vem_desligado_e_so_avisa_enquanto_espera() {
    let lot = [batch(&[waiting(5, "question", "1"), waiting(6, "permission", "r1"), waiting(7, "approval", "a1")])];
    let task = |waits: Value| brief(json!({ "status": "running", "waits": waits }));
    let all = json!([
        wait("question", json!("1"), json!({ "text": "Mesclo agora?" })),
        wait("permission", json!("r1"), json!({ "tool": "Bash" })),
        wait("approval", json!("a1"), json!({ "who": "Assistente", "tool": "mesclar o trabalho de uma tarefa" })),
    ]);
    let on = json!({ "question": true, "permission": true, "approval": true });
    let defaults: Value = serde_json::from_str(OFFICIAL.schema).unwrap();
    for key in WAITS {
        assert_eq!(defaults["fields"].as_array().unwrap().iter().find(|f| f["key"] == key).unwrap()["default"], json!(false), "{key}");
    }
    assert!(session(config(json!({})), task(all.clone()), &lot, &[]).1.is_empty(), "desligados");
    assert_eq!(session(config(on.clone()), task(all.clone()), &lot, &[]).1, [
        "Vigia perguntou: corrigir o login\nMesclo agora?",
        "Vigia pede permissão para usar Bash: corrigir o login",
        "Assistente pede a sua aprovação para mesclar o trabalho de uma tarefa: corrigir o login",
    ]);
    // Cada um tem a própria opção, e os filtros valem.
    assert_eq!(session(config(json!({ "approval": true })), task(all.clone()), &lot, &[]).1.len(), 1);
    assert!(session(config(json!({ "approval": true, "labels": ["outra"] })), task(all.clone()), &lot, &[]).1.is_empty());
    // Respondida a 1, a 2 continua aberta: só ela avisa.
    let next = [batch(&[waiting(5, "question", "1"), waiting(6, "question", "2")])];
    let left = task(json!([wait("question", json!("2"), json!({ "text": "E a outra?" }))]));
    assert_eq!(session(config(on), left, &next, &[]).1, ["Vigia perguntou: corrigir o login\nE a outra?"]);
}

#[test]
fn o_corpo_da_espera_nao_leva_o_pedido_a_pasta_nem_o_resumo() {
    let task = brief(json!({ "status": "running", "prompt": "use a senha", "cwd": "/segredo", "summary": "rodei rm" }));
    let (kind, body) = wait_payload("approval", &task, &wait("approval", json!("a1"), json!({ "tool": "rodar um workflow" })), "json");
    let value: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(kind, "application/json");
    assert_eq!(value, json!({
        "text": "Vigia pede a sua aprovação para rodar um workflow: corrigir o login",
        "content": "Vigia pede a sua aprovação para rodar um workflow: corrigir o login",
        "event": "approval",
        "task": { "id": "t1", "agent": "codex", "title": "corrigir o login", "labels": ["urgente"], "parent_id": null, "status": "running" },
        "ask": { "who": "Vigia", "text": null, "tool": "rodar um workflow" },
    }));
}

#[test]
fn o_turno_que_acaba_perguntando_avisa_uma_vez() {
    let lot = [batch(&[change(5, "running", "completed")])];
    let asked = brief(json!({ "waits": [wait("question", Value::Null, json!({ "text": "Mesclo agora?" }))] }));
    let question = "Vigia perguntou: corrigir o login\nMesclo agora?";
    assert_eq!(session(config(json!({ "question": true })), asked.clone(), &lot, &[]).1, [question]);
    assert_eq!(session(config(json!({ "question": true, "completed": false })), asked.clone(), &lot, &[]).1, [question]);
    // Sem a opção, o fim é o de sempre. E o fim que não pergunta não muda com ela.
    assert_eq!(session(config(json!({})), asked, &lot, &[]).1, ["Tarefa do Codex concluiu: corrigir o login (US$ 0.50)\nfeito"]);
    let plain = brief(json!({ "waits": [] }));
    assert_eq!(session(config(json!({ "question": true })), plain.clone(), &lot, &[]).1.len(), 1);
    assert!(session(config(json!({ "question": true, "completed": false })), plain, &lot, &[]).1.is_empty());
}

#[test]
fn respondida_entre_duas_tentativas_ela_nao_avisa() {
    let (mut reads, mut sent) = (0, 0);
    let replies = ask_configured(&OFFICIAL, config(json!({ "question": true })), &[batch(&[waiting(5, "question", "1")])], |method, _| Ok(match method {
        "api" => {
            reads += 1;
            let waits = if reads == 1 { json!([wait("question", json!("1"), json!({}))]) } else { json!([]) };
            json!({ "status": 200, "body": brief(json!({ "waits": waits })) })
        }
        _ => {
            sent += 1;
            json!({ "status": 500 })
        }
    }));
    assert_eq!((replies, reads, sent), (vec![json!({})], 2, 1));
}
