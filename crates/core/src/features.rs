//! A matriz de compatibilidade (ADR 0058): o que cada CLI atende dos recursos do agent-vision, e como.
//!
//! - **O recurso é do agent-vision, não de uma CLI.** Cada CLI responde a todos os [`Feature`]: um recurso novo ou uma CLI
//!   nova não compila sem a resposta ([`support`]).
//! - **Só vale o que foi conferido.** [`Support::Available`] é um meio achado na CLI e ainda não usado aqui; sem saber,
//!   é [`Support::Unknown`], nunca um palpite.
//! - A nota diz o que o leitor precisa saber para usar ou para implementar. O protocolo em si fica no `//!` do adapter.
//! - As tabelas de `docs/referencia/paridade-entre-clis.md` saem daqui. Para regerar:
//!   `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core matriz_em_dia`.

use serde::{Deserialize, Serialize};

use crate::model::AgentKind;

/// Um recurso do agent-vision que depende da CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "core.ts")]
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
    CompactionLimit,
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
    SlashCommands,
    ContextBreakdown,
    LiveEffort,
    ToBackground,
    BackgroundOutput,
    StopBackground,
    AgentFolder,
}

impl Feature {
    /// Na ordem da página.
    pub const ALL: [Feature; 30] = [
        Feature::PartialAnswer,
        Feature::PartialThinking,
        Feature::ToolStart,
        Feature::Plan,
        Feature::SendNow,
        Feature::StopCommand,
        Feature::Background,
        Feature::TurnUsage,
        Feature::ContextPercent,
        Feature::CompactionLimit,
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
        Feature::SlashCommands,
        Feature::ContextBreakdown,
        Feature::LiveEffort,
        Feature::ToBackground,
        Feature::BackgroundOutput,
        Feature::StopBackground,
        Feature::AgentFolder,
    ];

