# AGENTS.md

agent-vision é um orquestrador local de agents de IA. Ele delega tarefas para as CLIs **Claude
Code** (`claude`), **Codex** (`codex`) e **Oh My Pi** (`omp`), guarda tudo em SQLite e mostra o
andamento ao vivo pela CLI `av`, pela API HTTP/WebSocket e pelo app desktop (Tauri + React).

A documentação de uso, da API e das variáveis de ambiente está em `docs/` (índice em `docs/README.md`);
os conceitos (arquitetura, ciclo da tarefa, worktrees, armazenamento, segurança) ficam em `docs/conceitos/`
e as decisões de arquitetura em `docs/contribuir/decisoes/`. Este arquivo explica como o código está
organizado e as convenções para mexer nele.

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

Cada módulo explica as próprias regras no `//!` do topo; leia antes de mexer. Aqui fica o mapa e o que
não pode ser quebrado.

- `model.rs`: tipos do domínio (`TaskSpec`, `Task`, `EventKind`, `BusMessage`, `Project`, `Preset`...),
  serializados em `snake_case`.
- **Tipos do TypeScript gerados (ts-rs):** os tipos que a API devolve levam `#[derive(ts_rs::TS)]` e
  `#[ts(export, export_to = "core.ts")]`; o `cargo test` grava `app/src/bindings/core.ts`
  (`.cargo/config.toml`), e `app/src/api.ts` e `lib/sessions.ts` reexportam de lá. Mudou um desses tipos?
  Rode `cargo test -p av-core export_bindings` e commite o arquivo gerado; o CI falha se ele ficar
  diferente. Um tipo novo que vai para o app ganha os dois atributos, e os tipos que ele usa também.
  `skip_serializing_if` só vira `?:` com `default` junto (sem `default`, use `#[ts(optional)]`);
  `serde_json::Value` leva `#[ts(type = "unknown")]`; nome diferente no TS usa `#[ts(rename = "...")]`.
  Só o core gera (cada crate testa num processo próprio e o export reescreve o arquivo), então os tipos
  do daemon e os de query string (`TaskFilter`, `SystemInfo`, `TerminalInfo`...) seguem à mão no
  `api.ts`. Para envio, `TaskSpecInput` só exige `agent`, `prompt` e `cwd`.
- `adapters.rs`: por CLI, `build_invocation` (argv e stdin a partir do `Turn`) e `parse_line` (JSONL da
  CLI em `EventKind`), com testes de linhas JSONL reais no fim do arquivo.
- `manager/`: o `Manager`, um `impl Manager` por assunto. As regras das tarefas (envio, fila, agenda,
  pausa, dependência, teto diário, revisão e tentativa automáticas, interrompidas) estão no `//!` de
  `manager/mod.rs`. **A tarefa copia o preset e as instruções do projeto no envio** (`prepare_spec`):
  editar um preset nunca muda tarefas existentes. Campos do usuário (`pinned`, `notes`, `labels`,
  `meta`, `chat`) são gravados só por `Store::update_task`; quem grava o andamento (`Runner`, worktrees) usa
  `Store::save_task_state`, que mantém esses campos do banco. Um campo novo desse tipo entra em `UserFields`
  (`store.rs`), e tarefa que já existe nunca é gravada com `Store::save_task`. O `Runner` é uma task
  assíncrona: banco ali só por `store::off_runtime`. Quem confere o estado de uma tarefa e depois age
  (`send_message`, `delegate`) segura `Inner.claims` entre as duas coisas. `Manager::shutdown` mata as CLIs
  pelo grupo e deixa as tarefas `running` para a próxima subida marcá-las como interrompidas.
  API para automação: `submit_with` (`meta` inicial e `client_ref` idempotente), `set_meta` (namespace
  opcional), `list_tasks_with_meta` e o feed `changes`/`trim_changes` (tabela `task_changes`).
- `service_profiles/`: perfis de linguagem dos serviços (`LanguageProfile`; `spring.rs`, Java/Spring Boot, e
  `java.rs`, Java/Maven sem Spring Boot, que pula os módulos do Spring para não repetir sugestão; `jdk.rs` acha os
  JDKs instalados pelo arquivo `release`, sem executar nada, em lugares fixos e em `AV_JDK_DIRS`, e chega aos
  perfis pelo `SuggestContext`, que os testes montam com pastas temporárias):
  sugestões a partir dos arquivos de build, marcas de porta no log (`LogScanner`), padrão de stack trace (com os
  prefixos de biblioteca), formatos das linhas de log (`log_lines`, regex no dialeto do JavaScript que só o app
  aplica; o teste do core confere que `app/src/lib/log-format.test.ts` usa os mesmos textos) e onde
  achar o arquivo de um símbolo (`resolve_source`), e a validação da URL de saúde (`local_health_url`, só host
  local). O núcleo dos serviços não sabe de linguagem: um perfil novo é um arquivo ao lado, listado em `PROFILES`.
  O conteúdo do projeto não é confiável: leitura limitada por `ProjectFiles` e comando sempre montado pelo perfil.
  Uma sugestão pode trazer preparação (`ServicePrepare`) e aviso (`SuggestionWarning`, traduzido no app pelo `kind`).
- `orchestration.rs`: ferramentas de delegação entre agents. A tabela `TOOLS` é a fonte única do JSON
  Schema do MCP e da extensão do Oh My Pi (`omp_extension.ts`). Uma tarefa só alcança as próprias
  subtarefas; autonomia nunca maior que a do pai (`Manager::delegate`). Com `notify` no `delegate`/`send`, o daemon acorda o pai
  com o resultado quando as subtarefas terminam (`Manager::deliver_notices`, tabela `task_notices`).
