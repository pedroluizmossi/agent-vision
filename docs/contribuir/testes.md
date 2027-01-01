# Testes

Como rodar os testes do Rust e do app, como os testes de UI são escritos e o que o CI confere em todo
push e PR.

## Comandos

```sh
cargo test                     # core (adapters + manager com CLI falsa) e daemon
cargo clippy --all-targets
cd app && pnpm test            # vitest + jsdom
cd app && pnpm typecheck       # tsc -b
cd app && pnpm build           # typecheck + build do frontend
```

No dia a dia, rode só os testes ligados à mudança e deixe a suíte inteira para o CI:

```sh
cargo test -p av-core adapters               # um crate, filtrando pelo nome
cd app && pnpm typecheck && pnpm vitest run src/board.agent.test.tsx
```

No frontend, rode os testes que usam o componente ou a lib alterada. Ao mudar comportamento
visível, atualize ou crie o teste correspondente.

## Rust

- **Adapters** (`crates/core/src/adapters/`): testes com linhas JSONL reais de cada CLI no fim do
  arquivo. Um formato novo de CLI entra ali como teste de parsing.
- **Manager** (`crates/core/tests/manager.rs`): integração com uma CLI falsa via
  `Manager::with_binaries` e `Store::in_memory()`. Cobre envio, fila, delegação e o resto das regras
  de tarefa sem chamar nenhuma CLI de verdade. A CLI falsa é um script sh gravado por
  `av_fake_cli::sh` (crate `crates/fake-cli`, só de teste): no Unix, `#!/bin/sh`; no Windows, um
  lançador `.exe` ao lado do script, que o roda pelo `sh` do Git. **No Windows os testes precisam do Git
  instalado** (ou de `FAKE_CLI_SH` apontando para um `sh.exe`).
- **Daemon** (`crates/daemon/src/tests/`, por assunto, e módulos): rotas chamadas direto no `Router` (`tower`),
  inclusive as checagens de `Host` e `Origin`. Os testes de serviços sobem servidores HTTP locais de
  mentira (`/health`, `/redir`) e os dos plugins oficiais, um servidor falso do code-index.
- `AV_REAL_PROJECT=/caminho cargo test -p av-core` liga um teste que confere a detecção de serviços
  Java num projeto real, só lendo.

## App

- Vitest com jsdom. `app/src/test/setup.ts` cobre lacunas do jsdom que o ui-sdk usa; se um componente
  novo quebrar no jsdom, complete ali.
- Regras puras ficam em `app/src/lib/*.ts` com testes próprios (`*.test.ts`), como
  `lib/delegate-form.ts`, `lib/keymap.ts` e `lib/log-format.ts`.

### Testes de UI

- Ficam em `app/src/*.agent.test.tsx` e rodam em **pt-BR** (`av.settings`): use os textos em português
  nas consultas.
- Usam `createAgent` do ui-sdk (`agent.act`) e Testing Library, com `api.*` mockado via `vi.spyOn`.
- Popovers como `Menu` funcionam melhor com `fireEvent` + `findByRole("menuitem")`.
- Uma preferência nova do app ganha teste num dos `app/src/settings*.agent.test.tsx`, que são um arquivo por assunto
  (geral, `-appearance`, `-tabs` e `-system`) para rodarem em paralelo. Os ajudantes comuns (`openSettings`, `option`,
  `check`...) ficam em `app/src/test/settings-app.tsx`.
- Um arquivo de teste de tela que passa de uns 15 s vira o piso da fatia do CI em que cair: divida por assunto.

### Fixtures

`app/src/test/fixtures.ts` tem os valores padrão dos campos que o daemon sempre envia
(`taskDefaults`, `usageRowDefaults`, `sessionDefaults`...). Uma fixture nova espalha o objeto e define
só o que importa para o caso:

```ts
const task = { ...taskDefaults, id: "t1", status: "running" };
```

