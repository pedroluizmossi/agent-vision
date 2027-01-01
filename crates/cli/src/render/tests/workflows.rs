use super::*;
use av_core::questions::{AgentQuestion, QuestionInput};
use av_core::workflows::WorkflowRun;
use chrono::Utc;
use serde_json::json;

#[test]
fn a_biblioteca_mostra_as_entradas_e_o_erro_no_lugar_do_titulo() {
    let library: Vec<LibraryWorkflow> = serde_json::from_value(json!([
        { "name": "revisar", "title": "Revisão", "inputs": [{ "id": "alvo", "required": true }, { "id": "foco", "required": false }], "errors": [] },
        { "name": "quebrado", "title": "Outro", "inputs": [], "errors": [{ "message": "falta `steps`" }] },
    ]))
    .unwrap();
    let text = workflows_text(&library, false);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "NOME      ENTRADAS     O QUE FAZ");
    assert_eq!(lines[1], "revisar   alvo*, foco  Revisão");
    assert_eq!(lines[2], "quebrado  -            com erro: falta `steps`");
    assert!(workflows_text(&[], false).contains("em Workflows"));
}

#[test]
fn a_execucao_mostra_cada_passo_o_erro_e_o_que_espera_a_pessoa() {
    let run = WorkflowRun::new("revisar", "x", Uuid::from_u128(7), Default::default());
    let step = |more: serde_json::Value| {
        let mut step = json!({ "run": run.id, "step": "ler", "status": "succeeded", "output": "li\ntudo" });
        step.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        step
    };
    let steps = json!([
        step(json!({})),
        step(json!({ "step": "corrigir", "status": "failed", "output": null, "error": "sem login" })),
        step(json!({ "step": "ok", "status": "running", "output": null, "ask": { "message": "Mesclo?" } })),
    ]);
    let text = workflow_run_text(&RunDetail { steps: serde_json::from_value(steps).unwrap(), run: run.clone() }, false);
    let lines: Vec<&str> = text.lines().skip(1).collect();
    assert_eq!(lines, ["  ✓ ler  li tudo", "  ✗ corrigir  sem login", "  ● ok  espera você no app: Mesclo?"]);
    let list = workflow_runs_text(&[run], &[], Utc::now(), false);
    assert!(list.lines().nth(1).unwrap().contains("rodando") && list.contains("revisar"), "{list}");
    assert!(workflow_runs_text(&[], &[], Utc::now(), false).contains("av workflow run"));
}

#[test]
fn as_perguntas_abertas_saem_com_as_letras_e_a_recomendada() {
    let input = QuestionInput { text: "Manter?".into(), context: Some("Clientes 1.x leem.".into()), options: vec!["Manter".into(), "Remover".into()], recommended: Some("b".into()), ..Default::default() };
    let question = AgentQuestion::new(2, input).unwrap();
    assert_eq!(strip(&questions_text(&[&question])), "#2 Manter?\n   Clientes 1.x leem.\n   A) Manter\n   B) Remover (recomendada)\n");
    assert_eq!(questions_text(&[]), "nenhuma pergunta aberta");
}
