# agent-vision

Orquestrador de agents de IA. Delega tarefas para CLIs de agents que você já usa
(**Claude Code**, **Codex** e **Oh My Pi**) e acompanha tudo ao vivo pela CLI `av`, pela API ou pelo app desktop.

```
            ┌──────────── av (CLI) ────────────┐
            │                                   │
 app Tauri ─┼──► daemon (axum: REST + WebSocket) ┼──► claude -p --output-format stream-json
 (React)    │        │                          │──► codex exec --json
            │        │                          │──► omp --print --mode json
            │        └─ SQLite (tarefas + eventos)
```

- **`crates/core`** (`av-core`): modelo de domínio, adapters de cada CLI (montam a invocação e
  normalizam o JSONL em eventos), persistência SQLite e o `Manager`, dono do ciclo de vida.
- **`crates/daemon`** (`av-daemon`): expõe o `Manager` por HTTP/WebSocket. **É o dono dos
  processos**: fechar a UI ou a CLI não interrompe os agents.
- **`crates/cli`** (`av`): CLI; `av daemon` sobe o daemon.
- **`app/`**: frontend React + Vite e o shell Tauri (`app/src-tauri`).
  - **UI:** [ui-sdk](https://ui-sdk.dev) (componentes sem estilo + `web.css`) com Tailwind v4
    para layout. Antes de mexer, leia o `AGENTS.md` e a skill `.claude/skills/ui-sdk`.
  - **Dados:** TanStack Query. O WebSocket do daemon só atualiza o cache.
  - **Rotas:** TanStack Router com hash history (`#/` visão geral, `#/board` quadro,
    `#/tasks/<id>`, filtro em `?filter=`).
  - **Conversa:** TanStack AI (`useChat`). Cada tarefa é um chat: o transcript é derivado
    dos eventos e entregue como `MESSAGES_SNAPSHOT`, e enviar uma mensagem continua a sessão
    do agent (`POST /tasks/{id}/messages`).
  - **Markdown:** Streamdown, com destaque de código pelo Shiki.

## Requisitos

- Rust (stable) e Node + pnpm
- `claude`, `codex` e/ou `omp` no PATH (ou `AV_CLAUDE_BIN`, `AV_CODEX_BIN`, `AV_OMP_BIN`)
- Para o app desktop no Linux: `webkit2gtk-4.1` (Arch/Manjaro: `sudo pacman -S webkit2gtk-4.1`)

## Uso

### CLI

```sh
cargo install --path crates/cli     # instala o binário `av`

av daemon                           # sobe o daemon (o `av run` também sobe sozinho se precisar)
av agents                           # CLIs detectadas
av models claude                    # modelos aceitos em --model (-r consulta a CLI de novo)
av run claude -C ~/projeto -r revisor "revise o último commit" -f
av run codex -a read-only -r analista "explique a arquitetura deste repo"
av run omp -C ~/projeto -a read-only "explique a arquitetura deste repo" -f
av ps                               # tarefas ativas (-a para todas)
av logs 1f81 -f                     # IDs aceitam prefixo
av show 1f81
av kill 1f81
av send 1f81 "agora rode os testes" -f   # continua a conversa (retoma a sessão)
av retry 1f81 -f                         # reenvia como tarefa nova
av rm 1f81                               # apaga uma tarefa parada e o histórico dela
av run claude -C ~/projeto -w "refatore o módulo X"   # isolada numa worktree (branch av/<id>)
```

### App desktop

```sh
cd app
pnpm install
pnpm tauri dev
```

O app usa um daemon que já esteja rodando ou sobe um embutido. O daemon embutido termina
quando o app fecha. Para que os agents sobrevivam ao app, rode `av daemon` separadamente.

Em **Delegar tarefa**, as sugestões de modelo vêm da CLI selecionada. No Oh My Pi,
elas incluem o provedor (`provedor/modelo`). Você também pode digitar um ID manualmente
ou deixar o campo vazio para usar o padrão da CLI.

O app abre na **Visão geral** (`Início`): o que está rodando, as falhas que ainda não foram
reenviadas, o que terminou há pouco, o custo do dia, os projetos e quais CLIs estão instaladas.
O **Quadro** mostra as tarefas em colunas por estado, com filtro por projeto. Arrastar um cartão
para **Cancelada** interrompe a tarefa; arrastar para **Na fila** a reenvia como tarefa nova. As
mesmas ações estão no menu `…` de cada cartão.

O app trabalha por **projetos**: adicione as pastas em **Adicionar**, na lateral (no desktop há
um seletor de pasta nativo). Só os projetos cadastrados têm as sessões locais do Claude Code e do
Codex lidas, e delegar uma tarefa exige escolher um projeto. Tarefas criadas pela CLI em outros
diretórios aparecem à parte, com um botão para adicionar o diretório como projeto. Remover um
projeto só para a leitura das sessões; tarefas e arquivos continuam onde estão.

A lista carrega 50 tarefas por vez (**Carregar tarefas mais antigas**). Uma tarefa parada pode
ser excluída com a conversa dela. No desktop, selecione uma sessão local para ler a conversa e
expandir as chamadas de ferramenta.

**Abrir no terminal** (numa tarefa encerrada ou numa sessão local) abre a TUI interativa do
agent no mesmo diretório, retomando a conversa (`claude --resume <id>` / `codex resume <id>`).
O PTY é do daemon: sair da tela não encerra o processo, e voltar reconecta com o scrollback.
Clicar de novo na mesma sessão reaproveita o terminal aberto. **Fechar terminal** encerra o
processo. O terminal é renderizado com [xterm.js](https://xtermjs.org) e o addon WebGL.

**Isolar numa worktree** (ao delegar, ou `av run -w`) faz o agent trabalhar numa branch própria
(`av/<id>`), numa `git worktree` fora da pasta do projeto, para que vários agents não se
atropelem. Exige um repositório git com pelo menos um commit; mudanças sem commit do projeto e
arquivos ignorados (como `node_modules`) não vão junto. Em **Revisar mudanças**, na tarefa, você
vê o diff e escolhe:

- **Mesclar:** o que estiver solto na worktree vira um commit, que entra na branch atual do
  projeto por fast-forward ou commit de merge, e a pasta do projeto é atualizada. Se houver
  conflito, ou se o projeto tiver mudanças locais nos mesmos arquivos, nada é alterado.
- **Descartar:** apaga a worktree e a branch. Excluir a tarefa faz o mesmo.

Depois de mesclar ou descartar, a worktree deixa de existir e a conversa não pode ser retomada;
reenvie como tarefa nova.

O app avisa quando uma tarefa termina ou falha: notificação do sistema se a janela estiver fora
de foco, ou um aviso dentro do app se você estiver em outra tela. Desligue em
**Configurações → Tarefas**.

> **Wayland/NVIDIA:** o WebKitGTK pode derrubar a janela com
> `Error 71 (Protocol error) dispatching to Wayland display`. O app define
> `WEBKIT_DISABLE_DMABUF_RENDERER=1` automaticamente no Linux. Se ainda falhar, tente também
> `__NV_DISABLE_EXPLICIT_SYNC=1 pnpm tauri dev`.
> Um monitor a 240 Hz não garante que a janela acompanhe essa frequência. Em
> Wayland/NVIDIA, o caminho de renderização usado sem DMA-BUF pode entregar
> quadros com menos frequência que o monitor.

### Só a UI no navegador

```sh
av daemon &
cd app && pnpm dev        # http://localhost:1420
```

## Autonomia

| `--autonomy` | Claude Code                      | Codex                                        | Oh My Pi                                          |
| ------------ | -------------------------------- | -------------------------------------------- | ------------------------------------------------- |
| `read-only`  | `--permission-mode plan`         | `-s read-only`                               | Ferramentas de leitura, extensões desativadas      |
| `edit` (padrão) | `--permission-mode acceptEdits` | `-s workspace-write`                       | `--approval-mode=write`: escrita **sem sandbox**  |
| `full`       | `--dangerously-skip-permissions` | `--dangerously-bypass-approvals-and-sandbox` | `--approval-mode=yolo`                            |

A função (`--role`) vira `--append-system-prompt` no Claude Code e no Oh My Pi;
no Codex, vira um preâmbulo no prompt.

`av send` retoma a sessão da CLI pelo ID. No Oh My Pi, o adapter passa `--resume <id>`
e envia o novo prompt pelo stdin. Cada turno é um processo novo; o custo exibido é a soma dos turnos.

## API

Base: `http://127.0.0.1:7317/api`

| Método | Rota                       | Descrição                                   |
| ------ | -------------------------- | ------------------------------------------- |
| GET    | `/health`                  | status do daemon                            |
| GET    | `/agents`                  | CLIs suportadas e se estão instaladas       |
| GET    | `/agents/{kind}/models?refresh=&cached=` | modelos da CLI: `{id, name, description, provider, default}`. Guardados por 10 min; `refresh=true` consulta de novo, `cached=true` não abre a CLI |
| GET    | `/tasks?limit=&before=`    | tarefas (mais recentes primeiro); `before` é o id da última da página anterior |
| GET    | `/tasks/counts`            | quantidade de tarefas por status            |
| POST   | `/tasks`                   | delega `{agent, prompt, cwd, role?, model?, autonomy?, isolated?}` |
| GET    | `/tasks/{id}`              | detalhes                                    |
| DELETE | `/tasks/{id}`              | apaga a tarefa e os eventos (409 se rodando) |
| GET    | `/tasks/{id}/events?after=`| eventos normalizados                        |
| POST   | `/tasks/{id}/cancel`       | cancela (SIGTERM no grupo, SIGKILL após 5s) |
| POST   | `/tasks/{id}/retry`        | reenvia como nova tarefa                    |
| POST   | `/tasks/{id}/messages`     | continua a conversa `{text}` (409 se rodando) |
| GET    | `/tasks/{id}/review`       | diff da worktree da tarefa: arquivos, patch e branch de destino |
| POST   | `/tasks/{id}/worktree/merge` | mescla na branch atual do projeto e remove a worktree (409 em conflito) |
| POST   | `/tasks/{id}/worktree/discard` | apaga a worktree e a branch da tarefa |
| GET    | `/projects`                | projetos cadastrados                        |
| POST   | `/projects`                | cadastra `{path, name?}` (409 se já existe) |
| DELETE | `/projects/{id}`           | remove o projeto da lista                   |
| GET    | `/projects/{id}/git`       | branch, último commit, mudanças locais e distância do upstream (`null` fora de um repositório) |
| GET    | `/ws`                      | WebSocket com `task_updated`, `task_event`, `task_deleted` e `projects_changed` |

### Segurança

O daemon dispara processos com acesso ao seu disco. Por isso:

- ouve só em `127.0.0.1` por padrão;
- rejeita `Host` que não seja local (proteção contra DNS rebinding);
- rejeita requisições de navegador com `Origin` fora da lista permitida (Vite dev e Tauri).
  Para adicionar origens, use `AV_ALLOWED_ORIGINS`.

## Configuração

No app, abra **Configurações** (engrenagem no cabeçalho) para escolher o idioma, o tema e os
padrões de agent, diretório de trabalho e autonomia para novas delegações. O idioma padrão
é inglês; também é possível escolher português brasileiro ou seguir o idioma do sistema
(idiomas não suportados usam inglês). As preferências só são aplicadas ao salvar e ficam no
armazenamento local do app ou navegador. Alterações feitas ao delegar uma tarefa não mudam
esses padrões. Autonomia total só pode ser escolhida por tarefa.

### Ambiente

| Variável              | Padrão                                       |
| --------------------- | -------------------------------------------- |
| `AV_ADDR`             | `127.0.0.1:7317`                             |
| `AV_DB`               | `~/.local/share/agent-vision/agent-vision.db` |
| `AV_ALLOWED_ORIGINS`  | (vazio; soma-se às origens padrão)           |
| `AV_WORKTREES`        | pasta `worktrees` ao lado do banco           |
| `AV_CLAUDE_BIN`       | `claude` no PATH                             |
| `AV_CODEX_BIN`        | `codex` no PATH                              |
| `AV_OMP_BIN`          | `omp` no PATH                                |
| `VITE_AV_ADDR` (UI)   | `127.0.0.1:7317`                             |

## Desenvolvimento

```sh
cargo test                 # core (adapters + manager com CLI falsa) e daemon
cargo clippy --all-targets
cd app && pnpm test        # transcript, conexão do chat e teste de agent da UI
cd app && pnpm build       # typecheck + build do frontend
```

`cargo build` na raiz ignora o crate Tauri (`default-members`); use
`cargo build -p agent-vision-app` ou `pnpm tauri build` para o app.
