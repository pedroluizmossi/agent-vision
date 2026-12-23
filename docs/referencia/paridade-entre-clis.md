---
id: compatibilidade-das-clis
title: Compatibilidade das CLIs
title_en: CLI compatibility
category: concepts
order: 60
icon: Table2
keywords: [paridade, compatibilidade, matriz, versões, claude, codex, oh my pi, omp, antigravity, agy, parity, versions, support]
---

# Compatibilidade entre as CLIs

O agent-vision entrega as tarefas a quatro programas de linha de comando: Claude Code, Codex, Oh My Pi e Antigravity. Cada um
tem os próprios comandos, então nem todo recurso funciona igual em todos. Esta página mostra com quais versões o agent-vision foi
conferido, o que funciona em cada CLI, o que ainda dá para acrescentar e como cada integração funciona.

As tabelas de versões e de recursos saem do código (`crates/core/src/features.rs`) e um teste confere se estão em dia. Para
mudá-las, edite o código e rode `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core matriz_em_dia`.

## Versões

<!-- matriz:versoes -->

| CLI | Executável | Conferida com | Mais antiga que se sabe que funciona |
| --- | --- | --- | --- |
| Claude Code | `claude` | 2.1.353 | não levantada |
| Codex | `codex` | 0.179.0 | não levantada |
| Oh My Pi | `omp` | 19.8.6 | não levantada |
| Antigravity | `agy` | 1.6.2 | 1.5.30 |

<!-- /matriz:versoes -->

- **Conferida com** é a última versão em que alguém comparou o comportamento com a CLI de verdade. Uma mais nova costuma
  funcionar, mas pode ter mudado algo que ninguém viu ainda.
- O agent-vision não bloqueia nenhuma versão. Se a CLI não abrir uma conversa contínua, a tarefa roda abrindo a CLI a cada
  mensagem, e o log diz por quê.
- Para ver a versão que você tem, rode `<cli> --version` ou abra **Configurações → Sistema**.
- As CLIs mudam de formato sem avisar. Uma linha que o agent-vision não conhece aparece em **Formato dos logs**, na mesma tela.

O Windows tem pendências próprias, listadas em [Windows](../comecar/windows.md).

## O que funciona hoje

O recurso é do agent-vision, e cada CLI o atende do jeito que consegue:

| Na tabela | O que quer dizer |
| --- | --- |
| Sim | Funciona, por um meio da própria CLI. |
| Adaptado | Funciona por outro caminho. A nota diz o que muda. |
| Falta fazer | Não funciona ainda. A CLI tem um meio, que o agent-vision não usa. |
| Não levantado | Não funciona, e ninguém conferiu se a CLI tem um meio. |
| Não | Não funciona, e a CLI não tem um meio. |

