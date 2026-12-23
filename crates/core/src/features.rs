//! A matriz de compatibilidade (ADR 0058): o que cada CLI atende dos recursos do agent-vision, e como.
//!
//! - **O recurso é do agent-vision, não de uma CLI.** Cada CLI responde a todos os [`Feature`]: um recurso novo ou uma CLI
//!   nova não compila sem a resposta ([`support`]).
//! - **Só vale o que foi conferido.** [`Support::Available`] é um meio achado na CLI e ainda não usado aqui; sem saber,
//!   é [`Support::Unknown`], nunca um palpite.
//! - A nota diz o que o leitor precisa saber para usar ou para implementar. O protocolo em si fica no `//!` do adapter.
//! - As tabelas de `docs/referencia/paridade-entre-clis.md` saem daqui. Para regerar:
//!   `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core matriz_em_dia`.

use crate::model::AgentKind;

/// Um recurso do agent-vision que depende da CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    PartialAnswer,
    PartialThinking,
    ToolStart,
    Plan,
    SendNow,
    StopCommand,
    Background,
    TurnUsage,
    ContextPercent,
    Retry,
    ChoicesAtTurnEnd,
    RegisteredQuestion,
    BlockingQuestion,
    ReadOnlyTools,
    LoginCheck,
    Subagents,
    TerminalState,
    McpStatus,
    SideQuestion,
    RewindConversation,
    RewindFiles,
    ForkConversation,
    ContextBreakdown,
    LiveEffort,
}

impl Feature {
    /// Na ordem da página.
    pub const ALL: [Feature; 24] = [
        Feature::PartialAnswer,
        Feature::PartialThinking,
        Feature::ToolStart,
        Feature::Plan,
        Feature::SendNow,
        Feature::StopCommand,
        Feature::Background,
        Feature::TurnUsage,
        Feature::ContextPercent,
        Feature::Retry,
        Feature::ChoicesAtTurnEnd,
        Feature::RegisteredQuestion,
        Feature::BlockingQuestion,
        Feature::ReadOnlyTools,
        Feature::LoginCheck,
        Feature::Subagents,
        Feature::TerminalState,
        Feature::McpStatus,
        Feature::SideQuestion,
        Feature::RewindConversation,
        Feature::RewindFiles,
        Feature::ForkConversation,
        Feature::ContextBreakdown,
        Feature::LiveEffort,
    ];

    /// O nome na documentação.
    pub fn title(self) -> &'static str {
        match self {
            Feature::PartialAnswer => "Resposta aparece enquanto é escrita",
            Feature::PartialThinking => "Raciocínio aparece enquanto é escrito",
            Feature::ToolStart => "Ferramenta aparece ao começar",
            Feature::Plan => "Plano do agent",
            Feature::SendNow => "Mensagem no meio do turno (**Enviar agora**)",
            Feature::StopCommand => "Cancelar para o comando",
            Feature::Background => "Comando em segundo plano segura a tarefa",
            Feature::TurnUsage => "Uso soma todas as chamadas do turno",
            Feature::ContextPercent => "Contexto em porcentagem",
            Feature::Retry => "Aviso de nova tentativa do provedor",
            Feature::ChoicesAtTurnEnd => "Pergunta com opções no fim do turno",
            Feature::RegisteredQuestion => "Pergunta registrada, com o agent trabalhando (`question_*`)",
            Feature::BlockingQuestion => "Pergunta que para o turno até a resposta",
            Feature::ReadOnlyTools => "Ferramentas do agent-vision em só leitura",
            Feature::LoginCheck => "Conferir o login",
            Feature::Subagents => "Árvore de subagents da CLI",
            Feature::TerminalState => "Estado das sessões do terminal",
            Feature::McpStatus => "Ver quais servidores MCP do usuário conectaram",
            Feature::SideQuestion => "Pergunta paralela, sem parar o trabalho",
            Feature::RewindConversation => "Voltar a conversa a uma mensagem",
            Feature::RewindFiles => "Voltar os arquivos a uma mensagem",
            Feature::ForkConversation => "Ramificar a conversa",
            Feature::ContextBreakdown => "O que ocupa o contexto, por parte",
            Feature::LiveEffort => "Trocar o esforço sem reabrir a CLI",
        }
    }
}

/// Como uma CLI atende um recurso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// Funciona, pelo meio da própria CLI.
    Native,
    /// Funciona por outro caminho, e a nota diz a diferença.
    Adapted,
    /// Não funciona ainda: a CLI tem um meio, que falta usar.
    Available,
    /// Ninguém conferiu se a CLI tem um meio.
    Unknown,
    /// A CLI não tem um meio.
    Missing,
}

