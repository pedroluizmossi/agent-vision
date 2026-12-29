# 0083. O navegador dos agents é uma webview da janela do app

- **Estado:** aceita e implementada (completa a [0074](0074-integracoes-locais-como-oficiais.md))
- **Data:** 2026-12-29

## Contexto

O plugin Navegador nasceu com um Chrome sem janela e um painel que desenhava uma captura a cada 0,9 s. Para o usuário era um vídeo
travado: sem seleção de texto, com atraso no clique e na rolagem. Um `iframe` não resolve, porque muitos sites recusam ser embutidos.
O app desktop já é um Chromium (CEF), e o Tauri permite outras webviews na mesma janela.

## Decisão

1. **No app desktop, cada aba é uma webview do CEF** (`app/src-tauri/src/browser.rs`), posta sobre o espaço que a tela reserva. A barra
   e as abas são React. A webview fica sempre acima do HTML, então ela sai enquanto algo da interface passa na frente.
2. **O plugin controla essas abas pelo mesmo CDP que usa com um Chrome.** O shell abre um servidor em `127.0.0.1` com só os comandos que
   o plugin usa, e um segredo no caminho. Não usamos a porta de depuração do CEF: ela daria acesso também à janela do app, que tem o
   token mestre.
3. **A UI entrega o endereço ao plugin** (`app_attach`), que o guarda na pasta de dados dele. Assim funciona com o daemon embutido e com
   um que já estava rodando, e o daemon não precisa saber do app.
4. **O Chrome sem janela continua**, para a interface aberta no navegador e para o app fechado. Quem o abre e encerra é o daemon
   (`process/start`), pela árvore de processos, como toda CLI. O painel dele recebe os quadros por `Page.startScreencast`, no lugar da
   captura periódica.
5. **O manifesto diz qual tela é o navegador** (`native_browser`), e só o de um plugin que vem com o app. Não há `if` por id.

## Consequências

- O Tauri é usado com a feature `unstable`, que libera as webviews filhas. Uma versão nova pode mudar essa parte.
- Uma aba é uma página da internet na mesma janela do app. O que a separa está em [Segurança](../../conceitos/seguranca.md#navegador),
  e afrouxar um daqueles pontos dá a um site os comandos do app.
- A aba ativa é uma só para o usuário e para todas as tarefas. Uma aba por tarefa é uma decisão que fica para depois.
- **Alternativas recusadas no app desktop:** só o `Page.startScreencast` (mais fluido, e ainda uma imagem: fica para o Chrome sem
  janela) e uma janela separada do Chrome (sai do app).