A tabela vale com a [sessão viva](../conceitos/ciclo-da-tarefa.md#sessão-viva) ligada, que é o padrão: a CLI fica aberta entre
uma mensagem e outra da mesma tarefa.

<!-- matriz:hoje -->

| Recurso | Claude Code | Codex | Oh My Pi | Antigravity |
| --- | --- | --- | --- | --- |
| Resposta aparece enquanto é escrita | Sim | Sim | Sim | Sim |
| Raciocínio aparece enquanto é escrito | Sim | Falta fazer (1) | Sim | Não levantado (2) |
| Ferramenta aparece ao começar | Sim | Sim | Sim | Sim |
| Plano do agent | Sim | Sim | Sim | Sim |
| Mensagem no meio do turno (**Enviar agora**) | Sim | Sim | Sim | Sim |
| Cancelar para o comando | Sim | Sim | Adaptado (3) | Sim |
| Comando em segundo plano segura a tarefa | Sim | Sim | Sim (4) | Sim |
| Uso soma todas as chamadas do turno | Sim | Sim | Sim | Sim |
| Contexto em porcentagem | Sim | Sim | Sim | Sim |
| Aviso de nova tentativa do provedor | Sim | Sim | Sim (5) | Sim (6) |
| Pergunta com opções no fim do turno | Sim | Sim | Sim | Sim |
| Pergunta registrada, com o agent trabalhando (`question_*`) | Sim | Sim | Adaptado (7) | Sim |
| Pergunta que para o turno até a resposta | Sim | Falta fazer (8) | Falta fazer (9) | Sim |
| Ferramentas do agent-vision em só leitura | Sim | Sim | Sim | Sim |
| Conferir o login | Sim | Sim | Não (10) | Sim |
| Árvore de subagents da CLI | Sim | Sim | Sim | Adaptado (11) |
| Estado das sessões do terminal | Sim | Sim | Sim | Não (12) |

1. **Codex: Raciocínio aparece enquanto é escrito.** O resumo do raciocínio aparece inteiro, quando acaba. Os pedaços chegam em `item/reasoning/summaryTextDelta`.
2. **Antigravity: Raciocínio aparece enquanto é escrito.** O raciocínio não aparece na conversa. A CLI informa só quantos tokens ele usou.
3. **Oh My Pi: Cancelar para o comando.** Com um comando em segundo plano, a CLI não tem um pedido para encerrar só ele: o processo é encerrado, e a próxima mensagem retoma a sessão em outro.
4. **Oh My Pi: Comando em segundo plano segura a tarefa.** O turno da CLI fica aberto até o comando acabar. A conversa não lista o comando à parte.
5. **Oh My Pi: Aviso de nova tentativa do provedor.** A CLI tenta algumas vezes por conta própria antes do primeiro aviso, por cerca de 16 segundos no teste.
6. **Antigravity: Aviso de nova tentativa do provedor.** A CLI diz a tentativa e o motivo, não o máximo nem a hora da próxima. Conferido com a conexão cortada; um erro do servidor do modelo (5xx, limite de uso) não foi testado.
7. **Oh My Pi: Pergunta registrada, com o agent trabalhando (`question_*`).** As ferramentas chegam pela extensão do agent-vision, por `av_call`.
8. **Codex: Pergunta que para o turno até a resposta.** Pedido `item/tool/requestUserInput`, experimental. Não testado aqui.
9. **Oh My Pi: Pergunta que para o turno até a resposta.** Comando `set_ask_dialog` do modo RPC. Não testado aqui.
10. **Oh My Pi: Conferir o login.** A CLI não tem um comando de status de login.
11. **Antigravity: Árvore de subagents da CLI.** As ferramentas do subagent aparecem dentro da chamada que o abriu. A árvore das sessões abertas no terminal não.
12. **Antigravity: Estado das sessões do terminal.** A ponte só vê as conversas que ela mesma abre.

<!-- /matriz:hoje -->

No Antigravity, a tabela vale com o `av` no `PATH` do daemon. Sem ele, a CLI abre a cada mensagem, e **Enviar agora** espera o
fim do turno.

## O que dá para acrescentar

Nenhum destes recursos existe no agent-vision. A tabela registra o que já se sabe de cada CLI, para quem for implementar.
"Falta fazer" aqui diz que achamos um comando para isso, e a nota diz se ele foi testado.

<!-- matriz:proximos -->

| Recurso | Claude Code | Codex | Oh My Pi | Antigravity |
| --- | --- | --- | --- | --- |
| Ver quais servidores MCP do usuário conectaram | Falta fazer (1) | Falta fazer (2) | Não levantado | Falta fazer (3) |
| Pergunta paralela, sem parar o trabalho | Falta fazer (4) | Falta fazer (5) | Não levantado (6) | Falta fazer (7) |
| Voltar a conversa a uma mensagem | Falta fazer (8) | Falta fazer (9) | Falta fazer (10) | Falta fazer (11) |
| Voltar os arquivos a uma mensagem | Falta fazer (12) | Não (13) | Não levantado | Não levantado (14) |
| Ramificar a conversa | Falta fazer (15) | Falta fazer (16) | Falta fazer (17) | Falta fazer (18) |
| O que ocupa o contexto, por parte | Falta fazer (19) | Não levantado | Não levantado | Não levantado |
| Trocar o esforço sem reabrir a CLI | Falta fazer (20) | Falta fazer (21) | Falta fazer (22) | Não levantado |

1. **Claude Code: Ver quais servidores MCP do usuário conectaram.** Controle `mcp_status`. Respondeu na 2.1.357.
2. **Codex: Ver quais servidores MCP do usuário conectaram.** Pedido `mcpServerStatus/list` e aviso `mcpServer/startupStatus/updated`. O aviso chegou na 0.179.0.
3. **Antigravity: Ver quais servidores MCP do usuário conectaram.** Chamada `GetMcpServerStates` do hub, achada na 1.6.3. Não testada aqui.
4. **Claude Code: Pergunta paralela, sem parar o trabalho.** Controle `side_question`. Na 2.1.357, respondeu com o contexto da conversa durante um turno.
5. **Codex: Pergunta paralela, sem parar o trabalho.** Não há um pedido próprio. O caminho seria perguntar numa cópia da conversa (`thread/fork`). Não testado aqui.
6. **Oh My Pi: Pergunta paralela, sem parar o trabalho.** O terminal dela tem `/btw`. No modo RPC só achamos o histórico dessas perguntas (`get_btw_history`).
7. **Antigravity: Pergunta paralela, sem parar o trabalho.** Não achamos uma chamada própria. O caminho seria perguntar numa cópia da conversa (`ForkConversation`). Não testado aqui.
8. **Claude Code: Voltar a conversa a uma mensagem.** Controle `rewind_conversation`. Na 2.1.357, o agent deixou de lembrar da mensagem desfeita.
9. **Codex: Voltar a conversa a uma mensagem.** Pedido `thread/revert`, que volta até antes de um turno. Não testado aqui.
10. **Oh My Pi: Voltar a conversa a uma mensagem.** Comando `navigate_tree` do modo RPC, que vai a um ponto da conversa. Não testado aqui.
11. **Antigravity: Voltar a conversa a uma mensagem.** Chamada `RevertToCascadeStep` do hub, achada na 1.6.3. Não testada aqui.
12. **Claude Code: Voltar os arquivos a uma mensagem.** Controle `rewind_files`, com `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING=1` ao abrir a CLI. Na 2.1.357, desfez uma edição da ferramenta `Edit`. Não foi conferido com arquivos mudados por um comando.
13. **Codex: Voltar os arquivos a uma mensagem.** O `thread/revert` muda só o histórico: a descrição dele diz que os arquivos ficam como estão.
14. **Antigravity: Voltar os arquivos a uma mensagem.** O hub tem `GetRevertPreview`, mas não conferimos se o `RevertToCascadeStep` mexe nos arquivos.
15. **Claude Code: Ramificar a conversa.** Opção `--fork-session`, junto de `--resume`. Não testada aqui.
16. **Codex: Ramificar a conversa.** Pedido `thread/fork`, inteira ou até um turno. Não testado aqui.
17. **Oh My Pi: Ramificar a conversa.** Comando `fork` do modo RPC. Não testado aqui.
18. **Antigravity: Ramificar a conversa.** Chamada `ForkConversation` do hub, achada na 1.6.3. Não testada aqui.
19. **Claude Code: O que ocupa o contexto, por parte.** Controle `get_context_usage`. Respondeu na 2.1.357, com MCP, skills e o resto em separado.
20. **Claude Code: Trocar o esforço sem reabrir a CLI.** O Claude Desktop troca opções da sessão aberta por um controle. Não testado aqui.
21. **Codex: Trocar o esforço sem reabrir a CLI.** O `turn/start` já leva o esforço de cada turno, mas o agent-vision ainda reabre a CLI quando ele muda.
22. **Oh My Pi: Trocar o esforço sem reabrir a CLI.** Comando `set_thinking_level` do modo RPC. Não testado aqui.

<!-- /matriz:proximos -->

## Como cada CLI se integra

O daemon abre a CLI como um processo comum, com o seu usuário e o login que você já fez nela. Os dois trocam mensagens em JSON, e
o que a CLI responde vira os mesmos eventos (texto, ferramenta, resultado) em todas. O caminho completo está em
[Arquitetura](../conceitos/arquitetura.md#de-uma-tarefa-a-um-processo-e-de-volta).

### Com a sessão viva

| | Claude Code | Codex | Oh My Pi | Antigravity |
| --- | --- | --- | --- | --- |
| Processo | `claude -p` com `stream-json` na entrada e na saída | `codex app-server` | `omp --mode rpc` | `av agy-hub`, que abre o `agy --hub` |
| Protocolo | uma mensagem JSON por linha, mais mensagens de controle | JSON-RPC 2.0 | um comando JSON por linha | JSON por linha até a ponte; dela ao hub, Connect RPC em `127.0.0.1` |
| Começar um turno | mensagem `user` | `turn/start` | `prompt` | `user` |
| **Enviar agora** | mensagem `user` e o controle `interrupt` com `send_now` | `turn/steer` | `steer` | `steer` |
| Cancelar | controle `interrupt` | `turn/interrupt` e `thread/backgroundTerminals/clean` | `abort` | `interrupt`, que para também os subagents |
| Função e instruções | `--append-system-prompt` | `developerInstructions`, ao abrir a conversa | `--append-system-prompt` | no começo da primeira mensagem |
| Ferramentas do agent-vision | MCP por HTTP | MCP por HTTP | extensão própria | MCP por stdio, com `av mcp task` |
| Continuar depois de fechar | `--resume` | `thread/resume` | `--resume` | `--conversation` |

O protocolo do hub do Antigravity e parte dos controles do Claude Code não são documentados por quem os faz, e os pedidos
`thread/backgroundTerminals` do Codex são experimentais. São os pontos que mais podem quebrar numa atualização.

### Abrindo a CLI a cada mensagem

É o que vale com `AV_LIVE_SESSIONS=0` ([Ambiente](ambiente.md)) ou quando a sessão viva não abre. A conversa continua, retomada
pelo id da sessão, mas cada mensagem paga a abertura da CLI.

| CLI | Comando |
| --- | --- |
| Claude Code | `claude -p --output-format stream-json` |
| Codex | `codex exec --json` |
| Oh My Pi | `omp --print --mode json` |
| Antigravity | `agy --input-format stream-json --output-format stream-json` |

O que cada nível de autonomia libera em cada CLI está em [Autonomia](autonomia.md).

## Mais detalhes

- [ADR 0058](../contribuir/decisoes/0058-matriz-de-compatibilidade.md): por que a matriz fica no código.
- [ADR 0052](../contribuir/decisoes/0052-paridade-entre-as-clis.md): o que muda de uma CLI para outra no meio de um turno.
- [ADR 0028](../contribuir/decisoes/0028-sessao-viva-do-claude-code.md) e
  [ADR 0057](../contribuir/decisoes/0057-hub-do-antigravity.md): a sessão viva e o hub do Antigravity.
- [Adicionar um agent](../contribuir/adicionar-agent.md): o passo a passo para uma CLI nova.
