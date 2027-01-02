# `app/` (frontend React + shell Tauri)

Interface web/desktop em React + Vite + TanStack Query/Router + `@ui-sdk/react` e shell Tauri (`app/src-tauri`).

## Arquitetura do frontend

- `src/api.ts`: cliente HTTP com o token mestre (no desktop, pelo comando `daemon_token`, buscado por
  `api.ready()`; no navegador, pelo proxy `/api` do Vite). Todo `new WebSocket` do daemon passa
  `api.wsProtocols()`. Reexporta os tipos gerados de `src/bindings/core.ts` (**não edite esse arquivo**).
- Abertura do desktop: `public/boot.js` espera o daemon atender (`daemon_embedded`), abre o WebSocket e adianta os primeiros pedidos, `lib/early.ts` os entrega ao `api.ts` e ao
  `realtime.ts`, e `lib/opening.ts` decide quando a página aparece. **O WebSocket abre antes dos pedidos**: é o que dispensa reler tudo ao conectar.
  Mudou o endereço de uma consulta da casca? Mude em `boot.js` (`early.agent.test.tsx` confere). Diálogo que vive no shell e mostra Markdown ou
  código carrega sob demanda (`LazyMarkdown.tsx`).
- `src/lib/daemon.ts`: hooks TanStack Query. **O WebSocket do daemon só atualiza o cache do Query; não crie
  estado paralelo.**
- `src/router.tsx` + `router-search.ts`: TanStack Router com hash history. Telas secundárias entram por
  `lazyScreen`. Em `vite.config.ts` (`codeSplitting.groups`) não ponha o que só carrega sob demanda (Monaco,
  xterm, linguagens do Shiki), senão vira carga da abertura.
- `src/components/`: uma tela, diálogo ou peça por arquivo, com o nome do componente; ache pelo nome
  (`rg -l NomeDoComponente app/src`). Regras puras ficam em `src/lib/` com testes ao lado.
  `ProjectSidebar.tsx` e `Transcript.tsx` só montam a tela: as partes ficam em `sidebar/` e
  `transcript/`; o Ao vivo inteiro fica em `live-wall/`, e peça nova vai no arquivo do assunto ali.
- Avisos (`lib/notify.ts`): um aviso novo é uma `NoticeRule` (a opção que o liga) e o conteúdo, e sai por `sendNotice`
  (`lib/notice-delivery.ts`), que cuida do Não perturbe, do canal, do foco e do som. Ponha-o na lista de `notify-rules.test.ts`.
- Janelas de ferramentas (`lib/tool-windows.ts`, `components/workbench/`): **a tela atual (`<Outlet />`)
  nunca muda de lugar na árvore**; janelas entram e saem como painéis irmãos e a tela cheia esconde o `main`
  sem desmontá-lo. Janela nova: spec em `TOOL_WINDOWS`, ícone e ação em `TOOL_WINDOW_UI`, ação de alternar em
  `lib/app-actions.ts` e conteúdo no `router.tsx`.
- Ações e atalhos (`lib/actions.ts`, `lib/app-actions.ts`, `lib/actions/`, `lib/keymap.ts`): **não crie listener
  de `keydown` global**; defina uma ação (aparece na paleta, na ajuda e em Configurações → Atalhos) e trate com
  `useActionHandler(id, run)`. Operação sobre um alvo (tarefa...) é declarada uma vez, com alvo só de dado, e
  executada pelo host do domínio (`TaskActionHost`); botões e menus usam `ActionButton`/`MenuItems`. Escopo vem
  de `data-scope` no foco e da rota. Detalhes em `docs/contribuir/desenvolvimento.md`.
- Quadro (`components/board/`, ADR 0024): três visões (`plan/`, `work/`, `executions/`) e o detalhe do item;
  a visão e o item abertos ficam na URL. Colunas e grupos são o estado, que é do daemon. Soltar um cartão só
  pede a ação; **não guarde ordem ou coluna de cartão no app.** No Trabalho só tarefas são cartões (feature e
  épico, só quando esperam o usuário), e trazer um item de fora é sempre ação explícita.
