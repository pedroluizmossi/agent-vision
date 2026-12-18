# Custos e limites

Como o agent-vision calcula o custo de cada tarefa e de cada sessão local, de onde vêm os preços, como
funciona a estimativa antes de delegar, e os limites que seguram o gasto e a quantidade de agents
rodando: teto da tarefa, teto diário, teto da árvore, vagas por projeto e os limites dos planos por
assinatura. As variáveis citadas estão em [Ambiente](../referencia/ambiente.md).

## De onde vem o custo

> Do arquivo da sessão até a tela Uso, com links para o código: [diagrama de uso e custo](../diagramas/uso-e-custo.html)
> (abra no navegador a partir de um clone).

Cada CLI informa uma coisa diferente:

| CLI | Tokens | Custo |
| --- | ------ | ----- |
| Claude Code | no `result` de cada turno (entrada, cache lido, cache gravado, saída) | informado no `result`, só o do turno e com os subagentes (`model_usage_since_last_result`); sem ele, a diferença do `total_cost_usd`, que acumula na sessão |
| Oh My Pi | no fim de cada mensagem | informado por mensagem, sempre a **preço de lista** (ele calcula mesmo com login por assinatura) |
| Codex | no `turn.completed` (entrada, entrada em cache, saída) | não informa: o daemon estima pelos tokens e pelo preço do modelo |

## A regra de custo

Há uma regra só, uma função pura em `crates/core/src/cost.rs` (`usage_cost`), usada pelas tarefas e
pelas sessões locais. Ela decide:

1. **O custo que a CLI informa vale** quando existe.
2. Sem ele, o custo é **estimado** pelos tokens com o preço do modelo e marcado como estimado (aparece
   como `~US$`). Sem preço conhecido, ou sem modelo, não há custo.
3. **Num plano por assinatura** não há gasto por token: o valor vira **Equivalente em API** (quanto
   custaria pela API), que não conta como gasto. O custo do Oh My Pi, por ser preço de lista, também
   vira equivalente em API.

