---
id: armazenamento
title_en: Storage
category: concepts
order: 30
icon: Database
keywords: ["SQLite", "banco de dados"]
---

# Armazenamento

Procure tarefas e histórico no [banco SQLite do daemon](#o-banco-do-daemon).
O [armazenamento local do app](#o-que-o-app-guarda) conserva preferências da interface.
Para localizar arquivos auxiliares, veja [Fora do banco](#fora-do-banco).
O código do banco está em `crates/core/src/store.rs` e nos módulos de `store/`.

O hospedeiro de plugins mantém a fila e o histórico de tentativas em `settings`, chave `plugin-queue:<id>`. A geração identifica a política que autorizou os dados. A fila deixa de valer quando a geração muda. Veja [entrega e recuperação](../referencia/extensoes.md#entrega-e-recuperação).

## O banco do daemon

O daemon guarda tudo num arquivo SQLite (via `rusqlite`, com o SQLite embutido no build):

- caminho padrão: `dirs::data_dir()/agent-vision/agent-vision.db`, ou seja,
  `~/.local/share/agent-vision/agent-vision.db` no Linux e `%APPDATA%\agent-vision\agent-vision.db` no Windows;
- `AV_DB` troca o caminho ([Ambiente](../referencia/ambiente.md));
- a aba **Sistema** mostra o caminho em uso e o tamanho do banco.

A CLI e o app não têm banco próprio: tudo o que eles mostram vem da API do daemon.

### Conexões

O banco roda em modo WAL (`journal_mode = WAL`, `synchronous = NORMAL`). O `Store` abre:

- **uma conexão que grava** (`conn()`), com cache de páginas de até cerca de 16 MiB sob demanda;
- **quatro conexões só de leitura** (`read()`), que atendem as consultas em paralelo com a gravação.
  Sem elas, uma busca ou um relatório longo seguraria a gravação dos eventos das tarefas rodando.

Cada conexão espera até 5 s por um lock antes de desistir. O banco em memória dos testes
(`Store::in_memory()`) usa só a conexão de escrita.

O SQLite é síncrono e o daemon é assíncrono, então o banco não pode segurar as threads do runtime:

- as rotas que consultam o banco chamam o `Manager` por `spawn_blocking`;
- o `Runner` de cada tarefa grava eventos e andamento por `off_runtime` (`block_in_place`: a thread
  entrega as outras tasks antes de bloquear);
- quem encontra a conexão ocupada espera por ela também fora do runtime, em qualquer chamada.

### Um daemon por banco

O `Store::open` pega uma trava exclusiva no arquivo `<banco>.lock`, ao lado do banco, e a segura enquanto
o daemon vive. Um segundo daemon no mesmo banco (por exemplo com outro `AV_ADDR`) falha ao subir com "o
banco já está em uso", sem ler nem migrar nada. O `serve` também só abre o banco depois de conseguir a
porta: um daemon que não vai atender não marca como interrompidas as tarefas do que está rodando.

### Cópia antes de trocar de versão

As mudanças de esquema são aplicadas quando o banco abre e não têm volta. Por isso, quando a versão do agent-vision é diferente da
última que abriu o banco, para cima ou para baixo, o daemon o copia antes de mexer nele:

- a cópia fica em `<banco>.copies/<versão anterior>_<data em UTC>.db`, por exemplo
  `agent-vision.db.copies/0.34.2_20261228T170501123Z.db`. Num banco que nenhuma versão com esta marca abriu, o nome começa
  por `unknown`;
- ela inclui o que ainda estava no WAL, tem o mesmo modo do banco e fica numa pasta que só o dono abre (`0700`);
- ficam as três mais novas. O daemon só apaga arquivos com esse formato de nome, e só nessa pasta;
- **se a cópia falhar** (disco cheio, pasta sem permissão), o daemon não sobe e o banco fica como estava. O erro diz a pasta e o
  motivo, e no Linux o app mostra uma notificação. Para seguir sem a cópia, suba uma vez com `AV_DB_BACKUP=0`;
- uma cópia interrompida no meio (daemon encerrado, queda de energia) é apagada na próxima;
- um daemon que falha ao migrar e é religado várias vezes não repete a cópia: a primeira é a boa.

Para voltar a uma cópia, veja [Restaurar o banco](../contribuir/release.md#restaurar-o-banco). O motivo está na
[ADR 0077](../contribuir/decisoes/0077-copia-do-banco-ao-trocar-de-versao.md).

### O objeto inteiro em JSON

As tabelas principais guardam o objeto inteiro, serializado em JSON, numa coluna `data`. As outras
colunas existem só para chave, índice e ordenação. Os filtros usam `json_extract(data, '$.campo')`, com
índices sobre as mesmas expressões. Um campo novo num tipo do domínio não precisa de migração: basta o
`#[serde(default)]`. Ver o [ADR 0002](../contribuir/decisoes/0002-sqlite-com-json-na-coluna-data.md).

### Tabelas

| Tabela | Colunas | O que guarda |
| ------ | ------- | ------------ |
| `tasks` | `id`, `status`, `created_at`, `data` | As tarefas (`Task` em JSON), com a fila de mensagens e as perguntas do agent (`questions`, as 30 últimas). Lista paginada por cursor (`before` = id da última tarefa da página). |
| `events` | `task_id`, `seq`, `data` | O log de eventos de cada tarefa (`TaskEvent` em JSON), **só de inserção**, menos quando a [retenção do detalhe](#espaço-em-disco) encurta um evento antigo. A rota aceita leitura incremental (`events?after=<seq>`), que o app usa no `resync`. O índice `events_tool_calls` só tem as chamadas de ferramenta, para somar o uso delas sem ler o log. |
| `history_shortened` | `task_id`, `seq` | Até que evento a [retenção do detalhe](#espaço-em-disco) já passou em cada tarefa. |
| `workspaces` | `id`, `data` | Configurações compartilhadas e revisão do espaço. |
| `workspace_projects` | `workspace_id`, `project_id` | Vínculos e indicação da única origem de padrões por projeto. |
| `projects` | `id`, `path` (único), `data` | As pastas que você cadastrou como projetos. |
| `presets` | `id`, `name` (único, sem diferenciar maiúsculas), `data` | Os presets de agent. |
| `services` | `id`, `project_id`, `name`, `data` | As configurações da janela Serviços, com nome único por projeto. Remover o projeto apaga os serviços dele. O estado de execução fica só na memória do daemon. |
| `settings` | `key`, `data` | Configurações do daemon em JSON, uma por chave (ver abaixo). |
| `api_tokens` | `id`, `name`, `hash` (único), `scopes`, `created_at`, `last_used_at` | Os tokens com escopo da API, para sistemas externos. Só o SHA-256 do valor (`hash`), nunca o valor; `scopes` é uma lista JSON; `last_used_at` é gravado no máximo uma vez por minuto por token. Ver [Segurança](seguranca.md#token-da-api). |
| `session_files`, `session_usage`, `session_tools` | | O índice das sessões locais das CLIs ([abaixo](#índice-das-sessões-locais)). |
| `comms_events` | `agent`, `session`, `seq`, `kind`, `key`, `aux`, `at`, `data` | O que cada sessão local viu da comunicação entre agents. Da sessão de uma tarefa, só as mensagens trocadas com outras sessões do Claude Code: o resto está no log dela. |
| `task_changes` | `seq`, `task_id`, `kind`, `from_status`, `to_status`, `at` | O feed durável de mudanças das tarefas ([abaixo](#feed-de-mudanças)). |
| `task_deliveries` | `id`, `parent`, `child`, `child_turn`, `state`, `reason`, `reason_code`, `sent_turn`, `cancelled_by_user`, `created_at`, `updated_at`; único por (`parent`, `child`, `child_turn`) | As [entregas de subtarefas](ciclo-da-tarefa.md#entregas-de-subtarefas). Apagar a tarefa que invocou apaga as dela; apagar a subtarefa deixa a entrega aberta pronta, com o motivo. `reason_code` é o que decide; `reason` é só o texto, e linhas antigas sem código o ganham na abertura. |
| `task_reads` | `reader`, `child`, `turn` | O fim (turno) de cada tarefa que `wait`, `result` ou uma entrega já mostrou a quem a delegou: o id da tarefa ou `terminal:<sessão>`. |
| `task_notes` | `id`, `parent`, `child`, `text`, `urgent`, `created_at`, `read_at`, `sending`, `severity`, `woke`, `sibling` | Os [avisos e achados](../guias/orquestracao.md#avisos-e-achados-no-meio-do-trabalho) de subtarefas para quem as delegou. `read_at` marca o que foi mostrado no `wait`, no meio do turno ou num turno de entrega; `sending`, o que saiu e a CLI ainda não confirmou. `severity` só existe num achado, e `woke` guarda o turno que ele abriu num pai parado. Com `sibling`, `parent` é a irmã que recebe; o que ela não leu passa a quem delegou as duas. Apagar a tarefa apaga os avisos que ela mandou e recebeu. |
| `task_watches` | `id`, `waiter`, `target`, `title`, `state`, `outcome`, `deadline`, `reason`, `sent_turn`, `woken`, `created_at`, `updated_at`, `service`, `pull` | O que cada conversa [espera de fora](../guias/orquestracao.md#esperar-algo-que-não-foi-delegado). `state`: `waiting`, `ready`, `sending`, `held`, `delivered` ou `cancelled`. `woken` numera as mensagens de aviso desde a última mensagem do usuário (0: antes dela). Apagar a conversa apaga as esperas dela; apagar o alvo as deixa prontas, com `outcome` `deleted`. Com `service`, o alvo é a execução de um serviço ([aviso de queda](../guias/servicos.md#aviso-de-queda)). Com `pull`, são os checks do pull request nesse endereço. |
| `agent_processes` | `pid`, `birth`, `task` | As CLIs que o daemon abriu para trabalhar nas tarefas, com a hora em que cada processo nasceu. Depois de uma queda no Linux, a [subida seguinte](ciclo-da-tarefa.md#interrompidas-na-subida-do-daemon) encerra as que ainda rodam e esvazia a tabela. |
| `assistant_actions` | `id`, `task_id`, `tool`, `summary`, `arguments`, `state`, `reason`, `result`, `decided_by`, `created_at`, `decided_at`, `expires_at` | As mudanças que o [assistente](../guias/app/assistente.md) pediu em cada conversa: o que esperou o clique e o que executou direto. Guarda também a proposta de plano de uma [orquestração direta](../guias/app/assistente.md#orquestração-direta) e o que um [bot](../guias/app/bots.md#pedidos-de-aprovação) pediu. É o que o app mostra na conversa e o que o teto por hora conta. Some com a conversa. |
| `search` | | O índice de busca de texto ([abaixo](#busca-fts5)). |
| `vault_names` | `name`, `created_at` | Nomes cadastrados no [cofre](../guias/conexoes.md#cofre). O valor fica no chaveiro do sistema. |
| `vault_events` | `id`, `name`, `action`, `at` | Últimas 100 mudanças por nome, sem valores. O histórico sobrevive à exclusão. |
| `machines` | `id`, `token_hash` (único), `data` | As [máquinas](../guias/outras-maquinas.md) que entraram neste central: nome, sistema, versão, geração e o último contato. Do token, só o SHA-256. A identidade deste daemon, o certificado (sem a chave) e o central a que ele liga ficam em `settings` (`machine_identity`, `machines_certificate`, `machine_central`). |
| `machine_invites` | `hash`, `expires_at` | Os convites abertos, só o SHA-256 do código. Usar um apaga a linha. |
| `machine_catalogs` | `machine_id`, `data`, `fetched_at` | O último catálogo que cada máquina mandou: projetos liberados, CLIs, contas, modelos e presets. Sai com a máquina. |
| `workflow_remote_tasks` | `id`, `run`, `step`, `spec` | De que passo de [workflow](../referencia/workflows.md#passo-em-outra-máquina) é cada tarefa pedida a outra máquina, também as de tentativas que já passaram. `spec` guarda o pedido pronto até o código chegar lá. |
| `remote_tasks` | `pos`, `id` (único), `machine_id`, `entry`, `generation`, `machine_name`, `project_name`, `spec`, `delivery`, `error`, `remote_id`, `task`, `rev`, `epoch`, `accept_no`, `last_seq`, `known_seq`, `quiet`, `bytes`, `trimmed`, `withheld`, `created_at`, `confirmed_at` | As [tarefas mandadas a outras máquinas](../guias/outras-maquinas.md#mandar-uma-tarefa): o pedido, em que pé está a entrega e a cópia do estado, com o id daqui. `entry` é o convite que a máquina usou, e com `generation` diz se ela ainda é a mesma. Ficam fora de `tasks`, então filas, limites e custos não as contam. |
| `remote_events` | `task_id`, `seq`, `data` | A cópia da conversa delas. Sem limite, a não ser com `AV_REMOTE_CACHE_MB`; sai com a tarefa. |
| `remote_actions` | `pos`, `id` (único), `task_id`, `state`, `entry`, `generation`, `digest`, `data`, `error`, `created_at` | Mensagens, respostas, cancelamentos e exclusões à espera da máquina. `state`: `waiting`, `sent`, `failed` ou `done`; na feita só o resumo fica, para o mesmo pedido não ir duas vezes. |
| `remote_sync` | `machine_id`, `entry`, `generation`, `cursor`, `epoch`, `accepts`, `floor`, `confirmed_at` | Até onde o central leu o feed de tarefas de cada máquina. O cursor é gravado na mesma transação da cópia. |
| `machine_grants` | `project_id`, `central`, `data` | `central`, aqui e nas duas tabelas abaixo, é um resumo do id e da impressão do certificado do central. Na máquina, o que cada projeto [libera para o central](../guias/outras-maquinas.md#liberar-um-projeto-na-máquina). Sair dele, ou entrar em outro, apaga as linhas. |
| `remote_inbox` | `central`, `client_ref`, `hash`, `task_id`, `project_id`, `rev`, `deleted` | Na máquina, as tarefas que o central pediu. Nasce na transação que grava a tarefa: a mesma `client_ref` com o mesmo resumo do pedido (`hash`) devolve a mesma tarefa. `rev` cresce a cada mudança da tarefa ou da conversa, e é por ele que o central pega o que perdeu. Apagar a tarefa deixa a linha com `deleted`, para o pedido repetido não a recriar. |
| `remote_inbox_actions` | `central`, `action_id`, `task_id`, `hash`, `turn`, `done` | As ações do central já feitas (`done`) ou começadas em cada tarefa. A da mensagem entra na transação da própria mensagem. Fica depois de a tarefa ser apagada, como a linha dela em `remote_inbox`, para a mesma referência não valer para outra coisa. |
| `connections` | `name`, `data` | As [conexões](../guias/conexoes.md) (servidores MCP do usuário). A credencial é só a referência (nome no cofre, variável ou comando), nunca o valor. |
| `tool_calls` | `id`, `at`, `origin`, `task_id`, `source`, `tool`, `ms`, `ok`, `outcome`, `bytes`, `cut`, `catalog_ms` | Uma linha por chamada de ferramenta que passa pelo daemon, da tarefa (`origin = task`), do terminal (`terminal`) ou de um passo de workflow (`workflow`), também a abandonada. Sem argumentos nem resposta. `outcome` vem vazio nas linhas de antes desta coluna. Retenção de 30 dias, podada de vez em quando na própria gravação. Índice `tool_calls_at`. |
| `plugin_usage` | `hour`, `plugin`, `version`, `kind`, `name`, `origin`, `outcome`, `code`, `calls`, `total_us`, `max_us`, `solo`, `solo_us`, `http_calls`, `http_us`, `last_ms` | O [uso dos plugins](../guias/plugins.md#saber-se-o-plugin-está-funcionando), somado por hora. `kind`: `request` (`name` é o método), `http` (o domínio) ou `life` (subiu, caiu). Sem endereço, argumento nem texto de erro ([ADR 0080](../contribuir/decisoes/0080-uso-dos-plugins-medido-pelo-daemon.md)). |
| `plugin_limits` | `plugin`, `host`, `resource`, `data` | O último limite de uso que cada serviço informou. |
| `schedules` | `id`, `data` | Os [agendamentos](../guias/app/agendamentos.md) (`Schedule` em JSON): recorrência, alvo (bot ou tarefa) e o resultado da última vez (`next_run`, `last_run`, `last_task`, `last_error`). Quem dispara relê e grava na mesma transação, para não apagar a edição do usuário feita no meio. Apagar o agendamento não apaga as tarefas que ele abriu (elas guardam `meta` `schedule.id`). |
| `bots`, `links` | `id`, `data` | Os [bots](../guias/app/bots.md) e os vínculos entre projetos, cadastro próprio que vários bots usam. O bot guarda só `link_ids`; os vínculos vêm resolvidos na leitura. O histórico dos gatilhos fica em `bot_events`. |
| `bot_seen` | `bot_id`, `trigger_id`, `home`, `number`, `head_sha`, `state`, `at` | Os PRs que cada gatilho de PR já viu, para não disparar de novo depois de reiniciar; a linha de `number` 0 marca a primeira volta (que só registra). Desligar o gatilho ou pausar o bot apaga as linhas dele ao salvar, e o repositório que sai dos vínculos é apagado na volta seguinte da vigia. |
| `bot_item_seen` | `bot_id`, `trigger_id`, `board`, `item`, `at` | Os work items que cada gatilho de item novo já viu em cada board; a primeira leitura só registra, e só dispara o item criado depois dela que o gatilho nunca viu. Esquecido como o `bot_seen` (gatilho desligado, bot pausado ou apagado). |
| `workflow_runs` | `id`, `project`, `status`, `started_at`, `data` | As execuções de workflow (`WorkflowRun` em JSON), com as entradas e uma cópia do YAML que rodou: editar o workflow não muda uma execução. |
| `workflow_step_runs` | `run`, `step`, `data`; único por (`run`, `step`) | Cada passo de uma execução: estado, tarefa, as [worktrees](worktrees.md#passos-de-workflow) em que trabalhou, saída com teto de 256 KiB e a pergunta da confirmação aberta. O item de um laço é uma linha própria (`passo[i]`). O índice `workflow_step_runs_open` cobre os passos em aberto, lidos antes de mesclar, descartar ou apagar uma worktree. |

Índices de `tasks`:

| Índice | Sobre | Atende |
| ------ | ----- | ------ |
| `tasks_created` | `created_at` | ordem da lista |
| `tasks_status` | `status` | filtro por estado |
| `tasks_status_created` | estado, criação, id e indicador de chat | páginas por estado e contagens |
| `tasks_retry` | `$.retry_of`, só nos reenvios | falhas sem nova tentativa |
| `tasks_asking` | id das tarefas com pergunta | perguntas pendentes |
| `tasks_recent_all` | estado, fim ou criação e id das concluídas sem pergunta | últimas conclusões do Início |
| `tasks_root` | `$.root_id` | a árvore de delegação |
| `tasks_parent` | `$.parent_id` | subtarefas |
| `tasks_cwd` | `$.cwd` | filtro por pasta ou projeto |
| `tasks_source` | `$.source.id` | tarefas de uma issue ou work item |
| `tasks_client_ref` | `$.client_ref`, **único**, só onde existe | envio idempotente: um `client_ref` só aparece numa tarefa |
| `tasks_bot` | `$.meta."bot.id"` e `created_at`, só onde existe | execuções de um bot (lista, resumo e teto por hora) |

Fora `bot.id`, `meta` (o mapa de metadados de quem automatiza) não tem índice: o filtro por pares `chave = valor` usa
`json_extract(data, '$.meta."<chave>"')`, com a chave conferida antes (só `[a-z0-9._-]`, com namespace) e o
valor como parâmetro. As regras dos dois campos estão no [Ciclo da tarefa](ciclo-da-tarefa.md#campos-do-usuário).

O filtro por pasta não usa `LIKE` (caminhos podem ter `%` e `_`): pede `cwd = pasta` ou `cwd` no
intervalo [`pasta/`, `pasta0`), que é tudo o que começa com `pasta/` (`0` vem logo depois de `/`). Assim
o SQLite usa o índice `tasks_cwd`, desde que a expressão seja idêntica à do índice.

Chaves conhecidas de `settings`:

| Chave | Conteúdo |
| ----- | -------- |
| `integrations` | A configuração do GitHub e do Azure DevOps de antes de eles virarem plugins. Só existe em bancos antigos, e nada mais a lê: a 0.33.0 foi a última a passá-la aos plugins (`plugin:github` e `plugin:azure-devops`). |
| `webhook`, `webhook_cursor` | O webhook de antes de ele virar plugin, e até onde ele tinha lido o feed. Só existem em bancos antigos; na primeira subida passam para `plugin:webhook` e `plugin-cursor:webhook`. |
| `model_catalog`, `model_catalog_choice` | O cache dos benchmarks de modelos e a fonte escolhida. |
| `code_index` | O endereço e o liga/desliga do code-index de antes de ele virar plugin. Só existe em bancos antigos, e nada mais a lê: a 0.33.0 foi a última a passá-la ao `plugin:code-index`. |
| `plugin:<id>` | Um por plugin: `{enabled, approved: {network, scopes, max_autonomy, command, version, contributes, digest}, approved_at, config}` (`digest`: o resumo SHA-256 do conteúdo da pasta na aprovação; falta nas aprovações antigas). Ver [Plugins](../guias/plugins.md). |
| `plugin-cursor:<id>` | Até onde o plugin com `contributes.events` confirmou o feed de mudanças (um número). Ver [Plugins: manifesto e protocolo](../referencia/plugins.md#changes). |
| `claude_accounts` | As contas do Claude Code e os apelidos. |
| `usage_limits` | Os últimos limites de uso dos planos, por agent e conta. |
| `model_prices` | Preços de modelo definidos por você. |
| `subtask_limits` | Os [limites de subtarefas](../referencia/ambiente.md#limites-de-subtarefas) escolhidos no app: `{max_active?, max_depth?, max_tree_tasks?, max_watches?, max_finding_wakes?}`. |
| `app_settings` | As [preferências da interface](#preferências-da-interface), iguais em todas as janelas, e a versão delas. |
| `app_wallpaper` | A versão e o tipo da foto de fundo em uso, ou que ela foi removida. |
| `run_defaults` | O agent, o modelo por CLI e a conta padrão de toda tarefa nova ([ADR 0065](../contribuir/decisoes/0065-escolha-de-execucao.md)). |
| `service_prefs` | O que cada projeto escolheu sobre os serviços: [quais aparecem](../guias/servicos.md#escolher-o-que-aparece) e se as conversas cadastram, `{<id do projeto>: {shown, create}}`. |
| `awake` | Se o [computador fica acordado](../referencia/configuracoes-do-app.md#sono-do-computador) com um agent trabalhando: `{enabled, on_battery}`. Sem a chave, só na tomada. |
| `compaction` | O [limite de compactação](../guias/app/tarefa.md#limite-de-compactação) escolhido para cada CLI, em tokens: `{<agent>: tokens}`. A CLI ausente herda. |
| `plugin_usage_days` | Por quantos dias guardar o uso dos plugins, de 0 a 90. `0`: desligado. Sem a chave, 30. |
| `claude_code_mode` | Se as sessões novas do Claude Code nascem em [Code Mode](../guias/app/terminais.md#code-mode-do-claude-code): `true` ou `false`. Sem a chave, desligado. |
| `agent_helpers` | As [ajudas ao agent](../referencia/configuracoes-do-app.md#ajudas-ao-agent): `{turn_notes, resume_on_limit, suggest_tasks, wrap_up}`. O campo que faltar fica no padrão. |
| `worktree_include` | Se as worktrees novas recebem os arquivos do [`.worktreeinclude`](worktrees.md#arquivos-que-o-git-ignora): `true` ou `false`. Sem a chave, ligado. |
| `history_retention` | Depois de quantos dias parada uma tarefa tem o [detalhe encurtado](#espaço-em-disco): `30`, `90`, `180` ou `null`. Sem a chave, desligado. |
| `close_when_merged` | Se a worktree é encerrada [quando o pull request é mesclado](worktrees.md#quando-o-pull-request-é-mesclado): `true` ou `false`. Sem a chave, ligado. |
| `build_cleanup` | Depois de quantos dias parada uma tarefa perde o [build da worktree](../guias/app/manutencao.md#limpar-o-build-das-worktrees-paradas): `1`, `3`, `7`, `30` ou `0` (desligado). Sem a chave, 7. |
| `model_levels` | Quem atende cada [nível de modelo](../guias/niveis-de-modelo.md). |
| `favorite_prompts` | Os prompts favoritos. |
| `preferences` | As [preferências para os agents](../guias/app/delegar.md#preferências-para-os-agents): `[{id, text, source, created_at}]`. |
| `label_rules` | As regras de etiqueta automática. |
| `skills` | Onde cada skill da biblioteca vale: `{<nome>: {everywhere, terminal}}`. O conteúdo das skills fica fora do banco ([abaixo](#fora-do-banco)). |
| `skill_sources` | De onde veio cada skill importada: `{<nome>: {origin, place, place_name?, path, hash, imported_at}}`. O `hash` é o do conteúdo logo depois de importar, para saber se ela foi editada e se a pasta de origem mudou. |
| `presets_seeded`, `comms_index_version` | Marcas internas: os presets de exemplo já foram criados uma vez; versão do extrator do índice de comunicação. |

Nenhuma delas guarda token: as integrações usam o login das CLIs dos serviços e do `code-index`. Os
tokens com escopo que o próprio daemon emite ficam em `api_tokens`, só o hash.

### Feed de mudanças

`task_changes` guarda, em ordem, cada vez que uma tarefa nasce (`created`), muda de estado (`status`,
com `from_status` e `to_status`) ou é apagada (`deleted`, com o último estado). É a fonte de eventos para
quem automatiza: diferente do barramento do WebSocket, sobrevive a um cliente desconectado e a um
reinício do daemon.

- **Um ponto de gravação.** Toda gravação de tarefa passa por `upsert_task` (em `store/tasks.rs`), dentro de
  uma transação: ela lê o estado anterior e grava a linha junto com a tarefa. `delete_task` grava o
  `deleted` na mesma transação que apaga. Uma mudança que não troca o estado (anotação, custo, eventos)
  não gera linha.
- **Ordem.** `seq` é `AUTOINCREMENT` e só a conexão de escrita grava, então `seq` segue a ordem em que as
  transações terminaram, sem buracos (fora os que a retenção abre no começo).
- **Fim de turno.** Não tem linha própria: continuar uma tarefa parada sempre a leva por `queued` e
  `running`, e a volta a `review` ou `completed` aparece como mudança de estado. O número do turno está em `turns`.
- **Esperas.** A coluna `wait` marca a linha que diz que a tarefa passou a esperar o usuário (uma pergunta, uma permissão ou um pedido de
  aprovação), gravada na mesma transação que a pergunta ou o pedido. Ela só sai para o plugin que [a pede](../referencia/plugins.md#changes);
  `GET /api/changes` não a mostra. No banco é uma mudança de um estado para o mesmo, que uma versão anterior lê sem efeito.
- **Leitura** por cursor (`Store::changes_after`, `Manager::changes`): as mudanças depois de `after`
  (0 é o começo do que existe), o próximo cursor e `reset` quando o cursor ficou para trás do que a
  retenção guardou ou não é deste banco. Com `reset`, o cliente relê as listas e segue pelo novo cursor.
- **Retenção:** 7 dias e no máximo 100 000 linhas (`CHANGES_KEEP_DAYS`, `CHANGES_MAX_ROWS`). A poda roda
  junto da limpeza de tarefas e em `Manager::trim_changes`, que não depende de `AV_PRUNE_DAYS`: o daemon a
  chama ao subir e depois a cada hora.
- **Na API:** `GET /api/changes?after=&limit=` ([API REST](../referencia/api-rest.md#feed-de-mudanças)),
  com o escopo `events:read` para tokens externos. Os plugins também seguem o feed, como o
  [Webhook](../guias/integracoes/webhook.md).

Num banco de antes do feed, a tabela nasce vazia no `open`: o histórico começa a partir dali.

### Busca (FTS5)

A tabela virtual `search` é um índice FTS5 (`tokenize = 'unicode61 remove_diacritics 2'`, então a busca
ignora acentos e maiúsculas) com:

- uma linha por tarefa (`seq` 0): prompt, função, resultado e título;
- uma linha por evento legível: mensagem do usuário e do agent, resultado, erro e chamada de ferramenta
  (nome e os primeiros 2.000 caracteres da entrada). Raciocínio, stderr e linhas cruas ficam de fora.

Triggers em `tasks` e `events` mantêm o índice. Antes de inserir um evento, o SQLite consulta a chave
`(task_id, seq)` em `events`. Só se for uma substituição ele procura o texto antigo para removê-lo do FTS,
inclusive quando o novo evento não é pesquisável. Num banco antigo, a tabela nasce no `open` e é
preenchida com o que já existe. Cada palavra digitada vira um prefixo obrigatório (até 12 palavras).

### Índice das sessões locais

O daemon lê o histórico das CLIs (`~/.claude` e as outras contas do Claude Code, `~/.codex`,
`~/.omp/agent` e `~/.gemini/antigravity-cli`), só dentro dos projetos cadastrados e **somente leitura**. Do
Antigravity, a lista sai do `conversation_summaries.db` (SQLite aberto só para leitura) e a conversa, do
`brain/<id>/.system_generated/logs/transcript.jsonl`. Para não reler arquivos
grandes a cada consulta, ele mantém um índice:

- `session_files`: um arquivo de sessão por linha, com tamanho, data de modificação, até onde já foi
  lido (`offset`) e o estado do parser; `parent` e `root` ligam as sessões filhas (subagentes) à sessão
  que as criou.
- `session_usage`: tokens, custo informado pela CLI, mensagens e chamadas de ferramenta por sessão,
  **hora** e modelo.
- `session_tools`: chamadas por ferramenta, por sessão e hora.

O indexador lê só o que cada arquivo ganhou desde a última passada, a cada `AV_SESSION_SCAN_SECS`
(padrão 60 s), e um laço mais rápido (`AV_SESSION_WATCH_SECS`, padrão 3 s) relê as sessões mexidas nos
últimos 10 minutos. O índice exclui o uso coberto pelo runner para evitar dupla contagem.

Essas tabelas podem ser apagadas a qualquer momento: o indexador refaz tudo a partir das pastas das
CLIs. O próprio `open` apaga o índice quando precisa reler as sessões (ao criar `session_tools` ou
`comms_events`, ou quando a versão do extrator de comunicação muda).

### Histórico de uso e planejamento

O [histórico durável](../contribuir/decisoes/0015-historico-duravel-de-uso.md) guarda uso em
`usage_observations`, desfechos em `usage_attempts` e entregas em `usage_accepted`. Não depende do
índice, do arquivo da CLI ou da existência da tarefa. O daemon migra dados do índice antes de
reconstruí-lo; apagar métricas explicitamente conserva o corte que impede reimportar as mesmas
observações. Quando o log de uma sessão é truncado ou reescrito, o que já foi gravado fica, e a leitura
recomeça com um piso de horário: só entra uso posterior ao último já registrado da sessão. Um item
reaberto sai de `usage_accepted` até o próximo aceite, que vale como a data da entrega.

`usage_context` guarda o [contexto de cada turno](custos-e-limites.md#contexto-por-turno): uma linha por tarefa e turno, com as
medidas em `data` e a composição em `parts`, sem conteúdo da conversa. Segue as mesmas regras: sobrevive à tarefa, e a limpeza do
histórico de uso a apaga com os mesmos filtros. Na primeira subida depois da atualização, o daemon lê o log uma vez, já
atendendo, e refaz as linhas dos turnos antigos (chave `usage_context_v1` em `settings`). O log não traz o número do turno: a
tarefa em que a contagem dos turnos não fecha fica de fora.

O [planejamento](../contribuir/decisoes/0016-planejamento-e-execucao-de-tarefas.md) guarda os itens
em `work_items`, a associação com a fila em `work_executions` e os aceites em `work_acceptances`. O vínculo
de um item com a fonte externa fica em `work_external` (um por item, e um externo só em um item), e a
política de sincronização do projeto, com o nível em que cada tipo da fonte é trazido, em
`work_sync_policies`. Trazer um item grava `work_items` e `work_external` na mesma transação
([ADR 0024](../contribuir/decisoes/0024-quadro-plano-trabalho-e-execucoes.md)).
A fila continua representando execuções, que não dão aceite por si só.
A tabela `work_steps` registra por coordenadora, item, execução e turno o início, a repetição, a redistribuição, a resposta ou a correção na mesma transação da entrega. O resumo criptográfico da falha evita repetir a mesma tentativa depois de reiniciar.

A tabela `work_resumptions` liga a coordenadora às tarefas bloqueadas do plano, com as revisões iniciais,
a indicação de aceite pendente de processamento e o turno que recebeu o aviso
([ADR 0041](../contribuir/decisoes/0041-retomada-da-coordenacao.md)).

### Espaço em disco

Por padrão, nada sai sozinho: as tarefas e os eventos ficam para sempre, e o índice de busca guarda uma segunda cópia
do texto. A aba **Sistema** mostra o tamanho do banco.

Na gravação, só a saída de ferramenta tem teto (`AV_TOOL_OUTPUT_CHARS`, em [Ambiente](../referencia/ambiente.md)), e o evento diz quanto havia. O
arquivo que o agent escreve fica inteiro: às vezes o histórico é a única cópia. Duas opções, desligadas, diminuem o que já está gravado:

- **Encurtar o detalhe** ([Manutenção](../guias/app/manutencao.md#encurtar-o-detalhe-das-tarefas-antigas)): nas tarefas paradas há mais de 30, 90 ou
  180 dias, a saída das ferramentas e o arquivo escrito ficam com 2.000 caracteres. Nenhuma tarefa é apagada, e mensagens, diffs, imagens, custo e busca
  não mudam ([ADR 0120](../contribuir/decisoes/0120-retencao-do-detalhe-das-ferramentas.md)).
- **Apagar tarefas inteiras**: `AV_PRUNE_DAYS` ([Ambiente](../referencia/ambiente.md)).

Apagar ou encurtar linhas não encolhe o arquivo: o SQLite só reaproveita as páginas. Por isso toda limpeza por idade
que muda alguma tarefa termina com `Store::compact`:

- o banco usa `auto_vacuum = INCREMENTAL`, e a limpeza solta as páginas livres aos poucos, sem travar quem grava, e trunca o WAL;
- um banco criado antes dessa opção é reescrito uma vez (`VACUUM`) na primeira limpeza, o que demora em
  bancos grandes, precisa de espaço livre do tamanho do banco e segura as gravações enquanto roda.

Apagar tarefas uma a uma não compacta; o espaço volta na limpeza seguinte.

### Mudanças de esquema

Não há sistema de migrações. O `open` usa `CREATE TABLE IF NOT EXISTS` e `CREATE INDEX IF NOT EXISTS`,
acrescenta colunas que faltam com `ALTER TABLE` e preenche o que der a partir dos dados antigos. **Um
banco existente precisa continuar abrindo**: ao mudar o esquema, teste com um banco criado pela versão
anterior.

## Preferências da interface

As preferências compartilhadas ficam em `settings` (chave `app_settings`), e a foto de fundo, em `<dados>/app-wallpaper`. O daemon as guarda sem
interpretar os campos. Cada janela tem uma cópia no `localStorage`, para abrir e funcionar com ele parado, e uma fila do que ainda não chegou a ele.
As regras estão na [ADR 0127](../contribuir/decisoes/0127-preferencias-no-daemon.md); no app, em `app/src/lib/settings-sync.ts` e
`lib/glass-wallpaper.ts`.

## O que o app guarda

O app (desktop ou navegador) guarda no `localStorage` **só preferências de interface**, sempre em
chaves com o prefixo `av.`:

| Onde | Chaves | O que guarda |
| ---- | ------ | ------------ |
| `lib/user-settings.ts` | `av.settings` | Cópia local dos campos compartilhados de **Configurações** e casa dos campos locais. O agent, o modelo e a conta padrão ficam em outra chave do daemon (`run_defaults`); os que uma versão antiga deixou aqui vão para lá na abertura. Ver [Configurações do app](../referencia/configuracoes-do-app.md). |
| `lib/settings-migration.ts` | `av.settings.before-file` | Cópia de antes da migração (`{ settings, done }`) e marca de que as desta janela já foram para o daemon; `done` só vira `true` quando a foto também migrar. Fica para sempre, como cópia. |
| `lib/settings-pending.ts` | `av.settings.pending.<id>` | Uma mudança compartilhada que ainda não chegou ao daemon (`{ at, field, value }`). Some quando ele confirma; nunca é alterada. |
| `lib/settings-migration.ts` | `av.settings.prefs-migrated` | Marca separada de que as preferências desta origem já migraram (enquanto `done` espera a foto), para a migração não rodar de novo. |
| `lib/package-themes.ts` | `av.theme` | As cores do tema da [Loja](../guias/app/loja.md) em uso, para ele entrar antes da primeira pintura. Quem manda é a lista de pacotes do daemon: sem o tema lá, a chave some. |
| `lib/layout.ts` | `av.layout.*` | Tamanhos dos painéis, detalhes da sessão e blocos da visão geral. |
| `lib/pane-zoom.ts` | `av.zoom` | O tamanho de cada tela e janela, de 50% a 300%, guardado por tela ou janela. |
| `lib/opening-lines.ts` | `av.opening` | Só no app desktop: a posição e as bordas do cabeçalho, das faixas e dos painéis, para as linhas deles se desenharem na próxima abertura. |
| `lib/slash-commands.ts` | `av.commands.recent` | Os últimos comandos escolhidos no menu `/`, por CLI. |
| `lib/dismissed-attention.ts` | `av.attention.dismissed` | O que você dispensou de **Sua atenção** e de **Aguardando você**, com o estado de cada item na hora. |
| `components/HelpPanel.tsx` | `av.help.screen` | Se a mensagem da janela Assistente leva a tela atual. |
| `lib/assistant-news.ts` | `av.help.chat`, `av.help.seen` | A conversa aberta na janela Assistente e até onde você a viu, para a marca do botão. |
| `lib/tool-windows.ts` | `av.layout.windows` | Cópia, nesta janela, do lugar dos ícones das faixas (lado, ordem e modo, compartilhado pelo daemon), mais o que está aberto e a tela cheia, que são de cada janela. |
| `components/PluginWindows.tsx` | `av.layout.pluginWindows` | As telas de plugin abertas em cada lado. |
| `lib/bottom-panel.ts` | `av.layout.panel` | Abas abertas do painel inferior. |
| `lib/task-workspace.tsx` | `av.workspace` | Abas de arquivos, por tarefa ou projeto, e mensagem não enviada, por tarefa ou sessão local, com a tela atual da que voltou ao campo. |
| `lib/file-drafts.ts` | `av.drafts` | O texto dos arquivos editados e ainda não salvos, até salvar, descartar ou fechar a aba. |
| `components/live-wall/use-live-chats.ts` | `av.live.chats` | Os chats abertos nos cartões do Canvas do Ao vivo e o tamanho de cada um, das conversas na tela e das últimas 40 que saíram dela. |
| `lib/sidebar-state.ts` | `av.sidebar` | Projetos expandidos, seções recolhidas, pastas ocultas (caminho e hora), filtro de sessões e última tela. |
| `lib/work-items.ts` | `av.workItems` | Projeto, fonte, filtros, agrupamento e grupos recolhidos da janela Work Items. |
| `lib/setup-wizard.ts` | `av.setup` | Se o assistente de configuração foi concluído ou dispensado, os passos pulados e feitos e se o guia **Primeiros passos** foi escondido. Nunca concluído nem dispensado, é também o sinal para abrir o assistente com o daemon fora do ar. |
| `lib/workbench-tabs.ts` | `av.workbenchTabs` | Rotas abertas nas abas da área central, quais estão fixadas e os grupos (nome, cor e se está recolhido). |
| `lib/services.ts` | `av.services.selected` | O serviço escolhido na janela Serviços. |
| `components/ServicesPanel.tsx` | `av.services.suggestions` | A seção **Sugestões** da janela Serviços aberta ou recolhida. |
| `components/VoiceInput.tsx` | `av.voice.device`, `av.voice.words.<projeto>` | O microfone escolhido para o [ditado](../guias/app/tarefa.md#ditar-uma-mensagem) e o vocabulário de cada projeto (sem projeto, o da pasta). |
| `lib/dnd.ts` | `av.dnd` | Até quando o "Não perturbe" cala os avisos de tarefa. |
| `lib/update.ts` | `av.update.skipped`, `av.update.seen` | A versão que você pulou, para o aviso de atualização não voltar, e a da última abertura, para avisar uma vez depois de atualizar. |
| `lib/summary-reminder.ts` | `av.summarySent` | O dia do último aviso de resumo, para não avisar duas vezes. |
| `lib/glass-wallpaper.ts` (IndexedDB) | `av.appearance` | A cópia local da foto de fundo (`shared`, com a versão dela) e a chave antiga `glass`, a fonte da migração, que nunca é apagada nem regravada. |
| `lib/user-settings.ts` (legado) | `av.agent`, `av.autonomy`, `av.layout.chatDetails` | Só lidas de versões antigas. `av.autonomy` chega ao daemon pela migração quando `av.settings` não existe; as outras são locais. |
| `components/settings/SurfaceColor.tsx` | `av.settings.colors` | As últimas cores experimentadas para a área central; é histórico, não escolha compartilhada. |
| `components/Board.tsx` | `av.boardView` | A visão escolhida do quadro. |
| `components/board/plan/PlanView.tsx` | `av.boardPlan` | Filtros e agrupamento da visão Planejamento do quadro. |
| `components/board/work/WorkView.tsx` | `av.boardWork` | Preferências da visão Trabalho do quadro. |
| `components/SessionView.tsx` | `av.sessionView` | A forma de ver uma sessão local. |
| `lib/live-layout.ts` | `av.live.layout` | A visão do Ao vivo e a posição dos cartões. |
| `components/live-wall/use-live-view.ts` | `av.live.view` | As vistas escolhidas no Canvas do Ao vivo. |
| `components/live-wall/LiveCanvas.tsx` | `av.live.moved`, `av.live.movedBy` | Onde os cartões foram movidos no Canvas, por quem arrastou. |
| `components/live-wall/world/LiveWorld.tsx` | `av.live.world` | As posições movidas das peças do Mundo. |
| `components/ServicesPanel.tsx` | `av.services.list` | A lista da janela Serviços aberta ou recolhida. |
| `lib/panel-folder.ts` | `av.panelFolder` | A última pasta usada no painel. |
| `components/NewChatForm.tsx` | `av.chatFolder`, `av.orchMode`, `av.orchProfile` | A última pasta do chat novo, a última escolha de orquestração e o perfil antigo (só lido). |
| `components/Dashboard.tsx`, `components/delegate/use-delegate-form.ts` | `av.lastProject` | O último projeto usado no Delegar e no Início. |
| `components/ContinueSessionDialog.tsx` | `av.continueTarget` | A última escolha do diálogo de continuar sessão. |
| `components/BotRequestCards.tsx` | `av.hiddenBotRequests` | Os pedidos de bot escondidos naquela tela. |
| `lib/minimized-actions.ts` | `av.actions.minimized` | Os cartões de ações recolhidos. |
| `components/bots/BotsGuide.tsx` | `av.botsGuide.open`, `av.agendaGuide.open` | As ajudas recolhidas de Bots e Agendamentos. |
| `hooks/use-chat-draft.ts` | `av.chatDraft.<contexto>` | A primeira mensagem não enviada, uma por contexto: `home` (o bloco do **Início**), `chat` (a tela de chat) e `workspace:<id>` (o chat de um espaço). Some quando o envio dá certo. |
| `components/delegate/use-remote-delegate.ts` | `av.lastMachine` | A última [máquina](../guias/app/delegar.md#em-outra-máquina) a que você mandou uma tarefa e o projeto dela. |
| `hooks/use-persistent-state.ts` | `av.delegateDraft`, `av.delegateDraftItem` e outras | O rascunho não enviado do Delegar, o item cujo texto está nele e escolhas de cada tela (por exemplo `av.board`, `av.usage`, `av.taskTable`, `av.taskView`, `av.timelineGroup`, `av.commsLayout`). |

Essas chaves valem só naquele navegador ou naquela instalação do app, menos as
[preferências compartilhadas](#preferências-da-interface), que o daemon leva às outras janelas.

Os anexos e as opções não enviados de cada campo de mensagem, e o texto do chat novo, ficam só na memória do app
(`lib/drafts.ts`): resistem à troca de aba e somem ao fechar ou recarregar.

**Nunca** ficam no `localStorage` tarefas, eventos, projetos, presets ou histórico: eles vêm sempre da
API do daemon. Mesmo o histórico de prompts do Delegar (`↑`/`↓`) é derivado das tarefas do daemon
(`lib/prompt-history.ts`). Assim, abrir o app em outra janela ou no navegador mostra os mesmos dados.

## Fora do banco

- **Canal de atualização:** arquivo `update-channel`, com `stable` ou `beta`, ao lado do banco. A `av` e o app também o leem, sem
  passar pelo daemon ([Atualizar](../guias/app/atualizar.md#canal-de-atualização)). Sem ele, vale a estável.
- **Foto de fundo:** pasta `app-wallpaper` ao lado do banco, só com a foto em uso ([acima](#preferências-da-interface)).
- **Cópias do banco:** pasta `<banco>.copies`, ao lado dele ([acima](#cópia-antes-de-trocar-de-versão)).
- **Worktrees** das tarefas isoladas: pasta `worktrees` ao lado do banco, ou `AV_WORKTREES`
  ([Worktrees](worktrees.md)).
- **Limites do statusline** do Claude Code: `limits` ao lado do banco, ou `AV_LIMITS_DIR`
  ([Statusline](../guias/statusline.md)).
- **Plugins:** pasta `plugins` ao lado do banco, ou `AV_PLUGINS_DIR`, uma subpasta por plugin. O daemon só
  lê o que há ali, menos `<plugin>/data`, que ele cria com modo `0700` ao ligar o plugin (a única pasta em
  que o plugin grava) e nunca apaga ([Plugins](../guias/plugins.md)). O log de cada plugin fica fora dessa
  pasta, em `plugin-logs/<id>.log` ao lado do banco (até 1 MiB; o anterior vira `<id>.log.1`).
- Os [commits em trânsito](../guias/outras-maquinas.md#trocar-commits) com outra máquina ficam em `machine-code/`, ao lado do banco, só enquanto a troca dura; a subida do
  daemon apaga o que uma queda deixou.
- **Janela do app desktop:** `window-color`, a cor de fundo do tema em uso, para a janela abrir com ela, e `show-window`, um arquivo vazio
  com que uma segunda abertura pede a janela [escondida na bandeja](../comecar/daemon-e-app.md#fechar-para-a-bandeja).
- **A cópia do `av`** que veio com o app, que as CLIs ligadas abrem: pasta `bin` ao lado do banco, com o `av.stamp`, que diz de qual
  arquivo ela saiu ([Onde o daemon acha o `av`](../comecar/instalacao.md#onde-o-daemon-acha-o-av)).
- **Logs** do app e do daemon: pasta `logs` ao lado do banco, com modo `0700`
  ([Logs](../comecar/daemon-e-app.md#logs)).
- `plugin-data/<id>/`, ao lado do banco, é a pasta de dados de um plugin que vem com o app. Só o Navegador a usa: `profile/` é o
  perfil do Chrome sem janela, com os logins das páginas, `history.json` guarda até 500 páginas visitadas, `recordings/` tem as 20 últimas gravações em GIF, e `app-endpoint` é o endereço das abas do app desktop. O perfil dessas
  abas fica em `browser/`, no cache do CEF. Apagar as pastas com o app fechado desfaz os logins.
- **Projetos clonados** ([Clonar do Git](../guias/app/projeto.md#clonar-do-git)): pasta `projects` ao lado do banco, ou
  `AV_PROJECTS`. O espelho com que o daemon fala com o remoto fica em `git/<id do projeto>.git`, ao lado do banco, e some
  quando o projeto sai da lista.
- **Workflows:** pasta `workflows` ao lado do banco, um arquivo YAML por workflow. Só o que está ali roda: o daemon
  não lê workflows da pasta de um projeto.
- **Cópias do que foi descartado:** pasta `discarded` ao lado do banco, um `.patch` por tarefa descartada pelo
  [Coveiro](../guias/app/revisao.md#descartar-as-marcadas), legível só por você. Nada as apaga.
- **Anexos das mensagens:** pasta `attachments` ao lado do banco, uma subpasta por tarefa ou execução de workflow, com os
  arquivos anexados à conversa (de qualquer tipo; nome `<32 hex>-<nome limpo>`, gerado pelo daemon). Os da primeira mensagem esperam o envio em
  `attachments/pending` (os que ninguém usa somem em 24 horas), e a lista
  deles fica em `first-message.json` na subpasta da tarefa, para o agendamento e os reenvios. Apagar a tarefa apaga a subpasta
  ([API REST](../referencia/api-rest.md)). As imagens que as ferramentas devolvem ficam na mesma subpasta, com o
  nome `<32 hex do SHA-256>-ferramenta.<ext>` (a mesma imagem vira um arquivo só); o evento `tool_result` guarda
  só o nome e o tipo, em `images`, nunca o base64 ([0029](../contribuir/decisoes/0029-imagens-das-ferramentas.md)).
  Nas tarefas do Antigravity, a subpasta tem também `.agents/rules/`, com a função e as instruções da tarefa
  ([Autonomia](../referencia/autonomia.md#função-e-instruções)).
- **Loja:** pasta `packages` ao lado do banco. `catalog.json` é o último catálogo conferido, com a assinatura, `.media` guarda as imagens das páginas da loja, que dá para apagar, e cada pacote instalado
  é uma subpasta com o `package.json` (o que ele é, a versão e o SHA-256) e as imagens em `files/`. A pasta é o registro: não há nada
  da loja no banco ([Loja](../guias/app/loja.md)). Os arquivos de um plugin ficam na pasta dos plugins, e aqui só o `package.json`, com o resumo
  dela. Um servidor MCP, skill, preset ou workflow fica no lugar de sempre (o banco, `skills` e `workflows`), e o `package.json` diz o que a loja criou e
  como deixou cada texto.
- **Skills:** pasta `skills` ao lado do banco, ou `AV_SKILLS_DIR`, uma subpasta por skill com o
  `SKILL.md` e os arquivos dela ([Conexões e skills](../guias/conexoes.md#skills)).
- **Extensão de orquestração do Oh My Pi:** `agent-vision-omp.ts`, gravada ao lado da pasta de worktrees
  quando o daemon sobe.

`usage_before_cumulative` guarda a tarefa, a observação e os eventos como eram antes de o uso acumulado da sessão
ser recalculado, uma vez por banco (`store/usage/cumulative.rs`). O daemon não a lê.

## Controle e verificação do plano

`work_outcomes` guarda o desfecho das entregas das tarefas planejadas: uma linha por execução que assume o item, entrega declarada, aceite (com o custo de todas as tentativas), devolução, reabertura, primeira rodada da suíte e veredito de revisão, com a CLI e o modelo copiados na hora (apagar a tarefa não apaga o histórico). A tabela de entregas planejadas lê essa tabela; nada escolhe agent por ela. `plan_controls` guarda por coordenadora a versão da política, pausa, cancelamento, teto e suíte autorizada. `plan_proofs` guarda por execução e tipo a última declaração vinculada ao código, revisão, verificação ou aviso de retomada. `plan_history` registra comandos, início das revisões e resultados das verificações em sequência. A saída bruta da suíte fica fora dessas tabelas. Consulte a [ADR 0043](../contribuir/decisoes/0043-verificacao-do-plano.md).

## Tabelas de funcionalidades removidas

Um banco criado por uma versão até a 0.42 pode ter `templates`, dos modelos de tarefa, e `work_continuous` e
`work_continuous_seen`, do trabalho contínuo ([ADR 0045](../contribuir/decisoes/0045-trabalho-continuo-por-projeto.md), revogada). O daemon não as lê, não as muda e
não as cria num banco novo. Elas ficam para quem voltar a uma versão anterior.