- `catalog.rs` (modelos de cada CLI e tabela `OPENAI_PRICES`), `cache.rs` (`TtlCache`), `cost.rs` (regra
  única de custo), `estimate.rs`, `formats.rs` (linhas que nenhum parser reconheceu), `presets.rs`
  (exemplos de um banco novo), `template_vars.rs` (`{{nome}}`; o app repete em `lib/template-vars.ts`),
  `bundle.rs` (exporta/importa presets, modelos, favoritos e regras de etiqueta), `export.rs` (conversa em
  Markdown) e `store.rs` (ver **Armazenamento**).
- `sessions.rs` e `session_stats.rs`: leitura e indexação das sessões locais das CLIs (todas as contas do
  Claude, Codex, Oh My Pi), **só dentro dos projetos cadastrados e somente leitura**: nunca escreva
  nessas pastas. A única exceção é o statusline (`statusline.rs`, ver `manager/limits.rs`), e só a pedido
  do usuário.
- `comms/`: quem criou quem e quem falou com quem entre agents. A extração grava só a ponta vista; a
  resolução liga as pontas na consulta. Mudou o que um extrator grava? Suba `comms::INDEX_VERSION`.
- `git.rs`: git com `git2` (libgit2 vendorizada) e as worktrees das tarefas isoladas. **Não troque por
  chamadas ao binário `git`**: o `git status` executa comandos da config do repositório e os agents
  editam essas pastas.
- `integrations.rs`: GitHub e Azure DevOps pelas CLIs `gh`/`az`, que já têm o login; o daemon não guarda
  tokens. Inclui o estado dos repositórios GitHub (CI, PRs, issues), com cache próprio no `Manager`. Buscar um item
  (`get`) traz também os últimos comentários e, no Azure DevOps, pai e filhos (uma WIQL por id) e os comentários
  por `az devops invoke` (versão da API sem o `.N`); se essas consultas extras falharem, o item vem sem elas.
  **Fontes por registro:** o provedor de um item é `ProviderId` (texto `[a-z][a-z0-9_-]{1,31}`, mesmo JSON do enum
  antigo; no TS, `IntegrationProvider = string`); `Provider` (`BuiltinProvider` no TS) fica só para o que é das duas
  embutidas (CLI, `AV_GH_BIN`/`AV_AZ_BIN`, checagens, configuração). Fontes de fora do core entram por
  `ExternalSources` (`Integrations::set_external`; o daemon registra as dos plugins) e valem só com
  `ProjectRef.id` (projeto cadastrado). O formato do id do item é da fonte (`Integration::item_id`: dígitos nas
  embutidas, `text_item_id` nas externas), e o que uma fonte externa devolve passa por `untrusted` (campos
  conhecidos, tetos). `states`/`set_state`: `gh issue view/close/reopen` (PR só mostra o estado atual) e, no Azure,
  os estados do tipo do item (`az devops invoke --resource workItemTypeStates`) e `az boards work-item update
  --state`; mudar descarta as listas guardadas da fonte. Uma embutida nova é variante em `Provider`/`Source`; uma
  externa é só a implementação da trait.
- `process.rs` (`av_core::process`): `CappedLines` (linhas com teto de tamanho, sem juntar a linha inteira na
  memória) e `terminate` (`SIGTERM` ao grupo, prazo, `SIGKILL`), usados pelo `Runner` e pelo sandbox dos plugins.
- `tests/manager.rs`: integração com uma CLI falsa (script shell) via `Manager::with_binaries` e
  `Store::in_memory()`.

### `crates/daemon`

- `lib.rs`: `router()` junta as rotas e aplica as camadas, `Config::from_env()` (`AV_ADDR`, `AV_DB`,
  `AV_ALLOWED_ORIGINS`) e a segurança (`guard`): só `127.0.0.1`, `Host` local (contra DNS rebinding),
  `Origin` numa lista permitida (Vite dev em `:1420` e Tauri) e o token mestre em toda rota menos
  `GET /api/health` (`Authorization: Bearer`, ou o subprotocolo `av.token.<token>` num upgrade de
  WebSocket; os handlers de WebSocket respondem `.protocols(["av.v1"])`). Não afrouxe essas checagens: o
  daemon executa processos com acesso ao disco. `token.rs` lê ou cria o arquivo `token` (0600) ao lado do
  banco; `serve` o carrega se o `Config` não trouxer um. Nos testes, `Config::for_tests()` (com
  `TEST_TOKEN`) e `..Config::for_tests()` para mudar só um campo; o helper `call` manda o token.
- `routes/`: handlers por assunto (`tasks`, `projects`, `services`, `sessions`, `stats`, `presets`, `settings`,
  `system`, `terminals`, `ws`), cada um com `pub(crate) fn routes() -> Router<AppState>` e as structs de
  query/body que só ele usa; `routes/mod.rs` tem os helpers comuns (`blocking`, `respond`, `error`,
  `manager_error`). Rota nova vai no arquivo do assunto; as camadas (`guard`, CORS e o `route_layer` dos
  escopos) são aplicadas no `router()` depois dos `merge`, então valem para todas. **Rota nova precisa de
  uma decisão na tabela de escopos** (`scopes.rs`, `ROUTES`): com a linha, tokens com escopo e plugins a
  alcançam; sem ela, só o token mestre (negar por padrão). O que abre shell, lê ou grava arquivos ou mexe
  em configuração do daemon fica sem linha.
