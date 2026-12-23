use super::*;

const MAIN: &str = "aaaaaaaa-0000";
const CHILD: &str = "bbbbbbbb-1111";

fn translator(read_only: bool, ask: bool) -> Translator {
    let mut t = Translator::new(MAIN.into(), read_only, ask, HashMap::from([("M1".to_owned(), "gemini-x-high".to_owned())]));
    // A conversa vazia, parada.
    assert!(t.update(MAIN, &json!({ "status": "CASCADE_RUN_STATUS_IDLE", "fullyIdle": true })).is_empty());
    assert!(t.ready());
    t
}

fn state(status: &str, fully_idle: bool, steps: &[(u64, Value)]) -> Value {
    let mut u = json!({ "status": format!("CASCADE_RUN_STATUS_{status}"), "mainTrajectoryUpdate": { "stepsUpdate": {
        "indices": steps.iter().map(|(i, _)| i).collect::<Vec<_>>(), "steps": steps.iter().map(|(_, s)| s).collect::<Vec<_>>(),
    } } });
    // O JSON do protobuf omite o que é falso.
    if fully_idle {
        u["fullyIdle"] = json!(true);
    }
    u
}

fn running(steps: &[(u64, Value)]) -> Value {
    state("RUNNING", false, steps)
}

fn user() -> Value {
    json!({ "type": "CORTEX_STEP_TYPE_USER_INPUT", "status": "CORTEX_STEP_STATUS_DONE" })
}

fn says(status: &str, text: &str) -> Value {
    let mut step = json!({ "type": "CORTEX_STEP_TYPE_PLANNER_RESPONSE", "status": format!("CORTEX_STEP_STATUS_{status}"), "plannerResponse": { "response": text } });
    if status == "DONE" {
        step["metadata"]["modelUsage"] = json!({ "model": "M1", "inputTokens": "100", "outputTokens": "10", "cacheReadTokens": "50" });
    }
    step
}

fn tool(kind: &str, status: &str, name: &str, arguments: Value) -> Value {
    json!({ "type": format!("CORTEX_STEP_TYPE_{kind}"), "status": format!("CORTEX_STEP_STATUS_{status}"), "metadata": {
        "toolCall": { "name": name, "argumentsJson": arguments.to_string() }, "sourceTrajectoryStepInfo": { "trajectoryId": "tr" },
    } })
}

/// As linhas, sem o que não muda entre elas.
fn lines(acts: &[Act]) -> Vec<Value> {
    acts.iter().filter_map(|a| match a { Act::Line(v) => Some(v.clone()), _ => None }).collect()
}

fn kinds(acts: &[Act]) -> Vec<String> {
    lines(acts)
        .iter()
        .map(|l| l["hub"]["type"].as_str().or(l["step_update"]["step_type"].as_str()).or(l["event"].as_str()).unwrap_or_default().to_owned())
        .collect()
}

fn result(acts: &[Act]) -> Option<Value> {
    lines(acts).into_iter().find(|l| l["event"] == "result").map(|l| l["result"].clone())
}

#[test]
fn turno_simples_vira_texto_parcial_resposta_e_uso_por_modelo() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    assert!(t.update(MAIN, &running(&[(0, user())])).is_empty());
    let partial = t.update(MAIN, &running(&[(1, says("GENERATING", "pro"))]));
    assert_eq!(lines(&partial)[0]["step_update"]["text_delta"], "pro");
    let partial = t.update(MAIN, &running(&[(1, says("GENERATING", "pronto"))]));
    assert_eq!(lines(&partial)[0]["step_update"]["text_delta"], "nto");
    let done = t.update(MAIN, &running(&[(1, says("DONE", "pronto!"))]));
    assert_eq!(lines(&done)[0]["step_update"]["text"], "pronto!");
    // O mesmo passo de novo não repete nada.
    assert!(t.update(MAIN, &running(&[(1, says("DONE", "pronto!"))])).is_empty());
    let end = result(&t.update(MAIN, &state("IDLE", true, &[]))).unwrap();
    assert_eq!((&end["status"], &end["response"]), (&json!("SUCCESS"), &json!("pronto!")));
    assert_eq!(end["usage_by_model"]["gemini-x-high"]["input_tokens"], 100);
    assert_eq!(end["usage_by_model"]["gemini-x-high"]["cache_read_tokens"], 50);
}

