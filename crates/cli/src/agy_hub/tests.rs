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
fn raciocinio_sai_aos_pedacos_e_fecha_antes_da_resposta() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    t.update(MAIN, &running(&[(0, user())]));
    let thinks = |status: &str, thought: &str, text: &str| {
        let mut step = says(status, text);
        step["plannerResponse"]["thinking"] = json!(thought);
        step
    };
    let mut read = |step: Value| -> Vec<(String, String)> {
        lines(&t.update(MAIN, &running(&[(1, step)]))).iter().map(|l| {
            let l = &l["step_update"];
            (l["step_type"].as_str().unwrap().to_owned(), l["text"].as_str().or(l["text_delta"].as_str()).unwrap_or_default().to_owned())
        }).collect()
    };
    let line = |kind: &str, text: &str| (kind.to_owned(), text.to_owned());
    assert_eq!(read(thinks("GENERATING", "Vou", "")), [line("agent_thinking", "Vou")]);
    assert_eq!(read(thinks("GENERATING", "Vou ler", "")), [line("agent_thinking", " ler")]);
    assert_eq!(read(thinks("GENERATING", "Vou ler", "")), []);
    assert_eq!(read(thinks("GENERATING", "Vou ler", "o")), [line("agent_thinking", "Vou ler"), line("agent_response", "o")]);
    assert_eq!(read(thinks("DONE", "Vou ler", "ok")), [line("agent_response", "ok")]);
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
    let acts = t.give_up();
    assert_eq!(kinds(&acts), ["result", "settled"]);
    assert_eq!(result(&acts).unwrap()["status"], "ERROR", "sem resposta não é sucesso");
    // A do meio do turno que chega depois do fim dele também tem prazo, e o usuário fica sabendo.
    t.sending(Sent::Steer("u0".into()));
    assert!(t.stalled());
    assert_eq!(kinds(&t.give_up()), ["error", "settled"]);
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
    // Sem a conversa dele ainda, a linha espera.
    assert!(t.update(MAIN, &running(&[(2, tool("GENERIC", "GENERATING", "invoke_subagent", json!({ "Prompt": "conte" })))])).is_empty());
    let mut spawn = tool("INVOKE_SUBAGENT", "DONE", "invoke_subagent", json!({ "Prompt": "conte" }));
    spawn["invokeSubagent"] = json!({ "results": [{ "conversationId": CHILD }] });
    let opened = t.update(MAIN, &running(&[(2, spawn)]));
    assert!(opened.contains(&Act::Follow(CHILD.into())));
    assert_eq!(lines(&opened).iter().map(|l| l["step_update"]["state"].clone()).collect::<Vec<_>>(), ["ACTIVE"]);
    // É por aqui que o app acha a conversa dele.
    assert_eq!(lines(&opened)[0]["step_update"]["tool_info"]["parameters"]["conversationIds"], json!([CHILD]));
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
        // Encerrado depois de começar, ou ainda rodando em segundo plano, também passou do bloqueio.
        let mut ran = tool("RUN_COMMAND", "ERROR", "run_command", json!({}));
        ran["runCommand"]["exitCode"] = json!(1);
        let mut detached = tool("GENERIC", "RUNNING", "run_command", json!({}));
        detached["taskDetails"] = json!({ "id": "x/task-9" });
        for (index, step) in [(8, ran), (9, detached)] {
            assert!(t.update(conversation, &running(&[(index, step)])).iter().any(|a| matches!(a, Act::Breach(_))), "{kind} {index}");
        }
        // Negado, ele falha, e a sessão segue.
        let acts = t.update(conversation, &running(&[(2, tool(kind, "ERROR", "write_file", json!({})))]));
        assert!(!acts.iter().any(|a| matches!(a, Act::Breach(_))), "{kind}");
    }
}

