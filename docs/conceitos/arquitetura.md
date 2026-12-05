# Arquitetura

Como o agent-vision está dividido, quem fala com quem e o caminho de uma tarefa: do pedido até o
processo da CLI do agent e de volta como eventos na tela. Serve para quem usa (entender o que
acontece ao fechar o app, por exemplo) e para quem vai mexer no código.

## Visão geral

> Versões interativas, com links para o código: [daemon](../diagramas/arquitetura-do-daemon.html),
> [app desktop](../diagramas/arquitetura-do-app.html) e [turno de uma tarefa](../diagramas/turno-de-uma-tarefa.html)
> (abra no navegador a partir de um clone; todos os diagramas em [`docs/diagramas`](../diagramas/README.md)).

O agent-vision é um orquestrador local de agents de IA. Ele não fala com nenhum modelo diretamente:
delega tarefas para as CLIs de agents que você já usa (**Claude Code**, **Codex** e **Oh My Pi**),
lê a saída delas, guarda tudo em SQLite e mostra o andamento ao vivo pela CLI `av`, pela API ou pelo
app desktop.

```
            ┌──────────── av (CLI) ────────────┐
            │                                   │
 app Tauri ─┼──► daemon (axum: REST + WebSocket) ┼──► claude -p --output-format stream-json
 (React)    │        │                          │──► codex exec --json
            │        │                          │──► omp --print --mode json
            │        └─ SQLite (tarefas + eventos)
```

## Componentes

| Parte | Crate / pasta | O que faz |
| ----- | ------------- | --------- |
| Core | `crates/core` (`av-core`) | Modelo de domínio, adapters de cada CLI (montam a invocação e normalizam o JSONL em eventos), persistência SQLite e o `Manager`, dono do ciclo de vida das tarefas. Não tem rede. |
| Daemon | `crates/daemon` (`av-daemon`) | Expõe o `Manager` por HTTP (REST) e WebSocket em `127.0.0.1:7317` (axum). Também roda os terminais PTY, os serviços, o servidor MCP de orquestração, o webhook e a integração com o code-index. **É o dono dos processos.** |
| CLI | `crates/cli` (`av`) | Cliente HTTP + WebSocket do daemon. `av daemon` sobe o daemon; `av run` sobe um em segundo plano se nenhum responder. |
| App | `app/` | Frontend React + Vite. Fala com o daemon por HTTP e WebSocket, no desktop ou no navegador. |
| Shell Tauri | `app/src-tauri` | Janela desktop do app. Usa um daemon que já esteja rodando ou sobe um embutido, que termina junto com o app. |

O app usa:

