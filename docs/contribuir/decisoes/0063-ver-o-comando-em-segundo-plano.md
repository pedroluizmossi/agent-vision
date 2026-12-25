# 0063. Ver o comando em segundo plano

- **Estado:** aceita
- **Data:** 2026-12-24
- Completa a [0032](0032-servicos-e-segundo-plano-na-conversa.md) e a [0061](0061-conversa-com-comando-rodando.md).

## Contexto

A seção **Em segundo plano** mostrava só a descrição, o tempo e um quadrado vermelho. Quem queria saber o que estava rodando
clicava no quadrado, que parava o comando. No Oh My Pi, o comando nem aparecia na lista.

## O que foi conferido

Com as CLIs reais, no Linux, e um comando que escreve uma linha por segundo:

| CLI | De onde sai a saída durante a execução |
| --- | --- |
| Claude Code 2.1.358 | arquivo cujo caminho vem em `tool_use_result.backgroundOutputPath` |
| Codex 0.179.0 | avisos `item/commandExecution/outputDelta`, também depois do turno. A primeira linha não veio |
| Oh My Pi 19.8.6 | `tool_execution_update`, com o texto inteiro a cada mudança, também depois de o comando ir para o segundo plano |
| Antigravity 1.6.4 | arquivo `.system_generated/tasks/<tarefa>.log`, na pasta da conversa |

## Decisão

- **O daemon guarda o comando e o fim da saída em memória**, por processo vivo (`adapters/running.rs`), com teto de 64 KB por
  leitura. O arquivo só é lido quando alguém pede.
- **`GET /api/tasks/{id}/background/{task_id}` devolve os dois**, só com o token mestre. O app relê enquanto o diálogo está
  aberto.
- **O caminho do arquivo vem da CLI, não do texto do agent.** O nome precisa ser o do comando, e um link não é seguido.
- **O Oh My Pi passa a listar o comando**, montado das chamadas dele. O fim do turno não muda.
- **Parar é um botão com texto**, e só aparece na CLI que sabe encerrar um comando sozinho.

## Alternativas descartadas

- **Gravar a saída no log da tarefa.** Um servidor de desenvolvimento escreve sem parar, e o banco cresceria com texto que
  ninguém pediu.
- **Mandar cada linha pelo WebSocket.** Todo app aberto receberia a saída de todos os comandos.

## Consequências

- A saída some quando o comando acaba ou o daemon reinicia. O diálogo aberto mantém o que já tinha recebido, e o resultado
  final continua na conversa.
- Um comando que só escreve no fim aparece sem saída até lá.
- Não foi conferido no Windows.