impl Support {
    /// O recurso funciona hoje.
    pub fn works(self) -> bool {
        matches!(self, Support::Native | Support::Adapted)
    }

    /// O nome na documentação.
    pub fn label(self) -> &'static str {
        match self {
            Support::Native => "Sim",
            Support::Adapted => "Adaptado",
            Support::Available => "Falta fazer",
            Support::Unknown => "Não levantado",
            Support::Missing => "Não",
        }
    }
}

/// A resposta de uma CLI a um [`Feature`]. `note` vazia: nada a acrescentar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    pub support: Support,
    pub note: &'static str,
}

const fn answer(support: Support, note: &'static str) -> Answer {
    Answer { support, note }
}

const YES: Answer = answer(Support::Native, "");
const UNKNOWN: Answer = answer(Support::Unknown, "");

/// As versões de uma CLI com que o agent-vision foi conferido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Versions {
    /// A última em que o comportamento foi conferido com a CLI de verdade.
    pub checked: &'static str,
    /// A mais antiga que se sabe que funciona. `None`: não levantada.
    pub oldest: Option<&'static str>,
}

pub fn versions(agent: AgentKind) -> Versions {
    match agent {
        AgentKind::ClaudeCode => Versions { checked: "2.1.353", oldest: None },
        AgentKind::Codex => Versions { checked: "0.179.0", oldest: None },
        AgentKind::Omp => Versions { checked: "19.8.6", oldest: None },
        AgentKind::Agy => Versions { checked: "1.6.2", oldest: Some("1.5.30") },
    }
}

/// O que `agent` faz com `feature`, com a sessão viva ligada.
pub fn support(agent: AgentKind, feature: Feature) -> Answer {
    match agent {
        AgentKind::ClaudeCode => claude(feature),
        AgentKind::Codex => codex(feature),
        AgentKind::Omp => omp(feature),
        AgentKind::Agy => agy(feature),
    }
}

fn claude(feature: Feature) -> Answer {
    use Support::*;
    match feature {
        Feature::PartialAnswer
        | Feature::PartialThinking
        | Feature::ToolStart
        | Feature::Plan
        | Feature::SendNow
        | Feature::StopCommand
        | Feature::Background
        | Feature::TurnUsage
        | Feature::ContextPercent
        | Feature::Retry
        | Feature::ChoicesAtTurnEnd
        | Feature::RegisteredQuestion
        | Feature::BlockingQuestion
        | Feature::ReadOnlyTools
        | Feature::LoginCheck
        | Feature::Subagents
        | Feature::TerminalState => YES,
        Feature::McpStatus => answer(Available, "Controle `mcp_status`. Respondeu na 2.1.357."),
        Feature::SideQuestion => answer(Available, "Controle `side_question`. Na 2.1.357, respondeu com o contexto da conversa durante um turno."),
        Feature::RewindConversation => answer(Available, "Controle `rewind_conversation`. Na 2.1.357, o agent deixou de lembrar da mensagem desfeita."),
        Feature::RewindFiles => answer(
            Available,
            "Controle `rewind_files`, com `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING=1` ao abrir a CLI. Na 2.1.357, desfez uma edição \
             da ferramenta `Edit`. Não foi conferido com arquivos mudados por um comando.",
        ),
        Feature::ForkConversation => answer(Available, "Opção `--fork-session`, junto de `--resume`. Não testada aqui."),
        Feature::ContextBreakdown => answer(Available, "Controle `get_context_usage`. Respondeu na 2.1.357, com MCP, skills e o resto em separado."),
        Feature::LiveEffort => answer(Available, "O Claude Desktop troca opções da sessão aberta por um controle. Não testado aqui."),
    }
}

fn codex(feature: Feature) -> Answer {
    use Support::*;
    match feature {
        Feature::PartialAnswer
        | Feature::ToolStart
        | Feature::Plan
        | Feature::SendNow
        | Feature::StopCommand
        | Feature::Background
        | Feature::TurnUsage
        | Feature::ContextPercent
        | Feature::Retry
        | Feature::ChoicesAtTurnEnd
        | Feature::RegisteredQuestion
        | Feature::ReadOnlyTools
        | Feature::LoginCheck
        | Feature::Subagents
        | Feature::TerminalState => YES,
        Feature::PartialThinking => answer(Available, "O resumo do raciocínio aparece inteiro, quando acaba. Os pedaços chegam em `item/reasoning/summaryTextDelta`."),
        Feature::BlockingQuestion => answer(Available, "Pedido `item/tool/requestUserInput`, experimental. Não testado aqui."),
        Feature::McpStatus => answer(Available, "Pedido `mcpServerStatus/list` e aviso `mcpServer/startupStatus/updated`. O aviso chegou na 0.179.0."),
        Feature::SideQuestion => answer(Available, "Não há um pedido próprio. O caminho seria perguntar numa cópia da conversa (`thread/fork`). Não testado aqui."),
        Feature::RewindConversation => answer(Available, "Pedido `thread/revert`, que volta até antes de um turno. Não testado aqui."),
        Feature::RewindFiles => answer(Missing, "O `thread/revert` muda só o histórico: a descrição dele diz que os arquivos ficam como estão."),
        Feature::ForkConversation => answer(Available, "Pedido `thread/fork`, inteira ou até um turno. Não testado aqui."),
        Feature::ContextBreakdown => UNKNOWN,
        Feature::LiveEffort => answer(Available, "O `turn/start` já leva o esforço de cada turno, mas o agent-vision ainda reabre a CLI quando ele muda."),
    }
}