    /// Só existe com a sessão viva. Os outros valem também com a CLI aberta a cada mensagem, inteiros ou em parte.
    pub fn needs_live(self) -> bool {
        matches!(self, Feature::McpStatus | Feature::SideQuestion | Feature::RewindConversation | Feature::RewindFiles | Feature::ContextBreakdown | Feature::ToBackground | Feature::BackgroundOutput | Feature::StopBackground)
    }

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
            Feature::CompactionLimit => "Limite de compactação escolhido no agent-vision",
            Feature::Retry => "Aviso de nova tentativa do provedor",
            Feature::ChoicesAtTurnEnd => "Pergunta com opções no fim do turno",
            Feature::RegisteredQuestion => "Pergunta registrada, com o agent trabalhando (`question_*`)",
            Feature::BlockingQuestion => "Pergunta que para o turno até a resposta",
            Feature::ReadOnlyTools => "Ferramentas do agent-vision em só leitura",
            Feature::LoginCheck => "Conferir o login",
            Feature::Subagents => "Subagents da CLI: estado e conversa de cada um",
            Feature::TerminalState => "Estado das sessões do terminal",
            Feature::McpStatus => "Ver quais servidores MCP do usuário conectaram",
            Feature::SideQuestion => "Pergunta paralela, sem parar o trabalho",
            Feature::RewindConversation => "Voltar a conversa a uma mensagem",
            Feature::RewindFiles => "Voltar os arquivos a uma mensagem",
            Feature::ForkConversation => "Ramificar a conversa",
            Feature::SlashCommands => "Comandos de barra e skills no campo da conversa (`/`)",
            Feature::ContextBreakdown => "O que ocupa o contexto, por parte",
            Feature::LiveEffort => "Trocar o esforço sem reabrir a CLI",
            Feature::ToBackground => "Mandar o comando em andamento para o segundo plano",
            Feature::BackgroundOutput => "Ver o comando em segundo plano e a saída dele",
            Feature::StopBackground => "Parar só um comando em segundo plano",
            Feature::AgentFolder => "Pasta e branch seguem o agent quando ele troca de worktree",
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
        AgentKind::ClaudeCode => Versions { checked: "2.1.358", oldest: None },
        AgentKind::Codex => Versions { checked: "0.179.0", oldest: None },
        AgentKind::Omp => Versions { checked: "19.8.6", oldest: None },
        AgentKind::Agy => Versions { checked: "1.6.4", oldest: Some("1.5.30") },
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
        Feature::PartialThinking => answer(Native, "Só o resumo, que o daemon pede à CLI. Conferido com a 2.1.358."),
        Feature::PartialAnswer
        | Feature::ToolStart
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
        | Feature::TerminalState
        | Feature::McpStatus
        | Feature::SideQuestion
        | Feature::RewindConversation
        | Feature::ForkConversation => YES,
        Feature::CompactionLimit => answer(Native, "Pela variável `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, que vence o valor por modelo do `settings.json`. A CLI compacta um pouco antes do limite. Conferido com a 2.1.358 pelo `/context`, sem encher uma conversa."),
        Feature::Subagents => answer(Native, "Nas tarefas, nos chats e nas sessões do terminal. Conferido com a 2.1.358."),
        Feature::Plan => answer(Native, "Pela ferramenta `update_plan` do agent-vision, sempre carregada: a da CLI fica atrás de uma busca que o agent não faz sozinho (conferido com a 2.1.358). Tarefa só leitura não a recebe."),
        Feature::RewindFiles => answer(Native, "Voltam os arquivos que as ferramentas de edição da CLI mudaram ou criaram, inteiros: uma edição sua neles desde então se perde. O que um comando mudou fica."),
        Feature::SlashCommands => answer(Native, "Os embutidos, os do projeto e as skills. Os que só servem à TUI ficam de fora."),
        Feature::ContextBreakdown => answer(Native, "Pelo controle `get_context_usage`, sem chamar o modelo. Conferido com a 2.1.358."),
        Feature::LiveEffort => YES,
        Feature::ToBackground => answer(Native, "Também passa os subagents que seguram o turno. A CLI só aceita uns segundos depois de o comando começar."),
        Feature::BackgroundOutput => answer(Native, "Lida do arquivo em que a CLI grava a saída. Um subagent não tem: o trabalho dele aparece na conversa."),
        Feature::StopBackground => YES,
        Feature::AgentFolder => answer(Native, "Pelo `EnterWorktree` e pelo `ExitWorktree`. Um `cd` no comando não conta. Conferido com a 2.1.358."),
    }
}

fn codex(feature: Feature) -> Answer {
    use Support::*;
    match feature {
        Feature::PartialAnswer
        | Feature::ToolStart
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
        | Feature::TerminalState
        | Feature::McpStatus
        | Feature::RewindConversation
        | Feature::ForkConversation => YES,
        Feature::CompactionLimit => answer(Native, "Pela chave `model_auto_compact_token_limit`. Com a 0.179.0, a compactação começou no limite; o fim dela não foi conferido."),
        Feature::Subagents => answer(Native, "Nas sessões do terminal, com registros reais. Nas tarefas e nos chats, pelo esquema do `app-server` 0.179.0 e com registros de teste: falta conferir com uma execução real."),
        Feature::Plan => answer(Native, "A ferramenta `update_plan` vem desligada na 0.179.0; o daemon a liga e orienta o agent a usá-la em trabalho com várias etapas. Conferido só até o pedido ao provedor, sem uma resposta real do modelo."),
        Feature::PartialThinking => answer(Native, "Só o resumo, que é o que a CLI mostra, e com a sessão viva. O daemon o pede quando o seu `config.toml` não escolhe um. Conferido com a 0.179.0 e um provedor de teste."),
        Feature::BlockingQuestion => answer(Native, "Pelo recurso `default_mode_request_user_input`, que a CLI marca como em desenvolvimento e o daemon liga. Só o agent principal pergunta. Conferido com a 0.179.0 e um provedor de teste."),
        Feature::SideQuestion => answer(Adapted, "A pergunta vai a uma cópia só leitura da conversa, que não é gravada."),
        Feature::RewindFiles => answer(Missing, "O `thread/revert` muda só o histórico: a descrição dele diz que os arquivos ficam como estão."),
        Feature::SlashCommands => answer(Adapted, "`/compact`, `/review` e as skills, cada um pelo pedido próprio do `app-server`, só com a sessão viva. O `/review` e o `/compact` foram conferidos só até o turno abrir, sem resposta do modelo."),
        Feature::ContextBreakdown => answer(Missing, "A CLI só informa os totais: não há um pedido que dê a divisão no `app-server` da 0.179.0."),
        Feature::LiveEffort => answer(Native, "Vale a partir do turno seguinte. No meio de um turno, a CLI depende de um recurso ainda em desenvolvimento."),
        Feature::ToBackground => answer(Adapted, "Uma mensagem curta entra no turno e pede para o agent seguir sem esperar o comando."),
        Feature::BackgroundOutput => answer(Native, "A CLI não manda a primeira linha da saída."),
        Feature::StopBackground => YES,
        Feature::AgentFolder => UNKNOWN,
    }
}

