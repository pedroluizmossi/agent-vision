# 0061. Conversar com um comando rodando

- **Estado:** aceita
- **Data:** 2026-12-24
- Completa a [0028](0028-sessao-viva-do-claude-code.md), a [0030](0030-perguntas-plano-e-fila-na-conversa.md) e a
  [0032](0032-servicos-e-segundo-plano-na-conversa.md).

## Contexto

Com um comando em segundo plano, a fila anda e o agent responde. Três casos ainda travavam a conversa:

- **Uma imagem ficava na fila até o comando acabar.** O Claude Code só libera pastas na abertura (`--add-dir`), e a pasta de
  anexos só ia se a primeira mensagem tivesse um.
- **O esforço não mudava.** O app escondia a escolha com a tarefa rodando, e trocá-lo reabria a CLI, o que mata o comando.
- **Um comando em primeiro plano segurava o agent**, sem o equivalente ao Ctrl+B do terminal.

## O que foi conferido

Com as CLIs reais, no Linux, e um `sleep` rodando:

| Ponto | Claude Code 2.1.358 | Codex 0.179.0 | Oh My Pi 19.8.6 | Antigravity 1.6.4 |
| --- | --- | --- | --- | --- |
| Imagem | passa, com a pasta liberada na abertura | passa | passa | passa |
| Esforço | `apply_flag_settings`, também no meio do turno | `thread/settings/update`, do turno seguinte em diante | `set_thinking_level`, também no meio do turno | faz parte do modelo, que vai em cada mensagem |
| Soltar o comando | `background_tasks` | só com uma mensagem (`turn/steer`) | só com uma mensagem (`steer`) | solta sozinho em até 10 s |

- No Claude Code, a pasta liberada precisa existir na abertura: com `dontAsk`, a que não existia foi negada.
- O `background_tasks` responde `success` mesmo sem fazer nada, e a CLI só registra um comando cerca de 3 s depois de ele começar.
- O `turn/settings/update` do Codex mudaria o turno em andamento, mas exige o recurso `step_model_switching`, marcado como em
  desenvolvimento.
- O Oh My Pi não fecha o turno enquanto o comando roda: avisa com `awaitingAsyncWork` e aceita mensagens até lá.

## Decisão

- **A pasta de anexos da tarefa vai sempre na abertura do Claude Code**, criada antes.
- **O esforço muda por controle em todas as CLIs.** Na fila ele acompanha a mensagem (`QueuedMessage::effort`) e vale quando ela
  sai. Voltar ao padrão ainda reabre o processo: nenhuma CLI tem um pedido para isso.
- **O controle vai antes da mensagem, sem esperar a resposta.** A CLI lê os dois na ordem. Se ela recusar, a conversa mostra um
  aviso, e o turno seguinte pede de novo.
- **`POST /api/tasks/{id}/background` solta o comando** do jeito de cada CLI. No Claude Code o daemon espera até 5 s o comando ser
  registrado, em vez de confiar no `success`.
- **A mensagem que não pode sair agora diz isso** (`at_turn_end`).

## Alternativas descartadas

- **Mudar o esforço na hora, fora de uma mensagem.** A escolha valeria no meio de uma resposta, e o histórico não mostraria a
  partir de qual mensagem.
- **Autonomia e modelo na fila.** Fora do Claude Code, trocá-los reabre a CLI, e a mensagem esperaria do mesmo jeito.
- **Interromper o turno para soltar o comando.** Perde o trabalho em andamento.

## Consequências

- No Codex e no Oh My Pi, soltar o comando deixa uma mensagem na conversa e depende de o modelo seguir o pedido.
- Os controles do Claude Code não são documentados na CLI, só no SDK, e podem mudar.
- Não foi conferido no Windows.
