# 0015. Histórico durável de uso de tarefas e sessões

- **Estado:** aceita, ainda não implementada
- **Data:** 2026-11-29

## Contexto

Hoje o daemon grava o custo acumulado e os tokens na própria tarefa. Apagar os arquivos da CLI não muda esse
registro, mas excluir a tarefa ou aplicar a limpeza automática o retira da série histórica. O índice de
sessões locais guarda tokens e o custo informado pela CLI, por sessão, hora e modelo. Apagar o arquivo não
remove de imediato o que já foi coletado, mas reconstruir o índice pode apagar a última cópia. As estimativas
para sessões são refeitas na consulta com os preços disponíveis naquele momento. Ver
[armazenamento](../../conceitos/armazenamento.md#índice-das-sessões-locais) e
[custos e limites](../../conceitos/custos-e-limites.md).

Para comparar custo, volume e resultados ao longo do tempo, a série não pode depender da retenção das
conversas, de nomes atuais, de tabelas descartáveis ou de uma cotação posterior. Também não pode somar duas
vezes uma execução vista tanto pelo runner como pelos arquivos da CLI.

## Decisão

**O daemon mantém no SQLite um histórico local de uso, separado do estado das tarefas, dos transcripts e do
índice reconstruível. O histórico é a fonte de verdade da análise retrospectiva de tarefas e sessões; registra
consumo, atribuição, base de preço e qualidade da medição, com retenção e exclusão próprias.**

### O que fica registrado

| Origem | Unidade de consumo | Data usada na série |
| --- | --- | --- |
| Tarefa do Agent Vision | Uma observação por tarefa e turno, com parcelas por modelo quando a origem permite separá-las. | Instante UTC em que o uso foi reportado; fechamento do turno quando só há total do turno. Não usar a criação da tarefa para consumo posterior. |
| Sessão local da CLI | Uma observação por CLI, sessão, hora UTC e modelo, com parcelas separadas quando a base de custo muda. | Hora do uso informada no log, não a hora da importação nem o último acesso à sessão. |
| Dados legados sem recorte fino | Um total por origem conhecida, sem repartir por turno, hora ou modelo sem evidência. | Período original quando conhecido. Uma data de referência pode identificar a linha, mas não vira uma data de consumo. |

A hora UTC é a chave de armazenamento. O fuso da consulta define o agrupamento de apresentação; não altera
as observações. Um turno medido apenas no fechamento não é rateado entre horas. Duração ativa e tempo de
parede são medidas distintas: não inferir tempo ativo de um par de timestamps, nem usar a soma de durações
paralelas como tempo decorrido do projeto.

Além do identificador estável da origem, guardar:

- Projeto identificado no momento da atribuição e seu rótulo histórico, quando conhecido. Renomear ou mover
  um projeto não reatribui o passado. Uma observação sem projeto não entra retroativamente em outro só porque
  o cadastro mudou. Atribuição reconstruída no legado é marcada como tal.
- Agent, provedor, modelo efetivo e plano quando conhecidos; tokens de entrada, saída, leitura e gravação de
  cache; início, fim e duração quando observados. Dado ausente é desconhecido, não zero.
- Nas tarefas, ID e rótulo do preset no envio, IDs de tarefa, retry anterior, pai e raiz de delegação. O
  resultado de cada tentativa fica em metadado próprio, inclusive para tentativas sem uso medido. Resultado
  não é repetido como um novo evento de consumo a cada mudança de estado.
- Nas sessões, IDs de sessão e parentesco observado, para somar o consumo de descendentes na raiz sem contá-las
  como sessões independentes. Sem modelo, provedor ou parentesco verificável, manter o campo desconhecido.

Identificadores de projeto, preset e tarefa são referências históricas, não chaves com exclusão em cascata.
Não guardar prompt, transcript, argumentos de ferramentas, credenciais, títulos livres de tarefas ou sessões,
nem caminhos de arquivos de log no histórico de uso.

### O que os valores monetários significam

Aplicar a regra única de [custos e limites](../../conceitos/custos-e-limites.md#a-regra-de-custo) quando a
observação é registrada. Guardar separadamente **gasto informado**, **gasto estimado** e **equivalente em API**.
Uma assinatura não vira cobrança por token; o equivalente não inclui a mensalidade. `0` informado é dado;
preço desconhecido mantém o consumo sem valor monetário. Totais monetários parciais não são apresentados como
completos: a consulta indica qual parcela de uso está sem preço.

Guardar a origem do valor (relato da CLI ou cálculo), a classificação de cobrança observada e, quando houver
cálculo, a tarifa ou referência imutável que permite explicá-lo. Atualizar catálogo ou detectar outro plano
hoje não recalcula o passado. Uma correção explícita de evidência pode substituir a observação na mesma chave;
a correção não é uma segunda cobrança. No legado, preservar a classificação já gravada. Quando ela só existe
no agregado, não inventar a divisão; uma estimativa feita na migração usa a tarifa daquele momento e é
identificada como tal, não como o preço vigente no dia do consumo.

### Escrita, reindexação e deduplicação

- **Tarefas:** o runner persiste a medição com o ID do turno, junto com a atualização durável correspondente.
  Falhar ou cancelar não descarta o consumo observado; uma interrupção sem medição final pode deixar uma
  observação parcial, não um turno gratuito. Repetir a persistência do mesmo turno não aumenta seu custo.
- **Sessões:** a unidade persistida é o total do intervalo, não um incremento reaplicável. Na leitura
  incremental, avançar o checkpoint de ingestão na mesma transação da alteração do total. Numa releitura
  completa, substituir somente intervalos comprovadamente reconstituídos. Log ausente, truncado, movido ou
  parcialmente legível não autoriza substituir o passado por zero ou por um subtotal menor. Marcadores de
  ingestão que garantem essa propriedade sobrevivem ao reset do índice de sessões.
- **Sobreposição:** atribuição confirmada ao runner tem precedência. Se a associação chegar depois da
  indexação, retirar os intervalos sobrepostos da origem local e manter o uso da tarefa, em vez de somá-los.
  Usar identidade e evidência de escopo, não coincidência de horário ou caminho. Se não for possível separar
  trechos de uma sessão compartilhada, sinalizar a cobertura parcial; não contabilizar o mesmo consumo nas
  duas origens. Preservar a associação após a exclusão da tarefa, para que os arquivos da CLI não voltem a
  importá-la como uso local.

### Retenção, exclusão e acesso

Por padrão, manter métricas locais até pedido explícito, independentemente de `AV_PRUNE_DAYS`, exclusão de
projetos e tarefas, limpeza dos arquivos da CLI ou reconstrução do índice. **Limpar histórico de uso** é uma
operação separada, só do token mestre, com confirmação do período e do escopo. Ela apaga métricas e metadados
associados, não conversas ou tarefas. O histórico analítico não é preenchido de novo com as mesmas observações,
mesmo após reiniciar, retomar a sessão ou forçar uma releitura. Uso novo depois do corte continua entrando,
inclusive na mesma sessão ou no mesmo balde horário. Reter só o marcador mínimo de corte/ingestão necessário;
se uma origem não permite separar com segurança uso novo de uso apagado, não reimportar o trecho ambíguo.

O histórico permanece na máquina do daemon. Nenhum envio de telemetria, serviço de analytics ou acesso a
arquivos de outro projeto é introduzido. As sessões continuam somente leitura
([0008](0008-sessoes-locais-somente-leitura.md)). Exportação é solicitada pelo usuário e segue os mesmos
filtros e a mesma autorização da consulta; não expõe checkpoints nem metadados internos.

### Migração e leitura

1. **Preservar primeiro.** Copiar os totais existentes das tarefas e o uso indexado das sessões antes de
   qualquer migração que limpe o índice. Manter uma marca de progresso; a migração pode ser retomada e repetida
   sem duplicar. Para tarefas existentes, marcar o último turno coberto pelo total inicial e só somar turnos
   posteriores. Se for possível preencher algum período com dados mais finos depois, substituir a parcela
   correspondente de forma comprovável; caso contrário, não somar as duas representações.
2. **Trocar a fonte de leitura.** Fazer a aba **Uso**, `av usage` e o CSV consultarem a mesma agregação do
   daemon. Permitir recorte por período, origem, projeto, agent e modelo; nas tarefas, também por preset e
   resultado. Para origens excluídas, mostrar métricas sem link para conteúdo inexistente. Informar cobertura
   por origem e período: intervalo sem coleta conhecida, zero atividade confirmada e atividade sem preço são
   situações diferentes. Arquivos apagados antes da indexação e totais já perdidos não são recuperáveis.
3. **Adicionar análises sobre a mesma fonte.** Separar custo por tentativa de custo por entrega. Para a
   métrica **custo por tarefa concluída**, agrupar as tentativas pela cadeia `retry_of`, contar uma conclusão
   por tarefa lógica e incluir o custo das tentativas anteriores dessa cadeia; atribuir a métrica ao período
   da conclusão, não confundi-la com o fluxo diário de gasto. Mostrar gasto com falhas, cancelamentos e
   retries em recortes que podem se sobrepor; não somá-los como categorias exclusivas. Se incorporar
   subtarefas no custo de uma entrega, somá-las uma única vez na raiz, sem contá-las no denominador.

A mudança não redefine tetos de consumo, preços do catálogo nem o [Diário](0014-diario-falas-gravadas-e-resumos-sob-demanda.md).
A origem `journal` permanece na fonte atual e conserva seu significado. Não há data warehouse, telemetria de
produto nem mudança nas credenciais das CLIs.

Ver também [0016 — Itens de trabalho, execuções e conclusão explícita](0016-planejamento-e-execucao-de-tarefas.md)
para a distinção entre tentativa de execução e entrega aceita.

## Alternativas consideradas

- **Tornar o índice atual permanente.** Poupa uma tabela, mas acopla retenção a versões de extrator, offsets,
  metadados de navegação e relatórios de comunicação. Reconstruir um índice não deve apagar consumo.
- **Guardar apenas totais por tarefa ou sessão.** Preserva o valor final, mas não responde quando ocorreu o
  gasto nem atribui sessões longas a vários dias ou modelos.
- **Guardar logs brutos ou mandar eventos para um serviço externo.** Facilita reprocessar dados que existem,
  mas aumenta retenção de conteúdo privado e adiciona infraestrutura desnecessária para a consulta local.

## Consequências

O custo histórico passa a ser consultável depois que a origem some, com atribuição e preço explicáveis.
Em troca, o SQLite retém dados além da vida dos objetos operacionais; reconstrução, migração e exclusão
precisam respeitar as chaves e os cortes. Usar consultas agregadas e paginadas sobre esta fonte antes de
introduzir tabelas de resumo; resumos futuros são descartáveis, o histórico não.

### Critérios de aceite

- Rodar a migração e a reindexação duas vezes, inclusive depois de uma interrupção entre lotes, não altera
  contagem, tokens nem custo. Testar script de reindexação do índice atual com arquivos de origem ausentes.
- Remover o transcript, excluir a tarefa e executar a limpeza automática preservam o uso já gravado. Truncar
  ou mover um log não destrói observações anteriores nem duplica a parte relida. Uma associação tardia entre
  tarefa e sessão não duplica consumo e continua válida após apagar a tarefa.
- Limpar um período com logs ainda presentes e reiniciar não traz os registros de volta. Retomar uma sessão
  no mesmo intervalo horário registra só o uso posterior ao corte.
- Mudar preço, preset ou nome de projeto não altera os valores e rótulos históricos; custo informado zero,
  custo estimado, equivalente e preço ausente continuam distinguíveis, inclusive no CSV.
- Uma sessão com uso em dias diferentes aparece nas janelas certas. Uma tarefa que falha, é reenviada e
  termina com sucesso contabiliza todos os custos observados e só uma entrega; agenda, cancelamento e falta
  de medição não viram automaticamente custo zero.
