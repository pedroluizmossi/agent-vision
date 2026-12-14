---
id: planejamento
title: Planejamento
title_en: Planning
category: work
order: 20
icon: ListTree
panels: ["workItems"]
---

# Planejamento: épicos, features e tarefas

Cada projeto tem um backlog com **épicos**, **features** e **tarefas planejadas**, separado das
execuções dos agents (a decisão está na [ADR 0016](../../contribuir/decisoes/0016-planejamento-e-execucao-de-tarefas.md)).
O item responde **o que falta entregar**; a execução responde **o que a CLI está fazendo**. Uma tarefa
planejada pode ter várias execuções, e um auxiliar que a execução delegou trabalha para o mesmo item.

A visão **Plano** do [quadro](quadro.md) (`#/board?view=plan`, ou `#/board/<projeto>?view=plan`) é onde se cria,
edita, delega, aceita e liga o item a um backlog externo. Com `&item=<id>`, o quadro abre com aquele item no
painel de detalhe; é o que fazem os links abaixo. O endereço antigo `#/projects/<id>/backlog` redireciona para lá.

## O Plano

O Plano mostra a árvore épico › feature › tarefa de um projeto ou de todos, com as features sem épico e as
tarefas sem feature em grupos próprios. Cada linha traz o número do item externo, as dependências pendentes, o
agent e o estado da execução atual, o progresso das tarefas, o estado do item e a ação principal:

| Item | Ação |
| --- | --- |
| tarefa que pode rodar | **Delegar**, ou **Tentar de novo** se já houve execução |
| feature ou épico com tarefas pendentes | **Executar** (ou **Executar de novo**), se não há coordenadora ativa nele |
| feature ou épico sem filhos | **Quebrar**: abre o editor com o pedido pronto no assistente de planejamento |
| em revisão | **Aceitar** e **Pedir ajustes** |
| em espera | **Responder** |

**Aceitar** abre o detalhe, em vez de aceitar, quando o item exige integração ou tem filho ou dependência
pendente. **Pedir ajustes** e **Responder** pedem um texto e o mandam para a execução do item; Pedir ajustes
antes devolve o item para em andamento. **Devolver sem mensagem** só devolve.

**+ tarefa**, dentro da feature, cria a tarefa só com o título. A busca mantém os ancestrais do que achou. Os
ramos fechados e **Mostrar aceitos** ficam gravados no app (`av.boardPlan`). Nas linhas, ↑ e ↓ andam entre os
títulos, ← e → fecham e abrem o ramo, e Enter abre o item.

## O painel de detalhe

Escolher um item em qualquer visão do quadro abre o painel ao lado: descrição, critérios, dependências, filhos,
aceite, vínculo externo e todas as execuções do item, da mais nova para a mais antiga, com estado e custo. Esc
fecha o painel quando o foco está nele. Em janela estreita ele ocupa a largura toda.

## Onde o planejamento aparece

| Lugar | O que mostra | Configuração |
| --- | --- | --- |
| **Lateral** | a seção **Backlog** de cada projeto que tem planejamento: épicos abertos, features e tarefas com o estado de cada item; escolher um item abre o Plano nele. O número conta os itens ainda não aceitos | **Backlog na barra lateral** e **Manter itens aceitos na barra lateral** (aba Lateral) |
| **Tela da execução** | o caminho **épico › feature › tarefa** acima do título, com o estado da tarefa planejada; um auxiliar mostra o item da execução raiz | **Item planejado na tela da tarefa**: tudo, só feature › tarefa, ou esconder (aba Tarefas) |
| **Quadro** | as visões **Plano** (a árvore) e **Trabalho** (as tarefas pelo estado do item); ver [Quadro](quadro.md) | a última visão usada fica no app (`av.boardView`) |
| **Cartões** do quadro e do [Ao vivo](ao-vivo.md) | a feature da tarefa planejada (ou o próprio item, se não tiver feature) | **Feature nos cartões** (aba Tarefas) |
| **Paleta de comandos** | com texto digitado, o grupo **Planejamento** acha itens pelo título, descrição, tipo ou projeto | **Itens planejados na paleta** (aba Tarefas) |
| **Visão geral** | o bloco **Planejamento esperando você**: itens em revisão (primeiro) e em espera, com a decisão pedida; a linha abre a visão Trabalho com o item no detalhe | o bloco entra e sai em **Personalizar** ([Visão geral](visao-geral.md#personalizar)) |
| **Uso** | **Gasto por item planejado** no período, por épico, feature ou tarefa | **Gasto por item planejado** (aba Tarefas) |

## Gasto por item

O gasto vem do [histórico de uso](uso.md): cada turno guarda a tarefa planejada, a feature e o épico da
execução no momento do uso, então mover o item depois não muda o passado. Um turno conta nos três
níveis, e por isso os níveis não se somam entre si. Execuções avulsas, sem item, ficam de fora. Um valor
com `+` tem observações sem preço; um item apagado aparece como **Item removido**.