- `scopes.rs`: identidades (`Caller`: `Master`, `External` de um token com escopo, `Plugin` posto dentro
  do processo) e escopos (`ALL`, `ROUTES`, `required`, `enforce`). O `guard` resolve o `Caller`, e o
  `enforce` (`route_layer`, depois do roteamento, com o `MatchedPath`) confere a rota. Um teste de
  `lib.rs` percorre todas as rotas do código e garante que a tabela só cita rotas reais e que o resto dá
  403 a um token com todos os escopos. Tokens com escopo em `routes/tokens.rs` (só o SHA-256 no banco,
  tabela `api_tokens`); o feed de mudanças em `routes/changes.rs`.
- `routes/ws.rs`: o barramento. O cliente pode mandar `{"kind":"watch","tasks":[...]}` para receber
  `task_event` só dessas tarefas (o app manda as que têm conversa ou atividade em cache; a CLI não manda e
  recebe tudo). Erros do `Manager` saem com `code` (`ManagerError::code`), que o app traduz em `api.ts`.
- `mcp.rs`: servidor MCP (Streamable HTTP sem sessão) em `/mcp/{id da tarefa}`, só JSON-RPC por
  POST. O id no caminho identifica quem chama, e o `guard` só deixa passar o token daquela tarefa
  (`Manager::task_token_matches`; o mestre é recusado ali). O token nasce em `orchestration_for` a cada
  turno, só em memória, e some no fim do turno e no desligamento; chega à CLI por `AV_MCP_TOKEN`, nunca
  no argv (`${AV_MCP_TOKEN}` no cabeçalho do `--mcp-config` do Claude, `bearer_token_env_var` no Codex,
  a extensão lê a variável no Oh My Pi). As ferramentas vêm das fontes da tarefa (`tool_sources.rs`): as de
  orquestração se `Manager::can_delegate`, as do code-index se `Manager::uses_code_index` (preset com
  `code_index`, menos Oh My Pi) e as dos servidores MCP HTTP do preset se `Manager::uses_mcp_servers`
  (`TaskSpec.mcp_servers`, menos Oh My Pi), e as dos plugins do preset se `Manager::uses_plugin_tools`
  (`TaskSpec.plugin_tools`, menos Oh My Pi); o `tools/call` só atende nome do catálogo da tarefa. `serve` liga a orquestração com
  `Manager::enable_orchestration`, e `adapters.rs` injeta o endpoint em cada CLI
  (`Turn.orchestration`): `--mcp-config` no Claude, `-c mcp_servers.agent_vision.*` no Codex e
  `--extension` + `AV_MCP_URL` no Oh My Pi, que não aceita servidor MCP por execução.
- `tool_sources.rs`: trait `ToolSource` (`id`, `prefix`, `trusted`, `catalog`, `call`) com as fontes
  `Orchestration` (tabela `TOOLS`, sem prefixo, a única confiável), `CodeIndexSource` (sem prefixo) e
  `HttpServer` (servidor do preset, `<nome>__<ferramenta>`), e o `Toolbox`, que junta as fontes da tarefa,
  trata o que vem de fora como não confiável (nome, tamanho de descrição, schema e resultado, colisão: perde
  quem vem depois) e roteia o `tools/call`. `PluginTools` traz as ferramentas de um plugin listado em
  `TaskSpec.plugin_tools` (copiado do preset; prefixo = id do plugin). Fonte nova é mais uma implementação,
  posta na lista em `mcp::sources`. `CatalogCache` guarda catálogo e sessão por servidor (5 min; falha, 30 s).
- `mcp_client.rs`: cliente MCP Streamable HTTP genérico (JSON e SSE, `Mcp-Session-Id`, token de uma
  variável de ambiente lido a cada pedido, tempo e tamanho limitados, redirecionamento só no mesmo host,
  sem proxy em loopback), usado pelos servidores dos presets e pelo code-index.
- `editor.rs`: "Abrir no editor" (`AV_EDITOR` em `Config.editor`); só abre pastas de tarefas e projetos
  que o daemon conhece, nunca um caminho vindo do cliente.
- `webhook.rs`: webhook de fim de tarefa. `serve` chama `webhook::spawn`, que segue o feed de mudanças
  (`Manager::changes`) com um cursor em `settings` (`webhook_cursor`; o barramento só o acorda) e, na
  transição para um estado final, faz o POST (reqwest), com até 3 tentativas em falha de rede ou 5xx. Configuração na tabela `settings`
  (`Manager::load_setting`/`save_setting`, chave `webhook`); o core continua sem rede. A configuração
  filtra por `projects` e `labels`.
- `code_index.rs`: integração com o code-index (outro projeto, servidor próprio). Login do
  `code-index login` (env ou `credentials.toml`), sem guardar token; configuração na tabela `settings`
  (chave `code_index`). `GET /api/projects/{id}/code-index` junta cartão, arquivos centrais, docs,
  dependências e vulnerabilidades (cache de 5 min; projeto local dos dependentes e distância do HEAD
  calculados a cada pedido), e o `CodeIndex` repassa as ferramentas do MCP do code-index (pelo
  `mcp_client.rs`) para o `mcp.rs`. O conteúdo do índice não é confiável: só campos conhecidos, com tamanho limitado.