fn omp(feature: Feature) -> Answer {
    use Support::*;
    match feature {
        Feature::PartialAnswer
        | Feature::PartialThinking
        | Feature::ToolStart
        | Feature::Plan
        | Feature::SendNow
        | Feature::TurnUsage
        | Feature::ContextPercent
        | Feature::ChoicesAtTurnEnd
        | Feature::ReadOnlyTools
        | Feature::Subagents
        | Feature::TerminalState => YES,
        Feature::StopCommand => answer(
            Adapted,
            "Com um comando em segundo plano, a CLI não tem um pedido para encerrar só ele: o processo é encerrado, e a próxima \
             mensagem retoma a sessão em outro.",
        ),
        Feature::Background => answer(Native, "O turno da CLI fica aberto até o comando acabar. A conversa não lista o comando à parte."),
        Feature::Retry => answer(Native, "A CLI tenta algumas vezes por conta própria antes do primeiro aviso, por cerca de 16 segundos no teste."),
        Feature::RegisteredQuestion => answer(Adapted, "As ferramentas chegam pela extensão do agent-vision, por `av_call`."),
        Feature::BlockingQuestion => answer(Available, "Comando `set_ask_dialog` do modo RPC. Não testado aqui."),
        Feature::LoginCheck => answer(Missing, "A CLI não tem um comando de status de login."),
        Feature::McpStatus => UNKNOWN,
        Feature::SideQuestion => answer(Unknown, "O terminal dela tem `/btw`. No modo RPC só achamos o histórico dessas perguntas (`get_btw_history`)."),
        Feature::RewindConversation => answer(Available, "Comando `navigate_tree` do modo RPC, que vai a um ponto da conversa. Não testado aqui."),
        Feature::RewindFiles => UNKNOWN,
        Feature::ForkConversation => answer(Available, "Comando `fork` do modo RPC. Não testado aqui."),
        Feature::ContextBreakdown => UNKNOWN,
        Feature::LiveEffort => answer(Available, "Comando `set_thinking_level` do modo RPC. Não testado aqui."),
    }
}