#[test]
fn pedido_desconhecido_para_o_turno() {
    let mut t = translator(false, false);
    let acts = t.update(MAIN, &running(&[(1, waiting("GENERIC", "x", json!({ "deploy": {} })))]));
    let Some(Act::Stuck(reason)) = acts.iter().find(|a| matches!(a, Act::Stuck(_))) else { panic!("{acts:?}") };
    assert!(reason.contains("deploy"));
    // Parado pela ponte, o turno falha com o motivo: ninguém cancelou.
    assert!(t.failing(reason));
    t.cancelling();
    let end = result(&t.update(MAIN, &state("IDLE", true, &[]))).unwrap();
    assert_eq!((&end["status"], &end["error"]["message"]), (&json!("ERROR"), &json!(reason)));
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
    let pick = |wanted: &str, effort| pick_model(&models, wanted, effort, None).and_then(|m| m["modelId"].as_str());
    assert_eq!(pick("gemini-4-neon-high", None), Some("gemini-4-neon-high"));
    assert_eq!(pick("Gemini Neon (High)", Some("low")), Some("gemini-4-neon-low"));
    assert_eq!(pick("gemini-4-neon", Some("low")), Some("gemini-4-neon-low"));
    // O nome antigo, como fica no `settings.json` do usuário.
    assert_eq!(pick("Gemini 4 Neon (Low)", None), Some("gemini-4-neon-low"));
    // Sem a variante com o esforço, vale o modelo pedido.
    assert_eq!(pick("orquestrador", Some("low")), Some("orquestrador"));
    assert_eq!(pick("outro", None), None);
    // Só a família: o padrão geral, se for dela; senão, o `medium`; sem ele, a primeira variante.
    let models: Vec<Value> = ["neon-high", "neon-medium", "helium-high", "helium-medium", "xenon-low"].map(|id| model(id, id)).into();
    let pick = |wanted: &str| pick_model(&models, wanted, None, Some("neon-high")).and_then(|m| m["modelId"].as_str());
    assert_eq!((pick("neon"), pick("helium"), pick("xenon")), (Some("neon-high"), Some("helium-medium"), Some("xenon-low")));
}

#[test]
fn toda_mensagem_leva_as_regras_do_so_leitura_e_as_do_usuario() {
    let mut session = Session { id: MAIN.into(), model: json!({ "model": "M1" }), models: Default::default(), read_only: true, deny: vec!["read_file(/segredo)".into()], workspace: Vec::new(), compact_at: None };
    let grants = |body: &Value| body["cascadeConfig"]["plannerConfig"]["toolConfig"]["permissionConfig"]["effectiveGrants"].clone();
    let command = |body: &Value| body["cascadeConfig"]["plannerConfig"]["toolConfig"]["runCommand"].clone();
    for steer in [false, true] {
        let body = session.message(&json!({ "text": "oi" }), steer, None);
        assert_eq!(grants(&body), json!({ "allow": ["mcp(agent_vision/*)"], "deny": ["read_file(/segredo)", "command(*)", "write_file(*)"] }));
        assert_eq!(body["deliveryStrategy"].is_string(), steer);
        assert_eq!(command(&body), Value::Null);
    }
    session.read_only = false;
    let body = session.message(&json!({ "text": "oi" }), false, None);
    assert_eq!(grants(&body)["deny"], json!(["read_file(/segredo)"]));
    // O acesso total não herda a sandbox da configuração do usuário.
    assert_eq!(command(&body), json!({ "enableTerminalSandbox": false }));
}

#[test]
fn imagem_vai_na_mensagem_e_a_pasta_do_anexo_fica_no_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.png");
    std::fs::write(&path, b"png").unwrap();
    let mut session = Session { id: MAIN.into(), model: Value::Null, models: Default::default(), read_only: false, deny: Vec::new(), workspace: Vec::new(), compact_at: None };
    let line = json!({ "text": "veja", "images": [{ "path": path, "mime": "image/png" }], "dirs": [dir.path()] });
    assert_eq!(session.message(&line, true, None)["media"], json!([{ "mimeType": "image/png", "inlineData": "cG5n" }]));
    assert_eq!(session.message(&line, false, None)["cascadeConfig"]["dynamicWorkspaceUris"].as_array().unwrap().len(), 1);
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

#[test]
fn passo_que_pede_outra_permissao_e_respondido_de_novo() {
    let mut t = translator(false, false);
    let wants = |path: &str| waiting("CODE_ACTION", "write_file", json!({ "filePermission": { "absolutePathUri": path } }));
    let answers = |acts: &[Act]| acts.iter().filter(|a| matches!(a, Act::Answer { .. })).count();
    assert_eq!(answers(&t.update(MAIN, &running(&[(1, wants("a"))]))), 1);
    assert_eq!(answers(&t.update(MAIN, &running(&[(1, wants("a"))]))), 0, "o mesmo pedido repetido");
    assert_eq!(answers(&t.update(MAIN, &running(&[(1, wants("b"))]))), 1);
    // O mesmo pedido, depois de o passo ter andado.
    t.update(MAIN, &running(&[(1, tool("CODE_ACTION", "RUNNING", "write_file", json!({})))]));
    assert_eq!(answers(&t.update(MAIN, &running(&[(1, wants("b"))]))), 1);
}