- `plugins/` + `routes/plugins.rs`: plugins (decisão 0011; protocolo em `docs/referencia/plugins.md`).
  `manifest.rs` lê o `plugin.toml` como conteúdo não confiável (`deny_unknown_fields`, tetos, `command`
  resolvido dentro da pasta, escopos conferidos por uma função recebida, esquema de configurações fechado e sem
  campo secreto); `registry.rs` varre `AV_PLUGINS_DIR` ou `plugins` ao lado do banco (sem seguir links), calcula
  o estado (`invalid`, `disabled`, `needs_approval`, `enabled`) contra a aprovação guardada em `settings`
  (`plugin:<id>`) e cria `<plugin>/data` (0700) ao ligar. `host.rs` (`Hosts`, no `AppState`) é o hospedeiro:
  abre cada plugin aprovado **só** por `sandbox::command` (sem sandbox, `blocked`), faz `initialize`, reinicia
  com espera crescente (3 quedas em 60 s: `crashed`), para os sob demanda ociosos, reconcilia com o registro a
  cada 5 s e logo depois de ligar/desligar/configurar, entrega o feed pelo pedido `changes` com cursor em
  `settings` (`plugin-cursor:<id>`, só avança com a confirmação) e publica `BusMessage::PluginsChanged`. O
  `serve` chama `Hosts::start` e encerra todos no `tokio::join!` do desligamento; o `router()` dos testes não
  sobe nada. `rpc.rs` é o JSON-RPC por linha (pendentes casados por id, teto de 1 MiB por linha, lixo
  registrado e, em excesso, conexão fechada); `bridge.rs` repassa o método `api` ao próprio roteador
  (`Router::oneshot`, preenchido num `OnceLock` depois de montado) com a extensão `Caller::Plugin`; `logs.rs`
  guarda o log (500 linhas na memória e `<pasta do banco>/plugin-logs/<id>.log`, fora da pasta do plugin). Nas
  rotas que criam ou continuam tarefa (`routes/tasks.rs::plugin_task_limits`), um plugin não passa de
  `max_autonomy` nem sai dos projetos cadastrados, e a tarefa ganha `meta` `<id>.by = "plugin"`, que só o
  daemon grava. O id de um plugin instalado é um namespace de `meta` reservado a ele
  (`routes/tasks.rs::reserved_namespace`). Rotas `/api/plugins*`, só com o token mestre. O plugin de exemplo
  (`examples/plugin_exemplo.rs`, manifesto em `examples/plugin-exemplo/`) é compilado pelo `cargo test` e usado
  nos testes de `host.rs`. `work_items.rs`: a contribuição `work_items` (`[contributes] work_items = { label }`;
  o id da fonte é o do plugin): `PluginSources` é o `ExternalSources` registrado no core no `router_parts`, com
  os plugins ligados, aprovados e não bloqueados (`Hosts::work_item_sources`), e cada pedido `work_items/*` sobe o
  plugin sob demanda (`Hosts::work_items_request`, 30 s); a resposta passa por `untrusted`, e o que é descartado
  vira aviso no log do plugin.
- `integrations.rs`: rotas `/api/integrations*` (configuração e teste) e
  `/api/projects/{id}/integrations`, `/work-items`, `/work-items/{item}`, `/work-items/{item}/states` e
  `/work-items/{item}/state` (com o `ProjectRef` do projeto; o comentário da origem acha o projeto pela pasta da
  tarefa). `GET /api/system/tools` usa `Integrations::check` (versão, conta e extensão do `az`, rodando as CLIs).
  `GET /api/scopes` (em `routes/tokens.rs`, só o mestre) devolve `scopes::ALL`, a lista que o app usa.
- `service.rs` + `routes/services.rs`: execução dos serviços (janela Serviços; configuração em
  `manager/services.rs`, estado só na memória). Usa o `Pty` de `terminal.rs` (com observador da saída, que acha a
  porta pelo `LogScanner` do core), roda `$SHELL -lc` (com preparação, `/bin/sh -c PREPARE_SCRIPT`, roteiro fixo
  que recebe os comandos como argumentos e marca o fim da preparação com uma sequência OSC de código aleatório:
  `preparing` → `starting`) e para pelo grupo de processos (`SIGTERM`, `SIGKILL` depois
  de `AV_SERVICE_STOP_SECS`). Saúde: com `health_url`, consulta a cada `AV_SERVICE_HEALTH_SECS` (`running` ↔
  `ready`), só host local, conferido de novo antes de cada consulta, sem redirecionamento nem proxy. As rotas
  também expõem os perfis de linguagem (sugestões, padrões de stack trace e `resolve-source`, que confere o
  caminho com as regras de `files.rs`). Regras no `//!`.
- `usage.rs`: memória (RSS) e CPU do daemon e dos serviços (soma do grupo de processos, PGID = PID do
  serviço) para `GET /api/usage`. Mede só no pedido (sem laço em segundo plano), com cache de 2 s e a
  amostra anterior guardada por PID para a CPU. Linux lê `/proc/<pid>/stat`; macOS roda `/bin/ps` com
  argumentos fixos (a análise fica numa função pura testada em qualquer plataforma). No app, o hook
  `useResourceUsage` (`lib/services.ts`) só pede enquanto a janela Serviços, o mural com serviços ou a aba
  Sistema estão montados, e a preferência `serviceUsage` desliga o pedido da janela e do mural.
