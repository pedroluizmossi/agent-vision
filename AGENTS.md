# AGENTS.md

agent-vision é um orquestrador local de agents de IA. Ele delega tarefas para as CLIs **Claude
Code** (`claude`), **Codex** (`codex`) e **Oh My Pi** (`omp`), guarda tudo em SQLite e mostra o
andamento ao vivo pela CLI `av`, pela API HTTP/WebSocket e pelo app desktop (Tauri + React).

O uso, a API e as variáveis de ambiente estão no `README.md`. Este arquivo explica como o código
está organizado e as convenções para mexer nele.

## Mapa do repositório

```
crates/core    (av-core)    domínio, adapters das CLIs, Manager e SQLite
crates/daemon  (av-daemon)  axum: REST + WebSocket em 127.0.0.1:7317, terminais PTY
crates/cli     (av)         CLI; `av daemon` sobe o daemon
app/                        React + Vite (UI)
app/src-tauri               shell Tauri; sobe um daemon embutido
```

- **O daemon é o dono dos processos.** Tarefas e terminais rodam nele. Fechar a CLI ou a UI não
  encerra os agents (exceto o daemon embutido do app, que termina junto com ele).
- `cargo build` na raiz ignora o crate Tauri (`default-members`), que precisa de webkit2gtk.
  Use `cargo build -p agent-vision-app` ou `pnpm tauri build`.

### `crates/core`

- `model.rs`: `AgentKind`, `Autonomy`, `TaskSpec`, `Task`, `TaskStatus`, `EventKind`, `TaskEvent`,
  `BusMessage`, `Project`. Serializados em `snake_case`.
- **Tipos do TypeScript gerados (ts-rs):** os tipos que a API devolve levam `#[derive(ts_rs::TS)]` e
  `#[ts(export, export_to = "core.ts")]`; o `cargo test` grava `app/src/bindings/core.ts` (configuração em
  `.cargo/config.toml`), e o `app/src/api.ts` (e `lib/sessions.ts`) reexportam de lá. Mudou um desses tipos?
  Rode `cargo test -p av-core export_bindings` e commite o arquivo gerado; o CI falha se ele ficar diferente.
  Um tipo novo que vai para o app ganha os dois atributos, e os tipos que ele usa também. Regras do
  ts-rs: `skip_serializing_if` só vira campo opcional (`?:`) com `default` junto; sem `default`, use
  `#[ts(optional)]`. `serde_json::Value` leva `#[ts(type = "unknown")]`; nomes diferentes no TS usam
  `#[ts(rename = "...")]` (`Provider` → `IntegrationProvider`, `Session` → `LocalSession`). Só o core gera:
  os testes de cada crate rodam num processo próprio e o export reescreve o arquivo, então tipos do daemon
  (`TerminalInfo`, `WebhookSettings`, `SystemInfo`, `DaemonHealth`, os de query string como `TaskFilter`)
  continuam escritos à mão no `api.ts`. Para envio, `TaskSpecInput` (só `agent`, `prompt` e `cwd`
  obrigatórios) cobre os campos com `#[serde(default)]`.
- `adapters.rs`: para cada CLI, `build_invocation` monta argv e stdin (autonomia, função, modelo e
  retomada de sessão em `Turn`) e `parse_line` normaliza o JSONL da CLI em `EventKind`. Testes
  unitários no fim do arquivo usam linhas JSONL reais.
- `catalog.rs`: lista os modelos que cada CLI oferece (`GET /agents/{kind}/models`), com nome,
  descrição e provedor, e timeout. O `Manager` guarda o catálogo por 10 min (`cache.rs`).
- `cache.rs`: `TtlCache`, cache com validade e um lock por chave (chamadas simultâneas carregam
  uma vez só). Usado no catálogo de modelos e no estado do git (5 s, limpo quando uma tarefa
  termina).
- `manager/`: o `Manager`, com um `impl Manager` por assunto. `mod.rs` tem `Manager`, `Inner`, `Limits`,
  `Health`, a construção e o `broadcast` de `BusMessage`; `runner.rs` o `Runner` (uma tarefa rodando:
  esperas, execução da CLI, eventos, fim do turno); `tasks.rs` o ciclo de vida (submit, cancel via SIGTERM
  no grupo e depois SIGKILL, retry, `send_message` que retoma a sessão num processo novo por turno);
  `task_data.rs` consulta e manutenção das tarefas; `delegation.rs`, `projects.rs` (e worktrees),
  `presets.rs` (e modelos de tarefa), `accounts.rs` (contas do Claude), `sessions.rs` (indexação e comms),
  `limits.rs` (limites de uso e preços), `settings.rs` e `stats.rs`. Método usado por outro arquivo do
  módulo fica `pub(super)`, não mais aberto que isso.
  `Manager::github_status` (`manager/projects.rs`) tem cache independente do git local, com validade em
  segundos definida por `Limits.github_status_secs` (`AV_GITHUB_STATUS_SECS`, padrão 180). Adicionar ou
  remover um projeto invalida o cache do GitHub. Terminar uma tarefa invalida o cache do git local.
- `Task.pinned`/`Task.notes` são do usuário (`Manager::annotate`); `Runner::save` relê os dois do
  banco antes de gravar, para o fim da tarefa não apagar o que foi marcado enquanto ela rodava.
- Chats do painel: `TaskSpec.chat`. `TaskFilter.chat`/`StoreFilter.chat` (o daemon usa `Some(false)` quando
  a query não traz `chat`, então listas, contagens e CSV ficam sem eles); `Manager::promote_chat`
  (`POST /api/tasks/{id}/promote`) desliga a marca e `Runner::save` relê a marca do banco.