- Work items: o provedor é um id de texto, **nunca compare com uma lista fechada**; a apresentação de cada
  fonte fica em `lib/work-item-sources.ts`.
- Plugins e tokens: a lista dos escopos vem do daemon (`useApiScopes`, `GET /api/scopes`); não copie a lista no app.
- Mural ao vivo (`live-wall/LiveBoard.tsx`, regras em `lib/live-board.ts`): canvas e lista mostram o mesmo, então recurso novo
  entra nos dois. Subtarefa e subagente ficam embaixo de quem os abriu. Os cartões do canvas são os do Fluxo (`CommsFlow.tsx`).
  O mini chat do cartão (`CardChat.tsx`) é só do canvas e é o `ChatView` com `compact`: mude a conversa lá, não crie outra.
  As opções de **Exibição** (arranjo, campos, cores e vistas) moram em `lib/live-view.ts` e só valem no Canvas.
- Mundo (`live-wall/world/`, regras em `lib/live-world.ts`): o palco só sabe de terrenos, lugares e estados; a cara é do pacote em
  `src/skins/<nome>/`, que é só dado. **Nada compara o nome de um pacote.** Como criar um: `docs/contribuir/pacotes-visuais.md`.
- Vitrine da loja (`lib/store-page.ts`, ADR 0102): páginas, coleções e capas **só informam**; o que um pacote pede a tela lê dos `items`. Uma capa nova é um `kind` em
  `packages/showcase.rs` (core), em `PackageCover.tsx` e no `showcase.py` do agent-vision-store.
- Loja (`components/store/`, regras em `lib/packages.ts`, ADR 0099): tema, visual e mascote de um pacote têm o id `pkg:<pacote>/<item>`
  (`lib/package-id.ts`) e valem nas mesmas preferências dos do app. **O shell é quem diz as preferências em vigor** (`usePackageLook`): com a
  prévia por cima, e com o padrão no lugar do que não está instalado. Quem desenha pede a arte por `lib/package-art.ts`, nunca por `skinOf`.
- Tela de conversa (ADR 0072): `TaskView` serve a tarefa e o chat, e recurso novo entra nela; `ChatView` é a versão estreita do
  painel de baixo, da Ajuda e da conversa do projeto. Link para uma conversa sai de `conversationRoute` (`lib/chats.ts`), nunca
  de um `/tasks/` fixo. Lista ou número novo que junta tarefas segue `countChats` e pede `WITH_CHATS`. A sessão
  local é só lida: responder (`SessionComposer`) a continua como chat.
- Conversa (`lib/task-chat.ts`, `lib/transcript.ts`, `components/Composer.tsx`): o transcript é montado aos
  poucos a partir dos eventos do cache (`createTranscript`), e só a última mensagem muda de identidade a
  cada evento: mantenha assim, ou o `memo` das mensagens deixa de valer. A resposta parcial (`task_partial`)
  vive no cache (`keys.partial`), nunca gravada; a fila da conversa é do daemon (`Task.queue`).
- Painéis (`components/json-render/`): **nenhuma mensagem sai de um painel sem clique**. Mudou `catalog.ts`?
  Rode `UPDATE_PANEL_CATALOG=1 pnpm vitest run src/json-render-catalog.test.ts` e atualize `docs/referencia/paineis.md`.
- Links para arquivos na resposta (`lib/file-links.ts`, `components/FileLinks.tsx`): viram a tag `av-file` antes do filtro
  de endereços do Streamdown, que barraria `file:`; só abrem o que está nas pastas da tarefa.