- `sandbox/`: sandbox obrigatório dos processos de plugin (ADR 0011): `mod.rs` (`SandboxSpec`, `detect` com
  cache e teste real, `command`, `stop`), `linux.rs` (bubblewrap; `AV_BWRAP_BIN`) e `macos.rs` (`sandbox-exec`
  com perfil SBPL gerado). A montagem do argv e do perfil é pura e testada em qualquer plataforma; os testes de
  integração pulam sem sandbox, menos com `AV_REQUIRE_SANDBOX=1` (o CI). **Nenhum caminho abre processo de
  plugin sem `sandbox::command`**, e o encerramento é por `sandbox::stop` (no Linux o bwrap faz `setsid`:
  sinal no grupo não chega aos de dentro). O macOS só é testado no CI (job `sandbox-macos`).
- `terminal.rs`: PTY (`portable-pty`) com um shell solto (`TerminalSpec.agent` vazio: `$SHELL -l`, só em
  pastas que `known_dir` aceita: projetos e worktrees) ou a TUI interativa do agent, retomando a sessão
  (`claude --resume`, `codex resume`, `omp --resume`). Mantém scrollback para reconectar.
  Rotas `/api/terminals*`.

### `crates/cli`

`main.rs` (clap), `client.rs` (HTTP + WebSocket para o daemon, com o token de `AV_TOKEN` ou do arquivo
`token` como cabeçalho padrão, relido depois de subir o daemon; sobe o daemon se preciso),
`render.rs` (saída colorida dos eventos, funções puras que devolvem `String`) e `watch.rs` (`av watch`,
tabela ao vivo pelo WebSocket). Filtros puros em `args.rs` (ex.: `keep_event` de `av logs --since`/`--only`).
Além de `av run`/`av logs`: `av wait`, `av start`, `av diff --patch`, `av projects`, `av pause`/`av resume`,
`av favorites`, `av comment` e `av source-state` (comentar e mudar o estado do item de origem da tarefa; o
projeto sai da pasta dela), `av token show`/`rotate` (rotate recusa com o daemon no ar: ele só lê o token ao subir).
IDs aceitam prefixo.

### `app/` (frontend)

- `src/api.ts`: cliente HTTP (`api.*`, com o token mestre: no desktop vem do comando `daemon_token` do shell,
  buscado uma vez por `api.ready()` antes de montar; no navegador o proxy `/api` do `vite.config.ts` põe o
  cabeçalho e o app usa caminhos relativos; todo `new WebSocket` do daemon passa `api.wsProtocols()`),
  `AGENT_LABEL`, os tipos gerados do Rust reexportados de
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
  (`rg -l NomeDoComponente app/src`). A aba Sistema das configurações (`components/settings/SystemPanel.tsx`) é só leitura (`GET /api/system`) e não
  entra em `av.settings`; o modo de seleção do `Board` guarda só um Set de ids em memória (regras em `lib/bulk.ts`).
- Janelas de ferramentas: `lib/tool-windows.ts` (specs em `TOOL_WINDOWS`, store `toolWindows` com posição,
  visibilidade, flutuar e tela cheia em `av.layout.windows`) e `components/workbench/` (`Workbench`: a tela atual
  no centro, as janelas em volta num `Resizable` com `autoSaveId` `workbench*`, e as faixas de botões;
  `ToolWindowMenu` + `useToolWindow`, que cada janela põe no próprio cabeçalho). O conteúdo de cada janela é
  montado no `router.tsx`. **A tela atual (`<Outlet />`) nunca muda de lugar na árvore**: janelas entram e saem
  como painéis irmãos, e a tela cheia esconde o `main` sem desmontá-lo. Janela nova: spec em `TOOL_WINDOWS`,
  ícone e ação em `TOOL_WINDOW_UI`, ação de alternar em `lib/app-actions.ts` e conteúdo no `router.tsx`.
- Janela Serviços (`services`): `components/ServicesPanel.tsx` (carregado com `lazy`, puxa o xterm), com a lista por
  projeto e o log do escolhido em `ThemedTerminalScreen` (o `TerminalScreen` aceita `url`/`queryKey` para falar com
  `/api/services/{id}/ws`, mesmo protocolo dos terminais; a chave `runKey` muda a cada execução e reconecta),
  `ServiceDialog.tsx` (criar/editar, com `ServiceSuggestions`) e hooks em `lib/services.ts` (`services_changed` só
  invalida o cache; as sugestões têm chave própria; a primeira sugestão já preenche o diálogo, só nos campos que o
  usuário não editou; colar variáveis em `lib/env-paste.ts`). Ações `services.start|stop|restart|prepare|find|compact` no escopo
  `tool:services`, tratadas pelo painel. O log usa os extras do `TerminalScreen` (`links`, `onTerminal`,
  `searchable`, `transform`): `lib/log-format.ts` (`LogFormatter`) colore e compacta as linhas entre o WebSocket e
  o xterm, com os padrões dos perfis e as preferências `serviceLogColors`/`serviceLogCompact` (mudar uma refaz a tela
  pela chave e reconecta; ação `services.compact`); sem `transform`, o `TerminalScreen` escreve os bytes direto. O
  stack trace vira link por `lib/stack-trace.ts` (padrões vindos de `GET /api/service-profiles`) e abre
  o arquivo com `openProjectFile` (`lib/task-workspace.tsx`, aba com `goto`) na visão do projeto, que tem o editor de
  arquivos; a busca carrega `@xterm/addon-search` sob demanda. A porta abre pelo `openExternal`
  (`open_url` aceita `http://` só em host local). O `CloseGuard` conta os serviços com
  processo do daemon embutido, e o `main.rs` do Tauri desliga o `serve` embutido no `RunEvent::Exit`.
