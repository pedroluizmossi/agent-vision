# AGENTS.md

agent-vision é um orquestrador local de agents de IA. Ele delega tarefas para as CLIs **Claude
Code** (`claude`), **Codex** (`codex`), **Oh My Pi** (`omp`) e **Antigravity** (`agy`), guarda tudo em SQLite e mostra o
andamento ao vivo pela CLI `av`, pela API HTTP/WebSocket e pelo app desktop (Tauri + React).

A documentação de uso, da API e das variáveis de ambiente está em `docs/` (índice em `docs/README.md`);
os conceitos ficam em `docs/conceitos/` e as decisões de arquitetura em `docs/contribuir/decisoes/`.
**Cada módulo do Rust explica as próprias regras no `//!` do topo: leia antes de mexer.**

## Guias por camada

As regras específicas de cada parte do código ficam na própria pasta (leia antes de editar ali):

- [`crates/core/AGENTS.md`](crates/core/AGENTS.md): domínio (`model.rs`), `ts-rs`, `adapters/`, `Manager`, sessão viva, subsistemas do core, SQLite (`store.rs`) e testes com `av-fake-cli`.
- [`crates/daemon/AGENTS.md`](crates/daemon/AGENTS.md): rotas Axum, segurança (`guard` e `scopes.rs`), MCP, conexões, plugins/sandbox, terminais, serviços e variáveis `AV_*`.
- [`app/AGENTS.md`](app/AGENTS.md): React + Vite, TanStack Query/Router, janelas de ferramentas, ações/atalhos, conversa, `src-tauri`, UI SDK, i18n, preferências e testes de UI.
- `crates/cli`: `main.rs` (clap), `client.rs` (HTTP + WebSocket; token em `AV_TOKEN` ou arquivo `token`), `render.rs` e `render/` (funções puras), `watch.rs`, `args.rs`, `mode.rs`, `session_hook.rs` e `docs.rs`. IDs aceitam prefixo; comandos em `docs/referencia/cli.md`.

## Documentação

**Antes de criar, editar, mover, remover ou revisar documentação, leia o
[Guia de documentação](docs/contribuir/documentacao.md).** Isso também vale para mudanças de código
que exigem atualizar a documentação, conteúdo MDX e componentes da central em `app/src/docs/`.
O Markdown em `docs/` é a fonte compartilhada pelo repositório e pelo app. O cabeçalho YAML alimenta
o menu, a busca, a paleta e a ajuda contextual. Roteiros MDX ficam em `docs/interativos/` e componentes
reutilizáveis em `app/src/docs/`. Não duplique o catálogo em React. Em `app/`, confira o conteúdo com
`pnpm vitest run src/documentation.test.ts`.

## Mapa do repositório

```
crates/core             (av-core)             domínio, adapters das CLIs, Manager e SQLite
crates/daemon           (av-daemon)           axum: REST + WebSocket em 127.0.0.1:7317, terminais PTY, MCP, plugins
crates/cli              (av)                  CLI; `av daemon` sobe o daemon
crates/plugin-sdk       (av-plugin-sdk)       SDKs dos plugins (Rust, `ts/`, `python/`; um arquivo cada, copiado por `av plugin new`)
crates/official-plugins (av-official-plugins) GitHub, Azure DevOps, ai-memory, Code Index, webhook, benchmarks e Navegador, compilados com o daemon
crates/fake-cli         (av-fake-cli)         CLI falsa dos testes (só de teste)
app/                                          React + Vite (UI)
app/src-tauri                                 shell Tauri; o mesmo executável, sem a janela, é o daemon do app
site/                                         site do GitHub Pages; o build lê `docs/` e as artes do app
```

### Invariantes globais

- **O daemon é o dono dos processos.** Tarefas e terminais rodam nele. Fechar a CLI ou a UI não
  encerra os agents: ao fechar, o app pergunta se o daemon que ele abriu continua (ADR 0112).
- `cargo build` na raiz ignora o crate Tauri (`default-members`), que no Linux usa GTK4 + CEF (Tauri 3).
  Use `cargo build -p agent-vision-app` ou `pnpm tauri build`.