fn omp(feature: Feature) -> Answer {
    use Support::*;
    match feature {
        Feature::PartialAnswer
        | Feature::PartialThinking
        | Feature::ToolStart
        | Feature::SendNow
        | Feature::TurnUsage
        | Feature::ContextPercent
        | Feature::ChoicesAtTurnEnd
        | Feature::ReadOnlyTools
        | Feature::TerminalState
        | Feature::ForkConversation => YES,
        Feature::CompactionLimit => answer(Native, "Por um arquivo de configuração a mais (`--config`), que desliga os limites por modelo do usuário. Conferido com a 19.8.14."),
        Feature::Subagents => answer(Native, "Nas tarefas, nos chats e nas sessões do terminal. Conferido com a 19.8.6."),
        Feature::Plan => answer(Native, "O daemon orienta o agent a usar a ferramenta `todo` em trabalho com várias etapas; no teste, ele não montou o plano sem a orientação."),
        Feature::StopCommand => answer(
            Adapted,
            "Com um comando em segundo plano, a CLI não tem um pedido para encerrar só ele: o processo é encerrado, e a próxima \
             mensagem retoma a sessão em outro.",
        ),
        Feature::Background => answer(Native, "O turno da CLI fica aberto até o comando acabar."),
        Feature::Retry => answer(Native, "A CLI tenta algumas vezes por conta própria antes do primeiro aviso, por cerca de 16 segundos no teste."),
        Feature::RegisteredQuestion => answer(Adapted, "As ferramentas chegam pela extensão do agent-vision, por `av_call`."),
        Feature::BlockingQuestion => answer(Available, "Comando `set_ask_dialog` do modo RPC. Não testado aqui."),
        Feature::LoginCheck => answer(Missing, "A CLI não tem um comando de status de login."),
        Feature::McpStatus => answer(Missing, "A CLI diz quais servidores estão ligados, não se eles conectaram."),
        Feature::SideQuestion => answer(Adapted, "A pergunta vai a outro processo, só leitura, sobre uma cópia temporária da sessão. É a mais demorada."),
        Feature::RewindConversation => answer(Adapted, "A CLI grava uma sessão nova até antes da mensagem, e a tarefa passa para ela. A antiga continua na lista de sessões."),
        Feature::RewindFiles => answer(Missing, "Voltar a conversa não mexe nos arquivos (conferido com a 19.8.6)."),
        Feature::SlashCommands => answer(Native, "`/compact`, `/context`, `/usage`, as skills, os comandos em arquivo e os prompts de MCP, só com a sessão viva. Os que são código (`/review`) ficam de fora: podem abrir um diálogo que ninguém responde. Conferido com a 19.8.14."),
        Feature::ContextBreakdown => answer(Native, "Pelo comando `get_context_breakdown`, sem chamar o modelo. Conferido com a 19.9.1."),
        Feature::LiveEffort => YES,
        Feature::ToBackground => answer(Adapted, "Uma mensagem curta entra no turno e solta o comando. A CLI também o solta sozinha depois de 60 segundos."),
        Feature::BackgroundOutput => YES,
        Feature::StopBackground => answer(Missing, "Só dá para cancelar a tarefa, o que encerra o processo da CLI."),
        Feature::AgentFolder => UNKNOWN,
    }
}

