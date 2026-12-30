//! A orquestração direta (ADR 0076): a conversa que propõe o plano e, aprovada, o coordena ela mesma, sem um
//! Assistente acima. Aqui ficam as partes puras; quem confere, grava e executa é `manager/direct.rs`, e quem entrega
//! as ferramentas à CLI é `crates/daemon/src/direct_tools.rs`.
//!
//! # Regras
//!
//! - **O papel é da conversa** ([`is_direct`]): a tarefa sem mãe com a meta [`META_ROLE`]. O namespace
//!   `orchestration.*` é do daemon, só o token mestre o grava, e a marca numa subtarefa não vale nada.
//! - **Não é um Assistente.** Ela recebe só as ferramentas de [`TOOLS`], que mexem numa proposta. O projeto é o da
//!   pasta dela: nenhuma ferramenta leva um projeto, e o que muda o agent-vision não existe aqui.
//! - **Nada executa antes da aprovação**, que é do usuário: a conversa roda só leitura e não abre subtarefa por caminho
//!   nenhum (`Manager::awaiting_plan`).

use serde_json::Value;

use crate::model::Task;
use crate::orchestration::{Param, ParamKind, Tool};

/// Namespace da `meta` que só o daemon e o token mestre gravam.
pub const META_NAMESPACE: &str = "orchestration";
/// Na orquestração direta: [`ROLE_DIRECT`].
pub const META_ROLE: &str = "orchestration.role";
pub const ROLE_DIRECT: &str = "direct";
/// O id do perfil escolhido no envio: a aprovação o copia para o plano.
pub const META_PROFILE: &str = "orchestration.profile";
/// A ferramenta que registra a proposta; é também o nome dela em `assistant_actions`.
pub const PROPOSE: &str = "plan_propose";

/// A `meta` pede uma orquestração direta.
pub fn asks_direct<'a>(mut meta: impl Iterator<Item = (&'a String, &'a String)>) -> bool {
    meta.any(|(key, value)| key == META_ROLE && value == ROLE_DIRECT)
}

/// A tarefa é uma orquestração direta, com o plano aprovado ou não.
pub fn is_direct(task: &Task) -> bool {
    task.parent_id.is_none() && asks_direct(task.meta.iter()) && !crate::assistant::is_conversation(task)
}

const PLAN_DOC: &str = r#"Texto JSON com kind (feature ou epic), title, description, criteria (lista de textos) e children. Cada filho repete o formato. Épico contém features, feature contém tarefas de kind task. Tarefas aceitam dependencies (títulos únicos do plano ou UUIDs locais), review_required e integration_required."#;

/// As ferramentas da orquestração direta, enquanto o plano não foi aprovado.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: PROPOSE,
        doc: "Registra o plano deste pedido para o usuário aprovar na conversa. Nada executa antes da aprovação dele. Vale \
              para o projeto desta conversa, um plano por vez. Depois de aprovado, é esta conversa que o coordena.",
        params: &[
            Param { name: "plan", kind: ParamKind::Text, required: true, doc: PLAN_DOC },
            Param {
                name: "notes",
                kind: ParamKind::Text,
                required: false,
                doc: "O que o usuário precisa saber para decidir: decisões em aberto, riscos e o que ficou de fora.",
            },
        ],
    },
    // As duas de rever a proposta são as do Assistente, com o mesmo texto.
    *assistant_tool("plan_proposal"),
    *assistant_tool("plan_revise"),
];

/// A definição de uma ferramenta do Assistente, pelo nome. O nome que não existe para a compilação.
const fn assistant_tool(name: &str) -> &'static Tool {
    let mut at = 0;
    while at < crate::assistant::TOOLS.len() {
        if same(crate::assistant::TOOLS[at].name.as_bytes(), name.as_bytes()) {
            return &crate::assistant::TOOLS[at];
        }
        at += 1;
    }
    panic!("ferramenta fora da tabela do assistente")
}

const fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    while at < a.len() {
        if a[at] != b[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// O que o servidor MCP diz à conversa junto com [`TOOLS`].
pub const INSTRUCTIONS: &str = "Esta conversa orquestra um pedido neste projeto. Agora você planeja: a sua sessão é só \
leitura e não delega. Leia o que precisar do projeto, pergunte ao usuário só o que impede formular o plano e registre a \
proposta uma vez com `plan_propose`: um objetivo com tarefas pequenas, critérios verificáveis e dependências só onde uma \
tarefa precisa do resultado de outra. Decisões em aberto vão em `notes`. Quando a resposta for \"pendente\", diga em \
poucas linhas o que propôs e encerre o turno: quem aprova é o usuário, no cartão da conversa, e você não aprova o próprio \
plano. Se ele pedir mudança, leia `plan_proposal` e mude com `plan_revise` só o que ele pediu, sem tocar nos itens que ele \
aceitou. Aprovado o plano, chega uma mensagem do agent-vision, e aí você coordena nesta mesma conversa, com as ferramentas \
de delegação.";

/// A mensagem que abre a coordenação na conversa, depois da aprovação. `work_prompt` descreve o plano como ficou gravado.
pub fn approved_message(arguments: &Value, work_prompt: &str) -> String {
    format!(
        "[agent-vision] O usuário aprovou o plano desta conversa. A sua sessão deixou de ser só leitura e recebeu as \
         ferramentas de delegação.{}\n\nCoordene o item {}. Delegue as tarefas liberadas com work_item. Respeite revisões e \
         aceite humano.\n{work_prompt}",
        crate::assistant::plan_drift(arguments),
        arguments["work_id"].as_str().unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn task(meta: Value, parent: Option<&str>) -> Task {
        serde_json::from_value(json!({
            "id": "22222222-2222-2222-2222-222222222222", "agent": "codex", "prompt": "oi", "cwd": "/p", "status": "completed",
            "created_at": "2026-12-27T10:00:00Z", "meta": meta, "parent_id": parent,
        }))
        .unwrap()
    }

    #[test]
    fn so_a_raiz_com_a_marca_e_direta() {
        let marked = json!({ META_ROLE: ROLE_DIRECT });
        assert!(is_direct(&task(marked.clone(), None)));
        assert!(!is_direct(&task(marked, Some("11111111-1111-1111-1111-111111111111"))), "subtarefa não herda o papel");
        assert!(!is_direct(&task(json!({}), None)));
        assert!(!is_direct(&task(json!({ META_ROLE: "outra" }), None)));
        // As duas marcas juntas: vale a do Assistente, que não muda de papel por uma chave a mais.
        let both = task(json!({ META_ROLE: ROLE_DIRECT, crate::assistant::META_ROLE: crate::assistant::ROLE_CONVERSATION }), None);
        assert!(!is_direct(&both) && crate::assistant::is_conversation(&both));
    }

    #[test]
    fn as_ferramentas_so_mexem_na_proposta_e_nenhuma_leva_projeto() {
        let names: Vec<&str> = TOOLS.iter().map(|tool| tool.name).collect();
        assert_eq!(names, [PROPOSE, "plan_proposal", "plan_revise"]);
        assert!(TOOLS.iter().flat_map(|tool| tool.params).all(|param| param.name != "project" && param.name != "work_id"));
        // O Assistente não ganha a de propor: a proposta dele é `task_delegate`.
        assert_eq!(crate::assistant::class_of(PROPOSE), None);
        assert!(crate::orchestration::TOOLS.iter().all(|tool| !names.contains(&tool.name)));
    }
}
