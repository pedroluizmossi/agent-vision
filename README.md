# agent-vision

Orquestrador local de agents de IA. Delega tarefas para as CLIs de agents que você já usa
(**Claude Code**, **Codex**, **Oh My Pi** e **Antigravity**) e acompanha tudo ao vivo pela CLI `av`, pela API ou pelo app
desktop.

![Delegar uma tarefa pela tela inicial e acompanhar o agent ao vivo](docs/imagens/readme/delegar.gif)

O daemon é o dono dos processos: fechar a CLI ou o app não interrompe os agents, a não ser que o daemon
seja o que o próprio app subiu ([Daemon e app](docs/comecar/daemon-e-app.md#daemon-embutido-no-app)). Tudo fica na sua máquina,
num banco SQLite, e o daemon só atende em `127.0.0.1`.

```
            ┌──────────── av (CLI) ────────────┐
            │                                   │
 app Tauri ─┼──► daemon (axum: REST + WebSocket) ┼──► claude -p --output-format stream-json
 (React)    │        │                          │──► codex exec --json
            │        │                          │──► omp --print --mode json
            │        │                          │──► agy
            │        └─ SQLite (tarefas + eventos)
```

## Como é

**Visão geral.** O que está rodando, o que espera você e quanto custou hoje, com o campo para perguntar,
delegar ou orquestrar.

![Visão geral: tarefas esperando revisão, concluídas e custo do dia](docs/imagens/readme/visao-geral.png)

**Conversa da tarefa.** As ferramentas, as edições e o resultado do agent, ao vivo. A conversa continua
depois do turno.

![Conversa de uma tarefa, com o código editado e o resultado](docs/imagens/readme/tarefa.png)

**Revisão.** A tarefa isolada roda numa worktree própria. Nada chega à pasta do projeto até você mesclar.

![Diff de uma tarefa isolada, com os botões de descartar e mesclar](docs/imagens/readme/revisao.png)

**Quadro.** Todas as execuções por estado, com agent, tempo e custo.

![Quadro de execuções agrupado por estado](docs/imagens/readme/quadro.png)

As imagens vêm de uma instância de demonstração, com projetos e respostas de exemplo.

## O que ele faz

- **Delega e acompanha.** Manda um pedido para uma CLI, com modelo, esforço e autonomia, e mostra a
  conversa, as ferramentas, o custo e o resultado ao vivo. A conversa continua depois do turno.
- **Isola o trabalho.** A tarefa pode rodar numa worktree git própria, com diff, revisão e merge.
- **Organiza.** Quadro por estado, fila, agenda, dependências, pausa por projeto,
  revisão e tentativa automáticas, etiquetas, favoritos, presets e modelos de tarefa.
- **Agents delegam para agents.** Cada tarefa recebe ferramentas MCP do próprio daemon para criar e
  acompanhar subtarefas, com limites de profundidade e quantidade.
- **Lê o que você já fez.** Indexa as sessões locais das CLIs nos projetos cadastrados (somente leitura)
  para busca, uso e custo.
- **Roda os serviços dos projetos.** A janela Serviços sobe, acompanha e para os serviços, com log colorido,
  porta e saúde.
- **Integra.** Issues do GitHub e work items do Azure DevOps (pelas CLIs `gh` e `az`), code-index e
  webhook de fim de tarefa.

## Começo rápido

Roda no Linux e no Windows, nativo nos dois ([Windows](docs/comecar/windows.md)); o macOS não é suportado.
Requisitos: Rust (stable), Node + pnpm e pelo menos uma das CLIs `claude`, `codex`, `omp` ou `agy` no PATH. Para o
app no Linux, `gtk4`. Detalhes em [Instalação](docs/comecar/instalacao.md).

```sh
cargo install --path crates/cli          # instala a `av`

av run claude -C ~/projeto "explique a arquitetura deste repo" -a read-only -f
av ps                                     # tarefas ativas
av logs <id> -f                           # eventos ao vivo (o id aceita prefixo)
```

O `av run` sobe o daemon sozinho se ele não estiver rodando. Para o app desktop:

```sh
cd app
pnpm install
pnpm tauri dev
```

O passo a passo completo está em [Primeira tarefa](docs/comecar/primeira-tarefa.md).

## Documentação

Toda a documentação está em [`docs/`](docs/README.md):

- **Começar:** [instalação](docs/comecar/instalacao.md), [primeira tarefa](docs/comecar/primeira-tarefa.md),
  [daemon e app](docs/comecar/daemon-e-app.md), [Windows](docs/comecar/windows.md).
- **Guias:** [app desktop](docs/guias/app/README.md), [CLI](docs/guias/cli.md),
  [presets e modelos](docs/guias/presets-e-modelos.md), [orquestração](docs/guias/orquestracao.md),
  [serviços](docs/guias/servicos.md), integrações com [GitHub](docs/guias/integracoes/github.md),
  [Azure DevOps](docs/guias/integracoes/azure-devops.md), [code-index](docs/guias/integracoes/code-index.md)
  e [webhook](docs/guias/integracoes/webhook.md).
- **Referência:** [CLI](docs/referencia/cli.md), [API REST](docs/referencia/api-rest.md),
  [WebSocket](docs/referencia/websocket.md), [ferramentas MCP](docs/referencia/mcp.md),
  [variáveis de ambiente](docs/referencia/ambiente.md),
  [configurações do app](docs/referencia/configuracoes-do-app.md), [atalhos](docs/referencia/atalhos.md),
  [autonomia](docs/referencia/autonomia.md).
- **Conceitos:** [arquitetura](docs/conceitos/arquitetura.md), [ciclo da tarefa](docs/conceitos/ciclo-da-tarefa.md),
  [worktrees](docs/conceitos/worktrees.md), [custos e limites](docs/conceitos/custos-e-limites.md),
  [armazenamento](docs/conceitos/armazenamento.md), [segurança](docs/conceitos/seguranca.md).

## Contribuir

Leia o [`AGENTS.md`](AGENTS.md) (mapa do código e convenções) e
[Contribuir](docs/contribuir/desenvolvimento.md): ambiente de desenvolvimento, [testes](docs/contribuir/testes.md),
[release](docs/contribuir/release.md), como [adicionar um agent](docs/contribuir/adicionar-agent.md) e as
[decisões de arquitetura](docs/contribuir/decisoes/README.md).

```sh
cargo test && cargo clippy --all-targets
cd app && pnpm test && pnpm typecheck
```

## Licença

[MIT](LICENSE). Para relatar uma vulnerabilidade, veja [SECURITY.md](SECURITY.md).
