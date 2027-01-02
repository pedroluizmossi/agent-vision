use super::*;
use crate::model::compose;

const ISSUE: &str = "Item 319 de GitHub: Painel: separar os serviços\nEstado: open\nEndereço: https://github.com/a/b/issues/319\n\nDescrição:\n## Problema\n\nTexto";
const ID: &str = "071f8a51-0526-4c69-a561-4ada08e33202";

fn sent(text: &str, intro: &str, items: &[&str]) -> String {
    let items: Vec<_> = items.iter().map(|text| serde_json::json!({ "text": text })).collect();
    format!("{text}\n\n{intro}\n{}", serde_json::to_string(&items).unwrap())
}

/// Os textos das referências.
fn cited(read: &Read) -> Vec<&str> {
    read.parts.iter().filter_map(|part| match part { MessagePart::Reference(r) => Some(r.text.as_str()), _ => None }).collect()
}

fn untouched(text: &str) {
    assert_eq!(read(text), Read { text: text.to_owned(), parts: Vec::new(), origin: None }, "{text}");
}

#[test]
fn as_referencias_saem_do_texto_que_o_app_monta() {
    for intro in [DATA_INTRO, DATA_INTRO_EN] {
        let message = sent("faz a issue", intro, &[ISSUE, "Git (estado local)\nBranch: main"]);
        let found = read(&message);
        assert_eq!((found.text.as_str(), cited(&found)), ("faz a issue", vec![ISSUE, "Git (estado local)\nBranch: main"]));
        assert_eq!(compose(&found.text, &found.parts), message);
        // Com a tela atual no fim, como no Assistente.
        let whole = format!("{message}\n\n[Tela atual: Ao vivo (/live)]");
        let found = read(&whole);
        assert_eq!((found.text.as_str(), found.parts.len()), ("faz a issue", 3));
        assert_eq!(compose(&found.text, &found.parts), whole);
        let only = read(sent("", intro, &[ISSUE]).trim_start());
        assert_eq!(crate::model::summary(&only.text, &only.parts), "#319 Painel: separar os serviços");
    }
}

#[test]
fn um_json_que_o_usuario_escreveu_fica_como_esta() {
    for text in [
        "veja\n\n[{\"text\":\"a\"}]".to_owned(),
        format!("veja {DATA_INTRO}\n[{{\"text\":\"a\"}}]"),
        format!("{DATA_INTRO}\n[{{\"text\":1}}]"),
        format!("{DATA_INTRO}\n[{{\"text\":\"a\""),
        format!("{DATA_INTRO}\n[{{\"text\":\"a\"}}]\n\ne isto?"),
        format!("{DATA_INTRO}\n[{{\"text\":\"a\",\"x\":1}}]"),
    ] {
        untouched(&text);
    }
}

#[test]
fn cada_tipo_de_referencia_ganha_o_nome_curto() {
    let item = read_reference(ISSUE, false);
    assert_eq!((item.kind, item.label.as_str(), item.source.as_deref()), (ReferenceKind::Item, "#319 Painel: separar os serviços", Some("GitHub")));
    assert_eq!(item.url.as_deref(), Some("https://github.com/a/b/issues/319"));
    let label = |text: &str| { let found = read_reference(text, false); (found.kind, found.label) };
    assert_eq!(label("User Story AB-7 de Jira: Login\nEndereço: https://x.y/AB-7"), (ReferenceKind::Item, "AB-7 Login".into()));
    assert_eq!(label("Pull request 12: Login\nEstado: open"), (ReferenceKind::Pull, "#12 Login".into()));
    assert_eq!(label("Chat 649b45c8: oi\nEstado: completed\n\nPedido:\noi"), (ReferenceKind::Chat, "oi".into()));
    assert_eq!(label("Git (estado local)\nBranch: main"), (ReferenceKind::Git, String::new()));
    assert_eq!(label("app · src/a.ts\nconst a = 1;\n\nb"), (ReferenceKind::Other, "app · src/a.ts".into()));
    assert_eq!(read_reference("Pull request 12: Login", false).target, Some(ContextRef::Pull { number: 12 }));
}

struct One(Uuid);

impl Known for One {
    fn task(&self, prefix: &str) -> Option<Uuid> {
        (prefix == "649b45c8").then_some(self.0)
    }

    fn project(&self, name: &str) -> Option<Uuid> {
        (name == "app").then_some(self.0)
    }
}

