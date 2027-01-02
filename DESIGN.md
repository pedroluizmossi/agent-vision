---
name: agent-vision
description: Painel de trabalho denso e calmo para acompanhar agents de IA ao vivo.
source: app/src/index.css
# Valores do tema padrão (Grafite) convertidos para hex, claro / escuro. A fonte da verdade são os
# tokens oklch() com light-dark() em app/src/index.css; os outros temas trocam estes valores.
colors:
  background: { light: "#f5f6f8", dark: "#0b0c0e" }
  surface: { light: "#ffffff", dark: "#141518" }
  foreground: { light: "#101215", dark: "#f1f2f4" }
  muted: { light: "#ebedef", dark: "#1e1f22" }
  muted-foreground: { light: "#5d6067", dark: "#a8abb1" }
  border: { light: "#dbdce0", dark: "#2b2d30" }
  input: { light: "#898c92", dark: "#66696f" }
  ring: { light: "#6f7278", dark: "#9b9ea5" }
  primary: { light: "#101215", dark: "#f1f2f4" }
  status:
    queued: { light: "#66696f", dark: "#9b9fa5" }
    preparing: { light: "#773ac1", dark: "#bf9bfc" }
    running: { light: "#006ac5", dark: "#60b0ff" }
    waiting: { light: "#246d85", dark: "#66c2e4" }
    blocked: { light: "#9832ae", dark: "#dd8df0" }
    review: { light: "#101215", dark: "#f1f2f4" } # o destaque (primary) do tema
    completed: { light: "#007840", dark: "#4cd18f" }
    failed: { light: "#c51d28", dark: "#fd7273" }
    cancelled: { light: "#a16100", dark: "#eebc4a" }
  brand:
    anthropic: { light: "#b6522d", dark: "#ef8d67" }
    openai: { light: "#0076ac", dark: "#49c1ea" }
    omp: { light: "#bf2a82", dark: "#f38abe" }
typography:
  sans: Geist Variable
  mono: Geist Mono Variable
  base-size: 0.8125rem # 13px, do ui-sdk
  code-size: 13px # 11 a 16, configurável
  scale: [text-[10px], text-xs, text-sm, text-base, text-lg, text-xl]
rounded:
  default: 0 # cantos retos; configurável para 0.25rem ou 0.5rem
  pill: rounded-pill
spacing:
  unit: 0.25rem # 0.2rem na densidade compacta
---

# Design do agent-vision

