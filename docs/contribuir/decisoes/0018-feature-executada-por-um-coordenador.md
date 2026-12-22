# 0018. Feature executada por um agent coordenador, e o pai acompanha os filhos

- **Estado:** aceita e implementada (`crates/core/src/manager/work.rs`, `delegate` com `work_item` em
  `crates/core/src/orchestration.rs`, `app/src/components/board/plan/`); emenda a
  [0016](0016-planejamento-e-execucao-de-tarefas.md)
- **Data:** 2026-11-29

## Contexto

A [0016](0016-planejamento-e-execucao-de-tarefas.md) separou itens de trabalho de execuções e decidiu que
"épicos e features não abrem processos" e que o aceite do conjunto é explícito. Na prática, o fluxo ficou
manual e confuso:

- **Uma feature não podia ser executada.** Para implementar uma feature, o usuário abria cada tarefa, delegava,
  esperava o aceite e só então delegava a seguinte, a que dependia dela. O preset Tech lead já sabe dividir o
  trabalho e delegar, mas as subtarefas que ele cria não ficavam ligadas aos itens do backlog: nada andava no
  planejamento.
- **O aceite aparecia antes do trabalho.** Numa tarefa sem execução, **Aceitar item de trabalho** era a ação
  principal. Parecia "aprovar o plano", mas marcava a tarefa como entregue sem nenhum agent rodar, e liberava
  as dependentes.
- **O pai não acompanhava os filhos.** Uma feature aceita continuava aceita depois que uma tarefa dela era
  reaberta, e uma feature com todas as tarefas aceitas continuava aberta sem sinal de que esperava o aceite.

## Decisão

**Feature e épico podem receber uma execução coordenadora, que delega as tarefas descendentes já ligadas aos
itens. O estado do pai segue o dos filhos, e o aceite do conjunto continua explícito.**

### Execução coordenadora

- Feature e épico aceitam uma execução, como a tarefa. Ela é a **coordenadora**: não implementa, delega. O app
  abre o Delegar com o preset de **Configurações → Tarefas → Preset que executa features** (padrão: Tech lead) e
  um prompt com a lista das tarefas, dependências e estados.
- A ferramenta `delegate` ganha `work_item`. Só a coordenadora de um ancestral delega um item, e só uma tarefa
  descendente cujas dependências já foram aceitas. A subtarefa passa a ser a execução responsável pela tarefa:
  recebe `update_work_item` e `finish_work_item`, e o fim bem-sucedido do turno aplica a declaração como em
  qualquer execução planejada. As outras subtarefas (o Revisor que a coordenadora chama, por exemplo) continuam
  auxiliares, sem item.
- O MCP da coordenadora traz a orientação: delegar em paralelo o que não depende entre si, esperar, mesclar e,
  a cada aceite, delegar o que ficou liberado. Uma tarefa que exige revisão espera o usuário; a coordenadora
  encerra o turno dizendo o que falta, e pode ser executada de novo.
- A coordenadora não precisa declarar entrega. No fim de um turno bem-sucedido, se todas as tarefas filhas
  estão aceitas, o item vai para **em revisão**; senão, continua em andamento.
- O custo da coordenadora é atribuído à própria feature (ou ao épico) no [histórico de uso](0015-historico-duravel-de-uso.md).

### Devolver uma tarefa entregue

Uma tarefa pode ser entregue antes de a coordenadora terminar a revisão dela (sem revisão exigida, o aceite é
automático). Sem caminho de volta, a coordenadora juntava o ajuste a outra tarefa. O `send` da coordenadora
numa subtarefa que responde por uma tarefa da feature **devolve** a tarefa:

| Estado da tarefa | Efeito |
| --- | --- |
| Em revisão | Volta para em andamento. |
| Aceita sozinha (`accepted_by: auto`) | Reabre: sai das entregas aceitas e volta para em andamento. |
| Aceita pelo usuário (`accepted_by: user`) | Recusado: só ele desfaz o próprio aceite. |

O aceite é automático quando a tarefa não exige revisão humana. Se ela exige integração, ele espera o merge da
coordenadora, que cumpre essa exigência. O item aceito antes de existir `accepted_by` segue a regra antiga: com
revisão ou integração exigidas, o aceite conta como do usuário.

A nota do item guarda o motivo ("Devolvido pela coordenadora: ..."), e a feature volta a andar. Com a worktree da
subtarefa ainda ativa, a mesma conversa continua. Com a worktree já mesclada, o daemon abre uma **nova tentativa
do mesmo item** (`retry_of` na anterior), a partir do código atual, com o pedido de ajuste e o resumo da tentativa
anterior no prompt. Tarefas dependentes que já começaram continuam: elas seguem sobre a versão anterior.

### O pai acompanha os filhos

| Evento num filho | Efeito no pai |
| --- | --- |
| O filho recebe uma execução | Pai aberto passa a **em andamento** |
| Todos os filhos foram aceitos | Pai aberto ou em andamento vai para **em revisão**, se nenhuma coordenadora roda nele (ela fecha o pai no fim do turno) |
| O filho é reaberto, volta de um estado remoto ou nasce sob o pai | Pai aceito ou em revisão volta para **em andamento** e sai das entregas aceitas |

O aceite do conjunto continua explícito, como na 0016: **em revisão** só diz que falta o usuário aceitar.

### Aceite sem execução

Numa tarefa sem execução (ou numa feature sem filhos), o aceite sai da ação principal. O app mostra
**Delegar execução** e, como ação secundária, **Marcar como feita sem execução**, que pede confirmação (e a
integração, se o item exigir). A API continua aceitando o aceite manual: a regra é de apresentação.

## Consequências

- O fluxo de uma feature é: criar a feature com as tarefas, **Executar feature** e aceitar o que for para revisão.
- A coordenadora ocupa uma vaga enquanto roda e conta os limites de delegação (`AV_MAX_ACTIVE`,
  `AV_MAX_DEPTH`, teto de custo da árvore), como qualquer tarefa que delega.
- Itens aceitos antes desta mudança não são recalculados: uma feature aceita com tarefas abertas continua
  aceita até um filho mudar.

## Alternativas consideradas

- **O daemon delegar sozinho cada tarefa liberada.** Determinístico, mas precisaria de escolha de preset por
  tarefa, de revisão e de mescla das worktrees, que o coordenador já faz com as ferramentas existentes.
- **Aceitar a feature automaticamente quando todos os filhos são aceitos.** Contraria a 0016: os filhos aceitos
  não garantem que o conjunto atende aos critérios da feature.
