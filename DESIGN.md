---
name: agent-vision
description: Painel de trabalho denso e calmo para acompanhar agents de IA ao vivo.
source: app/src/index.css
# Valores do tema padrão (Grafite) convertidos para hex, claro / escuro. A fonte da verdade são os
# tokens oklch() com light-dark() em app/src/index.css; os outros 13 temas trocam estes valores.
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
[Configurações do app](docs/referencia/configuracoes-do-app.md#aparência).

## Visão geral

O agent-vision é uma mesa de controle: o usuário delega tarefas para vários agents e acompanha, ao
mesmo tempo, o que cada um está fazendo, quanto custa e o que mudou no código. O design serve a isso.

- **Denso e calmo.** Muita informação por tela, em texto pequeno e cinza. Cor só onde ela diz algo.
- **O estado manda.** A cor mais forte de uma tela quase sempre é o estado de uma tarefa (rodando,
  falhou, concluída) ou a marca de um agent. O resto fica neutro para isso aparecer.
- **Ferramenta de trabalho, não vitrine.** Parece uma IDE: janelas de ferramentas em volta da tela
  atual, atalhos para tudo, terminal e editor dentro do app. Nada de heróis, ilustrações ou gradientes
  decorativos (os temas Vidro e Anime são a exceção escolhida pelo usuário, e ficam no tema).
- **Do usuário.** Tema, modo, destaque, cantos, densidade, fonte e movimento são configuráveis. Um
  componente nunca fixa uma dessas escolhas.

## Cores

Todas as cores são variáveis CSS em `app/src/index.css`, em `oklch()` dentro de `light-dark()`: o mesmo
token serve aos dois modos. O Tailwind recebe os tokens pelo `@theme inline`. **Use sempre a classe do
token, nunca uma cor fixa** (`#hex`, `text-blue-500`, `bg-white`): ela quebra os 14 temas e o alto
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
| `text-primary`, `bg-primary` | `--ui-primary` | destaque: botão principal, seleção, coluna Revisão |
| `text-danger` | `--ui-destructive` | ação destrutiva |

O `text-muted-fg` é o texto mais comum do app (mais usado que o próprio `text-fg`). Hierarquia vem do
tom e do peso, não de tamanhos grandes.

### Estados das tarefas

Cada estado tem um matiz próprio e fixo, igual em todos os temas: `queued` (cinza), `preparing` (violeta
300), `running` (azul 250), `completed` (verde 155), `failed` (vermelho 25), `cancelled` (âmbar 70).
Classes `text-<estado>` e `bg-<estado>`. O `StatusBadge` é o jeito padrão de mostrar um estado: bolinha
`size-2 rounded-pill` + texto `text-xs font-medium` na cor do estado; a bolinha de `running` pulsa
(`animate-pulse motion-reduce:animate-none`).

Não use essas cores para outra coisa. Um gráfico de projetos usa as séries (`data-series="1..6"` +
`bg-series`), com matizes escolhidos longe dos estados; a 6ª é "outros".

### Marcas dos agents e provedores

`app/src/lib/brands.ts` mapeia agent, provedor ou modelo para uma marca, e `--brand-<marca>` dá a cor.
Aplique com `data-brand` + `text-brand` / `bg-brand` / `border-brand`, ou use `AgentChip` (pílula com
borda `border-brand/40` e fundo `bg-brand/10`) e `BrandDot`. Marcas monocromáticas (xAI, OpenCode)
usam a cor do texto. Nunca pinte um agent com uma cor escrita à mão.

### Destaque

`--ui-primary` vem do tema (`--av-preset-primary`) ou da **Cor de destaque** escolhida
(`data-av-accent`). No Grafite o destaque é o próprio texto: botão principal preto no claro e branco no
escuro. A opção **Tingir os blocos** (`data-av-accent-blocks`) mistura o destaque no fundo e na borda dos
blocos, mantendo a luminosidade (e o contraste) do tema.

### Temas

`data-av-preset` no `<html>` escolhe o tema; `data-av-theme` força claro ou escuro. Os temas:

- **Grafite** (padrão): cinzas frios, destaque neutro.
- **Indigo**, **Ardósia** (azul), **Areia** (âmbar), **Papel**, **Névoa**, **Crepúsculo**: paletas
  sóbrias. Ardósia e Areia têm bordas mais fortes, para telas LCD.
- **Oliva**, **Orquídea**, **Argila**: criados pelos próprios agents (Codex, Oh My Pi e Claude).
- **Vidro** e **Vidro 3D**: papel de parede em gradiente, superfícies translúcidas com desfoque; o 3D
  acrescenta relevo nos botões, campos rebaixados e cartões que sobem no hover.
- **Anime**: rosa e índigo, retícula de mangá no cabeçalho e sombra sólida deslocada.
- **Alto contraste**: preto e branco puros, bordas fortes, sem superfície.

Um tema novo define todos os neutros (`--ui-background`, `--ui-foreground`, `--ui-muted`,
`--ui-muted-foreground`, `--ui-border`, `--ui-input`, `--av-surface`) e os três `--av-preset-*`, nos dois
modos, também no seletor `[data-av-preview="<tema>"]` (a miniatura nas Configurações). Ele entra em
`PRESETS` (`lib/user-settings.ts`) e ganha nome em `en` e `pt`. Confira o contraste de `text-muted-fg`
sobre `--av-surface` nos dois modos.

## Tipografia

- **Geist** para a interface, **Geist Mono** para código, ids, caminhos, comandos e números alinhados.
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
- **Quadro** em colunas pelo estado da tarefa (mais a coluna Revisão), com raias opcionais por projeto ou
  etiqueta. A coluna de um cartão é decidida pelo daemon, não pelo app.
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
- O cartão arrastado do quadro gira 2° e ganha sombra maior. É o único movimento de "levantar" fora do
  Vidro 3D.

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
| `StatusBadge` | `components/StatusBadge.tsx` | estado de uma tarefa |
| `AgentChip`, `BrandDot` | `components/StatusBadge.tsx` | agent, provedor ou modelo |
| `StallBadge`, `WaitReason` | `components/` | tarefa parada ou esperando algo |
| `TaskCard` | `components/board/TaskCard.tsx` | cartão do quadro: título, agent, modelo, atividade atual, custo, etiquetas, subtarefas |
| `LabelList` | `components/TaskLabels.tsx` | etiquetas |
| `CopyButton`, `OpenInEditor`, `OpenTerminalButton` | `components/` | ações sobre ids, pastas e sessões |
| `ChatView`, `Transcript` | `components/` | conversa de uma tarefa (igual no painel inferior e na ajuda) |
| `TerminalView` | `components/TerminalView.tsx` | terminal xterm com o tema do app |

Regras gerais:

- **Ícones** do `lucide-react`, `size-3.5` ao lado de texto `text-xs`/`text-sm` e `size-4` em botões só de
  ícone, sempre com `aria-hidden`.
  O controle leva o rótulo acessível (`aria-label` ou texto visível).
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

## Movimento

- Pouco e funcional: pulso no estado `running`, tracejado andando na linha de um work item até a tarefa
  que roda (`.link-flow`), transições curtas (120 a 150 ms) de hover e de relevo.
- A preferência **Reduzir animações** (`data-av-motion`: seguir o sistema, sempre, nunca) zera
  animações e transições no app inteiro, inclusive os efeitos do terminal. Toda animação nova usa CSS
  (`animation`/`transition`) para cair nessa regra, ou confere `motion-reduce:`.

## Terminal e código

- Terminal (xterm) e editor (Monaco) desenham em canvas e não leem CSS: pegam cores e fonte por
  `lib/appearance.ts` (`colorResolver`, `codeFont`) e se redesenham quando o tema muda.
- Código com Shiki (`lib/highlighter.tsx`) e Markdown com Streamdown, os dois seguindo o modo do app.
- Os efeitos de terminal (CRT, Brilho, Fósforo, Chuva...) são shaders opcionais; com eles ligados o fundo
  do terminal fica transparente e quem pinta é o shader.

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
- Ilustrações, gradientes ou animações decorativas fora dos temas que já os têm.