fn spawned(t: &mut Translator) -> Vec<Act> {
    let mut spawn = tool("INVOKE_SUBAGENT", "DONE", "invoke_subagent", json!({}));
    spawn["invokeSubagent"] = json!({ "results": [{ "conversationId": CHILD }] });
    t.update(MAIN, &running(&[(2, spawn)]))
}

#[test]
fn subagent_que_falha_mostra_o_motivo_na_chamada() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    spawned(&mut t);
    // A falha dele não é a do turno, nem um aviso de nova tentativa da tarefa.
    assert!(t.update(CHILD, &running(&[(1, failure("sem cota", ""))])).is_empty());
    let call = lines(&t.update(CHILD, &state("IDLE", true, &[])))[0]["step_update"].clone();
    assert_eq!((&call["state"], &call["tool_info"]["error"]["message"]), (&json!("ERROR"), &json!("sem cota")));
    // O que se recupera não falha.
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    spawned(&mut t);
    t.update(CHILD, &running(&[(1, failure("caiu", "ERROR_EFFECT_RETRY_TRANSIENT")), (2, says("DONE", "4"))]));
    let call = lines(&t.update(CHILD, &state("IDLE", true, &[])))[0]["step_update"].clone();
    assert_eq!((&call["state"], &call["tool_info"]["output"]), (&json!("DONE"), &json!("4")));
}

#[test]
fn cancelar_esperando_o_segundo_plano_encerra_a_chamada_do_subagent() {
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    t.update(MAIN, &running(&[(0, user())]));
    spawned(&mut t);
    let mut u = state("IDLE", false, &[]);
    u["backgroundTasksUpdate"] = background(&[3]);
    assert!(result(&t.update(MAIN, &u)).is_some(), "o turno fecha com o comando em segundo plano");
    t.cancelling();
    let stopped = t.update(MAIN, &json!({ "status": "CASCADE_RUN_STATUS_IDLE", "fullyIdle": true, "backgroundTasksUpdate": {} }));
    assert_eq!(kinds(&stopped), ["task_ended", "background", "tool"]);
    assert_eq!(lines(&stopped)[2]["step_update"]["state"], "ERROR");
    assert!(!t.follows(CHILD));
}

#[test]
fn linha_sem_ferramenta_passa_igual() {
    let mut line = json!({ "event": "result", "result": {} });
    inline_output(&mut line, None);
    assert_eq!(line, json!({ "event": "result", "result": {} }));
}

/// A ponte inteira contra um hub falso: HTTP e quadros do Connect de verdade, sem o `agy`.
mod bridge {
    use super::*;
    use axum::body::{Body, Bytes};
    use axum::extract::{Path as Param, State};
    use axum::http::{HeaderMap, StatusCode};
    use axum::response::{IntoResponse, Response};
    use tokio::io::AsyncWriteExt;

    const TOKEN: &str = "segredo-do-hub";

    #[derive(Clone, Default)]
    struct Fake {
        calls: Arc<Mutex<Vec<(String, Value)>>>,
        streams: Arc<Mutex<HashMap<String, mpsc::UnboundedSender<Value>>>>,
        /// Métodos (ou conversas, no stream) que o hub recusa.
        refused: Arc<Mutex<Vec<String>>>,
        /// O que o hub responde a um método, pela conversa pedida; sem isto, `{}`.
        answers: Arc<Mutex<HashMap<(String, String), Value>>>,
    }