- Imagens SVG: o app mostra SVG só em `<img>` com URL `blob:` e nunca o abre numa aba (`canOpenInTab`).
- Markdown com Streamdown e código com Shiki (`lib/highlighter.tsx`); terminal com `xterm.js`.
- `localStorage`: só para preferências de UI (chaves `av.*`, listadas em `docs/conceitos/armazenamento.md` — chave nova entra lá). **Nunca guarde tarefas, projetos ou histórico ali**; eles vêm da API.

## `app/src-tauri`

`daemon.rs` (ADR 0112) usa um daemon já rodando ou abre outro: **este mesmo executável com o argumento `daemon`**, num processo próprio que
segue sem a janela. O embutido (o `serve` numa task do runtime do Tauri, desligado no `RunEvent::Exit`) é a reserva, e o que o `pnpm tauri` usa
(`AV_EMBEDDED_DAEMON=1`). Na UI, `lib/daemon/process.ts` o abre, encerra e troca de versão, **e nunca mexe num daemon que o app não abriu** (`useOwnDaemon`). `browser.rs` (ADR 0083) põe as abas do Navegador na janela como webviews filhas e as entrega ao plugin: **uma aba é um site, e nenhum
comando novo pode atendê-la** (o `only_ui` no `main.rs` e a capacidade por webview cuidam disso). `logs.rs` põe no `app.log` os erros da interface (`src/lib/ui-log.ts`), as quedas e o consumo: **o console só entra até a interface abrir**, porque uma biblioteca pode escrever nele a conversa. `look.rs` mostra a janela só com o tema na página, `app_icon.rs` põe nela e na bandeja o ícone escolhido, que a interface desenha (`src/lib/app-icon.ts`; os arquivos de `icons/` saem de `public/app-icon.svg`, com `pnpm exec tauri icon`), e `tray.rs` cuida do **Fechar para a bandeja**. `notices.rs` tira da tela a notificação do sistema já respondida e diz se o servidor do Linux interpreta marcação no corpo (mostrar e ouvir o clique é da UI, em `lib/system-notice.ts`). `startup.rs` confere o display X11 antes do Tauri e conta por que o app não abriu. `links.rs`
(`open_url`) abre só `https://` (e `http://` em host local).

`pnpm tauri` passa por `scripts/tauri.mjs`, que impede o build do AppImage de tomar o display X11 da sessão
(`scripts/xvfb.mjs`) e compila o `av` que vai nos pacotes (`scripts/sidecar.mjs`, ADR 0119). Não chame a CLI do Tauri por fora dele para empacotar.

## Preferências do app

O daemon guarda as preferências, iguais em todas as janelas (ADR 0127), sem conhecer os campos. `av.settings` é a cópia desta janela, para abrir e
funcionar com ele parado. `src/lib/app-settings.ts` fala com o daemon, e `src/lib/settings-sync.ts` cuida da migração, da fila do que falta
gravar (`av.settings.pending.<id>`) e da ordem entre os três; `AppShell` só usa a sincronização. **Daemon parado não é erro**: nada de aviso, e
a mudança espera na fila. A foto de fundo é de `lib/glass-wallpaper.ts`, com cópia no IndexedDB (`av.appearance`).

Para adicionar uma preferência de UI:

1. Campo em `UserSettings` e `DEFAULT_SETTINGS` (`src/lib/user-settings.ts`, com validação na leitura). Classifique o campo:
   por padrão ele é **compartilhado**; só entra em `RUN_KEYS` (daemon: `agent`, `defaultModels`,
   `claudeAccount`) ou em `LOCAL_KEYS` (só no `av.settings` desta origem: `detailsOpen`, `planOpen`, `detailWidth`,
   `subtaskWidth`, `terminalGpu`). Campo local é gravado relendo `av.settings` e trocando só os campos mudados.