fn agy(feature: Feature) -> Answer {
    use Support::*;
    match feature {
        Feature::PartialAnswer
        | Feature::ToolStart
        | Feature::Plan
        | Feature::SendNow
        | Feature::StopCommand
        | Feature::Background
        | Feature::TurnUsage
        | Feature::ContextPercent
        | Feature::ChoicesAtTurnEnd
        | Feature::RegisteredQuestion
        | Feature::BlockingQuestion
        | Feature::ReadOnlyTools
        | Feature::LoginCheck => YES,
        Feature::PartialThinking => answer(Unknown, "O raciocínio não aparece na conversa. A CLI informa só quantos tokens ele usou."),
        Feature::Retry => answer(
            Native,
            "A CLI diz a tentativa e o motivo, não o máximo nem a hora da próxima. Conferido com a conexão cortada; um erro do \
             servidor do modelo (5xx, limite de uso) não foi testado.",
        ),
        Feature::Subagents => answer(Adapted, "As ferramentas do subagent aparecem dentro da chamada que o abriu. A árvore das sessões abertas no terminal não."),
        Feature::TerminalState => answer(Missing, "A ponte só vê as conversas que ela mesma abre."),
        Feature::McpStatus => answer(Available, "Chamada `GetMcpServerStates` do hub, achada na 1.6.3. Não testada aqui."),
        Feature::SideQuestion => answer(Available, "Não achamos uma chamada própria. O caminho seria perguntar numa cópia da conversa (`ForkConversation`). Não testado aqui."),
        Feature::RewindConversation => answer(Available, "Chamada `RevertToCascadeStep` do hub, achada na 1.6.3. Não testada aqui."),
        Feature::RewindFiles => answer(Unknown, "O hub tem `GetRevertPreview`, mas não conferimos se o `RevertToCascadeStep` mexe nos arquivos."),
        Feature::ForkConversation => answer(Available, "Chamada `ForkConversation` do hub, achada na 1.6.3. Não testada aqui."),
        Feature::ContextBreakdown => UNKNOWN,
        Feature::LiveEffort => UNKNOWN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "docs/referencia/paridade-entre-clis.md";

    /// Uma tabela com `features` nas linhas e uma CLI por coluna, e as notas numeradas embaixo.
    fn table(features: &[Feature]) -> String {
        let mut notes: Vec<String> = Vec::new();
        let mut out = format!("| Recurso | {} |\n|{}\n", AgentKind::ALL.map(AgentKind::label).join(" | "), " --- |".repeat(AgentKind::ALL.len() + 1));
        for &feature in features {
            out.push_str(&format!("| {} |", feature.title()));
            for agent in AgentKind::ALL {
                let Answer { support, note } = support(agent, feature);
                out.push_str(&format!(" {}", support.label()));
                if !note.is_empty() {
                    notes.push(format!("**{}: {}.** {note}", agent.label(), feature.title().replace("**", "")));
                    out.push_str(&format!(" ({})", notes.len()));
                }
                out.push_str(" |");
            }
            out.push('\n');
        }
        out.push('\n');
        for (i, note) in notes.iter().enumerate() {
            out.push_str(&format!("{}. {note}\n", i + 1));
        }
        out
    }

    fn versions_table() -> String {
        let mut out = String::from("| CLI | Executável | Conferida com | Mais antiga que se sabe que funciona |\n| --- | --- | --- | --- |\n");
        for agent in AgentKind::ALL {
            let v = versions(agent);
            out.push_str(&format!("| {} | `{}` | {} | {} |\n", agent.label(), agent.binary(), v.checked, v.oldest.unwrap_or("não levantada")));
        }
        out
    }

    /// Troca o que está entre `<!-- matriz:nome -->` e `<!-- /matriz:nome -->`.
    fn fill(page: &str, name: &str, body: &str) -> String {
        let (open, close) = (format!("<!-- matriz:{name} -->\n"), format!("<!-- /matriz:{name} -->"));
        let start = page.find(&open).unwrap_or_else(|| panic!("falta {open} em {PAGE}")) + open.len();
        let end = start + page[start..].find(&close).unwrap_or_else(|| panic!("falta {close} em {PAGE}"));
        format!("{}\n{body}\n{}", &page[..start], &page[end..])
    }

    #[test]
    fn matriz_em_dia() {
        let crate_dir = std::env::var_os("CARGO_MANIFEST_DIR").expect("rode pelo cargo");
        let path = std::path::Path::new(&crate_dir).join("../..").join(PAGE);
        let page = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        // Um recurso que já funciona em alguma CLI é do agent-vision; os outros são o que dá para acrescentar.
        let (today, next): (Vec<Feature>, Vec<Feature>) =
            Feature::ALL.into_iter().partition(|f| AgentKind::ALL.into_iter().any(|a| support(a, *f).support.works()));
        let wanted = [("versoes", versions_table()), ("hoje", table(&today)), ("proximos", table(&next))]
            .iter()
            .fold(page.clone(), |page, (name, body)| fill(&page, name, body));
        if page == wanted {
            return;
        }
        assert_eq!(
            std::env::var("UPDATE_REFERENCE_DOCS").as_deref(),
            Ok("1"),
            "{PAGE} está desatualizada. Rode `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core matriz_em_dia`."
        );
        std::fs::write(&path, wanted).unwrap();
    }

    #[test]
    fn todo_recurso_aparece_uma_vez_e_o_que_foge_do_comum_tem_nota() {
        for (i, feature) in Feature::ALL.into_iter().enumerate() {
            assert!(!Feature::ALL[..i].contains(&feature), "{feature:?} repetido");
            // Pela declaração do enum: um recurso fora de `ALL` ficaria fora da página.
            assert_eq!(feature as usize, i, "{feature:?} fora de ordem ou faltando em Feature::ALL");
            for agent in AgentKind::ALL {
                let a = support(agent, feature);
                let explained = matches!(a.support, Support::Native | Support::Unknown) || !a.note.is_empty();
                assert!(explained, "{agent:?} {feature:?}: diga como ou por quê");
            }
        }
        assert_eq!(Feature::LiveEffort as usize + 1, Feature::ALL.len(), "recurso novo entra em Feature::ALL");
    }

    #[test]
    fn a_matriz_concorda_com_os_adapters() {
        for agent in AgentKind::ALL {
            let login = crate::adapters::of(agent).login_status_args().is_some();
            assert_eq!(support(agent, Feature::LoginCheck).support.works(), login, "{agent:?}");
        }
    }
}
