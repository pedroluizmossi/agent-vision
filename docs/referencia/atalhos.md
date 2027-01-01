---
id: atalhos
title_en: Keyboard shortcuts
category: reference
order: 60
icon: Keyboard
---

# Atalhos de teclado

<!-- Arquivo gerado: não edite à mão. -->

> **Página gerada** a partir do catálogo de ações do app (`app/src/lib/app-actions.ts`, `defineActions`) pelo teste `app/src/docs-atalhos.test.ts`, com os rótulos em português de `app/src/locales/`. Para mudar, mude o catálogo ou os textos e regenere com `UPDATE_REFERENCE_DOCS=1 pnpm vitest run src/docs-atalhos.test.ts` (na pasta `app/`); o CI falha se o arquivo commitado ficar diferente.

Todas as ações do app, com as teclas padrão e onde cada uma vale. O usuário muda as teclas em **Configurações → Atalhos** (uma ação pode ficar sem tecla); a paleta de comandos e a ajuda do `?` mostram as teclas em uso. Como usar a paleta e os atalhos: [atalhos e paleta](../guias/app/atalhos-e-paleta.md).

- `Ctrl` vale `⌘` no macOS, e `Alt` vale `⌥`.
- `G` depois `H` é uma sequência: aperte uma tecla e depois a outra.
- Num escopo interno (o quadro, uma janela), a tecla do escopo tem a vez sobre a mesma tecla global.
- **Na paleta**: a ação aparece na paleta de comandos quando há quem a trate.

## Globais

Escopo `global`. Valem no app todo, com o foco fora de campos de texto, do editor e do terminal (a não ser onde a coluna **Também com o foco em** diz o contrário).

