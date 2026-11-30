# 0023. Subtarefas acima do limite esperam na fila

- **Estado:** aceita e implementada (`crates/core/src/manager/slots.rs`)
- **Data:** 2026-11-30

## Contexto

Acima de `AV_MAX_SUBTASKS`, o `delegate` era recusado: o agent gastava turnos esperando e tentando de novo, ou
desistia. Contar quem só espera também travava a árvore quando as filhas delegavam netas.

## Decisão

**A subtarefa invocada acima do limite entra na fila e abre por ordem de chegada**, por árvore (nas tarefas dos
terminais, por projeto). O limite vale só para as que rodam; `AV_MAX_TREE_TASKS` limita o total criado.

- A vaga e o lugar na fila são guardas (RAII) do `Runner`. Quem está em `wait` libera a vaga por outra guarda, que
  some com a chamada, por qualquer saída. Ao voltar não disputa vaga.
- A espera é por notificação, com a inscrição antes da conferência.
- O que pode ter mudado é conferido ao abrir: custo, revisada e worktree, que nasce do commit daquele momento.
- A subtarefa que nunca abriu a CLI volta à fila depois de um reinício.

## Consequências

- O agent delega tudo de uma vez, e a resposta diz a posição na fila.
- `Task.worktree` de uma subtarefa isolada é nulo até ela abrir.
- Um `send` na fila se perde num reinício (a mensagem só existe em memória): a subtarefa falha e o pai é avisado.