- Critérios de aceite: `TaskSpec.criteria`, normalizados e acrescentados às instruções no `submit_inner`
  (sem repetir no reenvio) e ao prompt da revisão automática.
- Revisão automática: `TaskSpec.review_with` (preset). No fim do `Runner::run`, concluída com a
  worktree aberta, `start_review` cria uma subtarefa só leitura com o diff no prompt.
- Tentativa automática: `TaskSpec.auto_retry` (até 3). No fim do `Runner::run`, uma falha no primeiro
  turno chama `schedule_auto_retry`, que espera `Limits.retry_delay_secs` × tentativa e usa
  `retry_inner(id, true)` (reenvio com uma tentativa a menos).
- `Project.paused` (`set_project_paused`, `POST /api/projects/{id}/pause`): o `Runner` espera retomar
  (`WaitReason::Paused`) antes da vaga; subtarefas não param.
- `Task.waiting` (`WaitReason`: schedule, dependency, slot, paused) é gravado pelo `Runner` antes de cada espera
  e limpo quando a CLI abre ou o estado muda; o app mostra com `components/WaitReason.tsx`.
- Interrompidas: `build` marca como falha (com `interrupted`) o que rodava quando o daemon caiu e guarda as
  tarefas do usuário em `Inner.interrupted`; com `Limits.resume_interrupted` (`AV_RESUME_INTERRUPTED`),
  `serve` chama `resume_interrupted`, que faz `send_message` com `RESUME_MESSAGE`.
- Eventos: `Runner::emit` junta em `pending` e `flush_events` grava numa transação (`Store::append_events`)
  e só depois publica no bus. No `execute`, as linhas já prontas no stdout (até `EVENT_BATCH`) entram
  na mesma transação; `save` sempre grava os pendentes antes.
- `Manager::health` (`GET /api/health`: tarefas, ouvintes, `bus_lagged`, tamanho do banco) e
  `active_seqs` (o `resync` do WebSocket leva o último `seq` das tarefas ativas).
- `Task.failure` (`FailureKind::classify`, `model.rs`): no fim de um turno com falha, `Runner::failure_kind`
  lê stderr, erros e o resultado; o app mostra a ação sugerida em `components/FailureHint.tsx`.
- Tempo máximo: `TaskSpec.timeout_secs`; `Runner::execute` encerra a CLI no prazo (mensagem com
  `TIMEOUT_MARK`, que vira `FailureKind::Timeout`).
- Tarefa agendada: `TaskSpec.start_at`/`repeat_daily`; `Runner::run` espera o horário (relendo o
  relógio a cada minuto) antes de tudo, e `schedule_next` cria a repetição. Ao subir, `build` não
  marca como interrompidas as agendadas que não começaram e `serve` chama `resume_scheduled`.
- `Task.labels` (etiquetas) seguem o mesmo caminho: `annotate` recebe a lista inteira e normaliza com
  `normalize_labels` (`model.rs`; o app repete a regra em `lib/labels.ts`), `Runner::save` relê,
  `retry` copia (em `submit_inner`, por `retry_of`). Filtro `TaskFilter.label` / `?label=` (store com
  `json_each`), contagem em `GET /api/labels`. UI: `components/TaskLabels.tsx` (editor na `TaskView`,
  `LabelList` nos cartões do `Board` e na lateral; clicar filtra o quadro, `BoardFilter.label`).
  Etiquetas automáticas: `LabelRule` (`model.rs`), `Manager::label_rules`/`set_label_rules` (chave
  `label_rules` em `settings`), aplicadas no `submit_inner` só sem pai; UI em `LabelRulesSettings`.
- Tarefa encadeada: `TaskSpec.after`; `Runner::wait_dependency` espera a anterior concluir (bus +
  checagem a cada 2 s) antes da fila; se ela falhar, a tarefa é cancelada sem abrir a CLI.
- Fila por projeto: com `Limits.max_running` (`AV_MAX_RUNNING`), `Runner::run` espera uma vaga
  (`slot_for`: um `Semaphore` por projeto, FIFO) antes de abrir a CLI; cancelar quem espera não roda
  nada. Subtarefas não entram na fila (o pai ocupa a vaga e as espera). `Manager::start_now`
  (`POST /api/tasks/{id}/start-now`, `av start`) marca a tarefa em `forced` e acorda o `Runner`
  (`force_wake`), que pula horário, dependência, pausa e vaga.
- Teto diário: `Limits.max_daily_cost` (`AV_MAX_DAILY_COST`) e `ProjectDefaults.max_daily_cost` do
  projeto; `submit_inner` recusa envios do usuário (sem pai) quando `spent_last_day` /
  `project_spent_last_day` passam do teto.
- `Manager::wait_tasks` (`POST /api/tasks/wait`, `av wait`) espera tarefas terminarem com prazo.
  `Manager::activity` (`GET /api/tasks/activity`, `TaskActivity`) dá o último evento de cada tarefa;
  o app marca as paradas com `lib/stall.ts` + `components/StallBadge.tsx` (limite `stallMinutes`).
- Prompts favoritos: `Manager::favorite_prompts`/`set_favorite_prompts` (chave `favorite_prompts` em
  `settings`, `GET`/`PUT /api/prompts/favorites`, `av favorites`); o `bundle.rs` também leva eles e as
  regras de etiqueta.
- `duplicate_preset`/`duplicate_template` (`POST /api/presets|templates/{id}/duplicate`) copiam com
  nome livre (`copy_name`). `preset_usage` (`GET /api/stats/presets`) traz o uso de cada preset.
