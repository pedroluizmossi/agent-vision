# 0020. Delegação pelas sessões do terminal

- **Estado:** aceita e implementada (`crates/core/src/manager/hub.rs`, `orchestration.rs`,
  `crates/daemon/src/mcp.rs`, `crates/cli/src/mcp.rs`). O teto de `edit` sem pedido foi substituído pela
  [0050](0050-dois-niveis-de-autonomia.md)
- **Data:** 2026-11-29

## Contexto

O `av mcp` ([0013](0013-conexoes-e-skills-no-daemon.md)) entregava ao terminal só conexões e skills: delegar
exigia ser uma tarefa com turno aberto. Quem conversa com uma CLI fora do app (Claude Code, Kiro, Gemini e
qualquer outra que fale MCP) não conseguia usar o agent-vision.

## Decisão

**O MCP do terminal entrega as ferramentas de orquestração às sessões abertas nos projetos cadastrados, até a
autonomia que o usuário escolheu em cada um.** As CLIs externas *usam* o daemon; quem executa continua sendo o Claude Code, o
Codex e o Oh My Pi. Nenhuma precisa de adapter.

- **Por projeto: total por padrão** (escolha do usuário, pela conveniência), com a opção de só leitura, edição ou
  desligada. Fica em `settings` e só o
  token mestre a muda: em `ProjectDefaults`, um token `projects:write`, um plugin ou um bundle aumentaria o que o usuário baixou.
- **O teto é aplicado no daemon.** Sem pedido explícito vale no máximo `edit`, mesmo com teto total ou com um
  preset `full`. Baixar o teto bloqueia `send` e `merge` nas tarefas que passam dele.
- **A sessão não vira tarefa.** O que ela delega é tarefa de topo com `Task.terminal` (sessão, CLI e projeto),
  então os tetos diários, a fila e a pausa do projeto valem. `max_active` conta as que rodam, de todos os terminais do projeto (acima dele, fila: [ADR 0023](0023-fila-de-subtarefas.md)).
- **A sessão só alcança o que delegou.** O `av mcp` a identifica pela CLI que o abriu (pid, hora de início e
  boot), então reconectar o MCP não perde as tarefas.
- **Sem `notify` nem `work_item`:** não há turno para acordar nem item atribuído. `wait` espera 50 s por padrão,
  porque algumas CLIs cortam a chamada em 60 s. As ferramentas levam `readOnlyHint`/`destructiveHint`.
- **Toda CLI que o daemon abre para um agent leva `AV_TASK`**, e o `av mcp` procura a marca em todos os
  processos acima. Antes valia o `AV_MCP_TOKEN`, que uma tarefa só leitura sem ferramentas não recebe: ela
  alcançaria estas ferramentas e delegaria com mais autonomia que a própria. *No Windows, sem `/proc`, a marca
  é o job das tarefas, em que toda CLI de agent abre: ver [0027](0027-linux-e-windows-nativos.md).*

- **O `av` traz a skill `agent-vision`** (`cli_skill.rs`), instalada nas CLIs junto da ligação e só a pedido. É
  orientação: as regras que precisam valer ficam no daemon e no texto das ferramentas.

## Consequências

- **O teto evita acidente; não é isolamento.** Uma CLI com shell, rodando como o usuário, lê o token mestre e
  pode chamar a API direto, forjar a sessão ou limpar a marca. O nome da CLI é só informação. Com teto total, que é o padrão, um texto
  malicioso lido pelo agent pode pedir uma tarefa sem sandbox: a única barreira é a aprovação da CLI.
- Fechar a CLI não encerra as tarefas; elas ficam no app, e uma sessão nova não as alcança.
- Um `av` antigo não manda a sessão e fica sem as ferramentas.

## Alternativas consideradas

- **Uma tarefa raiz por sessão:** pediria um agent, um turno e um fim que o daemon não controla, e poria
  tarefas fantasmas nas listas e no custo.
- **Dar a CLI `av` ao agent:** é o token mestre inteiro, sem teto nem alcance.
- **Executar Kiro e Gemini como agents:** é outro trabalho (adapter, modelos, autonomia, retomada e custo de
  cada um), que fica para decisões próprias.
