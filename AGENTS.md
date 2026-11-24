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
app/src-tauri               shell Tauri; sobe um daemon embutido e lê sessões locais
```

- **O daemon é o dono dos processos.** Tarefas e terminais rodam nele. Fechar a CLI ou a UI não
  encerra os agents (exceto o daemon embutido do app, que termina junto com ele).
- `cargo build` na raiz ignora o crate Tauri (`default-members`), que precisa de webkit2gtk.
  Use `cargo build -p agent-vision-app` ou `pnpm tauri build`.

### `crates/core`

- `model.rs`: `AgentKind`, `Autonomy`, `TaskSpec`, `Task`, `TaskStatus`, `EventKind`, `TaskEvent`,
  `BusMessage`, `Project`. Serializados em `snake_case`. **Os tipos de `app/src/api.ts`
  espelham esses à mão**, então qualquer mudança aqui precisa ser repetida lá.
- `adapters.rs`: para cada CLI, `build_invocation` monta argv e stdin (autonomia, função, modelo e
  retomada de sessão em `Turn`) e `parse_line` normaliza o JSONL da CLI em `EventKind`. Testes
  unitários no fim do arquivo usam linhas JSONL reais.
- `catalog.rs`: lista os modelos que cada CLI oferece (`GET /agents/{kind}/models`), com nome,
  descrição e provedor, e timeout. O `Manager` guarda o catálogo por 10 min (`cache.rs`).
- `cache.rs`: `TtlCache`, cache com validade e um lock por chave (chamadas simultâneas carregam
  uma vez só). Usado no catálogo de modelos e no estado do git (5 s, limpo quando uma tarefa
  termina).
- `manager.rs`: ciclo de vida das tarefas (submit, cancel via SIGTERM no grupo e depois SIGKILL,
  retry, `send_message` que retoma a sessão num processo novo por turno), projetos e o
  `broadcast` de `BusMessage`.
- `store.rs`: SQLite (ver **Armazenamento**).
- `git.rs`: estado do git de um projeto com `git2` (libgit2 vendorizada, sem rede/OpenSSL),
  exposto em `GET /projects/{id}/git`. **Não troque por chamadas ao binário `git`**: o
  `git status` executa comandos da config do repositório (`core.fsmonitor`, filtros) e os agents
  editam essas pastas. Também cuida das worktrees das tarefas isoladas (`TaskSpec.isolated`):
  `create_worktree` (branch `av/<id>`), `review` (diff contra o commit de partida), `merge`
  (commit do que estiver solto + fast-forward ou commit de merge, sem sobrescrever mudanças
  locais do projeto) e `remove_worktree`. O agent roda em `Task::run_dir()`, não em `spec.cwd`.
- `tests/manager.rs`: testes de integração com uma CLI falsa (script shell) via
  `Manager::with_binaries` e `Store::in_memory()`.

### `crates/daemon`

- `lib.rs`: rotas em `router()`, `Config::from_env()` (`AV_ADDR`, `AV_DB`,
  `AV_ALLOWED_ORIGINS`) e a segurança: só `127.0.0.1`, `Host` local (contra DNS rebinding) e
  `Origin` numa lista permitida (Vite dev em `:1420` e Tauri). Não afrouxe essas checagens: o
  daemon executa processos com acesso ao disco.
- `terminal.rs`: PTY (`portable-pty`) com a TUI interativa do agent, retomando a sessão
  (`claude --resume`, `codex resume`, `omp --resume`). Mantém scrollback para reconectar.
  Rotas `/api/terminals*`.

### `crates/cli`

`main.rs` (clap), `client.rs` (HTTP + WebSocket para o daemon; sobe o daemon se preciso) e
`render.rs` (saída colorida dos eventos). IDs aceitam prefixo.

### `app/` (frontend)

- `src/api.ts`: tipos, cliente HTTP (`api.*`), `AGENT_LABEL`.
- `src/lib/daemon.ts`: hooks TanStack Query (`useTasks` paginado com `TASK_PAGE`,
  `useProjects`, mutations). O WebSocket do daemon **só atualiza o cache** do Query; não crie
  estado paralelo.
- `src/router.tsx` + `router-search.ts`: TanStack Router com hash history (`#/` visão geral,
  `#/board` e `#/board/<projeto>` quadro, `#/tasks/<id>`, `#/sessions/<agent>/<id>`, `?filter=`).
- `src/lib/task-chat.ts` + `transcript.ts`: cada tarefa é um chat do TanStack AI (`useChat`). O
  transcript é derivado dos eventos e entregue como `MESSAGES_SNAPSHOT`. Enviar mensagem chama
  `POST /tasks/{id}/messages`.
- `src/lib/sessions.ts`: sessões locais das CLIs, só no desktop (`hasDesktopSessionApi()`), via
  comandos Tauri.
- `src/lib/terminals.ts` + `components/TerminalView.tsx`: terminal com `xterm.js` (addon WebGL).
- `src/components/`: `ProjectSidebar` (projetos → tarefas e sessões, menu de contexto do
  projeto), `TaskView`, `SessionView`, `Transcript`, `DelegateDialog`, `SettingsDialog`,
  `AddProjectDialog`, `Dashboard` (tela inicial) e `Board` (quadro kanban).