#[test]
fn a_identidade_so_vale_quando_e_certa() {
    let known = One(Uuid::new_v4());
    let target = |text: &str| {
        let mut parts = [MessagePart::Reference(read_reference(text, false))];
        identify(&mut parts, &known);
        let [MessagePart::Reference(reference)] = parts else { panic!() };
        (reference.kind, reference.target)
    };
    assert_eq!(target("Chat 649b45c8: oi\n"), (ReferenceKind::Chat, Some(ContextRef::Task { id: known.0 })));
    assert_eq!(target("Tarefa aaaaaaaa: oi\n"), (ReferenceKind::Task, None));
    assert_eq!(target("app · src/a.ts\nx"), (ReferenceKind::File, Some(ContextRef::ProjectFile { project_id: known.0, path: "src/a.ts".into() })));
    assert_eq!(target("Sentry · TypeError\nx"), (ReferenceKind::Other, None), "o item de um plugin tem o mesmo jeito");
}

#[test]
fn os_formatos_da_tela_atual_saem_do_texto() {
    let cases = [
        (format!("[Tela atual: conversa “atualizar o site (já)”, id {ID}]"), ScreenKind::Task, "atualizar o site (já)", ID),
        (format!("[Current screen: conversation “atualizar o site (já)”, id {ID}]"), ScreenKind::Task, "atualizar o site (já)", ID),
        ("[Tela atual: projeto “pedidos”, id p1]".to_owned(), ScreenKind::Project, "pedidos", "p1"),
        ("[Current screen: project “pedidos”, id p1]".to_owned(), ScreenKind::Project, "pedidos", "p1"),
        ("[Tela atual: Ao vivo (/live)]".to_owned(), ScreenKind::Screen, "Ao vivo", "/live"),
        ("[Current screen: Ao vivo (/live)]".to_owned(), ScreenKind::Screen, "Ao vivo", "/live"),
    ];
    for (line, kind, label, target) in cases {
        let screen = MessagePart::Screen { kind, label: label.into(), target: target.into(), line: line.clone() };
        assert_eq!(read(&format!("manda pra frente\n\n{line}")), Read { text: "manda pra frente".into(), parts: vec![screen], origin: None });
        // Só com anexo, a mensagem é só a linha.
        assert_eq!(read(&line).text, "");
        assert_eq!(read(&format!("\n\n{line}")).text, "");
    }
}

#[test]
fn um_texto_parecido_com_a_tela_fica_como_esta() {
    let screen = "[Tela atual: Início (/)]";
    for text in [
        format!("{screen}\n\no que é essa linha?"),
        format!("por que aparece {screen}"),
        format!("veja\n{screen}"),
        format!("veja\n\n{screen} aqui"),
        "veja\n\n[Tela atual: conversa “x”]".to_owned(),
        "veja\n\n[Tela atual: Início]".to_owned(),
        "veja\n\n[Tela atual: conversation “x”, id 1]".to_owned(),
    ] {
        untouched(&text);
    }
    assert_eq!(read(&format!("veja\n\n{screen}\n\n{screen}")).text, format!("veja\n\n{screen}"), "só a última sai");
}

#[test]
fn a_resposta_se_separa_da_pergunta_com_aspas_parenteses_e_varias_linhas() {
    for (question, answer) in [
        ("Pode?", "A) Sim, como na proposta"),
        ("Uso \"a\" (ou \"b\")?", "B) b"),
        ("Uso (\"x\"): y?", "A) x"),
        ("Qual destas?\n\n- (a) uma\n- \"b\"", "a primeira\ne a segunda"),
        ("Tela de 5\" ou 7?", "a de (\"5\"): menor"),
        ("Quais?", "A) isto\nB) aquilo"),
    ] {
        let message = format!("Resposta à pergunta #4 (\"{question}\"): {answer}");
        let found = read(&message);
        assert_eq!(found, Read { text: answer.into(), parts: vec![MessagePart::Answer { number: 4, question: question.into() }], origin: None });
        assert_eq!(compose(&found.text, &found.parts), message);
    }
    untouched("Resposta à pergunta #4: sim");
    let whole = "Resposta à pergunta #4 (\"Pode?\"): A) Sim\n\n[Tela atual: Início (/)]";
    let found = read(whole);
    assert_eq!((found.text.as_str(), found.parts.len(), compose(&found.text, &found.parts).as_str()), ("A) Sim", 2, whole));
}