- `orchestration.rs`: ferramentas que um agent usa para delegar a outros (`delegate`, `wait`,
  `result`, `send`, `cancel`, `merge`, `discard`, `list_agents`). A tabela `TOOLS` é a fonte
  única: dela saem o JSON Schema do MCP e a extensão do Oh My Pi (`omp_extension.ts`, embutida
  com `include_str!`). `call` executa em nome da tarefa que chamou, e uma tarefa só alcança as
  próprias subtarefas. As regras ficam no `Manager`: `delegate` (limites de `Limits`, autonomia
  nunca maior que a do pai, worktree por padrão para quem escreve), `wait_tasks`, e `cancel` /
  `delete_task` em cascata. `Task.parent_id` e `Task.root_id` formam a árvore.
- `presets.rs` + `Preset` em `model.rs`: agents pré-configurados (CLI, modelo, autonomia,
  instruções, para quem delega, teto de custo). O CRUD e a validação ficam no `Manager`
  (`create_preset`, `update_preset`, `delete_preset`); `presets.rs` só traz os exemplos gravados
  uma vez num banco novo. **A tarefa copia o preset no envio** (`submit_inner` preenche `role`,
  `instructions`, `delegates_to` e `max_cost_usd` a partir de `TaskSpec.preset_id`, e acrescenta
  `Project.instructions` do projeto mais específico que contém a pasta; tudo isso fica em
  `prepare_spec`, que também serve a prévia `Manager::preview`/`POST /api/tasks/preview`), então
  editar um preset nunca muda tarefas existentes. `adapters.rs` leva as instruções (`persona`)
  e o teto (`Turn.budget_usd`) para cada CLI.
- `template_vars.rs`: variáveis `{{nome}}` dos modelos (`run_template` recebe os valores; o app repete a
  regra em `lib/template-vars.ts` e pede os valores no `TemplateVarsDialog`).
- `bundle.rs`: exporta/importa presets e modelos (`/api/config/export` e `/import`, `ConfigBundlePanel`),
  ligando delegação, preset e projeto por nome/caminho.
- `export.rs`: conversa de uma tarefa em Markdown (`GET /api/tasks/{id}/export`, `av export`,
  menu Exportar da `TaskView` em `components/TaskExport.tsx`).
- Limites dos planos por assinatura: `EventKind::RateLimit` (do `rate_limit_event` do Claude) não vai
  para o log; `Runner::emit` entrega a `Manager::record_limits`, que guarda o último estado por agent
  (chave `usage_limits` em `settings`, por agent e conta: `AgentLimits.account`, a pasta do Claude; as tarefas
  usam a conta principal, que `usage_limits()` põe primeiro) e publica `BusMessage::LimitsUpdated`.
  `statusline.rs` também instala/remove o repasse (`install`/`remove`, `Manager::set_claude_statusline`, botão na aba
  Contas): troca só o `statusLine` do `settings.json` da conta (seguindo link, guardando o anterior em
  `<AV_LIMITS_DIR>/statusline-backup/`) por `statusline.sh '<comando de antes>'`; o script acha a conta pelo
  `CLAUDE_CONFIG_DIR` na hora. É a única escrita nas pastas do Claude, e só a pedido do usuário.
  `statusline.rs` lê os limites que o statusline do Claude Code grava em `<AV_LIMITS_DIR>/claude_code/<conta>.json`
  (o JSON do statusline, ou só `{rate_limits}`), em cada passada do indexador (`Manager::statusline_limits`). O Codex não manda no
  stream: no fim do turno, `sessions::codex_limits` lê o fim da sessão da tarefa. `GET /api/limits`;
  no app, `lib/limits.ts` + `components/UsageLimits.tsx` (bloco `limits`, tela de Uso e aviso no Delegar).
- Custo: `cost.rs` (`usage_cost`) é a regra única (custo informado pela CLI, estimativa pelo preço, plano por
  assinatura vira equivalente em API), usada pelo `Runner::finish_turn` (fim de cada turno, todas as CLIs) e
  por `Manager::session_cost`. Nas tarefas o custo fica **gravado** (`cost_usd`, `api_equivalent_usd`,
  `Task.usage_by_model` com tokens e custo informado por modelo), porque os tetos, `/api/stats/usage` e
  `/api/stats/top-tasks` somam em SQL e o plano de cada turno não volta depois; as sessões são calculadas na
  consulta. No Codex, `finish_turn` lê plano e modelo da sessão (`sessions::codex_turn`) e estima com
  `ModelPrice::cost` pelos tokens do turno (`TokenUsage.cached` separa o cache). O preço vem
  de `Manager::model_price`: chave `model_prices` em `settings`, catálogo do Oh My Pi (`catalog::codex_price_in`)
  e a tabela embutida `catalog::OPENAI_PRICES` (atualize junto com a página de preços da OpenAI). Com plano
  por assinatura vai para `Task.api_equivalent_usd`; senão soma em `cost_usd` com `cost_estimated`.
- `estimate.rs`: estimativa de custo e duração do Delegar (`GET /api/stats/estimate`, `Manager::estimate`,
  amostras em `Store::estimate_samples`; no app, `lib/estimate.ts` + `components/EstimateHint.tsx`).
- `formats.rs`: contagem das linhas de log que nenhum parser reconheceu (`Tally`, `FormatWatch` no `Manager`),
  por agent e origem (stream das tarefas em `adapters::parse_line`, sessões em `session_stats::parse_lines`).
  Cada parser devolve o nome do tipo que não leu; os tipos que não trazem uso ficam nas listas `*_IGNORED`,
  cada um com o motivo. Exposto em `GET /api/system`, `GET /api/health` e na aba Sistema (`FormatsSection`).