- **UI:** [ui-sdk](https://ui-sdk.dev) (componentes sem estilo + `web.css`) com Tailwind v4 para
  layout. Antes de mexer, leia o `AGENTS.md` e a skill `.claude/skills/ui-sdk`.
- **Dados:** TanStack Query. O WebSocket do daemon só atualiza o cache (ver
  [abaixo](#o-websocket-só-atualiza-o-cache)).
- **Rotas:** TanStack Router com hash history (`#/` visão geral, `#/board` quadro, `#/tasks/<id>`,
  filtro em `?filter=`). A lista completa de rotas está nos [guias do app](../guias/app/README.md).
- **Conversa:** TanStack AI (`useChat`). Cada tarefa é um chat: o transcript é derivado dos eventos e
  entregue como `MESSAGES_SNAPSHOT`, e enviar uma mensagem continua a sessão do agent
  (`POST /tasks/{id}/messages`).
- **Markdown:** Streamdown, com destaque de código pelo Shiki.

## Quem fala com quem

```mermaid
flowchart LR
    subgraph clientes[Clientes]
        cli["av (CLI)"]
        app["app (React)<br/>Tauri ou navegador"]
    end

    subgraph daemon["daemon (127.0.0.1:7317)"]
        api["REST /api/*"]
        ws["WebSocket /api/ws"]
        mcp["MCP /mcp/{id da tarefa}"]
        pty["PTY<br/>terminais e serviços"]
        host["hospedeiro de plugins"]
        mgr["Manager (av-core)"]
        bus(("barramento"))
    end

    db[("SQLite")]
    clis["claude / codex / omp<br/>(uma por turno)"]
    tui["TUI do agent ou shell"]
    svc["serviços do projeto"]
    hist["histórico local das CLIs<br/>(somente leitura)"]
    plugin["plugins<br/>(no sandbox)"]
    ext["gh / az / code-index / webhook"]

    cli -- HTTP --> api
    app -- HTTP --> api
    cli -- WebSocket --> ws
    app -- WebSocket --> ws
    api --> mgr
    mgr --> db
    mgr -- "stdin: prompt<br/>stdout: JSONL" --> clis
    clis -- "ferramentas de orquestração" --> mcp
    mcp --> mgr
    mgr --> bus
    bus --> ws
    pty --> tui
    pty --> svc
    app -- "WebSocket do terminal" --> pty
    mgr -. lê .-> hist
    host -- "JSON-RPC no stdin/stdout" --> plugin
    host -- "api (Caller::Plugin)" --> api
    host -- "feed de mudanças" --> mgr
    mcp -- "ferramentas do plugin" --> host
    daemon -.-> ext
```

- **REST (`/api/*`):** tudo o que lê ou muda estado: enviar tarefa, cancelar, mandar mensagem, listar,
  projetos, presets, estatísticas. As rotas estão na [referência da API](../referencia/api-rest.md).
- **WebSocket (`/api/ws`):** repassa as mensagens do barramento do `Manager` (`BusMessage`: tarefa
  atualizada, evento novo, tarefa apagada, projetos, presets, limites, sessões e serviços que mudaram).
  Formato em [WebSocket](../referencia/websocket.md).
- **stdio das CLIs:** cada turno de uma tarefa é um processo novo da CLI, menos no Claude Code, cujo processo
  fica aberto entre os turnos e recebe as mensagens pelo stdin em `stream-json`
  ([sessão viva](ciclo-da-tarefa.md#sessão-viva-do-claude-code)). O prompt vai pelo stdin (para
  não depender de escape de argumentos, e para prompts que começam com `-`), o stdout traz JSONL e o
  stderr vira eventos `stderr`.
- **PTY:** terminais interativos (a TUI do agent retomando a sessão, ou um shell solto) e os serviços
  da janela Serviços rodam num pseudo-terminal do daemon. O cliente se conecta por WebSocket, recebe o
  scrollback e depois a saída ao vivo; desconectar não encerra o processo.
- **MCP (`/mcp/{id da tarefa}`):** o daemon é um servidor MCP (Streamable HTTP, sem sessão, só POST com
  JSON-RPC). Cada tarefa recebe a própria URL e um token só dela, válido enquanto o turno está aberto
  (variável `AV_MCP_TOKEN` na CLI); o id no caminho diz quem chama e o token confirma. Por ele os agents
  delegam subtarefas, esperam e leem o resultado; ver [Orquestração](../guias/orquestracao.md) e a
  [referência MCP](../referencia/mcp.md). O Oh My Pi, que não aceita servidor MCP por execução, recebe
  as mesmas ferramentas por uma extensão.
- **Plugins:** o hospedeiro (`crates/daemon/src/plugins/host.rs`) abre cada plugin ligado e aprovado,
  sempre dentro do sandbox, e conversa com ele por JSON-RPC na entrada e na saída padrão. O plugin chama a
  API pelo mesmo canal (`api`): o hospedeiro repassa o pedido ao roteador do daemon, dentro do processo, com
  a identidade do plugin, e a mesma tabela de escopos dos tokens decide o que ele alcança. Na outra
  direção, o hospedeiro entrega o feed de mudanças (`changes`, com cursor por plugin) e repassa as
  ferramentas do plugin às tarefas cujo preset o lista. Ver [Plugins](../guias/plugins.md) e
  [Plugins: manifesto e protocolo](../referencia/plugins.md).
- **Histórico das CLIs:** o daemon lê as sessões locais do Claude Code, do Codex e do Oh My Pi,
  somente leitura e só dentro dos projetos cadastrados.
- **Saída para fora:** só o daemon sai da máquina, e só pelo que você configurou: as CLIs `gh` e `az`
  (que já têm o login), o servidor do code-index e o webhook. O core não tem rede. Ver
  [Segurança](seguranca.md).

## O daemon é o dono dos processos

Tarefas, terminais, serviços e plugins rodam no daemon. A CLI `av` e o app são só clientes: fechar a CLI ou a
janela não encerra os agents. A exceção é o daemon embutido do app desktop, que termina junto com
ele (o app pergunta antes de fechar se ainda houver tarefas ou serviços nele). As formas de subir o
daemon estão em [Daemon e app](../comecar/daemon-e-app.md); a decisão está no
[ADR 0001](../contribuir/decisoes/0001-daemon-dono-dos-processos.md).

Como o daemon é a fonte da verdade, ele também guarda o estado: tarefas, eventos, projetos, presets e
configurações ficam no SQLite dele ([Armazenamento](armazenamento.md)). Se o daemon cair com tarefas
rodando, elas são marcadas como interrompidas na próxima subida
([Ciclo da tarefa](ciclo-da-tarefa.md#interrompidas-na-subida-do-daemon)).

## De uma tarefa a um processo e de volta

O caminho de uma tarefa, de `POST /api/tasks` até a tela:

```mermaid
sequenceDiagram
    autonumber
    participant C as Cliente (app ou av)
    participant D as Daemon (rotas)
    participant M as Manager
    participant S as SQLite
    participant R as Runner
    participant CLI as CLI do agent
    participant W as WebSocket

    C->>D: POST /api/tasks (TaskSpec)
    D->>M: submit(spec)
    M->>M: prepare_spec: copia preset e instruções do projeto
    M->>S: grava a tarefa (queued)
    M-->>W: task_updated
    M->>R: tokio::spawn(runner.run)
    D-->>C: 201 com a tarefa
    R->>R: esperas: horário, dependência, pausa, vaga
    R->>S: user_message (o prompt do turno)
    R->>CLI: build_invocation → spawn (prompt no stdin)
    R->>S: running
    R-->>W: task_updated
    loop cada lote de linhas do stdout (até 64)
        CLI-->>R: linhas JSONL
        R->>R: parse_line → EventKind
        R->>S: grava os eventos numa transação
        R-->>W: task_event
    end
    CLI-->>R: fim do processo
    R->>R: finish_turn: tokens e custo
    R->>S: review / completed / failed
    R-->>W: task_updated
    W-->>C: atualiza o cache do Query
```

### Os adapters: `build_invocation` e `parse_line`

Toda a diferença entre as CLIs fica em `crates/core/src/adapters/`, em duas funções por CLI:

- **`build_invocation(spec, programa, turno)`** monta o processo (`Invocation`: programa, argumentos,
  stdin e variáveis de ambiente) a partir da `TaskSpec` e do `Turn` (o prompt do turno, a sessão a
  retomar, o endpoint de orquestração e quanto ainda resta do teto de custo). É ali que a autonomia
  vira as flags de cada CLI ([Autonomia](../referencia/autonomia.md)), que modelo, esforço e função
  entram, e que o endpoint MCP é injetado (`--mcp-config` no Claude Code,
  `-c mcp_servers.agent_vision.*` no Codex, `--extension` + `AV_MCP_URL` no Oh My Pi). A mesma função
  gera a prévia do envio (o comando que o app mostra antes de delegar).
- **`parse_line(agent, linha, estado)`** lê uma linha do JSONL da CLI e devolve zero ou mais
  `EventKind` normalizados: `session_started`, `message`, `thinking`, `tool_call`, `tool_result`,
  `result`, `error`, `rate_limit`. Linha que não é JSON vira `raw`, preservada para depuração. Cada
  parser separa o que lê, o que ignora de propósito (lista com o motivo de cada tipo) e o resto, que é
  contado por agent em `formats.rs` e aparece na aba **Sistema** como **Formato dos logs**: um tipo
  novo ali costuma ser mudança de formato da CLI.

Do outro lado, o `Runner` (`crates/core/src/manager/runner.rs`) trata os eventos:

- `session_started` grava o id da sessão (que permite continuar a conversa depois) e o modelo.
- `result` acumula tokens, custo informado, resumo e modelo do turno. O custo é fechado no fim do
  turno ([Custos e limites](custos-e-limites.md)).
- `rate_limit` não entra no log da tarefa: vira o estado de limites do plano do agent.
- Sob carga, as linhas que já estão prontas no stdout (até 64) são gravadas numa transação só. Os
  eventos são gravados **antes** de ir para o barramento, para que um cliente que busque
  `events?after=` ao receber o aviso já ache o evento no banco.

Cada turno é um processo novo da CLI (no Claude Code, o processo vivo da tarefa, quando há:
[sessão viva](ciclo-da-tarefa.md#sessão-viva-do-claude-code)). Continuar a conversa (`POST /tasks/{id}/messages`) abre a CLI
de novo retomando a sessão (`--resume` no Claude Code e no Oh My Pi, `resume` no Codex); o custo exibido
é a soma dos turnos. Para acrescentar uma CLI, veja [Adicionar um agent](../contribuir/adicionar-agent.md).

## O WebSocket só atualiza o cache

No app, os dados vêm das consultas do TanStack Query (`app/src/lib/daemon.ts`). O WebSocket do daemon
não alimenta nenhum estado próprio: cada mensagem só atualiza o cache do Query.

- `task_updated` entra na lista paginada de tarefas, na tarefa aberta e nas contagens (`upsertTask`).
- `task_event` acrescenta o evento ao log da tarefa.
- As outras mensagens trocam a entrada no cache (os limites do agent que informou de novo) ou
  invalidam as consultas correspondentes (projetos, presets, sessões, serviços), que o Query relê.
- Ao (re)conectar, o app invalida todas as consultas, que voltam a ser lidas da API.
- Quando um cliente fica para trás, o daemon manda `{"kind":"resync"}` com o último evento gravado de
  cada tarefa ativa; o app relê listas e contagens e busca só os eventos que faltam
  (`events?after=`), sem baixar as conversas de novo.

Assim a tela nunca diverge do daemon: o que aparece é sempre a última resposta da API, corrigida ao
vivo pelo barramento. Ver o [ADR 0009](../contribuir/decisoes/0009-websocket-so-atualiza-o-cache.md).

## Segurança da superfície local

O daemon só escuta em `127.0.0.1`, recusa `Host` que não seja local (contra DNS rebinding), só aceita
`Origin` de uma lista (Vite dev em `:1420` e o Tauri, mais `AV_ALLOWED_ORIGINS`) e exige o token mestre
(arquivo `token` ao lado do banco, modo `0600`) em toda rota menos `GET /api/health`; o MCP aceita só o
token da tarefa. Os detalhes estão em [Segurança](seguranca.md#token-da-api).

## Veja também

- [Ciclo da tarefa](ciclo-da-tarefa.md)
- [Worktrees](worktrees.md)
- [Armazenamento](armazenamento.md)
- [Decisões de arquitetura](../contribuir/decisoes/README.md)
