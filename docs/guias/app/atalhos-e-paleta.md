---
id: atalhos-e-paleta
title: Atalhos e paleta
title_en: Shortcuts and command palette
category: tutorial
order: 80
icon: Keyboard
---

# Atalhos e paleta de comandos

Pressione `Ctrl+K`, digite **Todas as tarefas** e escolha a ação para abrir a lista.
Ao lado das ações, a paleta mostra os atalhos em vigor. Para consultar as teclas padrão,
veja [Atalhos](../../referencia/atalhos.md).

## Paleta de comandos

A **paleta de comandos** abre com `Ctrl+K` (`⌘K` no macOS) ou pelo botão de busca no cabeçalho.

- Navega para a visão geral, o quadro, as sessões, o quadro de um projeto, a visão de um projeto ou uma
  tarefa ou conversa recente (busca pelo prompt, id, agent ou função).
- Roda as ações do app (delegar, presets, configurações, janelas...), cada uma com o atalho em vigor ao
  lado. É por ela que se chega, por exemplo, a **Todas as tarefas**, **Parar todas as tarefas** e **Restaurar o
  layout padrão das janelas**.
- Digitar um id ou prefixo de id (8+ dígitos hexadecimais, com ou sem hífens) oferece **Abrir tarefa
  …**, que procura nas tarefas carregadas e, com o id completo, no daemon.
- Digitar um texto oferece **Buscar "…" em tarefas e conversas** (ver [Busca](tarefas.md#busca)) e lista as
  opções das [configurações](../../referencia/configuracoes-do-app.md) com aquele nome; escolher uma abre a
  seção com a opção marcada.
- Com texto digitado, o grupo **Planejamento** lista épicos, features e tarefas planejadas; escolher um
  abre o item no Plano do Quadro ([Planejamento](planejamento.md)).

## Atalhos de uma tecla

Fora de campos de texto e de diálogos também valem atalhos de uma tecla:

| Tecla | Ação |
| --- | --- |
| `N` | delegar tarefa |
| `?` | mostra a lista de atalhos |
| `G` e depois `H` / `B` / `S` | vai para início, quadro ou sessões |
| `[` | recolhe a lateral |

As teclas das janelas de ferramentas estão em [App desktop](README.md#janelas-de-ferramentas), e as do
quadro, em [Quadro](quadro.md#teclado).

## Mudar as teclas

**Configurações → Atalhos** lista todas as ações, agrupadas (Ir para, Exibição, Janelas de ferramentas,
Tarefas, Ajuda, No quadro, Janela Serviços, No terminal), com uma busca por ação ou tecla.

- **Mudar** grava a tecla pressionada: um acorde com modificador, como `Ctrl+Shift+B`, ou duas teclas
  soltas em sequência, como `G B`. Esc cancela a gravação.
- No [tamanho do texto de um arquivo](../arquivos-da-tarefa.md#tamanho-do-texto), a gravação também aceita segurar `Ctrl`, `Alt` ou
  `Shift` e girar a rodinha. Ela aparece como `Scroll`.
- **Tirar** deixa a ação sem atalho.
- **Padrão** volta ao original; **Restaurar todos os atalhos padrão** volta todos.
- A mesma tecla em duas ações do mesmo lugar é avisada. Teclas do quadro só valem nele e podem repetir
  as do resto do app.
- A mesma aba desliga todos os atalhos (**Atalhos de teclado**); o `Ctrl+K` continua valendo.
- O `?` também leva até ela por **Personalizar**, e mostra as teclas da conversa, do arquivo, do terminal e dos serviços.

As teclas mudadas valem em [todas as janelas](../../referencia/configuracoes-do-app.md#compartilhado-ou-local), no app instalado e no navegador.
