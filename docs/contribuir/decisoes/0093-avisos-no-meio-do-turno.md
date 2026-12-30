# 0093. Avisos, achados e resultados entram no turno de quem delegou

- **Estado:** aceita e implementada
- **Data:** 2026-12-30
- Revê a [0026](0026-subtarefa-pergunta-e-avisa-quem-delegou.md) (nenhuma nota abria turno) e a
  [0022](0022-entrega-de-subtarefas.md) (o resultado esperava o fim do turno), e completa a [0073](0073-mensagem-entra-no-turno.md).

## Contexto

Um revisor confirmava um problema cedo, e quem delegou só sabia no fim. O `notify_parent` existia, mas só chegava rápido a um pai parado
num `wait`. Medido no banco de um usuário, com 141 subtarefas de um turno: o pai estava num `wait` em 6% do tempo delas,
trabalhando em 61% e parado em 33%. Em 181 subtarefas houve 9 avisos, e 5 nunca foram lidos. O resultado final também esperava: com o
pai parado chegava em décimos de segundo, e com ele trabalhando, só no fim do turno ou quando ele perguntava. A revisão pedida com
`review` nem recebia o `notify_parent`.

A mensagem do usuário já entrava no turno em andamento (0073). Faltava usar o mesmo caminho entre agents.

## Decisão

1. **O que vem das subtarefas entra no turno da sessão viva**, pelo mesmo pedido da mensagem do usuário em cada CLI, sem interromper
   nada. Vai numa mensagem do daemon, uma de cada vez, com o que estiver pronto.
2. **Não passa pela fila do usuário.** Ela é dele: ele a vê, reordena e apaga. A entrega e a nota continuam nas tabelas delas,
   `sending` até o modelo ler, e o turno que acaba sem isso as devolve.
3. **Com um `wait` aberto, sai na resposta dele**, e não nos dois lugares.
4. **`report_finding` manda um achado na hora**, com os mesmos campos da ficha ([0089](0089-ficha-da-revisao-e-etapas-finais.md)). Vai para toda
   subtarefa que alguém espera, porque a maioria das revisões é uma subtarefa comum com a função de revisor.
5. **Só o achado grave acorda um pai parado**, e só enquanto ele espera o resultado daquela subtarefa. Os que chegam em 15 segundos vão
   juntos, e cada subtarefa abre até 3 turnos (`AV_MAX_FINDING_WAKES`).
6. **A ficha vale para a versão que o revisor leu.** O daemon guarda um resumo do diff de cada arquivo quando a revisão começa e a cada
   `changes`. Se algo mudou, `finish_review` devolve a lista, até duas vezes por turno.
7. **O turno do usuário continua dele** (`Task.asked_by_user`, [0082](0082-servicos-de-qualquer-lugar.md)). O mesmo texto já entrava nesse turno
   pelo `wait` e pelo `result`, sem tirar a marca. A resposta que o daemon abre com a CLI quieta é dele, e tira.

## Alternativas descartadas

- **Pôr o aviso na fila de mensagens.** Tiraria a marca do turno do usuário e misturaria o que ele escreveu com o que veio dos agents.
- **Acordar o pai com qualquer aviso.** Cada um seria um turno pago, o motivo da 0026.
- **Congelar a worktree durante a revisão.** O conserto teria de esperar o fim dela, que é o atraso a tirar.
- **Revisar numa cópia da worktree.** Custaria outra compilação inteira, e o veredito cobriria uma versão que já não existe.

## Consequências

- Com um comando demorado em primeiro plano, o aviso espera por ele, como a mensagem do usuário.
- Sem a sessão viva, o aviso comum e o resultado esperam como antes. O achado grave abre um turno no fim do que está em andamento.
- Num plano coordenado, o resultado continua esperando o fim do turno, porque a supervisão decide antes de entregá-lo.
- O resumo do que o revisor leu fica só na memória: depois de um reinício do daemon no meio da revisão, a ficha vale como antes.
- Se o pai chama `wait` no instante em que o resultado já foi escrito no turno, pode vê-lo duas vezes. O texto leva o id da entrega.
- `send` para uma subtarefa que está rodando era recusado; a [0094](0094-pai-e-irmas-no-meio-do-turno.md) o leva ao turno dela.