#[test]
fn as_retomadas_e_os_outros_avisos_do_daemon_nao_sao_do_usuario() {
    let note = |text: &str| {
        let found = read(text);
        assert_eq!(found.text, text, "o agent lê o aviso inteiro");
        found.parts.into_iter().find_map(|part| match part { MessagePart::Notice { kind, subject } => Some((kind, subject, found.origin)), _ => None })
    };
    let system = |kind, subject: &str| Some((kind, subject.to_owned(), Some(MessageOrigin::System)));
    assert_eq!(note(crate::manager::RESUME_MESSAGE), system(NoticeKind::Resumed, "A execução anterior foi interrompida"));
    assert_eq!(note(RESUMED_EN), system(NoticeKind::Resumed, "The previous run was interrupted"));
    assert_eq!(note("[agent-vision] O limite de uso do plano renovou. Continue de onde parou."), system(NoticeKind::Resumed, "O limite de uso do plano renovou"));
    assert_eq!(note("[agent-vision] O usuário aprovou o plano desta conversa. A sua sessão deixou de ser só leitura.\n\nCoordene"), system(NoticeKind::Approved, "o plano desta conversa"));
    assert_eq!(note("[Aviso do agent-vision, não é uma mensagem do usuário]\nRetome a coordenação de abc. Dependências aceitas."), system(NoticeKind::Notice, "Retome a coordenação de abc"));
    assert_eq!(note("[agent-vision] Uma frase nova"), system(NoticeKind::Notice, "Uma frase nova"));
    assert_eq!(note("[agent-vision] O usuário ignorou a pergunta #4: Qual porta?\nA resposta não vem. Siga sem ela e não repita a pergunta."), system(NoticeKind::Ignored, "Qual porta?"));
    assert_eq!(note("[agent-vision] O usuário recusou: Apagar X. Não tente de novo sem ele pedir."), system(NoticeKind::Denied, "Apagar X"));
    assert_eq!(note("[agent-vision] O usuário aprovou: Apagar X.\nFeito"), system(NoticeKind::Approved, "Apagar X"));
    assert_eq!(note(&format!("{} E rode os testes.", crate::manager::RESUME_MESSAGE)), None);
    assert_eq!(note("o [agent-vision] caiu"), None);
}

#[test]
fn as_regras_do_planejamento_saem_do_objetivo_com_e_sem_perfil_e_referencias() {
    for opening in PLAN_OPENINGS {
        let rules = format!("{opening} Mais regras.\n\nO contrato.");
        let found = read(&format!("melhore a tela\n\nem duas partes\n\n{rules}"));
        assert_eq!(found, Read { text: "melhore a tela\n\nem duas partes".into(), parts: vec![MessagePart::Plan { profile: None, text: rules.clone() }], origin: None });
        let with = format!("Perfil de orquestração escolhido: \"Rápido\" (id: fast). Use-o.\n\n{rules}");
        let whole = sent(&format!("melhore a tela\n\n{with}"), DATA_INTRO, &["Git (x)"]);
        let found = read(&whole);
        assert_eq!((found.text.as_str(), cited(&found)), ("melhore a tela", vec!["Git (x)"]));
        assert_eq!(found.parts[0], MessagePart::Plan { profile: Some("Rápido".into()), text: with });
        assert_eq!(compose(&found.text, &found.parts), whole);
    }
    untouched(&format!("o que faz \"{}\"?", PLAN_OPENINGS[1]));
    untouched("Perfil de orquestração escolhido: \"Rápido\" (id: fast). o que é isto?");
    untouched("a\n\n---\n\nContexto: b");
}

#[test]
fn a_conversa_que_acompanha_o_pedido_a_um_bot_sai_dele() {
    let text = format!("faz a revisão\n\n{CONVERSATION_OPEN}**Usuário:** oi");
    let found = read(&text);
    assert_eq!(found, Read { text: "faz a revisão".into(), parts: vec![MessagePart::Conversation { text: "**Usuário:** oi".into() }], origin: None });
    assert_eq!(compose(&found.text, &found.parts), text);
}

#[test]
fn os_resultados_de_comandos_saem_todos_e_so_no_formato_exato() {
    let result = |command: &str| CommandResult { command: command.into(), cwd: "/p".into(), status: crate::model::CommandStatus::Failed, exit_code: Some(3), output: "<b>".into(), truncated: true };
    let (one, two) = (commands_block(&[result("a"), result("b")]), commands_block(&[result("c")]));
    let message = format!("veja\n\n{one}\n\n{two}");
    let found = read(&message);
    assert_eq!(found.parts, [MessagePart::Commands { results: vec![result("a"), result("b")] }, MessagePart::Commands { results: vec![result("c")] }]);
    assert_eq!((found.text.as_str(), compose(&found.text, &found.parts).as_str()), ("veja", message.as_str()));
    assert_eq!((without_commands(&message), without_commands(&one)), ("veja", ""));
    untouched("o que é <command-results>\n citado");
    untouched("veja\n\n<command-results>\nx\n[]\n</command-results>");
    untouched(&format!("{one}\n\ne agora?"));
}

