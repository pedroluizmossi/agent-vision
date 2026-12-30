# 0085. A interface de um plugin fica no painel, e a conversa mostra uma linha

- **Estado:** aceita e implementada; o painel do navegador no item 3 mudou na [0087](0087-uma-aba-do-navegador-por-tarefa.md) (completa a [0074](0074-integracoes-locais-como-oficiais.md) e a [0083](0083-navegador-na-janela-do-app.md))
- **Data:** 2026-12-30

## Contexto

Cada quadro do Excalidraw e cada página do Navegador que um agent tocava abria a interface inteira na conversa, com 520 px de altura. Com o
painel do plugin aberto ao lado, o mesmo quadro aparecia duas vezes. Um editor por quadro também pesa: há quadros com milhares de elementos.

## Decisão

1. **A conversa mostra uma linha por item e por resposta**, com o nome e a quantidade de ações, na chamada mais recente.
2. **O painel não troca de item sozinho.** O usuário pode estar desenhando nele. A linha oferece **Ver** ou **Abrir**.
3. **O app do painel diz que item mostra** (`ui/notifications/agent-vision/item`). O painel do navegador acompanha o agent, porque a aba
   ativa é uma só, e conta como mostrando qualquer página.
4. **Uma marca no botão da faixa**, e não um aviso flutuante, diz que um agent mexeu com o painel fechado: são dezenas de ações por turno.
5. **Sem painel, a interface continua na conversa.** Vale para as conexões e para um plugin sem janela própria: a linha não teria aonde levar.
6. **É uma preferência**, com a linha por padrão. Quem tinha desligado as interfaces continua sem elas.

## Consequências

- Um app de fora que não manda a notificação do item funciona, mas a linha sempre oferece **Ver** com o painel aberto.
- A marca não fica guardada: ela some ao fechar o app.
