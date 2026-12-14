---
id: backlog
title_en: Project backlog
category: work
order: 30
icon: Layers
routes: ["/projects/$projectId/backlog"]
---

# Backlog do projeto

O backlog organiza o trabalho de um projeto em **épicos**, **features** e **tarefas de trabalho**, sem abrir
uma CLI. Ele fica na visão **Plano** do quadro ([Planejamento](planejamento.md#o-plano)): abra pelo quadro, pela
visão do projeto ou cadastre um item por **Novo trabalho → Novo item de trabalho** (o
formulário e o assistente de planejamento estão em [Delegar tarefa](delegar.md)). As regras de fundo estão nas
decisões [0016](../../contribuir/decisoes/0016-planejamento-e-execucao-de-tarefas.md) e
[0018](../../contribuir/decisoes/0018-feature-executada-por-um-coordenador.md).

O estado do item diz **o que falta entregar**: aberto, em andamento, esperando, em revisão ou aceito. O
estado da execução (a tarefa do agent) diz o que a CLI está fazendo. Um agent terminar bem não aceita o item:
a execução precisa declarar a entrega pronta, com uma evidência por critério de aceite.

## Delegar uma tarefa

Numa tarefa de trabalho, **Delegar execução** abre o Delegar com o título, a descrição e os critérios. Quando
o agent declara a entrega e o turno termina bem, a tarefa é aceita, ou vai para **em revisão** se exigir
revisão ou integração. Em revisão, **Aceitar item de trabalho** fecha a tarefa e **Pedir ajustes** a devolve com
uma mensagem para a execução. Em espera, **Responder** manda a resposta à execução.
Uma tarefa que depende de outra só pode ser delegada depois que a outra for aceita.

**Marcar como feita sem execução** serve só para trabalho feito fora do agent-vision: nenhum agent roda, a
tarefa é aceita na hora e as dependentes são liberadas. Pede confirmação.

## Executar uma feature

Numa feature (ou num épico), **Executar feature** abre o Delegar com o preset coordenador e um prompt com a
lista das tarefas. O coordenador não implementa: ele delega cada tarefa liberada a um agent (pelo preset
Implementador, por exemplo), espera, traz o trabalho das worktrees com `merge` e, a cada aceite, delega as
tarefas que dependiam da aceita. Cada subtarefa fica ligada à sua tarefa no backlog, que anda sozinha.

- O preset vem de **Configurações → Planejamento → Preset que executa features** (padrão: o preset padrão **Tech lead**, mesmo renomeado). Ele precisa
  poder delegar a outros presets.
- Tarefas que exigem revisão esperam você. Se só restarem tarefas assim, o coordenador encerra o turno dizendo
  o que falta; depois de aceitá-las, use **Executar de novo** para continuar.
- Se a revisão do coordenador achar um problema numa tarefa já entregue, ele a **devolve**: a tarefa volta a
  andar com a nota "Devolvido pela coordenadora", e o ajuste roda na mesma conversa ou, se o trabalho já foi
  mesclado, numa nova tentativa da mesma tarefa. Uma tarefa que você aceitou ele não reabre.
- Quando todas as tarefas são aceitas, a feature vai para **em revisão**. O aceite da feature é seu.
- Até 4 tarefas andam ao mesmo tempo, o limite de subtarefas por árvore (`AV_MAX_SUBTASKS`, em
  [Ambiente](../../referencia/ambiente.md)).

## O pai acompanha os filhos

- Uma tarefa que começa põe a feature em andamento.
- Com todas as tarefas aceitas, a feature vai para revisão (sem coordenador rodando nela).
- Reabrir uma tarefa, ou criar uma tarefa nova numa feature aceita, devolve a feature para em andamento.

## Backlog externo

Um item pode ser vinculado a uma issue do GitHub ou a um work item do Azure DevOps, com políticas de
sincronização por provedor (**Políticas de sincronização**). No modo manual, aceitar localmente não fecha o
item remoto. Em **Tipos trazidos da fonte**, a mesma política diz em que nível cada tipo é trazido; sem linha,
Epic vira épico, Feature, User Story, Product Backlog Item e Requirement viram feature e o resto vira tarefa,
sem diferenciar maiúsculas. Ver [GitHub](../integracoes/github.md) e [Azure DevOps](../integracoes/azure-devops.md).