Um campo novo obrigatório num tipo gerado entra ali.

## Tipos do TypeScript gerados

Os tipos que a API devolve saem dos tipos Rust do core pelo ts-rs: levam `#[derive(ts_rs::TS)]` e
`#[ts(export, export_to = "core.ts")]`, e o resultado fica em `app/src/bindings/core.ts`.
`app/src/api.ts` e `lib/sessions.ts` reexportam de lá. Não edite o arquivo gerado.

Mudou um desses tipos? Rode e commite o arquivo gerado:

```sh
cargo bindings
```

O comando regera o arquivo inteiro, de uma vez e só se o conteúdo mudou. O `cargo test`, com ou sem
filtro, nunca grava ali: os testes `export_bindings_*` do ts-rs escrevem em `target/ts-rs`, e o teste
`core_ts_em_dia` compara o commitado com uma exportação completa (`crates/core/src/core_ts.rs`).
Duas rodadas simultâneas na mesma pasta dividem o rascunho `target/ts-rs` e podem fazer um
`export_bindings_*` falhar; o `core.ts` não é afetado, e basta rodar de novo.

Regras do ts-rs no projeto:

- Um tipo novo que vai para o app ganha os dois atributos, e os tipos que ele usa também.
- `skip_serializing_if` só vira `?:` com `default` junto; sem `default`, use `#[ts(optional)]`.
- `serde_json::Value` leva `#[ts(type = "unknown")]`; nome diferente no TS usa `#[ts(rename = "...")]`.
- Só o core gera (a exportação completa sai do binário de testes do `av-core`). Os tipos do
  daemon e os de query string (`TaskFilter`, `SystemInfo`, `TerminalInfo`...) seguem escritos à mão
  no `api.ts`.

## O que o CI confere

`.github/workflows/ci.yml` roda em todo push na `master`, em todo PR e sob demanda. Um push novo na
mesma branch cancela a execução anterior.

Um PR que só muda `docs/`, os `.md` da raiz ou o modelo de PR pula os jobs do Windows e do Tauri. Os testes que
conferem a documentação rodam sempre, no Rust do Linux e no app. Na `master` nada é pulado.

| Job | O que faz |
| --- | --------- |
| **O que mudou** | Decide se o PR é só de documentação. Se falhar, o CI roda completo. |
| **Rust (core, daemon, cli)** | `cargo clippy --locked --all-targets` e `cargo test --locked` com `RUSTFLAGS=-D warnings` (um warning novo quebra). O teste `core_ts_em_dia` falha se alguém alterou um tipo Rust sem commitar o `core.ts` regerado; depois, um passo confere que os testes não mexeram em `app/src/bindings`. |
| **Compilar frontend** | Confere os plugins em TypeScript (My TODO e Excalidraw) e a cópia do SDK, e roda `pnpm build` (`tsc -b` + `vite build`) com Node 24 e pnpm 11. Guarda o `dist` para os dois jobs Tauri. |
| **Testes do app (1/3 a 3/3)** | Roda `pnpm test --shard=N/3`: os testes de tela em três fatias paralelas, que começam junto com o build. Uma fatia que falha não cancela as outras. |
| **App (typecheck, testes, build)** | O check obrigatório do app: não roda nada, só exige o sucesso do frontend e das três fatias. |
| **Rust no Windows** (quatro partes) | No `windows-latest`, com a CLI falsa pelo `sh` do Git e sem `AV_REQUIRE_SANDBOX` (o sandbox só existe no Linux). As partes rodam em paralelo: clippy com o teste de ponta a ponta, testes unitários, e os arquivos de `tests/` divididos pela primeira letra do nome (a-l e o resto). Um arquivo novo entra sozinho em uma delas. |
| **Rust (core, daemon, cli, Windows)** | Não roda nada, só exige o sucesso das quatro partes. O `release.yml` espera este check pelo nome: não o renomeie. |
| **Tauri (shell do app)** | Instala `libgtk-4-dev` e `libx11-dev` e roda `cargo clippy --locked -p agent-vision-app --all-targets` e `cargo test --locked -p agent-vision-app` com o `dist` do frontend (o `generate_context!` embute o frontend). |
| **Tauri (shell do app, Windows)** | `cargo clippy` e `cargo test` do `agent-vision-app` no Windows, que compila o daemon junto e o abre sem a janela (`tests/daemon.rs`). |
| **Instalador do Windows** | `scripts/windows-installer-e2e.py`: empacota um app de mentira com a tela do nosso instalador e clica nela para instalar, atualizar, voltar de versão e desinstalar ([ADR 0122](decisoes/0122-instalador-do-windows-em-uma-tela.md)). |