- `store.rs`: SQLite (ver **Armazenamento**).
- `sessions.rs`: sessões locais das CLIs (`SessionReader`, exposto em `GET /api/sessions` e
  `GET /api/sessions/{agent}/{id}`; as sessões filhas, fora da lista, abrem pelo arquivo do índice com
  `indexed_conversation` e `GET /api/sessions/{agent}/{id}/info`). Mensagens de outros agents que a CLI
  não grava como texto (Codex `agent_message`, Oh My Pi `irc:incoming` e `async-result`) entram na conversa
  no envelope `<agent-message from kind encrypted>`, que o app lê em `lib/agent-messages.ts` junto com as
  tags do Claude. Lê o histórico de `~/.claude` (ou `CLAUDE_CONFIG_DIR`) e das outras contas do Claude
  (`Homes.claude`: a principal primeiro, depois `AV_CLAUDE_HOMES` ou as `~/.claude-*` com `projects`; a conta é o
  nome da pasta, `claude_account`/`claude_account_of`, e vai em `Session.account`),
  `~/.codex` (ou `CODEX_HOME`) e `~/.omp/agent`, **só dentro dos projetos cadastrados**. É
  somente leitura: nunca escreva nesses diretórios. `session_place` acha a pasta e a conta de uma sessão para
  `Manager::continue_session` (`POST /api/sessions/{agent}/{id}/continue`, `ContinueSessionDialog`) e para o
  terminal. `TaskSpec.account` (validada em `prepare_spec`, herdada por subtarefas e revisão do Claude) faz o
  `Runner::execute` passar `CLAUDE_CONFIG_DIR` (`Manager::claude_home_for`); `TerminalSpec.config_dir` idem.
  As pastas ficam em `SharedHomes` (do `Manager`, `session_homes_handle`; o `SessionReader` do daemon lê o mesmo):
  `set_session_homes` recebe as achadas sozinhas e aplica a chave `claude_accounts` de `settings`
  (`ClaudeAccountsSetting`: automático ou lista própria, mais apelidos); `set_claude_accounts`
  (`PUT /api/accounts/claude`, aba Contas em `components/ClaudeAccountsSettings.tsx`) valida, troca as pastas e
  apaga do índice as sessões e limites das contas que saíram (`Store::forget_claude_sessions_outside`).
  `AgentInfo.accounts` (`GET /api/agents`) leva nome e apelido para o Delegar e o cartão de limites.
  `search` (`GET /api/sessions/search`, seção "Sessões locais" da `SearchView`) procura o texto sem
  acentos nos títulos, mensagens e nomes de ferramentas, com limites de sessões, bytes e tempo; os
  trechos usam os marcadores `MARK_START`/`MARK_END` do `store.rs`.
- `session_stats.rs`: indexação das sessões locais. `scan` lê só o que cada arquivo ganhou desde a última
  passada (`session_files`: posição e `ParseState`; baldes por hora e modelo em `session_usage`), deixa de
  fora as sessões de tarefas do av (`Store::task_session_ids`) e devolve leituras de limite do plano, que
  `Manager::merge_limits` junta às guardadas. O daemon chama `Manager::scan_sessions` a cada
  `AV_SESSION_SCAN_SECS`. O custo é calculado na consulta (`session_cost`: o gravado pelo Oh My Pi, ou o
  preço do modelo; plano por assinatura vira equivalente em API). Rotas `/api/sessions/stats`, `/active`,
  `/scan`, `/{agent}/{id}/stats` e `?source=` em `/api/stats/usage`.
- `comms/`: comunicação entre agents (quem criou quem, quem falou com quem). `mod.rs` tem os tipos e a
  resolução comum; cada CLI tem um submódulo (`claude.rs`, `codex.rs`, `omp.rs`) com `line` (extrator,
  chamado por `comms::extract` em `session_stats::parse_lines`), `sidecar` (arquivos ao lado do filho, como
  o `.meta.json` do Claude), `children` (sessões filhas para `sessions::indexable_sessions`; o Claude usa
  `claude_subagents` em `sessions.rs`) e `resolve` (passo próprio no fim do `session_view`). No Codex o
  filho é um rollout solto: `read_session` marca o dono pelo `session_meta` (`codex::owner`: a raiz,
  `session_id`) e `collect_sessions` o tira da lista (`SessionList.children`); a chave do subagente é o
  thread id do filho (`SubAgentActivity` no pai, `thread_spawn` no filho), a das mensagens é o hash do texto
  (cifrado `gAAAA…` do pai para o filho, igual nas duas pontas), a resposta `FINAL_ANSWER` vira relatório
  final (`handback`) e `codex::resolve` troca os caminhos de agent (`/root/eco`) pelas sessões da árvore. O estado entre
  trechos fica em `CommsState`, um campo por CLI. O extrator grava só a ponta vista em `comms_events`; a resolução (`session_view`,
  `session_tree`, `task_view`) liga as pontas na consulta pela chave nativa (`msg_id`, `toolUseId`, o
  `agentId` do relatório final) ou, sem chave (pai → subagente), por texto e horário (`Confidence::Inferred`).
  As tarefas do av entram pela árvore de delegação. `sessions::indexable_sessions` inclui os subagentes do
  Claude, do Codex e do Oh My Pi (`SessionFile.parent`), cujo uso soma no pai. No Claude, os teammates do
  agent teams não citam a chamada no `.meta.json`: o pai liga pelo `agentId` do resultado do `Agent`
  (`CommsEvent::Bound`), e as mensagens `<teammate-message>` ligam por nome, texto e horário em
  `claude::infer` (`team-lead` é o pai, os outros nomes vêm do `agentType` de cada filho). O `result` do
  último `idle_notification` de cada teammate vira o relatório final dele (chave `idle:<agentId>`). Mudou o que
  um extrator grava? Suba `comms::INDEX_VERSION`, e o `Store::open` reindexa as sessões. No Oh My Pi (`omp.rs`), os filhos
  (`task` e workers do `vibe_spawn`, `LinkKind::Worker`) ficam em `<pasta-do-pai>/<nome>.jsonl` (netos em
  `<nome>/<nome>.<filho>.jsonl`) e ligam pelo caminho (chave `<pai>/<nome>`); `vibe_send`, o IRC
  (`write` em `agent://<nome>`) e o relatório final (`async-result`) não têm id, e `omp::resolve` acha a
  sessão pelo nome (`Main` é a raiz) e liga por texto e horário. Rotas `/api/sessions/{agent}/{id}/comms`,
  `/api/tasks/{id}/comms`, `/api/comms/tree` e `/api/comms/pending`.
  No app: tipos `NodeRef`, `AgentLink`, `AgentMessage`, `CommsView` e `CommsTree` em `api.ts`; hooks e regras
  puras em `lib/comms.ts` (prefixo de cache `comms`, invalidado quando a árvore de tarefas muda e ao reindexar
  sessões); aba Comunicação em `components/CommsPanel.tsx` (`SessionView`, `av.sessionView`, e `TaskView`; a lista
  de mensagens alterna entre as do nó e as de `CommsTree.messages` com `av.commsScope`) e o
  bloco `commsPending` da visão geral em `components/CommsPending.tsx`. Preferências `commsPendingDays` e
  `commsShowInferred`.
