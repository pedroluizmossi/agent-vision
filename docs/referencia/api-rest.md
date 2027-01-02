---
id: api-rest
title: API REST
title_en: REST API
category: reference
order: 20
icon: Braces
keywords: [http, endpoints, rotas]
---

# API REST

As rotas HTTP do daemon, agrupadas por assunto, com parâmetros, corpo e resposta. O WebSocket do
barramento e o dos terminais e serviços estão em [WebSocket](websocket.md); as ferramentas MCP, em
[MCP](mcp.md).

## Convenções

- Base: `http://127.0.0.1:7317` (ou o endereço de `AV_ADDR`, ver [Ambiente](ambiente.md)). Todas as
  rotas ficam sob `/api`, menos o servidor MCP (`/mcp/{task}`).
- Corpo e resposta em JSON, salvo quando a rota diz outra coisa (CSV, Markdown, `.patch`).
- Erros respondem `{"error": "mensagem"}`. O status segue o tipo do erro: `404` (tarefa, projeto,
  preset, modelo, serviço ou job não encontrado), `400` (pedido inválido), `409` (conflito: já roda, não
  está rodando, nome repetido) e `500` (erro interno).
- Os erros do `Manager` trazem também `code`, um nome estável para o cliente tratar ou traduzir sem
  depender do texto (que é em português e pode mudar): `task_not_found`, `project_not_found`,
  `preset_not_found`, `service_not_found`, `job_not_found`, `task_not_running`, `task_busy`,
  `invalid`, `conflict` e `internal`. O app traduz os de texto fixo e mostra o texto do daemon em
  `invalid`, `conflict` e `internal`, que dizem o motivo. As recusas das próprias rotas (parâmetro,
  corpo ou tamanho inválidos, caminho fora do projeto) vêm só com `error`.