- Painel inferior (a janela `console`): `components/BottomPanel.tsx` (carregado com `lazy`, puxa o xterm); abas em
  `lib/bottom-panel.ts` (`av.layout.panel`), aberto e tela cheia vêm de `toolWindows`. Chats usam
  `useChats`/`usePromoteChat`; `upsertTask` tira os chats da lista e `matchesBoard` do quadro.
- Ações e atalhos: `lib/actions.ts` é o catálogo (`defineActions`: nome, ícone, teclas padrão, escopo,
  `allowIn`) e o despacho único do teclado (`useShortcutDispatcher`, montado no shell); `lib/app-actions.ts`
  define as ações do app; `lib/keymap.ts` tem as funções puras (acordes, sequências, conflitos). Componentes
  com estado tratam uma ação com `useActionHandler(id, run)` (ex.: `board.*` no `Board`), e `run` devolvendo
  `false` deixa a tecla seguir. **Não crie listener de `keydown` global**: defina uma ação (aparece na paleta, na
  ajuda do `?` e em Configurações → Atalhos, onde o usuário muda a tecla; `UserSettings.keymap`). Escopo vem de
  `data-scope` no foco (`tool:<id>` nas janelas) e da rota (`/board` → `board`). `lib/commands.ts`
  (`runCommand`/`useCommand`) fica só como sinal para abrir diálogos que guardam o próprio estado.
- Workspace das tarefas: `lib/task-workspace.tsx` guarda abas do editor, rascunhos e mensagem não enviada por
  tarefa (ou `project:<id>`) em `av.workspace`, com LRU que nunca descarta rascunho; o que não cabe fica só na
  memória (`useDraftVolatile`). `components/CloseGuard.tsx` trata o fechamento da janela (`av://close-requested`,
  `close_ack` e `confirm_close` no `app/src-tauri/src/main.rs`): só pergunta com rascunho só na memória ou tarefas
  no daemon embutido.
- Layout ajustável: a visão geral monta os blocos pelo `HomeLayout` e edita com o primitivo `blocks`
  (`components/board/blocks.ts`), que reordena dentro e entre zonas, inclusive pelo teclado.
- `src/components/board/`: primitivo `board` feito com `createTransfer` do `@ui-sdk/core`
  (arrastar cartões entre colunas). As colunas são o estado das tarefas, que é do daemon: soltar
  um cartão só pede a ação por `onMove` (cancelar ou reenviar) e o cartão muda de coluna quando
  o daemon avisa. Não guarde ordem ou coluna de cartão no app. A pasta também guarda as peças da tela
  do quadro (`TaskCard`, `ColumnsGrid`, lanes, `BulkBar`; o que elas compartilham em `board-view.ts`);
  `components/Board.tsx` fica só com a tela. O board de work items ao lado do quadro (`WorkItemsBoard`, dentro de
  `ItemsSplit`) só mostra itens; as linhas até as tarefas vêm do `LinkOverlay`, que mede o DOM pelos atributos
  `data-work-item` (cartão do item) e `data-source`/`data-status` (cartão da tarefa), com a geometria pura em
  `lib/link-geometry.ts`.
- `src/components/delegate/`: seções do Delegar (`AgentSection`, `PromptField`, `RunSection`...). O
  estado do formulário fica no hook `useDelegateForm` (reducer), e as regras puras (montar o
  `TaskSpecInput`, presets, agenda, comparação) em `lib/delegate-form.ts`, com testes.
- Markdown com Streamdown e código com Shiki (`lib/highlighter.tsx`).
- code-index: `components/ProjectCodeIndex.tsx` (seção da visão do projeto, com
  `DelegateDependentsDialog`), `CodeIndexSettings.tsx` (Configurações → Integrações) e a janela de ajuda
  `HelpPanel.tsx` (janela de ferramentas `help`, carregada sob demanda; flutuando, posiciona e redimensiona a si
  mesma; conversa aberta, projeto escolhido e tamanho flutuante em `av.help.chat`, `av.help.project` e
  `av.layout.help`). Prompts e hook em `lib/code-index.ts`. O chat de uma tarefa (`ChatView.tsx`) é o mesmo do
  painel inferior e da ajuda.
- Mural ao vivo (`components/LiveWall.tsx`): tarefas ativas, sessões locais e os serviços com processo, estes numa
  faixa própria. O cartão de serviço lê o WebSocket de log do serviço sem xterm (`lib/service-live.ts`:
  `appendTail` vira o fluxo em entradas com nível, logger e mensagem, usando os formatos dos perfis de
  `lib/log-format.ts`, e recolhe o stack trace na entrada anterior). O modo foco é estado da tela, não da rota.
  `selectService` (`lib/services.ts`) escolhe o serviço na janela Serviços a partir de outra tela.
  Ajudantes ficam dentro do cartão do pai (`HelperStrip`, e `HelperColumn` no foco): subagents de uma sessão vêm
  em `ActiveSession.children` (`Store::recent_session_files` agrupa as sessões filhas pela raiz) e subtarefas saem
  de `parent_id` nas tarefas já carregadas. Não crie cartão solto para ajudante, a não ser pela opção do usuário.