- `git.rs`: estado do git de um projeto com `git2` (libgit2 vendorizada, sem rede/OpenSSL),
  exposto em `GET /projects/{id}/git`. **Não troque por chamadas ao binário `git`**: o
  `git status` executa comandos da config do repositório (`core.fsmonitor`, filtros) e os agents
  editam essas pastas. Também cuida das worktrees das tarefas isoladas (`TaskSpec.isolated`):
  `recent_commits` (histórico da branch, ligado às tarefas pelo `worktree.commit` em `GET /api/projects/{id}/commits`),
  `file_index` (arquivos do projeto para o `@arquivo` do Delegar, `GET /api/projects/{id}/file-index`),
  `create_worktree` (branch `av/<id>`), `review` (diff contra o commit de partida), `merge`
  (commit do que estiver solto + fast-forward ou commit de merge, sem sobrescrever mudanças
  locais do projeto) e `remove_worktree`. `patch` gera o diff da worktree como `.patch`
  (`Manager::task_patch`, `GET /api/tasks/{id}/patch`, `av diff --patch`, Baixar .patch no `ReviewDialog`). O agent roda em `Task::run_dir()`, não em `spec.cwd`.
- `integrations.rs`: integrações embutidas (GitHub, Azure DevOps) atrás da trait `Integration`.
  A configuração (`IntegrationSettings`, tela Configurações → Integrações) fica na tabela
  `settings` do SQLite; `sources` decide quais valem para um projeto (GitHub pelo remote, Azure
  DevOps pelo board configurado ou pelo remote). Chamam as CLIs `gh`/`az`, que já têm o login do
  usuário; o daemon não guarda tokens. Leem issues/work items (`TaskSpec.source` guarda a origem) e
  comentam neles (`Integration::comment`, `POST /api/tasks/{id}/source/comment`, `SourceCommentDialog`). Um serviço novo é uma variante em `Provider`/`Source` e uma implementação de
  `Integration`.
  `Integrations::github_status` consulta os remotes GitHub dos projetos cadastrados em lotes de até
  50 repositórios por host com `gh api graphql --hostname <host>`.
- `tests/manager.rs`: testes de integração com uma CLI falsa (script shell) via
  `Manager::with_binaries` e `Store::in_memory()`.

### `crates/daemon`

- `lib.rs`: `router()` junta as rotas e aplica as camadas, `Config::from_env()` (`AV_ADDR`, `AV_DB`,
  `AV_ALLOWED_ORIGINS`) e a segurança: só `127.0.0.1`, `Host` local (contra DNS rebinding) e
  `Origin` numa lista permitida (Vite dev em `:1420` e Tauri). Não afrouxe essas checagens: o
  daemon executa processos com acesso ao disco.
- `routes/`: handlers por assunto (`tasks`, `projects`, `sessions`, `stats`, `presets`, `settings`,
  `system`, `terminals`, `ws`), cada um com `pub(crate) fn routes() -> Router<AppState>` e as structs de
  query/body que só ele usa; `routes/mod.rs` tem os helpers comuns (`blocking`, `respond`, `error`,
  `manager_error`). Rota nova vai no arquivo do assunto; as camadas (`guard`, CORS) são aplicadas no
  `router()` depois dos `merge`, então valem para todas.
- `mcp.rs`: servidor MCP (Streamable HTTP sem sessão) em `/mcp/{id da tarefa}`, só JSON-RPC por
  POST. O id no caminho identifica quem delega. `serve` liga a orquestração com
  `Manager::enable_orchestration`, e `adapters.rs` injeta o endpoint em cada CLI
  (`Turn.orchestration`): `--mcp-config` no Claude, `-c mcp_servers.agent_vision.*` no Codex e
  `--extension` + `AV_MCP_URL` no Oh My Pi, que não aceita servidor MCP por execução.
- `editor.rs`: "Abrir no editor" (`AV_EDITOR` em `Config.editor`); só abre pastas de tarefas e projetos
  que o daemon conhece, nunca um caminho vindo do cliente.
