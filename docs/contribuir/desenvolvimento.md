# Desenvolvimento

Como montar o ambiente, rodar o daemon e o app em modo de desenvolvimento, onde fica cada parte do
código e as convenções do projeto. Os testes estão em [Testes](testes.md) e a publicação de versões
em [Release](release.md).

## Montar o ambiente

Você precisa de:

- Rust stable (edition 2024) com `clippy`;
- Node 24 e pnpm 11 (as versões do CI);
- para o app desktop no Linux, `gtk4` (>= 4.14) e `libx11-dev` para o Tauri 3 + CEF (ver
  [Instalação](../comecar/instalacao.md)); no Windows, o Rust com o alvo MSVC, Visual Studio Build
  Tools com o C++, CMake e Ninja (o que muda no Windows está em [Windows](../comecar/windows.md));
- pelo menos uma das CLIs `claude`, `codex` ou `omp` para rodar tarefas de verdade. Os testes não
  precisam delas: usam uma CLI falsa, um script sh (no Windows, rodado pelo `sh` do Git: instale o Git);
- o repositório é LF em todas as plataformas (`.gitattributes`); num clone do Windows feito antes disso,
  rode `git checkout-index --force --all` com a árvore limpa para os arquivos virarem LF.
- no Linux, o bubblewrap (`bwrap`) para os testes do [sandbox dos plugins](../conceitos/seguranca.md#sandbox-dos-plugins):
  `sudo pacman -S bubblewrap` (Arch/Manjaro), `sudo apt install bubblewrap` (Debian/Ubuntu) ou
  `sudo dnf install bubblewrap` (Fedora). No Ubuntu 24.04+, o AppArmor bloqueia user namespaces sem
  privilégio; libere com `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0`.

```sh
git clone https://github.com/pedroluizmossi/agent-vision.git
cd agent-vision
cargo build                 # av-core, av-daemon e av
cd app && pnpm install
```

`cargo build` na raiz ignora o crate Tauri (`default-members` do `Cargo.toml`), que no Linux usa
GTK4 + CEF. Para o app, use `cargo build -p agent-vision-app` (ou com `--features tauri/custom-protocol`
para embutir `app/dist`) ou `pnpm tauri build`.

Sem o sandbox, os testes dele e os do hospedeiro de plugins (que rodam o plugin de exemplo,
`crates/daemon/examples/plugin_exemplo.rs`, compilado pelo próprio `cargo test`) pulam com um aviso no
stderr. Para conferir que eles rodaram de verdade, como o CI faz:

```sh
AV_REQUIRE_SANDBOX=1 cargo test -p av-daemon sandbox
AV_REQUIRE_SANDBOX=1 cargo test -p av-daemon plugins
```

## Rodar em desenvolvimento

Daemon e UI separados (a UI recarrega sozinha, o daemon sobrevive a ela):

```sh
cargo run -p av -- daemon             # daemon em 127.0.0.1:7317
cd app && pnpm dev                    # UI em http://localhost:1420
```

Um `pnpm dev` que fala com o seu daemon de uso divide com ele também as preferências: trocar o tema ali troca no app
instalado. Isso vale para qualquer pasta ou porta. Para testar a interface sem mexer nas suas, use a
[instância isolada](#instância-isolada-usar-o-agent-vision-para-desenvolver-nele).

Para o daemon recompilar sozinho ao editar, use o `watchexec` com `--debounce`: sem ele, cada arquivo salvo
dispara um build. **Cada reinício interrompe as tarefas e os terminais abertos**; pause-o enquanto houver algo
rodando.

```sh
watchexec -r --debounce 5sec -e rs,toml -w crates -- cargo run -p av -- daemon
```

O app desktop inteiro, com o Vite em modo dev (`beforeDevCommand` do `tauri.conf.json`):

```sh
cd app && pnpm tauri dev
```

O app usa um daemon que já esteja rodando. Sem um, o `pnpm tauri` o roda
[dentro do app](../comecar/daemon-e-app.md#daemon-embutido-no-app) (`AV_EMBEDDED_DAEMON=1`), e ele termina junto: num
processo próprio, continuaria com o código antigo depois de recompilar. Para não perder as tarefas ao
recompilar o app, deixe um `av daemon` rodando à parte. Para testar o processo próprio, como no app instalado, use
`AV_EMBEDDED_DAEMON=0 pnpm tauri dev`.

### Instância isolada (usar o agent-vision para desenvolver nele)

O daemon que recompila ao editar não serve para trabalhar: cada reinício derruba as tarefas, inclusive a
que está editando o código. Mantenha duas instâncias:

- **A de uso**, em `127.0.0.1:7317`, com o seu banco: o `av` instalado (`cargo install --path crates/cli`,
  de um commit que você confia) ou o app de um Release. Ela não recompila sozinha; atualize quando quiser.
  É com ela que as CLIs ligadas (`av mcp`) e as tarefas falam.
- **A de desenvolvimento**, que sobe com um comando e tem banco, token, worktrees, plugins, skills, porta
  e origem próprios. O daemon dela recompila ao editar (`watchexec`) e a UI roda só no navegador:

```sh
scripts/dev-instance.sh               # daemon em 127.0.0.1:7400, UI em http://localhost:1421
```

`AV_DEV_ADDR`, `AV_DEV_UI_PORT` e `AV_DEV_DATA` (padrão `~/.local/share/agent-vision-dev`) mudam o endereço,
a porta da UI e a pasta dos dados. `Ctrl+C` encerra os dois. O app desktop não serve para esta instância: a
CSP dele só libera `127.0.0.1:7317`.

As duas instâncias leem as mesmas sessões locais das CLIs (`~/.claude`, `~/.codex`, `~/.omp`) e usam o mesmo
login: tarefa delegada na de desenvolvimento gasta do plano como qualquer outra. Para falar com ela pela
CLI, `AV_ADDR=127.0.0.1:7400 AV_DB=~/.local/share/agent-vision-dev/agent-vision.db av ps`.

À mão, as mesmas peças: `AV_DB` e `AV_ADDR` no daemon, `VITE_AV_ADDR` (e o mesmo `AV_DB`, de onde o Vite lê
o token) na UI, e `AV_ALLOWED_ORIGINS` se a UI não estiver na porta 1420. Ver
[Ambiente](../referencia/ambiente.md).

## Onde fica cada coisa

```
crates/core    (av-core)    domínio, adapters das CLIs, Manager e SQLite
crates/daemon  (av-daemon)  axum: REST + WebSocket em 127.0.0.1:7317, terminais PTY
crates/cli     (av)         CLI; `av daemon` sobe o daemon
crates/official-plugins (av-official-plugins) GitHub e Azure DevOps como plugins compilados com o daemon
app/                        React + Vite (UI)
app/src-tauri               shell Tauri; o mesmo executável roda o daemon
```

O daemon é o dono dos processos: tarefas, terminais e serviços rodam nele. A explicação de cada
camada está em [Arquitetura](../conceitos/arquitetura.md). O mapa detalhado, arquivo por arquivo,
fica no `AGENTS.md` na raiz do repositório. Cada módulo do core explica as próprias regras no `//!` do
topo; leia antes de mexer.

Guias para mudanças comuns:

- [Adicionar um agent](adicionar-agent.md)
- [Adicionar um perfil de serviço](adicionar-perfil-de-servico.md)
- [Decisões de arquitetura](decisoes/README.md)

## Convenções

### Idioma e commits

- Comentários, nomes de testes, documentação e mensagens de commit em **português**.
- Commits no formato Conventional Commits: `feat:`, `fix(app):`, `docs:`, `test(app):`...
- Mantenha o `README.md` e esta documentação em dia quando mudar comandos, rotas, variáveis de
  ambiente ou comportamento visível ao usuário.

### Rust

- Edition 2024, workspace com as dependências compartilhadas no `Cargo.toml` da raiz.
- Um warning novo quebra o CI (`RUSTFLAGS=-D warnings`).
- Git só com `git2` (libgit2 vendorizada), nunca o binário `git` (ver
  [Segurança](../conceitos/seguranca.md#conteúdo-não-confiável)).
- Rota nova vai no arquivo do assunto em `crates/daemon/src/routes/` (cada um com
  `pub(crate) fn routes()`); as camadas de segurança são aplicadas depois dos `merge`, então valem para
  todas. Documente a rota em [API REST](../referencia/api-rest.md).
- Mudou um tipo que a API devolve? Regere os tipos do TypeScript (ver
  [Testes](testes.md#tipos-do-typescript-gerados)).

### Frontend

- Alias `@/` para `app/src`.
- **i18n**: i18next, textos em `app/src/locales/{foundation,home,projects,task}.ts`, cada arquivo com
  `en` e `pt`. Toda chave nova vai nos dois idiomas; plurais em pt precisam de `_one`, `_many` e
  `_other`. Nada de texto visível fixo em componente. Datas, números e moeda passam por
  `app/src/lib/format.ts`.
- **ui-sdk**: antes de usar, siga a skill `ui-sdk` (`.claude/skills/ui-sdk`, com cópia em `.agents/skills/ui-sdk`) e leia
  `app/node_modules/@ui-sdk/react/docs/llms.txt`.
- **Tokens de tema**: cores pelos tokens (`text-muted-fg`, `border-line`, `bg-muted`, `text-failed`,
  `primary`...), nunca cores fixas, porque tema e cor de destaque são configuráveis. Cantos com as
  classes `rounded-*` (seguem `--ui-radius`); `rounded-pill` para pílulas e pontos, nunca
  `rounded-full`. Cores de marca dos agents por `data-brand` (`app/src/lib/brands.ts`).
- Ícones de `lucide-react`, com `aria-hidden` e rótulo acessível no controle.
- O WebSocket do daemon só atualiza o cache do TanStack Query; não crie estado paralelo.
- Atalho de teclado novo é uma ação em `lib/actions.ts`/`lib/app-actions.ts`, nunca um listener de
  `keydown` global.
- `localStorage` só para preferências de UI (chaves `av.*`); tarefas, projetos e histórico vêm da API.

### Ações do app

Toda operação que o usuário pode pedir é declarada **uma vez** como ação, num catálogo único
(`app/src/lib/actions.ts`). Botões, menus de contexto, a paleta, os atalhos, os plugins e os agents
resolvem por ele se a ação vale para o alvo, o que confirmar e quem executa.

- **Onde declarar.** Ações globais (navegação, janelas, diálogos) ficam em `lib/app-actions.ts`. As
  de um domínio ficam num arquivo próprio em `lib/actions/` (`tasks.ts`, `sessions.ts`, `projects.ts`,
  `schedules.ts`, `bots.ts`, `planned.ts`, `work-items.ts`, `links.ts`, `connections.ts`, `skills.ts`,
  `plugins.ts`, `api-tokens.ts`, `services.ts`, `presets.ts`, `cli-links.ts`, `jobs.ts`), importado
  por `app-actions.ts`. Para um recurso simples (`{ kind, [campo]: objeto }`), `lib/actions/resource.ts` dá o
  leitor do alvo (`targetReader`) e a fábrica das definições (`resourceAction`, com `rule` para sumir pelo
  estado do recurso). Os ids `plugin.*` são dos itens que os plugins contribuem: os de plugin instalado começam
  por `plugins.`. A definição traz
  `id`, `title`, `icon`, `menu` (tipo do alvo, grupo e ordem no menu de contexto), `visible` (some),
  `enabled` (desliga), `confirm` (texto de `data-agent-confirm`: a chave, ou `[chave, valores]` para
  interpolar), `destructive` e, se o nome depende do alvo, `titleFor`. O `title` é uma chave sem
  interpolação; a tela que quer o nome do alvo no rótulo passa o texto como conteúdo do botão ou do item.
- **Alvos só de dado.** O alvo (`lib/action-target.ts`) diz *sobre o que* é a ação, como
  `{ kind: "task", task }`; nunca leva a função que executa. Assim a mesma regra vale para o botão,
  para o menu e para quem pergunta ao catálogo quais ações cabem num alvo (`resolveTargetMenu(alvo)`).
  Quando a regra precisa de contexto que só quem chama tem, ele vai como dado no alvo: o item planejado
  leva o índice do planejamento (`{ kind: "planned", item, index }`). Alvos com regras diferentes ficam
  separados, mesmo parecidos: o item planejado (`planned`) e o work item de fora (`work-item`).
- **Um host por domínio.** Quem executa é um componente montado uma vez no `AppShell`
  (`router.tsx`), dentro das preferências: `TaskActionHost`, `SessionActionHost`, `ProjectActionHost`,
  `ScheduleActionHost`, `BotActionHost`, `PlannedWorkActionHost`, `WorkItemActionHost`, `LinkActionHost`,
  `ConnectionActionHost`, `SkillActionHost`, `PluginAdminActionHost`, `ApiTokenActionHost`, `ServiceActionHost`,
  `PresetActionHost`, `CliLinkActionHost`, `JobActionHost` e, para as contribuições dos
  plugins, o `PluginActionHost`. Ele usa os hooks de mutação, registra `useActionHandler(id, run, enabled, visible)`
  (ou `useTargetHandler(id, leitor, run, enabled)`, de `lib/action-host.ts`) para cada ação, lê o alvo e é dono
  dos diálogos (cancelar, apagar, renomear, editar, responder...). Enquanto uma mutação roda, o host desliga a
  ação daquele alvo e chama `invalidateActions()` para botões e menus abertos relerem (`useBusyKeys` faz as
  duas coisas). A definição e o host podem restringir; nenhum libera o que o outro barrou.
- **A recusa continua no recurso.** Quando a tela mostrava o erro do daemon ao lado do recurso (o cartão do
  plugin, o bloco das CLIs), o hook de mutação ganha uma `mutationKey` e a tela
  lê a última mutação daquele alvo do cache do Query (`lib/mutation-state.ts`: `useLastError`,
  `useLastMutation`, `usePendingVariables`). O host roda e não precisa devolver nada à tela; o resto vai em toast.
- **O que depende da tela aberta.** O host do shell dá o comportamento de qualquer lugar, e a tela que sabe
  fazer melhor registra o próprio `useActionHandler` para a mesma ação enquanto está montada (o último a
  montar tem a vez): `planned.open` leva ao Plano do projeto, mas com o quadro aberto o `Board` abre o
  detalhe ali, na visão atual. Com duas telas iguais abertas (a tela dividida), o último parâmetro, `mine`, diz qual
  delas está com o foco e tem a vez. Uma tela que fica montada fechada registra só enquanto está à vista (`id` nulo
  no resto do tempo): o editor de presets assume as ações de preset para escolher o próximo ou abrir a cópia.
- **Na tela.** Use `ActionButton` (botão; aceita `children`, `label`, `hint`, `pressed`, `variant`,
  `noIcon`), `ActionMenuItem` (item de um menu da tela, como o "Mais") e `ActionMenu`/`MenuItems` (o menu
  de contexto do alvo, que junta as ações com `menu` daquele tipo e as dos plugins). Para disparar por
  código, `runAction(id, alvo, superfície)`, que devolve `false` quando a ação não vale: quem arrasta um
  cartão usa isso para cair no detalhe. O host recebe a superfície (`button`, `menu`, `palette`,
  `shortcut`) e pode, por exemplo, perguntar antes só quando a ação não veio de um botão ao lado do alvo.
- **Diálogos.** Um diálogo aberto por ação global trata com `useDialogAction(id, abrir)`; `input` monta o
  preenchimento a partir do contexto (o bot da rota, por exemplo).
- **`forTarget`.** Quando o alvo explícito já carrega quem executa (a linha de um serviço manda o serviço
  e o `perform` da janela), a definição devolve o executor por ele, sem depender de algo montado.
- **Registro tipado (`lib/context-menus/registry.ts`).** Publica ações `context.<tipo>.<id>` para os alvos
  que ainda levam callbacks: arquivo (ver, diff, perguntar, referenciar, fechar na área de arquivos
  aberta), trecho de código e mensagem da conversa (copiar, citar no rascunho, conversar, delegar com o
  texto) e aba do painel (maximizar, fechar). É a exceção para o que depende só da tela aberta (a aba, o
  rascunho, os arquivos daquela tarefa); operação de domínio nova vai para uma ação nomeada com alvo só de
  dado.
- **`defineControl`** (`lib/control-actions.ts`) fica só onde um botão e um item de menu precisam da mesma
  regra presa ao estado da tela: reabrir ou fechar o terminal
  (`terminal.reopen`, `terminal.close`). Não acrescente outro: operação nova vira ação nomeada.
- **Quando não é ação.** Estado local da tela (expandir, ordenar, filtros, trocar de aba ou de passo, zoom,
  editar um campo, reler uma lista, cancelar, voltar ou confirmar dentro de um diálogo) e fluxos presos à tela
  (trazer um item para o planejamento, o vínculo externo no detalhe, a origem da tarefa, criar ou importar
  pelo formulário da tela, a contagem e o apagar da limpeza, o prompt que a visão do código monta para o Delegar)
  são handlers comuns (`onClick`), sem passar pelo catálogo.
- O `PluginActionHost` registra as contribuições autorizadas de paleta, tela e menu. O rótulo do plugin é
  texto puro, a chamada leva apenas o contexto da superfície aprovada e o daemon continua validando as
  permissões.

### Configurações junto com a funcionalidade

Ao criar ou mudar uma funcionalidade, veja se ela tem uma escolha que o usuário pode querer diferente:
um padrão, um limite, um comportamento opcional, um detalhe visual. Sempre que for útil, crie a
configuração junto, em vez de deixar o valor fixo no código. Não crie configuração para o que só tem
uma resposta certa.

- **Preferência do app** (aparência, padrões de delegação, o que a barra lateral mostra): campo em
  `UserSettings` e `DEFAULT_SETTINGS` (`app/src/lib/user-settings.ts`, com validação na leitura),
  uma entrada em `SETTINGS` (`app/src/lib/settings-registry.ts`), textos em `en` e `pt` e teste em
  `app/src/settings*.agent.test.tsx` (um arquivo por assunto). Se nenhuma seção servir, crie uma. Documente em
  [Configurações do app](../referencia/configuracoes-do-app.md).
- **Comportamento do daemon** (caminhos, limites, binários): variável `AV_*` lida na subida, com um
  padrão que funcione sem configurar nada, documentada em [Ambiente](../referencia/ambiente.md).
  Mostre o valor em uso na aba **Sistema**: campo em `SystemInfo` de `GET /api/system`
  (`crates/daemon/src/routes/system.rs`) e o nome da variável em `PANEL_ENV` ao lado, em `SystemInfo`
  (`app/src/api.ts`; o teste `system_info_e_health_batem_com_os_tipos_do_app` compara os dois), uma linha em
  `SYSTEM_FIELDS` (`app/src/lib/system-fields.ts`: grupo, variável, ajuda e busca) e o valor no grupo dela
  (`components/settings/system/`). Ver [Sistema](../referencia/configuracoes-do-app.md#sistema).