fn agy(feature: Feature) -> Answer {
    use Support::*;
    match feature {
        Feature::PartialAnswer
        | Feature::ToolStart
        | Feature::SendNow
        | Feature::StopCommand
        | Feature::Background
        | Feature::TurnUsage
        | Feature::ContextPercent
        | Feature::ChoicesAtTurnEnd
        | Feature::RegisteredQuestion
        | Feature::BlockingQuestion
        | Feature::ReadOnlyTools
        | Feature::LoginCheck
        | Feature::McpStatus
        | Feature::RewindConversation
        | Feature::ForkConversation => YES,
        Feature::Plan => answer(Native, "O agent às vezes monta o plano sozinho; o daemon o orienta a usar `update_steps` em trabalho com várias etapas."),
        Feature::PartialThinking => answer(Native, "Só com a sessão viva. Abrindo a CLI a cada mensagem, ela informa só quantos tokens ele usou. Conferido com a 1.6.4."),
        Feature::Retry => answer(
            Native,
            "A CLI diz a tentativa e o motivo, não o máximo nem a hora da próxima. Conferido com a conexão cortada; um erro do \
             servidor do modelo (5xx, limite de uso) não foi testado.",
        ),
        Feature::CompactionLimit => answer(Adapted, "Na sessão viva, vai em cada mensagem ao hub, que ignora a `AGY_CLI_AUTO_COMPACT_OVERRIDE`. Conferido com a 1.6.4."),
        Feature::Subagents => answer(Adapted, "Nas tarefas e nos chats. Conferido com a 1.6.4. Nas sessões abertas no terminal, não."),
        Feature::TerminalState => answer(
            Adapted,
            "A CLI não avisa quando a sessão fecha: ela some do mural quando o último sinal expira. O fim do turno com subagents \
             trabalhando aparece como **Aguardando prompt**. Conferido com a 1.6.4.",
        ),
        Feature::SideQuestion => answer(Adapted, "A pergunta vai a uma cópia só leitura da conversa, apagada no fim."),
        Feature::RewindFiles => answer(Native, "Voltam os arquivos que as ferramentas de edição da CLI mudaram ou criaram, inteiros: uma edição sua neles desde então se perde. O que um comando mudou fica."),
        Feature::SlashCommands => answer(Native, "Os da CLI (`/plan`, `/goal`...) e as skills, só com a sessão viva. O `/compact` não funciona por mensagem e fica de fora."),
        Feature::ContextBreakdown => answer(Native, "O hub a manda com cada chamada ao modelo. Conferido com a 1.6.7."),
        Feature::LiveEffort => answer(Native, "O esforço escolhe a variante do modelo, que vai em cada mensagem."),
        Feature::ToBackground => answer(Missing, "A CLI não tem um pedido para isso, e nem precisa: ela espera um comando por até 10 segundos e o deixa em segundo plano."),
        Feature::BackgroundOutput => answer(Native, "Lida do arquivo em que a CLI grava a saída, na pasta da conversa."),
        Feature::StopBackground => YES,
        Feature::AgentFolder => UNKNOWN,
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
        assert_eq!(Feature::AgentFolder as usize + 1, Feature::ALL.len(), "recurso novo entra em Feature::ALL");
    }

    #[test]
    fn a_matriz_concorda_com_os_adapters() {
        for agent in AgentKind::ALL {
            let login = crate::adapters::of(agent).login_status_args().is_some();
            assert_eq!(support(agent, Feature::LoginCheck).support.works(), login, "{agent:?}");
        }
    }
}