- `webhook.rs`: webhook de fim de tarefa. `serve` chama `webhook::spawn`, que segue o barramento e,
  na transição para um estado final, faz o POST (reqwest). Configuração na tabela `settings`
  (`Manager::load_setting`/`save_setting`, chave `webhook`); o core continua sem rede. A configuração
  filtra por `projects` e `labels`.
- `integrations.rs`: rotas `/api/integrations*` (configuração e teste) e
  `/api/projects/{id}/integrations` e `/work-items`. `GET /api/system/tools` usa `Integrations::check`
  (versão, conta e extensão do `az`, rodando as CLIs).
- `terminal.rs`: PTY (`portable-pty`) com um shell solto (`TerminalSpec.agent` vazio: `$SHELL -l`, só em
  pastas que `known_dir` aceita: projetos e worktrees) ou a TUI interativa do agent, retomando a sessão
  (`claude --resume`, `codex resume`, `omp --resume`). Mantém scrollback para reconectar.
  Rotas `/api/terminals*`.

### `crates/cli`

`main.rs` (clap), `client.rs` (HTTP + WebSocket para o daemon; sobe o daemon se preciso),
`render.rs` (saída colorida dos eventos, funções puras que devolvem `String`) e `watch.rs` (`av watch`,
tabela ao vivo pelo WebSocket). Filtros puros em `args.rs` (ex.: `keep_event` de `av logs --since`/`--only`).
Além de `av run`/`av logs`: `av wait`, `av start`, `av diff --patch`, `av projects`, `av pause`/`av resume`,
`av favorites`. IDs aceitam prefixo.

### `app/` (frontend)

- `src/api.ts`: cliente HTTP (`api.*`), `AGENT_LABEL`, os tipos gerados do Rust reexportados de
  `src/bindings/core.ts` (não edite esse arquivo; ver **Tipos do TypeScript gerados** acima) e os poucos
  tipos que só o daemon ou o app conhecem.
- `src/lib/daemon.ts`: hooks TanStack Query (`useTasks` paginado com `TASK_PAGE`,
  `useProjects`, mutations). O WebSocket do daemon **só atualiza o cache** do Query; não crie
  estado paralelo.
- Bundle: as telas secundárias (quadro, busca, comparar, ao vivo, tarefas, projeto, sessão, uso,
  terminal) entram no `router.tsx` por `lazyScreen` (carregadas sob demanda); `OpenTerminalButton` fica
  em arquivo próprio para não puxar o xterm. `vite.config.ts` separa as bibliotecas da abertura em
  pedaços (`codeSplitting.groups`: react, tanstack, ui-sdk, i18n, markdown, html-parser); não ponha ali
  o que só carrega sob demanda (Monaco, xterm, linguagens do Shiki), senão vira carga da abertura.
- `src/router.tsx` + `router-search.ts`: TanStack Router com hash history (`#/` visão geral,
  `#/board` e `#/board/<projeto>` quadro, `#/tasks/<id>`, `#/sessions/<agent>/<id>`, `#/usage`, `#/live`, `#/tasks`, `#/projects/<id>`, `#/search?q=`, `#/compare?ids=` (`a`/`b` antigos ainda valem), `?filter=`).
- `src/lib/task-chat.ts` + `transcript.ts`: cada tarefa é um chat do TanStack AI (`useChat`). O
  transcript é derivado dos eventos e entregue como `MESSAGES_SNAPSHOT`. Enviar mensagem chama
  `POST /tasks/{id}/messages`.
- `src/lib/sessions.ts`: sessões locais das CLIs, lidas pelo daemon (`GET /sessions`), no desktop
  e no navegador.
- `src/lib/terminals.ts` + `components/TerminalView.tsx`: terminal com `xterm.js` (addon WebGL).
- `src/components/`: uma tela, diálogo ou peça por arquivo, com o nome do componente; ache pelo nome
  (`rg -l NomeDoComponente app/src`). A aba Sistema do `SettingsDialog` é só leitura (`GET /api/system`) e não
  entra em `av.settings`; o modo de seleção do `Board` guarda só um Set de ids em memória (regras em `lib/bulk.ts`).
- Painel inferior: `components/BottomPanel.tsx` (carregado com `lazy`, puxa o xterm) dentro de um `Resizable`
  vertical no `router.tsx`; abas em `lib/bottom-panel.ts` (store com `useSyncExternalStore`, `av.layout.panel`),
  comandos `toggle-panel`/`new-chat` e `Ctrl+J`. Chats usam `useChats`/`usePromoteChat`; `upsertTask` tira os
  chats da lista e `matchesBoard` do quadro.
- Layout ajustável: o shell (`router.tsx`) usa `Resizable` do ui-sdk com `layoutStorage`; a visão
  geral monta os blocos pelo `HomeLayout` e edita com o primitivo `blocks`
  (`components/board/blocks.ts`), que reordena dentro e entre zonas, inclusive pelo teclado.
- `src/components/board/`: primitivo `board` feito com `createTransfer` do `@ui-sdk/core`
  (arrastar cartões entre colunas). As colunas são o estado das tarefas, que é do daemon: soltar
  um cartão só pede a ação por `onMove` (cancelar ou reenviar) e o cartão muda de coluna quando
  o daemon avisa. Não guarde ordem ou coluna de cartão no app. A pasta também guarda as peças da tela
  do quadro (`TaskCard`, `ColumnsGrid`, lanes, `BulkBar`; o que elas compartilham em `board-view.ts`);
  `components/Board.tsx` fica só com a tela.