/// De quem, o texto, e se é relatório, cifrada ou de quem ficou ocioso.
type Note = (String, String, bool, bool, bool);

fn notes(text: &str) -> Option<Vec<Note>> {
    let found = read(text);
    if found.origin != Some(MessageOrigin::Agent) {
        assert_eq!(found.text, text);
        return None;
    }
    Some(found.parts.into_iter().map(|part| match part {
        MessagePart::AgentNote { from, body, report, encrypted, idle } => (from, body, report, encrypted, idle),
        other => panic!("{other:?}"),
    }).collect())
}

fn note(from: &str, body: &str) -> Note {
    (from.into(), body.into(), false, false, false)
}

#[test]
fn a_mensagem_de_outro_agent_sai_do_envelope_de_cada_cli() {
    let teammate = "Another Claude session sent a message:\n<teammate-message teammate_id=\"gama\" color=\"blue\" summary=\"Confirma\">\ngama ativo. 6 vezes 9 = 54.\n</teammate-message>\n\nThis came from another Claude session.";
    assert_eq!(notes(teammate), Some(vec![note("gama", "gama ativo. 6 vezes 9 = 54.")]));
    let idle = "<teammate-message teammate_id=\"delta\" color=\"yellow\">\n{\"type\":\"idle_notification\",\"from\":\"delta\",\"idleReason\":\"available\",\"result\":\"Avisei o team-lead.\"}\n</teammate-message>";
    assert_eq!(notes(idle), Some(vec![("delta".into(), "Avisei o team-lead.".into(), false, false, true)]));
    let cross = "<cross-session-message from=\"uds:/x.sock\" from-name=\"agent-vision-8c\" from-mode=\"prompting\">\nTerminei.\n</cross-session-message>";
    assert_eq!(notes(cross), Some(vec![note("agent-vision-8c", "Terminei.")]));
    assert_eq!(notes("The coordinator sent a message while you were working:\nRetome o lote 1."), Some(vec![note("coordinator", "Retome o lote 1.")]));
    let report = "<agent-message from=\"/root/eco\" kind=\"report\">\nPRONTO-1\n</agent-message>";
    assert_eq!(notes(report), Some(vec![("eco".into(), "PRONTO-1".into(), true, false, false)]));
    let encrypted = "<agent-message from=\"/root\" kind=\"message\" encrypted=\"true\">\n\n</agent-message>";
    assert_eq!(notes(encrypted), Some(vec![("root".into(), String::new(), false, true, false)]));
    assert_eq!(notes("[Wait interrupted by message]\n<irc from=\"parent\" agent=\"Main\">\nNotas do integrador.\n</irc>"), Some(vec![note("Main", "Notas do integrador.")]));
    let both = "<irc from=\"parent\" agent=\"Main\">\nprimeira\n</irc>\n<agent-message from=\"/root/eco\" kind=\"message\">\nsegunda\n</agent-message>";
    assert_eq!(notes(both), Some(vec![note("Main", "primeira"), note("eco", "segunda")]), "na ordem do texto");
}

#[test]
fn o_texto_que_so_cita_um_envelope_continua_do_usuario() {
    for text in [
        "revise o módulo de custo",
        "<teammate-message teammate_id=\"x\"></teammate-message>",
        "Leia linhas como <agent-message from=\"x\">oi</agent-message> no importador",
        "Trate este caso:\n<irc from=\"parent\" agent=\"Main\">\noi\n</irc>",
    ] {
        assert_eq!(notes(text), None, "{text}");
    }
}

#[test]
fn as_partes_de_plugin_saem_do_texto() {
    let part = PluginPart { plugin: "sentry".into(), name: "sentry".into(), title: "Erro".into(), text: "TypeError".into(), url: Some("https://s.io/1".into()), fields: Vec::new() };
    let parts = vec![MessagePart::Reference(read_reference(ISSUE, false)), MessagePart::Plugin(part)];
    let message = compose("veja", &parts);
    assert_eq!(read(&message), Read { text: "veja".into(), parts, origin: None });
}
