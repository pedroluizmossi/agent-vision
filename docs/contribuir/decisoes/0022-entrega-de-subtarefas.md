# 0022. O resultado de uma subtarefa é entregue a quem a invocou

- **Estado:** aceita e implementada (`crates/core/src/manager/deliveries.rs`, `store/deliveries.rs`)
- **Data:** 2026-11-29

## Contexto

O aviso de fim de subtarefa era opcional (`notify`), vinha só quando todas acabavam e se perdia quando não dava
para abrir o turno. Quem esquecia de pedir encerrava o turno com trabalho em aberto e aparecia concluído.

## Decisão

**Toda subtarefa invocada por `delegate` ou `send` de uma tarefa é entregue a ela assim que assenta.** Não existe
opção. Cada invocação é uma linha de `task_deliveries`, com estado próprio; o `status` de quem invocou sai das
linhas abertas ([0021](0021-status-e-o-estado-do-trabalho.md)).

- **A linha nasce na transação que grava a filha**, e muda com ela dentro do `upsert_task`. Não há filha invocada
  sem entrega, nem fim de filha que não a deixe pronta.
- **Fim de turno, entrega, invocação e cancelamento do pai seguram a trava dele.** O estado calculado no fim do
  turno conta toda entrega criada antes, e depois dele não dá mais para invocar.
- **Um lugar só para assentar** (`close_turn` e `settled`): declaração, revisão automática e entrega ao pai
  acontecem uma vez por assentamento, venha ele de um turno ou da última entrega que fechou.
- **Ao menos uma vez.** `delivered` só com o primeiro evento da CLI.
- **O que não dá para entregar fica retido**, com o motivo, e volta a pedido do usuário.
- **A revisão automática não é entregue:** abriria um turno que terminaria em outra revisão.
- **O terminal não é acordado**, então recebe por `wait`, que volta na primeira que terminar e não repete o que
  já mostrou. O que cada um já viu fica em `task_reads`.
- As travas passaram a ser por chave, sem faixas: duas chaves diferentes nunca esperam uma pela outra.

## Consequências

- Uma tarefa que delegou só aparece concluída depois de receber tudo. Cada entrega é um turno, e gasta como um.
- `notify` e `task_notices` deixam de existir, sem conversão.
- Mesclar e descartar ocupam a tarefa até o resultado estar gravado: nenhum turno abre nesse intervalo.
- Quem muda o estado de uma entrega fora do `upsert_task` precisa da trava do pai.

## Alternativas consideradas

- **Manter o aviso opcional:** o padrão certo é receber, e esquecê-lo perde trabalho.
- **Juntar todas as filhas num turno:** menos turnos, mas a mais lenta segura o resultado das outras.