- `src/components/board/`: primitivo `board` feito com `createTransfer` do `@ui-sdk/core`
  (arrastar cartões entre colunas). As colunas são o estado das tarefas, que é do daemon: soltar
  um cartão só pede a ação por `onMove` (cancelar ou reenviar) e o cartão muda de coluna quando
  o daemon avisa. Não guarde ordem ou coluna de cartão no app.
- Markdown com Streamdown e código com Shiki (`lib/highlighter.tsx`).

### `app/src-tauri`

- `main.rs`: usa um daemon já rodando ou sobe um embutido, registra `tauri-plugin-dialog`
  (seletor de pasta) e `tauri-plugin-notification` (que substitui `window.Notification`, usado
  por `app/src/lib/notify.ts`) e define `WEBKIT_DISABLE_DMABUF_RENDERER=1` no Linux.
- `sessions.rs`: comandos `list_sessions` e `read_session_conversation`. Lê o histórico local
  de `~/.claude` (ou `CLAUDE_CONFIG_DIR`), `~/.codex` (ou `CODEX_HOME`) e `~/.omp/agent`,
  **só dentro dos projetos cadastrados**. É somente leitura: nunca escreva nesses diretórios.

## Adicionar ou mudar um agent

Um agent novo passa por todas as camadas:

1. `AgentKind` em `crates/core/src/model.rs` (`as_str`, `label`, `binary`) e a variável
   `AV_<NOME>_BIN` no manager.
2. `build_invocation` e `parse_line` em `adapters.rs`, com testes de parsing.
3. `catalog.rs` (modelos) e `resume_args` em `crates/daemon/src/terminal.rs`.
4. `AgentKind` e `AGENT_LABEL` em `app/src/api.ts`, filtros em `ProjectSidebar.tsx`.
5. Leitura de sessões em `app/src-tauri/src/sessions.rs`, se a CLI guardar histórico local.
6. Tabela de autonomia e requisitos no `README.md`.

## Armazenamento

- **Daemon (fonte da verdade):** SQLite via `rusqlite` (bundled, WAL) em
  `crates/core/src/store.rs`. Caminho padrão `dirs::data_dir()/agent-vision/agent-vision.db`;
  `AV_DB` sobrescreve.
  - `tasks(id, status, created_at, data)`: `data` é o `Task` inteiro em JSON; as outras colunas
    existem só para índice e ordenação. Paginação por cursor (`before` = id da última tarefa).
  - `events(task_id, seq, data)`: log de eventos por tarefa, só de inserção (`TaskEvent` em
    JSON), lido de forma incremental com `events(task_id, after)`.
  - `projects(id, path UNIQUE, data)`: diretórios que o usuário adicionou.
  - Mudanças de esquema usam `CREATE TABLE IF NOT EXISTS` no `open`. Bancos existentes precisam
    continuar abrindo.
- **App:** `localStorage` só para preferências de UI (chaves `av.*`), via
  `app/src/lib/user-settings.ts` (`av.settings`), `app/src/lib/sidebar-state.ts` (`av.sidebar`:
  projetos expandidos, seções recolhidas, filtro de sessões e última tela) e
  `app/src/hooks/use-persistent-state.ts`.
  Nunca guarde tarefas, projetos ou histórico ali; eles vêm da API do daemon.

## UI SDK (`app/`)

- Antes de usar ui-sdk, siga a skill `ui-sdk` (`.claude/skills/ui-sdk`) e leia
  `app/node_modules/@ui-sdk/react/docs/llms.txt`. Os componentes ficam em
  `docs/components/<nome>.md`.
- Para criar um componente que o ui-sdk não oferece, procure por título em
  `app/node_modules/@ui-sdk/react/docs/core.md` e leia `rendering.md` ao lado.
- Estilo: `@ui-sdk/core/web.css` na camada `components` (`app/src/index.css`) + Tailwind v4 para
  layout. Use os tokens de cor do tema (`text-muted-fg`, `border-line`, `bg-muted`,
  `text-failed`, `primary`...), não cores fixas: temas e cor de destaque são configuráveis.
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

- Testes de UI ficam em `app/src/*.agent.test.tsx` e rodam em pt-BR (`av.settings`): use os
  textos em português nas consultas. Usam `createAgent` do ui-sdk (`agent.act`) e Testing
  Library, com `api.*` mockado via `vi.spyOn`. Popovers como `Menu` funcionam melhor com
  `fireEvent` + `findByRole("menuitem")`.
- `app/src/test/setup.ts` cobre lacunas do jsdom que o ui-sdk usa. Se um componente novo
  quebrar no jsdom, complete ali.
- Ao mudar comportamento visível, atualize ou crie o teste correspondente e rode
  `pnpm typecheck` + `pnpm test` (frontend) ou `cargo test` (Rust).

## Convenções

- Comentários, nomes de testes, documentação e mensagens de commit em **português**. Commits no
  formato Conventional Commits (`feat:`, `fix(app):`, `docs:`...).
- Rust edition 2024, workspace com dependências compartilhadas em `Cargo.toml`.
- O frontend usa o alias `@/` para `app/src`.
- Mantenha o `README.md` em dia quando mudar comandos, rotas, variáveis de ambiente ou
  comportamento visível ao usuário.