- `src/components/delegate/`: seções do Delegar (`AgentSection`, `PromptField`, `RunSection`...). O
  estado do formulário fica no hook `useDelegateForm` (reducer), e as regras puras (montar o
  `TaskSpecInput`, presets, agenda, comparação) em `lib/delegate-form.ts`, com testes.
- Markdown com Streamdown e código com Shiki (`lib/highlighter.tsx`).

### `app/src-tauri`

- `main.rs`: usa um daemon já rodando ou sobe um embutido, registra `tauri-plugin-dialog`
  (seletor de pasta) e `tauri-plugin-notification` (que substitui `window.Notification`, usado
  por `app/src/lib/notify.ts`) e define `WEBKIT_DISABLE_DMABUF_RENDERER=1` no Linux.
- `links.rs`: comando `open_url`, que abre links `https://` no navegador do sistema
  (`app/src/lib/links.ts`).

## Adicionar ou mudar um agent

Um agent novo passa por todas as camadas:

1. `AgentKind` em `crates/core/src/model.rs` (`as_str`, `label`, `binary`) e a variável
   `AV_<NOME>_BIN` no manager.
2. `build_invocation` e `parse_line` em `adapters.rs`, com testes de parsing.
3. `catalog.rs` (modelos) e `resume_args` em `crates/daemon/src/terminal.rs`. Em
   `build_invocation`, entregue também as ferramentas de orquestração (`Turn.orchestration`)
   de um jeito que a CLI aceite sem pedir aprovação.
4. `AgentKind` e `AGENT_LABEL` em `app/src/api.ts`, filtros em `ProjectSidebar.tsx`.
5. Leitura de sessões em `crates/core/src/sessions.rs`, se a CLI guardar histórico local.
6. Tabela de autonomia e requisitos no `README.md`.

## Armazenamento

- **Daemon (fonte da verdade):** SQLite via `rusqlite` (bundled, WAL) em
  `crates/core/src/store.rs`. Uma conexão grava (`conn()`) e `READERS` conexões só de leitura
  (`read()`) atendem as consultas em paralelo; use `read()` em todo método que só lê. As rotas que
  consultam o banco chamam o `Manager` por `blocking` (`spawn_blocking`) no daemon. Caminho padrão `dirs::data_dir()/agent-vision/agent-vision.db`;
  `AV_DB` sobrescreve.
  - `tasks(id, status, created_at, data)`: `data` é o `Task` inteiro em JSON; as outras colunas
    existem só para índice e ordenação. Paginação por cursor (`before` = id da última tarefa).
    O índice `tasks_root` (sobre `$.root_id`) atende a consulta da árvore de delegação; `tasks_status`,
    `tasks_cwd` e `tasks_parent` atendem os filtros. O filtro de pasta usa o intervalo
    [`pasta/`, `pasta0`) para o `tasks_cwd` valer (expressões precisam ser idênticas às do índice).
  - `events(task_id, seq, data)`: log de eventos por tarefa, só de inserção (`TaskEvent` em
    JSON), lido de forma incremental com `events(task_id, after)`.
  - `projects(id, path UNIQUE, data)`: diretórios que o usuário adicionou.
  - `presets(id, name UNIQUE NOCASE, data)`: presets de agent (`Preset` em JSON).
  - `search`: índice FTS5 (`unicode61 remove_diacritics 2`) de tarefas (`seq` 0) e eventos, mantido
    por triggers em `tasks`/`events` e preenchido no `open` quando a tabela nasce (`init_search`).
  - `templates(id, name UNIQUE NOCASE, data)`: modelos de tarefa (`TaskTemplate` em JSON), CRUD e
    `run_template` no `Manager`.
  - `settings(key, data)`: configurações do daemon em JSON (`integrations`: GitHub e Azure DevOps).
  - `session_files(agent, id, ...)`, `session_usage(agent, id, hour, model, ...)` e
    `session_tools(agent, id, hour, tool, calls)`: índice das sessões locais das CLIs (`session_stats.rs`);
    dá para apagar as três, o indexador refaz (o `open` apaga as duas primeiras quando cria `session_tools`).
  - `comms_events(agent, session, seq, kind, key, aux, at, data)`: o que cada sessão viu da comunicação
    entre agents (`CommsEvent` em JSON), apagado junto quando a sessão é relida do zero; `session_files.parent`
    marca as sessões filhas. O `open` apaga o índice de sessões quando cria `comms_events`, para reler tudo.
  - Mudanças de esquema usam `CREATE TABLE IF NOT EXISTS` no `open`. Bancos existentes precisam
    continuar abrindo.
- **App:** `localStorage` só para preferências de UI (chaves `av.*`), via
  `app/src/lib/user-settings.ts` (`av.settings`), `app/src/lib/layout.ts` (`av.layout.*`: tamanhos dos
  painéis, detalhes da tarefa e blocos da visão geral), `app/src/lib/sidebar-state.ts` (`av.sidebar`:
  projetos expandidos, seções recolhidas, filtro de sessões e última tela) e
  `app/src/hooks/use-persistent-state.ts` (inclui o rascunho não enviado do Delegar, `av.delegateDraft`;
  o histórico de prompts vem das tarefas do daemon, `lib/prompt-history.ts`).
  Nunca guarde tarefas, projetos ou histórico ali; eles vêm da API do daemon.

## Configurações

Ao criar ou mudar uma funcionalidade, veja se ela tem alguma escolha que o usuário pode querer
diferente: um padrão, um limite, um comportamento opcional, um detalhe visual. **Sempre que for
útil, crie a configuração junto com a funcionalidade**, em vez de deixar o valor fixo no código.
Não crie configuração para o que só tem uma resposta certa.