### Labels do PR

`.github/workflows/pr-labels.yml` põe as labels de tamanho, de área e de tipo em cada PR e as refaz a cada push. Não é preciso
pôr nenhuma à mão, e uma troca manual dessas labels é desfeita. As outras labels ficam como estão.

| Label | Como é calculada |
| --- | --- |
| `size: S`, `M`, `L` ou `XL` | Linhas adicionadas mais removidas: até 100, até 500, até 1500 e acima disso. |
| `area: ...` | A área com mais linhas e as que somam 10% ou mais: `app`, `desktop`, `core`, `daemon`, `cli`, `plugins`, `site`, `docs` e `infra` (o resto). |
| `type: ...` | O começo do título: `feat` vira `feature`, `fix` vira `fix`, `perf` vira `performance` e `docs` vira `docs`. `chore`, `refactor`, `ci`, `test`, `build`, `style` e `revert` viram `maintenance`. |
| `breaking change` | Um `!` antes dos dois-pontos do título, como em `feat(plugins)!: ...`. |

Um título fora desse padrão reprova o check. Basta corrigir o título: o check roda de novo sozinho. O tipo também decide onde o
PR aparece nas [notas da versão](release.md#notas-da-versão).

Lockfiles, tipos gerados, imagens e fixtures só contam quando o PR não muda mais nada. As faixas e as pastas de cada área
ficam no topo de `scripts/pr_labels.py`.

Em PR de fork o GitHub só dá permissão de leitura ao workflow. O check falha até um mantenedor pôr as labels com
`GH_REPO=pedroluizmossi/agent-vision python3 scripts/pr_labels.py <número>`. Depois disso ele só confere se elas existem;
para refazer a conta após um push grande, rode o comando de novo.

### Análise de segurança (CodeQL)

`.github/workflows/codeql.yml` procura falhas de segurança e mostra os alertas na aba **Security** do GitHub.
Não é um check obrigatório para o merge.

| Linguagem | Quando roda |
| --- | --- |
| JavaScript/TypeScript, Python e GitHub Actions | Em todo PR, em todo push na `master` e toda semana |
| Rust | Em todo push na `master` e toda semana. Leva uns 17 minutos, por isso fica fora dos PRs |

Um alerta novo de Rust só aparece depois do merge. Para conferir antes, rode a análise no seu branch:
`gh workflow run codeql.yml --ref <branch>`.

Não ligue a configuração padrão do code scanning no GitHub: ela conflita com este workflow.

## Carga sintética do SQLite

Rode `cargo run --release -p av-core --example carga -- medio` na raiz.
Os cenários `pequeno`, `medio`, `grande` e `estresse` criam 100, 5 mil, 25 mil
e 100 mil tarefas com 50 eventos cada, respectivamente. O último pode ocupar
vários GiB. O banco temporário é removido ao sair normalmente. As tarefas
ativas simulam registros no banco, sem iniciar CLIs ou medir concorrência.

Compare o mesmo perfil de compilação, cenário e máquina. Depois de uma leitura
de aquecimento, o exemplo mostra a mediana e o percentil 95 de 40 amostras
por consulta, incluindo a desserialização. A geração dos dados é medida à parte.