#[test]
fn conversa_retomada_nao_repete_o_que_ja_estava_nela() {
    let mut t = Translator::new(MAIN.into(), false, false, HashMap::new());
    assert!(t.update(MAIN, &state("IDLE", true, &[(0, user()), (1, says("DONE", "antiga"))])).is_empty());
    t.sending(Sent::Turn);
    assert!(t.update(MAIN, &running(&[(1, says("DONE", "antiga")), (2, user())])).is_empty());
    let acts = t.update(MAIN, &state("IDLE", true, &[(3, says("DONE", "nova"))]));
    assert_eq!(kinds(&acts), ["agent_response", "result"]);
    assert_eq!(result(&acts).unwrap()["response"], "nova");
}

#[test]
fn parada_de_antes_da_mensagem_nao_fecha_o_turno_dela() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    assert!(t.update(MAIN, &state("IDLE", true, &[])).is_empty());
    assert!(t.stalled(), "aceita e não lida, a mensagem tem prazo");
    t.update(MAIN, &running(&[(0, user())]));
    assert!(!t.stalled());
    assert!(result(&t.update(MAIN, &state("IDLE", true, &[(1, says("DONE", "ok"))]))).is_some());
}

#[test]
fn mensagem_do_meio_do_turno_e_confirmada_uma_vez_quando_o_modelo_a_le() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    t.update(MAIN, &running(&[(0, user())]));
    t.sending(Sent::Steer("u1".into()));
    // O turno chega ao fim antes de ela ser lida: ele não fecha, porque o hub abre o seguinte sozinho.
    assert_eq!(kinds(&t.update(MAIN, &state("IDLE", true, &[(1, says("DONE", "a"))]))), ["agent_response"]);
    let read = t.update(MAIN, &running(&[(2, user())]));
    assert_eq!(lines(&read)[0]["hub"], json!({ "type": "steer_read", "uuid": "u1" }));
    assert!(t.update(MAIN, &running(&[(2, user())])).is_empty());
    assert_eq!(kinds(&t.update(MAIN, &state("IDLE", true, &[(3, says("DONE", "b"))]))), ["agent_response", "result"]);
}

#[test]
fn mensagem_que_ninguem_le_acaba_no_prazo_e_a_recusada_vira_erro() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    assert_eq!(kinds(&t.give_up()), ["result", "settled"]);
    t.sending(Sent::Turn);
    let end = result(&t.refused(&Sent::Turn, "sem login")).unwrap();
    assert_eq!((&end["status"], &end["error"]["message"]), (&json!("ERROR"), &json!("sem login")));
    // A do meio do turno recusada volta ao daemon, sem fechar nada.
    t.sending(Sent::Steer("u".into()));
    assert!(t.refused(&Sent::Steer("u".into()), "x").is_empty());
}

fn background(list: &[u64]) -> Value {
    let tasks: Vec<Value> = list.iter().map(|i| json!({ "taskSnapshot": { "taskId": format!("{MAIN}/task-{i}"), "toolName": "run_command", "description": "sleep 9" } })).collect();
    json!({ "indices": [0], "backgroundTasks": tasks })
}

#[test]
fn comando_em_segundo_plano_fecha_o_turno_e_abre_outro_quando_acaba() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    t.update(MAIN, &running(&[(0, user())]));
    let mut u = running(&[]);
    u["backgroundTasksUpdate"] = background(&[2]);
    assert_eq!(kinds(&t.update(MAIN, &u)), ["background"]);
    assert_eq!(kinds(&t.update(MAIN, &state("IDLE", false, &[(3, says("DONE", "deixei"))]))), ["agent_response", "result"]);
    // A lista esvazia antes de se saber se o agent volta: nada sai ainda.
    let empty = json!({ "status": "CASCADE_RUN_STATUS_IDLE", "backgroundTasksUpdate": {} });
    assert!(t.update(MAIN, &empty).is_empty());
    let back = t.update(MAIN, &running(&[]));
    assert_eq!(kinds(&back), ["task_ended", "background", "turn_started"]);
    assert_eq!(lines(&back)[0]["hub"]["status"], "completed");
    assert_eq!(kinds(&t.update(MAIN, &state("IDLE", true, &[(4, says("DONE", "acabou"))]))), ["agent_response", "result"]);
}

#[test]
fn comando_em_segundo_plano_parado_assenta_sem_abrir_turno() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    let mut u = running(&[(0, user())]);
    u["backgroundTasksUpdate"] = background(&[2]);
    t.update(MAIN, &u);
    t.update(MAIN, &state("IDLE", false, &[]));
    let stopped = t.update(MAIN, &json!({ "status": "CASCADE_RUN_STATUS_IDLE", "fullyIdle": true, "backgroundTasksUpdate": {} }));
    assert_eq!(kinds(&stopped), ["task_ended", "background"]);
    assert_eq!(lines(&stopped)[0]["hub"]["status"], "stopped");
}

