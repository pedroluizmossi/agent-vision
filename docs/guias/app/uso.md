---
id: uso
title_en: Usage
category: monitoring
order: 40
icon: ChartColumn
routes: ["/usage"]
---

# Uso

Abra **Uso** no cabeçalho (`#/usage`) para comparar custos, tokens, tempo e volume de tarefas.
Para investigar um pico, localize o dia no [gráfico](#gráfico-por-dia) e consulte a [tabela](#tabela).
Para analisar os dados fora do app, [baixe o CSV](#baixar-csv).

A seleção da lateral filtra os totais, o gráfico diário, a tabela, o calendário, o [contexto](#contexto) e os CSVs.
Em **Todos os projetos** também aparecem limites do plano, atividade por hora, tarefas mais caras,
ferramentas, planejamento, tentativas e manutenção do histórico. Esses dados e ações têm alcance global.

## Origem dos dados

O seletor de origem escolhe o que a tela conta: as tarefas do daemon, as sessões locais das CLIs ou ambas.
Com sessões, um botão reindexa as sessões locais na hora, sem esperar a varredura periódica. De
onde vem cada número, passo a passo: [diagrama de uso e custo](../../diagramas/uso-e-custo.html) (abra no
navegador a partir de um clone).

**Quem pediu** recorta a tela por quem abriu cada turno: você, agents, workflows, automações, plugins ou o agent-vision. **Não se sabe** reúne o uso
que não guardou essa informação. Com o filtro ligado, horas, ferramentas e as tarefas mais caras ficam escondidas, porque não
separam quem pediu, e o [contexto](#contexto) conta só os turnos daquela origem. A limpeza do histórico continua valendo para todas as origens.

## Números do período

Para os últimos 7, 30 ou 90 dias, a tela mostra custo, número de tarefas, taxa de falha (só com
tarefas), tokens e tempo de execução, cada um com a variação contra o período anterior de mesmo
tamanho.

- Cada tarefa conta uma vez em cada total ou grupo, mesmo com dois modelos ou turnos em dias diferentes. Por isso a soma dos
  grupos ou dos dias pode passar do total.
- O custo calculado pelo preço do modelo aparece com `~`, e a parte estimada embaixo.
- Consulte os **Limites do plano** também na
  [visão geral](visao-geral.md#limites-do-plano).

## Gráfico por dia

O gráfico tem **Agrupar por** e **Métrica** (custo, tarefas, tokens, horas ou equivalente em API) no
próprio cartão.

- Empilha por projeto, agent ou modelo (os cinco maiores; o resto vira "Outros").
- Mostra a linha da média e uma dica com a divisão de cada dia.
- Clicar na legenda esconde ou mostra uma série, e passar o mouse destaca a série no gráfico e na
  tabela.
- No agrupamento por modelo, uma tarefa enviada sem modelo conta pelo modelo que a CLI disse ter usado
  (`model_used` da tarefa; nas antigas, o do início da sessão), como as sessões locais. Sem modelo conhecido, o consumo aparece como
  "Modelo não informado"; a tarefa que não consumiu nada fica só no total.

## Tabela

A tabela ordena por qualquer coluna (tarefas, falhas, custo, média, tokens, horas, equivalente em API e
a fatia da métrica). Cada grupo leva à tela [Todas as tarefas](tarefas.md#todas-as-tarefas) filtrada (as
falhas, às que falharam). Se a coluna da ordem sai da tabela (**Sessões** não têm falhas), a ordem volta a ser pela fatia.

## Contexto

Com origem Tarefas ou Tudo, este bloco mostra as dez tarefas cujo contexto mais cresceu no período, com turnos, crescimento
somado, maior crescimento num turno, pico e compactações. O pico aparece como fatia do limite de compactação ou, sem ele, da
janela do modelo.

- O crescimento **não conta os turnos com compactação**: a queda que ela causa não é economia. A regra está em
  [Contexto por turno](../../conceitos/custos-e-limites.md#contexto-por-turno).
- Um traço no lugar do crescimento indica que não há um turno anterior com que comparar.
- `≥` marca um pico mínimo: o turno é antigo e foi refeito pelo log, que não guardou todas as medidas.
- A tarefa apagada continua na lista, sem título nem link.

Abra uma tarefa para ver o gráfico dos turnos, com o fim, o pico, o limite e as compactações. A linha se interrompe quando dois
turnos não se comparam, e a dica do ponto diz o motivo. Escolha um turno com um clique ou, com o foco no gráfico, com as setas,
**Page Up**, **Page Down**, **Home** e **End**. **Ver os turnos em tabela** traz os mesmos números em texto.

O contexto de uma conversa só também aparece [nela mesma](chat.md#composição-do-contexto), sem o recorte do período.

Embaixo do gráfico fica **o que ocupava o contexto** no fim do turno escolhido, por tipo; abra um grupo para ver os maiores itens.
Os valores são uma estimativa da CLI e podem não somar o fim do turno. O Codex não informa a composição. Nos outros agents, ela
falta nos turnos antigos e quando a CLI não respondeu a tempo.

## Embaixo

- O **calendário de atividade**: cobre sempre o último ano, com uma coluna por semana (segunda a
  domingo), meses e dias da semana, e a cor de cada dia pela métrica escolhida.
- O mapa de **Atividade por hora** (dia da semana × hora local).
- As **mais caras** do período: tarefas ou sessões, conforme a origem escolhida. Uma sessão entra pelo
  custo da sessão inteira, se a última atividade dela cair no período.
- **Ferramentas mais usadas**: por agent, as ferramentas que ele mais chamou no período e em quantas
  tarefas ou sessões, conforme a origem escolhida. Os nomes do Codex nas sessões são trocados pelos das
  tarefas: `exec` vira `shell` e `apply_patch` vira `file_change`. Este bloco conta as últimas N × 24 h
  a partir de agora (os outros usam o dia local).
- **Gasto por origem**: quanto cada tipo de pedido gastou no período, com os tokens e a fatia do total. Clique numa linha para filtrar a
  tela por ela e de novo para tirar o filtro.
- **Gasto por item planejado**: com origem Tarefas ou Tudo, o que cada épico, feature ou tarefa
  planejada custou no período ([Planejamento](planejamento.md#gasto-por-item)).

## Baixar CSV

**Baixar CSV** gera `agent-vision-uso-AAAA-MM-DD.csv` (`agent-vision-usage-…` com o app em inglês) do período escolhido:

- **Por dia**: dia × grupo atual, com tarefas, falhas, custo em dólares e horas.
- **Detalhado**: as linhas do daemon, com o projeto ao lado da pasta. A tarefa que usou dois modelos ou rodou em dois dias
  aparece em mais de uma linha: não some a coluna de tarefas. No fim, `api_equivalent_usd` (o equivalente em API) e
  `estimated_usd` (a parte do custo calculada pelo preço do modelo).

O separador segue o idioma (`;` e vírgula decimal em português, `,` e ponto em inglês) e pode ser
trocado no próprio menu.

O texto que começa por `=`, `+`, `-` ou `@` sai com um apóstrofo na frente, para a planilha não o ler como fórmula. Vale
também para o CSV da tabela de tarefas.

Período, agrupamento, métrica, quem pediu e separador ficam no navegador (`av.usage`).

## Histórico persistente

No fim da tela, com origem Tarefas, Sessões ou Tudo, o bloco do histórico persistente mostra:

- **Cobertura**: de quando a quando há medições de cada origem no período, e quantas ficaram sem
  preço (com os tokens delas), que ficam fora dos totais.
- **Entregas** (tarefas e Tudo): execuções concluídas, com o gasto e o equivalente em API delas;
  tarefas aceitas, gasto por tarefa aceita e o equivalente em API das aceitas; e o gasto das tentativas
  com falha, das canceladas e dos reenvios. Um aviso conta as tentativas que terminaram sem uso medido.
- **Tentativas** (tarefas e Tudo): ao abrir o bloco, a lista de cada execução no período, da mais nova
  para a mais antiga, com projeto, preset, resultado, início e duração; reenvios, subtarefas e medições
  parciais vêm marcados. O título aparece quando a tarefa ainda existe.

Para tarefas e sessões locais, **Exportar histórico de uso** baixa as observações persistentes do
período e, nas tarefas, o [contexto de cada turno](../../conceitos/custos-e-limites.md#contexto-por-turno). **Limpar histórico de uso** pede confirmação da origem e do período e apaga só as métricas,
sem apagar as tarefas ou as conversas.
O saldo de cada lançamento continua contando até completar 24 horas.

## Como o custo é calculado

O histórico no SQLite preserva o uso já coletado mesmo depois de apagar a tarefa ou o arquivo da CLI.
O valor estimado (`~`) é guardado com a tarifa usada. **Equivalente em API** não é dinheiro gasto, e
ausência de preço não é gasto zero. A regra de cálculo e a origem dos preços estão em
[Custos e limites](../../conceitos/custos-e-limites.md).