- Toda rota passa pelas checagens de `Host` e `Origin` descritas em [Segurança](../conceitos/seguranca.md).
- **Autenticação:** toda rota exige uma credencial em `Authorization: Bearer <token>`, menos
  `GET /api/health`: o token mestre, que alcança tudo, ou um [token com escopo](#tokens-com-escopo), que
  só alcança as rotas dos [escopos](#escopos-dos-tokens) dele. O token fica no arquivo `token` ao lado do banco (modo `0600`); `av token show` o
  imprime. Sem credencial, ou com uma errada, a resposta é `401` com
  `{"error": "credencial ausente ou inválida", "code": "unauthorized"}`. O servidor MCP (`/mcp/{task}`)
  não aceita o token mestre: só o token da própria tarefa, que o daemon entrega à CLI do agent (ver
  [MCP](mcp.md) e [Segurança](../conceitos/seguranca.md#token-da-api)). Exemplo:
  `curl -H "Authorization: Bearer $(av token show)" http://127.0.0.1:7317/api/tasks`. Um token com escopo
  numa rota fora dos escopos dele recebe `403` com `{"error": "...", "code": "forbidden"}`.
- IDs de tarefa, projeto, preset, modelo, serviço e terminal são UUIDs.
- Toda resposta traz o cabeçalho `x-av-version` com a versão do daemon, até a `401`. A CLI compara com a
  dela e avisa quando um daemon antigo continua no ar depois de uma atualização
  ([Daemon e app](../comecar/daemon-e-app.md#versão-da-cli-e-do-daemon)).

## Tokens com escopo

Arquivo: `crates/daemon/src/routes/tokens.rs`. Só o token mestre alcança estas rotas. Uso em
[Automação](../guias/automacao.md); regras em [Segurança](../conceitos/seguranca.md#identidades-e-o-que-cada-uma-alcança).

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/tokens` | Tokens com escopo, mais antigos primeiro: `[{id, name, scopes, created_at, last_used_at}]` (nunca o valor nem o hash). `last_used_at` é atualizado no máximo uma vez por minuto. |
| POST | `/api/tokens` | Cria `{name, scopes}` → 201 com `{id, name, scopes, created_at, token}`. `token` (`avt_` + 64 hex) aparece só aqui: o daemon guarda o SHA-256. `name` de 1 a 64 caracteres, ao menos um escopo, todos conhecidos; no máximo 50 tokens (400 em qualquer recusa). |
| DELETE | `/api/tokens/{id}` | Revoga o token (204); ele para de valer no pedido seguinte. 404 com `code: "token_not_found"` se não existe. |
| GET | `/api/scopes` | Os escopos que existem, na ordem da tabela abaixo: `[{name, description}]`. É a lista que o app usa nos tokens e nos plugins. |

### Escopos dos tokens

A tabela fica em `crates/daemon/src/scopes.rs` (`ROUTES`), que vale para tokens com escopo e para
plugins. **Negar por padrão:** rota que não está aqui é só do token mestre. Fora de qualquer escopo ficam
tudo o que abre shell, lê ou grava o conteúdo de arquivos (terminais, `/file`, `/base`,
`/changes` do projeto, os arquivos da tarefa), cadastrar serviços e ver a configuração e o log deles, abrir no editor, configurações do daemon, tokens,
sistema (incluindo desligar o daemon) e versões e modelos das CLIs. As exceções no conteúdo são a pesquisa, com `files:search` e `files:replace`, e o diff de uma tarefa, com `changes:read`. `GET /api/health` responde a qualquer identidade (o detalhe é só do
mestre).

| Escopo | O que alcança | Rotas |
| ------ | ------------- | ----- |
| `tasks:read` | Ler tarefas | `GET /api/tasks`, `/api/tasks/dashboard`, `/api/tasks/counts`, `/api/tasks/export.csv`, `/api/tasks/activity`, `/api/search`, `/api/labels`, `/api/worktrees`, `/api/projects/{id}/deliveries`, `/api/tasks/{id}`, `/events`, `/export`, `/tree`, `/comms`, `/tools`, `/watches`; `POST /api/tasks/wait` |
| `tasks:write` | Criar e controlar tarefas (executa código: o agent roda com a autonomia pedida) | `POST /api/tasks`, `/api/tasks/preview`, `/api/run-choice`, `/api/tasks/cancel-all`, `/api/tasks/{id}/messages`, `/api/tasks/{id}/warm`, `DELETE /api/tasks/{id}/queue/{item}`, `/api/tasks/{id}/watches/{watch}`, `POST /api/tasks/{id}/queue/{item}/send`, `/move`, `/api/tasks/{id}/background`, `/cancel`, `/retry`, `/start-now`, `/annotate`, `/close`, `/promote`, `/api/sessions/{agent}/{id}/continue`; `PUT /api/tasks/{id}/meta` |
| `tasks:delete` | Apagar tarefas | `DELETE /api/tasks/{id}`; `POST /api/tasks/prune` |
| `worktrees:write` | Mesclar e descartar worktrees | `POST /api/tasks/{id}/worktree/merge`, `/worktree/discard`, `GET /api/worktrees/triage`, `POST /api/worktrees/triage/discard` |
| `projects:read` | Ler projetos | `GET /api/projects`, `/api/workspaces`, `/api/projects/{id}/git`, `/branches`, `/commits`, `/history`, `/api/repos/status`, `/api/providers` |
| `projects:write` | Mudar projetos | `POST /api/workspaces`, `PUT /api/workspaces/{id}` (com restrições abaixo), `POST /api/projects`, `PUT` e `DELETE /api/projects/{id}`, `POST /api/projects/{id}/pause` |
| `projects:clone` | Clonar projetos (usa o login do Git da máquina) | `POST /api/projects/clone` (só dos servidores de `AV_CLONE_HOSTS`, sem `into`), `POST /api/projects/{id}/fetch` |
| `files:read` | Ver nomes de arquivos e pastas e o estado deles no git, sem o conteúdo | `GET /api/projects/{id}/files`, `/file-index`, `/file-status`, `/commits/{commit}` |
| `files:write` | Criar, renomear, mover e mandar arquivos e pastas para a lixeira. Junto de `files:search`, só criar | `POST` e `PUT /api/projects/{id}/entries`, `POST /api/projects/{id}/entries/trash` |
| `files:search` | Pesquisar no texto dos arquivos e ler as linhas encontradas | `POST /api/projects/{id}/search` |
| `files:replace` | Trocar texto nos arquivos a partir de uma pesquisa | `POST /api/projects/{id}/replace` |
| `presets:read` | Ler presets | `GET /api/presets` |
| `presets:write` | Mudar presets | `POST /api/presets`, `PUT` e `DELETE /api/presets/{id}`, `POST /api/presets/{id}/duplicate` |
| `events:read` | Seguir as mudanças | `GET /api/changes`, `GET /api/ws` (WebSocket do barramento), `GET /api/jobs` e `/api/jobs/{id}` (só os jobs dos escopos que o token tem) |
| `work_items:read` | Ler work items | `GET /api/projects/{id}/integrations`, `/work-items`, `/work-items/{item}`, `/work-items/{item}/states`, `/work-item-columns`, `GET /api/work-watch` e o aviso `work_watch_changed` do WebSocket |
| `work_items:write` | Comentar na origem e mudar o estado | `POST /api/tasks/{id}/source/comment`, `/api/projects/{id}/work-items/{item}/state`, `POST /api/work-watch/seen` |
| `workflows:read` | Ler os workflows e as execuções | `GET /api/workflows`, `/api/workflows/{name}`, `/api/workflow-templates`, `/api/workflow-runs`, `/api/workflow-runs/{id}`, `POST /api/workflow-check` e os avisos `workflows_changed` e `workflow_run_changed` do WebSocket. O trecho de conversa que um comando leva não vai nas entradas |
| `workflows:run` | Rodar workflows (executa código: cada passo roda com o acesso que o workflow pede) | `POST /api/workflows/{name}/run`, `/api/workflow-runs/{id}/cancel`, `/resume` |
| `changes:read` | O diff do que uma tarefa mudou, com o conteúdo das linhas | `GET /api/tasks/{id}/patch`, `/api/tasks/{id}/review` |
| `pulls:read` | Pull requests e CI, pelo login do usuário no serviço | `GET /api/tasks/{id}/pull`, `/api/projects/{id}/pulls`, `/api/projects/{id}/pulls/{number}` |
| `services:read` | Os serviços e o estado deles, [sem a configuração](#serviços-com-um-token-com-escopo) | `GET /api/services`, `/api/services/{id}`, `/api/projects/{id}/services`, `/api/tasks/{id}/services` |
| `services:control` | Subir, parar e reiniciar serviços já cadastrados (executa código: o comando é o do cadastro) | `POST /api/services/{id}/start`, `/stop`, `/restart`, e os mesmos em `/api/tasks/{id}/services/{service}` |
| `stats:read` | Uso, estatísticas e sessões locais | `GET /api/stats/*`, `/api/limits`, `/api/sessions`, `/api/sessions/search`, `/stats`, `/active`, `/api/sessions/{agent}/{id}` (e `/stats`, `/comms`, `/info`), `/api/comms/tree`, `/api/comms/pending` |

## Feed de mudanças

Arquivo: `crates/daemon/src/routes/changes.rs`. Conceito em
[Armazenamento](../conceitos/armazenamento.md#feed-de-mudanças); uso em [Automação](../guias/automacao.md).

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/changes?after=&limit=` | Mudanças das tarefas depois do cursor `after` (padrão 0: do começo do que está guardado), em ordem, até `limit` (padrão 100, de 1 a 1000): `{changes: [{seq, task_id, kind, from_status, to_status, at}], next, reset}`. `kind` é `created`, `status` ou `deleted`. Guarde `next` e peça a partir dele; página vazia devolve o mesmo cursor. `reset: true` avisa que o cursor ficou para trás da retenção (7 dias, 100 000 linhas) ou não é deste banco: releia as listas e siga por `next`. |

## Sistema e agents

Arquivo: `crates/daemon/src/routes/system.rs`.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/health` | Não exige credencial: sem o token responde só `{ok, version}` e, enquanto o daemon para, `stopping: true`. Com o token, o status do daemon: `ok`, `version`, `uptime_secs`, `tasks` (`running`, `queued`, `processes`), `subscribers` (clientes no WebSocket), `bus_lagged` (atualizações que clientes lentos perderam), `db_bytes` (tamanho do banco). `formats` e `unknown_lines` contam as linhas de log das CLIs que nenhum parser reconheceu; `terminals` e `services` contam terminais abertos e serviços com processo. `automations` conta o que ainda vai acontecer sozinho: agendamentos, bots com gatilho, workflows no meio e esperas (`null` se não deu para contar). `started_by` diz quem abriu o daemon, `app` ou `cli`, e `stopping`, se ele já recebeu o pedido de parar. Barata: a CLI usa para saber se o daemon está no ar, e a aba Sistema relê no intervalo. |
| POST | `/api/shutdown` | Desliga o daemon pelo mesmo caminho do `SIGTERM`: para serviços, plugins e as CLIs das tarefas e fecha as conexões. Responde `202` com `{ok: true}` antes de desligar e continua atendendo enquanto para; quem pediu espera o `/api/health` deixar de responder (é o que o `av daemon stop` faz). Os clientes do [`/api/ws`](websocket.md#fim-da-conexão) recebem o fechamento com o código 1001. O daemon que tem dono (o embutido no app e o `av daemon --exit-on-eof`) recusa com `409`. Só o token mestre. |
| GET | `/api/system` | Como o daemon está rodando: versão, endereço, porta das outras máquinas (`machines_addr`, `null` se desligada), teto da cópia das conversas delas em MB (`remote_cache_mb`, 0 sem limite), o maior pacote de commits trocado com elas em MB (`remote_code_mb`, 0 sem limite), PID, executável (`av` quando sobe por `av daemon`, o binário do app quando foi ele que abriu), início, banco, se ele é copiado ao trocar de versão (`db_backup`), pasta de worktrees, pasta dos projetos clonados (`projects_dir`), servidores liberados para tokens (`clone_hosts`), endpoint MCP (`mcp_url`), limites de orquestração em uso (`limits`, com a validade do cache do estado dos repositórios em `limits.repo_status_secs`; o nome antigo, `limits.github_status_secs`, saiu na 0.34.0), os que mudam pelo app (`subtask_limits`, no formato de `PUT /api/subtask-limits`), editor e `editor_source` (`env` com `AV_EDITOR`, `path` no padrão), intervalos das sessões (`session_scan_secs`, `session_watch_secs`), dos serviços (`service_stop_secs`, `service_health_secs`), `jdk_dirs`, `plugins_dir` (pasta dos plugins), `plugin_sandbox` (`{available: true, tool, version}` ou `{available: false, kind, reason}`: o sandbox dos plugins; `kind` é `unsupported` no sistema sem sandbox, `missing` sem o bubblewrap e `broken` quando ele não funciona), `bwrap_bin` (o `AV_BWRAP_BIN` em uso, ou `null`), `claude_homes`, `limits_dir`, `credential_ttl_secs`, `stdio_idle_secs`, `skills_dir` (conexões e skills), `schedules_enabled` (o relógio dos agendamentos, `AV_SCHEDULES`), `check_suites` (as suítes fixas que conferem as entregas, `[{value, label}]`, com o comando por extenso em `label`), `formats` (linhas de log lidas e desconhecidas por agent e origem), `env_set` (só os nomes das variáveis da aba Sistema definidas no ambiente, nunca os valores), `log_path`, `log_filter` e `log_max_mb` (o log deste processo; `null` se ele não grava em arquivo) e `home` (a pasta do usuário, que o **Copiar diagnóstico** troca por `~`). Quase nada muda com o daemon no ar. Ver [Ambiente](ambiente.md#o-que-aparece-na-aba-sistema). |
| GET | `/api/logs` | Os últimos registros dos [logs](../comecar/daemon-e-app.md#logs) do agent-vision, do mais velho para o mais novo: `{dir, file, files: [{name, bytes, modified_at}], entries: [{at, level, target, text, count}]}`. `?file=app\|daemon\|cef` escolhe o arquivo (sem ele, `file` é nulo e vêm os do app e do daemon juntos, pela hora), `?level=` traz desse nível para cima (padrão `info`), `?q=` procura um texto e `?limit=` vai de 1 a 1000 (padrão 200). `count` diz quantos registros iguais e seguidos aquele representa, e `at` é nulo nos do Chromium, que não grava o ano. Só o token mestre. |
| GET | `/api/problems` | O que não está bem agora: `{problems: [{id, severity, kind, …, text, remedies: [{action, command?}]}], checked_at}`, os erros primeiro e as tarefas que falharam no fim. `kind` diz qual é (`no_cli`, `cli_login`, `tool_login`, `plugins_failed`, `task_failed`…), com os campos dele ao lado, e `text` é a frase pronta. `action` é `login` (com o comando em `command`), `retry`, `edit_retry`, `fresh` ou `handoff`. Não abre processo: usa a última conferência das CLIs e dos logins, feita em `checked_at` (`null` se ainda não houve). Com `?check=true`, confere antes de responder. É o que o `av doctor` mostra. Só o token mestre. |
| GET | `/api/setup/tools` | O que há neste computador para instalar o resto: `{os, git, npm, winget}`, cada programa com `{path, needs_restart}`. `needs_restart` diz que ele está instalado, mas fora do PATH deste daemon, que abriu antes (só no Windows). Só o token mestre. |
| GET | `/api/system/tools` | Confere de verdade o login de cada provedor e o editor: `{integrations: [{provider, name, binary, requested, source, env_var, login, path, version, account, error, optional}], editor: {command, requested, source, env_var, path}}`. `requested` é o que o daemon procura (o valor da variável `env_var`, quando definida, ou o nome padrão) e `source` diz de onde veio (`env` ou `path`); `path` nulo quer dizer não encontrado. `optional` marca o serviço do próprio usuário (ai-memory e Code Index), que pode faltar sem ser um problema. |
| GET | `/api/update` | Se saiu [versão nova](../guias/app/atualizar.md): `{enabled, current, latest?, available, notes_url?, checked_at?, error?}`. `current` é a versão deste daemon; `enabled` é falso com `AV_UPDATE_URL=0`. A resposta vale por 6 h (10 min se a consulta falhou, com o motivo em `error` e a versão que já se conhecia); `?refresh=true` consulta de novo. O daemon nunca consulta sozinho. Só o token mestre. |
| GET | `/api/update/releases` | As [notas das versões](../guias/app/atualizar.md#novidades) publicadas, da mais nova para a mais antiga (até 30): `{enabled, releases: [{version, published_at?, url, notes}], error?}`. `notes` é o Markdown da release no GitHub, até 64 KB. Mesmos prazos e `?refresh=true` de `/api/update`; se a consulta falha, `error` traz o motivo e `releases`, o que já tinha sido lido. Só o token mestre. |
| GET | `/api/update/channel` | O [canal de atualização](../guias/app/atualizar.md#canal-de-atualização) desta máquina: `{channel, locked, beta_supported}`. `channel` é `stable` ou `beta`; `locked` diz que `AV_UPDATE_URL` está definida e ganha dele; `beta_supported`, se este sistema tem betas. Não consulta nada de fora. Só o token mestre. |
| PUT | `/api/update/channel` | Troca o canal, com `{channel}`, e devolve o mesmo que o GET. Vale na próxima procura, sem reiniciar. `409` com `AV_UPDATE_URL` definida e `400` para `beta` num sistema sem betas. Só o token mestre. |
| GET | `/api/resource-limits` | O [limite de CPU e memória](configuracoes-do-app.md#sistema): `{settings: {enabled, cpu_percent, memory_percent}, supported, active}`. `supported` diz se o computador tem o que ele precisa, e `active`, se está valendo. Só o token mestre. |
| PUT | `/api/resource-limits` | Salva `{enabled, cpu_percent, memory_percent}` (CPU de 10 a 100, memória de 10 a 90) e devolve o mesmo que o GET. `400` se o sistema recusar; nada é salvo. Só o token mestre. |
| GET | `/api/awake` | O [sono do computador](configuracoes-do-app.md#sono-do-computador): `{settings: {enabled, on_battery}, state, reason}`. `state` é o de agora: `holding` (segurando), `idle` (nenhum agent trabalhando), `battery` (na bateria, sem a opção), `off` ou `unavailable`, com o motivo em `reason` quando o sistema deu um. Só o token mestre. |
| PUT | `/api/awake` | Salva `{enabled, on_battery}` (o campo que faltar volta ao padrão), espera a escolha valer e devolve o mesmo que o GET. Só o token mestre. |
| PUT | `/api/panels` | Liga ou desliga os [painéis na conversa](paineis.md) para todo o sistema: `{enabled}`. Vale para as tarefas criadas depois. O valor em uso é o `panels` de `GET /api/system`. Só o token mestre. |
| GET | `/api/preview-frame` | A página fixa e isolada em que a prévia de um [painel](paineis.md) roda. Não exige credencial e não traz nenhum dado. |
| GET | `/api/mcp-app-frame` | A casca fixa e isolada (`sandbox allow-scripts`, sem `allow-same-origin` nem rede) em que um MCP App (`ui://`) roda. Não exige credencial e não traz nenhum dado. |
| GET | `/api/mcp-apps/plugin/{id}/resource` | Lê um recurso `ui://` (`?uri=...`) de um plugin com a capacidade `mcp_apps` (`resources/read`), devolvendo `{uri, mimeType, html}`. Só o token mestre. |
| POST | `/api/mcp-apps/plugin/{id}/call` | Chama `{tool, arguments?, project_id?}` no próprio plugin que serviu o MCP App, respeitando a política de projetos. Só o token mestre. |
| GET | `/api/mcp-apps/connection/{name}/resource` | Lê um recurso `ui://` (`?uri=...`) de uma conexão MCP cadastrada (`resources/read`), devolvendo `{uri, mimeType, html}`. Só o token mestre. |
| POST | `/api/mcp-apps/connection/{name}/call` | Chama `{tool, arguments?}` na própria conexão MCP que serviu o MCP App, respeitando as ferramentas liberadas nela. Só o token mestre. |
| PUT | `/api/subtask-limits` | Muda os [limites de subtarefas](configuracoes-do-app.md#limites-de-subtarefas) sem reiniciar: `{max_active?, max_depth?, max_tree_tasks?, max_watches?, max_finding_wakes?}`, com inteiros de 1 a 100, de 0 a 10, de 0 a 1000, de 0 a 50 e de 0 a 20. Campo ausente não muda, e `null` volta ao padrão. Devolve os cinco, cada um com `{value, saved, default, min, max, env_var, locked}`: `value` é o que está em uso, `saved` o que está no banco e `locked` diz que a variável `env_var` o define. `400` fora da faixa e `409` num campo travado; nos dois casos nada é salvo. Só o token mestre. |
| GET | `/api/system/live-sessions` | Processos de sessão viva abertos no daemon: `{sessions: [{task_id, agent, title, busy, idle_secs, serial}], limit, idle_secs}`. Só o token mestre. |
| POST | `/api/system/live-sessions/{id}/close` | Encerra o processo de sessão viva ocioso da tarefa `{id}` e devolve `{closed: true|false}`. `409` se o processo estiver em uso num turno. Só o token mestre. |
| POST | `/api/system/live-sessions/close-idle` | Encerra todos os processos de sessão viva ociosos e devolve `{closed}` com a quantidade encerrada. Só o token mestre. |
| GET | `/api/usage` | Memória (RSS) e CPU do daemon e de cada serviço com processo (soma do grupo de processos), medidas no pedido. Ver [Consumo de memória e CPU](consumo-de-recursos.md). |
| GET | `/api/agents` | CLIs suportadas e se estão instaladas: `requested` (o valor de `env_var`, como `AV_CODEX_BIN`, ou o nome padrão), `source` (`env`, `path` ou `user_install` para uma instalação do usuário fora do PATH no Windows) e `path` (o caminho encontrado, ou `null`). Com mais de uma conta do Claude Code, traz as contas em `accounts`. |
| GET | `/api/agents/{kind}/models?refresh=&cached=&account=` | Modelos da CLI: `[{id, name, description, provider, default, efforts, default_effort, blocked?}]` (`blocked: true` nos [bloqueados](#modelos-bloqueados), que continuam na lista para o custo e o histórico). Guardados por 10 min; `refresh=true` consulta de novo, `cached=true` não abre a CLI (vazio se nada foi consultado ainda). `account` é a conta do Claude Code de quem é o catálogo; sem ela, a principal. |
| GET | `/api/agents/{kind}/version?refresh=` | `{version}` com a primeira linha de `<cli> --version` (guardada por 10 min), ou erro explicando por que a CLI não respondeu. |
| GET | `/api/agents/{kind}/login` | Só token mestre. Login da CLI pelo comando de status dela (`claude auth status --json`, `codex login status`), rodado na hora, sem cache, com prazo de 15 s: `{kind, supported, accounts: [{account?, state, method?, error?}]}`. `state` é `logged_in`, `logged_out` ou `unknown`; `method`, `subscription`, `api_key` ou `other`. No Claude Code, uma linha por conta. Sem comando de status (Oh My Pi), `supported: false` e `accounts` vazio. E-mail, organização e chave nunca saem. Usado pelo assistente de configuração do app. |

`{kind}` é `claude_code`, `codex`, `omp` ou `agy`.

## Tarefas

Pasta: `crates/daemon/src/routes/tasks/` (mais as rotas de arquivos, editor e origem montadas em
`lib.rs`). O ciclo de vida está em [Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md).

### Listar, contar e exportar

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/tasks?limit=&before=` | Tarefas, mais recentes primeiro. `limit` padrão 200, máximo 1000; `before` é o id da última tarefa da página anterior (paginação por cursor). Aceita os [filtros](#filtros-de-tarefas). |
| GET | `/api/tasks/dashboard` | Resumos (`TaskSummary[]`) de tarefas ativas, revisões, perguntas, falhas sem reenvio e as cinco últimas concluídas sem pergunta. Inclui as conversas do usuário e o que elas delegaram, com `chat: true`; as da Ajuda e as do planejamento ficam de fora. |
| GET | `/api/tasks/counts` | Quantidade por status (`queued`, `running`, `waiting`, `blocked`, `review`, `completed`, `failed`, `cancelled`); cada tarefa conta num só. Aceita os filtros, exceto `status` e `active`. |
| GET | `/api/tasks/export.csv?sep=&limit=` | As tarefas do filtro (os mesmos de `/api/tasks`, até 5000) em CSV com BOM. `sep` é `,` (padrão) ou `;` (com vírgula decimal); outro valor responde 400. Texto que a planilha leria como fórmula (começa por `=`, `+`, `-` ou `@`) sai com um apóstrofo na frente. |
| GET | `/api/tasks/activity` | `[{id, last_event_at}]` das tarefas com a CLI aberta agora. |
| GET | `/api/search?q=&limit=&project=` | Busca de texto (FTS5, sem diferenciar acentos, prefixo por palavra) nos prompts, funções, resultados e na conversa: `[{task, hits: [{seq, kind, snippet, author?}]}]`, com o que casou entre `\u0002` e `\u0003`. `author`: o nome do Assistente ou do bot que escreveu a mensagem. `limit` padrão 50; `project` usa os mesmos escopos das tarefas antes de aplicar o limite. |

### Filtros de tarefas

Valem em `/api/tasks`, `/api/tasks/counts` e `/api/tasks/export.csv`. Todos opcionais; um valor
inválido responde 400.

- `project`: `workspace:UUID` para os membros de um espaço, `unassigned` para os projetos sem espaço,
  id de um projeto (sem as tarefas de projetos cadastrados dentro dele) ou `none` para
  as tarefas fora de todos os projetos.
- `agent`: `claude_code`, `codex`, `omp` ou `agy`.
- `status`: `queued`, `running`, `waiting`, `blocked`, `review`, `completed`, `failed` ou `cancelled`
  ([Estados](../conceitos/ciclo-da-tarefa.md#estados)).
- `q`: trecho do prompt ou da função, sem diferenciar maiúsculas.
- `since`: data RFC 3339; esconde as tarefas que terminaram antes (as que não terminaram, as em
  `review` e as mescladas a partir da data sempre aparecem).
- `label`: só as tarefas com esta etiqueta (normalizada como no `annotate`).
- `chat`: os chats do painel inferior ficam de fora sem o parâmetro (ou com `false`); `true` traz só
  os chats, `all` traz chats e tarefas.
- `chat_kind`: com `chat=true` ou `all`, só os chats desta origem (com `all` e `panel`, as tarefas comuns seguem na lista): `panel` (as conversas do usuário: painel, tela de chat
  e sessões continuadas), `help` (o antigo bot de ajuda) ou `planning` (o assistente do planejamento).
- `roots`: `true` só as tarefas principais (sem pai); `false` só as subtarefas.
- `active`: `true` só as tarefas cujo trabalho não acabou (`queued`, `running`, `waiting` ou `blocked`;
  `review` já acabou).
- `source` + `source_ids`: só as tarefas que saíram destes itens (`github` ou `azure_devops`, ids
  separados por vírgula, até 200). Vão juntos; um sem o outro responde 400.
  `source_home` (o endereço do board, do repositório ou de um item) limita aos itens que moram no mesmo lugar, a
  organização no Azure DevOps e o repositório no GitHub, porque em outro o mesmo número é outro item; um endereço
  que a fonte não reconhece responde 400. Com `source_related=true` entram também as tarefas que só citam o item.
- `meta.<chave>=<valor>` (só em `/api/tasks`): só as tarefas com este par em `meta`; vários pares valem
  juntos (até 20). Ex.: `meta.ci.build=812`. Chave fora da regra responde 400.
- `client_ref` (só em `/api/tasks`): só a tarefa enviada com este `client_ref`.

### Criar e controlar

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| POST | `/api/tasks` | Delega e responde 201 com a tarefa; com um `client_ref` que já existe, 200 com a tarefa que o usou, sem criar outra. Corpo: ver [abaixo](#corpo-de-post-apitasks). Um plugin não passa da autonomia aprovada nem sai dos projetos cadastrados (403), aqui e em `/retry`, `/messages` e `/api/sessions/{agent}/{id}/continue`; ver [Plugins](plugins.md#tarefas-criadas-por-um-plugin). |
| POST | `/api/tasks/preview` | Mesmo corpo de `POST /api/tasks`, sem criar nada: `{instructions, role, cwd, program, args, stdin, labels}` (o que a CLI receberia). No Antigravity, a função e as instruções vão em arquivos de regras, e por isso não aparecem em `args` nem em `stdin`. |
| GET | `/api/tasks/resolve/prefix?prefix=` | UUID de uma tarefa cujo ID começa pelo prefixo, sem diferenciar maiúsculas. Usa a mesma visibilidade da lista padrão (sem chats do painel), com escopo `tasks:read`. Responde 404 sem correspondência e 409 se o prefixo for ambíguo. |
| GET | `/api/tasks/{id}` | Detalhes da tarefa. `agent_folder` (`{dir, branch?}`) só existe enquanto o agent está numa [worktree que ele abriu](../conceitos/worktrees.md#worktree-aberta-pelo-agent). |
| DELETE | `/api/tasks/{id}` | Apaga a tarefa, as subtarefas e os eventos (409 se alguma roda). |
| GET | `/api/tasks/{id}/tree` | A tarefa do usuário e todas as subtarefas delegadas a partir dela (`parent_id`, `root_id`). |
| GET | `/api/tasks/{id}/subagents` | Os subagentes que a CLI abriu na tarefa, na ordem em que começaram: `[{id, parent, call_id, name, title, agent_type, model, state, started_at, last_event_at, last}]`. `state` é `running`, `completed`, `failed` ou `stopped`; `last` é a última ação (`{kind, text, at}`); `parent` é o subagente que abriu este (`null`: o agent da tarefa); `call_id` é a chamada que o abriu, quando a CLI diz. Lido do histórico da CLI na hora, também na tarefa isolada, sem o índice de sessões e sem somar uso ([decisão 0070](../contribuir/decisoes/0070-subagentes-da-cli-pelo-historico.md)). Escopo `tasks:read`. |
| GET | `/api/tasks/{id}/subagents/{subagent}` | A conversa de um subagente dessa lista, no formato de `/api/sessions/{agent}/{id}`. 404 com um id que não é da tarefa. Escopo `tasks:read`. |
| GET | `/api/tasks/{id}/events?after=&tail=` | Eventos normalizados (ver [`EventKind`](websocket.md#task_event)); `after` traz só os depois deste `seq`; `tail=N` traz só os últimos N (até 1000). |
| GET | `/api/tasks/{id}/export?tools=&thinking=` | A conversa em Markdown (`text/markdown`, anexo `tarefa-<id>.md`): metadados, mensagens, ferramentas (padrão sim) e raciocínio (padrão não). |
| POST | `/api/tasks/{id}/messages` | Continua a conversa `{text, attachments?, autonomy?, model?, effort?, queue?, enter_turn?, panel?, resend?}`: 202 com a tarefa, de volta na fila; 409 se ela ainda não terminou (rodando ou na fila). `attachments` são os `name` devolvidos por `POST /api/tasks/{id}/attachments` e só valem com o token mestre (403). Do token mestre, a mensagem leva junto os [comandos executados pela conversa](../guias/app/terminais.md#o-agent-recebe-o-resultado) que esperavam, menos se for um comando da CLI (`/compact`) ou a resposta de um painel. `panel` (`{id, values}`) diz qual [painel](paineis.md) a mensagem responde; a tarefa guarda em `panel_answers`. `resend` é o `seq` da mensagem que esta repete: com o mesmo texto, ela mantém o [autor](websocket.md) gravado; o corpo não aceita um autor. `autonomy`, `model` e `effort` valem do turno em diante (`model` vazio volta ao padrão da CLI; `effort` vazio, ao padrão do modelo); numa subtarefa a autonomia não passa da do pai. Com `queue: true`, uma tarefa rodando guarda a mensagem na fila (`queue` da tarefa, até 20) e o daemon a manda no fim do próximo turno que acabar **bem**, uma por turno; com a tarefa parada e a fila vazia ela vai na hora. Turno que falha ou é cancelado segura a fila. Com `enter_turn: true` junto, ela [entra no turno em andamento](../conceitos/ciclo-da-tarefa.md#mensagem-no-meio-do-turno). Na fila só `effort` acompanha a mensagem e vale quando ela sai; `autonomy` e `model` não valem com `queue` (400). |
| DELETE | `/api/tasks/{id}/queue/{item}` | Tira uma mensagem da fila sem enviá-la e devolve a tarefa. O resultado de comandos que ia com ela volta a esperar a próxima mensagem, e a pergunta do agent que ela respondia fica aberta de novo. Na conversa do Assistente e na orquestração direta, só com o token mestre (403), como em `/queue/{item}/move`. |
| POST | `/api/tasks/{id}/queue/{item}/send` | "Enviar agora": com a tarefa parada (também depois de falha ou cancelamento), manda a mensagem já; com um turno em andamento, ela vai para o começo da fila e, na [sessão viva](../conceitos/ciclo-da-tarefa.md#enviar-agora), entra no turno atual. Se este turno não a recebe (sem a sessão viva, ou ela pede outro processo da CLI), o item fica com `at_turn_end: true` e sai no fim dele. Devolve a tarefa. |
| POST | `/api/tasks/{id}/queue/{item}/move` | Muda a posição da mensagem na fila. Corpo `{ "to": 0 }` (do zero; além do fim, vai para o fim). Devolve a tarefa. |
| POST | `/api/tasks/{id}/warm` | Abre a [sessão viva](../conceitos/ciclo-da-tarefa.md#sessão-viva) de uma tarefa parada do Claude Code antes da primeira mensagem, para ela não pagar a abertura da CLI (o app chama quando você começa a digitar). Não manda mensagem, não chama o modelo, não muda a tarefa (estado, turnos, log) e não despeja outro processo: sem vaga no teto (`AV_LIVE_SESSIONS`), não abre. O processo aberto fecha pela ociosidade de sempre. Responde 200 `{outcome}`: `opened`, `already_open`, `no_slot` (teto cheio), `busy` (turno em andamento), `no_session` (sem sessão da CLI, ou worktree encerrada), `unsupported` (não é do Claude Code, ou sessão viva desligada) ou `failed` (a CLI não abriu; o motivo vai para o log do daemon). 404 sem a tarefa. Escopo `tasks:write`, como mandar mensagem; um plugin segue o teto dele. |
| POST | `/api/tasks/{id}/questions/{number}/answer` | Responde a uma pergunta que o agent registrou ([`question_create`](mcp.md#question_create)), pelo número dela em `questions` da tarefa: `{option: "A"}` ou `{text}` (a pergunta guarda os primeiros 2000 caracteres; a mensagem leva o texto inteiro). Aceita também `attachments`, `autonomy`, `model`, `effort` e `enter_turn`, como `/messages`; `autonomy` e `model` só com a tarefa parada (409 se ela estiver ocupada). A resposta vai ao agent como mensagem: abre um turno ou entra na fila. Devolve a tarefa. 400 com a opção ou o número inexistentes; 409 se ela não está mais aberta. Só o token mestre. |
| POST | `/api/tasks/{id}/questions/{number}/ignore` | O usuário não vai responder a essa pergunta. Sem corpo. Ela fica com `state: "ignored"` e `ignored_at`, sem `answer`. Com o agent trabalhando, um aviso curto entra no turno pela `queue`, e sai dela se o turno acabar antes; parado, nenhum turno abre. Ignorada a última aberta de uma tarefa parada, `asking` some e [o que esperava por ela segue](../guias/app/tarefa.md#pergunta-sem-parar-o-trabalho). Devolve a tarefa. 400 com um número que não existe; 409 se ela não está mais aberta. Só o token mestre. |
| POST | `/api/tasks/{id}/suggestions/{number}` | O que fazer com uma tarefa que o agent sugeriu ([`suggest_task`](mcp.md#suggest_task)), pelo número dela em `suggestions`: `{action}`, com `start` (abre outra tarefa), `here` (manda o pedido para esta conversa), `save` (cria um item no planejamento do projeto) ou `dismiss`. Devolve a tarefa da conversa, com o id do que nasceu em `task` ou `item` da sugestão. 400 com um número que não existe; 409 se ela já foi resolvida. Só o token mestre. |
| PUT | `/api/tasks/{id}/limit-resume` | Marca a [volta depois do limite do plano](../guias/app/tarefa.md#continuar-quando-o-limite-renovar) só nesta conversa, mesmo com `resume_on_limit` desligado, e devolve a tarefa com `limit_resume.asked: true`. `409` se ela não está parada no limite, é de outra tarefa, terminal ou workflow, ou não há uma renovação pela frente. Só o token mestre. |
| DELETE | `/api/tasks/{id}/limit-resume` | Desmarca a [volta depois do limite do plano](../guias/app/tarefa.md#continuar-quando-o-limite-renovar) e devolve a tarefa, sem `limit_resume`. Só o token mestre. |
| GET | `/api/tasks/{id}/mcp` | Os servidores MCP que a CLI da tarefa carregou: `{servers: [{name, state, error?, tools?}]}`, os que não conectaram primeiro. `state`: `connected`, `connecting`, `failed`, `needs_login` ou `disabled`. Abre a sessão viva, se estiver fechada. Só o token mestre. |
| POST | `/api/tasks/{id}/aside` | Pergunta paralela: `{text}` (até 8000 caracteres). Responde `{answer}` com o contexto da conversa, sem entrar nela nem parar o turno em andamento. Espera a resposta do modelo, até 3 minutos. Só o token mestre. |
| GET | `/api/tasks/{id}/rewind/{seq}` | O que voltar para antes da mensagem de número `seq` faria: `{text, files, files_error}`. `files: null` quando a CLI não desfaz arquivos. Não muda nada. Só o token mestre. |
| POST | `/api/tasks/{id}/rewind/{seq}` | Tira da conversa a mensagem `seq` e tudo o que veio depois. `{files: true}` desfaz também os arquivos (padrão `false`). Responde `{text}`, o texto da mensagem, e grava o evento `rewound`. 409 com um turno em andamento; 400 para a primeira mensagem, com mensagens na fila ou se a CLI não reconhecer a mensagem. Só o token mestre. |
| POST | `/api/tasks/{id}/fork` | Ramifica: abre uma tarefa com uma cópia da conversa e `{text}` como a mensagem seguinte, na mesma pasta. Responde 201 com a tarefa, que leva `fork.task` na `meta`. 409 com um turno em andamento. Só o token mestre. |
| POST | `/api/tasks/{id}/permissions/{request_id}` | Responde as perguntas do agent (`AskUserQuestion`) ([`permission_request`](websocket.md#task_event)): `{decision: "allow" \| "deny", message?, suggestion?, answers?}`. `answers` (pergunta → resposta, cada uma até 2000 caracteres; várias opções juntas por vírgula) só vale em `allow` de uma pergunta e precisa responder todas; `deny` numa pergunta é **Pular** (com `message`, o texto vai ao modelo como resposta escrita). `message` tem até 2000 caracteres; `suggestion` é de quando havia aprovação de ferramentas, e uma pergunta não traz sugestões. 204 com a resposta escrita à CLI; a decisão chega pelo barramento como `permission_decision` (`by: "user"`). 409 com `code: "permission_not_open"` se o pedido já foi decidido (pela resposta, pelo prazo, pela CLI ou pela queda do processo) ou não é desta tarefa; 400 com a combinação ou o índice inválidos; 404 sem a tarefa. Só o token mestre: plugins e tokens com escopo não respondem. |
| POST | `/api/tasks/{id}/background` | Manda para o segundo plano o comando que segura o agent, para ele voltar a responder ([como funciona](../conceitos/ciclo-da-tarefa.md#soltar-o-agent-de-um-comando)). 204 quando a CLI recebeu o pedido. 409 com `code: "task_not_running"` sem turno em andamento; 400 se nenhum comando segura o agent (o Claude Code tem até 5 s para registrar o que acabou de começar), no Antigravity e sem a sessão viva; 404 sem a tarefa. Escopo `tasks:write`. |
| GET | `/api/tasks/{id}/background/{task_id}` | Só token mestre. O comando em segundo plano e o fim da saída dele até agora: `{command, output, cut}`. `task_id` pode ser também o id da chamada (`tool_call`) que ainda segura o agent ([decisão 0086](../contribuir/decisoes/0086-saida-do-comando-que-segura-o-agent.md)). `output` traz até 64 KB, sem as cores do terminal, e `cut` diz que o começo ficou de fora. `command` e `output` são `null` no que a CLI não informa, e também quando o comando já acabou ([decisão 0063](../contribuir/decisoes/0063-ver-o-comando-em-segundo-plano.md)). 409 com `code: "task_not_running"` sem sessão viva; 404 sem a tarefa. |
| POST | `/api/tasks/{id}/background/{task_id}/stop` | Encerra um comando que a CLI da tarefa (Claude Code, Codex ou Antigravity) deixou em segundo plano, pelo `task_id` da lista do evento [`background_tasks`](websocket.md#task_event) (decisão 0032). 204 quando o pedido chegou à sessão viva (a CLI aceita mesmo um id que não existe); o fim chega como `background_tasks` sem o comando. 409 com `code: "task_not_running"` sem sessão viva; 400 com o id vazio ou maior que 200 caracteres; 404 sem a tarefa. Escopo `tasks:write`. |
| POST | `/api/tasks/{id}/attachments?name=` | Guarda um arquivo para anexar a uma mensagem: o corpo é o arquivo e `name`, o nome dele no cliente. Aceita qualquer arquivo não vazio de até 10 MB; o tipo sai do conteúdo, não do `Content-Type`: imagem (PNG, JPEG, GIF, WebP ou AVIF com qualquer extensão; SVG até 5 MB, só com `.svg`), PDF e texto (`text/plain`: UTF-8 sem byte nulo). O resto, inclusive um `.png` que não é imagem ou um `.pdf` que não é PDF, é `application/octet-stream`. Responde 201 com `{name, path, mime}`. O arquivo fica em `<dados>/attachments/<tarefa>/` com o nome `<32 hex>-<nome limpo>` (só letras e números ASCII, `.`, `_` e `-`, sem pasta) e some quando a tarefa é apagada. Só o token mestre. |
| GET | `/api/tasks/{id}/attachments/{name}` | O arquivo de um anexo da tarefa, ou do pedido de uma execução de workflow (com o id dela), com o tipo conferido de novo pelo conteúdo. Texto sai como `text/plain`; `application/octet-stream` sai com `Content-Disposition: attachment` e o nome do arquivo, só para baixar. Sempre com `nosniff` e `Content-Security-Policy: sandbox` (ver [Segurança](../conceitos/seguranca.md#conteúdo-não-confiável)). Só o token mestre. |
| GET | `/api/tasks/{id}/remote-image` | `?url=`: uma imagem `https` que o agent citou numa resposta da tarefa, baixada pelo daemon (endereço público, sem credencial, até 10 MB, tipo pelos bytes; AVIF passa, SVG não). `400` se a URL não está numa mensagem do agent. Só o token mestre. |
| POST | `/api/attachments?name=` | Como `POST /api/tasks/{id}/attachments`, para a primeira mensagem de uma tarefa que ainda vai ser enviada: o `POST /api/tasks` cita o `name` em `attachments`. Fica em `<dados>/attachments/pending/` e some em 24 horas se ninguém usar. Só o token mestre. |
| POST | `/api/tasks/{id}/cancel` | Cancela a tarefa e as subtarefas (`SIGTERM` no grupo, `SIGKILL` após 5 s); as em `waiting` e `blocked`, na hora. 409 se nada da árvore estava ativo. |
| POST | `/api/tasks/{id}/start-now` | Tarefa na fila começa já, sem esperar horário, tarefa anterior, pausa ou vaga (204). Um plugin segue o teto dele, como ao mandar mensagem, e a conversa do Assistente e a orquestração direta são só do token mestre (403). |
| POST | `/api/tasks/{id}/retry` | Reenvia como nova tarefa. |
| POST | `/api/tasks/{id}/promote` | Tira um chat do painel inferior (`chat: true`) e o põe no quadro e nas listas como tarefa comum (**Virar tarefa**). Devolve a tarefa; numa tarefa comum, não muda nada. |
| POST | `/api/tasks/{id}/annotate` | Fixa/desafixa, anota, etiqueta e dá nome à tarefa, e dispensa um plano do agent: `{pinned?, notes?, labels?, title?, dismissed_plan?}`. As anotações não vão para o agent; `labels` substitui a lista, normalizada; `title` (até 120 caracteres) aparece no lugar da primeira linha do pedido, e vazio volta a ela; `dismissed_plan` (até 100 caracteres) é o id que o app dá ao [plano](../guias/app/tarefa.md#plano-do-agent), e vazio volta a mostrá-lo. |
| POST | `/api/tasks/{id}/close` | Conclui (`{closed: true}`) ou reabre a tarefa, gravando `closed_at`; não muda `status`. Com o trabalho em andamento, vale quando ele acabar em `completed`. 409 com a worktree aberta. |
| PUT | `/api/tasks/{id}/meta` | Muda o `meta` da tarefa `{set?: {chave: valor}, unset?: [chave]}` numa operação só e devolve a tarefa (vale com ela rodando). Chave em `set` e em `unset` ao mesmo tempo, ou fora da regra, responde 400. Um token externo não grava no namespace de um plugin instalado; um plugin só no dele, menos a marca de origem `<id>.by` (403). Os namespaces `bot`, `schedule`, `continuous` (só em tarefas antigas), `workflow-run` e `assistant` (quem abriu a tarefa e o que ela alcança) só o daemon e o token mestre gravam, também no envio (403). |
| PUT | `/api/tasks/{id}/source` | Vincula a tarefa a um item da fonte do projeto dela: `{provider, id}`. O título e o endereço são lidos na fonte. Vale com ela rodando; 409 numa execução de item planejado. Só o token mestre. |
| DELETE | `/api/tasks/{id}/source` | Desvincula a tarefa do item, com o mesmo 409. Só o token mestre. |
| POST | `/api/tasks/{id}/related` | Acrescenta um item de referência `{provider, id}`, lido na fonte (até 10, sem repetir). Vincular uma referência troca as duas de lugar. Só o token mestre. |
| DELETE | `/api/tasks/{id}/related?provider=&id=` | Tira um item de referência. Só o token mestre. |
| POST | `/api/tasks/{id}/source/comment` | Comenta `{body}` na issue ou work item de onde a tarefa saiu. |
| POST | `/api/tasks/{id}/open-editor` | Abre a pasta da tarefa (a worktree, se houver) no editor `AV_EDITOR`. |
| POST | `/api/tasks/wait` | `{ids, timeout_secs}` (de 1 a 100 ids; `timeout_secs` padrão 30, até 300): segura a resposta até as tarefas pararem ou o prazo acabar e devolve o estado delas. O `av wait` repete até acabar. |
| GET | `/api/tasks/{id}/brief` | A tarefa em poucas linhas, para quem avisa alguém dela: `{id, agent, agent_label, title, role, prompt, cwd, projects, labels, parent_id, status, failure, cost_usd, summary, branch, waits}`. `title` é a função ou a primeira linha do pedido, `summary` vem em texto simples, sem os painéis, e `projects` são os ids dos projetos cadastrados que contêm a pasta. `waits` é o que ela ainda espera do usuário, `[{kind, id, who, title, text, tool}]`: `kind` é `question`, `permission` ou `approval`, `id` é nulo na pergunta que é a resposta final, e `tool` é a ferramenta ou o tipo da mudança, sem o comando nem os argumentos. |
| GET | `/api/tasks/{id}/deliveries` | As [entregas de subtarefas](../conceitos/ciclo-da-tarefa.md#entregas-de-subtarefas) para a tarefa, da mais antiga à mais nova: `[{id, parent, child, child_turn, state, reason, reason_code, sent_turn, cancelled_by_user, created_at, updated_at}]`. `reason` é texto para ler; `reason_code` diz o motivo a um programa: `parent_failed`, `parent_cancelled`, `no_session`, `worktree_closed`, `cli_missing`, `child_deleted`, `superseded`, `stopped_together`, `cancelled_by_parent` ou `other` (o texto explica), e `null` sem motivo. |
| GET | `/api/tasks/{id}/notes` | Os avisos (`notify_parent`) e [achados](../guias/orquestracao.md#avisos-e-achados-no-meio-do-trabalho) (`report_finding`) que a tarefa recebeu das subtarefas ou mandou a quem a delegou, do mais antigo ao mais novo: `[{id, parent, child, text, urgent, severity?, sibling?, created_at, read_at}]`. `severity` só vem num achado: `high`, `medium` ou `low`. Com `sibling`, é um aviso [entre subtarefas](../guias/orquestracao.md#entre-subtarefas), e `parent` é quem recebe. `read_at` nulo: quem delegou ainda não viu. O barramento avisa com `task_note` (`{parent, child}`). |
| GET | `/api/tasks/{id}/watches` | As [esperas](../guias/orquestracao.md#esperar-algo-que-não-foi-delegado) abertas da conversa, da mais antiga à mais nova: `[{id, waiter, target, service, workflow, pull, title, state, outcome, deadline, reason, created_at, updated_at}]`. `state` é `waiting`, `ready` (aconteceu, e o aviso espera a vez), `sending` ou `held` (não deu para abrir o turno, e `reason` diz por quê). `outcome` é `finished`, `failed`, `cancelled`, `question`, `deleted`, `expired` ou, com `service`, `exited` (o serviço caiu; `target` é a execução dele), e `null` enquanto nada aconteceu. Com `workflow`, `target` é a execução. `pull` é o endereço do pull request, quando a espera é pelos checks dele, ou `null`. O barramento avisa com `task_watches` (`{task_id}`). |
| DELETE | `/api/tasks/{id}/watches/{watch}` | Retira uma espera e devolve as que ficaram; 409 se ela não está mais aberta. |
| POST | `/api/tasks/{id}/deliveries/retry` | Solta as entregas retidas (`held`), tenta de novo e devolve a lista; 409 com a CLI aberta. Só o token mestre. |
| POST | `/api/tasks/cancel-all` | Cancela tudo o que não terminou (`queued`, `running`, `waiting` e `blocked`) `{project?}`, inclusive as subtarefas de uma tarefa que já terminou, que fica como está. O projeto de uma subtarefa é o da raiz. → `{cancelled}`, em quantas árvores algo parou. |
| POST | `/api/tasks/prune` | Apaga as tarefas do usuário encerradas há mais de `days` dias, com subtarefas, eventos e worktrees. Corpo `{days, include_review?, dry_run?}` → `{tasks, subtasks, skipped, dry_run, freed_bytes}` (`freed_bytes`: quanto o arquivo do banco encolheu). |

#### Corpo de `POST /api/tasks`

Só `agent`, `prompt` e `cwd` são obrigatórios.

```json
{
  "agent": "claude_code",
  "prompt": "rode os testes e corrija o que falhar",
  "cwd": "/home/eu/projetos/api",
  "role": "implementador",
  "model": "sonnet",
  "effort": "high",
  "autonomy": "edit",
  "isolated": true,
  "preset_id": null,
  "after": null,
  "start_at": "2026-11-28T08:00:00Z",
  "repeat_daily": false,
  "auto_retry": 1,
  "review_with": null,
  "criteria": ["os testes passam"],
  "timeout_secs": 1800
}
```

| Campo | Descrição |
| ----- | --------- |
| `agent`, `prompt`, `cwd` | CLI (`claude_code`, `codex`, `omp`), pedido e pasta de trabalho. |
| `role` | Função atribuída ao agent (ex.: "revisor"). |
| `model`, `effort` | Modelo e esforço de raciocínio. Ausentes ou `null`, saem do preset ou dos [padrões de execução](#padroes-de-execucao); texto vazio (`""`) é o padrão da CLI. |
| `autonomy` | Nível de autonomia (ver [Autonomia](autonomia.md)). |
| `isolated` | Roda numa worktree e branch próprias (ver [Worktrees](../conceitos/worktrees.md)). |
| `base_branch` | Com `isolated`, a [branch de partida](../conceitos/worktrees.md#escolher-a-branch-de-partida) da worktree, para onde o trabalho volta: `main` ou `origin/x`. Também vale o SHA inteiro de um commit, e aí o trabalho volta para a branch aberta na pasta. Ausente, o `HEAD` da pasta. 400 se não existe. |
| `source` | Issue ou work item de onde a tarefa saiu. |
| `preset_id` | Com ele, a função, as instruções e os presets para os quais pode delegar vêm do preset, copiados no envio. |
| `instructions`, `delegates_to` | Instruções de sistema e presets para os quais pode delegar (ausente: livre; lista vazia: não delega). Normalmente vêm do preset. |
| `after` | Só começa quando aquela tarefa terminar bem (`review` ou `completed`); é cancelada se ela falhar ou for cancelada. |
| `start_at` | RFC 3339, até 31 dias à frente: espera na fila até o horário. |
| `repeat_daily` | Com `start_at`: ao começar, agenda a próxima para o mesmo horário do dia seguinte. |
| `auto_retry` | Quantas vezes reenviar sozinha se falhar (até 3). |
| `review_with` | Preset que revisa o diff da worktree quando a tarefa conclui (vira uma subtarefa na mesma worktree). |
| `criteria` | Critérios de aceite: vão para as instruções do agent e para a revisão automática. |
| `timeout_secs` | Tempo máximo de cada turno; passado, a CLI é encerrada e a tarefa falha. |
| `chat` | Conversa solta: as listas, as contagens e o CSV só a trazem com o filtro `chat`. As subtarefas que ela delega nascem com a marca, e `POST /api/tasks/{id}/promote` tira a marca da árvore inteira. |
| `chat_kind` | De onde veio o chat: `panel` (padrão), `help` ou `planning`. |
| `account` | Conta do Claude Code que roda a tarefa (nome da pasta de configuração, como `claude-work`). Ausente, o daemon escolhe ([regra](../guias/app/contas.md#com-que-conta-uma-tarefa-roda)) e grava o nome; a conta fora da lista é recusada. A tarefa traz em `chosen_by` (`{model, effort, account?}`) de onde saiu cada escolha: `request`, `parent`, `preset`, `project`, `defaults` ou `cli`. |
| `connections`, `skills` | Nomes das [conexões e skills](../guias/conexoes.md) que a tarefa recebe pelo MCP do daemon. Ausentes, o envio junta as que valem em toda tarefa, as do projeto e as do preset; uma lista vale como veio (o Delegar liga e desliga), e um nome que não existe responde 404 (`connection_not_found` ou `skill_not_found`). A tarefa guarda a lista resolvida. Mandar uma lista é só do token mestre: outro token recebe 403 (ver [Segurança](../conceitos/seguranca.md)), e o mesmo vale para as listas de projetos e presets. |
| `meta` | Fora do `TaskSpec`, só no envio: mapa inicial de textos para quem automatiza (até 20 chaves `namespace.nome` em `[a-z0-9._-]`, até 64 bytes; valores até 1024 bytes). O agent não vê. Ver [Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md#campos-do-usuário). |
| `client_ref` | Fora do `TaskSpec`, só no envio: referência do cliente (1 a 128 caracteres, `[A-Za-z0-9._:-]`) que torna o envio idempotente. Fica só na tarefa enviada (reenvio e subtarefas não copiam). Os prefixos `bot:`, `schedule:`, `continuous:` e `workflow-run:` (sem diferenciar maiúsculas) são do daemon, das execuções dos bots, dos agendamentos e dos passos de workflow (`continuous:` é de tarefas antigas, do trabalho contínuo que saiu do app): `400` aqui e em `/api/bots/{id}/run`. |
| `attachments` | Fora do `TaskSpec`, só no envio: nomes de arquivos guardados antes por `POST /api/attachments`, que vão na primeira mensagem. Passam para a pasta de anexos da tarefa no envio (cada uma serve uma vez). Só o token mestre (403). |

### Worktree e revisão

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/tasks/{id}/review` | Diff da worktree da tarefa: arquivos, patch e branch de destino. Aceita `?scope=last_turn` para limitar ao último turno (quando há fotografia da árvore no início do turno). 409 com `code: "start_unknown"`, como em `/patch`, `/base` e na publicação do pull request, se não dá para saber [de que commit a branch parte](../conceitos/worktrees.md#de-onde-a-branch-parte). |
| GET | `/api/tasks/{id}/patch` | O diff inteiro da worktree (ou do merge) em formato unificado, como anexo `.patch`. |
| POST | `/api/tasks/{id}/worktree/merge` | Mescla na branch de partida (`worktree.target`) ou, sem ela, na atual do projeto, e remove a worktree (409 em conflito). Se a pasta ou a branch não puder sair agora, a tarefa volta mesclada, com `worktree.cleanup_pending: true`, e o daemon tenta de novo. O descarte faz o mesmo. |
| POST | `/api/tasks/{id}/worktree/discard` | Apaga a worktree e a branch da tarefa. |
| GET | `/api/tasks/{id}/review-checks` | O que os plugins com [`review_checks`](provedores.md#conferência-das-mudanças) acharam no diff: `{checks: [{provider, label, summary?, findings, error?}]}`, vazio sem nenhum. `?refresh=true` pergunta de novo. Só do token mestre. |
| GET | `/api/tasks/{id}/pull` | `{pull}`: o pull request da tarefa, como o daemon o viu por último, sem consultar o serviço. `null` sem nenhum. |
| POST | `/api/tasks/{id}/pull` | Abre o [pull request](../conceitos/worktrees.md#abrir-um-pull-request) com o que a worktree mudou ou, se ele já existe, publica um commit novo nele, com o [texto padrão](../conceitos/worktrees.md#o-texto-do-pull-request). Corpo opcional `{rebuild?, title?, body?}`: `title` (até 200 caracteres) vai no PR e no commit, e `body` (até 60.000) é a descrição, vazia para nenhuma. Num PR já aberto, sem os dois o texto do serviço fica como está; com eles, é trocado se ninguém o editou lá, senão 409 sem publicar nada. Devolve a tarefa, com `pull: {url, number, owner, repo, branch, commit, base?, linked?, state, checks?, published_at, checked_at?}`. 400 sem worktree aberta, sem mudança ou sem um provedor de `pulls` para o repositório; 409 se já existe um PR candidato sem vínculo, se o commit de partida não está no serviço ou se o PR já foi encerrado; 409 com `code: "publish_warn"` se a branch tem commits que não saíram daqui ou se a worktree passou a partir de outro commit desde a última publicação, e com `rebuild: true` ela é refeita a partir do commit de partida, sem esses commits. Só com o token mestre. |
| GET | `/api/tasks/{id}/pull/text` | O título e a descrição para revisar: `{number, title, body, template, suggested}`. Sem PR, os que sairiam agora, com `template: true` se a descrição traz o modelo do repositório. Com o PR aberto, os que estão no serviço e, em `suggested`, a descrição que a tarefa daria agora. Não grava. 400 se o provedor não edita o texto. Só com o token mestre. |
| PUT | `/api/tasks/{id}/pull/text` | Troca o texto do PR aberto, sem publicar commits: `{title?, body?, seen: {title, body}}`, com o texto lido em `seen`. O que não vem fica como está. Devolve a tarefa. 409 se o texto do serviço já não é `seen`, se o PR foi encerrado ou com um turno em andamento. Só com o token mestre. |
| GET | `/api/tasks/{id}/pull/candidates` | Lista os PRs abertos na branch da worktree e na branch calculada para a publicação. Devolve uma lista de objetos no formato de `pull`, sem gravar. Só com o token mestre. |
| POST | `/api/tasks/{id}/pull/link` | Vincula um PR aberto do mesmo repositório pelo número ou URL, com `{"reference":"#42"}`. Aceita tarefa sem PR ou com PR fechado, em repouso e com worktree ativa. Devolve a tarefa sem publicar mudanças. O campo `pull.linked` vale `true` até a primeira publicação. Só com o token mestre. |
| POST | `/api/tasks/{id}/pull/refresh` | Consulta agora o estado (`open`, `merged`, `closed`) e os checks do PR (`checks: {passed, failed, pending, failing: [{name, url?}]}`) e devolve a tarefa. Com um turno em andamento, devolve a tarefa sem gravar. Só com o token mestre. |
| POST | `/api/tasks/{id}/pull/fix` | Consulta o PR e manda ao agent, na conversa, os checks que falharam; devolve a tarefa com o turno aberto. 400 se nenhum check falhou; 409 com o PR encerrado. Só com o token mestre. |
| PUT | `/api/tasks/{id}/links` | Vincula à conversa um pull request ou uma issue de um provedor (`{"url": "https://github.com/dono/repo/pull/42", "linked": true}`) ou o tira (`linked: false`; a detecção não o traz de volta). Para tirar também vale `{"target": {"kind", "host", "owner", "repo", "number"}, "linked": false}`, que funciona com o plugin do provedor desligado. Devolve a tarefa, com a lista em `links`. 400 se o endereço não for de um PR ou de uma issue. Só com o token mestre. |
| POST | `/api/tasks/{id}/links/refresh` | Consulta agora os vínculos (título, estado, checks, o que falta para mesclar em `standing` e o tamanho em `size`) e devolve a tarefa. Só com o token mestre. |
| PUT, POST | `/api/tasks/{id}/github-links`, `/api/tasks/{id}/github-links/refresh` | Os nomes antigos das duas rotas acima. Na resposta, a lista vem em `links`. |
| GET | `/api/worktrees` | Worktrees abertas `{open: [{task, size_bytes, size_partial}], orphans: [pasta]}`. `task.worktree.delivery` (`{pull: {number, url}, commits, files, head, turns, at}`) só existe quando [há um PR mesclado com o trabalho dela](../conceitos/worktrees.md#quando-o-pull-request-é-mesclado): com `commits` e `files` em 0, ela está entregue desde `at`; senão, é o que ficou de fora. |
| GET | `/api/worktrees/checks` | O que o merge de cada worktree aberta (as 50 mais novas) encontraria agora, simulado sem gravar nada: `[{task_id, repo, check, error}]`, com `check` = `{paths, files, additions, deletions, target_branch, conflicts, local_changes}` ou `null` e o motivo em `error`. Só o token mestre. |
| GET | `/api/worktrees/triage` | O [Coveiro](../guias/app/revisao.md#coveiro-o-que-já-morreu): o que há em cada worktree em revisão, lido sem gravar nada: `{items: [{task, fate, reason, facts, error, planned, preselect, discardable, stamp, opinion}], patches}`. `fate`: `unchanged`, `merged`, `likely`, `doubtful`, `lost` (sem a pasta), `gone` (sem a pasta e sem a branch), `delivered` ou `busy`. `facts`: `{folder, branch, commits, uncommitted, files, new_files, removed_files, additions, deletions, into, in_main, proof, similarity, ignored, ignored_more}`, com os nomes dos arquivos ignorados só dela em `ignored`. `opinion`, o último laudo: `{task_id, status, verdict, text, stale, at}`, com `verdict` `merged`, `superseded`, `stands`, `unknown` ou `null`. `patches`: a pasta das cópias. |
| POST | `/api/worktrees/triage/discard` | Descarta as marcadas, `{picks: [{id, stamp}]}` (até 500), com o `stamp` que a triagem deu. Cada uma é examinada de novo e copiada num `.patch` antes. Responde `200` com `[{id, error, patch}]`, na ordem do pedido: `error` diz por que ela ficou, e `patch` é o caminho da cópia (`null` se não havia o que copiar). Com os dois, a worktree já saiu e só a gravação na tarefa falhou: a cópia fica, e a triagem seguinte mostra a tarefa como `gone`. |
| POST | `/api/worktrees/triage/opinions` | Pede a um agent o laudo de até 10 tarefas `likely` ou `doubtful`: `{ids, level}`, com `level` `light` ou `standard`. Abre uma tarefa só de leitura por laudo e as devolve. Uma que não pode ter laudo recusa o pedido inteiro. Gasta do plano. Só o token mestre. |

### Arquivos da tarefa

Regras de caminho e limites em [Arquivos da tarefa](../guias/arquivos-da-tarefa.md).

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/tasks/{id}/file-image?path=` | Imagem da pasta da tarefa (PNG, JPEG, GIF, WebP, AVIF ou SVG, até 10 MiB; SVG até 5 MiB), só com o token mestre. Com `attachments=true`, o caminho parte da pasta de anexos da tarefa. |
| GET | `/api/tasks/{id}/files?path=` | Lista uma pasta da tarefa como `{entries: [{name, directory}], truncated}`; caminho vazio lista a raiz. |
| GET | `/api/tasks/{id}/file?path=` | Lê um arquivo de texto de até 5 MiB como `{text, revision, large?}`. `revision` identifica essa versão do arquivo. `large: true` avisa que ele passa do que o `PUT` grava. |
| PUT | `/api/tasks/{id}/file?path=` | Grava um arquivo de texto de até 256 KiB: `{text, revision}`, com a `revision` lida. Devolve a nova, em `{revision}`. `409` se o arquivo mudou ou saiu do disco. Sem `revision`, cria o arquivo, e `409` se ele já existe. |
| GET | `/api/tasks/{id}/base?path=` | Texto do arquivo no commit de partida da worktree (`null` se não existia), para o diff do editor. |

## Projetos

Arquivo: `crates/daemon/src/routes/projects.rs` (mais arquivos, editor, integrações em
`lib.rs`).

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/workspaces` | Espaços com os IDs dos membros em `projects`, dos que herdam padrões em `primary_for` e a revisão em `revision`. |
| POST | `/api/workspaces` | Cria um espaço com `name` e, opcionalmente, projetos e configurações. `shared_folders` vem desligado e inclui as pastas dos demais projetos nas tarefas novas. Só o token mestre altera essa opção, vínculos, conexões e skills. |
| PUT | `/api/workspaces/{id}` | Substitui a configuração e os membros com a revisão lida. `primary_for` é calculado pelo daemon. |
| POST | `/api/workspaces/{id}/chats` | Só o token mestre. Abre uma conversa no espaço ([ADR 0056](../contribuir/decisoes/0056-conversa-no-espaco-de-trabalho.md)): `{ prompt, agent, cwd, autonomy, model?, effort?, account?, attachments? }`, com `cwd` igual à pasta de um projeto do espaço. As pastas dos outros projetos e o mapa do espaço (projeto, pasta, branch e instruções) saem do cadastro, nunca do pedido. Devolve `201` com a tarefa (`chat: true`, `meta` `workspace.id`). |
| POST | `/api/workspaces/import` | Só o token mestre. Lê o `.code-workspace` do VS Code em `{path}`, cadastra as pastas que ainda não são projetos e cria o espaço com o nome do arquivo. Se já existe um com esse nome, só acrescenta os projetos. Devolve `{workspace, added, missing}`: os projetos cadastrados agora e as pastas que não existem nesta máquina. 400 se o arquivo não vale ou nenhuma pasta existe. |
| POST | `/api/workspaces/{id}/export` | Só o token mestre. Grava o espaço num `.code-workspace` e devolve `{path}`. O corpo é `{path, overwrite?}`, com o arquivo ou uma pasta existente, onde ele leva o nome do espaço. 409 se o arquivo existe; com `overwrite`, troca só `folders` e mantém o resto, sem os comentários. |
| DELETE | `/api/workspaces/{id}` | Só o token mestre. Remove o espaço e seus vínculos, preservando os projetos. |
| PUT | `/api/projects/{id}/workspace-source` | Só o token mestre. Corpo JSON com o UUID de um espaço vinculado (string) ou `null` para usar somente o projeto. |
| GET | `/api/projects` | Projetos cadastrados. `origin` (`{url, recent, fetched_at}`) só existe nos que o agent-vision clonou. |
| POST | `/api/projects` | Cadastra `{path, name?}` (409 se já existe). |
| POST | `/api/projects/clone` | [Clona](../guias/app/projeto.md#clonar-do-git) `{url, name?, branch?, recent?, into?}` e cadastra o projeto, num [job](#jobs) `projects.clone` (`202`); o `result` é `{project_id, path}`. `recent` traz só os commits recentes. `into` é uma pasta existente e exige o token mestre. 400 se o endereço, o nome ou a branch não valem; 403 se o servidor não está em `AV_CLONE_HOSTS` (menos para o mestre); 409 se a pasta de destino já existe. |
| POST | `/api/projects/{id}/fetch` | Traz as novidades do remoto para um projeto clonado, num [job](#jobs) `projects.fetch` (`202`). O `result` é `{branch, updated, kept, ahead, behind}`; `kept` diz por que a branch atual não avançou: `local_changes`, `diverged`, `busy` ou `no_upstream`. 400 se o projeto não foi clonado pelo agent-vision. |
| GET | `/api/projects/browse` | Subpastas de uma pasta do host, para escolher o caminho de um projeto novo no navegador: `?path=` (vazio ou ausente é a pasta pessoal; `~` é expandido). Devolve `{path, parent, dirs: [{name, path}], workspaces: [{name, path}]}`, só com nomes: as pastas, sem as ocultas, e os `.code-workspace` do VS Code. Não lê arquivos. Só o token mestre. |
| GET | `/api/projects/discover` | Projetos dentro de uma pasta do host, até oito níveis, para cadastrar vários de uma vez: `?path=` (obrigatório; `~` é expandido). Devolve `{path, projects: [{name, path, git}], truncated}`; `git` é `false` na pasta que só tem manifesto (`package.json`, `pom.xml`, `pyproject.toml`...), e `truncated` diz que a busca parou num limite. A lista vem vazia quando a própria pasta é o projeto. Não segue links nem entra em pastas ocultas, de dependências ou de build. Só o token mestre. |
| PUT | `/api/projects/{id}` | Muda `{name?, instructions?, defaults?, connections?, skills?}`. `defaults`: `{agent?, preset_id?, autonomy?, isolated?, account?}`. As instruções vão para toda tarefa nova do projeto. `connections` e `skills` são nomes das [conexões e skills](../guias/conexoes.md) que toda tarefa do projeto recebe, e as sessões do terminal abertas na pasta dele. `connections` e `skills` exigem o token mestre. |
| DELETE | `/api/projects/{id}` | Remove o projeto da lista (e apaga os serviços dele). Com `?files=true`, só do token mestre, apaga também a pasta que o agent-vision clonou; 409 se nela houver trabalho que o remoto não tem, uma tarefa em andamento ou worktrees abertas. |
| POST | `/api/projects/{id}/pause` | `{paused}`: pausado, as tarefas novas do usuário no projeto esperam na fila; as que rodam seguem. |
| PUT | `/api/projects/{id}/check` | `{check, command?}`: a suíte que confere as entregas do projeto (`cargo`, `python`, `go`, `node` ou `custom`, com o comando em `command`; `null` desliga). Só o token mestre, porque a suíte executa código do projeto. Ver [Verificação da entrega](../guias/app/backlog.md#verificação-da-entrega). |
| POST | `/api/projects/{id}/context` | Só o token mestre. `{refs: [{kind: "task", id} \| {kind: "git"} \| {kind: "project_file", projectId, path} \| {kind: "work_item", provider, id} \| {kind: "pull", number} \| {kind: "plugin_item", provider, id}], task_id?}` → `{items: [{text}]}` na ordem dos `refs` (1 a 5, sem repetir). `task`: título, estado, pedido e resposta final de uma tarefa ou chat do mesmo projeto, nunca a de destino. `git`: branch, último commit e caminhos alterados, sem conteúdo, da pasta da tarefa de destino (a worktree, se isolada) ou do projeto. `project_file`: arquivo de texto relativo à raiz do projeto de origem, sem links nem projetos aninhados. A origem e o destino devem compartilhar um espaço diretamente a cada leitura. `work_item`, `pull` e `plugin_item` são lidos no serviço, pelo login do usuário. Cada texto passa pelo filtro de segredos e fica em até 3000 caracteres (8000 nos três lidos num serviço). Um pedido inválido falha por inteiro (`400` para escopo de projeto ou limites, `404` para IDs ausentes, `422` para formato inválido). |
| GET | `/api/projects/{id}/commands?agent=` | `{commands: [{name, skill, description?}]}`: os comandos de barra que a CLI `agent` disse ter neste projeto, na conversa mais recente que os trouxe, entre as dez últimas. Vazio sem nenhuma. Só do token mestre. |
| GET | `/api/projects/{id}/context-items?provider=&q=` | `{items: [{id, title, detail?}]}`: o que o plugin `provider` oferece ao `@` ([`context_items`](provedores.md#itens-para-o-)). 400 se ele não atende o projeto. Só do token mestre. |
| GET | `/api/projects/{id}/git` | Branch, último commit, mudanças locais e distância do upstream (`null` fora de um repositório). |
| GET | `/api/projects/{id}/branches` | As branches de onde uma worktree pode partir, da que mudou por último para a mais antiga (até 300): `[{name, remote, time}]` (`null` fora de um repositório). Sem as `av/` e sem a remota que já tem uma local. |
| GET | `/api/projects/{id}/pulls` | `{pulls}`: os pull requests do repositório do projeto, pelo [provedor](provedores.md#pull-requests) dele, os mexidos por último primeiro (até 30), sem os checks. `?state=merged` traz os mesclados. 400 se nenhum plugin ligado atende o repositório. |
| GET | `/api/projects/{id}/pulls/{number}` | `{pull}`: um deles, com `checks`, `standing` e `size` quando o serviço diz. |
| GET | `/api/projects/{id}/changes` | Diff da pasta do projeto contra o HEAD (com arquivos novos), no formato de `/api/tasks/{id}/review` (`null` fora de um repositório). |
| GET | `/api/projects/{id}/commits?limit=` | Commits recentes da branch atual (`limit` padrão 30), cada um com a tarefa que o mesclou (`task`), ou `null` fora do git. |
| GET | `/api/projects/{id}/commits/{commit}` | Um commit, pelo hash inteiro: `{id, parents, message, author, email, time, files: [{path, status}], truncated}`. Os arquivos são os que mudaram desde o primeiro pai, dentro da pasta do projeto e sem o texto; `status` pode ser também `renamed`. |
| GET | `/api/projects/{id}/history` | O histórico como grafo, do mais novo ao mais velho: `{tips, branch, head, upstream, base, commits, more}` (`null` fora do git). Cada commit traz `parents` e `refs` (`{name, kind}`, com `kind` `branch`, `remote` ou `tag`). Parte da branch atual, da remota dela (`upstream`) e da principal do remoto (`base`); `?all=true` parte de todas. `limit` vai de 1 a 2.000 (padrão 100). Com `known=<tips>` da resposta anterior, `commits` vem `null` se nada mudou. |
| GET | `/api/projects/{id}/base?path=` | Texto do arquivo no HEAD do projeto (`null` se não existia). |
| GET | `/api/projects/{id}/file-index` | Caminhos dos arquivos do projeto para o `@arquivo` do prompt `{files, truncated}` (até 50.000). |
| GET | `/api/projects/{id}/files?path=` | Lista uma pasta do projeto, como `/api/tasks/{id}/files`. |
| GET | `/api/projects/{id}/file?path=` | Lê um arquivo do projeto, como `/api/tasks/{id}/file`. |
| GET | `/api/projects/{id}/file-image?path=` | Imagem da pasta do projeto, como `/api/tasks/{id}/file-image`. |
| PUT | `/api/projects/{id}/file?path=` | Grava um arquivo do projeto, como `/api/tasks/{id}/file`. |
| POST | `/api/projects/{id}/search` | Pesquisa nos arquivos que o git não ignora: `{search: {text, regex, match_case, whole_word, include, exclude}, replacement?: {text, preserve_case}}`. Só `text` é obrigatório; `include` e `exclude` são padrões separados por vírgula. Devolve `{files: [{path, revision, matches: [{line, before, hit, after, replaced?}]}], truncated, skipped}`, com `replaced` se veio `replacement` e até 2.000 ocorrências. `400` numa expressão inválida. |
| POST | `/api/projects/{id}/replace` | Substitui ocorrências de uma pesquisa: `{search, replacement, files: [{path, revision, matches}]}`, com a `revision` da pesquisa e, em `matches`, a posição de cada ocorrência na lista do arquivo, a partir de 0. Devolve `{files, matches, failed: [{path, error}]}`: o arquivo que mudou desde a pesquisa fica em `failed`, sem alteração. |
| GET | `/api/projects/{id}/file-status` | Estado de cada arquivo mudado desde o HEAD, com caminhos relativos ao projeto e sem o texto: `{git, files: [{path, status}], truncated}`. `status`: `modified`, `added`, `untracked`, `deleted` ou `conflicted`. Fora de um repositório, `git` é `false`. |
| POST | `/api/projects/{id}/entries` | Cria um arquivo vazio ou uma pasta: `{path, directory}`. As pastas do caminho que faltam são criadas. `409` se o nome já existe. |
| PUT | `/api/projects/{id}/entries` | Renomeia ou move dentro do projeto: `{from, to}`. Nunca troca o que já existe (`409`). |
| POST | `/api/projects/{id}/entries/trash` | Manda um arquivo ou pasta para a lixeira do sistema: `{path}`. Se a lixeira falhar, nada é apagado (`500`). As três rotas recusam links, o `.git` e caminhos que saem do projeto. |
| POST | `/api/projects/{id}/open-editor` | Abre a pasta do projeto no editor `AV_EDITOR`. Com `?path=`, abre também esse arquivo do projeto. |

### Planejamento

As rotas de planejamento exigem o token mestre. O backlog local não é o catálogo de itens das
integrações. Ver [ADR 0016](../contribuir/decisoes/0016-planejamento-e-execucao-de-tarefas.md).

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET, POST | `/api/plans/{id}` | Só token mestre. O ID é o da execução coordenadora. GET devolve versão, política, itens, responsáveis, custos, prova, histórico, até 50 atribuições e intervenções em `steps` (`at`, `action`, `item`, `agent` com o ID da execução) e próxima ação. `outcomes` traz os desfechos registrados das tarefas do plano (`at`, `item`, `event`, `agent`, `execution`; `event` é `delivered`, `accepted`, `changes`, `reopened`, `check_passed`, `check_failed`, `review_approved` ou `review_changes`). `decisions` reúne as pendências simultâneas, `stages` informa a etapa da entrega por item, `reviews` traz por item a ficha da última revisão (`{reviewer, form: {approved, findings, checked}}`), `finish_runs` o estado de cada etapa final do perfil e `verifying` indica teste em execução. Em `tasks`, `tool` traz nome e início da chamada identificada mais recente ainda aberta entre os últimos 64 eventos do turno. O bloqueio `pending_merge` impede o aceite antes da integração. POST recebe `{version, action, value?}` e devolve o estado atualizado. Ações sem valor são `pause`, `resume` e `cancel`. Use `redirect` com a mensagem e `check` com a [suíte autorizada](../guias/app/backlog.md#verificação-integrada). Em conflito (409), releia antes de decidir. |
| GET, POST | `/api/orchestration/profiles` | Só token mestre. [Perfis de orquestração](../contribuir/decisoes/0046-perfis-e-etapas-de-orquestracao.md). GET lista os embutidos (`builtin: true`) e os seus: `[{id, name, description, builtin, isolated, max_parallel, retries, corrections, per_task, on_finish}]`. POST cria ou, com o `id` de um perfil seu, substitui: `{id?, name, description?, isolated?, max_parallel?, retries?, corrections?, per_task?, on_finish?}`. As etapas são `{id, label, kind, gate?, on_failure?}`, com `kind.type` `implement`, `review`, `human_review`, `integrate`, `bot` (`bot_id`, `prompt?`) ou `preset` (`preset_id`, `prompt`), `gate` `auto` ou `ask` e `on_failure` `block`, `retry` ou `skip`. Até 32 perfis seus e 12 etapas por lista. |
| DELETE | `/api/orchestration/profiles/{id}` | Só token mestre. Apaga um perfil seu. 400 se ele for embutido ou não existir. |
| GET | `/api/work` | Planejamento de todos os projetos: `{items, executions, links}`, com `executions` em `[{execution_id, item_id}]` (auxiliares valem pela execução raiz) e `links`, os vínculos com a fonte externa, em `[{item_id, provider, item, url}]`. Alimenta o [quadro](../contribuir/decisoes/0024-quadro-plano-trabalho-e-execucoes.md) e o caminho épico › feature › tarefa nas telas fora do backlog. |
| GET, POST | `/api/projects/{project_id}/work` | Lista ou cria item (`kind`: `epic`, `feature` ou `task`; `title`, `description?`, `parent_id?`, `criteria?`, `dependencies?`, `review_required?`, `integration_required?`). O item tem `status`, `execution_id`, `note`, `evidence`, `accepted_at`, `revision` e, quando não pode receber execução agora, `blocked` com o motivo: `accepted`, `in_review`, `active`, `pending_merge`, `dependencies` ou `no_pending_tasks`. Aceito, traz `accepted_by` (`user` ou `auto`, ausente nos aceites antigos); `integrated: true` diz que o daemon já mesclou a execução de um item com `integration_required`, e o aceite dispensa a confirmação `integrated`. |
| GET | `/api/projects/{project_id}/work/{id}/prompt` | O prompt com que o item é executado: `{prompt}`. `lang` (`pt`, o padrão, ou `en`) escolhe o idioma dos rótulos. |
| GET, PUT | `/api/projects/{project_id}/work/{id}` | Lê ou substitui os campos editáveis do item, sem mudar o tipo. Em `POST /api/tasks`, `work_id` atribui a execução a um item planejado (só token mestre), com 409 se a feature ou o épico não tem tarefa pendente; com `prompt` vazio, vale o do item; sem `source` no pedido, a origem vem do vínculo externo do item. |
| POST | `/api/projects/{project_id}/work/import` | Traz um item da fonte: `{provider, item, kind?, parent_id?, adopt?}` (sem `kind`, vale a política ou o padrão do tipo) → o item criado, com o título e a descrição de lá, sem critérios, já vinculado na mesma transação. Nada é escrito na fonte. 400 se o pai não existe no projeto ou não é do nível certo; 404 se a fonte não tem o item; 409 se ele já está vinculado a um item de qualquer projeto. Com `adopt` (o id de uma tarefa), o item nasce **em revisão**, com ela como execução responsável: precisa ser uma tarefa principal, terminada bem, que saiu deste item neste projeto e não responde por outro (409), e o nível precisa ser `task` (400). |
| POST | `/api/projects/{project_id}/work/{id}/transition` | Envia `{action, integrated?}`; ação `accept`, `reopen` ou `request_changes`. |
| GET, PUT | `/api/projects/{project_id}/work/policies` | Lista ou substitui políticas de sincronização de estado por provedor: `[{provider, mode, direction, authority, states, import?}]`. O padrão é manual. `import` diz o nível (`epic`, `feature` ou `task`) em que cada tipo da fonte é trazido (até 50 tipos). |
| GET, PUT, DELETE, POST | `/api/projects/{project_id}/work/{id}/external` | Lê, vincula (`{provider, item}`), desvincula ou sincroniza o item remoto. Vincular um externo que já é de outro item responde 409. Na sincronização manual, `direction` opcional escolhe `inbound`, `outbound` ou `both`. |

O `POST` e o `PUT` aceitam também `children`, uma lista opcional de novos itens a criar com o
item do pedido. Cada filho usa `{kind, title, description?, criteria?, children?}`. Um épico aceita
features, e uma feature aceita tarefas; tarefas não aceitam filhos. São permitidos até 100 novos
descendentes por pedido. O `PUT` não substitui os filhos que já existem. A gravação é atômica, e a
resposta continua sendo apenas o item raiz. Nenhuma execução é disparada.

## Sessões locais e comunicação entre agents

Arquivo: `crates/daemon/src/routes/sessions.rs`. Só as sessões dentro dos projetos cadastrados são
lidas, e sempre só leitura.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/sessions` | Sessões locais das CLIs dentro dos projetos cadastrados: `{sessions, unreadable}`. `task_id` é a tarefa do av dona da sessão (a sessão da tarefa ou uma descendente dela), ou `null`. |
| GET | `/api/sessions/search?q=&limit=&project=` | O escopo de `project` é o mesmo das tarefas e se aplica antes do limite. Busca de texto nas sessões locais (títulos, mensagens e nomes de ferramentas; sem diferenciar maiúsculas e acentos, todas as palavras): `[{session, snippets}]`, mais recentes primeiro, com até 3 trechos e o que casou entre `\u0002` e `\u0003`. `limit` padrão 30, máximo 200. |
| GET | `/api/sessions/stats` | Estatísticas das sessões já indexadas: modelos, tokens, custo (informado ou estimado), equivalente em API, plano, mensagens, ferramentas e erros. |
| GET | `/api/sessions/active?minutes=` | Sessões observadas pelos hooks ou cujo arquivo mudou nos últimos N minutos (padrão 5). Detalhes [abaixo](#apisessionsactive). |
| POST | `/api/sessions/hook` | Só token mestre. Recebe `{agent, event, session_id, cwd, background_subagents?}` do hook local. `event` é `start`, `prompt`, `stop` ou `end`. Responde 204 após tratar o evento. |
| POST | `/api/sessions/scan` | Indexa as sessões locais agora, num [job](#jobs) `sessions.scan` (`202`); o `result` é `{files, updated}`. |
| GET | `/api/sessions/folders` | Só token mestre. Pastas onde as CLIs têm sessões e que ainda não são projetos (fora as worktrees, a pasta temporária e a casa do usuário), para o assistente de configuração sugerir: `[{path, agents, last_used_at}]`, as mais recentes primeiro, no máximo 12. Só o caminho, as CLIs e a data da última sessão; nada do conteúdo. Subpasta de um repositório git entra na raiz dele. |
| GET | `/api/sessions/{agent}/{id}` | Conversa de uma sessão local (mensagens, raciocínio e ferramentas). |
| GET | `/api/sessions/{agent}/{id}/stats` | As mesmas estatísticas de `/api/sessions/stats` para uma sessão; 404 se ainda não foi indexada. |
| GET | `/api/sessions/{agent}/{id}/info` | Dados de uma sessão indexada no formato da lista, com `parent`. Abre as sessões filhas (subagents, teammates, workers), que `/api/sessions` não mostra; 404 se ainda não foi indexada. |
| POST | `/api/sessions/{agent}/{id}/continue` | Continua uma sessão local (de um projeto cadastrado) como tarefa do daemon `{prompt, autonomy?, model?, effort?, role?, chat?, to?, attachments?}`, retomando a sessão no primeiro turno, com o nome dela e, em `meta`, `handoff.agent` e `handoff.session`. `chat: true` abre um chat em vez de uma tarefa. O nome que passa de 120 caracteres é encurtado. Chamar de novo para a mesma sessão abre outra tarefa: quem evita a segunda é o app. `attachments` são nomes de `POST /api/attachments`, só com o token mestre. `to` é outra CLI: em vez de retomar, abre uma tarefa nela com o histórico da sessão nas instruções (pedido original, arquivos tocados e últimas mensagens, até 20 mil caracteres, entre `<data>`); ver [ADR 0049](../contribuir/decisoes/0049-continuar-com-outro-agent.md). |
| GET | `/api/sessions/{agent}/{id}/comms` | Comunicação da sessão. Formato [abaixo](#comunicação). |
| GET | `/api/tasks/{id}/comms` | A mesma visão para uma tarefa do av (pai, subtarefas da árvore de delegação e as entregas entre elas). |
| GET | `/api/comms/tree?agent=&id=` ou `?task=` | Árvore inteira do nó (sobe até a raiz e desce pelos filhos): `{root, nodes: [{node, parent, label, depth}], messages, truncated, reviews?}`, até 500 nós. `reviews`, só numa árvore de tarefas, traz as revisões com veredito: `[{reviewer, task, approved, findings}]`, com os ids de quem revisou e da tarefa revisada e o número de problemas. |
| GET | `/api/comms/pending?days=` | Mensagens entre agents dos últimos N dias (padrão 7) que falharam, não chegaram ou chegaram e não foram lidas, da mais nova à mais velha (`status` `failed`, `sent` ou `delivered`). |

As sessões do Claude Code em `/api/sessions`, `/api/sessions/search` (campo `session`),
`/api/sessions/active` e `/api/sessions/{agent}/{id}/info` podem incluir o objeto opcional
`desktop`, com `model` e `effort` (texto ou `null`) e `archived` (booleano). Quando disponível,
o título do [Claude Desktop](../guias/app/sessoes.md#claude-desktop) substitui o da CLI em `title`.

### `/api/sessions/active`

Cada sessão traz o último modelo (`model`), o começo (`started_at`), até 5 linhas recentes
(`recent`: `kind` `user`/`agent`/`tool`/`error`, `text` curto, `at`) lidas do fim do arquivo,
`task_id` como em `/api/sessions` e `children`: as sessões filhas (subagents) mexidas na mesma
janela, até 12, cada uma com `id`, `title`, `last_event_at`, `model`, `started_at` e `recent`. Uma
filha mexida mantém a mãe na lista, e o `last_event_at` da mãe é o mais recente entre ela e as filhas.
O campo opcional `phase` (`waiting`, `running`, `background` ou `ended`) vem do hook e expira após 30 minutos.
`background` é o turno encerrado com subagents em segundo plano: `background_subagents` traz quantos (só
nesse estado), e o prazo conta da última gravação de um deles (ver
[Subagents em segundo plano](../guias/app/ao-vivo.md#subagents-em-segundo-plano)). O `POST /api/sessions/hook`
aceita a contagem em `background_subagents`, opcional, só no `stop` e até 999 (acima disso vale 999).
Uma sessão que recebeu um evento pode aparecer antes da indexação do histórico.

### Comunicação

`/api/sessions/{agent}/{id}/comms` e `/api/tasks/{id}/comms` devolvem `{node, parents, children, messages}`:

- `parents` e `children` são ligações `{parent, child, kind, confidence, label, agent_type, prompt, created_at}`.
- `messages` traz `{id, from, from_name, to, to_name, body, content, status, confidence, handback, sent_at, delivered_at, read_at}`,
  com `status` `failed`/`sent`/`delivered`/`read` e `confidence` `exact`/`inferred`/`unresolved`.
- `tag`, só numa tarefa, diz o papel da mensagem: `instruction`, `question`, `notice`, `urgent_notice`, `finding`, `user` (do
  usuário para a tarefa, com `from` nulo) ou `reply` (da tarefa para o usuário, com `to` nulo).
- A [entrega de subtarefas](../conceitos/ciclo-da-tarefa.md#entregas-de-subtarefas) não conta como mensagem do usuário:
  numa tarefa, é o relatório final (`handback`) da subtarefa para quem a invocou; no histórico de uma sessão sem
  tarefa, um aviso de `agent-vision` reconhecido só pelo começo do texto (`from` nulo, `unresolved`).

## Presets

Arquivo: `crates/daemon/src/routes/presets.rs`. Uso em [Presets](../guias/presets-e-modelos.md).

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/presets` | Presets de agent. |
| POST | `/api/presets` | Cria `{name, agent, description?, model?, effort?, autonomy?, isolated?, instructions?, delegates_to?, connections?, skills?, plugin_tools?, avatar?}` (409 se o nome já existe, sem diferenciar maiúsculas). `avatar` é o [rosto do preset](#avatares); sem ele, o app sorteia uma arte pelo nome. `connections` e `skills` são nomes das [conexões e skills](../guias/conexoes.md) das tarefas do preset. `mcp_servers` (`[{name, url, token_env?}]`, o formato de antes das conexões) ainda é aceito: cada servidor vira uma conexão e o preset passa a citá-la. `plugin_tools` é uma lista de ids de plugins, até 8, cujas ferramentas as tarefas do preset recebem, ver [Plugins](plugins.md#ferramentas). |
| PUT | `/api/presets/{id}` | Substitui o preset, com o mesmo corpo. |
| DELETE | `/api/presets/{id}` | Apaga o preset e o tira de quem delegava para ele. |
| POST | `/api/presets/{id}/duplicate` | Cria uma cópia com nome livre ("<nome> (cópia)", "(cópia 2)"...) e a devolve. |

### Avatares

Arquivo: `crates/daemon/src/routes/avatars.rs`. Presets e bots têm um `avatar` opcional, um de três formatos:
`{kind: "art", id}` (arte embutida no app), `{kind: "icon", icon, color}` (ícone da lista do app com uma cor da
paleta) ou `{kind: "image", id}` (imagem enviada por `POST /api/avatars`). `id` da arte, `icon` e `color` são
`[a-z0-9-]`, de 1 a 32 caracteres (400 fora disso). Num pacote exportado (`/api/config/export`), a imagem vai só
pelo id, sem os bytes: ao importar numa máquina onde ela não existe, o preset fica sem avatar.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| POST | `/api/avatars` | Guarda a imagem do corpo (cru, `Content-Type` `image/png`, `image/jpeg` ou `image/webp`, até 1 MiB) em `<dados>/avatars/` e devolve `{id}` (201). O tipo precisa bater com a assinatura dos bytes (400). Só o token mestre. |
| GET | `/api/avatars/{id}` | A imagem, com o tipo certo, `nosniff`, `Content-Security-Policy: sandbox` e `Cache-Control: private, max-age=31536000, immutable` (a imagem não muda: trocar é enviar outra). 404 se não existe. Só o token mestre. |

## Estatísticas e etiquetas

Arquivo: `crates/daemon/src/routes/stats.rs`. `tz_offset` é o fuso do cliente em minutos em relação
ao UTC; `days` padrão 30. `source`: `tasks` (padrão), `sessions` (sessões locais) ou `all`; outro
valor responde 400.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/stats/usage?days=&tz_offset=&source=` | Uso agregado por dia (no fuso do cliente), agent, modelo e pasta: `[{day, agent, model, cwd, tasks, failed, cancelled, cost_usd, duration_s, tokens_in, tokens_out, api_equivalent_usd, estimated_usd, source, provider?}]`. `failed` e `cancelled` contam as tarefas que falharam e as canceladas (as duas já entram em `tasks`; nas sessões ficam em 0). `estimated_usd` é a parte de `cost_usd` calculada pelo preço do modelo. `days` máximo 366. `source`: `tasks` (padrão), `sessions` ou `all`. Com `sessions`, `tasks` conta sessões. A mesma tarefa aparece em mais de uma linha quando usou dois modelos ou teve turnos em dois dias: para somar linhas sem repetir, `subjects=true` traz os ids em `subjects: {counted, failed, cancelled}`. |
| GET | `/api/stats/usage/history` | Observações persistentes, tentativas, entregas e cobertura. `source`: `tasks`, `sessions` ou `all`. Outros filtros: `from` e `to` em RFC 3339 (fim exclusivo), `project`, `agent`, `model`, `preset`, `result` (o histórico grava `review` como `completed`), `tz_offset`, `limit` e `offset`. |
| GET | `/api/stats/usage/export` | CSV do histórico de uso, com os mesmos filtros. A coluna `kind` diz o que é a linha: `observation`, `attempt` ou `context` (o [contexto de um turno](../conceitos/custos-e-limites.md#contexto-por-turno)). As colunas `context_*`, no fim, só valem para a última; `context_groups` é um objeto JSON com os tokens por tipo. |
| GET | `/api/stats/context?from=&to=&project=&task=&parts=&limit=` | O [contexto por turno](../conceitos/custos-e-limites.md#contexto-por-turno) das tarefas: `{tasks, more_tasks, turns}`. `tasks` traz as que mais cresceram no período, da maior para a menor: `{task_id, title, project, agent, model, window, limit, turns, growth, largest_growth, peak, end, compactions, reconstructed, last_at}`, com `title` nulo se a tarefa foi apagada. Com `task`, `turns` traz a série dela em ordem: `{turn, at, session_id, model, start, peak, end, window, limit, measures, compactions: [{before, after}], rewritten, reconstructed, groups: [{kind, name, tokens, items?}], growth, break_reason}`; sem `task`, vem vazia. `parts` diz de quais turnos vem `groups`: `all` (padrão) ou `last`, só do último, com `groups` nulo nos outros. Campo que a CLI não informou é nulo. `from` e `to` em RFC 3339 (fim exclusivo), comparados com o fim do turno; o crescimento do primeiro turno do período conta a partir do anterior. `limit` padrão 20, máximo 200 tarefas; `project` usa os mesmos escopos das tarefas. |
| GET | `/api/projects/{id}/deliveries` | Entregas planejadas por agent e modelo (`DeliveryGroup[]`). `days` de 1 a 183, padrão 30. `tz_offset` em minutos. |
| POST | `/api/stats/usage/purge` | Apaga métricas do intervalo solicitado, sem apagar tarefas nem conversas. Corpo `{source, from, to, project?, include_undated?, confirm: true}`. Só o token mestre. |
| POST | `/api/stats/usage/recalculate` | Recalcula o histórico durável de uso retroativamente com o status atual de assinatura e os preços disponíveis (incluindo o cache de benchmarks). O turno de tarefa gravado sem modelo recebe o dos outros turnos dela, se todos usaram um só. Vale para o histórico inteiro e não tem volta: com o Claude Code em assinatura hoje, o gasto antigo dele vira equivalente em API. O custo gravado nas tarefas não muda. Corpo `{confirm: true}`; abre um [job](#jobs) `usage.recalculate` (`202`), com `result` `{updated, reclassified, repriced}`. Só o token mestre. |
| GET | `/api/stats/tools?days=&source=` | Ferramentas mais chamadas por agent no período `[{agent, tool, calls, tasks}]` (nas sessões, `tasks` conta sessões). O período são as últimas `days` × 24 h a partir de agora; não aceita `tz_offset`. |
| GET | `/api/stats/hours?days=&tz_offset=&source=` | Atividade por dia da semana (0 = domingo) e hora local `[{weekday, hour, count}]`: tarefas criadas naquela hora e/ou sessões locais com uso nela. |
| GET | `/api/stats/top-tasks?days=&tz_offset=&limit=` | As tarefas que mais custaram no período (gasto + equivalente em API), da mais cara; `limit` padrão 5, máximo 50. |
| GET | `/api/stats/presets?days=30` | `[{preset_id, tasks, failed, cost_usd, api_equivalent_usd}]` das tarefas enviadas com cada preset (aparece na lista de presets). |
| GET | `/api/stats/estimate?agent=&model=&preset_id=&project=` | Custo e duração típicos das tarefas parecidas já terminadas (últimos 90 dias, até 200): `{basis, samples, cost_p50, cost_p90, consumed_p50, consumed_p90, duration_p50_s, duration_p90_s, success_rate}` (`consumed_*`: gasto + equivalente em API). Relaxa o critério (`basis`) de `preset` para `model` (agent + modelo) e `agent` enquanto houver menos de 3 tarefas. Exige `agent` ou `preset_id`. |
| GET | `/api/labels` | Etiquetas em uso, das mais usadas às menos: `[{label, count}]`. |

## Configurações guardadas no daemon

Arquivo: `crates/daemon/src/routes/settings.rs`.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/limits` | Últimos limites de uso dos planos por assinatura, por agent (e por conta do Claude Code): `[{agent, account?, limits, plan?, updated_at}]`. Ver [Custos e limites](../conceitos/custos-e-limites.md). |
| GET | `/api/config/export` | Presets, configurações dos projetos, conexões (a credencial só como referência) e skills (com os arquivos de texto) num JSON portátil `{version, presets, projects, label_rules, favorite_prompts, preferences, connections, skills}` (referências por nome e caminho). |
| POST | `/api/config/import` | Importa um JSON desses (cria ou atualiza pelo nome) → `{presets_created, presets_updated, projects_updated, label_rules_added, favorites_added, preferences_added, connections_created, skills_created, warnings}`. Conexões e skills só são criadas quando o nome ainda não existe; a conexão entra desligada e a skill sem valer em lugar nenhum (ver [Conexões e skills](../guias/conexoes.md#kits)). `templates`, de um arquivo da 0.42 ou anterior, não é importado e vira aviso. |
| GET, POST | `/api/preferences` | As [preferências para os agents](../guias/app/delegar.md#preferências-para-os-agents): `[{id, text, source, created_at}]`, com `source` `user` ou `assistant`. O POST recebe `{text}` e devolve a nova (`201`); repetida, longa, com cara de segredo ou com a lista cheia, `400`. Arquivo: `crates/daemon/src/routes/preferences.rs`. Só o token mestre. |
| PUT, DELETE | `/api/preferences/{id}` | Muda o texto (`{text}`) ou apaga (`204`). Se não existe, `404` com `code` `preference_not_found`. Só o token mestre. |
| GET, PUT | `/api/prompts/favorites` | Prompts favoritos do Delegar (lista de textos; o PUT troca a lista inteira, sem repetidos, até 50). |
| GET, PUT | `/api/blocked-models` | <a id="modelos-bloqueados"></a>Modelos que nenhuma tarefa nova pode pedir: `{models: {"agy": ["gemini-4-flash"], ...}}`, ids do catálogo por CLI (o PUT troca tudo, até 200 por CLI). Vale no envio de qualquer origem (app, `av`, MCP `delegate`, bots, agendamentos) e ao trocar o modelo de uma tarefa: recusa com `409` e `code` `model_blocked`. O padrão da CLI (sem modelo) sempre passa; tarefas que já existem seguem como estão. Só o token mestre. |
| GET, PUT | `/api/app-settings` | <a id="preferencias-da-interface"></a>Só token mestre. As [preferências da interface](configuracoes-do-app.md#compartilhado-ou-local) ([ADR 0127](../contribuir/decisoes/0127-preferencias-no-daemon.md)): `{saved, settings, version, wallpaper}`. `version` muda a cada gravação, `wallpaper` é a versão da foto, e `saved` diz se já havia preferências antes do pedido. O PUT recebe `{set, only_if_unset?}` com só os campos mudados e devolve o resultado; com `only_if_unset: true`, só grava os que ainda não existem. O daemon não valida os valores: recusa nome de campo inválido e mais de 256 KiB no total (400). |
| GET, PUT, DELETE | `/api/app-wallpaper` | Só token mestre. A foto de fundo. O GET devolve `{version, type, data}`, com `data` em base64, ou `null` sem foto. O PUT recebe `{data, only_if_unset?}` com um PNG, JPEG ou WebP de até 12 MiB (400 se não for); com `only_if_unset: true`, só grava se ninguém escolheu nem removeu uma. PUT e DELETE devolvem `{version, written}`. |
| GET, PUT | `/api/run-defaults` | <a id="padroes-de-execucao"></a>Só token mestre. Os padrões de execução do usuário ([ADR 0065](../contribuir/decisoes/0065-escolha-de-execucao.md)): `{saved, defaults: {agent, models, account}}`, com `models` por CLI. O PUT recebe `{defaults, only_if_unset?}`; com `only_if_unset: true`, só grava se nada foi gravado ainda. |
| GET | `/api/run-choice?cwd=&preset_id=&agent=&model=&effort=&account=` | Com o que uma tarefa enviada agora rodaria, sem criar nada: `{agent, agent_from, model, effort, account, chosen_by}`. Pede `tasks:write`. |
| GET | `/api/compaction` | <a id="limite-de-compactacao"></a>O limite de compactação de cada CLI ([ADR 0075](../contribuir/decisoes/0075-limite-de-compactacao.md)): `[{agent, tokens, inherited, min, max}]`. `tokens` é o valor do agent-vision, ou `null` se ele herda. `inherited` é o que a CLI tem configurado: `[{tokens? \| percent?, model?, account?, source}]`, vazio com o padrão dela. Só o token mestre. |
| PUT | `/api/compaction/{agent}` | Muda o limite de uma CLI: `{tokens}`, de 100 mil a 10 milhões, ou `null` para herdar. Responde a lista inteira e vale do próximo turno em diante, também nas conversas abertas. Fora da faixa, `400`. Só o token mestre. |
| GET, PUT | `/api/claude-code-mode` | O [Code Mode](../guias/app/terminais.md#code-mode-do-claude-code) das sessões novas do Claude Code: `{enabled, blocked_by}`. `blocked_by` traz os `settings.json` das contas que o desligam, onde a CLI ignora a opção. O PUT recebe `{enabled}` e vale para as sessões abertas daí em diante. Só o token mestre. |
| GET, PUT | `/api/agent-helpers` | As [ajudas ao agent](configuracoes-do-app.md#ajudas-ao-agent): `{turn_notes, resume_on_limit, suggest_tasks, wrap_up}`. O PUT muda só os campos que vierem e devolve todos. Desligar `resume_on_limit` desmarca as voltas agendadas, menos as pedidas numa conversa. Só o token mestre. |
| GET, PUT | `/api/worktree-include` | Se as worktrees novas recebem os arquivos do [`.worktreeinclude`](../conceitos/worktrees.md#arquivos-que-o-git-ignora): `{enabled}`, ligado por padrão. Só o token mestre. |
| GET, PUT | `/api/history-retention` | Depois de quantos dias parada uma tarefa tem o [detalhe das ferramentas encurtado](../guias/app/manutencao.md#encurtar-o-detalhe-das-tarefas-antigas): `{days}`, com 30, 90, 180 ou `null` (desligado, o padrão). Outro valor responde `400`. Só o token mestre. |
| POST | `/api/history-retention/run` | Encurta agora, com a opção ligada ou não. Corpo `{days, dry_run?}`, com `days` a partir de 1 → `{tasks, bytes, dry_run, freed_bytes}`: as tarefas com algo a encurtar, quanto os eventos delas perdem e quanto o arquivo do banco encolheu. Com `dry_run`, só conta. Não tem volta. Só o token mestre. |
| GET, PUT | `/api/close-when-merged` | Se a worktree é encerrada [quando o pull request é mesclado](../conceitos/worktrees.md#quando-o-pull-request-é-mesclado): `{enabled}`, ligado por padrão. Desligar também apaga o `worktree.delivery` das tarefas. Só o token mestre. |
| GET, PUT | `/api/build-cleanup` | Depois de quantos dias parada uma tarefa perde o [build da worktree](../guias/app/manutencao.md#limpar-o-build-das-worktrees-paradas): `{days}`, com 1, 3, 7 (o padrão), 30 ou `null` (desligado). Outro valor responde `400`. Só o token mestre. |
| POST | `/api/build-cleanup/run` | Apaga o build agora, com a opção ligada ou não. Corpo `{days, dry_run?}`, com `days` 1, 3, 7, 30 ou 0 (todas as paradas) → `{tasks, bytes, skipped, dry_run}`: as tarefas com build, quanto ele ocupa e quantas ficaram por estar em uso, ter mudado há pouco ou não dar para mexer. Com `dry_run`, só conta. O próximo build recomeça do zero. Só o token mestre. |
| GET, PUT | `/api/model-levels` | Os [níveis de modelo](../guias/niveis-de-modelo.md): `{light, standard, strong}`, cada um `{agent, model?, effort?}`. O PUT troca os três; modelo ou esforço inválido responde `400`. Só o token mestre. |
| GET, PUT | `/api/label-rules` | Regras de etiqueta automática `[{label, prompt_contains?, project?, agent?}]` (o PUT troca a lista inteira, até 50, cada uma com pelo menos uma condição). |
| GET | `/api/accounts/claude` | Contas do Claude Code: `[{name, path, login, label?, primary, detected, has_sessions, statusline, limits_at?, cache_ttl?, cache_ttl_effective, cache_ttl_default}]`. `login` é o comando que entra na conta, para colar no terminal. `cache_ttl` é o prazo do cache de prompt escolhido para a conta (`"5m"` ou `"1h"`); `cache_ttl_effective`, o que vale: o escolhido ou, sem escolha, o padrão do Claude Code (`"1h"` numa assinatura, reconhecida pelos limites do plano que a conta já registrou; `"5m"` senão); `cache_ttl_default`, esse padrão do Claude Code, com ou sem escolha (o rótulo da opção de não mexer). |
| PUT | `/api/accounts/claude` | Troca a configuração das contas `{automatic, folders}` e relê as sessões em segundo plano. Com `automatic: true`, as pastas são as achadas sozinhas e `folders` só dá apelidos; com `false`, são exatamente `folders` (além da principal, sempre presente). |
| PUT | `/api/accounts/claude/{account}/cache-ttl` | Escolhe o prazo do cache de prompt da conta `{ttl: "5m" \| "1h" \| null}` ([ADR 0028](../contribuir/decisoes/0028-sessao-viva-do-claude-code.md#cache-de-prompt)) e devolve as contas. Com um prazo, as tarefas da conta (e as sem conta, se ela for a principal) abrem a CLI com `CLAUDE_CODE_PROMPT_CACHE_TTL`, no modo por turno e na sessão viva; `null` volta ao padrão do Claude Code, sem mexer. Vale do próximo turno em diante: o processo vivo reabre com `--resume`. 400 com uma conta que o daemon não conhece. Só o token mestre. |
| POST | `/api/accounts/claude/{account}/statusline` | Põe o repasse dos limites no statusline da conta (escreve no `settings.json` dela). Ver [Statusline](../guias/statusline.md). |
| DELETE | `/api/accounts/claude/{account}/statusline` | Volta o `statusLine` da conta ao que era. |

## Serviços

Arquivo: `crates/daemon/src/routes/services.rs`. Uso em [Serviços](../guias/servicos.md).

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/services` | Serviços de todos os projetos, como `/api/projects/{id}/services`. |
| GET | `/api/projects/{id}/services` | Serviços do projeto, por nome: configuração e estado de execução ([formato](#formato-de-um-serviço)). |
| POST | `/api/projects/{id}/services` | Cria `{name, command, cwd?, env?, env_file?, health_url?, prepare?: {command, cwd?, every_start?}}` (201; 400 se inválido, 409 se o nome já existe no projeto). |
| GET | `/api/services/{id}` | Um serviço. |
| PUT | `/api/services/{id}` | Substitui a configuração, com o mesmo corpo; não reinicia (vale no próximo start). |
| DELETE | `/api/services/{id}` | Para o processo, se roda, e apaga o serviço (204). |
| POST | `/api/services/{id}/start` | Roda o comando (409 se já roda; 400 se a pasta ou o `env_file` não existem ou saem do projeto). |
| POST | `/api/services/{id}/stop` | Para pelo grupo de processos e espera sair; sem processo, só devolve o estado. |
| POST | `/api/services/{id}/restart` | Para (se roda) e roda de novo, com log novo. |
| POST | `/api/services/{id}/prepare` | Roda só a preparação e termina em `exited` com o código dela (409 se já roda; 400 se o serviço não tem preparação). |
| GET | `/api/services/{id}/ws` | WebSocket do log, no protocolo dos terminais ([WebSocket](websocket.md#terminais-e-serviços)); 409 se o serviço ainda não rodou desde que o daemon subiu. |
| GET | `/api/tasks/{id}/services` | Os serviços do projeto da tarefa com o estado da execução **na worktree dela** ([guia](../guias/servicos.md#na-worktree-de-uma-tarefa)): o formato de `/api/services` mais `task_id`. 400 se a tarefa não tem worktree aberta ou não é de um projeto. |
| POST | `/api/tasks/{id}/services/{service}/start` | Roda o serviço na worktree da tarefa, com a porta e a pasta de dados das marcas (409 se já roda ou se o teto `AV_TASK_SERVICES_MAX` foi atingido; 400 nos casos do start comum e com marca sem serviço). |
| POST | `/api/tasks/{id}/services/{service}/stop` | Para a execução da tarefa; a do projeto não é tocada. |
| POST | `/api/tasks/{id}/services/{service}/restart` | Para (se roda) e roda de novo a execução da tarefa, na mesma porta. |
| GET | `/api/tasks/{id}/services/{service}/ws` | WebSocket do log da execução da tarefa, no protocolo de `/api/services/{id}/ws`; 409 se ela ainda não rodou. |
| POST | `/api/projects/{id}/services/assist` | "Configurar com IA": `{agent, model?, effort?, account?, current?, language?}` → 202 com o job `services.assist` ([jobs](#jobs)). A CLI do agent roda só leitura na pasta do projeto, e o job termina com `result: {input, notes}`: o serviço no formato de criação, já conferido, e os motivos. Nada é salvo. 400 com `model`/`effort` fora do formato de um id ou sem a CLI; 404 sem o projeto. **Só o token mestre.** |
| GET | `/api/projects/{id}/services/suggestions` | Sugestões dos perfis de linguagem: `[{name, command, cwd, env, health_url?, prepare?, profile, source, warning?}]` (formato de criação mais o perfil, o arquivo de origem e um aviso, como `{"kind":"jdk_missing","required":17,"found":21}`). Só sugere, nada é salvo. |
| GET | `/api/projects/{id}/resolve-source?profile=&symbol=&file=` | Arquivo do projeto de uma linha de stack trace (`profile=java-spring&symbol=com.x.Pedido&file=Pedido.java`): `{"path": "api/src/main/java/com/x/Pedido.java"}`, ou 404 (não achado, como uma classe de biblioteca). O parâmetro opcional `cwd` informa a pasta do serviço para resolver caminhos relativos de Node.js, Python e Go. |
| GET | `/api/service-profiles` | Perfis de linguagem: `[{id, label, stack_frame: {pattern, library} \| null, log_lines}]`. `pattern` é uma expressão regular (sintaxe do JavaScript) com os grupos `symbol`, `file` e `line`, e `library` os prefixos de símbolo das bibliotecas conhecidas; `log_lines` são expressões regulares das linhas de log, com os grupos `level`, `context`, `thread`, `logger`, `message`, `time` e `pid` (`level` e `message` obrigatórios). |

O consumo de memória e CPU dos serviços fica fora destas rotas: ver `GET /api/usage` em
[Consumo de memória e CPU](consumo-de-recursos.md).

### Serviços com um token com escopo

Um token com escopo ou um plugin recebe só `id`, `project_id`, `name`, `task_id` (na execução de uma tarefa), `status`, `exit_code`, `port` e
`started_at`. Se o serviço não abre pela configuração, a resposta é `422` sem o motivo, que pode citar variáveis e pastas. Criar, mudar, apagar,
preparar e ver o log são só do token mestre.

### Formato de um serviço

O campo opcional `vault_env` associa cada variável do processo a um nome do [cofre](#cofre).
Por exemplo, `{"vault_env":{"JIRA_TOKEN":"jira"}}`. Até 16 vínculos, sem nomes repetidos em `env` ou com prefixo `AV_`.
O vínculo só vale para execução iniciada pelo usuário na pasta do projeto.

Um serviço nas respostas de `/api/services*` é a configuração mais o estado de execução:

```json
{
  "id": "…", "project_id": "…", "name": "API", "command": "mvn spring-boot:run", "cwd": "api",
  "env": { "SPRING_PROFILES_ACTIVE": "dev" }, "env_file": ".env", "health_url": "http://localhost:8080/actuator/health",
  "created_at": "2026-11-27T10:00:00Z", "updated_at": "2026-11-27T10:00:00Z",
  "status": "ready", "exit_code": null, "pid": 4242, "port": 8080, "started_at": "2026-11-27T10:05:00Z"
}
```

- `env_file`, `health_url` e `prepare` somem quando vazios.
- `status` é `stopped`, `preparing`, `starting`, `running`, `ready` (saúde respondendo 2xx),
  `stopping` ou `exited`.
- `exit_code` vem da última execução (`exited`, ou `stopped` depois de um stop); morte por sinal
  aparece como `1`.
- `pid` (também o do grupo de processos) e `port` (anunciada no log) só existem enquanto há processo.
- `started_at` é o início da última execução neste daemon.
- Toda mudança de configuração ou de estado manda `{"kind":"services_changed"}` no `/api/ws`, sem
  dados: o cliente relê a lista.

## Cofre

Só o token mestre. A API nunca devolve valores. Codifique as barras dos nomes compostos como `%2F`.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/vault` | `{keyring, secrets, missing}`. Cada nome tem datas, `used_by`, `defined` e `state` (`defined`, `missing`, `locked` ou `unavailable`). |
| PUT | `/api/vault/{name}` | `{value}` cria ou troca o valor. Até 8192 caracteres, sujeito ao limite do chaveiro. |
| DELETE | `/api/vault/{name}` | Remove o valor e responde `{name, used_by}`. Os vínculos continuam e ficam sem valor. |
| GET | `/api/vault/{name}/history` | `{events: [{action, at}]}` com até 100 operações, da mais recente à mais antiga. |

## Outras máquinas

Arquivo: `crates/daemon/src/routes/machines.rs`. Uso em [Outras máquinas](../guias/outras-maquinas.md). **Só o token mestre.** Os erros levam
um `code`.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/machines` | Os dois lados da ligação: `{identity, name, listener, machines, central}`. `identity` é `{machine_id, generation}`, ou `null` se este daemon nunca usou máquinas. `listener` é a porta: `{configured, addr, fingerprint, error, warning}`, com `configured` nulo quando `AV_MACHINES_ADDR` está vazia. Cada item de `machines` tem `id`, `generation`, `name`, `os`, `version`, `created_at`, `last_seen_at`, `connected` e `connected_since`. `central` é aonde este daemon liga, ou `null`: `{addr, id, name, fingerprint, joined_at, state, since, reason, warning}`, com `state` em `connecting`, `connected`, `waiting` (vai tentar de novo), `stopped` (só um convite novo resolve) ou `failed`. `warning` avisa que o segredo ficou num arquivo. |
| POST | `/api/machines/invites` | No central, `{addr?}` cria um convite (`201`): `{invite, addr, fingerprint, expires_at}`. O texto em `invite` é segredo e só aparece aqui. `400` com `bad_addr`, ou `addr_needed` quando o daemon ouve em todas as redes e falta dizer o endereço; `409` com `machines_off` ou `not_listening`. |
| POST | `/api/machines/central` | Na máquina, `{invite}` troca o convite por um token e liga. Espera até 5 s a primeira ligação e devolve o `central` de `GET /api/machines`. `400` com `bad_invite`; `409` com `already_joined`, `own_invite`, `secret_unavailable` (o token não teria onde ficar, e o convite não foi gasto) ou `central_refused`. |
| DELETE | `/api/machines/central` | Na máquina, desliga do central, apaga o token e tira o que estava liberado para ele (`204`). `404` com `not_joined`; `409` com `secret_unavailable` se o chaveiro não deixou apagar o token, e a ligação continua como estava. |
| DELETE | `/api/machines/{id}` | No central, remove a máquina: o token para de valer e a ligação cai (`204`). `404` com `machine_not_found`. |
| GET | `/api/machines/{id}/status` | Pergunta à máquina como está: `{machine_id, generation, name, status: {version, os, uptime_secs, agents: [{kind, label, installed}], tasks}}`, com `tasks` contando as tarefas por estado. `404` com `machine_not_found`; `409` com `machine_offline`, `machine_timeout` ou `machine_refused`. |
| GET | `/api/machines/{id}/catalog` | O que a máquina libera e tem: `{machine_id, catalog: {projects, agents, presets}, fetched_at, online}`. Com ela fora do ar, o último recebido. `404` com `machine_not_found`, ou `catalog_not_found` se nunca veio um. |

### Tarefas em outras máquinas

Arquivo: `crates/daemon/src/routes/remote_tasks.rs`. Uso em [Mandar uma tarefa](../guias/outras-maquinas.md#mandar-uma-tarefa); a decisão, no
[ADR 0126](../contribuir/decisoes/0126-tarefas-em-outra-maquina.md). **Só o token mestre.** O central grava o pedido e o manda quando a máquina estiver
ligada. Os ids são UUIDs gerados pelo cliente: repetir um pedido com o mesmo id e corpo não o faz de novo.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/remote-tasks` | As tarefas mandadas a outras máquinas (`RemoteTask`), das mais novas para as mais antigas. `delivery` é a entrega: `waiting`, `sent`, `accepted`, `rejected`, `unsure` ou `cancelled`. `task` é a cópia da tarefa, `pending` são as ações que a máquina ainda não confirmou, `online` diz se a ligação está de pé e `detached`, que só dá para ler. `workflow` (`{run, step}`) só vem na tarefa de um [passo de workflow](workflows.md#passo-em-outra-máquina). |
| POST | `/api/remote-tasks` | `{id, machine_id, spec}` grava o pedido (`201`; `200` se o mesmo já existia). `400` com `invalid` para um prompt vazio ou de mais de 384 KiB em JSON; `404` com `machine_not_found`; `409` com `conflict` se o id já tem outro corpo. |
| GET | `/api/remote-tasks/{id}` | Uma tarefa. `404` com `remote_task_not_found`, como nas outras rotas daqui. |
| DELETE | `/api/remote-tasks/{id}` | Pede à máquina para apagar a tarefa, e a cópia sai com a confirmação dela (`204`). Com a máquina ligada, espera a confirmação por até 10 s; fora do ar, a exclusão fica em `pending`. `409` com `machine_refused` se ela recusou. Com `?force=true`, a máquina removida ou o pedido que não chegou a ela, apaga só a cópia. |
| GET | `/api/remote-tasks/{id}/events` | Os eventos copiados, em ordem; `?after=N` traz só os de `seq` maior que N. |
| POST | `/api/remote-tasks/{id}/actions` | `{id, action}` pede uma ação e devolve a tarefa. `message`, `answer`, `cancel` e `delete` entram na fila, também com a máquina fora do ar, e a recusa aparece em `pending[].error`. `permission`, `merge`, `discard` e `publish` esperam a resposta, que pode levar minutos, e se repetem com o mesmo id se ela se perder (depois de um `offline` ou `machine_timeout`, repita com o mesmo id: a ação não é feita duas vezes): `409` com `offline`, `machine_timeout` ou o `code` da máquina (`denied`, `invalid`, `busy`, `publish_warn`...). Também `409`: `not_accepted`, `detached` e `conflict` (o id já foi usado). Cancelar o que ainda não saiu resolve aqui mesmo. |
| DELETE | `/api/remote-tasks/{id}/actions/{action}` | Dispensa a ação recusada ou retira a que ainda não saiu, e devolve a tarefa. `404` com `action_not_found`; `409` com `already_sent`. |
| POST | `/api/remote-tasks/{id}/resolve` | Decide um envio em `unsure`: com `{resend: true}`, cria e devolve um envio novo, com outro id; com `false`, encerra. `409` com `not_unsure` ou `detached`. |
| GET | `/api/remote-tasks/{id}/review` | O diff, perguntado à máquina na hora: `{review, truncated}`. Os mesmos `409` das ações que esperam a resposta. |

### O que a máquina libera

Arquivo: `crates/daemon/src/routes/machine_grants.rs`. Na máquina, [o que o central dela pode fazer](../guias/outras-maquinas.md#liberar-um-projeto-na-máquina).
**Só o token mestre.**

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/machine-grants` | `{central, grants}`: `central` é `{id, name}`, ou `null` fora de um; cada item de `grants` é `{project_id, name, permissions, full}`, com `permissions` entre `talk`, `review`, `worktree`, `publish` e `code`. |
| PUT | `/api/machine-grants/{project}` | `{permissions, full}`, os dois obrigatórios, libera o projeto no lugar do que estava liberado e devolve `{project_id, permissions, full}`. `404` se o projeto não existe; `409` com `not_joined` se este daemon não está num central. |
| DELETE | `/api/machine-grants/{project}` | Tira a liberação (`204`). Vale na hora: nenhum turno novo começa. `404` com `not_shared`. |

Uma mudança chega ao app como `machines_changed` no WebSocket.

### A porta das máquinas

`AV_MACHINES_ADDR` abre um segundo servidor, com TLS 1.3, que só tem estas rotas. Nem o token mestre nem os tokens com escopo valem nele, e ele
recusa pedido de navegador (com `Origin`). As mensagens da ligação estão no
[ADR 0129](../contribuir/decisoes/0129-a-maquina-liga-para-o-daemon-central.md#protocolo-fase-0).

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| POST | `/machines/v1/enroll` | `{code, machine_id, generation, name, os, version}` troca o código do convite por `{token, central_id, central_name}`. `403` com `bad_invite` para código errado, vencido ou usado, sem dizer qual; `409` com `self` ou `full` (50 máquinas); `429` no lugar do `403` depois de 10 códigos errados por minuto do mesmo endereço. Corpo de até 16 KiB. |
| GET | `/machines/v1/link` | O WebSocket da ligação, com `Authorization: Bearer <token da máquina>` e o subprotocolo `av.machines.v1`. `401` com um token desconhecido ou revogado. Mensagens de até 1 MiB. Os métodos das tarefas estão no [ADR 0126](../contribuir/decisoes/0126-tarefas-em-outra-maquina.md), os dos commits, no [ADR 0130](../contribuir/decisoes/0130-passos-de-workflow-em-outra-maquina.md), e os dois em `av_core::remote`. |

## Conexões, skills e o MCP do terminal

As [conexões](../guias/conexoes.md) (servidores MCP do usuário), a biblioteca de skills e o MCP das sessões
do terminal. **Só o token mestre**, menos `GET /api/tasks/{id}/tools` (`tasks:read`): uma conexão roda um
comando como o usuário, e o `/api/hub/mcp` entrega ferramentas com as credenciais dele.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/connections` | As conexões, por nome: `[{name, description, transport, credential?, tools?, read_tools?, everywhere, terminal, enabled, note?, created_at, updated_at}]`. `transport` é `{kind: "http", url}` ou `{kind: "stdio", command, env?, cwd?}`; `credential` é `{source, target}`, com `source` `{from: "vault", name}`, `{from: "env", var}` ou `{from: "command", command}` e `target` `{to: "bearer"}`, `{to: "header", name}` ou `{to: "env", var}`. O valor do segredo nunca aparece. |
| POST | `/api/connections` | Cria a conexão com esse corpo (sem as datas) → 201. 400 se inválida, 409 se o nome já existe; até 64 conexões. |
| PUT | `/api/connections/{name}` | Substitui a conexão; mudar o nome atualiza os presets e projetos que a citam. Fecha o processo stdio e esquece catálogo e credencial guardados. |
| DELETE | `/api/connections/{name}` | Apaga a conexão (204) e a tira dos presets e projetos. |
| POST | `/api/connections/test` | Fala com uma conexão (salva ou não), com o corpo de criação, sem cache: `{ok, error?, instructions?, tools: [{name, description?, read_only_hint, read_only, offered}]}`. `read_only` diz se a ferramenta conta como leitura para a conexão; `offered`, se passa na lista `tools` dela. |
| GET | `/api/connections/import` | Os servidores MCP configurados no Claude Code, no Codex e no Oh My Pi que podem virar conexões: `[{origin, source_name, connection, warnings?, exists, duplicate_of?}]`. Só lê as configurações; o que não foi copiado (segredo escrito no arquivo, cabeçalho fixo) vem em `warnings`. Para importar, crie com `POST /api/connections` usando `connection`. |
| GET | `/api/connections/usage?days=` | Uso das ferramentas nos últimos `days` dias (padrão 7, até 30): `{days, usage: [{source, tool, calls, errors, failures: [{outcome, calls}], avg_ms, max_ms, waits, avg_catalog_ms, avg_bytes, max_bytes, cut_calls, last_at, terminal_calls}], running}`. `outcome`: `tool_error`, `refused`, `unknown`, `login`, `timeout`, `canceled`, `transport` ou `too_large`. `waits` marca as que esperam de propósito. `source` é `unknown` para um nome fora do catálogo e `catalog` para a chamada abandonada antes de ele ficar pronto, sem `tool`. `running` são as conexões stdio com processo aberto. |
| GET | `/api/skills` | As skills da biblioteca: `[{name, description, files?, everywhere, terminal, source?, edited?, upstream?, presets?, projects?}]`. `source` diz de onde ela foi importada (`{origin, place, place_name?, path, hash, imported_at}`; `origin` é `claude`, `codex`, `omp` ou `agents`, e `place` é `user`, `plugin` ou `project`); `edited`, que o conteúdo mudou depois da importação; `upstream`, como está a pasta de origem (`same`, `changed` ou `missing`); `presets` e `projects`, os nomes de quem cita a skill. |
| POST | `/api/skills` | Cria `{name, content, everywhere?, terminal?}` (`content` é o `SKILL.md`) → 201; 409 se o nome já existe. |
| GET | `/api/skills/{name}` | `{skill, content}`. |
| PUT | `/api/skills/{name}` | Muda `{rename?, content?, everywhere?, terminal?}`. `rename` troca o nome (a pasta, a origem e os presets e projetos que citam a skill); 409 se o nome novo já existe. |
| GET | `/api/skills/{name}/file` | `?path=` → `{path, content}`: um arquivo de texto da skill, sem sair da pasta dela (400 fora disso). |
| PUT | `/api/skills/{name}/file` | Grava `{path, content}` (texto, até 512 KiB) na pasta da skill → 204. O `SKILL.md` vai pelo `PUT /api/skills/{name}`. |
| DELETE | `/api/skills/{name}` | Apaga a skill (204) e a tira dos presets e projetos. |
| GET | `/api/skills/import` | Skills das pastas das CLIs, dos plugins do Claude Code e dos projetos: `[{origin, place, place_name?, name, description, path, files, hash, status, library_source?, library_edited?, error?}]`. `error` diz por que a pasta não pode ser importada (passa dos tetos, não dá para ler). `status` compara com a biblioteca: `new`, `same` (mesmo conteúdo, venha de onde vier), `updated` (veio desta pasta, sem edição, e a pasta mudou) ou `different`; `library_source` é a origem da skill de mesmo nome que já está na biblioteca. Ver [Importar das CLIs](../guias/conexoes.md#importar-das-clis). |
| POST | `/api/skills/import` | Copia `{origin, name, path?, target?}` para a biblioteca (troca a que existir) e guarda a origem → 201 com a skill. `path` escolhe a pasta quando o nome aparece em mais de uma da mesma origem; `target` importa com outro nome. |
| POST | `/api/hub/mcp?cwd=&session=&client=` | O MCP das sessões do terminal, que o `av mcp` repassa: uma mensagem JSON-RPC por pedido (`initialize`, `tools/list`, `tools/call`, `prompts/list`, `prompts/get`, `ping`). `cwd` é a pasta da sessão e escolhe o projeto; `session` (de 8 a 80 letras, números e `-`) identifica a sessão, e sem ela não vêm as ferramentas de orquestração; `client` é o nome da CLI. Notificação responde 202 sem corpo. |
| GET | `/api/hub/status?cwd=` | O que uma sessão do terminal na pasta recebe: `{project, tools, sources, skipped}`, como em `GET /api/tasks/{id}/tools`. Sem saber qual CLI vai abrir, `loaded` e `loaded_bytes` vêm `null`. |
| GET | `/api/hub/delegation` | A autonomia máxima que os terminais podem delegar em cada projeto: `{<id do projeto>: "read_only"\|"full"\|null}`; `null` é desligada. Sem escolha, `full`. |
| PUT | `/api/hub/delegation/{project}` | `{"autonomy": "read_only"\|"full"\|null}`: muda a autonomia máxima, ou desliga com `null`. Responde como o GET. Ver [Delegar do terminal](../guias/conexoes.md#delegar-do-terminal). |
| GET | `/api/hub/services` | O que cada projeto escolheu sobre os serviços: `{<id do projeto>: {shown, create}}`, só dos que escolheram. `shown` são os ids dos serviços que aparecem nele, de qualquer projeto (`null`: todos); `create`, se as conversas dele cadastram (padrão `true`). |
| PUT | `/api/hub/services/{project}` | `{"shown": [<id>]\|null, "create": bool}`: troca a escolha do projeto. Responde como o GET; 404 se o projeto ou um dos serviços não existe. Só o token mestre. Ver [Escolher o que aparece](../guias/servicos.md#escolher-o-que-aparece). |
| POST | `/api/hub/av` | Baixa o `av` da mesma versão do daemon para `~/.local/bin`, com a assinatura conferida, num job `av.install` (`202`; o andamento vai em porcentagem). 409 se o daemon já acha um `av`, 400 com `AV_UPDATE_URL=0`. Só o token mestre. |
| GET | `/api/hub/clis` | Se cada CLI está ligada ao agent-vision: `{av, clis: [{agent, account?, available, linked, command?, command_found, config, skill, skill_path, session_hooks}]}`. O Claude Code vem uma vez por conta; com mais de uma, cada uma traz `account` (o nome da pasta: `claude`, `claude-work`...; duas pastas com o mesmo nome, a segunda com o caminho inteiro), e as rotas abaixo escolhem a conta com `?account=` (sem ela, a principal). `skill`: `missing`, `current`, `outdated` ou `foreign` (editada, de outra origem ou um link). `av` é o binário que as CLIs vão abrir. |
| POST | `/api/hub/clis/{agent}` | Liga a CLI (`claude_code`, `codex`, `omp` ou `agy`): registra `av mcp` como o servidor `agent-vision`. Responde como o GET; 400 se o daemon não acha o `av`. |
| POST | `/api/hub/clis/{agent}/skill` | Instala ou atualiza só a skill `agent-vision` na CLI. Recusa uma cópia editada. Responde como o GET. |
| DELETE | `/api/hub/clis/{agent}/skill` | Tira a skill, se não foi editada. |
| POST | `/api/hub/clis/{agent}/hooks` | Instala os hooks de sessão da CLI. `session_hooks` reflete a configuração instalada. Responde como o GET. |
| DELETE | `/api/hub/clis/{agent}/hooks` | Remove os hooks de sessão da CLI e descarta as observações ativas dela. Responde como o GET. |
| DELETE | `/api/hub/clis/{agent}` | Tira o servidor `agent-vision` da CLI. |
| GET | `/api/tasks/{id}/tools` | As ferramentas que a tarefa recebe agora pelo MCP do daemon e o que ficou de fora, com o motivo: `{tools: [{name, source, description, bytes, loaded}], sources: [{source, tools, bytes, loaded_bytes, instructions_bytes}], skipped: [{source, tool?, reason}]}`. Os tamanhos são em bytes de JSON. `loaded` diz se a definição entra no contexto na abertura ou só quando o agent a procura. Monta o catálogo de verdade (pode subir um servidor stdio). |

## Terminais

Arquivo: `crates/daemon/src/routes/terminals.rs`. PTYs do daemon com um shell solto ou a TUI de um
agent.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/terminals` | Terminais abertos, do mais antigo para o mais novo: `[{id, agent, cwd, session_id, exit_code, task_id}]`. |
| POST | `/api/terminals` | Abre um terminal `{agent?, cwd, session_id?, cols, rows}` (201 com o terminal). Sem `agent`, abre o shell do daemon (`AV_SHELL`; sem ela, `$SHELL -l` no Linux e `pwsh`, `powershell` ou `cmd` no Windows), só em pastas de projetos cadastrados ou de worktrees de tarefas (403 em outra pasta). Com `agent`, abre a TUI da CLI, retomando `session_id` se vier (400 se a CLI não está no PATH). Numa sessão do Claude Code de outra conta, o daemon usa a pasta de configuração dela. Com `task_id`, o agent, a pasta, a sessão e a conta vêm da tarefa (o resto do corpo é ignorado) e o daemon abre um turno dela no terminal, com o MCP da tarefa ([ADR 0019](../contribuir/decisoes/0019-terminal-da-tarefa-abre-um-turno.md)); 409 se a tarefa está rodando. |
| POST | `/api/terminals/run` | Roda um comando num shell `{cwd, command, terminals?, cols, rows, report?}` e devolve o terminal usado: 200 se já estava aberto, 201 se abriu. Escolhe o primeiro shell livre cuja pasta atual é `cwd`, na ordem de `terminals` e depois entre os outros, do mais novo para o mais antigo; sem nenhum, abre um, e responde quando o comando é entregue ou depois de 1,5 s. 403 fora das pastas de projetos e de worktrees; 400 com `command` vazio, com caracteres de controle (fora tab e quebra de linha), longo demais ou que o shell não recebe sem mudar. O comando não volta nesta resposta nem na lista de terminais ([ADR 0068](../contribuir/decisoes/0068-executar-comando-da-conversa.md)). Com `report` (`{task_id, max_chars?, auto?, enter_turn?, hold?, block?}`), o resultado espera a próxima mensagem dessa tarefa ou, com `auto: true`, vai sozinho uns 3 segundos depois do fim, abrindo um turno ou esperando na fila (com `enter_turn`, [no turno em andamento](../conceitos/ciclo-da-tarefa.md#mensagem-no-meio-do-turno)); `max_chars` vai de 1.000 a 64.000 (padrão 16.000), e a tarefa que não existe dá 404. Com `hold: true` o agent não o recebe, a menos que o usuário peça. `block` é um nome livre (até 200 caracteres), devolvido com o resultado. Um terminal que ninguém abriu pelo WebSocket fecha depois de 30 minutos sem comando. |
| GET | `/api/tasks/{id}/commands` | Os comandos executados pela tarefa: `[{id, terminal_id, command, cwd, state, exit_code, output, truncated, told, auto, sent, held, stopped, block, elapsed_ms, sends_in_ms, needs}]`. `state`: `running`, `done` (`exit_code` nulo se o shell não o informou), `closed` (o terminal fechou antes) ou `not_run`. `told`: já foi numa mensagem, ainda rodando. `auto`: vai sozinho quando acabar; `false` espera a próxima mensagem. `sent`: o agent já o recebeu. `held`: não vai até o usuário pedir. `stopped`: interrompido por `/stop`. `sends_in_ms`: em quanto tempo vai sozinho. `needs`: `password` ou `screen` se ele espera o usuário no terminal. O barramento avisa cada mudança (`task_commands`). Ficam só em memória, até 20 por tarefa. Só do token mestre. |
| PUT | `/api/tasks/{id}/commands/{command}` | `{send}`: `true` manda o resultado ao agent assim que o comando acabar, ou já; `false` segura (204; 404 se ele já foi ou não existe). Só do token mestre. |
| DELETE | `/api/tasks/{id}/commands/{command}` | Tira um deles da lista, e o agent não o recebe (204; 404 se não existe). |
| POST | `/api/tasks/{id}/commands/{command}/stop` | Manda um Ctrl+C ao comando e segura o resultado (204; 409 se ele não está rodando). Só do token mestre. |
| POST | `/api/terminals/{id}/close` | Fecha o terminal (204; 404 se não existe). |
| GET | `/api/terminals/{id}/ws` | WebSocket do terminal ([protocolo](websocket.md#terminais-e-serviços)); 404 se não existe. |

## Integrações

Montadas em `crates/daemon/src/lib.rs`, handlers em `crates/daemon/src/integrations.rs`. Uso em
[GitHub](../guias/integracoes/github.md), [Azure DevOps](../guias/integracoes/azure-devops.md) e
[Fonte por plugin](../guias/integracoes/fonte-por-plugin.md). O `provider` das rotas é um id de texto:
`github`, `azure_devops` ou o id de um plugin que atende `work_items`; fora do formato
`[a-z][a-z0-9_-]{1,31}` responde 400. O `{item}` vai codificado no caminho (`%2F`, `%23`): é só dígitos nas
fontes de id numérico e `[A-Za-z0-9._:#/-]{1,128}` nas outras; fora do formato da fonte, 404. Com o plugin desligado, 409 com
`code: "provider_off"`.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/providers` | Os [provedores](provedores.md), ligados ou não: `[{id, plugin, label, capabilities, enabled, official, cli, work_items, rules}]`. `cli` diz a CLI que guarda o login (`{binary, env_var, login, found}`), se há uma. A configuração de cada um é a do plugin dele. |
| POST | `/api/providers/{id}/test` | Confere o login de um provedor com a capacidade `account`: `{config?}` com a configuração da tela, ainda não salva, → `{account, items, note}`. Só com o token mestre. |
| GET | `/api/repos/status?refresh=true` | `[{project, git, remote}]` dos projetos cujo provedor resume o repositório. O nome antigo, `/api/github/status` (com `github` no lugar de `remote`), saiu na 0.34.0. Detalhes [abaixo](#apireposstatus). |
| GET | `/api/projects/{id}/integrations` | Fontes de itens do projeto: `[{provider, name, label, url, binary, available, sprint, mine}]`. `binary` é a CLI que guarda o login (vazio se não há), e `available` diz se ela foi encontrada; `sprint` e `mine`, os filtros que a fonte aceita. |
| GET | `/api/projects/{id}/work-items?provider=&q=&refresh=&mine=&sprint=` | Issues/work items abertos (até 50) da fonte. `q` busca no título ou pelo número; `mine` e `sprint` trocam, só nesta consulta, o "só atribuídos a mim" e o "só a sprint atual" da configuração (`sprint=true` sem time responde 400; a fonte que não os declara ignora os dois). Cada item traz `plan_kind`, o nível (`epic`, `feature` ou `task`) em que ele entra no planejamento do projeto. Cada item traz ainda, quando a fonte informa, `parent`, `priority`, `blocked`, `state_changed_at`, `due_at`, `comment_count`, `sprint`, `created_by` e `created_at`. Guardados por 1 min. 400 se a fonte não vale para o projeto; 409 com `code: "issues_disabled"` se as issues do repositório estão desligadas no serviço (a fonte sai de `/integrations` por 6 h ou até salvar a configuração); 502 se a CLI ou o plugin falhar. |
| GET | `/api/projects/{id}/work-item-columns?provider=` | As colunas do board da fonte, na ordem dela: `["New", "Active", ...]` (até 50). A fonte sem board devolve `[]`. Guardadas por 5 min. |
| GET | `/api/projects/{id}/work-items/{item}?provider=` | Um item com a descrição e os 10 últimos comentários em Markdown e, quando a fonte informa, o pai, os filhos, os relacionados (`related`, até 30), os pull requests (`pulls: [{number, url}]`, até 20; `url` nulo quando a fonte não diz o repositório), o motivo do bloqueio (`blocked_reason`) e os anexos (`attachments: [{name, size, url}]`, até 50). |
| GET | `/api/projects/{id}/work-items/{item}/image?provider=&url=` | Os bytes de uma imagem do corpo ou dos comentários do item. Anexo da fonte sai por ela, com o login; imagem de outro site o daemon baixa direto, sem credencial, só `https` e só de endereço público. Até 10 MB, em png, jpeg, gif, webp ou avif (o tipo sai dos bytes; SVG não passa). 400 se a imagem não está no item; 502 se o download falhar. **Só o token mestre.** |
| GET | `/api/projects/{id}/work-items/{item}/states?provider=` | Os estados para os quais o item pode ir: `[{id, label, current}]`, com o atual em `current`. GitHub: `open` e `closed` (um pull request devolve só o estado atual); Azure DevOps: os estados do tipo do item no processo do projeto (se a lista falhar, só o atual). |
| GET | `/api/work-watch` | Estado da [vigia dos work items](../guias/integracoes/azure-devops.md#vigia-do-board): `{interval_secs, boards: [{provider, label, projects, checked_at, error}], changes: [{provider, id, title, url, kind, from, to, at, projects, seen}], mentions: [{provider, id, title, url, kind, state, updated_at, projects}]}`. `kind` de uma mudança: `added`, `removed`, `commented` (`to` traz quantos comentários chegaram), `state`, `column`, `assignee`, `due`, `blocked` ou `mentioned`. Até 200 mudanças, da mais nova à mais antiga; tudo em memória. Cada leitura publica `work_watch_changed` no WebSocket, com as mudanças novas. |
| POST | `/api/work-watch/seen` | `{provider, id, url?}` → 204. Marca como vistas as mudanças do item, para todos os clientes. `url` é o endereço do item e separa o mesmo número em dois repositórios; sem ele, valem todos com esse número. |
| POST | `/api/projects/{id}/work-items/{item}/state` | Muda o estado do item na origem: `{provider, state}`, com `state` um `id` de `/states` → `{ok: true}`. 400 para um estado que a fonte não aceita, 502 com a mensagem do serviço se ele recusar. Descarta as listas guardadas da fonte. |

O comentário na origem de uma tarefa é `POST /api/tasks/{id}/source/comment` (em [Tarefas](#criar-e-controlar)).

### `/api/repos/status`

`git` traz o estado local e `remote` o estado remoto. `refresh=true` força só a consulta remota; o
estado local segue o cache do git.

`remote` traz o ID do projeto (`project_id`), o nome do repositório (`repo`, no formato
`owner/name`), `url`, `default_branch`, o estado do CI (`ci`, com valores `success`, `failure`,
`pending` ou `none`), `ci_url` e `pushed_at` (último push). As contagens são `open_prs`, `my_prs`,
`my_prs_failing`, `review_requested` e `open_issues`, com a página de cada uma em `links`. Falhas da consulta remota aparecem em
`remote.error` no item correspondente.

Sem `refresh=true`, a rota reaproveita o estado remoto enquanto o cache estiver válido
(`AV_REPO_STATUS_SECS`, padrão 180 s). Em caso de falha geral, o próximo `GET` pode tentar a
consulta de novo.

## Código e assistente

Handlers em `crates/daemon/src/routes/code.rs` e `routes/assistant.rs`. Atendidos por plugins com a capacidade `code_insights`.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/projects/{id}/code?refresh=` | O que um plugin com a capacidade `code_insights` sabe do repositório do projeto: `status` `disabled`, `not_configured` (`{provider, problem}`), `no_remote`, `not_indexed` (`{provider, remote}`) ou `indexed` (com `provider`, `repo`, `local`, `central_files`, `docs`, `used_by`, `outdated`, `vulnerabilities`, `partial`...). Guardado por 5 min; `refresh=true` consulta de novo. Só com o token mestre. |
| GET, PUT | `/api/assistant` | <a id="assistente"></a>O nível padrão do [assistente](../guias/app/assistente.md) e o teto por hora: `{level, actions_per_hour}`, com `level` `full` (o padrão) ou `ask`. O PUT recebe `{level}`. Só com o token mestre, como as outras rotas do assistente. |
| POST | `/api/assistant/open` | `{preset, cwd, settings}`: o preset **Assistente** (o existente, pela marca `builtin`, ou um novo, criado com `{agent?, model?}` do corpo) e a pasta vazia onde a conversa roda (`assistant`, ao lado do banco). A conversa é um chat enviado por `POST /api/tasks` com `preset_id`, esse `cwd` e a meta `assistant.role: "conversation"`. Só com o token mestre. |
| GET | `/api/approvals` | O que espera o clique do usuário em qualquer conversa aberta, a mais nova primeiro: `[{task, actions}]`, com os pedidos pendentes de cada uma, no formato da linha abaixo. Traz os do assistente, os de uma orquestração direta e os que um [bot](../guias/app/bots.md#pedidos-de-aprovação) fez. Os pedidos de uma conversa aberta por `@assistente` vêm na que o chamou, e a resposta vai para o `task_id` do próprio pedido. Só com o token mestre. |
| GET | `/api/tasks/{id}/assistant/actions` | As mudanças que a conversa do assistente pediu, da mais antiga para a mais nova: `{id, task_id, tool, summary, arguments, state, reason?, result?, decided_by?, created_at, decided_at?, expires_at?}`, com `state` `pending`, `done`, `failed`, `denied` ou `expired` e `decided_by` `user`, `level` ou `timeout`. O pedido vence em `expires_at`; sem o campo, 24 horas depois de `created_at`. Também fica `expired`, com o motivo em `result`, o pedido de mesclar, descartar, publicar ou reenviar que perdeu o sentido: a worktree já foi encerrada, ou a tarefa já foi reenviada ou apagada. Na execução de um bot que nenhuma conversa pediu, lista os pedidos dela. Numa conversa que chamou o assistente com `@assistente`, lista os pedidos das conversas dele que ela abriu. Numa orquestração direta (a raiz enviada por `POST /api/tasks` com `meta` `{"orchestration.role": "direct"}`, também só com o token mestre), lista as propostas de plano dela, com `tool` `plan_propose`. 400 se a tarefa não é uma dessas conversas. Só com o token mestre. |
| POST | `/api/tasks/{id}/assistant/actions/{action}` | Responde a um pedido pendente: `{approve, version?}`. `version` é a versão da proposta de plano que você viu (`arguments.version`; sem o campo, 0, a primeira); se ela mudou, aprovar dá 409 e o pedido segue pendente. Aprovado, o daemon executa e devolve o pedido com o resultado; o assistente recebe o fim numa mensagem. Na orquestração direta, aprovar grava o plano e põe a própria conversa para coordená-lo, sem criar tarefa. O bot não recebe a resposta. 409 se o pedido já foi respondido, ou se é o trabalho de uma execução de bot que ainda roda. Só com o token mestre. |
| PUT | `/api/tasks/{id}/assistant/actions/{action}/plan/{item}` | Edita um item da proposta de um plano novo que ainda espera o usuário: `{version, title, description, criteria, dependencies, review_required, integration_required}`. O tipo, o pai e os outros itens não mudam. O item editado conta como aceito. Devolve o pedido, com os campos originais de cada item mudado em `arguments.edited` e `arguments.version` maior. 400 se o plano deixa de ser válido ou já existe no backlog; 409 se a versão é antiga ou o pedido já foi respondido. Só com o token mestre. |
| PUT | `/api/tasks/{id}/assistant/actions/{action}/plan/{item}/accepted` | Aceita um item dessa proposta, ou desfaz o aceite: `{version, accepted}`. Nada executa: o aceite só impede o assistente de mudar o item. Devolve o pedido, com os ids aceitos em `arguments.accepted`; `arguments.revised` guarda como cada item estava antes da última revisão do assistente (nulo no item novo) e `arguments.removed`, os títulos retirados. 409 se a versão é antiga ou o pedido já foi respondido. Só com o token mestre. |
| PUT | `/api/tasks/{id}/assistant/level` | Põe a conversa num nível só dela: `{level}` com `ask` ou `full`, ou `null` para voltar ao padrão. Devolve a tarefa. Só com o token mestre. |
| POST | `/api/tasks/{id}/assistant/ask` | Chama o assistente de dentro da conversa `{id}` (o `@assistente`): `{prompt}`. Devolve `201` com a conversa do assistente, subtarefa de `{id}`, na pasta do projeto e com no máximo a autonomia de `{id}`, que muda sem clique só esse projeto; o resultado volta para `{id}` como entrega. 400 se `{id}` não é de um projeto cadastrado ou já é uma conversa do assistente. Só com o token mestre: não há ferramenta para um agent chamar o assistente. |

## Plugins

Arquivo: `crates/daemon/src/routes/plugins.rs` (regras em `crates/daemon/src/plugins/`). Uso em
[Plugins](../guias/plugins.md); o protocolo do plugin está em [Plugins: manifesto e protocolo](plugins.md). Só
com o token mestre. Ligar, desligar e salvar a configuração já reconciliam o hospedeiro: o plugin sobe, para
ou recebe `config_changed` antes da resposta.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/plugins` | Os plugins que vêm com o app e os da pasta, em ordem de `id`: `[{id, embedded, status, error, dir, manifest, has_settings, enabled, approved, approved_at, changes, digest, content_changed, runtime}]`. `digest` é o resumo SHA-256 do conteúdo atual da pasta, sem `data/` (`sha256:<64 hex>`), e `content_changed` diz que ele é outro que o da aprovação (o manifesto pode ser o mesmo; isso não pede aprovação de novo). `status` é `invalid` (com `error`), `disabled`, `needs_approval` (com `changes`: o que mudou entre `command`, `network`, `scopes` e `max_autonomy`) ou `enabled`. `manifest` traz `{id, name, version, api, description, command, contributes: {events, tools, settings, triggers, connections}, permissions: {network, scopes, max_autonomy}}` (o que ele pede); `approved` é `{network, scopes, max_autonomy, command, version, contributes, digest}` (`digest`: o resumo do conteúdo na aprovação; aprovações antigas não têm). `runtime` é o estado de execução: `not_started`, `starting`, `running`, `blocked` ou `crashed` (os dois com `runtime_reason`) ou `stopped` (ver [Plugins](../guias/plugins.md#estados-de-execução)). |
| POST | `/api/plugins/{id}/enable` | Liga com as permissões que a tela mostrou: `{network, scopes, max_autonomy, command, digest?, actions?, windows_trusted?}`. O app e a CLI enviam o SHA-256 exibido. Quando `GET /api/system` informa `windows_plugin_trust: true`, a execução sem sandbox exige `windows_trusted: true` e o `digest` atual após confirmação do usuário. `actions` traz os ids das ações de `contributes.actions` que já ficam liberadas na política de extensões (o resto dela começa vazio); enviar ações exige incluir em `digest` o resumo apresentado para aprovação (`400` se omitido). Um id fora do manifesto é `409` `approval_mismatch`. Se o resumo informado ou as permissões divergirem do conteúdo atual, `409` com `code` `approval_mismatch`; manifesto inválido, `409` com `plugin_invalid`. Cria a pasta `data` do plugin (`0700`) e, se ele sobe com o daemon, abre o processo. Devolve o plugin. |
| POST | `/api/plugins/{id}/disable` | Desliga e encerra o processo (responde depois de encerrado). Devolve o plugin. |
| POST | `/api/plugins/{id}/restart` | Reinicia o processo de um plugin ligado e aprovado: pede `shutdown`, encerra pelo sandbox e sobe de novo o que roda com o daemon (o sob demanda volta na próxima chamada). Também tira do `crashed` e zera a contagem de quedas. Responde depois de o processo antigo encerrar, com o plugin. Desligado ou precisando de aprovação, `409` com `code` `plugin_not_enabled`. |
| GET, PUT | `/api/plugins/{id}/config` | `{schema, values}`: o esquema das configurações (`{fields: [{key, label, type, options, default, description}]}` ou `null`) e os valores, com os padrões. O PUT recebe o objeto de valores, confere contra o esquema (`400` se não bater) e devolve o mesmo formato. |
| GET | `/api/plugins/{id}/diagnostics` | [Protocolo, métricas, fila e histórico](extensoes.md#diagnóstico) de um plugin aprovado. Só o token mestre. |
| GET, PUT | `/api/plugin-usage` | Como estão os plugins ligados nas últimas 24 horas: `{keep_days, plugins: [{plugin, health, problem, limits, requests, http_requests, origins, failures, crashes, paused_until}]}`. `health`: `ok`, `attention`, `stopped`, `not_ready` (o serviço local não está instalado ou configurado) ou `unused`. `problem.kind`: `failing` (com `outcome`, `host` e `at`), `limit_low` ou `unstable`. `paused_until`: até quando as consultas automáticas esperam o limite do serviço renovar. O PUT recebe `{keep_days}`, de 0 a 90; `0` desliga e apaga. Só o token mestre. |
| GET | `/api/diagnostics` | O uso de plugins e ferramentas para mandar junto de um relato de problema: `{version, system, generated_at, days, keep_days, plugins, tools}`. Conexões, plugins de fora, as ferramentas deles e domínios que não são públicos saem com apelidos. Só o token mestre. |
| PUT, DELETE | `/api/plugins/{id}/secrets/{name}` | Grava (`{value}`, uma linha de até 8192 caracteres) ou apaga um [segredo](plugins.md#segredos) que o manifesto declara, e reinicia o plugin. Devolve o plugin, com os nomes preenchidos em `filled_secrets` e nunca o valor. Nome não declarado: `400`. Só o token mestre. |
| DELETE | `/api/plugins/{id}/secrets` | Apaga os valores que o plugin não declara mais. Com a pasta já removida, todos. `204`. Só o token mestre. |
| GET | `/api/plugins/{id}/source` | O código do plugin instalado, para ler antes de ligar: `{digest, truncated, files: [{path, bytes, text?, link?}]}`, com o `plugin.toml` primeiro e sem a `data/`. Até 300 arquivos; `text` falta num binário, num link (que não é seguido) e acima de 256 KiB por arquivo ou 2 MiB no total. Só o token mestre. |
| GET | `/api/plugins/{id}/logs` | As últimas 500 linhas do log do plugin, mais antigas primeiro: `[{at, stream, level?, line}]`. `stream` é `stderr` (saída de erro do processo), `plugin` (método `log`, com `level`) ou `host` (avisos do daemon: subiu, caiu, linha inválida, lote não confirmado). Vazio se ele nunca rodou desde que o daemon subiu; o histórico fica no arquivo `plugin-logs/<id>.log` ao lado do banco. |

Plugin que não existe responde `404` com `code` `plugin_not_found`.

## Loja e pacotes

Arquivo: `crates/daemon/src/routes/store.rs`. A [loja](../guias/app/loja.md) e o que ela instalou. Só o token mestre alcança estas rotas.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/store` | O catálogo visto por este app: `{state, packages, collections, featured, generated_at?, checked_at?, error?}`. `state` é `ready`, `off` (com `AV_STORE_URL=0`) ou `unpublished` (o app ainda não traz a chave do catálogo). Cada pacote tem os textos em `pt` e `en`, `version`, `sha256`, `size`, `items`, `needs_app` (a versão do agent-vision que ele pede, se esta não serve), `installed`, `update` e `page`, a página dele na vitrine (`about`, `uses`, `example`, `cover`, `shots` e `changes`), que pode faltar. `collections` e `featured` só citam pacotes de `packages`. A resposta vale por 6 h (10 min se a busca falhou, com o motivo em `error` e o catálogo anterior no lugar); `?refresh=true` consulta de novo. O daemon nunca consulta sozinho. |
| POST | `/api/store/try` | Baixa e confere `{id, sha256}` sem instalar, para o app mostrar uma prévia. Devolve o mesmo que `GET /api/packages/{id}/content`. Só tema, visual e mascote têm prévia; os outros respondem `409`. |
| POST | `/api/store/plan` | O que instalar ou atualizar faria com um servidor MCP, uma skill, um preset ou um workflow, sem mudar nada: mesmo corpo do `/install`. Devolve `{id, version, items: [{id, target, change, mine, files, twin}]}`. `target` é o nome que o item tem ou terá, `change`, `create`, `update`, `same` ou `remove`, e `mine`, `edited` ou `gone`, se o usuário o mudou ou apagou. `files` traz `{path, before, after}` com os textos inteiros, e `twin`, a conexão que já fala com o mesmo servidor. `409` nos outros tipos. |
| POST | `/api/store/install` | Instala, ou troca a versão instalada, por `{id, sha256, language?, replace?}`, com o `sha256` que o `GET /api/store` mostrou. `language` (`pt`, o padrão, ou `en`) é o idioma do nome e da descrição que a loja escreve aqui, e `replace`, os itens que o usuário mudou ou apagou e quer como a loja os traz. `409` se o catálogo mudou desde então, se o pacote foi retirado ou se ele pede outra versão do app; `502` se o arquivo não chegou ou não é o do catálogo. Em qualquer erro, nada muda. Um plugin vai desligado para a pasta dos plugins, e atualizá-lo leva a `data/`, a configuração e a aprovação, se ele pede o mesmo. A pasta que não está como a loja ou o app a deixou não é trocada (`409`), o plugin que pede um programa que falta no computador não é instalado (`409`), e o manifesto que pede algo diferente do catálogo é recusado (`502`). |
| GET | `/api/store/media/{sha256}` | Uma imagem da vitrine, em WebP: a do disco ou, na primeira vez, a da loja, conferida pelo resumo. Só as que o catálogo guardado cita; as outras respondem `404`. `502` se ela não chegou ou não é a do catálogo. |
| GET | `/api/packages` | Os pacotes instalados: `{id, version, sha256, name, summary, author, license, items, installed_at, revoked?, digest?, modified?, placed?, edited?}`. `revoked` traz `{action, reason}` se o catálogo guardado retirou aquela versão (`disable` ou `warn`). Num plugin, `digest` é o resumo da pasta como a loja a deixou, e `modified` diz que ela mudou. Um plugin que veio com o app e está no catálogo também aparece, com `sha256` vazio. Não vai à rede. Num servidor MCP, skill, preset ou workflow, `placed` diz o que foi criado (`{item, target, hash}`), e `edited`, os itens cujo texto o usuário mudou. |
| GET | `/api/packages/{id}/content` | O que o app usa de um pacote: os `items` e, em `files`, cada imagem como `{mime, data}`, com `data` em base64. |
| DELETE | `/api/packages/{id}` | Remove o pacote. Num plugin, encerra o processo e apaga a pasta dele, com a `data/`; a configuração fica. Num servidor MCP, skill, preset ou workflow, apaga o que ele criou, menos o que o usuário editou. |

## Benchmarks de modelos

Arquivo: `crates/daemon/src/benchmarks.rs`. Opcional e sob demanda: enriquece o seletor de modelos, a tela Uso e o fallback de
preços de `Manager::model_price`. Quem consulta o serviço é um plugin com a capacidade
[`models`](provedores.md#modelos); o que vem com o app é o do Artificial Analysis. Só o token mestre alcança estas rotas (sem
linha em `scopes.rs`): a chave sai da máquina apenas no pedido ao serviço, quando o usuário dispara a atualização.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/benchmarks` | Estado atual e cache local (nunca chama a rede): `{provider, sources, takes_key, key_configured, ttl_hours, stale, cache}`. `provider` é a fonte em uso (`null`: nenhum plugin ligado oferece) e `sources`, as ligadas. `takes_key` diz se a chave dela se cadastra aqui; a chave nunca aparece. `cache` é `{fetched_at, provider, config, models, truncated}` ou `null`, com os [campos de cada modelo](provedores.md#modelos). `stale` vale também para o cache de outra fonte ou buscado com outra configuração. |
| PUT | `/api/benchmarks/settings` | Escolhe a fonte: `{provider}`. Devolve o estado atualizado. |
| PUT, DELETE | `/api/benchmarks/key` | Salva `{key}` no chaveiro do sistema, numa entrada só da fonte, ou apaga a chave salva (`204`). `400` se a fonte não usa uma. |
| POST | `/api/benchmarks/refresh` | Consulta a fonte (até 10 páginas; passar disso marca `truncated`) num [job](#jobs) `benchmarks.refresh` (`202`) e grava o cache local em SQLite; o `result` é `{models}`, e o estado novo vem de `GET /api/benchmarks`. `400` na hora sem fonte ou sem chave. O job falha, com o motivo em `error`, se o serviço falhar, recusar a chave, estourar a cota ou não devolver nenhum modelo aproveitável (o cache anterior fica). |
| DELETE | `/api/benchmarks/cache` | Apaga o cache local de benchmarks (`204`). |

## Bots e vínculos

Um bot ([decisão 0034](../contribuir/decisoes/0034-bots-genericos-vinculos-e-agendamentos.md)) é um agent com
identidade, missão, vínculos entre projetos e gatilhos. As rotas dos bots e vínculos exigem o token mestre.
Bot ou vínculo inexistente devolve `404` com `code: "bot_not_found"`.

Os gatilhos de PR (`pull_opened`, `pull_updated`, `pull_merged`, `checks_failed` e `checks_passed`) rodam na vigia
(`AV_BOT_PR_WATCH_SECS`): a cada volta, o daemon lista os PRs das origens dos vínculos de cada bot não
pausado (os 30 mexidos por último). A primeira volta depois de ligar um gatilho, ou de devolver o vínculo de um repositório, só registra os PRs abertos; `pull_opened` só dispara com o PR criado depois dela. Cada PR dispara uma vez
por evento (o que já foi visto fica no banco e sobrevive a reinício). Desligar o gatilho ou pausar o bot esquece o
que ele viu já ao salvar. Os de CI disparam uma vez por commit e param no PR que falha mais de três vezes seguidas ([Eventos](../guias/app/bots.md#eventos)). O histórico do bot ganha `trigger_fired` ou `trigger_failed`.

O gatilho `plugin_event` leva `source` `{plugin, trigger}`, o evento de um plugin, e dispara quando ele [avisa](plugins.md#triggersfire): uma
vez por `key`, no projeto do evento ou no da casa. Os gatilhos `task_failed` e `work_item_added` só aceitam a ação `run` e valem nos
projetos que o bot alcança: o da casa e a origem e o destino de cada vínculo. `task_failed` dispara quando o daemon vê
pelo barramento uma tarefa em andamento passar para `failed` (nunca a aberta por um bot, com `meta` `bot.id`, nem uma
subtarefa, nem a interrompida pela parada do daemon, nem a que ainda vai ser reenviada pelo `auto_retry`);
`work_item_added` dispara, a cada leitura de um board pela
[vigia dos work items](../guias/integracoes/azure-devops.md#vigia-do-board), com o item que o gatilho nunca viu ali e
que foi criado depois da primeira leitura (a primeira só registra). Uma vez por cadeia de reenvios ou item, pelo
`client_ref` (`bot:{bot}:{gatilho}:task:{raiz de retry_of}` e `bot:{bot}:{gatilho}:item:{provedor}:{id}:{lugar}`, com hash quando não
cabe; `lugar` é um hash do repositório ou da organização, e a chave sem ele, de antes, continua reconhecida). A execução roda no projeto da tarefa ou do item, com `source` `task_failed` ou `work_item_added`, `meta`
`bot.task`, `bot.item_provider`, `bot.item_id` e `bot.item_url`, ou `bot.plugin`, `bot.plugin_event` e `bot.plugin_url`, e o título da tarefa, o erro e o título do item só
no bloco de dados do pedido.
Toda execução por evento (também a de PR) conta no teto por bot de `AV_BOT_RUNS_PER_HOUR` execuções na última hora;
acima dele nada abre, o histórico ganha `trigger_failed` com o motivo e o PR fica para a volta seguinte.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET, POST | `/api/bots` | Lista os bots ou cria um com `BotInput` (`201`): `{name, description, avatar?, preset_id?, instructions, home_project?, triggers, paused?, link_ids}`, cada gatilho `{id?, event, enabled?, action, prompt, workflow?}` (sem `id`, novo). `action` é `run` (pede ao bot) ou `workflow`, com `workflow: {name, inputs}`. O bot devolvido traz `link_ids` e os vínculos resolvidos em `links`. `409` com nome repetido (sem diferenciar maiúsculas); `404` com preset ou projeto da casa inexistente; `400` com vínculo desconhecido, dois vínculos do mesmo par origem → destino ou avatar inválido. |
| GET | `/api/bots/summary` | A lista da tela: `[BotSummary]`, cada um `{bot, running, last_run, next_schedule, recent}` (execuções em andamento, quando a última começou, o próximo [agendamento](#agendamentos) ligado que pede ao bot e as 5 execuções mais novas, `[{id, title, status, created_at, cost_usd, api_equivalent_usd, cost_estimated}]`, da mais nova à mais antiga). As execuções de todos os bots saem de uma consulta só. |
| GET, PUT, DELETE | `/api/bots/{id}` | Um bot; o PUT troca tudo pelo `BotInput`; o DELETE apaga o bot com histórico e o que os gatilhos viram (`204`); os vínculos ficam. |
| POST | `/api/bots/{id}/run` | Pede ao bot (`BotRunInput`: `{prompt, project_id?, source?, schedule_id?, client_ref?, pull?, parent_id?, context?, continue_id?}`) e devolve a tarefa com `201`. Com `parent_id` (o `@bot` da conversa), a execução nasce como subtarefa dessa tarefa e, sem `project_id`, roda no projeto dela quando o bot o alcança; `context: true` junta ao pedido as últimas mensagens da tarefa (até 12 e 8.000 caracteres); `continue_id` manda o pedido a uma execução parada deste bot pedida pela mesma tarefa, na mesma sessão, em vez de abrir outra (`400` se ela roda, é de outro bot ou de outra tarefa). Na execução nova: autonomia nunca acima da dela (`ask` conta como `edit`), conta nos limites da árvore (`400` acima deles) e o resultado é entregue a ela ([decisão 0022](../contribuir/decisoes/0022-entrega-de-subtarefas.md)); `404` se a tarefa não existe e `400` se ela foi cancelada. Roda em `project_id`, senão no projeto da casa, senão na origem do primeiro vínculo; o preset é o do bot (sem ele, a CLI padrão do projeto); a missão, os vínculos e o PR (se houver) vão nas instruções. Título `"{bot}: {primeira linha do pedido}"`, `meta` `bot.id`, `bot.name`, `bot.source` (e `schedule.id`, `schedule.name`, `bot.pull`). `source` (`manual`, `schedule`, `pull_opened`, `pull_updated`, `pull_merged`, `task_failed`, `work_item_added`) diferente de `manual` é recusado (`400`) com o bot pausado e roda com a menor autonomia entre a do preset (sem `ask`), o `ceiling` de cada vínculo do bot e o teto do projeto onde roda; por evento, nunca acima de `edit`. O disparo por PR leva no título o evento e o PR, e o título do PR vai no pedido só cercado como dado não confiável. O mesmo `client_ref` devolve a tarefa que já existe (`bot:` e `schedule:` são reservados). `400` sem pedido e sem missão, ou sem projeto. |
| GET | `/api/bots/{id}/runs` | As tarefas do bot (`meta` `bot.id`), mais recentes primeiro. `limit`: padrão 50, até 200. |
| GET, POST | `/api/links` | Lista os vínculos com quem os usa (`[LinkSummary]`: `{link, bots: [{id, name}]}`) ou cria um com `BotLinkInput` (`201`): `{name, from_project, to_project, role, read, edit, ceiling, instructions}`. `404` com projeto inexistente; `400` com padrão inválido . |
| GET, PUT, DELETE | `/api/links/{id}` | Um vínculo; o PUT troca tudo (vale para todos os bots que o usam; `400` se deixaria um bot com dois vínculos do mesmo par). Apagar um vínculo que algum bot usa responde `409` com `code: "link_in_use"` e os nomes dos bots; sem uso, `204`. |
| GET | `/api/bots/{id}/events` | Histórico dos gatilhos do bot, mais recente primeiro. `limit` de 1 a 500, padrão 100. |

## Agendamentos

Um [agendamento](../guias/app/agendamentos.md) ([decisão 0034](../contribuir/decisoes/0034-bots-genericos-vinculos-e-agendamentos.md))
roda um bot, uma tarefa comum ou um workflow numa hora marcada. Arquivo: `crates/daemon/src/routes/schedules.rs`; o relógio
(`AV_SCHEDULES`) fica em `crates/daemon/src/scheduler.rs`. Tudo só com o token mestre (sem linha em `scopes.rs`).
Os tipos (`Schedule`, `ScheduleInput`, `Recurrence`, `ScheduleTarget`) estão em `app/src/bindings/core.ts`.
Agendamento que não existe responde `404` com `code: "schedule_not_found"`; entrada inválida, `400`.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET, POST | `/api/schedules` | Lista os agendamentos (na ordem em que nasceram) ou cria um com `ScheduleInput` (`201`): `{name, enabled?, recurrence, target, catch_up?, skip_if_running?}`. `recurrence` é `{every: "once", at}`, `{every: "interval", minutes}` (15 min a 7 dias), `{every: "daily", time: "HH:MM", weekdays}` (1 = segunda … 7 = domingo; vazio = todo dia) ou `{every: "monthly", day, time}` (dia 1 a 28), com a hora local do computador. `target` é `{kind: "bot", bot_id, prompt?}`, `{kind: "task", project_id, preset_id?, prompt}` ou `{kind: "workflow", project_id, workflow, inputs?}`, com as entradas conferidas ao salvar. Nome de 1 a 60 caracteres; `404` com bot, projeto ou preset inexistente; `400` com recorrência inválida ou `once` no passado. Sem `enabled`, liga; sem `skip_if_running`, pula enquanto a anterior roda; sem `catch_up`, não recupera. |
| POST | `/api/schedules/preview` | `{recurrence}` → as próximas 5 datas (ISO 8601, UTC) a partir de agora, sem gravar nada. `400` com a recorrência inválida. |
| GET | `/api/schedules/agenda` | `?days=N` (1 a 31, padrão 7) → `[{schedule_id, at}]`: as execuções dos agendamentos ligados nos próximos N dias, em ordem de data (a linha do tempo da Agenda). `400` fora do intervalo. |
| GET, PUT, DELETE | `/api/schedules/{id}` | Um agendamento (com `next_run`, `last_run`, `last_task` ou `last_workflow` e `last_error`); o PUT troca pelo `ScheduleInput` (o que faltar de `enabled`, `catch_up` e `skip_if_running` fica como estava; `next_run` é recalculado quando a recorrência muda ou o agendamento é ligado); o DELETE apaga só o agendamento (`204`), não as tarefas que ele abriu. |
| POST | `/api/schedules/{id}/run` | **Rodar agora**: abre a execução já (ligado ou não, sem mexer em `next_run`) e devolve a tarefa ou, no alvo `workflow`, a execução (`201`). O erro do alvo (bot pausado, alvo apagado) volta como erro e fica em `last_error`. |
| GET | `/api/schedules/{id}/runs` | As tarefas que o agendamento abriu (`meta` `schedule.id`), mais recentes primeiro. `limit` (padrão 50, até 200). As de workflow saem em `GET /api/workflow-runs?origin=`. |

Na hora marcada, o alvo `bot` abre uma execução do bot (`Manager::bot_run` com origem `schedule`: o bot pausado
recusa) e o alvo `task` abre uma tarefa no projeto pelo preset (ou pelos padrões do projeto), com `meta`
`schedule.id` e `schedule.name`; nos dois, com a autonomia do preset. Com `skip_if_running` e alguma tarefa do
agendamento ainda sem terminar, a vez é pulada (`last_error: "pulado: a anterior ainda roda"`). Apagar o bot ou o projeto do
alvo desliga na hora os agendamentos dele, com `last_error` dizendo que o alvo foi apagado; apagar o preset de um alvo
`task` o deixa sem preset (padrões do projeto), ligado. Desligar (`enabled: false`) e apagar sempre funcionam; ligar
ou editar mantendo o alvo apagado é `400` com o motivo. `once` se desliga depois de rodar. A vez atrasada mais de 2 min
(daemon desligado ou computador suspenso) só roda com `catch_up`; sem ele, ganha a próxima data e `last_error` diz que
foi perdida.

## Workflows

Guia em [Workflows](../guias/app/workflows.md); o YAML em [Formato dos workflows](workflows.md). Arquivo:
`crates/daemon/src/routes/workflows.rs`. Um token com escopo lê e roda; gravar, apagar, listar as ferramentas de plugin e
responder uma confirmação são só do token mestre. O plugin roda com o teto de autonomia dele.

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET, POST | `/api/workflows` | Lista a biblioteca, com as entradas, o maior acesso (`permission`) e os erros de cada um, ou cria com `{name, source}` (`201`); o `name:` do texto é trocado. `409` se já existe. |
| GET, PUT, DELETE | `/api/workflows/{name}` | O texto (`{name, source, hash, diagnostics}`), gravar `{source, base?}` ou apagar (`204`). `base` é o `hash` lido: se o arquivo mudou desde então, `409`. Grava também com erros, que voltam em `diagnostics`. |
| POST | `/api/workflows/{name}/run` | `{project, inputs?, attachments?}` → a execução (`201`). `attachments` são nomes de `POST /api/attachments` e só valem com o token mestre (`403`). `400` com erro no workflow, entrada faltando ou arquivo que não existe. |
| POST | `/api/workflow-check` | `{source, name?}` → os problemas do texto, sem gravar. |
| GET | `/api/workflow-templates` | Os modelos de partida; `language=pt` (padrão) ou `en`. |
| GET | `/api/workflow-tools` | As ferramentas de plugin que um passo pode chamar e, em `skipped`, o que ficou de fora e por quê. `project` filtra pelo projeto. Sobe os plugins parados. |
| GET | `/api/workflow-runs` | As execuções, mais recentes primeiro, com o andamento e sem o YAML. Filtros: `project`, `status`, `open=true` (só as que não acabaram), `origin` (o id do agendamento ou bot que pediu) e `limit` (até 500). |
| GET | `/api/workflow-runs/{id}` | `{run, steps, usage?}`: a execução, com o YAML que rodou, cada passo e o que cada um gastou (custo, equivalente em API e tokens). Uma tarefa apagada sai da conta. |
| POST | `/api/workflow-runs/{id}/cancel` | Cancela. `409` se já acabou. |
| POST | `/api/workflow-runs/{id}/resume` | Uma execução nova, que aproveita os passos que terminaram bem (`201`). |
| GET | `/api/chat-commands` | Os [comandos do agent-vision](../guias/app/chat.md#comandos-do-agent-vision): `[{name, title, description?, text, hint?, source, access, problem?}]`. Com `?task=`, só os que o projeto da conversa alcança. Para rodar um, mande `/<name> texto` a `POST /api/tasks/{id}/messages`: a resposta é a conversa, com um evento `chat_command`. Os dois só com o token mestre. |
| POST | `/api/workflow-runs/{id}/answer` | `{step, decision, comment?, edited?}`, com `decision` `approve`, `redo` ou `reject`. `edited`, só ao aprovar, é a resposta em JSON do passo revisado como a pessoa a deixou; `400` se ela não passa no `schema` ou na ordem do laço. `409` se já foi respondida. |

## Jobs

Operações longas pedidas pelo usuário rodam em segundo plano ([decisão 0017](../contribuir/decisoes/0017-operacoes-longas-como-jobs-e-tela-de-atividade.md)):
a rota que as inicia responde `202` com o job, e o andamento chega por `job_changed` no
[WebSocket](websocket.md). Fechar o app só interrompe um job se o daemon [parar junto](../comecar/daemon-e-app.md#ao-fechar-a-janela); reiniciar o daemon, sempre. Os terminados ficam
na lista por 24 horas, até 50.

| Método | Rota | O que faz |
| ------ | ---- | --------- |
| GET | `/api/jobs` | Os jobs em andamento e os terminados recentes, mais novos primeiro. Um token com escopo vê só os jobs do escopo que tem; os de hoje (benchmarks, sessões, uso) são todos só do token mestre. |
| GET | `/api/jobs/{id}` | Um job. `404` (`job_not_found`) se não existe ou o token não o alcança. |
| POST | `/api/jobs/{id}/cancel` | Pede o cancelamento: o job para no próximo ponto seguro e termina `cancelled`. `400` se o job não aceita cancelar, `409` se já terminou. Só o token mestre. |

Um job é `{id, kind, target, subject?, status, started_at, finished_at?, progress?, cost_usd?, error?,
result?, cancellable, cancel_requested}`:

- `kind`: `benchmarks.refresh`, `sessions.scan`, `projects.clone`, `projects.fetch`,
  `usage.recalculate` ou `service_assist`. `target` é o alvo em texto (vazio quando a operação é única); pedir de novo o
  mesmo `kind` e `target` com um job rodando devolve esse job.
- `status`: `running`, `done`, `failed` (motivo em `error`) ou `cancelled`.
- `progress`: `{step, total, label?}`, quando a operação sabe quantos passos tem. `cost_usd` é o custo até
  agora.
- `result`: o que a operação produziu, ou uma referência a isso.

## WebSocket e MCP

| Método | Rota | Descrição |
| ------ | ---- | --------- |
| GET | `/api/ws` | WebSocket do barramento (para token com escopo, `events:read`): `task_updated`, `task_event`, `task_partial`, `task_deleted`, `task_note`, `task_watches`, `projects_changed`, `presets_changed`, `job_changed` (só os jobs que o token alcança) e `resync`. Com `stats:read`, também `limits_updated` e `sessions_changed`; com `work_items:read`, `work_watch_changed`; com `workflows:read`, `workflows_changed` e `workflow_run_changed`. Os outros avisos são só do token mestre. Ver [WebSocket](websocket.md). |
| GET | `/api/speech` | WebSocket de um ditado reconhecido por um plugin ([protocolo](websocket.md#ditado)). Só o token mestre. |
| POST | `/mcp/{task}` | Servidor MCP (Streamable HTTP sem sessão, só JSON-RPC por POST) de cada tarefa; o id no caminho identifica quem chama. Ver [MCP](mcp.md) e [Orquestração](../guias/orquestracao.md). |

## Extensões de plugins

`GET /api/plugins/{id}/extensions` lê e `PUT /api/plugins/{id}/extensions` substitui as concessões de um plugin ligado. Só o token mestre. Um plugin que vem com o app só aceita `projects` (sem credenciais nem arquivos), `only_listed_projects` e `tools_without_preset`; o resto é `400` com `code` `plugin_embedded`. Desligar ou aprovar de novo remove as concessões. Consulte [Extensões](extensoes.md).

`POST /api/plugins/{id}/actions/{action}` executa uma ação registrada com `{task_id?,screen?,interaction?}`, só pelo token mestre. A [interação](extensoes.md#blocos-interativos) traz `{id,values}` e a resposta contém o painel atualizado. Pedido inválido é `400`; ação ou contexto desconhecido, `404`; projeto fora da política, `403`; plugin desligado ou sem a interação negociada, `409`; só a falha do próprio plugin é `502`.

`POST /api/plugins/{id}/projects/{project}/items` cria um item com `{title,body?}` ou atualiza com `{id,title,body?}`. Só o token mestre. Plugin desligado, sem a contribuição ou projeto fora da política: `409` com o motivo; falha do plugin: `502`.