#[test]
fn subagent_segura_o_turno_e_aparece_dentro_da_chamada_que_o_abriu() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    t.update(MAIN, &running(&[(0, user())]));
    let mut spawn = tool("INVOKE_SUBAGENT", "DONE", "invoke_subagent", json!({ "Prompt": "conte" }));
    spawn["invokeSubagent"] = json!({ "results": [{ "conversationId": CHILD }] });
    let opened = t.update(MAIN, &running(&[(2, spawn)]));
    assert!(opened.contains(&Act::Follow(CHILD.into())));
    assert_eq!(lines(&opened).iter().map(|l| l["step_update"]["state"].clone()).collect::<Vec<_>>(), ["ACTIVE"]);
    // O pai para para esperar: não é o fim do turno.
    assert!(t.update(MAIN, &state("IDLE", false, &[])).is_empty());
    let mut command = tool("RUN_COMMAND", "DONE", "run_command", json!({ "CommandLine": "ls" }));
    command["runCommand"] = json!({ "combinedOutput": { "full": "a.txt" } });
    let inside = lines(&t.update(CHILD, &running(&[(3, command)])))[0]["step_update"].clone();
    assert_eq!((&inside["call_id"], &inside["parent"], &inside["tool_info"]["output"]), (&json!("bbbbbbbb-step-3"), &json!("step-2"), &json!("a.txt")));
    let report = tool("GENERIC", "DONE", "send_message", json!({ "Message": "são 4" }));
    assert!(t.update(CHILD, &running(&[(4, report), (5, says("DONE", "Done."))])).is_empty());
    let ended = lines(&t.update(CHILD, &state("IDLE", true, &[])))[0]["step_update"].clone();
    assert_eq!((&ended["call_id"], &ended["state"], &ended["tool_info"]["output"]), (&json!("step-2"), &json!("DONE"), &json!("são 4")));
    t.update(MAIN, &running(&[]));
    // O gasto do subagent entra no do turno.
    let end = result(&t.update(MAIN, &state("IDLE", true, &[(6, says("DONE", "4"))]))).unwrap();
    assert_eq!(end["usage_by_model"]["gemini-x-high"]["input_tokens"], 200);
}

fn waiting(kind: &str, name: &str, wanted: Value) -> Value {
    let mut step = tool(kind, "WAITING", name, json!({}));
    step["requestedInteraction"] = wanted;
    step
}

fn allowed(t: &mut Translator, conversation: &str, index: u64, resource: Value) -> Value {
    let step = waiting("GENERIC", "x", json!({ "permission": { "resource": resource } }));
    let acts = t.update(conversation, &running(&[(index, step)]));
    let Some(Act::Answer { interaction, .. }) = acts.iter().find(|a| matches!(a, Act::Answer { .. })) else { panic!("sem resposta: {acts:?}") };
    interaction["permission"]["allow"].clone()
}

#[test]
fn permissao_segue_a_autonomia_tambem_no_subagent() {
    let command = json!({ "action": "command", "target": "rm x" });
    let own = json!({ "action": "mcp", "target": "agent_vision/changes" });
    let other = json!({ "action": "mcp", "target": "agent_vision_falso/apaga" });
    let mut full = translator(false, false);
    assert_eq!(allowed(&mut full, MAIN, 1, command.clone()), true);
    let mut read = translator(true, false);
    assert_eq!(allowed(&mut read, MAIN, 1, command.clone()), false);
    assert_eq!(allowed(&mut read, MAIN, 2, own), true);
    assert_eq!(allowed(&mut read, MAIN, 3, other), false);
    assert_eq!(allowed(&mut read, CHILD, 1, command), false);
}

#[test]
fn so_leitura_que_escreve_para_a_sessao() {
    for (conversation, kind) in [(MAIN, "RUN_COMMAND"), (CHILD, "CODE_ACTION")] {
        let mut t = translator(true, false);
        let acts = t.update(conversation, &running(&[(1, tool(kind, "DONE", "write_file", json!({})))]));
        assert_eq!(acts.iter().filter(|a| matches!(a, Act::Breach(_))).count(), 1, "{kind}");
        // Negado, ele falha, e a sessão segue.
        let acts = t.update(conversation, &running(&[(2, tool(kind, "ERROR", "write_file", json!({})))]));
        assert!(!acts.iter().any(|a| matches!(a, Act::Breach(_))), "{kind}");
    }
}