Este arquivo descreve a linguagem visual do app desktop e web (`app/`): o que ele quer transmitir, os
tokens, os componentes e as regras que mantêm as telas coerentes. Ele vale para quem desenha uma tela
nova e para os agents que mexem no frontend. As regras de código (onde fica cada arquivo, como testar)
estão no `AGENTS.md`; as opções que o usuário vê estão em
[Configurações do app](docs/referencia/configuracoes-do-app.md#aparência). Há também uma
[referência visual](https://claude.ai/artifact/HaRKmCJi6bn7G3iCjD8B4W) com os tokens e as peças renderizados
(privada; é uma cópia: se ela e este arquivo discordarem, valem este arquivo e o `index.css`).

## Visão geral

O agent-vision é uma mesa de controle: o usuário delega tarefas para vários agents e acompanha, ao
mesmo tempo, o que cada um está fazendo, quanto custa e o que mudou no código. O design serve a isso.

- **Denso e calmo.** Muita informação por tela, em texto pequeno e cinza. Cor só onde ela diz algo.
- **O estado manda.** A cor mais forte de uma tela quase sempre é o estado de uma tarefa (rodando,
  falhou, concluída) ou a marca de um agent. O resto fica neutro para isso aparecer.
- **Ferramenta de trabalho, não vitrine.** Parece uma IDE: janelas de ferramentas em volta da tela
  atual, atalhos para tudo, terminal e editor dentro do app. Nada de heróis, ilustrações ou gradientes
  decorativos (os temas Vidro, Anime, Pixel, Estúdio e Metrô são a exceção escolhida pelo usuário, e ficam no tema).
- **Do usuário.** Tema, modo, destaque, cantos, densidade, fonte e movimento são configuráveis. Um
  componente nunca fixa uma dessas escolhas.

## Cores

Todas as cores são variáveis CSS em `app/src/index.css`, em `oklch()` dentro de `light-dark()`: o mesmo
token serve aos dois modos. O Tailwind recebe os tokens pelo `@theme inline`. **Use sempre a classe do
token, nunca uma cor fixa** (`#hex`, `text-blue-500`, `bg-white`): ela quebra os outros temas e o alto
contraste.

### Neutros (mudam com o tema)

| Classe | Token | Uso |
| --- | --- | --- |
| `bg-bg` | `--ui-background` | fundo da página e de painéis que flutuam |
| (automático) | `--av-surface` | fundo dos blocos, um tom acima da página |
| `text-fg` | `--ui-foreground` | texto principal |
| `bg-muted` | `--ui-muted` | faixas, hover, campos somente leitura |
| `text-muted-fg` | `--ui-muted-foreground` | texto secundário: metadados, rótulos, contagens |
| `border-line` | `--ui-border` | bordas e divisórias |
| `border-input` | `--ui-input` | borda de campo |
| `text-primary`, `bg-primary` | `--ui-primary` | destaque: botão principal, seleção, estado Para revisar (`review`) |
| `text-danger` | `--ui-destructive` | ação destrutiva |

O `text-muted-fg` é o texto mais comum do app (mais usado que o próprio `text-fg`). Hierarquia vem do
tom e do peso, não de tamanhos grandes.

### Estados das tarefas

Cada estado tem um matiz próprio e fixo, igual em todos os temas: `queued` (cinza), `preparing` (violeta
300), `running` (azul 250), `waiting` (azul-petróleo 225), `blocked` (magenta 320), `completed`
(verde 155), `failed` (vermelho 25), `cancelled` (âmbar 70). A exceção é `review`, que usa o destaque do tema.
Classes `text-<estado>` e `bg-<estado>`. O `StatusBadge` é o jeito padrão de mostrar um estado: bolinha
`size-2 rounded-pill` + texto `text-xs font-medium` na cor do estado; a bolinha de `running` pulsa
(`animate-pulse motion-reduce:animate-none`), em degraus para não redesenhar a janela a cada quadro
([consumo de CPU](docs/contribuir/consumo-de-recursos.md)).

Não use essas cores para outra coisa. Num gráfico, a cor de uma série vem de quem ela é, nunca da posição no
ranking (`seriesColorer` em `lib/usage.ts`, posta em `--series` por `seriesStyle` e pintada com `bg-series`): um agent ou modelo usa a
cor da marca (tons diferentes para modelos da mesma marca), um projeto usa a cor dele (`lib/project-color.ts`,
sempre longe dos matizes de estado, a mesma do selo do tema Metrô) e "outros" fica neutro. Quando a pessoa escolhe **Cores dos gráficos**,
as séries usam essa paleta, na ordem em que cada uma apareceu no histórico.

Barra, medidor ou gráfico sem dono usa `bg-chart-1` a `bg-chart-6` (`lib/chart-palettes.ts`), **nunca `bg-primary`**, que nos temas neutros é a cor
do texto. As partes de uma barra seguem a ordem dos números: é ela que separa as cores vizinhas, também para quem é daltônico.

### Marcas dos agents e provedores

O ícone do tipo de um work item (`WorkItemKind`) usa `data-kind` + `text-kind`, com as cores em `--kind-<tipo>`.

`app/src/lib/brands.ts` mapeia agent, provedor ou modelo para uma marca, e `--brand-<marca>` dá a cor.
Aplique com `data-brand` + `text-brand` / `bg-brand` / `border-brand`, ou use `AgentChip` (pílula com
borda `border-brand/40` e fundo `bg-brand/10`) e `BrandDot`. Marcas monocromáticas (xAI, OpenCode)
usam a cor do texto. Nunca pinte um agent com uma cor escrita à mão.

### Destaque

`--ui-primary` vem do tema (`--av-preset-primary`) ou da **Cor de destaque** escolhida
(`data-av-accent`). No Grafite o destaque é o próprio texto: botão principal preto no claro e branco no
escuro. O destaque sempre está nos botões principais e no foco; a opção **Onde entra o destaque**
(`data-av-accent-places`, em `app/src/styles/accent.css`) o leva também ao cabeçalho e à lateral, ao que está
selecionado e aos blocos de fora (a borda fica neutra e o bloco dentro de outro não tinge), em qualquer
combinação. O tom é um só, 10% do destaque com o croma reforçado, e
`theme-contrast.test.ts` confere que o texto continua acima de 4,5:1 em todo tema e todo destaque. Não volte a
ter níveis de intensidade: com 28%, um sexto das combinações ficava ilegível.

### Forma das peças

A forma (como botões, campos e blocos são desenhados) é separada da paleta: a opção **Forma das peças**
(`data-av-shape`, em `app/src/styles/shapes.css`) escolhe Plana, Relevo ou Pixel em qualquer tema, ou deixa a do
tema. Toda forma é feita de `box-shadow`, para não mudar a altura de nada. As cores vêm do tema que as traz
(`--av-px-*` no Pixel, `--av-st-*` no Estúdio) e, nos outros, saem da paleta; o teste de contraste confere o
texto sobre as faces em todo tema. Forma nova entra ali, com as cores tiradas da paleta, e no teste.

### Temas

`data-av-preset` no `<html>` escolhe o tema; `data-av-theme` força claro ou escuro. Os dois (e os outros
atributos de aparência) são postos por `app/public/appearance.js` antes da primeira pintura e depois pelo app
(`APPEARANCE`, em `lib/user-settings.ts`); atributo novo entra nos dois. A variante `dark:` do Tailwind segue o
`data-av-theme`, mas prefira um token com `light-dark()`. Os temas:

- **Grafite** (padrão): cinzas frios, destaque neutro.
- **Indigo**, **Ardósia** (azul), **Areia** (âmbar), **Papel**, **Névoa**, **Crepúsculo**: paletas
  sóbrias. Ardósia e Areia têm bordas mais fortes, para telas LCD.
- **Oliva**, **Orquídea**, **Argila**: criados pelos próprios agents (Codex, Oh My Pi e Claude).
- **Vidro** tem laterais foscas e contínuas. **Liquid Glass** (água), **Obsidian Glass** (fumê) e
  **Aurora Glass** (luz colorida) separam os painéis e usam reflexos nas bordas. Os quatro mantêm
  a área de leitura estável e as sobreposições quase opacas.
- **Anime**: rosa e índigo, retícula de mangá no cabeçalho e sombra sólida deslocada.
- **Gruvbox**, **Catppuccin**, **Nord**, **Rosé Pine**, **Everforest**, **Kanagawa**, **Tokyo Night**: as paletas
  conhecidas de editor e terminal. O escuro segue a paleta (a mesma do Hyprland/Quickshell do autor); o claro, a
  variante clara oficial de cada uma (Gruvbox Light, Latte, Snow Storm, Dawn, Everforest Light, Lotus, Day). Só a
  luminosidade foi ajustada: página e blocos na faixa dos outros temas, para as cores de estado passarem sobre os
  blocos, e o texto e o destaque acima do contraste.
- **Pixel** (`styles/pixel.css`): console pastel no claro, fliperama no escuro. Contorno de 2px com canto em
  degrau, botões em relevo que afundam e fonte pixelada (Jersey 10) em títulos e botões. A forma é a "Pixel" de
  `shapes.css`.
- **Estúdio** (`styles/studio.css`): rack de áudio, alumínio escovado no claro e metal grafite no escuro.
  Teclas em relevo que acendem uma faixa quando ligadas (a forma "Relevo"), parafusos nos painéis grandes, estados como LEDs com
  brilho, medidores em segmentos e números grandes num mostrador de 7 segmentos (DSEG7, só nos algarismos).
  Títulos de seção em caixa alta com a Barlow Semi Condensed.
- **Metrô** (`styles/metro.css`): sinalização de transporte, azulejo no claro e túnel no escuro. Títulos e
  botões na Overpass, faixa com as cores das linhas embaixo do cabeçalho, amarelo de sinalização no que está
  escolhido, selo redondo de linha no lugar da pasta do projeto e o nome do estado que vira como palheta
  quando muda.
- Pixel, Estúdio e Metrô têm estados e marcas próprios: todo texto passa de 4,5:1 em todo fundo, e
  `theme-contrast.test.ts` confere. A fonte de cada um vem pelos tokens da tipografia (abaixo).
- **Ganchos de tema**: atributos que os componentes põem para um tema desenhar diferente, sem efeito nos
  outros. `data-av-figure` (número grande), `data-av-led` (bolinha de cor de um número), `data-status`
  (`StatusDot`), `data-av-project-mark` com `--av-line` e `data-initial` (`ProjectIcon`) e a classe
  `av-status-flip` (nome do estado que acabou de mudar, no `StatusBadge`).
- **Alto contraste**: preto e branco puros, bordas fortes, sem superfície.

Um tema novo define todos os neutros (`--ui-background`, `--ui-foreground`, `--ui-muted`,
`--ui-muted-foreground`, `--ui-border`, `--ui-input`, `--av-surface`) e os três `--av-preset-*`, nos dois
modos, também no seletor `[data-av-preview="<tema>"]` (a miniatura nas Configurações). Ele entra em
`PRESETS` (`lib/user-settings.ts`) e ganha nome em `en` e `pt`. Confira o contraste de `text-muted-fg`
sobre `--av-surface` nos dois modos.

### Contraste

Texto pede 4,5:1 sobre o fundo em que aparece (3:1 para bordas que precisam ser vistas, anel de foco e
ícones com significado). No Grafite, `text-muted-fg` e todas as cores de estado passam sobre a página e
sobre o bloco nos dois modos. As exceções conhecidas, mantidas de propósito:

- `--ui-border` é decorativa (cerca de 1,3:1). O que precisa ser visto usa `--ui-input` (3:1 ou mais).
- No modo claro, `--brand-amazon` fica em 3,8:1 e `--brand-mistral` e `--brand-cerebras` em 4,3:1 sobre a
  página. Use essas marcas no `AgentChip` (texto `text-xs font-medium`) ou no `BrandDot`, não em texto corrido.
- Na Ardósia e na Areia claras, a página é mais escura que no Grafite: `cancelled`, `--brand-anthropic` e
  `--brand-openai` caem para 4,3:1 sobre `bg-bg` e passam sobre `--av-surface`. Prefira mostrá-las dentro de
  blocos.

Texto sobre a cor cheia de um participante da conversa (`--chat`, as iniciais do avatar) usa `text-on-chat`:
essa cor é clara nos dois modos e branco não passa.

Ao mexer numa cor de estado, de marca ou num tema, refaça essa conta nos dois modos.

## Tipografia

- **Geist** para a interface, **Geist Mono** para código, ids, caminhos, comandos e números alinhados, por padrão.
  As preferências **Fonte da interface** (troca `--ui-font-sans`: Geist, Inter, Roboto, IBM Plex Sans, Atkinson
  Hyperlegible, a do sistema ou uma instalada), **Fonte do texto** (`--av-font-text`, só no Markdown, pela classe
  `av-markdown` do `components/Content.tsx`: igual à interface, Source Serif 4, Newsreader, Literata, Roboto,
  Atkinson ou uma instalada) e **Fonte do código** (troca `--ui-font-mono`, também no editor e no terminal: Geist
  Mono, JetBrains Mono, IBM Plex Mono, a do sistema ou uma instalada) valem em qualquer tema. Use `font-sans` e
  `font-mono` (ou nada) em vez de nomear uma família. Uma fonte instalada vem pelo nome, só com letras, números,
  espaço, ponto, hífen e sublinhado (`fontName`), numa variável `--av-installed-*` do `<html>`; o app não distribui
  fonte sem licença livre (todas as que traz são OFL).
- **Títulos e botões** usam `--av-font-display`, e os **números grandes** (`data-av-figure`), `--av-font-figure`.
  Tudo fica em `app/src/styles/fonts.css`: as fontes que o app traz (Jersey 10, Barlow Semi Condensed, Overpass
  e o mostrador DSEG7, todas OFL), onde os tokens valem e as preferências **Fonte dos títulos** e **Fonte dos
  números**, que vencem o tema. Um tema diz a fonte dele em `--av-theme-display` e `--av-theme-figure`. Fonte
  nova entra ali com as métricas de linha da Geist (`ascent-override`...), para trocar de fonte não mudar a
  altura de nada, e na lista `TITLE_FONTS`/`FIGURE_FONTS` (`lib/user-settings.ts`). Nenhum tema muda a fonte do
  texto corrido, do código ou do terminal. As opções **Geist** e **Geist Mono** dos títulos e dos números são
  sempre a Geist, mesmo com outra fonte na interface.
- Base de 13px (`--ui-font-size` do ui-sdk). A preferência **Tamanho da fonte** escala o `rem` inteiro
  (87,5% ou 112,5%), então use as classes do Tailwind e não `px` fixo.
- Escala em uso, da mais comum para a mais rara:
  - `text-xs`: metadados, chips, contagens, rótulos de campo. É o tamanho mais usado.
  - `text-sm`: texto de corpo, itens de lista, títulos de seção (`text-sm font-semibold` ou `font-medium`).
  - `text-base` / `text-lg`: títulos de bloco maiores, raros.
  - `text-xl font-semibold`: título de tela (`h1`), um por tela.
  - `text-[10px]`: só para selos minúsculos dentro de cartões.
- Pesos: `font-medium` para ênfase leve, `font-semibold` para títulos. Evite `font-bold`.
- Números que mudam ao vivo (custo, tokens, duração, contagens) levam `tabular-nums`, para não tremer.
- Textos que podem ser longos (título de tarefa, caminho, modelo) levam `truncate` e o texto inteiro no
  `title` ou no tooltip.
- Caixa alta (`uppercase tracking-wide`) só em rótulos de grupo muito pequenos, com parcimônia.
- Código usa `--av-code-font-size` (11 a 16px, configurável), também no editor e no terminal.

## Layout

- **Workbench.** A tela atual fica no centro e as janelas de ferramentas (Serviços, Work Items, console,
  ajuda...) se encaixam em volta em painéis redimensionáveis, como numa IDE. A tela atual nunca muda de
  lugar na árvore; janelas podem flutuar ou ocupar a tela cheia.
- **Barra lateral** com projetos, tarefas e sessões; o conteúdo principal ocupa o resto.
- **Quadro** em três visões: Plano (árvore), Trabalho (colunas pelo estado do item, com a execução dentro
  do cartão) e Execuções (lista por estado). A coluna ou o grupo é decidido pelo daemon, não pelo app.
- **Espaçamento** na unidade de `0.25rem` (`--spacing`, `--ui-spacing`), que vira `0.2rem` na densidade
  compacta. Use a escala do Tailwind: `gap-2` é o padrão entre peças, `gap-1` dentro de uma linha
  compacta, `gap-3`/`gap-4` entre blocos. Preenchimento de bloco `p-3` ou `p-4`.
- Telas usam a largura disponível: o usuário costuma ter várias janelas abertas. Prefira grids que se
  reorganizam (`grid-cols-[repeat(auto-fill,minmax(...))]`) a larguras fixas.

## Elevação e profundidade

O app é plano. Separação vem do tom, da borda e de uma sombra mínima:

- **Bloco** = `border border-line rounded-lg` (ou `rounded-xl`). Essa combinação ganha sozinha, por uma
  regra em `index.css`, o fundo `--av-surface` e a sombra `--av-card-shadow` do tema. Não acrescente
  `bg-*` nem `shadow-*` a um bloco a menos que queira mesmo sair do padrão; `border-dashed` fica fora da
  regra (útil para área vazia ou de soltar).
- No modo claro a sombra marca a borda de baixo; no escuro quase some e quem separa é o tom do bloco.
- Popovers, menus e diálogos vêm do ui-sdk com a elevação dele. No Vidro eles ficam quase opacos e com
  desfoque, para o texto de baixo não atravessar.
- O cartão arrastado do quadro gira 2° e ganha sombra maior.

## Formas

- Cantos seguem `--ui-radius`, que por padrão é **0** (retos). As classes `rounded-*` do Tailwind foram
  remapeadas para acompanhar a preferência **Arredondamento** (`sm` = 0.25rem, `md` = 0.5rem).
- Pílulas e pontos usam `rounded-pill`, **nunca** `rounded-full`: com cantos retos a pílula vira
  quadrado, de propósito, para combinar com o resto.
- Bordas finas de 1px. Divisórias com `border-line`, nunca com cor própria.

## Componentes

Use o **ui-sdk** (`@ui-sdk/react/*`) antes de criar qualquer controle; leia a skill `ui-sdk` e
`app/node_modules/@ui-sdk/react/docs/llms.txt`. Os mais usados: `Button`, `Toast`, `Field`, `Select`,
`Input`, `Textarea`, `SegmentedControl`, `Dialog`, `Menu`, `Collapsible`, `Checkbox`, `Switch`,
`AlertDialog`, `Toggle`, `Resizable`, `Tree`, `Tabs`, `Popover`, `Command`.

Peças próprias do app que devem ser reaproveitadas:

| Peça | Onde | Para quê |
| --- | --- | --- |
| `PlainButton` | `components/PlainButton.tsx` | botão do ui-sdk sem o estilo do tema, para linhas e cartões clicáveis; não use `<button>` puro |
| `Disclosure` | `components/Disclosure.tsx` | seção que abre e fecha; não use `<details>` |
| `StatusBadge` | `components/StatusBadge.tsx` | estado de uma tarefa |
| `AgentChip`, `BrandDot` | `components/StatusBadge.tsx` | agent, provedor ou modelo |
| `StallBadge`, `WaitReason` | `components/` | tarefa parada ou esperando algo |
| `ExecutionRow` | `components/board/executions/ExecutionRow.tsx` | linha da visão Execuções: título, agent, modelo, item planejado, o que faz agora, custo, etiquetas, subtarefas |
| `LabelList` | `components/TaskLabels.tsx` | etiquetas |
| `CopyButton`, `OpenInEditor`, `OpenTerminalButton` | `components/` | ações sobre ids, pastas e sessões |
| `ChatView`, `Transcript` | `components/` | conversa de uma tarefa (igual no painel inferior e na ajuda) |
| `TerminalView` | `components/TerminalView.tsx` | terminal xterm com o tema do app |

Regras gerais:

- **Ícones** do `lucide-react`, `size-3.5` ao lado de texto `text-xs`/`text-sm` e `size-4` em botões só de
  ícone, sempre com `aria-hidden`. O Coveiro é a exceção: `CrowIcon` é a arte do corvo dos avatares,
  com as próprias cores, e usa `size-5` num botão só de ícone.
  O controle leva o rótulo acessível (`aria-label` ou texto visível).
  Botão com `aria-label`, ícone **e** texto põe o texto num `<span>`: o `web.css` trata como botão só de
  ícone (32px de largura) o que tem `aria-label` e um único elemento filho, e texto solto não conta.
- **Botões:** um principal por área no máximo (`variant` padrão, cor de destaque); o resto é
  secundário ou fantasma. Ação destrutiva pede confirmação com `AlertDialog`.
- **Estados vazios:** uma linha de texto `text-muted-fg text-sm` dizendo o que falta e, se houver, a ação
  que resolve. Sem ilustração.
- **Carregando:** mantenha o layout no lugar e mostre o dado anterior enquanto o novo chega, em vez de
  um spinner no meio da tela; as mudanças chegam ao vivo pelo WebSocket.
- **Toast** para o resultado de uma ação; notificação do sistema só para fim de tarefa fora de foco.
- **Ações e atalhos** nascem no catálogo de `lib/actions.ts` e aparecem na paleta, na ajuda do `?` e em
  Configurações → Atalhos. Para mostrar a tecla de uma ação, use `ActionKeys`.
- **Gráficos** usam os tokens de série e de estado; ver a seção Cores.

### Peças do app em detalhe

- **`ExecutionRow`:** linha densa de uma tabela (`role="table"`), num grupo por estado; estado vazio some. Título
  `text-sm font-medium` em uma linha com o `StatusDot`; atividade atual em `text-xs` com ícone (`WrenchIcon`
  ferramenta, `BrainIcon` pensando, `MessageSquareIcon` texto); números em `tabular-nums`. As larguras ficam em
  `CELL` (`list-view.ts`) e seguem a largura da lista (`@container`): o que some continua nos detalhes
  expansíveis. Selecionada: `bg-primary/5`; foco do teclado: contorno de 2px em `primary`. A ação principal do
  estado fica à vista e todas ficam no menu `…`, com "Cancelar" em `text-failed`.
- **`LabelList`:** etiquetas neutras (sem cor própria): `border-line bg-muted text-muted-fg rounded-pill`,
  `text-xs leading-5`. Clicável (filtra o quadro) ganha `hover:border-primary hover:text-fg`.
- **`StallBadge`:** `text-xs` em `text-failed` com ícone `size-3` e `role="status"`; só em tarefa rodando e
  nunca no lugar do `StatusBadge`.
- **`Keys` / `ActionKeys`:** uma `kbd` por tecla (`border-line bg-muted text-muted-fg rounded-sm font-mono
  text-xs`), alternativas separadas por "ou". Dentro de botão é decorativo, fora do nome acessível.

### Modais

O `DialogContent` e o `AlertDialogContent` do ui-sdk já vêm em coluna flex com espaço entre os blocos,
altura máxima de `100dvh - 2rem` e rolagem. O modal só escolhe a largura, com uma das utilidades de
`index.css` (nunca um `w-[min(...)]` próprio):

| Classe | Largura | Para quê |
| --- | --- | --- |
| `modal-confirm` | 28rem | `AlertDialog` de sim ou não (cancelar, apagar, parar) |
| `modal-sm` | 36rem | formulário curto ou aviso com lista (adicionar projeto, comentário, fechar o app) |
| `modal-md` | 44rem | formulário longo ou leitura (Configurações, serviço, resumo do dia, paleta) |
| `modal-lg` | 60rem | lista e editor lado a lado ou diff (Presets, Revisão) |
| `modal-xl` | 84rem | tela de trabalho dentro do modal (Delegar) |

- A imagem ampliada não é um modal com caixa: use o `ImageViewer` (`.av-viewer`), que ocupa a janela e é escuro em todo tema.
- Altura fixa (`h-[min(...)]`) só quando o conteúdo troca de tamanho por abas ou seleção e o modal não
  deve pular; o resto cresce com o conteúdo.
- Modal com cabeçalho e rodapé próprios (Delegar) usa `p-0 gap-0 overflow-hidden` e põe o padding nas partes.
- **Paleta:** um modal com o `Command` dentro é uma superfície só. O `index.css` tira a borda, o fundo e
  a largura do `Command` e deixa a lista crescer até a altura do modal; o `DialogContent` leva `p-0 gap-0`.

## Movimento

- Pouco e funcional: pulso no estado `running`, tracejado andando na linha de um work item até a tarefa
  que roda (`.link-flow`), transições curtas (120 a 150 ms) de hover e de relevo.
- Os componentes do ui-sdk animam pelo `index.css` (bloco "Movimento dos componentes do ui-sdk"), com
  seletores por `data-slot` e os estados `data-starting-style`/`data-ending-style` que o ui-sdk põe:
  diálogos e popups entram com opacidade e `scale` (popups a partir de `--transform-origin`), toasts
  deslizam, collapsibles animam a altura, o indicador do controle segmentado e a bolinha do switch
  deslizam, e o botão encolhe a 0,97 no clique. Entrada de 150 a 220 ms com
  `--av-ease-out`, saída mais curta. Só `opacity`, `scale` e `translate`: `transform` fica para o layout.
  Não repita essas transições com classes no componente; ajuste o bloco.
- Classes do app para o resto (no `index.css`): `av-enter` (item que entra numa lista: tarefa da lateral,
  cartão do quadro), `av-bar` (barra com largura em `style`: cresce ao aparecer e anda até o valor),
  `av-shimmer` (texto de "carregando") e `av-icon-swap` (ícone que troca de estado, como o ✓ do
  `CopyButton`). A bolinha de estado é o `StatusDot`: pulsa rodando e dá um pulo ao terminar. As setas
  `lucide-chevron-*` giram sozinhas.
- Lista que muda sozinha (o daemon reordena, move de coluna, tira e põe) usa `useFlip` (`lib/use-flip.ts`):
  `ref` no contêiner e `data-flip-id` em cada item; quem muda de lugar desliza da posição antiga até a nova.
  Hoje: tarefas e sessões da lateral, a lista de execuções (um contêiner só, para a linha viajar entre
  estados), cartões e ajudantes do Ao vivo, listas da Home, tabela de tarefas, fila da conversa e
  abas abertas. Lista nova que mude de ordem entra do mesmo jeito; em lista com `av-enter`, passe `{ enter: false }`.
- A preferência **Reduzir animações** (`data-av-motion`: seguir o sistema, sempre, nunca) zera
  animações e transições no app inteiro. Toda animação nova usa CSS
  (`animation`/`transition`) para cair nessa regra, ou confere `motion-reduce:`.

## Terminal e código

- Terminal (xterm) e editor (Monaco) desenham em canvas e não leem CSS: pegam cores e fonte por
  `lib/appearance.ts` (`colorResolver`, `codeFont`) e se redesenham quando o tema muda.
- Código com Shiki (`lib/highlighter.tsx`) e Markdown com Streamdown, os dois seguindo o modo do app. As cores do código são as de `--av-code-*` quando o tema ou a pessoa as define (`lib/theme-look.ts`); sem elas, as do GitHub.
- Tabela no Markdown: uma moldura só, na altura toda (sem rolagem vertical própria); coluna demais rola para o lado.
  Copiar, baixar e tela cheia aparecem no canto com o ponteiro ou o foco. A tela cheia tem fundo opaco em todo tema.

## Texto e idioma

- Nenhum texto visível fixo no componente: tudo por i18next, em `en` e `pt`
  (`app/src/locales/*`).
- Datas, números, durações e moeda passam por `lib/format.ts`.
- Tom curto e direto, na voz do usuário ("Delegar", "Parar todas as tarefas"), sem exclamação nem jargão de
  marketing.

## Faça e não faça

**Faça**

- Use `text-muted-fg` para tudo que não é o dado principal.
- Mostre estado com `StatusBadge` e agent com `AgentChip`.
- Monte blocos com `border border-line rounded-lg` e deixe o tema cuidar do fundo e da sombra.
- Teste a tela nos modos claro e escuro, no Grafite, no Alto contraste e em um Vidro, com cantos retos e
  arredondados e na densidade compacta.
- Crie uma preferência em `UserSettings` quando uma escolha visual tiver mais de uma resposta boa.

**Não faça**

- Cores fixas, `rounded-full`, `px` fixo para texto ou sombras próprias em blocos.
- Usar as cores de estado ou de marca como decoração.
- Listener de `keydown` global: defina uma ação.
- Guardar no app a coluna ou a ordem de um cartão do quadro: isso vem do daemon.
- Ilustrações, gradientes ou animações decorativas fora dos temas que já os têm, do Mundo do Ao vivo (`src/skins/`) e do companheiro do campo da conversa
  (`components/companion/`), que vem desligado e só mostra estado de verdade.