- **Plugins da loja**: o código do My TODO, do Excalidraw, do Explorador, do Git e do Pesquisar fica no
  [agent-vision-store](https://github.com/pedroluizmossi/agent-vision-store) (ADR 0100). Cada plugin de lá leva uma cópia do SDK de
  `crates/plugin-sdk`: mudou o SDK? Leve a cópia nova na próxima versão deles. `crates/daemon/src/plugins/distributed.json` tem os resumos dos pacotes
  que o app já distribuiu e não cresce.
- **Provedores** (ADR 0071): o core conhece **capacidades** (`work_items`, `pulls`, `repo_status`, `links`, `git_auth`,
  `account`, `code_insights`, `models`, `speech`, `review_checks`, `context_items`), nunca um site pelo nome. `crates/official-plugins` **não depende do core nem do daemon**.
  Tela, rota ou regra nova sai da capacidade ou do `[provides]` do manifesto, sem `if` por id. Mudou o `[provides]`?
  Rode `UPDATE_PROVIDERS=1 cargo test -p av-daemon provedores_do_app_em_dia`.
- **Plataformas** (ADR 0027): suporte nativo a Linux e Windows (sem macOS). O que difere fica atrás de três módulos do core:
  **processo só por `av_core::process`** (`spawn`/`spawn_agent`, ou `Tree::adopt` para PTY; exceções fora da árvore levam
  `process::no_window`), **caminhos só por `av_core::paths`** e **shell só por `av_core::shell`**. Código específico leva
  `#[cfg(unix)]`/`#[cfg(windows)]`; lacunas do Windows ficam marcadas `PENDENTE` e listadas em `docs/comecar/windows.md`.
  No Linux, mantenha o bubblewrap obrigatório para plugins; no Windows, aprovação explícita do conteúdo atual, sem sandbox.
- **Autonomia** (ADR 0050): dois níveis, `read_only` e `full` (padrão em tudo, inclusive revisões e bots). Não crie nível novo nem limite por tela.
- **Tipos gerados (`ts-rs`)**: mudou um tipo `#[derive(ts_rs::TS)]` em `av-core`? Rode `cargo bindings` e commite `app/src/bindings/core.ts`.

## Adicionar ou mudar um agent

Passa por todas as camadas (passo a passo em `docs/contribuir/adicionar-agent.md`):

1. `AgentKind` em `crates/core/src/model.rs` (`as_str`, `label`, `binary`) e a variável `AV_<NOME>_BIN`.
2. Um `Adapter` em `crates/core/src/adapters/`, listado em `adapters::of`, com testes sobre um stream real em `fixtures/`. Entregue as ferramentas de orquestração (`Turn.orchestration`) sem pedir aprovação, com o token só por `AV_MCP_TOKEN`.
3. `catalog.rs` (modelos) e `resume_args` em `crates/daemon/src/terminal.rs`.
4. `cargo bindings`, `AGENT_LABEL` e `AGENT_SHORT_LABEL` em `app/src/api.ts`, `AGENT_BRAND` em `app/src/lib/brands.ts` e `SESSION_FILTERS` em `sidebar/SessionItems.tsx`.
5. Leitura de sessões em `crates/core/src/sessions.rs`, se a CLI guardar histórico local.
6. `docs/referencia/autonomia.md`, `docs/referencia/paridade-entre-clis.md` (responda em `features.rs` e regere) e `docs/comecar/instalacao.md`.

## Configurações

Ao criar ou mudar uma funcionalidade, **crie a configuração junto** sempre que houver uma escolha útil para o usuário
(padrão, limite, comportamento opcional, detalhe visual), em vez de deixar fixo no código. Não crie configuração para
o que só tem uma resposta certa.

- **Preferência do app:** veja o passo a passo em [`app/AGENTS.md`](app/AGENTS.md#preferências-do-app).
- **Variável `AV_*` do daemon:** veja o passo a passo em [`crates/daemon/AGENTS.md`](crates/daemon/AGENTS.md#variáveis-de-ambiente-av_).

## Testes e verificação

```sh
cargo test                     # core (adapters + manager com CLI falsa) e daemon
cargo clippy --all-targets
cd app && pnpm test            # vitest + jsdom
cd app && pnpm typecheck       # tsc -b (pnpm build também roda)
```

- O CI (`.github/workflows/ci.yml`) roda isso em todo push na `master`, em todo PR e na fila de merge
  (`merge_group`), com `-D warnings`. Um warning novo do Rust quebra o CI. O CodeQL (`codeql.yml`) analisa Rust só na `master` e toda semana.
- Release e versão: `docs/contribuir/release.md`. Quando a versão já estiver definida, inclua `python3 scripts/release-version.py X.Y.Z` no último PR da funcionalidade.
- Testes de sandbox pulam sem sandbox, menos com `AV_REQUIRE_SANDBOX=1` (o CI).
- Ao mudar comportamento visível, atualize ou crie o teste correspondente e rode **só os testes relacionados à mudança**:
  `pnpm typecheck` + `pnpm vitest run src/<arquivo>.agent.test.tsx` no frontend, ou `cargo test -p <crate> <filtro>` no Rust.
  Não rode a suíte inteira (`pnpm test`, `cargo test`) a menos que o usuário peça; o CI roda tudo.

## Pull requests

- Ao abrir ou atualizar um PR, leia [o modelo do repositório](.github/pull_request_template.md)
  e confira o diff completo contra a branch de destino. Preencha a descrição em **português**, inclusive
  ao usar a CLI ou a API. Com `gh pr create`, passe o texto preenchido por `--body-file`.
- Use os [exemplos preenchidos](docs/contribuir/pull-requests.md) para ajustar o detalhe ao impacto.
  Informe no resumo qualquer ação exigida na atualização. Para correções, registre como reproduzir o
  erro e qual teste o detecta. Para mudanças maiores, explique a decisão, o risco e onde revisar.
- Preencha a validação com comandos e resultados observados. Identifique simulações e lacunas.
  Marque apenas verificações realizadas. Não copie resultados dos exemplos nem antecipe o CI.
- Remova comentários de orientação e seções vazias. Ao editar um PR existente, preserve as
  contribuições de outras pessoas, os vínculos com issues e as informações que continuam válidas.

## Convenções

- Comentários, nomes de testes, documentação e mensagens de commit em **português**. Commits no
  formato Conventional Commits (`feat:`, `fix(app):`, `docs:`...).
- Agents de IA devem assinar os commits que criarem ou editarem como co-autores, adicionando o
  trailer `Co-Authored-By: <Nome> <email>` no fim da mensagem, usando o endereço `noreply` oficial
  do agent/bot no GitHub (ex.:
  `Co-Authored-By: Antigravity <334007313+antigravity-for-github[bot]@users.noreply.github.com>`,
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`).
- Rust edition 2024, workspace com dependências compartilhadas em `Cargo.toml`.
- O frontend usa o alias `@/` para `app/src`.
- Mantenha `docs/` em dia quando mudar comandos, rotas, variáveis de ambiente ou comportamento
  visível ao usuário: atualize a página do assunto no mesmo commit (cada fato mora numa página só; as
  outras linkam). Rota nova entra em `docs/referencia/api-rest.md` com o caminho exato do `.route(...)`
  (conferido por `cargo test -p av-daemon --test docs`). Para regerar referências conferidas por teste,
  use `UPDATE_REFERENCE_DOCS=1` com:
  - `cargo test -p av referencia_da_cli_em_dia` (`docs/referencia/cli.md`)
  - `cargo test -p av-core referencia_mcp_em_dia` (`docs/referencia/mcp.md`)
  - `cargo test -p av-core matriz_em_dia` (`docs/referencia/paridade-entre-clis.md`)
  - `cargo test -p av-core suporte_em_dia` (`docs/referencia/suporte-por-linguagem.md`)
  - `pnpm vitest run src/docs-atalhos.test.ts` em `app/` (`docs/referencia/atalhos.md`)
  Commite o resultado. O `README.md` fica curto (o que é, começo rápido e links).