    async fn serve_call(State(fake): State<Fake>, Param(method): Param<String>, headers: HeaderMap, body: Bytes) -> Response {
        if headers.get("x-codeium-csrf-token").is_none_or(|t| t != TOKEN) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        let streaming = method == "StreamAgentStateUpdates";
        let body: Value = serde_json::from_slice(if streaming { &body[5..] } else { &body }).unwrap();
        let name = if streaming { body["conversationId"].as_str().unwrap().to_owned() } else { method.clone() };
        let about = ["cascadeId", "sourceCascadeId"].iter().find_map(|k| body[*k].as_str()).unwrap_or_default().to_owned();
        let answer = fake.answers.lock().unwrap().get(&(name.clone(), about)).cloned();
        fake.calls.lock().unwrap().push((if streaming { format!("stream {name}") } else { method }, body));
        if fake.refused.lock().unwrap().contains(&name) {
            return (StatusCode::INTERNAL_SERVER_ERROR, r#"{"message":"recusado"}"#).into_response();
        }
        if !streaming {
            return answer.unwrap_or_else(|| json!({})).to_string().into_response();
        }
        let (tx, rx) = mpsc::unbounded_channel::<Value>();
        if name == MAIN {
            tx.send(state("IDLE", true, &[])).unwrap();
        }
        fake.streams.lock().unwrap().insert(name, tx);
        Body::from_stream(futures_util::stream::unfold(rx, |mut rx| async {
            let frame = json!({ "update": rx.recv().await? }).to_string();
            let bytes = [&[0u8][..], &u32::try_from(frame.len()).unwrap().to_be_bytes(), frame.as_bytes()].concat();
            Some((Ok::<_, std::io::Error>(bytes), rx))
        }))
        .into_response()
    }

    fn plan_command() -> Value {
        json!({ "name": "plan", "modelFacingText": "planeje", "type": "SLASH_COMMAND_TYPE_SYSTEM" })
    }

    struct Scene {
        fake: Fake,
        input: tokio::io::DuplexStream,
        out: mpsc::UnboundedReceiver<Value>,
        exit: Option<tokio::sync::oneshot::Sender<String>>,
        task: tokio::task::JoinHandle<anyhow::Result<()>>,
    }

    impl Fake {
        async fn hub(&self, token: &str) -> Hub {
            let app = axum::Router::new().route(&format!("/{SERVICE}/{{method}}"), axum::routing::post(serve_call)).with_state(self.clone());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await });
            Hub { http: reqwest::Client::builder().no_proxy().build().unwrap(), base, token: token.into() }
        }
    }

    impl Scene {
        async fn open(read_only: bool, token: &str) -> Self {
            let fake = Fake::default();
            let commands = json!({ "commands": [{ "info": plan_command(), "description": "Planeja" }, { "info": { "name": "compact" } }] });
            fake.answers.lock().unwrap().insert(("GetSlashCommands".into(), String::new()), commands);
            let hub = fake.hub(token).await;
            let model = |id: &str, model: &str| json!({ "modelId": id, "modelOrAlias": { "model": model } });
            let config = json!({ "clientModelConfigs": [model("neon-low", "M1"), model("neon-high", "M2")] });
            let models = std::sync::Arc::new(Models { config, wanted: Some("neon-low".into()), default: None });
            let session = Session { id: MAIN.into(), model: json!({ "model": "M1" }), models, read_only, deny: Vec::new(), workspace: Vec::new(), compact_at: None };
            let (input, theirs) = tokio::io::duplex(1 << 16);
            let (tx, out) = mpsc::unbounded_channel();
            let (exit, exited) = tokio::sync::oneshot::channel::<String>();
            let translator = Translator::new(MAIN.into(), read_only, false, HashMap::new());
            let exited = async move {
                match exited.await {
                    Ok(how) => how,
                    Err(_) => std::future::pending().await,
                }
            };
            let task = tokio::spawn(talk(hub, session, translator, BufReader::new(theirs), tx, exited));
            Self { fake, input, out, exit: Some(exit), task }
        }

        async fn ready(read_only: bool) -> Self {
            let mut s = Self::open(read_only, TOKEN).await;
            assert_eq!(s.hub("ready").await["error"], Value::Null);
            s
        }

        async fn send(&mut self, line: Value) {
            self.input.write_all(format!("{line}\n").as_bytes()).await.unwrap();
        }

        async fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    let line = self.out.recv().await.expect("a ponte saiu antes");
                    if wanted(&line) {
                        return line;
                    }
                }
            })
            .await
            .expect("a linha não chegou")
        }

        async fn hub(&mut self, kind: &str) -> Value {
            self.until(|l| l["hub"]["type"] == kind).await["hub"].clone()
        }

        async fn result(&mut self) -> Value {
            self.until(|l| l["event"] == "result").await["result"].clone()
        }

        /// Espera o hub receber a chamada pela enésima vez e devolve o corpo dela.
        async fn called(&self, method: &str, times: usize) -> Value {
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    let found = self.fake.calls.lock().unwrap().iter().filter(|(m, _)| m == method).nth(times - 1).map(|(_, b)| b.clone());
                    if let Some(body) = found {
                        return body;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("{method} não chegou {times} vez(es)"))
        }

        fn push(&self, conversation: &str, update: Value) {
            self.fake.streams.lock().unwrap()[conversation].send(update).unwrap();
        }

        fn answer(&self, method: &str, conversation: &str, answer: Value) {
            self.fake.answers.lock().unwrap().insert((method.into(), conversation.into()), answer);
        }

        /// Um pedido fora de um turno e a resposta dele.
        async fn ask(&mut self, line: Value) -> Value {
            self.send(line).await;
            self.hub("response").await
        }

        fn calls(&self, method: &str) -> usize {
            self.fake.calls.lock().unwrap().iter().filter(|(m, _)| m == method).count()
        }

        fn refuse(&self, name: &str) {
            self.fake.refused.lock().unwrap().push(name.into());
        }

        /// Um turno aberto com um subagent, já acompanhado.
        async fn with_child(&mut self) {
            self.send(json!({ "type": "user", "text": "oi" })).await;
            self.called("SendUserCascadeMessage", 1).await;
            let mut spawn = tool("INVOKE_SUBAGENT", "DONE", "invoke_subagent", json!({}));
            spawn["invokeSubagent"] = json!({ "results": [{ "conversationId": CHILD }] });
            self.push(MAIN, running(&[(0, user()), (2, spawn)]));
        }
    }

    fn asked(text: &str) -> Value {
        json!({ "type": "CORTEX_STEP_TYPE_USER_INPUT", "status": "CORTEX_STEP_STATUS_DONE", "userInput": { "items": [{ "text": text }] } })
    }

    #[tokio::test]
    async fn pergunta_paralela_vai_a_uma_copia_so_leitura_que_some_no_fim() {
        let mut s = Scene::ready(false).await;
        // A última mensagem ainda não tem resposta: a cópia para antes dela.
        s.answer("GetCascadeTrajectorySteps", MAIN, json!({ "steps": [asked("um"), says("DONE", "ok"), asked("dois")] }));
        s.answer("ForkConversation", MAIN, json!({ "newCascadeId": "lado" }));
        s.answer("GetCascadeTrajectory", "lado", json!({ "status": "CASCADE_RUN_STATUS_IDLE" }));
        s.send(json!({ "type": "side", "id": "q1", "text": "e aí?" })).await;
        let sent = s.called("SendUserCascadeMessage", 1).await;
        assert_eq!((&sent["cascadeId"], &sent["items"][0]["text"]), (&json!("lado"), &json!("e aí?")));
        assert_eq!(sent["cascadeConfig"]["plannerConfig"]["toolConfig"]["permissionConfig"]["effectiveGrants"]["deny"], json!(["command(*)", "write_file(*)"]));
        assert_eq!(s.called("ForkConversation", 1).await["forkAtStepIndex"], 1);
        // A conversa segue atendendo enquanto a resposta não vem.
        s.send(json!({ "type": "user", "text": "segue" })).await;
        assert_eq!(s.called("SendUserCascadeMessage", 2).await["cascadeId"], MAIN);
        s.answer("GetCascadeTrajectorySteps", "lado", json!({ "steps": [asked("e aí?"), says("DONE", "tudo certo")] }));
        let reply = s.hub("response").await;
        assert_eq!((&reply["id"], &reply["data"]["response"]), (&json!("q1"), &json!("tudo certo")));
        assert_eq!(s.called("DeleteCascadeTrajectory", 1).await["cascadeId"], "lado");
    }

    #[tokio::test]
    async fn voltar_mantem_ate_o_passo_anterior_e_nao_parece_um_turno() {
        let mut s = Scene::ready(false).await;
        s.answer("GetCascadeTrajectorySteps", MAIN, json!({ "steps": [asked("um"), says("DONE", "ok"), asked("dois"), says("DONE", "feito")] }));
        s.answer("GetRevertPreview", MAIN, json!({ "codeEditPreviews": [{ "fileUri": "file:///p/a%20b.txt" }] }));
        let listed = s.ask(json!({ "type": "messages", "id": "q1" })).await;
        assert_eq!(listed["data"]["messages"], json!([{ "step": 0, "text": "um" }, { "step": 1, "text": "dois" }]));
        #[cfg(unix)]
        assert_eq!(s.ask(json!({ "type": "revert_preview", "id": "q2", "step": 1 })).await["data"]["filesChanged"], json!(["/p/a b.txt"]));
        assert_eq!(s.ask(json!({ "type": "revert", "id": "q3", "step": 1, "files": false })).await["error"], Value::Null);
        let sent = s.called("RevertToCascadeStep", 1).await;
        assert_eq!((&sent["stepIndex"], &sent["conversationOnly"]), (&json!(1), &json!(true)));
        // O estado que a volta provoca não vira turno nem linha.
        s.push(MAIN, running(&[(4, says("DONE", "fantasma"))]));
        let mcp = s.send(json!({ "type": "mcp", "id": "q4" }));
        mcp.await;
        let next = s.until(|_| true).await;
        assert_eq!(next["hub"]["id"], "q4", "{next}");
    }

    #[tokio::test]
    async fn pedido_que_o_hub_recusa_volta_como_erro_e_a_conversa_continua() {
        let mut s = Scene::ready(false).await;
        s.refuse("GetMcpServerStates");
        assert!(s.ask(json!({ "type": "mcp", "id": "q1" })).await["error"].as_str().unwrap().contains("recusado"));
        assert!(s.ask(json!({ "type": "fork", "id": "q2" })).await["error"].as_str().unwrap().contains("ainda não tem uma resposta"));
        assert_eq!(s.calls("ForkConversation"), 0);
        s.send(json!({ "type": "user", "text": "oi" })).await;
        s.called("SendUserCascadeMessage", 1).await;
    }

    #[tokio::test]
    async fn turno_vai_e_volta_com_as_regras_e_a_ponte_sai_com_a_entrada() {
        let mut s = Scene::ready(true).await;
        s.send(json!({ "type": "user", "text": "oi" })).await;
        let sent = s.called("SendUserCascadeMessage", 1).await;
        assert_eq!(sent["cascadeConfig"]["plannerConfig"]["toolConfig"]["permissionConfig"]["effectiveGrants"]["deny"], json!(["command(*)", "write_file(*)"]));
        s.push(MAIN, running(&[(0, user()), (1, says("DONE", "pronto"))]));
        s.push(MAIN, state("IDLE", true, &[]));
        assert_eq!(s.result().await["response"], "pronto");
        drop(s.input);
        s.task.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn comando_de_barra_vai_com_a_instrucao_do_hub_e_o_resto_vai_como_texto() {
        let mut s = Scene::open(false, TOKEN).await;
        let plan = plan_command();
        assert_eq!(s.hub("commands").await["commands"], json!([{ "name": "plan", "description": "Planeja", "skill": false }]));
        let mut sent = Vec::new();
        for (i, text) in ["/plan a tela", "/compact", "/home/x existe?"].into_iter().enumerate() {
            s.send(json!({ "type": "user", "text": text })).await;
            sent.push(s.called("SendUserCascadeMessage", i + 1).await["items"].clone());
        }
        assert_eq!(sent[0], json!([{ "item": { "slashCommand": { "info": plan } } }, { "text": " a tela" }]));
        assert_eq!(sent[1], json!([{ "text": "/compact" }]));
        assert_eq!(sent[2], json!([{ "text": "/home/x existe?" }]));
        // Voltar acha a mensagem pelo texto que o usuário escreveu.
        assert_eq!(sent[0].as_array().unwrap().iter().filter_map(said_by).collect::<String>(), "/plan a tela");
    }

    #[tokio::test]
    async fn o_esforco_novo_vale_na_mensagem_seguinte() {
        let mut s = Scene::ready(false).await;
        s.send(json!({ "type": "effort", "id": "av-1", "effort": "high" })).await;
        let reply = s.hub("response").await;
        assert_eq!((reply["id"].as_str(), reply["error"].is_null()), (Some("av-1"), true));
        s.send(json!({ "type": "user", "text": "oi" })).await;
        let sent = s.called("SendUserCascadeMessage", 1).await;
        assert_eq!(sent["cascadeConfig"]["plannerConfig"]["requestedModel"]["model"], "M2");
    }

    #[tokio::test]
    async fn hub_que_recusa_ou_sai_vira_motivo_sem_mostrar_o_token() {
        let mut s = Scene::open(false, "outro").await;
        let ready = s.hub("ready").await["error"].as_str().unwrap().to_owned();
        assert!(ready.contains("401") && !ready.contains("outro"), "{ready}");
        assert!(s.task.await.unwrap().is_err());
        let mut s = Scene::ready(false).await;
        s.exit.take().unwrap().send("exit status: 3".into()).unwrap();
        assert!(s.task.await.unwrap().unwrap_err().to_string().contains("exit status: 3"));
    }

    #[tokio::test]
    async fn mensagem_recusada_falha_o_turno_e_a_do_meio_volta_ao_daemon() {
        let mut s = Scene::ready(false).await;
        s.refuse("SendUserCascadeMessage");
        s.send(json!({ "type": "user", "text": "oi" })).await;
        let end = s.result().await;
        assert_eq!(end["status"], "ERROR");
        assert!(end["error"]["message"].as_str().unwrap().contains("recusado"));
        s.send(json!({ "type": "steer", "uuid": "u1", "text": "e isto" })).await;
        assert_eq!(s.hub("steer").await["accepted"], false);
    }

    #[tokio::test]
    async fn mensagem_que_o_hub_nao_le_falha_no_prazo() {
        let mut s = Scene::ready(false).await;
        s.send(json!({ "type": "user", "text": "oi" })).await;
        assert_eq!(s.result().await["status"], "ERROR");
        s.hub("settled").await;
        // Aceita com o turno já fechado: sem o prazo, o daemon a esperaria para sempre.
        s.send(json!({ "type": "steer", "uuid": "u1", "text": "e isto" })).await;
        assert_eq!(s.hub("steer").await["accepted"], true);
        s.hub("error").await;
        s.hub("settled").await;
    }

    #[tokio::test]
    async fn parar_encerra_a_arvore_e_so_confirma_se_o_hub_confirmou() {
        let mut s = Scene::ready(false).await;
        s.send(json!({ "type": "interrupt", "id": "av-1" })).await;
        assert_eq!(s.hub("response").await["error"], Value::Null);
        assert_eq!(s.called("CancelCascadeInvocation", 1).await["killBackgroundTasks"], true);
        assert_eq!(s.called("ForceStopCascadeTree", 1).await["conversationId"], MAIN);
        s.refuse("ForceStopCascadeTree");
        s.send(json!({ "type": "interrupt", "id": "av-2" })).await;
        assert!(s.hub("response").await["error"].is_string());
    }

    #[tokio::test]
    async fn conversa_do_subagent_que_cai_volta_e_ele_continua_tendo_resposta() {
        let mut s = Scene::ready(false).await;
        s.with_child().await;
        s.called(&format!("stream {CHILD}"), 1).await;
        s.fake.streams.lock().unwrap().remove(CHILD);
        s.called(&format!("stream {CHILD}"), 2).await;
        s.push(CHILD, running(&[(1, waiting("GENERIC", "x", json!({ "permission": { "resource": { "action": "command" } } })))]));
        let answer = s.called("HandleCascadeUserInteraction", 1).await;
        assert_eq!((&answer["cascadeId"], &answer["interaction"]["permission"]["allow"]), (&json!(CHILD), &json!(true)));
    }

    #[tokio::test]
    async fn conversa_do_subagent_perdida_para_o_turno_com_o_motivo() {
        let mut s = Scene::ready(false).await;
        s.refuse(CHILD);
        s.with_child().await;
        s.called("ForceStopCascadeTree", 1).await;
        s.push(MAIN, state("IDLE", true, &[]));
        let end = s.result().await;
        assert_eq!(end["status"], "ERROR");
        assert!(end["error"]["message"].as_str().unwrap().contains("subagent"), "{end}");
    }

    /// O hub retoma ao carregar o turno que não gravou o fim, e a mensagem seguinte entraria nele com o modelo antigo.
    #[tokio::test]
    async fn conversa_reaberta_encerra_o_turno_que_o_hub_retomou() {
        let fake = Fake::default();
        let model = json!({ "modelId": "neon-low", "modelOrAlias": { "model": "M1" } });
        let config = json!({ "clientModelConfigs": [model], "defaultOverrideModelConfig": model });
        fake.answers.lock().unwrap().insert(("GetCascadeModelConfigData".into(), String::new()), config);
        let hub = fake.hub(TOKEN).await;
        let options = |conversation: Option<&str>| Options {
            agy: "agy".into(), conversation: conversation.map(Into::into), model: Some("neon".into()), effort: Some("low".into()),
            dirs: Vec::new(), compact_at: None, read_only: false, ask: false,
        };
        let (session, _) = open(&hub, &options(Some(MAIN))).await.unwrap();
        assert_eq!(session.model["model"], "M1");
        let calls: Vec<String> = fake.calls.lock().unwrap().iter().map(|(m, _)| m.clone()).collect();
        assert_eq!(calls, ["GetCascadeModelConfigData", "LoadTrajectory", "CancelCascadeInvocation", "WaitForConversationFullyIdle"]);
        // O hub que recusa o pedido não impede a conversa de abrir.
        fake.refused.lock().unwrap().push("CancelCascadeInvocation".into());
        assert!(open(&hub, &options(Some(MAIN))).await.is_ok());
    }

    #[tokio::test]
    async fn agy_que_nao_abre_o_hub_diz_por_que_sem_o_endereco_com_token() {
        let dir = tempfile::tempdir().unwrap();
        let agy = av_fake_cli::sh(&dir.path().join("agy"), "echo 'abra http://localhost:1/#t=chave' >&2\necho 'flag desconhecida: --hub' >&2\nexit 3");
        let options = Options { agy, conversation: None, model: None, effort: None, dirs: Vec::new(), compact_at: None, read_only: false, ask: false };
        let error = format!("{:#}", start(&options).await.err().expect("abriu"));
        assert!(error.contains("flag desconhecida") && !error.contains("chave"), "{error}");
    }
}