- Janela Work Items (`workItems`): `components/WorkItemsPanel.tsx` (carregado com `lazy`), com a lista do projeto
  agrupada pela coluna do board, o detalhe do item e o selo das tarefas de cada um. Regras em
  `lib/work-items.ts` (agrupar, ordem das colunas, resumo das tarefas, `workItemPrompt`, preferência `av.workItems`
  compartilhada com o board do quadro por `useWorkItemsView`, `selectWorkItem` para abrir um item de outra tela) e a
  lista do projeto em `hooks/use-project-work-items.ts`; as tarefas de um
  item vêm de `GET /api/tasks?source=&source_ids=` (`useSourceTasks`), que o `upsertTask` mantém ao vivo. Delegar a
  partir da janela manda `runCommand("delegate", { kind: "work-item", ... })` (`applyWorkItem` no formulário).
  O provedor é um id de texto: **nunca compare com uma lista fechada**. `lib/work-item-sources.ts` é a
  apresentação (`sourceBrand`, `sourceName`, `sourceItemLabel`, `sourceCommentLabel`, `sourceBoardTitle`,
  `itemNumber`, `closesItem`): as duas embutidas têm ícone, cor e chaves de i18n próprias, e qualquer outra fonte (a
  de um plugin) usa o padrão neutro, com o nome de `IntegrationInfo.name` e textos genéricos. O detalhe do item tem
  o `StateMenu` (estados por `useWorkItemStates`, só com o menu aberto; `useSetWorkItemState` relê item, estados e
  lista; confirmação quando `closesItem`).
- Plugins: `components/settings/PluginsPanel.tsx` (seção Plugins das Configurações, grupo Daemon: lista com o
  estado de execução, estado do sandbox, diálogo de aprovação, formulário gerado do esquema e logs) e hooks em
  `lib/plugins.ts`. O aviso `plugins_changed` do WebSocket invalida a lista; mudança na pasta não é avisada (as
  mutações e o botão Recarregar releem). Os logs abertos são relidos de tempos em tempos. A lista dos escopos vem do
  daemon (`useApiScopes`, `GET /api/scopes`; `scopeLabel` usa a tradução e, sem ela, a descrição do daemon): não
  copie a lista no app. O `PresetsDialog` escolhe `plugin_tools` entre os plugins ligados com `contributes.tools`.
  Uma tarefa com a `meta` `<id>.by = "plugin"` (gravada só pelo daemon; `lib/task-origin.ts`) mostra "Criada por
  Plugin <id>" nos detalhes da `TaskView`.
- Tokens da API: `components/settings/ApiTokensPanel.tsx` (seção Tokens da API das Configurações: criar com os
  escopos, valor mostrado uma vez, revogar) e hooks em `lib/api-tokens.ts` (reexporta `useApiScopes`/`scopeLabel`).
- Comunicação entre agents: hooks em `lib/comms.ts` (prefixo de cache `comms`, invalidado quando a árvore
  de tarefas muda e ao reindexar sessões) e a aba em `components/CommsPanel.tsx`.

### `app/src-tauri`

- `main.rs`: usa um daemon já rodando ou sobe um embutido (lê ou cria o token no `setup`, síncrono, e o passa
  no `Config` e ao comando `daemon_token`; no `RunEvent::Exit` manda o sinal de desligar do `serve`,
  que para os serviços, e espera até `AV_SERVICE_STOP_SECS` + 5 s), registra `tauri-plugin-dialog`
  (seletor de pasta) e `tauri-plugin-notification` (que substitui `window.Notification`, usado
  por `app/src/lib/notify.ts`) e, no Linux, `webkit_render_defaults` define `__NV_DISABLE_EXPLICIT_SYNC=1` com driver NVIDIA (mantém o
  DMA-BUF e a taxa do monitor) ou `WEBKIT_DISABLE_DMABUF_RENDERER=1` nos outros.
- `links.rs`: comando `open_url`, que abre links `https://` (e `http://` só em host local, a porta de um serviço) no navegador do sistema
  (`app/src/lib/links.ts`).

## Adicionar ou mudar um agent

Um agent novo passa por todas as camadas:

1. `AgentKind` em `crates/core/src/model.rs` (`as_str`, `label`, `binary`) e a variável
   `AV_<NOME>_BIN` no manager.
2. `build_invocation` e `parse_line` em `adapters.rs`, com testes de parsing.
3. `catalog.rs` (modelos) e `resume_args` em `crates/daemon/src/terminal.rs`. Em
   `build_invocation`, entregue também as ferramentas de orquestração (`Turn.orchestration`)
   de um jeito que a CLI aceite sem pedir aprovação, com o token da tarefa (`Orchestration.token`) só
   por variável de ambiente (`AV_MCP_TOKEN`), nunca no argv.
4. `AgentKind` e `AGENT_LABEL` em `app/src/api.ts`, filtros em `ProjectSidebar.tsx`.
5. Leitura de sessões em `crates/core/src/sessions.rs`, se a CLI guardar histórico local.
6. Tabela de autonomia em `docs/referencia/autonomia.md` e requisitos em `docs/comecar/instalacao.md`
   (o passo a passo detalhado está em `docs/contribuir/adicionar-agent.md`).

## Armazenamento