#[test]
fn pedido_desconhecido_para_o_turno() {
    let mut t = translator(false, false);
    let acts = t.update(MAIN, &running(&[(1, waiting("GENERIC", "x", json!({ "deploy": {} })))]));
    assert!(acts.contains(&Act::Stuck("deploy".into())), "{acts:?}");
}

fn ask(t: &mut Translator, multi: bool) -> Vec<Act> {
    let options = json!([{ "id": "1", "text": "azul" }, { "id": "2", "text": "verde" }]);
    let question = json!({ "question": "Cor?", "options": options, "isMultiSelect": multi });
    t.update(MAIN, &running(&[(1, waiting("ASK_QUESTION", "ask_question", json!({ "askQuestion": { "questions": [question] } })))]))
}

fn reply(multi: bool, response: Value) -> Value {
    let mut t = translator(false, true);
    let asked = lines(&ask(&mut t, multi));
    let hub = asked.iter().find(|l| l["hub"]["type"] == "question").unwrap()["hub"].clone();
    assert_eq!(hub["input"]["questions"][0]["options"][1]["label"], "verde");
    let Some(Act::Answer { interaction, .. }) = t.answer(hub["request_id"].as_str().unwrap(), &response) else { panic!("sem resposta") };
    // Vale a primeira.
    assert_eq!(t.answer(hub["request_id"].as_str().unwrap(), &response), None);
    interaction["askQuestion"]["responses"][0].clone()
}

#[test]
fn resposta_do_usuario_volta_como_opcao_ou_texto() {
    let allow = |answer: &str| json!({ "behavior": "allow", "updatedInput": { "answers": { "Cor?": answer } } });
    assert_eq!(reply(false, allow("verde"))["selectedOptionIds"], json!(["2"]));
    assert_eq!(reply(true, allow("azul, verde"))["selectedOptionIds"], json!(["1", "2"]));
    assert_eq!(reply(false, allow("roxo"))["writeInResponse"], "roxo");
    assert_eq!(reply(false, json!({ "behavior": "deny", "message": "siga" }))["writeInResponse"], "siga");
}

#[test]
fn pergunta_sem_quem_responda_e_cancelada_na_hora() {
    let mut t = translator(false, false);
    let acts = ask(&mut t, false);
    assert!(acts.iter().any(|a| matches!(a, Act::Answer { interaction, .. } if interaction["askQuestion"]["cancelled"] == true)), "{acts:?}");
    // Aberta, ela acaba com o cancelamento do turno.
    let mut t = translator(false, true);
    ask(&mut t, false);
    assert_eq!(kinds(&t.cancelling()), ["question_cancelled"]);
}

fn failure(message: &str, effect: &str) -> Value {
    json!({ "type": "CORTEX_STEP_TYPE_ERROR_MESSAGE", "status": "CORTEX_STEP_STATUS_DONE", "errorMessage": { "error": { "shortError": message }, "effect": effect } })
}

#[test]
fn nova_tentativa_avisa_e_so_a_falha_que_fica_acaba_em_erro() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    let retry = t.update(MAIN, &running(&[(0, user()), (1, failure("API error (attempt 2): caiu", "ERROR_EFFECT_RETRY_TRANSIENT"))]));
    assert_eq!(lines(&retry)[0]["hub"]["attempt"], 2);
    let end = result(&t.update(MAIN, &state("IDLE", true, &[(2, says("DONE", "voltei"))]))).unwrap();
    assert_eq!(end["status"], "SUCCESS");
    t.sending(Sent::Turn);
    let end = result(&t.update(MAIN, &state("IDLE", true, &[(3, user()), (4, failure("sem cota", ""))]))).unwrap();
    assert_eq!((&end["status"], &end["error"]["message"]), (&json!("ERROR"), &json!("sem cota")));
}

#[test]
fn cancelar_fecha_o_turno_como_cancelado() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    t.update(MAIN, &running(&[(0, user())]));
    t.cancelling();
    assert_eq!(result(&t.update(MAIN, &state("IDLE", true, &[]))).unwrap()["status"], "CANCELLED");
}