#[tokio::test]
async fn um_pedido_sem_resposta_nao_prende_a_saida_da_ponte() {
    let (out, mut lines) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move { while lines.recv().await.is_some() {} });
    // O pedido paralelo ainda guarda a saída.
    tokio::time::timeout(Duration::from_secs(5), flushed(writer)).await.expect("a ponte ficou esperando");
    drop(out);
}

#[test]
fn compactacao_aparece_uma_vez_e_conta_no_uso() {
    let checkpoint = json!({ "type": "CORTEX_STEP_TYPE_CHECKPOINT", "status": "CORTEX_STEP_STATUS_DONE", "checkpoint": { "includedStepIndexEnd": 1 },
        "metadata": { "modelUsage": { "model": "M1", "inputTokens": "28925", "outputTokens": "427", "cacheReadTokens": "52082" } } });
    let mut t = translator(false, false);
    t.sending(Sent::Turn);
    let first = t.update(MAIN, &running(&[(0, user()), (1, checkpoint.clone())]));
    let again = t.update(MAIN, &running(&[(1, checkpoint), (2, says("DONE", "oi"))]));
    let count = |acts: &[Act]| kinds(acts).iter().filter(|k| *k == "checkpoint").count();
    assert_eq!((count(&first), count(&again)), (1, 0));
    let end = result(&t.update(MAIN, &state("IDLE", true, &[]))).unwrap();
    assert_eq!(end["usage_by_model"]["gemini-x-high"]["output_tokens"], 437);
}

