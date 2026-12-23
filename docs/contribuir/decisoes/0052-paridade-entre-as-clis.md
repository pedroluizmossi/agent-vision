# 0052. O mesmo comportamento nas quatro CLIs

- **Estado:** aceita
- **Data:** 2026-12-22
- A parte do Antigravity mudou na [0057](0057-hub-do-antigravity.md), e a tabela passou a sair do código na
  [0058](0058-matriz-de-compatibilidade.md).

## Contexto

A sessão viva ([0028](0028-sessao-viva-do-claude-code.md)) nasceu no Claude Code e depois chegou ao Codex, ao Oh My Pi e
ao Antigravity, cada um com o protocolo dele. As regras em volta continuaram pensadas para o primeiro. No Codex, cancelar
deixava o comando rodando, a tarefa concluía com trabalho em andamento e os tokens contavam só a última chamada ao modelo.
"Enviar agora" só valia no Claude Code. Uma falha do provedor não aparecia em nenhuma CLI.

O que cada CLI faz foi conferido com ela de verdade, contra um modelo falso local: Codex 0.179.0 e Oh My Pi 19.8.6. No
Antigravity 1.6.2, com a própria CLI.

## Decisão

- **O `Runner` pergunta o que a CLI faz, não qual ela é.** As diferenças do meio de um turno ficam em `adapters/live.rs`:
  como a mensagem entra, se um comando sobrevive à interrupção, se ela volta a falar quando ele acaba.
- **Cancelar só assenta com os comandos encerrados.** O `turn/interrupt` do Codex não os para, então o daemon pede
  `thread/backgroundTerminals/clean`. Se a CLI não tem um pedido para isso, ou não responde, a árvore de processos cai e o
  turno seguinte retoma a sessão. Vale para o comando que o Oh My Pi passou para o segundo plano.
- **O comando que passa do fim do turno segura a tarefa** também no Codex. Ele não abre turno quando o comando acaba:
  acabado o último, a tarefa assenta.
- **"Enviar agora" usa o pedido da CLI** (`turn/steer`, `steer`). A mensagem conta como entregue quando a CLI confirma que o
  modelo a leu. Recusada, ou aceita e não lida até o fim do turno, ela abre o seguinte. No Oh My Pi, que guarda na própria
  fila a que aceitou, o daemon nunca manda de novo.
- **Quando não dá para entregar no meio, a fila diz.** O `stream-json` do Antigravity só lê a próxima linha depois do
  `result`, também com `queuedMessages: "send-immediately"`. Trocar para `agy acp` mudaria o protocolo do adapter inteiro e
  fica para uma decisão própria.
- **A nova tentativa é um estado da tarefa** (`Task.retry`), não um evento do log: dez tentativas não viram dez linhas.
- **O uso do Codex sai do total da sessão**, com o desconto que o modo por turno já fazia. O histórico gravado a menos não
  é recalculado: o log não guarda o total de cada turno, e refazer pelos arquivos de sessão mudaria custos já somados.
- **Quem não escolheu CLI usa uma instalada** (assistente, bots, agendamentos, trabalho contínuo, níveis de modelo). Na
  subida, o preset padrão que aponta para uma CLI ausente passa para uma presente, se o usuário não escolheu modelo nem
  esforço para ele. Ele não volta sozinho quando a CLI for instalada.
- **O Oh My Pi só leitura recebe as ferramentas do daemon**, como as outras CLIs. A lista de ferramentas da CLI continua
  fechada em leitura, e o que cada ferramenta do daemon pode fazer, o daemon já limita.

## Para não voltar a divergir

Um teste roda o mesmo turno nas quatro CLIs e compara os eventos (`adapters/tests.rs`, `parity`). O que uma CLI não
informa fica escrito nele e na tabela de [Compatibilidade entre as CLIs](../../referencia/paridade-entre-clis.md). Uma CLI nova
não compila sem entrar no teste.

## Alternativas descartadas

- **Encerrar sempre o processo do Codex ao cancelar.** Funciona, mas o turno seguinte pagaria a abertura da CLI.
- **"Enviar agora" interrompendo o turno nas CLIs sem `send_now`.** Perde o trabalho em andamento.
- **Escolher a CLI só na hora do envio**, sem mudar o preset. O preset mostraria uma CLI e a tarefa rodaria em outra.

## Consequências

- O `thread/backgroundTerminals` é uma API experimental do Codex: se mudar, cancelar passa a encerrar o processo.
- No Codex, uma tarefa que deixa um servidor rodando não conclui sozinha. O comando aparece na conversa, com o botão de
  parar, e `AV_LIVE_BACKGROUND_SECS` limita a espera.
