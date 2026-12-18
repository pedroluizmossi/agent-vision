# 0042. Supervisão das execuções planejadas

- **Estado** aceita
- **Data** 2026-12-18

## Contexto

A coordenadora pode estar ociosa quando a executora falha. Repetir o pedido só pelo tempo sem eventos
poderia duplicar uma execução em fila ou em aprovação. Uma troca de executor precisa respeitar a
atribuição ao item, os limites da árvore e as permissões que o usuário concedeu.

## Decisão

Usar a entrega pronta da ADR 0022. A coordenadora que já leu o resultado durante o turno continua
responsável por decidir o próximo passo. Para as demais entregas, o daemon confere a falha, a
atribuição e as dependências com as travas da árvore. O orçamento inclui execuções substituídas.
Reservas de turnos simultâneos vivem em memória pelo tempo do processo.

A repetição usa a execução e a pasta anteriores. A redistribuição cria outra execução com
`retry_of` e conserva a anterior. A atribuição, a substituição da entrega e a contagem do passo
são gravadas na mesma transação. O histórico fica associado à coordenadora e ao item, mesmo
que o executor mude. O limite de correções também vale para uma nova delegação do mesmo item.

## Consequências

A [política](../../guias/app/backlog.md#supervisão-de-execuções) é visível antes da aprovação.
Quando o preset alternativo tem outra worktree, a mudança de responsável não transporta alterações
locais automaticamente. O daemon não consegue garantir que uma operação externa interrompida
não tenha produzido efeito. A retomada orienta o executor a conferir antes de repetir.
