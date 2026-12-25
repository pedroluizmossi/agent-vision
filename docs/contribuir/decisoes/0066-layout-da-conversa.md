# 0066. O usuário arruma a conversa, e os plugins usam os mesmos lugares

- **Estado:** aceita
- **Data:** 2026-12-25
- Completa a [0011](0011-plugins-fora-do-processo-e-identidades.md) e a [0056](0056-conversa-no-espaco-de-trabalho.md).

## Contexto

O Início, as janelas de ferramentas e o painel de detalhes já se arrumam pelo app. O cabeçalho e o campo da conversa não: a posição
de cada botão estava escrita em `ChatView`, `TaskView` e `Composer`. O painel de um plugin só aparecia no cabeçalho do chat, e a tela
da tarefa não o mostrava.

## Decisão

- **Peças e lugares.** Cada botão ou informação é uma peça com id, lugar padrão e a lista de lugares que aceita. São sete lugares:
  três no cabeçalho, três no campo e um acima dele. A regra é pura e fica em `app/src/lib/chat-layout.ts`; a tela só entrega o conteúdo
  de cada peça (`ChatSlots.tsx`).
- **Um layout só** para chat e tarefa. A peça que não existe na tela atual é pulada.
- **Peça essencial muda de lugar, mas não se esconde**: avisos, cancelar tudo, pedidos do assistente, fila, parar, enviar e a permissão da
  mensagem. Avisos e cancelar também não vão para o campo, que dá lugar ao pedido de permissão. O pedido de permissão e as perguntas
  do agent não são peças.
- **O plugin entra pelos mesmos lugares.** O manifesto sugere um (`slot`), e a escolha do usuário vale mais. Acima do campo, o painel do
  plugin fica aberto ali mesmo; nos outros lugares, é um botão que o abre.
- **Layouts com nome** (até 12) ficam na mesma preferência e passam pela mesma conferência na leitura. Restaurar o padrão não os apaga.
- **O plugin continua devolvendo blocos**, que o app desenha.
- **O layout é uma preferência do app** (`av.settings`), como as outras. O que está gravado é conferido na leitura: peça nova entra no
  lugar padrão, e a de um plugin desligado guarda o lugar dela.

## Alternativas descartadas

- **Código do plugin dentro da página do app.** Ele alcançaria o token mestre, e o sandbox do processo deixaria de valer.
- **Arrastar direto na conversa.** Metade das peças só aparece em certos estados (rodando, com fila, encerrada), e não daria para
  arrumar o que não está à vista. O editor mostra todas.
- **Layout no daemon.** Seguiria a pessoa do app para o navegador, mas seria a única preferência de tela guardada lá. Se for o caso,
  todas mudam juntas.

## Consequências

- Botão novo no cabeçalho ou no campo da conversa é uma peça em `chat-layout.ts`, com nome nos dois idiomas.
- O que fica acima do campo saiu do formulário da mensagem, porque o painel de um plugin pode ter o seu.