#[test]
fn quadros_do_stream_chegam_partidos_e_juntos() {
    let frame = |marks: u8, body: &str| [&[marks][..], &u32::try_from(body.len()).unwrap().to_be_bytes(), body.as_bytes()].concat();
    let bytes = [frame(0, r#"{"update":{"a":1}}"#), frame(2, "{}")].concat();
    let mut frames = Frames::default();
    frames.push(&bytes[..9]);
    assert!(frames.next().unwrap().is_none());
    frames.push(&bytes[9..]);
    assert_eq!(frames.next().unwrap(), Some((false, json!({ "update": { "a": 1 } }))));
    assert_eq!(frames.next().unwrap(), Some((true, json!({}))));
    assert!(frames.next().unwrap().is_none());
    frames.push(&[0, 0xff, 0xff, 0xff, 0xff]);
    assert!(frames.next().is_err());
}

#[test]
fn modelo_sai_do_catalogo_pelo_id_pelo_nome_e_pelo_esforco() {
    let model = |id: &str, label: &str| json!({ "modelId": id, "label": label });
    let models = [model("gemini-4-neon-high", "Gemini Neon (High)"), model("gemini-4-neon-low", "Gemini Neon (Low)"), model("orquestrador", "Orchestrator")];
    let pick = |wanted: &str, effort| pick_model(&models, wanted, effort).and_then(|m| m["modelId"].as_str());
    assert_eq!(pick("gemini-4-neon-high", None), Some("gemini-4-neon-high"));
    assert_eq!(pick("Gemini Neon (High)", Some("low")), Some("gemini-4-neon-low"));
    assert_eq!(pick("gemini-4-neon", Some("low")), Some("gemini-4-neon-low"));
    // O nome antigo, como fica no `settings.json` do usuário.
    assert_eq!(pick("Gemini 4 Neon (Low)", None), Some("gemini-4-neon-low"));
    // Sem a variante com o esforço, vale o modelo pedido.
    assert_eq!(pick("orquestrador", Some("low")), Some("orquestrador"));
    assert_eq!(pick("outro", None), None);
}

#[test]
fn toda_mensagem_leva_as_regras_do_so_leitura_e_as_do_usuario() {
    let mut session = Session { id: MAIN.into(), model: json!({ "model": "M1" }), read_only: true, deny: vec!["read_file(/segredo)".into()], workspace: Vec::new() };
    let grants = |body: &Value| body["cascadeConfig"]["plannerConfig"]["toolConfig"]["permissionConfig"]["effectiveGrants"].clone();
    for steer in [false, true] {
        let body = session.message(&json!({ "text": "oi" }), steer);
        assert_eq!(grants(&body), json!({ "allow": ["mcp(agent_vision/*)"], "deny": ["read_file(/segredo)", "command(*)", "write_file(*)"] }));
        assert_eq!(body["deliveryStrategy"].is_string(), steer);
    }
    session.read_only = false;
    assert_eq!(grants(&session.message(&json!({ "text": "oi" }), false))["deny"], json!(["read_file(/segredo)"]));
}

#[test]
fn imagem_vai_na_mensagem_e_a_pasta_do_anexo_fica_no_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.png");
    std::fs::write(&path, b"png").unwrap();
    let mut session = Session { id: MAIN.into(), model: Value::Null, read_only: false, deny: Vec::new(), workspace: Vec::new() };
    let line = json!({ "text": "veja", "images": [{ "path": path, "mime": "image/png" }], "dirs": [dir.path()] });
    assert_eq!(session.message(&line, true)["media"], json!([{ "mimeType": "image/png", "inlineData": "cG5n" }]));
    assert_eq!(session.message(&line, false)["cascadeConfig"]["dynamicWorkspaceUris"].as_array().unwrap().len(), 1);
}

#[test]
fn saida_grande_vem_do_arquivo_so_se_ele_for_de_uma_conversa() {
    let home = tempfile::tempdir().unwrap();
    let inside = home.path().join(".gemini/antigravity-cli/brain/c1");
    std::fs::create_dir_all(&inside).unwrap();
    std::fs::write(inside.join("output.txt"), "tudo").unwrap();
    std::fs::write(home.path().join("segredo"), "chave").unwrap();
    let output = |path: std::path::PathBuf| {
        let mut line = json!({ "step_update": { "tool_info": { "output": "{}", "output_uri": reqwest::Url::from_file_path(path).unwrap().as_str() } } });
        inline_output(&mut line, Some(home.path()));
        line["step_update"]["tool_info"].clone()
    };
    assert_eq!(output(inside.join("output.txt")), json!({ "output": "tudo" }));
    let outside = output(home.path().join("segredo"))["output"].as_str().unwrap().to_owned();
    assert!(outside.starts_with("A saída ficou em") && !outside.contains("chave"), "{outside}");
}
