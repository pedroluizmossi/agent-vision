---
id: compatibilidade-das-clis
title: Compatibilidade das CLIs
title_en: CLI compatibility
category: reference
order: 90
icon: Table2
keywords: [paridade, compatibilidade, matriz, versões, claude, codex, oh my pi, omp, antigravity, agy, parity, versions, support]
---

# Compatibilidade entre as CLIs

Antes de trocar de agent, procure o recurso em [O que funciona hoje](#o-que-funciona-hoje).
Compare as colunas de Claude Code, Codex, Oh My Pi e Antigravity e confira
[as versões verificadas](#versões). A seção [Como cada CLI se integra](#como-cada-cli-se-integra)
explica as diferenças de comportamento.

As tabelas de versões e de recursos saem do código (`crates/core/src/features.rs`) e um teste confere se estão em dia. Para
mudá-las, edite o código e rode `UPDATE_REFERENCE_DOCS=1 cargo test -p av-core matriz_em_dia`.

## Versões

<!-- matriz:versoes -->

| CLI | Executável | Conferida com | Mais antiga que se sabe que funciona |
| --- | --- | --- | --- |
| Claude Code | `claude` | 2.1.358 | não levantada |
| Codex | `codex` | 0.179.0 | não levantada |
| Oh My Pi | `omp` | 19.8.6 | não levantada |
| Antigravity | `agy` | 1.6.4 | 1.5.30 |

<!-- /matriz:versoes -->

- **Conferida com** é a última versão em que alguém comparou o comportamento com a CLI de verdade. Uma mais nova costuma
  funcionar, mas pode ter mudado algo que ninguém viu ainda.
- Nem toda linha das tabelas é conferida de novo a cada versão. As notas citam a versão quando ela importa.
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
| Raciocínio aparece enquanto é escrito | Sim (1) | Sim (2) | Sim | Sim (3) |
| Ferramenta aparece ao começar | Sim | Sim | Sim | Sim |
| Plano do agent | Sim (4) | Sim (5) | Sim (6) | Sim (7) |
| Mensagem no meio do turno (**Enviar agora**) | Sim | Sim | Sim | Sim |
| Cancelar para o comando | Sim | Sim | Adaptado (8) | Sim |
| Comando em segundo plano segura a tarefa | Sim | Sim | Sim (9) | Sim |
| Uso soma todas as chamadas do turno | Sim | Sim | Sim | Sim |
| Contexto em porcentagem | Sim | Sim | Sim | Sim |
| Limite de compactação escolhido no agent-vision | Sim (10) | Sim (11) | Sim (12) | Adaptado (13) |
| Aviso de nova tentativa do provedor | Sim | Sim | Sim (14) | Sim (15) |
| Pergunta com opções no fim do turno | Sim | Sim | Sim | Sim |
| Pergunta registrada, com o agent trabalhando (`question_*`) | Sim | Sim | Adaptado (16) | Sim |
| Pergunta que para o turno até a resposta | Sim | Sim (17) | Falta fazer (18) | Sim |
| Ferramentas do agent-vision em só leitura | Sim | Sim | Sim | Sim |
| Conferir o login | Sim | Sim | Não (19) | Sim |
| Subagents da CLI: estado e conversa de cada um | Sim (20) | Sim (21) | Sim (22) | Adaptado (23) |
| Estado das sessões do terminal | Sim | Sim | Sim | Adaptado (24) |
| Ver quais servidores MCP do usuário conectaram | Sim | Sim | Não (25) | Sim |
| Pergunta paralela, sem parar o trabalho | Sim | Adaptado (26) | Adaptado (27) | Adaptado (28) |
| Voltar a conversa a uma mensagem | Sim | Sim | Adaptado (29) | Sim |
| Voltar os arquivos a uma mensagem | Sim (30) | Não (31) | Não (32) | Sim (33) |
| Ramificar a conversa | Sim | Sim | Sim | Sim |
| Comandos de barra e skills no campo da conversa (`/`) | Sim (34) | Adaptado (35) | Sim (36) | Sim (37) |
| O que ocupa o contexto, por parte | Sim (38) | Não (39) | Sim (40) | Sim (41) |
| Trocar o esforço sem reabrir a CLI | Sim | Sim (42) | Sim | Sim (43) |
| Mandar o comando em andamento para o segundo plano | Sim (44) | Adaptado (45) | Adaptado (46) | Não (47) |
| Ver o comando em segundo plano e a saída dele | Sim (48) | Sim (49) | Sim | Sim (50) |
| Parar só um comando em segundo plano | Sim | Sim | Não (51) | Sim |
| Pasta e branch seguem o agent quando ele troca de worktree | Sim (52) | Não levantado | Não levantado | Não levantado |

1. **Claude Code: Raciocínio aparece enquanto é escrito.** Só o resumo, que o daemon pede à CLI. Conferido com a 2.1.358.
2. **Codex: Raciocínio aparece enquanto é escrito.** Só o resumo, que é o que a CLI mostra, e com a sessão viva. O daemon o pede quando o seu `config.toml` não escolhe um. Conferido com a 0.179.0 e um provedor de teste.
3. **Antigravity: Raciocínio aparece enquanto é escrito.** Só com a sessão viva. Abrindo a CLI a cada mensagem, ela informa só quantos tokens ele usou. Conferido com a 1.6.4.
4. **Claude Code: Plano do agent.** Pela ferramenta `update_plan` do agent-vision, sempre carregada: a da CLI fica atrás de uma busca que o agent não faz sozinho (conferido com a 2.1.358). Tarefa só leitura não a recebe.
5. **Codex: Plano do agent.** A ferramenta `update_plan` vem desligada na 0.179.0; o daemon a liga e orienta o agent a usá-la em trabalho com várias etapas. Conferido só até o pedido ao provedor, sem uma resposta real do modelo.
6. **Oh My Pi: Plano do agent.** O daemon orienta o agent a usar a ferramenta `todo` em trabalho com várias etapas; no teste, ele não montou o plano sem a orientação.
7. **Antigravity: Plano do agent.** O agent às vezes monta o plano sozinho; o daemon o orienta a usar `update_steps` em trabalho com várias etapas.
8. **Oh My Pi: Cancelar para o comando.** Com um comando em segundo plano, a CLI não tem um pedido para encerrar só ele: o processo é encerrado, e a próxima mensagem retoma a sessão em outro.
9. **Oh My Pi: Comando em segundo plano segura a tarefa.** O turno da CLI fica aberto até o comando acabar.
10. **Claude Code: Limite de compactação escolhido no agent-vision.** Pela variável `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, que vence o valor por modelo do `settings.json`. A CLI compacta um pouco antes do limite. Conferido com a 2.1.358 pelo `/context`, sem encher uma conversa.
11. **Codex: Limite de compactação escolhido no agent-vision.** Pela chave `model_auto_compact_token_limit`. Com a 0.179.0, a compactação começou no limite; o fim dela não foi conferido.
12. **Oh My Pi: Limite de compactação escolhido no agent-vision.** Por um arquivo de configuração a mais (`--config`), que desliga os limites por modelo do usuário. Conferido com a 19.8.14.
13. **Antigravity: Limite de compactação escolhido no agent-vision.** Na sessão viva, vai em cada mensagem ao hub, que ignora a `AGY_CLI_AUTO_COMPACT_OVERRIDE`. Conferido com a 1.6.4.
14. **Oh My Pi: Aviso de nova tentativa do provedor.** A CLI tenta algumas vezes por conta própria antes do primeiro aviso, por cerca de 16 segundos no teste.
15. **Antigravity: Aviso de nova tentativa do provedor.** A CLI diz a tentativa e o motivo, não o máximo nem a hora da próxima. Conferido com a conexão cortada; um erro do servidor do modelo (5xx, limite de uso) não foi testado.
16. **Oh My Pi: Pergunta registrada, com o agent trabalhando (`question_*`).** As ferramentas chegam pela extensão do agent-vision, por `av_call`.
17. **Codex: Pergunta que para o turno até a resposta.** Pelo recurso `default_mode_request_user_input`, que a CLI marca como em desenvolvimento e o daemon liga. Só o agent principal pergunta. Conferido com a 0.179.0 e um provedor de teste.
18. **Oh My Pi: Pergunta que para o turno até a resposta.** Comando `set_ask_dialog` do modo RPC. Não testado aqui.
19. **Oh My Pi: Conferir o login.** A CLI não tem um comando de status de login.
20. **Claude Code: Subagents da CLI: estado e conversa de cada um.** Nas tarefas, nos chats e nas sessões do terminal. Conferido com a 2.1.358.
21. **Codex: Subagents da CLI: estado e conversa de cada um.** Nas sessões do terminal, com registros reais. Nas tarefas e nos chats, pelo esquema do `app-server` 0.179.0 e com registros de teste: falta conferir com uma execução real.
22. **Oh My Pi: Subagents da CLI: estado e conversa de cada um.** Nas tarefas, nos chats e nas sessões do terminal. Conferido com a 19.8.6.
23. **Antigravity: Subagents da CLI: estado e conversa de cada um.** Nas tarefas e nos chats. Conferido com a 1.6.4. Nas sessões abertas no terminal, não.
24. **Antigravity: Estado das sessões do terminal.** A CLI não avisa quando a sessão fecha: ela some do mural quando o último sinal expira. O fim do turno com subagents trabalhando aparece como **Aguardando prompt**. Conferido com a 1.6.4.
25. **Oh My Pi: Ver quais servidores MCP do usuário conectaram.** A CLI diz quais servidores estão ligados, não se eles conectaram.
26. **Codex: Pergunta paralela, sem parar o trabalho.** A pergunta vai a uma cópia só leitura da conversa, que não é gravada.
27. **Oh My Pi: Pergunta paralela, sem parar o trabalho.** A pergunta vai a outro processo, só leitura, sobre uma cópia temporária da sessão. É a mais demorada.
28. **Antigravity: Pergunta paralela, sem parar o trabalho.** A pergunta vai a uma cópia só leitura da conversa, apagada no fim.
29. **Oh My Pi: Voltar a conversa a uma mensagem.** A CLI grava uma sessão nova até antes da mensagem, e a tarefa passa para ela. A antiga continua na lista de sessões.
30. **Claude Code: Voltar os arquivos a uma mensagem.** Voltam os arquivos que as ferramentas de edição da CLI mudaram ou criaram, inteiros: uma edição sua neles desde então se perde. O que um comando mudou fica.
31. **Codex: Voltar os arquivos a uma mensagem.** O `thread/revert` muda só o histórico: a descrição dele diz que os arquivos ficam como estão.
32. **Oh My Pi: Voltar os arquivos a uma mensagem.** Voltar a conversa não mexe nos arquivos (conferido com a 19.8.6).
33. **Antigravity: Voltar os arquivos a uma mensagem.** Voltam os arquivos que as ferramentas de edição da CLI mudaram ou criaram, inteiros: uma edição sua neles desde então se perde. O que um comando mudou fica.
34. **Claude Code: Comandos de barra e skills no campo da conversa (`/`).** Os embutidos, os do projeto e as skills. Os que só servem à TUI ficam de fora.
35. **Codex: Comandos de barra e skills no campo da conversa (`/`).** `/compact`, `/review` e as skills, cada um pelo pedido próprio do `app-server`, só com a sessão viva. O `/review` e o `/compact` foram conferidos só até o turno abrir, sem resposta do modelo.
36. **Oh My Pi: Comandos de barra e skills no campo da conversa (`/`).** `/compact`, `/context`, `/usage`, as skills, os comandos em arquivo e os prompts de MCP, só com a sessão viva. Os que são código (`/review`) ficam de fora: podem abrir um diálogo que ninguém responde. Conferido com a 19.8.14.
37. **Antigravity: Comandos de barra e skills no campo da conversa (`/`).** Os da CLI (`/plan`, `/goal`...) e as skills, só com a sessão viva. O `/compact` não funciona por mensagem e fica de fora.
38. **Claude Code: O que ocupa o contexto, por parte.** Pelo controle `get_context_usage`, sem chamar o modelo. Conferido com a 2.1.358.
39. **Codex: O que ocupa o contexto, por parte.** A CLI só informa os totais: não há um pedido que dê a divisão no `app-server` da 0.179.0.
40. **Oh My Pi: O que ocupa o contexto, por parte.** Pelo comando `get_context_breakdown`, sem chamar o modelo. Conferido com a 19.9.1.
41. **Antigravity: O que ocupa o contexto, por parte.** O hub a manda com cada chamada ao modelo. Conferido com a 1.6.7.
42. **Codex: Trocar o esforço sem reabrir a CLI.** Vale a partir do turno seguinte. No meio de um turno, a CLI depende de um recurso ainda em desenvolvimento.
43. **Antigravity: Trocar o esforço sem reabrir a CLI.** O esforço escolhe a variante do modelo, que vai em cada mensagem.
44. **Claude Code: Mandar o comando em andamento para o segundo plano.** Também passa os subagents que seguram o turno. A CLI só aceita uns segundos depois de o comando começar.
45. **Codex: Mandar o comando em andamento para o segundo plano.** Uma mensagem curta entra no turno e pede para o agent seguir sem esperar o comando.
46. **Oh My Pi: Mandar o comando em andamento para o segundo plano.** Uma mensagem curta entra no turno e solta o comando. A CLI também o solta sozinha depois de 60 segundos.
47. **Antigravity: Mandar o comando em andamento para o segundo plano.** A CLI não tem um pedido para isso, e nem precisa: ela espera um comando por até 10 segundos e o deixa em segundo plano.
48. **Claude Code: Ver o comando em segundo plano e a saída dele.** Lida do arquivo em que a CLI grava a saída. Um subagent não tem: o trabalho dele aparece na conversa.
49. **Codex: Ver o comando em segundo plano e a saída dele.** A CLI não manda a primeira linha da saída.
50. **Antigravity: Ver o comando em segundo plano e a saída dele.** Lida do arquivo em que a CLI grava a saída, na pasta da conversa.
51. **Oh My Pi: Parar só um comando em segundo plano.** Só dá para cancelar a tarefa, o que encerra o processo da CLI.
52. **Claude Code: Pasta e branch seguem o agent quando ele troca de worktree.** Pelo `EnterWorktree` e pelo `ExitWorktree`. Um `cd` no comando não conta. Conferido com a 2.1.358.

<!-- /matriz:hoje -->

No Antigravity, a tabela vale se o daemon acha o `av` ([a ordem](../comecar/instalacao.md#onde-o-daemon-acha-o-av)). Sem ele, a CLI abre a cada mensagem, e **Enviar agora** espera o
fim do turno, e somem os recursos que pedem algo à sessão aberta: servidores MCP, pergunta paralela, voltar e mandar um comando para o segundo plano. O mesmo vale para
qualquer CLI com a sessão viva desligada.

O app só mostra a ação que a CLI da conversa oferece. Como usar cada uma está em
[Tela da tarefa](../guias/app/tarefa.md#voltar-ramificar-e-perguntar-em-paralelo) e, para o esforço e o segundo plano, no
[campo da conversa](../guias/app/tarefa.md#campo-da-conversa).

## O que dá para acrescentar

Nenhum destes recursos existe no agent-vision. A tabela registra o que já se sabe de cada CLI, para quem for implementar.
"Falta fazer" aqui diz que achamos um comando para isso, e a nota diz se ele foi testado.

<!-- matriz:proximos -->

| Recurso | Claude Code | Codex | Oh My Pi | Antigravity |
| --- | --- | --- | --- | --- |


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
| Trocar o esforço | controle `apply_flag_settings` | `thread/settings/update`, e o `turn/start` de cada turno | `set_thinking_level` | `effort` à ponte, que troca a variante do modelo |
| **Mandar para o segundo plano** | controle `background_tasks` | `turn/steer` com uma mensagem curta | `steer` com uma mensagem curta | não tem |
| Cancelar | controle `interrupt` | `turn/interrupt` e `thread/backgroundTerminals/clean` | `abort` | `interrupt`, que para também os subagents |
| Servidores MCP | controle `mcp_status` | `mcpServerStatus/list` | não informa | `GetMcpServerStates` do hub |
| Pergunta paralela | controle `side_question` | `thread/fork` temporário e um turno nele | outro `omp`, numa cópia do arquivo da sessão | `ForkConversation`, um turno na cópia e `DeleteCascadeTrajectory` |
| Voltar | `rewind_files` e `rewind_conversation` | `thread/revert` | `fork` até a entrada anterior | `RevertToCascadeStep` |
| Ramificar | `--resume` com `--fork-session` | `thread/fork` | `fork` até a última entrada | `ForkConversation` |
| Função e instruções | `--append-system-prompt` | `developerInstructions`, ao abrir a conversa | `--append-system-prompt` | regras numa pasta da tarefa |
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

- [ADR 0061](../contribuir/decisoes/0061-conversa-com-comando-rodando.md): imagem, esforço e segundo plano com um comando
  rodando.
- [ADR 0059](../contribuir/decisoes/0059-pedidos-a-sessao-fora-de-um-turno.md): servidores MCP, pergunta paralela, voltar e
  ramificar.
- [ADR 0058](../contribuir/decisoes/0058-matriz-de-compatibilidade.md): por que a matriz fica no código.
- [ADR 0052](../contribuir/decisoes/0052-paridade-entre-as-clis.md): o que muda de uma CLI para outra no meio de um turno.
- [ADR 0028](../contribuir/decisoes/0028-sessao-viva-do-claude-code.md) e
  [ADR 0057](../contribuir/decisoes/0057-hub-do-antigravity.md): a sessão viva e o hub do Antigravity.
- [Adicionar um agent](../contribuir/adicionar-agent.md): o passo a passo para uma CLI nova.
