# 0059. Pedidos à sessão da CLI fora de um turno

- **Estado:** aceita
- **Data:** 2026-12-23
- Usa a sessão viva ([0028](0028-sessao-viva-do-claude-code.md), [0057](0057-hub-do-antigravity.md)) e a matriz da
  [0058](0058-matriz-de-compatibilidade.md).

## Contexto

Até aqui o daemon só mandava mensagens à CLI e interrompia o turno. O Claude Desktop usa o mesmo canal para mais: ver quais
servidores MCP conectaram, perguntar sem parar o trabalho, voltar a conversa e os arquivos. Um servidor MCP fora do ar fazia o
Claude Code demorar 30 segundos para abrir, e nada no agent-vision mostrava por quê.

As outras CLIs têm meios próprios para quase tudo. Eles foram testados com as CLIs de verdade: Claude Code 2.1.357, Codex
0.179.0, Oh My Pi 19.8.6 e Antigravity 1.6.3.

## Decisão

- **Quatro operações, um lugar.** O protocolo de cada CLI fica em `adapters/ops.rs`, puro. A ordem dos passos, as travas e o log
  ficam em `manager/session_ops.rs`.
- **O payload de uma resposta só sai do dono do processo para quem fez o pedido.** O `initialize`, que traz a conta, continua
  fora desse caminho.
- **A mensagem leva um id nosso, gravado no log** (`message_id`). O Claude Code e o Codex a acham por ele. O Oh My Pi e o
  Antigravity não o guardam: neles vale o texto e, se ele se repete, a posição. Sem certeza, voltar é recusado.
- **Os arquivos voltam antes da conversa**, e só se o usuário marcar. Se eles falham, a conversa está inteira.
- **Depois de voltar, o processo fecha.** O próximo turno reabre a sessão no ponto novo, sem estado velho do leitor.
- **O log não perde nada.** O evento `rewound` diz a partir de onde a conversa saiu do contexto, e a tela esconde esse trecho.
- **A pergunta paralela só lê e não deixa rastro**: nem na tarefa, nem na lista de conversas da CLI.
- **Ramificar abre uma tarefa nova na mesma pasta**, com `fork.task` na `meta`. Vale para o Claude Code pela abertura
  (`--fork-session`) e para as outras por uma cópia feita antes.
- **Só o token mestre** usa essas rotas: voltar apaga edições, e os servidores MCP são da configuração do usuário.

## O que os testes mostraram

- No Oh My Pi, o `navigate_tree` volta só no processo aberto: reaberta, a sessão traz tudo. Por isso voltar usa o `fork`, que
  grava uma sessão nova até a entrada anterior à mensagem.
- No Codex, o processo da conversa original segura a cópia para escrita: ele fecha depois de ramificar.
- No Antigravity, a própria volta muda o estado da conversa, e isso parecia um turno: a ponte se cala até o daemon fechá-la.
- No Claude Code e no Antigravity, voltar os arquivos restaura cada um inteiro. Uma edição do usuário no mesmo arquivo se perde,
  um arquivo criado pelo agent é apagado, e o que um comando mudou fica.

## Alternativas descartadas

- **Guardar cópias dos arquivos no daemon**, para voltar também no Codex e no Oh My Pi. Cobriria o que os comandos mudam, mas pede
  um limite de tamanho e uma regra para pastas divididas entre tarefas. Fica para uma decisão própria.
- **Manter o processo aberto depois de voltar.** O leitor de cada CLI guarda o que já mostrou, e cada um teria de desfazer isso.
- **Mostrar a pergunta paralela na conversa.** O agent não a viu: apareceria no histórico algo que ele não sabe.

## Consequências

- Alguns desses comandos não são documentados pelas CLIs. Se um mudar, a ação falha com o motivo, e a tarefa continua inteira.
- Mensagens de antes desta versão não têm `message_id`, e o app não oferece voltar a elas.
- O uso de uma pergunta paralela não entra na conta da tarefa: as CLIs não o informam à parte.
- Voltar tira a mensagem do contexto da CLI, não de outras memórias. Uma extensão que injeta o histórico ao abrir a sessão, como o
  ai-memory, pode contar ao agent o que foi desfeito.
- No Antigravity, reabrir uma conversa que já rodou comandos faz o hub avisar o agent de um reinício, e ele responde sozinho. Já
  acontecia ao reabrir por ociosidade.