2. Entrada em `SETTINGS` (`src/lib/settings-registry.ts`: seção, bloco, rótulo e controle; a linha, a busca, a paleta e o restaurar saem dela). A de um agent só leva `agent` e aparece na página dele (`AgentPage.tsx`, ADR 0091), numa `SettingLine` dentro de um `SettingsGroup`.
3. Textos em `en` e `pt` e teste em `src/settings*.agent.test.tsx` (um arquivo por assunto).
4. Controle que não cabe numa linha vai em `components/settings/custom.tsx`; bloco com estado no daemon, em `components/settings/panels.tsx`.

## UI SDK

- A linguagem visual (tokens, temas, tipografia, componentes e o que evitar) está no `DESIGN.md`, na raiz.
- Antes de usar `ui-sdk`, siga a skill `ui-sdk` (`.claude/skills/ui-sdk`, com cópia em `.agents/skills` para as outras CLIs) e leia
  `app/node_modules/@ui-sdk/react/docs/llms.txt`. Os componentes ficam em `docs/components/<nome>.md`.
- Para criar um componente que o `ui-sdk` não oferece, procure por título em
  `app/node_modules/@ui-sdk/react/docs/core.md` e leia `rendering.md` ao lado.
- Estilo: `@ui-sdk/core/web.css` na camada `components` (`src/index.css`) + Tailwind v4 para
  layout. Use os tokens de cor do tema (`text-muted-fg`, `border-line`, `bg-muted`,
  `text-failed`, `primary`...), não cores fixas: temas e cor de destaque são configuráveis.
  Os cantos também são configuráveis: as classes `rounded-*` seguem `--ui-radius`. Use `rounded-pill` para
  pílulas e pontos, **nunca `rounded-full`**, que fica redondo mesmo com cantos retos.
- `:has()` fora do alvo (`x:has(y) > z`) só com classe ou id em `z`: terminando em `[data-slot]` ou numa tag, cada elemento novo recalcula a
  página inteira. As regras assim do `web.css` são trocadas na compilação por `build/narrow-has.ts`; ao atualizar o ui-sdk, reveja-as
  (`docs/contribuir/consumo-de-recursos.md`).
- Cores de marca dos provedores de IA: `src/lib/brands.ts` + tokens `--brand-*` em `index.css`. Use
  `data-brand` com `text-brand`/`bg-brand` (ou `AgentChip`/`BrandDot`) em vez de cores fixas por agent.
- Ícones: `lucide-react`, sempre com `aria-hidden` e rótulo acessível no controle.
- `src/plugin-kit/` é o kit que o app entrega às telas de plugin (ADR 0098): web components do ui-sdk e a ponte `av`, num script só. É um
  **contrato com plugins de fora**: tirar algo ou mudar de um jeito incompatível pede uma versão nova. Mantenha `@ui-sdk/web` na mesma versão
  de `@ui-sdk/react` e, ao subi-la, abra a tela gerada por `av plugin new --contributes screen` e a do Navegador.

## i18n

- `i18next` com `keySeparator: false`. Textos em `src/locales/*.ts`, um arquivo por área
  (`foundation`, `home`, `projects`, `task`, `bots`, `bot-links`), cada arquivo com `en` e `pt`. **Toda chave nova vai nos dois idiomas**; plurais em pt precisam de `_one`, `_many` e `_other`.
- Nada de texto visível fixo em componente. Datas, números e moeda passam por `src/lib/format.ts`, que segue o idioma ativo.

## Testes de UI

- Ficam em `src/*.agent.test.tsx` e rodam em `pt-BR`: use os textos em português nas consultas. Usam `createAgent` do `ui-sdk` (`agent.act`) e Testing Library, com `api.*` mockado via `vi.spyOn`. Popovers como `Menu` funcionam melhor com `fireEvent` + `findByRole("menuitem")`.
- `src/test/setup.ts` cobre lacunas do jsdom que o `ui-sdk` usa. Se um componente novo quebrar no jsdom, complete ali.
- `src/test/fixtures.ts`: valores padrão dos campos que o daemon sempre envia (`taskDefaults`...). Fixture nova espalha o objeto e define só o que importa; campo novo obrigatório num tipo gerado entra ali.