O plano por assinatura é reconhecido assim: no Codex, a sessão grava o plano (`plus`, `pro`); no Claude
Code, basta o daemon ter recebido limites de plano dessa CLI ([abaixo](#limites-do-plano)).

### O cálculo pelos tokens

O preço de um modelo é dado em dólares por milhão de tokens, com valores separados para entrada,
saída, entrada lida do cache e entrada gravada no cache (sem os dois últimos, vale o da entrada):

```text
custo = ( entrada_nova × entrada
        + cache_lido   × cache
        + cache_gravado × cache_gravado
        + saída        × saída ) / 1.000.000
```

A "entrada" que as CLIs informam inclui o cache; o daemon separa o que foi lido e gravado no cache e
cobra o resto como entrada nova.

### De onde vem o preço

`Manager::model_price` procura, nesta ordem:

1. a chave `model_prices` da tabela `settings` (preços por modelo definidos à mão; hoje não há tela nem
   rota para editá-la);
2. o catálogo de modelos do Oh My Pi, se ele estiver instalado (provedores `openai-codex` e `openai`
   para o Codex, `anthropic` para o Claude Code);
3. as tabelas embutidas em `crates/core/src/catalog.rs`: `OPENAI_PRICES` para o Codex, com os preços
   Standard da página de preços da OpenAI (entrada, entrada em cache e saída), e `ANTHROPIC_PRICES` para
   o Claude Code, com os da página de preços da Anthropic (entrada, leitura e gravação de cache por 5
   minutos e saída; o id com data e o sufixo `[1m]` usam o preço do modelo). Quem mexe no código
   atualiza essas tabelas junto com as páginas.
4. o cache local de benchmarks do Artificial Analysis, se você configurou a chave em **Configurações →
   Integrações** e pediu a atualização. Fica por último porque quase nunca informa o preço da gravação
   de cache; serve para modelos que as tabelas embutidas ainda não conhecem. O casamento entre o id da
   CLI e o modelo do Artificial Analysis é estrito: versão diferente não casa, e `-max` e `-preview`
   contam como modelos distintos.

O `omp models` só lista os provedores em que há login. Se o login da Anthropic no Oh My Pi expirar, o
preço do Claude Code passa a vir da tabela embutida.

O Oh My Pi não precisa de preço: ele grava o custo.

Um modelo sem preço em nenhuma das quatro fontes fica fora do custo e do equivalente em API. Nas sessões
locais, esses tokens voltam em `unpriced_tokens` (`GET /api/stats/usage`) e a tela **Uso** avisa quantos
são e de quais modelos.

### Gravado no fim do turno

Nas tarefas, o custo é calculado no fim de cada turno (`Runner::finish_turn`) e **fica gravado** na
tarefa:

- `cost_usd`: o gasto, somando os turnos; `cost_estimated` diz se parte dele veio da estimativa;
- `api_equivalent_usd`: o equivalente em API dos turnos por assinatura;
- `usage_by_model`: tokens, custo informado e número de turnos por modelo.

O modelo do turno é o que a CLI disse ter usado; no Codex, o escolhido no envio ou, no padrão, o da
sessão. Como o valor fica gravado, mudar o preço de um modelo depois não muda o custo de tarefas
antigas, e os tetos, a tela **Uso** e as tarefas mais caras somam o valor gravado.

O histórico de uso guarda o custo das **sessões locais** e a base de preço quando é medido;
atualizar o catálogo não recalcula o histórico ([ADR 0015](../contribuir/decisoes/0015-historico-duravel-de-uso.md)).
Os subagentes também são indexados: os do Claude Code (`<sessão>/subagents/agent-*.jsonl`), os
do Codex (rollouts com `thread_source: "subagent"`) e os do Oh My Pi (ferramenta `task` e workers do
`vibe_spawn`, em `<sessão>/<nome>.jsonl`). O uso deles soma na sessão que os criou, sem contar como
outra sessão nem aparecer na lista de sessões; os de tarefas do av ficam de fora, como a tarefa.

### Consumo

Para os tetos, o que conta é o **consumo**: gasto mais equivalente em API (`Task::consumed_usd`). Assim
um teto continua limitando quem usa plano por assinatura.

## Estimativa antes de delegar

O **Delegar tarefa** mostra, abaixo do formulário, o custo e a duração típicos das tarefas parecidas
(`GET /api/stats/estimate`, `crates/core/src/estimate.rs`):

- entram as tarefas concluídas ou com falha dos últimos 90 dias, no máximo as 200 mais recentes, no
  projeto escolhido;
- o critério vai do mais específico ao mais amplo: mesmo preset, depois mesmo agent e modelo, depois
  mesmo agent; fica com o primeiro que tiver pelo menos 3 tarefas;
- mostra a mediana (p50) e o p90 do custo gravado (`cost_usd`) e da duração, e a taxa de sucesso;
- com menos de 3 tarefas, o app não mostra nada.

## Projeção do uso

A tela **Uso** mostra quanto o período deve fechar (`GET /api/stats/usage/forecast`,
`crates/core/src/forecast.rs`), a partir do [histórico de uso](armazenamento.md) das tarefas e das sessões:

- o período é o **mês corrente** ou os **próximos 30 dias** (**Configurações → Uso e custos → Projeção do uso**);
- a métrica segue o [custo mostrado](#custo-mostrado-no-app): gasto, ou gasto mais equivalente em API;
- a série vai do primeiro dia com uso nos últimos 90 dias até ontem: hoje, incompleto, fica fora do ajuste
  e conta no mínimo o que já foi gasto;
- com menos de 7 dias de histórico não há projeção; até 33 dias, vale a média do mesmo dia da semana nas
  últimas semanas; a partir de 34 (21 de treino mais 7 janelas de avaliação de uma semana), o Holt-Winters amortecido
  (sobre `ln(1 + valor)`, com ciclo semanal) substitui a média só se errar pelo menos 10% menos que ela;
- a comparação é fora da amostra e no horizonte da projeção: de cada dia dos últimos 28, os dois métodos
  usam só o passado (o Holt-Winters escolhe os parâmetros de novo) e preveem os próximos dias, até 7; conta
  o erro da soma desses dias, que é o que a tela mostra. O erro médio por dia mostrado no detalhe é esse;
- a faixa provável (p10–p90) sai de 1000 cenários simulados com erros fora da amostra (os de um passo da
  comparação, no Holt-Winters), com semente fixa; com **Orçamento do período**, a tela mostra a fração dos
  cenários que passam dele;
- tokens sem preço deixam o valor subestimado, e a tela avisa.

É uma projeção do ritmo passado, não um teto: nada é recusado por ela.

## Tetos de gasto

| Teto | Onde se define | Vale para | O que faz |
| ---- | -------------- | --------- | --------- |
| Da tarefa | **Teto de custo (US$)** do preset | cada tarefa do preset, somando os turnos | O Claude Code (`--max-budget-usd`) e o Oh My Pi (`--max-cost`) recebem o que ainda resta; o Codex não tem opção equivalente. Atingido o teto, a tarefa não aceita mensagens novas. |
| Diário global | `AV_MAX_DAILY_COST` | envios do usuário | Recusa novos envios quando as tarefas criadas nas últimas 24 h, mais o [diário](../guias/app/diario.md#gasto-do-diário), já consumiram o valor. |
| Diário do projeto | **Teto de gasto diário (US$)** do projeto | envios do usuário dentro da pasta do projeto | O mesmo, contando só as tarefas do projeto (o mais específico que contém a pasta) e o diário dele. |
| Da árvore | `AV_MAX_TREE_COST` | turnos da árvore | O daemon soma o consumo conhecido da raiz e das subtarefas, inclusive tentativas anteriores, antes de abrir a CLI. Retém entregas quando o teto se esgota. |

### Teto da árvore

Com teto da árvore, a abertura de cada turno reserva uma parcela estimada do teto dividindo-o pelo número de vagas de subtarefas mais duas (raiz e coordenação). A reserva nunca ultrapassa o saldo nem o limite da tarefa. O daemon libera a reserva ao gravar o fim do turno. Um custo sem medição é desconhecido e não entra na soma. Turnos simultâneos podem ultrapassar a estimativa e CLIs sem limite rígido podem exceder o saldo durante a execução.

### Teto diário

O teto diário olha uma janela móvel de 24 horas (não o dia do calendário), pela data de criação das
tarefas, e soma o consumo delas mais o gasto do diário no mesmo período (falas, resumos e panoramas,
sem contar os trechos, que já estão no resumo). O diário não é recusado pelo teto: o resumo só roda por
pedido, depois da estimativa. É conferido no envio, só para tarefas do usuário (sem pai): subtarefas
seguem o teto da árvore. A mensagem de recusa diz o teto e quanto já foi consumido. O valor global
aparece em **Sistema** e numa barra na tela **Uso**; o do projeto vai junto na exportação de
configuração.

## Limites de execução

| Limite | Variável | Padrão | O que faz |
| ------ | -------- | ------ | --------- |
| Tarefas rodando por projeto | `AV_MAX_RUNNING` | sem limite | Tarefas do usuário rodando ao mesmo tempo em cada projeto (ou pasta fora de projetos); as outras esperam na fila por ordem de envio. Subtarefas não entram na fila. Ver [Ciclo da tarefa](ciclo-da-tarefa.md#esperas-antes-de-abrir-a-cli). |
| Tempo máximo | **Tempo máximo** da tarefa | sem limite | Cada turno, entre 1 segundo e 24 horas; passado, a CLI é encerrada e a tarefa falha. |

Os limites da delegação (níveis de subtarefa, `AV_MAX_DEPTH`, e subtarefas na fila ou rodando,
`AV_MAX_SUBTASKS`) estão em [Orquestração](../guias/orquestracao.md#limites-por-árvore) e aparecem na
aba **Sistema**.

## Limites do plano

Quem usa Claude Code ou Codex por assinatura tem janelas de uso (5 horas, semanal). O daemon guarda o
último estado de cada agent e conta (chave `usage_limits` em `settings`), avisa os clientes pelo
WebSocket (`limits_updated`) e expõe em `GET /api/limits`. Cada janela tem o uso em porcentagem (quando
a CLI informa), a hora do reset e um estado: liberado, perto do limite ou atingido.

As leituras vêm de três lugares (`crates/core/src/manager/limits.rs`):

- **Claude Code, no stream:** a CLI manda `rate_limit_event` durante a tarefa. O evento não entra no log
  da tarefa; vira o estado de limites da conta.
- **Claude Code, pelo statusline:** o comando de statusline do Claude Code recebe os limites a cada
  atualização, em qualquer conta, e pode gravá-los em `<AV_LIMITS_DIR>/claude_code/<conta>.json`. O
  daemon lê esses arquivos a cada passada do indexador de sessões. Assim uma conta usada só no terminal
  também tem limites, sem rede e sem token. Ver [Statusline](../guias/statusline.md).
- **Codex:** não manda limites no stream. No fim de cada turno o daemon lê o fim da sessão da tarefa,
  que traz limites, plano e modelo. O indexador também lê limites nas sessões locais.

Uma leitura só substitui a guardada se for mais nova, e troca só as janelas que traz. Os limites
aparecem na tela **Uso** (**Limites do plano**) e num aviso do **Delegar tarefa**, que olha a conta
principal do agent.

## Onde ver

- **Uso** (`#/usage`, `av usage`): custo, tarefas, tokens, horas e equivalente em API por dia, projeto,
  agent e modelo, com a parte estimada separada. Ver os [guias do app](../guias/app/README.md).

### Custo mostrado no app

Em **Configurações → Uso e custos → Custo mostrado** (`costDisplay`), o app escolhe o que entra em todo valor de
custo que mostra: tarefas, sessões, quadro, árvore, mural ao vivo, comparação, uso, saúde do projeto,
visão geral, gasto de hoje, resumos, estimativa, presets e o aviso de custo das notificações.

- **Gasto + equivalente em API** (padrão): soma o gasto e o equivalente em API das assinaturas, o mesmo
  consumo que conta nos tetos. O valor vem com `~` quando tem equivalente em API ou parte estimada, e as
  telas de detalhe mostram as duas partes.
- **Só o gasto real**: só `cost_usd`; o equivalente em API aparece à parte.

A regra fica em `app/src/lib/cost.ts`. O daemon devolve as duas partes separadas (`cost_usd` e
`api_equivalent_usd` nas tarefas, sessões, linhas de uso e presets; `cost_p50/p90` e `consumed_p50/p90` na
estimativa), e os tetos do daemon sempre usam o consumo, qualquer que seja a escolha.
- Tela da tarefa e `av tree`: custo da tarefa e da árvore.
- **Configurações → Notificações**: aviso quando o custo de uma tarefa passa de um valor
  ([Configurações do app](../referencia/configuracoes-do-app.md)).