| Ação | Teclas padrão | Grupo | Também com o foco em | Na paleta | Id |
|---|---|---|---|---|---|
| Ir para a visão geral | `G` depois `H` | Ir para | - | sim | `go.home` |
| Central de orquestração | - | Ir para | - | sim | `go.orchestration` |
| Ir para o quadro | `G` depois `B` | Ir para | - | sim | `go.board` |
| Todas as tarefas | - | Ir para | - | sim | `go.table` |
| Ao vivo | - | Ir para | - | sim | `go.live` |
| Uso | - | Ir para | - | sim | `go.usage` |
| Abrir bots | - | Ir para | - | sim | `go.bots` |
| Abrir vínculos | - | Ir para | - | sim | `go.links` |
| Abrir agendamentos | - | Ir para | - | sim | `go.schedules` |
| Abrir workflows | - | Ir para | - | sim | `go.workflows` |
| Abrir a loja | - | Ir para | - | sim | `go.store` |
| Ir para as sessões | `G` depois `S` | Ir para | - | sim | `go.sessions` |
| Começar um chat na tela principal, no projeto que você está vendo | `C` ou `Ctrl+Shift+O` | Ir para | - | sim | `go.newChat` |
| Abrir a conversa do projeto | - | Ir para | - | sim | `go.projectConversation` |
| Silenciar por 1 hora | - | Exibição | - | sim | `app.dnd.hour` |
| Silenciar até amanhã às 8h | - | Exibição | - | sim | `app.dnd.morning` |
| Voltar a avisar | - | Exibição | - | sim | `app.dnd.off` |
| Configurações | - | Exibição | - | sim | `app.settings` |
| Mostrar ou ocultar a lateral | `[` ou `Alt+1` | Exibição | - | sim | `view.toggleSidebar` |
| Mostrar ou esconder o painel de chats e terminais | `Ctrl+J` ou `Alt+2` | Exibição | campo de texto, editor, terminal | sim | `view.togglePanel` |
| Novo chat no painel | - | Exibição | - | sim | `view.newChat` |
| Aumentar a tela ou janela em uso | `Ctrl+Scroll ↑` ou `Ctrl+=` | Exibição | campo de texto, editor, terminal | sim | `view.zoomIn` |
| Diminuir a tela ou janela em uso | `Ctrl+Scroll ↓` ou `Ctrl+-` | Exibição | campo de texto, editor, terminal | sim | `view.zoomOut` |
| Tela ou janela no tamanho normal | `Ctrl+0` | Exibição | campo de texto, editor, terminal | sim | `view.zoomReset` |
| Mostrar ou ocultar a janela Serviços | `Alt+4` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `view.toggleServices` |
| Mostrar ou ocultar a janela Work items | `Alt+5` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `view.toggleWorkItems` |
| Mostrar ou ocultar a janela Atividade | `Alt+6` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `view.toggleActivity` |
| Mostrar ou ocultar a janela Revisão | `Alt+7` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `view.toggleReview` |
| Coveiro: achar as tarefas que já morreram | - | Janelas de ferramentas | - | sim | `view.openTriage` |
| Alternar janela de plugins | - | Janelas de ferramentas | - | sim | `view.togglePluginWindow` |
| Alternar janela de plugins à esquerda | - | Janelas de ferramentas | - | sim | `view.togglePluginWindowLeft` |
| Alternar janela de plugins embaixo | - | Janelas de ferramentas | - | sim | `view.togglePluginWindowBottom` |
| Esconder ou restaurar todas as janelas de ferramentas | `Ctrl+Shift+F12` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `window.hideAll` |
| Esconder a janela de ferramentas em foco | `Shift+Esc` | Janelas de ferramentas | campo de texto, editor, terminal | não | `window.hideActive` |
| Restaurar o layout padrão das janelas | - | Janelas de ferramentas | - | sim | `window.reset` |
| Fechar aba ativa | `Alt+W` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `tabs.close` |
| Próxima aba | `Ctrl+Alt+→` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `tabs.next` |
| Aba anterior | `Ctrl+Alt+←` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `tabs.prev` |
| Reabrir aba fechada | `Alt+Shift+T` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `tabs.reopen` |
| Mover a aba ativa para a esquerda | `Alt+Shift+PAGEUP` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `tabs.moveLeft` |
| Mover a aba ativa para a direita | `Alt+Shift+PAGEDOWN` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `tabs.moveRight` |
| Buscar nas abas abertas | `Alt+Shift+A` | Janelas de ferramentas | campo de texto, editor, terminal | sim | `tabs.list` |
| Fixar ou desafixar aba ativa | - | Janelas de ferramentas | - | sim | `tabs.togglePin` |
| Fechar outras abas | - | Janelas de ferramentas | - | sim | `tabs.closeOthers` |
| Fechar todas as abas | - | Janelas de ferramentas | - | sim | `tabs.closeAll` |
| Novo workflow | - | Tarefas | - | sim | `workflows.new` |
| Salvar o workflow | `Ctrl+S` | Tarefas | campo de texto, editor | sim | `workflows.save` |
| Delegar tarefa | `N` | Tarefas | - | sim | `tasks.delegate` |
| Parar todas as tarefas | - | Tarefas | - | sim | `tasks.stopAll` |
| Agents | - | Tarefas | - | sim | `tasks.presets` |
| Novo bot | - | Tarefas | - | sim | `bots.new` |
| Pedir ao bot… | - | Tarefas | - | sim | `bots.run` |
| Novo agendamento | - | Tarefas | - | sim | `schedules.new` |
| Buscar na conversa | `Ctrl+F` | Tarefas | campo de texto | sim | `conversation.find` |
| Ir ao pedido anterior | `Alt+↑` | Tarefas | campo de texto | sim | `conversation.previous` |
| Ir ao próximo pedido | `Alt+↓` | Tarefas | campo de texto | sim | `conversation.next` |
| Ir à pergunta ou falha pendente | `Alt+P` | Tarefas | campo de texto | sim | `conversation.pending` |
| Começar ou parar o ditado na conversa; segurando as teclas, fale e solte para concluir | `Ctrl+Shift+Space` | Tarefas | campo de texto | sim | `conversation.dictate` |
| Paleta de comandos | `Ctrl+K` | Ajuda | campo de texto | não | `palette.open` |
| Documentação | - | Ajuda | - | sim | `help.docs` |
| A versão que você usa, a mais recente e as notas de cada uma. | - | Ajuda | - | sim | `help.news` |
| Pergunta agora ao GitHub qual é a última versão. | - | Ajuda | - | sim | `help.update` |
| Idioma e tema, agents, projeto, padrões de delegação, ligações e a primeira tarefa. | - | Ajuda | - | sim | `help.setup` |
| Esta lista de atalhos | `?` | Ajuda | - | sim | `help.shortcuts` |
| Perguntar ao assistente | `Alt+3` | Ajuda | campo de texto, editor, terminal | sim | `help.assistant` |

