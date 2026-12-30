# 0094. Quem delega muda o rumo no meio do turno, e as irmãs se avisam

- **Estado:** aceita e implementada
- **Data:** 2026-12-30
- Completa a [0093](0093-avisos-no-meio-do-turno.md), que levou ao turno de quem delegou o que vem das subtarefas.

## Contexto

Com a 0093, quem delega sabe de um problema na hora, mas só podia agir sobre uma subtarefa parada. Se o pedido estava errado ou algo mudou, restava
esperar o fim ou cancelar e perder o trabalho. E duas subtarefas que mexem em partes ligadas só ficavam sabendo uma da outra pelo resultado.

## Decisão

1. **O `send` a uma subtarefa rodando entra no turno dela**, pela fila de mensagens dela e com o mesmo caminho da mensagem do usuário
   ([0073](0073-mensagem-entra-no-turno.md)). `QueuedMessage::from` diz quem mandou. É uma instrução, e não um dado: quem manda é quem delegou.
2. **O resultado é um só.** A entrega do turno já está aberta. Se foi o usuário quem abriu o turno, o `send` cria uma, porque quem mandou espera a
   resposta. A instrução que não coube abre outro turno antes de o resultado do primeiro ser entregue, e ele deixa de contar.
3. **Turno que falha ou é cancelado descarta a instrução.** Quem delegou recebe o fim e decide. A do usuário continua esperando na fila.
4. **Entre irmãs só há aviso**, uma nota como a do `notify_parent`: chega como dado, não abre turno e não espera resposta. Pedir trabalho e decidir
   continuam com quem delegou, que é quem conhece o todo e responde pelo custo.
5. **O aviso que a irmã não leu volta a quem delegou as duas**, dizendo para quem era.
6. **Limites na gravação:** 5 sem ler por destino e 20 por subtarefa. `AV_SIBLING_NOTES=0` tira as ferramentas.

## Alternativas descartadas

- **Mandar a instrução como nota.** A nota chega como dado e não abre turno: a subtarefa poderia ignorá-la, ou acabar antes de a ler.
- **Conversa entre irmãs, com resposta.** Duas subtarefas poderiam ficar se respondendo sem que ninguém decidisse, e cada volta é paga.
- **Aviso para todas as irmãs de uma vez.** A maioria não precisa dele, e cada uma pagaria para ler.
- **Acordar uma irmã parada.** Ela para à espera das próprias subtarefas: o aviso vai com o próximo resultado.

## Consequências

- Com um comando demorado em primeiro plano, a instrução espera por ele.
- O `send` das sessões do terminal continua só para tarefas paradas.
- A subtarefa que já declarou a entrega do item planejado e recebe uma instrução no mesmo turno mantém a declaração, se não a refizer.
- O aviso de uma irmã é texto de outro agent: a mensagem diz que é um dado e que o pedido continua o mesmo.
- São duas ferramentas a mais em cada subtarefa que recebe o `notify_parent`, mesmo sem irmãs, porque elas podem nascer depois.
