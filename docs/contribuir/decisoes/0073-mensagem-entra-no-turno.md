# 0073. A mensagem entra no turno em andamento por padrão

- **Estado:** aceita
- **Data:** 2026-12-26
- Completa a [0030](0030-perguntas-plano-e-fila-na-conversa.md) e a [0052](0052-paridade-entre-as-clis.md).

## Contexto

Com o agent trabalhando, a mensagem esperava o fim do turno, e só entrava nele pelo **Enviar agora**. No terminal do Claude Code
ela entra sozinha entre duas etapas, e era isso que se esperava do app.

## O que foi conferido

Com o Claude Code 2.1.358 (Haiku), no Linux, e um `sleep` em primeiro plano:

| Caso | O que a CLI faz |
| --- | --- |
| Duas mensagens `user` no meio do comando, sem `interrupt` | o comando termina, e o modelo lê as duas, na ordem, antes da etapa seguinte. Um `result` só, com os três `uuid` |
| `interrupt` com uma mensagem ainda não lida | o turno para, e **a CLI abre outro com ela** |
| `cancel_async_message` e depois `interrupt` | a mensagem fecha com `cancelled`, e nenhum turno abre |
| `cancel_async_message` de uma já lida | `cancelled: false`, sem efeito |

## Decisão

- **Quem pede é a mensagem** (`enter_turn` no envio, `QueuedMessage::enter_turn` na fila). Sem o campo, a API segue pondo na fila.
- **O app pede por padrão.** **Mensagem com o agent trabalhando**, em Configurações → Conversa, volta à fila. Um comando da CLI
  (`/compact`) sempre espera: no meio do turno seria só texto.
- **No Claude Code nada é interrompido.** O daemon só escreve a mensagem; o comando em primeiro plano continua. **Enviar agora**
  segue como o jeito de não esperar por ele.
- **No Claude Code a mensagem só sai da fila quando o modelo a lê** (`command_lifecycle` `started`, ou o eco). Até lá ela pode
  ser editada ou tirada, e o daemon manda `cancel_async_message`.
- **Parar o turno retira antes o que não foi lido.** As mensagens continuam na fila da tarefa.
- **As outras CLIs usam o pedido do Enviar agora** (`steer`), uma mensagem de cada vez.

## Alternativas descartadas

- **Usar o Enviar agora em toda mensagem.** Mandaria para o segundo plano o comando que o agent espera.
- **Escrever só entre duas etapas.** O daemon vê o fim da ferramenta depois da CLI: a mensagem chegaria uma etapa atrasada.

## Consequências

- Com um comando demorado em primeiro plano, a mensagem espera por ele. **Mandar para o segundo plano** e **Enviar agora** o soltam.
- A exceção é o comando de um script do Claude Code (Code Mode): o agent fica livre, e a mensagem é lida na hora. O stream não
  conta isso. Conferido na 2.1.358: enquanto só espera, o histórico acaba numa chamada `Poll` sem resultado ou no script já devolvido, sem
  outro pedido ao modelo. O daemon procura isso ali quando o comando passa de 3 segundos (`waits_scripts`). O formato é interno
  da CLI: se mudar, a tela volta a dizer que o agent trabalha, sem perder a mensagem.
- No Codex, no Oh My Pi e no Antigravity a mensagem sai da fila ao ser escrita: parar o turno antes de o agent a ler a deixa na
  conversa sem resposta.
- Sem a sessão viva, a mensagem espera o fim do turno, e a fila diz isso.
- O `cancel_async_message` não é documentado na CLI, só no SDK, e pode mudar.
- Não foi conferido no Windows.
