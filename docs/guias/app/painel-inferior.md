---
id: painel-inferior
title: Chats e terminais
title_en: Chats and terminals
category: conversations
order: 20
icon: PanelBottom
panels: ["console"]
---

# Painel inferior

Abra **Chats e terminais** para conversar com um agent enquanto consulta outra tela.
O painel aparece embaixo e mantém cada chat ou terminal em uma aba própria.

## Abrir e posicionar

- O ícone **Chats e terminais** na faixa lateral (por padrão, acima de **Serviços**) abre e fecha
  o painel encaixado. Em tela cheia, um clique nesse ícone restaura o painel na posição anterior.
- Também dá para abrir o painel com `Ctrl+J`, `Alt+2` ou pela paleta.
- Com as faixas desligadas, o botão **Chats e terminais** no cabeçalho abre o mesmo painel no lugar da tela atual, ao
  lado da lateral de projetos (a tela volta ao sair da tela cheia); clicar de novo fecha.
- Ao navegar para outra tela com o painel maximizado, ele volta à posição encaixada e mantém as abas abertas.
- Na barra do painel, **Ocupar a janela** e **Voltar para o painel embaixo** alternam entre os dois
  modos.
- Posição, tamanho e tela cheia são da janela de ferramentas **Chats e terminais** (ver
  [Janelas de ferramentas](README.md#janelas-de-ferramentas)).

## O botão +

- **Novo chat no painel**: a mesma conversa da [tela de chat](chat.md), aqui ao lado da tela atual, para uma
  pergunta rápida sem sair de onde você está. Começa como lá (**Quem responde**, **Onde o chat roda**, autonomia, anexos, `@`,
  modelo e esforço) e, depois, o campo é o da [tela da tarefa](tarefa.md#campo-da-conversa), com o mesmo rascunho.
  **Virar tarefa** (`POST /api/tasks/{id}/promote`) passa o chat para a lista de tarefas, com as subtarefas dele; **Chats recentes**
  reabre uma das suas conversas (`GET /api/tasks?chat=true&chat_kind=panel`). Um chat que já está aberto na tela
  principal não se repete no painel, que só avisa isso; em tela cheia ele
  aparece. O lápis ao lado do nome **renomeia** o chat (o nome aparece na aba e nas listas).
- **Terminal**: o shell do daemon (`AV_SHELL`; sem ela, o seu `$SHELL`) num PTY, na pasta da tarefa aberta ou de um projeto (ver
  [Shell solto](terminais.md#shell-solto)).
- O terminal de um [comando executado pela conversa](terminais.md#executar-um-comando-da-conversa) aparece aqui quando você pede, ou
  quando o comando precisa de você.
- **Terminal do Claude Code / Oh My Pi / Codex**: a TUI do agent numa conversa nova.

O chat daqui é a versão estreita da [tela de chat](chat.md): para ter os arquivos ao lado e todas as ações, use
**Abrir a conversa**.

## Fechar

- Fechar a aba de um terminal encerra o processo; a de um chat só sai da tela.
- A aba de um terminal cujo processo acabou mostra **encerrado**; a saída continua lá, e **Reabrir terminal** começa outro.
- Esconder o painel não encerra nada.
- As abas abertas ficam salvas (`av.layout.panel`).

Os terminais em si (PTY, scrollback, efeitos) estão em [Terminais](terminais.md).
