# 0016. Itens de trabalho, execuções e conclusão explícita

- **Estado:** aceita; emendada pela [0018](0018-feature-executada-por-um-coordenador.md) (feature e épico
  recebem uma execução coordenadora, e o pai acompanha os filhos) e pela
  [0024](0024-quadro-plano-trabalho-e-execucoes.md) (o quadro, trazer um item da fonte e a origem da execução)
- **Data:** 2026-11-29

## Contexto

Hoje `Task` é tanto o objeto da fila quanto o item que o usuário acompanha como trabalho. O [ciclo atual](../../conceitos/ciclo-da-tarefa.md#estados)
marca `completed` quando a CLI termina com sucesso, mesmo que o agent tenha pedido uma informação ou
entregado só parte do resultado. Uma tentativa pode gerar outro registro ligado por `retry_of`. O
mesmo estado alimenta revisão, espera por dependência e visualização do trabalho, embora cada uma
dessas operações queira saber algo diferente.

Uma entrega real pode atravessar vários turnos, agentes, revisões e tentativas. O usuário precisa
planejá-la sem abrir uma CLI e decidir como o Agent Vision interage com GitHub, Azure DevOps ou outra
fonte externa. Para [analytics de uso](0015-historico-duravel-de-uso.md), sucesso de execução não pode
ser contado como entrega aceita.

## Decisão

**Separar os itens de trabalho das execuções. O projeto organiza épicos, features e tarefas; a tarefa
pode receber execuções e só avança para conclusão por uma declaração explícita e pela política de
aceite. A automação do backlog externo é uma escolha do usuário, não um efeito implícito da execução.**

### Hierarquia e identidade

- **Épico** agrupa features em torno de um objetivo. **Feature** descreve uma entrega com critérios de
  aceite e agrupa tarefas. **Tarefa de trabalho** tem escopo, critérios, dependências e estado próprios.
  Features sem épico e tarefas sem feature são permitidas. Épicos e features não abrem processos.
- **Execução** é uma tentativa de trabalhar na tarefa. Pode ter vários turnos e conservar a sessão da
  CLI. Um retry abre outra execução para a mesma tarefa; não cria cartão, não muda o escopo e não
  perde o custo ou as evidências das tentativas anteriores. `av run` e chats avulsos podem iniciar uma
  execução sem item planejado.
- **Delegação** cria uma execução auxiliar, ligada à execução que delegou. Não cria automaticamente
  uma tarefa no backlog. Uma revisão planejada como tarefa tem identidade e critérios próprios; uma
  revisão convocada pelo runner é auxiliar. Relação de planejamento, dependência e parentesco de
  execução são vínculos distintos.
- A hierarquia respeita o projeto e não admite ciclos. Progresso de uma feature ou épico pode ser
  derivado dos filhos, mas todos os filhos aceitos não equivalem ao aceite do conjunto. A aceitação
  da feature ou do épico é explícita.

### Ciclo de trabalho e aceite

O estado do item responde **o que falta entregar**; o da execução responde **o que a CLI está fazendo**.
O quadro mostra itens de trabalho; o mural ao vivo mostra execuções. Uma tarefa pode estar em
andamento sem nenhum processo ativo.

| Evento | Efeito no item de trabalho |
| --- | --- |
| A CLI encerra bem sem declaração de conclusão | Continua aberto. O turno libera a vaga; não dispara retry nem outro turno por padrão. |
| O agent pede decisão ou registra impedimento | Mostra o motivo da espera. Uma resposta, dependência satisfeita com retomada autorizada ou ação do usuário pode reativá-lo, sem ocupar vaga enquanto parado. |
| O agent declara que terminou e a CLI encerra bem | Vai para revisão se exigida. Caso contrário, pode ser aceito quando os critérios da política estiverem satisfeitos. |
| A CLI falha, é interrompida ou cancelada | A execução registra o resultado e o consumo observado. O item não fecha. Declaração daquele turno não é promovida a aceite. |
| A revisão pede ajustes ou o usuário reabre | Volta ao trabalho sem apagar tentativas, evidências nem aceitações anteriores. |

A declaração identifica quais critérios foram atendidos e aponta evidências. O daemon só a aplica no
fechamento bem-sucedido do turno que a recebeu, se a atribuição e a revisão dos critérios ainda forem
válidas. Texto da resposta, código de saída, abertura de PR e aprovação de revisão são sinais distintos.
Se a política exige integração, um PR aberto ou aprovado, mas ainda não integrado, não basta.

Dependências entre **itens de trabalho** são satisfeitas pelo aceite, não pelo fim da CLI. Já `wait`,
`result` e `notify` sobre **execuções auxiliares** tratam do encerramento dessas execuções; não esperam
aceite de backlog. A retomada motivada por resultado delegado não constitui aceite do item responsável.

### Ferramentas MCP e autoridade

As ferramentas são expostas pelo MCP já usado pelos agents, inclusive pelo Oh My Pi através do mesmo
contrato. O daemon resolve projeto, execução ativa e tarefa atribuída pelo token do turno, sem confiar
em `project_id` ou em identidade informada pelo agent.

| Ferramenta | Autorização e efeito |
| --- | --- |
| `list_work_items`, `get_work_item` | Consultam backlog, critérios, status e dependências do projeto autorizado. Não dão acesso ao transcript de outra execução. |
| `update_work_item` | Registra progresso, pergunta ou impedimento no item atribuído à execução. Não edita critérios, escopo ou prioridade. |
| `finish_work_item` | Registra uma declaração de prontidão vinculada ao item e ao turno. Não altera diretamente o estado para aceito. |

Por padrão, há uma execução responsável por item de trabalho de cada vez. O daemon confere essa
autoridade na chamada e no fechamento do turno; uma execução substituída não pode alterar nem fechar o
item com uma chamada atrasada. Auxiliares não herdam a autoridade de concluir o item do pai. Planejar,
atribuir, editar escopo ou administrar outros itens requer autorização separada, inclusive para um agent
planejador. Poder executar comandos, delegar ou ler o projeto não concede essa autorização.

### Backlog externo: escolha do usuário

O usuário escolhe a política por projeto e integração. **Manual** é o padrão quando não há escolha.
A política mapeia campos e transições permitidos; não se deduz permissão de escrita pela existência de
um vínculo, pelo login da CLI ou pela autonomia do agent.

| Política | Comportamento |
| --- | --- |
| **Manual** | Vincula o item remoto ao local sem sincronização de estado automática. O usuário pode agir no provedor ou pedir uma atualização pontual no app, onde houver suporte. Aceitar localmente não fecha o remoto por si só. |
| **Automática** | Sincroniza somente nas direções e nos campos que o usuário habilitou: entrada, saída ou ambas. O usuário define qual lado é autoridade para cada campo sincronizado e quais transições locais podem produzir escrita remota. Por exemplo, publicar **Aceito**, mas nunca **Pronto para revisão**, como fechamento remoto. |

Quando uma integração não oferece a ação ou não permite verificar o estado remoto, a automação não
simula sucesso. O vínculo guarda provedor, destino e identificador externo estável. Na sincronização,
o daemon identifica escritas próprias para evitar eco, repete operações sem duplicar efeitos e mostra
falhas ou conflitos. Se o remoto mudou desde a última leitura, não sobrescrever silenciosamente:
reconciliar pela autoridade configurada quando seguro ou pedir resolução. Desligar a automação impede
novas escritas e suspende as pendentes não enviadas; o estado local continua visível, inclusive quando
a publicação remota falha. O agent não recebe credenciais do provedor nem acesso direto para contornar
a política. A rede continua nas integrações do daemon, não no core.

### Histórico, migração e ordem de entrega

O [histórico durável de uso](0015-historico-duravel-de-uso.md) liga **turno → execução → tarefa de
trabalho → feature → épico** quando houver item planejado. Capturar essa atribuição no momento do uso
sem reescrever o passado ao mover o item. A dimensão de resultado distingue encerramento da tentativa
de aceite da entrega. Gasto no período segue a data do uso; custo da entrega inclui as tentativas e
auxiliares atribuídas sem aumentar a contagem de entregas.

O app está em desenvolvimento sem usuários: podemos substituir contratos de API, CLI, MCP e UI em uma
mudança coordenada, sem aliases ou modo de compatibilidade. Preservar registros que ainda existam é uma
questão de integridade, não de compatibilidade de API. Um `completed` legado é evidência de execução
bem-sucedida, não de aceite explícito; não inventar épicos, vínculos ou entregas aceitas na migração.

A primeira validação de ponta a ponta separa item, execução e conclusão por MCP. Depois, a hierarquia
usa os estados reais dos itens, e a sincronização externa usa as transições de aceite, sem publicar
saída da CLI como progresso de backlog. A política externa é parte do desenho, não uma escrita
implícita que poderá ser desativada depois.

## Alternativas consideradas

- Fazer de épico e feature variantes de uma tarefa executável. Isso reaproveita o objeto atual, mas
  estende a confusão entre planejamento e fila e torna tentativas e subtarefas parte do backlog.
- Inferir conclusão da resposta em linguagem natural ou do êxito do processo. Isso não distingue uma
  entrega de um pedido de informação e torna dependências e métricas imprevisíveis.
- Tornar o backlog externo sempre manual ou sempre sincronizado. O primeiro caso exclui automação
  desejada; o segundo dá efeitos remotos a decisões locais que o usuário pode não querer publicar.

## Consequências e critérios de aceite

A execução continua observável e reiniciável sem determinar sozinha o progresso de uma entrega. Em
contrapartida, estados de execução, item e sincronização precisam ser exibidos separadamente.

- Um agent pede informação, libera a vaga, retoma e declara pronto. Com revisão obrigatória, só o
  aceite desbloqueia a tarefa seguinte. Uma execução auxiliar notifica o pai sem esperar esse aceite.
- Uma chamada repetida de conclusão não cria dois aceites; se a CLI falha depois da declaração, a
  tarefa fica aberta. Uma chamada de outra execução ou de outro projeto é recusada.
- Retry mantém o mesmo item e preserva consumo e evidências. Mover a tarefa de feature não muda a
  atribuição histórica do gasto. Uma execução bem-sucedida e avulsa não vira entrega aceita.
- No modo manual, aceitar localmente não escreve no provedor. No modo automático, só a transição
  mapeada escreve; reprocessar a mesma operação não duplica efeito, conflito é visível e desligar a
  automação impede novas escritas.
