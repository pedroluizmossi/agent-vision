# 0088. O agent usa e depura a página, sem o protocolo inteiro nem o disco

- **Estado:** aceita e implementada (completa a [0083](0083-navegador-na-janela-do-app.md), a [0084](0084-imagem-da-tarefa-para-um-plugin.md) e a [0087](0087-uma-aba-do-navegador-por-tarefa.md))
- **Data:** 2026-12-30

## Contexto

O agent clicava e digitava, mas esperava com `setTimeout`, não enviava arquivos, não passava de um "Tem certeza?" e não via por que uma
requisição falhou. O protocolo do Chrome (CDP) faz tudo isso, e também lê cookies, abre arquivos do disco e alcança a janela do app.

## Decisão

1. **O servidor do app continua com uma lista fechada de comandos.** Entraram os de arrastar, simular e ler o corpo de uma resposta. Ficaram
   de fora os de cookies, de outros alvos e o que põe num campo um arquivo pelo caminho dele.
2. **O arquivo de um envio vem do daemon**, pelas regras da 0084: o agent manda o caminho, marcado com `x-av-file` no esquema, e só vale um
   arquivo da pasta da tarefa. O plugin recebe o conteúdo, e o põe no campo por JavaScript. **A marca só vale nos plugins oficiais.** Num de
   fora, ela entregaria qualquer arquivo do projeto a um código que o usuário não conhece.
3. **Credenciais saem mascaradas** do detalhe de uma requisição, pelo nome do cabeçalho ou do campo. É contra vazar sem querer para a
   conversa, e não uma barreira: `eval` lê o que a página lê.
4. **Uma confirmação continua cancelada por padrão.** O agent combina a resposta antes do gesto, e ela vale uma vez.
5. **O que é simulado acaba com a conexão.** O plugin desfaz ao sair, e o app desfaz de novo se ele cair: a aba não fica sem rede, nem com
   respostas de mentira, nas mãos do usuário.
6. **O arrasto do HTML é interceptado.** Solto, ele viraria um arrasto do sistema, com o mouse do usuário.
7. **Esperar solta a vez.** O navegador executa um comando por vez, e uma tarefa esperando não para as outras.
8. **O halo é do app, em volta da página.** Dentro dela, sumiria a cada navegação, sairia nas capturas, e um site poderia imitá-lo.
9. **O GIF é montado pelo plugin**, das mesmas capturas, sem depender de um programa instalado.

## Consequências

- Entram as bibliotecas `image` (só JPEG) e `gif`, em Rust puro.
- Um campo que só aceita um envio feito pelo seletor do sistema (evento confiável) pode recusar o arquivo.
- Um quadro de outro site não é lido nem inspecionado. O clique por `x` e `y` funciona nele.
- As DevTools que o usuário abre têm o protocolo inteiro, só daquela aba.
