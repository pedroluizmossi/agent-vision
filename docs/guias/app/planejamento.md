# Planejamento: épicos, features e tarefas

Cada projeto tem um backlog com **épicos**, **features** e **tarefas planejadas**, separado das
execuções dos agents (a decisão está na [ADR 0016](../../contribuir/decisoes/0016-planejamento-e-execucao-de-tarefas.md)).
O item responde **o que falta entregar**; a execução responde **o que a CLI está fazendo**. Uma tarefa
planejada pode ter várias execuções, e um auxiliar que a execução delegou trabalha para o mesmo item.

O backlog do projeto (`#/projects/<id>/backlog`) é onde se cria, edita, delega, aceita e liga o item a
um backlog externo. Com `?item=<id>`, ele abre com aquele item escolhido; é o que fazem os links abaixo.

## Onde o planejamento aparece

| Lugar | O que mostra | Configuração |
| --- | --- | --- |
| **Lateral** | a seção **Backlog** de cada projeto que tem planejamento: épicos abertos, features e tarefas com o estado de cada item; escolher um item abre o backlog nele. O número conta os itens ainda não aceitos | **Backlog na barra lateral** e **Manter itens aceitos na barra lateral** (aba Lateral) |
| **Tela da execução** | o caminho **épico › feature › tarefa** acima do título, com o estado da tarefa planejada; um auxiliar mostra o item da execução raiz | **Item planejado na tela da tarefa**: tudo, só feature › tarefa, ou esconder (aba Tarefas) |
| **Quadro** | **Planejamento**, ao lado de **Execuções** no alto do quadro: tarefas, features ou épicos nas colunas do estado do item (Aberto, Em andamento, Em espera, Em revisão, Aceito), com critérios e progresso dos filhos | a escolha fica no quadro (`av.board`) |
| **Cartões** do quadro e do [Ao vivo](ao-vivo.md) | a feature da tarefa planejada (ou o próprio item, se não tiver feature) | **Feature nos cartões** (aba Tarefas) |
| **Paleta de comandos** | com texto digitado, o grupo **Planejamento** acha itens pelo título, descrição, tipo ou projeto | **Itens planejados na paleta** (aba Tarefas) |
| **Visão geral** | o bloco **Planejamento esperando você**: itens em revisão (primeiro) e em espera, com a decisão pedida | o bloco entra e sai em **Personalizar** ([Visão geral](visao-geral.md#personalizar)) |
| **Uso** | **Gasto por item planejado** no período, por épico, feature ou tarefa | **Gasto por item planejado** (aba Tarefas) |

## Gasto por item

O gasto vem do [histórico de uso](uso.md): cada turno guarda a tarefa planejada, a feature e o épico da
execução no momento do uso, então mover o item depois não muda o passado. Um turno conta nos três
níveis, e por isso os níveis não se somam entre si. Execuções avulsas, sem item, ficam de fora. Um valor
com `+` tem observações sem preço; um item apagado aparece como **Item removido**.