- **Preferência do app** (aparência, padrões de delegação, o que a barra lateral mostra):
  campo em `UserSettings` e `DEFAULT_SETTINGS` (`app/src/lib/user-settings.ts`, com validação
  na leitura), controle na aba certa do `SettingsDialog`, textos em `en` e `pt` e teste em
  `app/src/settings.agent.test.tsx`. Se nenhuma aba servir, crie uma.
- **Comportamento do daemon** (caminhos, limites, binários): variável `AV_*` lida na subida,
  com um padrão que funcione sem configurar nada, documentada na tabela **Ambiente** do
  `README.md`. Mostre o valor em uso na aba Sistema, acrescentando o campo em `GET /api/system`
  (`crates/daemon/src/lib.rs`), em `SystemInfo` (`app/src/api.ts`) e no `SystemPanel`.

## UI SDK (`app/`)

- Antes de usar ui-sdk, siga a skill `ui-sdk` (`.claude/skills/ui-sdk`) e leia
  `app/node_modules/@ui-sdk/react/docs/llms.txt`. Os componentes ficam em
  `docs/components/<nome>.md`.
- Para criar um componente que o ui-sdk não oferece, procure por título em
  `app/node_modules/@ui-sdk/react/docs/core.md` e leia `rendering.md` ao lado.
- Estilo: `@ui-sdk/core/web.css` na camada `components` (`app/src/index.css`) + Tailwind v4 para
  layout. Use os tokens de cor do tema (`text-muted-fg`, `border-line`, `bg-muted`,
  `text-failed`, `primary`...), não cores fixas: temas e cor de destaque são configuráveis.
  Os cantos também são configuráveis: as classes `rounded-*` do Tailwind seguem `--ui-radius`
  (`index.css`). Use `rounded-pill` para pílulas e pontos, nunca `rounded-full`, que fica
  redondo mesmo com cantos retos.
- Cores de marca dos provedores de IA: `app/src/lib/brands.ts` (`AGENT_BRAND`, `providerBrand`,
  `modelBrand`) + tokens `--brand-*` em `index.css`. Use `data-brand` com `text-brand`/`bg-brand`
  (ou `AgentChip`/`BrandDot`) em vez de cores fixas por agent.
- Ícones: `lucide-react`, sempre com `aria-hidden` e rótulo acessível no controle.

## i18n

- i18next com `keySeparator: false`. Textos em `app/src/locales/{foundation,home,projects,task}.ts`,
  cada arquivo com `en` e `pt`. **Toda chave nova vai nos dois idiomas**; plurais em pt precisam
  de `_one`, `_many` e `_other`.
- Nada de texto visível fixo em componente. Datas, números e moeda passam por
  `app/src/lib/format.ts`, que segue o idioma ativo.

## Testes e verificação

```sh
cargo test                     # core (adapters + manager com CLI falsa) e daemon
cargo clippy --all-targets
cd app && pnpm test            # vitest + jsdom
cd app && pnpm typecheck       # tsc -b (pnpm build também roda)
```

- O CI (`.github/workflows/ci.yml`) roda isso em todo push na `master` e em todo PR: clippy e
  testes com `-D warnings`, `pnpm build` + `pnpm test` e o clippy do crate Tauri (com webkit2gtk).
  Um warning novo do Rust quebra o CI.
- Release (`.github/workflows/release.yml`): uma tag `vX.Y.Z` gera o app desktop (Linux x86_64,
  macOS arm64 e x86_64) e o `av` em `.tar.gz` num GitHub Release. Antes da tag, suba a versão
  nos três lugares, que o workflow confere: `[workspace.package]` do `Cargo.toml`,
  `app/src-tauri/tauri.conf.json` e `app/package.json`. Windows fica de fora (o daemon usa APIs
  de Unix).
- Testes de UI ficam em `app/src/*.agent.test.tsx` e rodam em pt-BR (`av.settings`): use os
  textos em português nas consultas. Usam `createAgent` do ui-sdk (`agent.act`) e Testing
  Library, com `api.*` mockado via `vi.spyOn`. Popovers como `Menu` funcionam melhor com
  `fireEvent` + `findByRole("menuitem")`.
- `app/src/test/setup.ts` cobre lacunas do jsdom que o ui-sdk usa. Se um componente novo
  quebrar no jsdom, complete ali.
- `app/src/test/fixtures.ts`: valores padrão dos campos que o daemon sempre envia (`taskDefaults`,
  `usageRowDefaults`, `sessionDefaults`...). Fixture nova espalha o objeto (`{ ...taskDefaults, id, ... }`)
  e define só o que importa para o caso; campo novo obrigatório num tipo gerado entra ali.
- Ao mudar comportamento visível, atualize ou crie o teste correspondente e rode só os testes
  relacionados à mudança: `pnpm typecheck` + `pnpm vitest run src/<arquivo>.agent.test.tsx`
  (os que usam o componente ou a lib alterada) no frontend, ou `cargo test -p <crate> <filtro>`
  no Rust. Não rode a suíte inteira (`pnpm test`, `cargo test`) a menos que o usuário peça; o
  CI roda tudo.

## Convenções

- Comentários, nomes de testes, documentação e mensagens de commit em **português**. Commits no
  formato Conventional Commits (`feat:`, `fix(app):`, `docs:`...).
- Rust edition 2024, workspace com dependências compartilhadas em `Cargo.toml`.
- O frontend usa o alias `@/` para `app/src`.
- Mantenha o `README.md` em dia quando mudar comandos, rotas, variáveis de ambiente ou
  comportamento visível ao usuário.