#[test]
fn limite_de_compactacao_vai_em_toda_mensagem() {
    let mut session = Session { id: MAIN.into(), model: Value::Null, models: Default::default(), read_only: false, deny: Vec::new(), workspace: Vec::new(), compact_at: Some(300_000) };
    let body = session.message(&json!({ "text": "oi" }), false, None);
    assert_eq!(body["cascadeConfig"]["checkpointConfig"], json!({ "maxTokenLimit": 300_000 }));
    session.compact_at = None;
    assert!(session.config(false)["checkpointConfig"].is_null());
}

#[test]
fn composicao_do_contexto_e_a_da_ultima_chamada_e_some_ao_compactar() {
    let mut t = translator(false, false);
    assert_eq!(t.context(), json!({}));
    // Estado real (1.6.7): a chamada nova vem com a divisão, e a anterior se repete sem ela.
    t.update(MAIN, &serde_json::from_str(include_str!("context.json")).unwrap());
    let groups = |t: &Translator| t.context()["groups"].as_array().map(Vec::len);
    assert_eq!(groups(&t), Some(7));
    assert_eq!(t.context()["groups"][0]["numTokens"], 4329);
    t.update(MAIN, &running(&[]));
    assert_eq!(groups(&t), Some(7), "um estado sem chamada nova não apaga a última");
    t.update(MAIN, &running(&[(0, json!({ "type": "CORTEX_STEP_TYPE_CHECKPOINT", "status": "CORTEX_STEP_STATUS_DONE" }))]));
    assert_eq!(t.context(), json!({}));
}
