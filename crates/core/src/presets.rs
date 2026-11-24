//! Presets que vêm prontos num banco novo. São exemplos editáveis, gravados uma única vez.

use chrono::Utc;
use uuid::Uuid;

use crate::model::{AgentKind, Autonomy, Preset};

pub fn starter() -> Vec<Preset> {
    let now = Utc::now();
    let preset = |name: &str, description: &str, agent, autonomy, isolated, instructions: &str| Preset {
        id: Uuid::new_v4(),
        name: name.into(),
        description: description.into(),
        agent,
        model: None,
        effort: None,
        autonomy,
        isolated,
        instructions: instructions.into(),
        delegates_to: Vec::new(),
        max_cost_usd: None,
        created_at: now,
        updated_at: now,
    };
    let implementer = preset(
        "Implementador",
        "Escreve ou altera código a partir de uma especificação clara. Trabalha numa worktree própria.",
        AgentKind::Codex,
        Autonomy::Edit,
        true,
        "Implemente exatamente o que foi pedido, seguindo as convenções do repositório (leia o \
         AGENTS.md ou o CLAUDE.md, se houver). Rode os testes e verificações do projeto antes de \
         terminar. Na resposta final, diga o que mudou, o que foi testado e o que ficou de fora.",
    );
    let reviewer = preset(
        "Revisor",
        "Revisa um diff ou um conjunto de arquivos em busca de bugs e de desvios do que foi pedido. Só lê.",
        AgentKind::ClaudeCode,
        Autonomy::ReadOnly,
        false,
        "Revise o que foi pedido procurando erros de comportamento, casos não tratados e desvios da \
         especificação. Não aponte estilo. Comece a resposta com APROVADO ou com MUDANÇAS \
         NECESSÁRIAS; no segundo caso, liste cada problema com arquivo, linha e o que fazer.",
    );
    let researcher = preset(
        "Investigador",
        "Explora o código para responder uma pergunta ou mapear onde algo é feito. Só lê.",
        AgentKind::ClaudeCode,
        Autonomy::ReadOnly,
        false,
        "Responda à pergunta lendo o código. Cite arquivos e linhas, separe o que você verificou do \
         que está supondo e seja breve: quem pediu vai agir a partir da sua resposta.",
    );
    let mut lead = preset(
        "Tech lead",
        "Recebe uma tarefa maior, divide o trabalho, delega a implementação e a revisão e junta o resultado.",
        AgentKind::ClaudeCode,
        Autonomy::Edit,
        false,
        "Você coordena outros agents pelas ferramentas do agent-vision. Entenda a tarefa (use o \
         Investigador se precisar mapear o código), divida em partes independentes e delegue cada \
         uma ao Implementador com um prompt completo: ele não vê esta conversa. Espere com `wait`, \
         leia cada entrega com `result` e peça ao Revisor para avaliar o diff. Se ele pedir \
         mudanças, devolva ao mesmo Implementador com `send`. Só use `merge` no que foi aprovado. \
         No fim, resuma o que foi feito, o que foi mesclado e o que ficou pendente.",
    );
    lead.delegates_to = vec![implementer.id, reviewer.id, researcher.id];
    vec![implementer, reviewer, researcher, lead]
}