## Quadro

Escopo `board`. Valem na tela do quadro (`#/board`).

| Ação | Teclas padrão | Grupo | Também com o foco em | Na paleta | Id |
|---|---|---|---|---|---|
| Próxima execução da lista | `J` ou `↓` | No quadro | - | não | `board.down` |
| Execução anterior da lista | `K` ou `↑` | No quadro | - | não | `board.up` |
| Grupo de execuções anterior | `H` ou `←` | No quadro | - | não | `board.left` |
| Próximo grupo de execuções | `L` ou `→` | No quadro | - | não | `board.right` |
| Abrir a tarefa em foco | `Enter` | No quadro | - | não | `board.open` |
| Marcar ou desmarcar a tarefa em foco | `X` | No quadro | - | não | `board.select` |
| Limpar o foco e a seleção | `Esc` | No quadro | - | não | `board.clear` |

## Campo da conversa

Escopo `conversation`. Valem com o foco no campo de uma conversa (tela da tarefa, painel de chats, conversa do projeto).

| Ação | Teclas padrão | Grupo | Também com o foco em | Na paleta | Id |
|---|---|---|---|---|---|
| Parar o turno do agent (no campo da conversa) | `Esc` | Tarefas | campo de texto | não | `conversation.stop` |
| Alternar a autonomia da próxima mensagem entre total e somente leitura (no campo da conversa) | `Alt+M` | Tarefas | campo de texto | não | `conversation.cycleMode` |

## Arquivo aberto

Escopo `files`. Valem com o foco num arquivo aberto no app, e a rodinha (`Scroll`), com o mouse sobre ele. Salvar é só para um arquivo [em edição](../guias/arquivos-da-tarefa.md#editar-um-arquivo).

| Ação | Teclas padrão | Grupo | Também com o foco em | Na paleta | Id |
|---|---|---|---|---|---|
| Salvar arquivo | `Ctrl+S` | Exibição | campo de texto, editor | sim | `files.save` |
| Aumentar o texto do arquivo | `Ctrl+Scroll ↑` ou `Ctrl+=` | Exibição | campo de texto, editor | sim | `files.zoomIn` |
| Diminuir o texto do arquivo | `Ctrl+Scroll ↓` ou `Ctrl+-` | Exibição | campo de texto, editor | sim | `files.zoomOut` |
| Texto do arquivo no tamanho normal | `Ctrl+0` | Exibição | campo de texto, editor | sim | `files.zoomReset` |

## Terminal

Escopo `terminal`. Valem com o foco num terminal (a tela dele ou a aba do painel) e agem nele. Copiar, colar e quebrar linha estão em [Terminais](../guias/app/terminais.md#atalhos-no-terminal).

| Ação | Teclas padrão | Grupo | Também com o foco em | Na paleta | Id |
|---|---|---|---|---|---|
| Buscar no terminal | `Ctrl+Shift+F` | No terminal | terminal, campo de texto | não | `terminal.find` |
| Limpar terminal | `Ctrl+Shift+K` | No terminal | terminal | não | `terminal.clear` |

## Janela Serviços

Escopo `tool:services`. Valem com o foco na janela **Serviços** e agem no serviço escolhido nela.

| Ação | Teclas padrão | Grupo | Também com o foco em | Na paleta | Id |
|---|---|---|---|---|---|
| Rodar o serviço escolhido | `Shift+F10` | Janela Serviços | terminal | não | `services.start` |
| Parar o serviço escolhido | `Ctrl+F2` | Janela Serviços | terminal | não | `services.stop` |
| Reiniciar o serviço escolhido | `Ctrl+F5` | Janela Serviços | terminal | não | `services.restart` |
| Rodar só a preparação do serviço escolhido | - | Janela Serviços | terminal | não | `services.prepare` |
| Buscar no log do serviço escolhido | `Ctrl+F` | Janela Serviços | terminal, campo de texto | não | `services.find` |
| Ligar ou desligar o log compacto dos serviços | - | Janela Serviços | terminal | não | `services.compact` |
| Recolher ou mostrar a lista de serviços | - | Janela Serviços | terminal | não | `services.toggleList` |
