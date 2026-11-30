# 0021. O status da tarefa é o estado do trabalho

- **Estado:** aceita; implementados `review` e os predicados. `waiting` e `blocked` existem, mas nada os grava ainda
- **Data:** 2026-11-29

## Contexto

`completed` dizia só que o turno da CLI acabou, mas o resto do daemon e o app liam "o trabalho acabou". Uma
tarefa que delegou e espera as subtarefas aparecia concluída: a encadeada por `after` começava, a revisão
automática rodava, o `av wait` voltava e o webhook avisava. "Em revisão" também não era um estado: cada lugar
o deduzia de `completed` mais a worktree aberta.

## Decisão

**`Task.status` é o estado do trabalho, num campo só**, com `waiting` (entregas de subtarefas em aberto),
`blocked` (entrega retida) e `review` (terminou bem, worktree própria aberta) ao lado dos que já existiam. O
que cada um significa está em [Ciclo da tarefa](../../conceitos/ciclo-da-tarefa.md#estados).

- `is_terminal` deixa de existir, sem alias: "a CLI está fechada" (`is_idle`) e "o trabalho acabou"
  (`is_settled`) são perguntas diferentes, e cada uso escolhe uma. "Terminou bem" é `succeeded`.
- Todo fim de turno passa por `Task::settled_as`. Mesclar ou descartar grava a worktree e o `completed` juntos.
- Sem camada de compatibilidade: o filtro `review` da listagem sai (`status=review`), e as contagens põem cada
  tarefa num estado só. A abertura do banco passa a `review` as concluídas com a worktree aberta, sem linha no
  feed de mudanças, porque nada aconteceu com elas.
- O [histórico de uso](0015-historico-duravel-de-uso.md) guarda como a execução terminou: `review` entra como
  `completed`, então mesclar depois não muda o resultado nem pede migração.

## Consequências

- Código novo que pergunta "acabou?" precisa escolher o predicado; em SQL, usa as listas de `store.rs`, que um
  teste compara com os predicados.
- Mesclar agora é uma mudança de estado e aparece no feed; quem reage ao fim da tarefa olha também o
  estado de partida, como o webhook.
- O log da tarefa não ganha evento `status` no merge: ele conta os turnos.

## Alternativas consideradas

- **Um campo à parte para o trabalho:** dois estados que podem discordar, e cada tela escolheria um.
- **Manter `is_terminal` com um dos sentidos:** os usos errados continuariam compilando.