- **Daemon (fonte da verdade):** SQLite via `rusqlite` (bundled, WAL) em
  `crates/core/src/store.rs`. Uma conexão grava (`conn()`) e `READERS` conexões só de leitura
  (`read()`) atendem as consultas em paralelo; use `read()` em todo método que só lê. As rotas que
  consultam o banco chamam o `Manager` por `blocking` (`spawn_blocking`) no daemon. Caminho padrão `dirs::data_dir()/agent-vision/agent-vision.db`;
  `AV_DB` sobrescreve.
  - `tasks(id, status, created_at, data)`: `data` é o `Task` inteiro em JSON; as outras colunas
    existem só para índice e ordenação. Paginação por cursor (`before` = id da última tarefa).
    O índice `tasks_root` (sobre `$.root_id`) atende a consulta da árvore de delegação; `tasks_status`,
    `tasks_cwd`, `tasks_parent` e `tasks_source` (`$.source.id`) atendem os filtros. O filtro de pasta usa o intervalo
    [`pasta/`, `pasta0`) para o `tasks_cwd` valer (expressões precisam ser idênticas às do índice).
  - `task_changes(seq, task_id, kind, from_status, to_status, at)`: feed durável de mudanças (nasceu, mudou de
    estado, foi apagada). Toda gravação de tarefa passa por `upsert_task`, que grava a linha na mesma
    transação; nada grava `tasks` por fora. Retenção de 7 dias e 100 000 linhas. O índice único parcial
    `tasks_client_ref` (`$.client_ref`) garante o envio idempotente.
  - `events(task_id, seq, data)`: log de eventos por tarefa, só de inserção (`TaskEvent` em
    JSON), lido de forma incremental com `events(task_id, after)`.
  - `projects(id, path UNIQUE, data)`: diretórios que o usuário adicionou.
  - `presets(id, name UNIQUE NOCASE, data)`: presets de agent (`Preset` em JSON).
  - `search`: índice FTS5 (`unicode61 remove_diacritics 2`) de tarefas (`seq` 0) e eventos, mantido
    por triggers em `tasks`/`events` e preenchido no `open` quando a tabela nasce (`init_search`).
  - `templates(id, name UNIQUE NOCASE, data)`: modelos de tarefa (`TaskTemplate` em JSON), CRUD e
    `run_template` no `Manager`.
  - `services(id, project_id, name NOCASE, data)`: configurações da janela Serviços (`ServiceConfig` em
    JSON), nome único por projeto; `delete_project` apaga as do projeto.
  - `settings(key, data)`: configurações do daemon em JSON (`integrations`: GitHub e Azure DevOps;
    `webhook` e `webhook_cursor`; `code_index`; `plugin:<id>`, aprovação e configuração de cada plugin;
    `plugin-cursor:<id>`, cursor do feed de cada plugin com `contributes.events`).
  - `api_tokens(id, name, hash UNIQUE, scopes, created_at, last_used_at)`: tokens com escopo da API, só o
    hash (SHA-256) do valor; fachada em `manager/api_tokens.rs`.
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
  painéis, detalhes da tarefa e blocos da visão geral), `app/src/lib/tool-windows.ts` (`av.layout.windows`),
  `app/src/lib/task-workspace.tsx` (`av.workspace`: abas e rascunhos do editor), `app/src/lib/sidebar-state.ts` (`av.sidebar`:
  projetos expandidos, seções recolhidas, filtro de sessões e última tela), `app/src/lib/work-items.ts`
  (`av.workItems`: projeto, fonte e filtros da janela Work Items) e
  `app/src/hooks/use-persistent-state.ts` (inclui o rascunho não enviado do Delegar, `av.delegateDraft`, e o item
  cujo texto está nele, `av.delegateDraftItem`;
  o histórico de prompts vem das tarefas do daemon, `lib/prompt-history.ts`).
  Nunca guarde tarefas, projetos ou histórico ali; eles vêm da API do daemon.

## Configurações

Ao criar ou mudar uma funcionalidade, veja se ela tem alguma escolha que o usuário pode querer
diferente: um padrão, um limite, um comportamento opcional, um detalhe visual. **Sempre que for
útil, crie a configuração junto com a funcionalidade**, em vez de deixar o valor fixo no código.
Não crie configuração para o que só tem uma resposta certa.

- **Preferência do app** (aparência, padrões de delegação, o que a barra lateral mostra):
  campo em `UserSettings` e `DEFAULT_SETTINGS` (`app/src/lib/user-settings.ts`, com validação
  na leitura), uma entrada em `SETTINGS` (`app/src/lib/settings-registry.ts`: seção, bloco, rótulo e
  controle; a linha, a busca, a paleta e o restaurar saem dela), textos em `en` e `pt` e teste em
  `app/src/settings.agent.test.tsx`. Controle que não cabe numa linha vai em `components/settings/custom.tsx`;
  bloco com estado no daemon, em `components/settings/panels.tsx`. Se nenhuma seção servir, crie uma.
- **Comportamento do daemon** (caminhos, limites, binários): variável `AV_*` lida na subida,
  com um padrão que funcione sem configurar nada, documentada em `docs/referencia/ambiente.md` (o teste
  `cargo test -p av-daemon --test docs` falha se uma `AV_*` do código faltar ali). Mostre o valor em uso na aba Sistema, acrescentando o campo em `GET /api/system`
  (`crates/daemon/src/lib.rs`), em `SystemInfo` (`app/src/api.ts`) e no `SystemPanel` (`components/settings/`).

## UI SDK (`app/`)

- A linguagem visual (tokens, temas, tipografia, componentes e o que evitar) está no `DESIGN.md`, na raiz.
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
- Mantenha `docs/` em dia quando mudar comandos, rotas, variáveis de ambiente ou comportamento
  visível ao usuário: atualize a página do assunto no mesmo commit (cada fato mora numa página só; as
  outras linkam). Rota nova entra em `docs/referencia/api-rest.md`, com o caminho exatamente como no
  `.route(...)` (o teste `--test docs` do daemon confere). `docs/referencia/cli.md`, `mcp.md` e
  `atalhos.md` são geradas pelos testes (`cargo test -p av referencia_da_cli`, `cargo test -p av-core
  referencia_mcp`, `pnpm vitest run src/docs-atalhos.test.ts`): não edite à mão, rode e commite. O
  `README.md` fica curto (o que é, começo rápido e links).
