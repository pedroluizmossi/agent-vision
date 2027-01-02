import { BROWSER_LINKS, BROWSER_SEARCHES, BROWSER_TABS, type BrowserLinks, type BrowserSearch, type BrowserTabsPlace } from "@/lib/browser-address";
import { detailWidth, readDetailLayout, subtaskWidth, type DetailLayout } from "./detail-layout";
import { readKeymap, type Keymap } from "@/lib/keymap";
import { readPlaces, type StripePlaces } from "@/lib/tool-windows";
import { isPackageItem, type PackageItemId } from "@/lib/package-id";
import { isMyTheme, readMyThemes, type MyTheme, type MyThemeId } from "@/lib/my-themes";
import { isChartChoice, type ChartChoice } from "@/lib/chart-palettes";
import { isPaletteChoice, type PaletteChoice } from "@/lib/palettes";
import { isAgentKind, type AgentKind, type Autonomy, type Avatar } from "@/api";
import { DEFAULT_MAIN_SURFACE_COLOR, MAIN_SURFACES, hexColor, surfaceTone, type MainSurface } from "@/lib/main-surface";
export { DEFAULT_MAIN_SURFACE_COLOR, MAIN_SURFACES, hexColor, surfaceTone, type MainSurface } from "@/lib/main-surface";

export const GLASS_LEVELS = ["off", "low", "theme", "high"] as const;
export const GLASS_BACKDROPS = ["gradient", "solid", "image"] as const;
export const THEMES = ["system", "light", "dark"] as const;
export const PRESETS = ["carbon", "graphite", "indigo", "glass", "glass3d", "glassobsidian", "glassaurora", "slate", "sand", "paper", "mist", "dusk", "olive", "orchid", "clay", "anime", "pixel", "studio", "metro", "gruvbox", "catppuccin", "nord", "rosepine", "everforest", "kanagawa", "tokyonight", "contrast"] as const;
// As famílias são comuns aos cinco usos. Só a herança do tema ou da interface depende do uso.
export const FONT_FAMILIES = [
  "geist", "inter", "roboto", "plex-sans", "atkinson", "barlow", "overpass", "jersey",
  "source-serif", "newsreader", "literata", "geist-mono", "jetbrains-mono", "plex-mono", "dseg",
  "system", "custom",
] as const;
export const TITLE_FONTS = ["theme", ...FONT_FAMILIES] as const;
export const FIGURE_FONTS = TITLE_FONTS;
export const UI_FONTS = FONT_FAMILIES;
export const TEXT_FONTS = ["ui", ...FONT_FAMILIES] as const;
export const CODE_FONTS = FONT_FAMILIES;
/** Caracteres do nome de uma fonte instalada. */
export const MAX_FONT_NAME = 60;
export const ACCENTS = ["preset", "neutral", "indigo", "blue", "cyan", "green", "amber", "pink", "violet"] as const;
/**
 * Onde a cor de destaque entra, além dos botões principais e do foco, onde ela sempre está
 * (`styles/accent.css`): cabeçalho e lateral, o que está selecionado e o fundo dos blocos.
 */
export const ACCENT_PLACES = ["chrome", "selection", "blocks", "messages"] as const;
/** Forma das peças (`styles/shapes.css`): a do tema, plana, em relevo ou com contorno de pixel. */
export const SHAPES = ["theme", "flat", "relief", "pixel"] as const;
export const FONT_SIZES = ["sm", "md", "lg"] as const;
export const DENSITIES = ["comfortable", "compact"] as const;
/**
 * As janelas da área de trabalho: cada uma com moldura e espaço próprios, como no VS Code, ou coladas por um traço.
 * `theme` segue o tema: separadas nos temas de vidro, coladas nos outros.
 */
export const PANES = ["theme", "separated", "joined"] as const;
/** O espaço entre as janelas separadas, em px; `theme` segue o tema (os vidros com profundidade têm o próprio). */
export const PANE_GAPS = ["theme", "2", "4", "6", "8", "12", "16"] as const;
/** Como a barra de abas mostra um grupo: um fundo da cor dele, ou o nome numa caixa e uma linha nas abas. */
export const TAB_GROUP_STYLES = ["filled", "line"] as const;
/** De que lado das abas fica a linha do grupo, no estilo `line`. */
export const TAB_GROUP_LINES = ["top", "bottom"] as const;
/** A cor da aba ativa dentro de um grupo: a de destaque do tema, como fora dele, ou a do grupo. */
export const TAB_GROUP_ACTIVES = ["theme", "group"] as const;
export const RADII = ["none", "sm", "md"] as const;
export const MOTIONS = ["system", "always", "never"] as const;
/** Como o texto novo entra na tela (`lib/text-motion.ts`). */
export const CLI_IDENTITIES = ["beside", "overlay", "hidden"] as const;
export const TEXT_ANIMATIONS = ["fade", "blur", "slide", "off"] as const;
/** Como os blocos de chamadas de ferramenta da conversa começam. */
export const TOOL_GROUPS = ["collapsed", "live", "expanded"] as const;
/** Onde ficam as imagens que uma ferramenta devolve: abaixo dela, à vista, ou só dentro da ferramenta aberta. */
export const TOOL_IMAGES = ["inline", "inside"] as const;
/** Altura das imagens que aparecem juntas na conversa. */
/** `line`: uma linha, com a interface no painel do plugin. `full`: a interface dentro da conversa. `off`: só a linha da ferramenta. */
export const MCP_APPS = ["line", "full", "off"] as const;
export const TOOL_IMAGE_SIZES = ["small", "large"] as const;
/** O antigo `inline` (uma linha por edição, o padrão até a 0.35) não vale mais: quem não escolheu passa para `block`. */
/** Os mascotes que vêm com o app; o desenho fica em `components/companion/mascots.tsx`. Os outros são da loja. */
export const MASCOTS = ["owl"] as const;
/** Os que vinham com o app até a 0.45.0 e foram para a loja. Quem usava um deles o recebe de volta (`useMovedMascots`). */
const MOVED_MASCOTS = ["robot", "cat", "octopus", "fox", "turtle", "bee"] as const;
/** Quem aparecia em **Um por CLI** antes da mudança. */
const MOVED_TEAM: CliMascots = { claude_code: "pkg:cat-mascot/cat", codex: "pkg:octopus-mascot/octopus", agy: "pkg:robot-mascot/robot" };
export const isMovedPackage = (pkg: string) => MOVED_MASCOTS.some((mascot) => pkg === `${mascot}-mascot`);
export const COMPANIONS = ["off", "cli", "shuffle", ...MASCOTS] as const;
/** Quando o **Sortear** troca de mascote. */
export const COMPANION_EVERY = ["chat", "turn"] as const;
export const TOOL_DIFFS = ["block", "each", "inside"] as const;
export const CONVERSATION_INDEX = ["auto", "compact", "off"] as const;
export const SUBTASK_OPENS = ["beside", "full"] as const;
/** O que acontece com a mensagem mandada enquanto o agent trabalha: entra no turno em andamento ou espera o fim dele. */
/** Até quantos caracteres da saída de um comando vão ao agent. */
export const COMMAND_RESULTS = ["off", "4000", "16000", "64000"] as const;
export const COMMAND_RESULTS_WHEN = ["done", "message"] as const;
export const MESSAGES_DURING_TURN = ["enter", "queue"] as const;
export const TRANSCRIPT_LEVELS = ["normal", "thinking", "detailed"] as const;
export const ACTIVITY_INDICATORS = ["count", "dot"] as const;
/** O que o cartão de uma sessão mostra na lateral. */
export const SESSION_DETAILS = ["full", "state", "compact"] as const;
export const SESSION_ACTIVITY = ["recent", "terminal"] as const;
/** Idade máxima, em dias, das sessões locais na lateral; 0 mostra todas. */
/** Tempo máximo padrão das tarefas, em minutos; "0" é sem limite. */
export const TASK_TIMEOUTS = ["0", "15", "30", "60", "120"] as const;
export type TaskTimeout = (typeof TASK_TIMEOUTS)[number];
/** Minutos sem evento para uma tarefa rodando contar como parada; "0" desliga o alerta. */
export const STARTUP_SECONDS = ["0", "10", "20", "30", "60"] as const;
export const STALL_MINUTES = ["0", "5", "10", "20", "30"] as const;
export type StallMinutes = (typeof STALL_MINUTES)[number];
/** Porcentagem do limite do plano a partir da qual o app avisa ("0" desliga). */
export const LIMIT_WARN_PERCENTS = ["0", "50", "70", "80", "90"] as const;
export type LimitWarnPercent = (typeof LIMIT_WARN_PERCENTS)[number];
/** Horário do resumo do dia como notificação; "off" desliga. */
export const SUMMARY_TIMES = ["off", "09:00", "12:00", "17:00", "18:00", "20:00"] as const;
export type SummaryTime = (typeof SUMMARY_TIMES)[number];
/** Custo mostrado: gasto mais equivalente em API das assinaturas, ou só o gasto real. */
export const COST_DISPLAYS = ["equivalent", "spent"] as const;
export type CostDisplay = (typeof COST_DISPLAYS)[number];
/** Janela, em minutos, em que uma sessão local conta como ativa no Ao vivo. */
export const LIVE_SESSION_MINUTES = ["1", "2", "5", "10", "15", "30", "60"] as const;
export type LiveSessionMinutes = (typeof LIVE_SESSION_MINUTES)[number];
/** Quanto do caminho épico › feature › tarefa aparece junto de uma execução. */
export const WORK_TRAILS = ["full", "parent", "off"] as const;
export type WorkTrail = (typeof WORK_TRAILS)[number];

/** Comentar no item vinculado ao encerrar a tarefa. */
export const COMMENT_ON_CLOSE = ["ask", "never"] as const;
export type CommentOnClose = (typeof COMMENT_ON_CLOSE)[number];
export const COMMS_PENDING_DAYS = ["1", "3", "7", "30"] as const;
export type CommsPendingDays = (typeof COMMS_PENDING_DAYS)[number];
export const REPO_STATUS_REFRESH_MINUTES = [1, 5, 10, 15, 30] as const;
export type RepoStatusRefreshMinutes = (typeof REPO_STATUS_REFRESH_MINUTES)[number];
/** O daemon do app quando a janela fecha: perguntar se há algo rodando, deixar de pé sempre ou parar sempre. */
export const CLOSE_DAEMONS = ["ask", "keep", "stop"] as const;
export type CloseDaemon = (typeof CLOSE_DAEMONS)[number];
/** Até quando a janela Revisão mostra as tarefas que falharam. */
export const REVIEW_FAILURES = ["off", "day", "week"] as const;
export type ReviewFailures = (typeof REVIEW_FAILURES)[number];

export const SESSION_AGES = ["0", "7", "30", "90"] as const;
export type SessionAge = (typeof SESSION_AGES)[number];
export const CODE_FONT_SIZES = ["11", "12", "13", "14", "15", "16"] as const;
/** Como o editor divide a área com a conversa: `vertical` empilha (editor em cima), `horizontal` põe lado a lado. */
export const EDITOR_SPLITS = ["vertical", "horizontal"] as const;
/** Onde avisar do fim de uma tarefa: `both` usa o sistema fora de foco e o toast em foco. */
export const NOTIFY_CHANNELS = ["both", "app", "system"] as const;

/** Modo com que o Delegar abre (`lib/delegate-modes.ts`). */
export const DELEGATE_MODE_DEFAULTS = ["none", "direct", "review", "coordinated"] as const;
export type DelegateModeDefault = (typeof DELEGATE_MODE_DEFAULTS)[number];

export type Theme = (typeof THEMES)[number];
/** O preset padrão marcado pelo daemon como `tech_lead`, qualquer que seja o id ou o nome dele. */
export const DEFAULT_COORDINATOR = "builtin:tech_lead";

/** Vazio, o padrão ou um id. Um nome (formato antigo) não vale e volta ao padrão. */
function isPresetChoice(value: unknown): value is string {
  return value === "" || value === DEFAULT_COORDINATOR ||
    (typeof value === "string" && /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(value));
}

export type Preset = (typeof PRESETS)[number];
/** O tema em uso: um do app, um da loja ou um da pessoa. */
export type PresetChoice = Preset | PackageItemId | MyThemeId;
export const isPresetTheme = (value: unknown): value is PresetChoice => isPackageItem(value) || isMyTheme(value) || isOneOf(PRESETS, value);
/** O ícone do app ou um da loja. */
export type AppIconChoice = "default" | PackageItemId;
export type TitleFont = (typeof TITLE_FONTS)[number];
export type FigureFont = (typeof FIGURE_FONTS)[number];
export type UiFont = (typeof UI_FONTS)[number];
export type TextFont = (typeof TEXT_FONTS)[number];
export type CodeFont = (typeof CODE_FONTS)[number];
export type Accent = (typeof ACCENTS)[number];
export type AccentPlace = (typeof ACCENT_PLACES)[number];
export type Shape = (typeof SHAPES)[number];
export type FontSize = (typeof FONT_SIZES)[number];
export type Density = (typeof DENSITIES)[number];
export type Panes = (typeof PANES)[number];
export type PaneGap = (typeof PANE_GAPS)[number];
export type TabGroupStyle = (typeof TAB_GROUP_STYLES)[number];
export type TabGroupLine = (typeof TAB_GROUP_LINES)[number];
export type TabGroupActive = (typeof TAB_GROUP_ACTIVES)[number];
export type Radius = (typeof RADII)[number];
export type ReduceMotion = (typeof MOTIONS)[number];
export type TextAnimation = (typeof TEXT_ANIMATIONS)[number];
export type ToolGroups = (typeof TOOL_GROUPS)[number];
export type ToolImages = (typeof TOOL_IMAGES)[number];
export type BuiltinMascot = (typeof MASCOTS)[number];
/** Um mascote do app ou um da loja. */
export type Mascot = BuiltinMascot | PackageItemId;
export type CliMascots = Partial<Record<AgentKind, Mascot>>;
export type CompanionChoice = (typeof COMPANIONS)[number] | PackageItemId;
export type ToolDiffs = (typeof TOOL_DIFFS)[number];
export type ConversationIndexMode = (typeof CONVERSATION_INDEX)[number];
export type TranscriptLevel = (typeof TRANSCRIPT_LEVELS)[number];
export type ActivityIndicator = (typeof ACTIVITY_INDICATORS)[number];
/** O que conta como sessão ativa: terminal aberto, ou também uso recente do histórico. */
export type SessionActivity = (typeof SESSION_ACTIVITY)[number];
export type SessionDetails = (typeof SESSION_DETAILS)[number];
export type CodeFontSize = (typeof CODE_FONT_SIZES)[number];
export type EditorSplit = (typeof EDITOR_SPLITS)[number];
export type NotifyChannel = (typeof NOTIFY_CHANNELS)[number];
export const LANGUAGES = ["en", "pt-BR", "system"] as const;
export type LanguagePreference = (typeof LANGUAGES)[number];
/** Autonomia que o Delegar e o Novo chat escolhem sozinhos; `full` é opção consciente, com aviso. */
export type DefaultAutonomy = Autonomy;


export type UserSettings = {
  detailLayout: DetailLayout;
  detailWidth: number;
  detailDensity: "inherit" | Density;
  detailsOpen: boolean;
  /** O plano do agent aberto enquanto ele trabalha; recolher ou abrir na conversa muda aqui. */
  planOpen: boolean;
  /** A última linha da saída de um comando demorado, na linha acima do campo. */
  commandOutput: boolean;
  /** O mascote em cima do campo da conversa; `cli` é um para cada CLI. */
  companion: CompanionChoice;
  /** Quem entra no **Sortear**; vazio são todos os que houver. */
  companionPool: readonly Mascot[];
  companionEvery: (typeof COMPANION_EVERY)[number];
  /** O mascote de cada CLI em **Um por CLI** e no Mundo; sem escolha, o de `lib/companion.ts`. */
  cliMascots: CliMascots;
  detailIdentity: boolean;
  detailModelId: boolean;
  detailFullPath: boolean;
  detailMeter: boolean;
  detailTokens: boolean;
  detailStopped: boolean;
  detailActiveFirst: boolean;
  detailExpand: boolean;
  detailRemember: boolean;
  detailMotion: boolean;

  glassTransparency: (typeof GLASS_LEVELS)[number];
  glassBlur: (typeof GLASS_LEVELS)[number];
  glassShine: (typeof GLASS_LEVELS)[number];
  glassDepth: (typeof GLASS_LEVELS)[number];
  glassBackdrop: (typeof GLASS_BACKDROPS)[number];
  theme: Theme;
  preset: PresetChoice;
  /** Os temas que a pessoa fez. */
  myThemes: readonly MyTheme[];
  codeColors: PaletteChoice;
  terminalColors: PaletteChoice;
  chartColors: ChartChoice;
  /** O ícone do cabeçalho, da janela e da bandeja. */
  appIcon: AppIconChoice;
  titleFont: TitleFont;
  titleFontName: string;
  figureFont: FigureFont;
  figureFontName: string;
  uiFont: UiFont;
  /** O nome da fonte instalada, com `uiFont` em "custom"; o mesmo para o texto e o código. */
  uiFontName: string;
  textFont: TextFont;
  textFontName: string;
  codeFont: CodeFont;
  codeFontName: string;
  accent: Accent;
  accentPlaces: readonly AccentPlace[];
  /** Cor da área central (`[data-workbench-main]`), independente do tema global. */
  mainSurface: MainSurface;
  /** Cor hex (`#rrggbb`) da área central quando `mainSurface` é `"custom"`. */
  mainSurfaceColor: string;
  shape: Shape;
  fontSize: FontSize;
  density: Density;
  panes: Panes;
  paneGap: PaneGap;
  radius: Radius;
  reduceMotion: ReduceMotion;
  /** Entrada do texto novo: conversa ao vivo e mural. */
  textAnimation: TextAnimation;
  /** Cursor no fim da resposta enquanto o agent escreve. */
  textCaret: boolean;
  /** Rosto de quem trabalha (bot, preset ou CLI) nas tarefas, na conversa e no mural (`components/TaskFace.tsx`). */
  agentFaces: boolean;
  cliIdentity: (typeof CLI_IDENTITIES)[number];
  /** Anel na cor do estado em volta do rosto, que pulsa enquanto a tarefa roda. */
  faceStatusRing: boolean;
  /** Rosto escolhido para cada CLI; sem escolha, o padrão de `lib/agent-faces.ts`. */
  cliFaces: Partial<Record<AgentKind, Avatar>>;
  /** Blocos de ferramentas da conversa começam fechados, abertos ou (`live`) abertos só enquanto são o trabalho atual. */
  toolGroups: ToolGroups;
  /** Imagens das ferramentas à vista na conversa, mesmo com o bloco fechado, ou só dentro da ferramenta. */
  toolImages: ToolImages;
  /** Várias imagens juntas: miniaturas, para caber lado a lado, ou grandes como uma sozinha. */
  toolImageSize: (typeof TOOL_IMAGE_SIZES)[number];
  /** As telas de plugin que o usuário pôs no menu do topo (`true`) ou tirou dele, por `<plugin>/<tela>`; as outras seguem o manifesto. */
  pluginNav: Readonly<Record<string, boolean>>;
  /** As telas interativas (`ui://`) que plugins e servidores MCP devolvem, dentro da conversa. */
  mcpApps: (typeof MCP_APPS)[number];
  /** No app desktop, o Navegador abre as páginas na própria janela, e os agents usam as mesmas abas. */
  nativeBrowser: boolean;
  /** O buscador da barra de endereço do Navegador. */
  browserSearch: BrowserSearch;
  /** Que links do app abrem no Navegador, no app desktop. */
  browserLinks: BrowserLinks;
  /** Onde ficam as abas do Navegador. */
  browserTabs: BrowserTabsPlace;
  /** O Navegador mostra a aba que o agent da conversa aberta acabou de abrir. */
  browserFollow: boolean;
  /** O halo e o aviso no endereço que mostram qual agent está usando a página do Navegador. */
  browserPresence: boolean;
  /** O diff das edições: somado no bloco, uma linha por edição à vista na conversa, ou só dentro da ferramenta. */
  toolDiffs: ToolDiffs;
  voiceInput: boolean;
  /** Quem reconhece o ditado: vazio é o TinyASR, no computador; `provedor/modelo`, um plugin. */
  voiceModel: string;
  voiceLanguage: "pt" | "en" | "es" | "it" | "auto";
  voiceClean: boolean;
  /** Mensagem mandada com o agent trabalhando (ADR 0073). */
  messageDuringTurn: (typeof MESSAGES_DURING_TURN)[number];
  /**
   * Quanto a conversa mostra: só falas e ferramentas (`normal`), também o raciocínio (`thinking`) ou também as
   * linhas técnicas da CLI (`detailed`).
   */
  transcriptLevel: TranscriptLevel;
  /** O índice ao lado da conversa: lista quando cabe (`auto`), sempre em traços (`compact`) ou nenhum (`off`). */
  conversationIndex: ConversationIndexMode;
  /** O botão **Citar** ao selecionar um trecho da conversa. */
  quoteSelection: boolean;
  /** A linha "Novo desde que você saiu" e o botão que leva até ela. */
  newMessagesLine: boolean;
  /** O clique numa subtarefa do índice: ao lado da conversa ou na tela dela. */
  subtaskOpen: (typeof SUBTASK_OPENS)[number];
  /** Largura do painel da subtarefa, em px. */
  subtaskWidth: number;
  codeFontSize: CodeFontSize;
  /** O agent recebe o resultado de um comando executado pela conversa, até este tamanho (ADR 0068). */
  commandResults: (typeof COMMAND_RESULTS)[number];
  /** Quando ele vai: assim que o comando acaba (`done`) ou com a próxima mensagem. */
  commandResultsWhen: (typeof COMMAND_RESULTS_WHEN)[number];
  /** Todo comando executado pela conversa mostra o terminal. Desligado, só o que pede uma senha ou ocupa a tela toda. */
  openTerminalOnRun: boolean;
  /** Terminal ocupando a área inteira da tela ou janela, sem margem nem cantos arredondados. */
  terminalFullBleed: boolean;
  /** Desenhar o terminal pela GPU (WebGL). Desligado, usa o renderizador do navegador (DOM), mais lento e mais compatível. */
  terminalGpu: boolean;
  /** Cores no log da janela Serviços (nível, logger, stack trace), aplicadas pelo app (`lib/log-format.ts`). */
  serviceLogColors: boolean;
  /** Forma compacta do log dos serviços: sem a thread e o contexto vazio, UUIDs do contexto encurtados. */
  serviceLogCompact: boolean;
  /** Memória e CPU de cada serviço na janela Serviços e no mural ao vivo (`GET /usage`). */
  serviceUsage: boolean;
  activityIndicator: ActivityIndicator;
  sessionMaxAge: SessionAge;
  sessionDetails: SessionDetails;
  taskTimeout: TaskTimeout;
  startupSeconds: (typeof STARTUP_SECONDS)[number];
  stallMinutes: StallMinutes;
  liveSessionMinutes: LiveSessionMinutes;
  limitWarnPercent: LimitWarnPercent;
  summaryTime: SummaryTime;
  sessionActivity: SessionActivity;
  commsPendingDays: CommsPendingDays;
  /** Mensagens ligadas por texto e horário (sem a chave da CLI) na aba Comunicação. */
  commsShowInferred: boolean;
  repoStatusRefreshMinutes: RepoStatusRefreshMinutes;
  /** No app desktop, fechar a janela a esconde na bandeja do sistema e o app continua rodando. */
  closeToTray: boolean;
  /** Janela do assistente, ao lado de qualquer tela. */
  helpBot: boolean;
  /** Faixas com os botões das janelas de ferramentas nas bordas da tela. */
  toolWindowStripes: boolean;
  /** O lugar dos ícones das faixas (lado, ordem e modo), compartilhado; `null` é "ninguém escolheu". */
  stripePlaces: StripePlaces | null;
  /** Barra de abas na área central para manter várias telas abertas ao mesmo tempo. */
  workbenchTabs: boolean;
  /** Visual dos grupos na barra de abas. */
  tabGroupStyle: TabGroupStyle;
  tabGroupLine: TabGroupLine;
  tabGroupActive: TabGroupActive;
  /** Liga/desliga geral dos avisos de fim de tarefa; os campos `notify*` refinam quais e como. */
  notifications: boolean;
  notifyCompleted: boolean;
  notifyFailed: boolean;
  notifyCancelled: boolean;
  /** Concluída com a worktree aberta, à espera de revisão. */
  notifyReview: boolean;
  /** Parou num pedido de permissão de ferramenta (autonomia `ask`, ADR 0028). */
  notifyApproval: boolean;
  /** Subtarefas delegadas por outros agents. */
  notifySubtasks: boolean;
  /** Fim de um job em segundo plano (resumo, panorama, benchmarks...), concluído ou com falha. */
  notifyJobs: boolean;
  /** Mudanças que a vigia do daemon viu nos work items (comentário, estado, menção...). */
  notifyWorkItems: boolean;
  notifyChannel: NotifyChannel;
  notifySound: boolean;
  /** Avisa quando uma tarefa rodando passa deste custo, em dólares. `null`: desligado. */
  costAlertUsd: number | null;
  /** O que entra no custo mostrado em todo o app (ver `lib/cost.ts`). */
  costDisplay: CostDisplay;
  /** Painel de arquivos aberto ao entrar numa tarefa ou sessão. */
  openFiles: boolean;
  /** O arquivo já abre pronto para editar, sem passar pelo botão Editar. */
  editFiles: boolean;
  /** Um `.md` abre formatado, e não o código dele. */
  markdownPreview: boolean;
  editorSplit: EditorSplit;
  /** Que linguagem usar em cada nome de arquivo (`*.inc: php, Procfile: yaml`), antes da detecção. */
  fileAssociations: string;
  /** Atalhos de uma tecla (`n`, `?`, `g h`...). O Ctrl+K da paleta vale sempre. */
  keyboardShortcuts: boolean;
  /** Atalhos mudados pelo usuário, por id de ação (`lib/app-actions.ts`); lista vazia tira o atalho. */
  keymap: Keymap;
  /** Tarefas rodando e falhas não vistas no título da janela/aba. */
  titleCounts: boolean;
  /** Gasto das tarefas criadas hoje no cabeçalho, ao lado das contagens. */
  showCostToday: boolean;
  /** Botão da janela Atividade no cabeçalho, com a contagem do que roda. */
  showActivityButton: boolean;
  /** Procurar versão nova do agent-vision e avisar no cabeçalho. */
  updateCheck: boolean;
  /** Perguntar à loja se há versão nova do que está instalado. */
  storeCheck: boolean;
  /** Instalar sozinho a versão nova dos pacotes de aparência. */
  storeAutoUpdate: boolean;
  /** Na primeira abertura depois de atualizar, avisar e oferecer as notas da versão. */
  updateNews: boolean;
  /** Jobs em segundo plano rodando, numa faixa do mural Ao vivo. */
  liveJobs: boolean;
  /** O visual do Mundo: o nome de uma pasta de `src/skins` ou o de um pacote da loja. Um que não existe mais cai no padrão. */
  liveSkin: string;
  sidebarDensity: Density;
  sidebarTitleLines: "1" | "2";
  sidebarDates: "relative" | "full" | "hidden";
  /** Projetos dentro das pastas em que estão no disco; desligado, uma lista só. */
  sidebarFolders: boolean;
  sidebarGit: boolean;
  sidebarFilters: boolean;
  /** Jobs em segundo plano rodando, no topo da barra lateral. */
  sidebarJobs: boolean;
  /** Custo e progresso da árvore de delegação nos cartões do quadro. */
  boardTreeCost: boolean;
  /** Subtarefas viram cartões próprios no quadro; desligado, ficam resumidas no cartão da mãe. */
  boardSubtasks: boolean;
  /** Painel da sprint (o board da fonte) embaixo da visão Trabalho do quadro. */
  boardSprint: boolean;
  /** Contagens do topo e da lateral somam as subtarefas; desligado, só as tarefas principais. */
  countSubtasks: boolean;
  /** Os chats do usuário entram no quadro, nas contagens, na tabela, no CSV e no resumo do dia. */
  countChats: boolean;
  /** Tarefas que falharam na janela Revisão: nenhuma, as de hoje ou as da última semana. */
  reviewFailures: ReviewFailures;
  /** Sessões locais que pertencem a uma tarefa do av aparecem na lista de sessões da lateral. */
  showTaskSessions: boolean;
  /** Seção Backlog (épicos, features e tarefas planejadas) em cada projeto da lateral. */
  sidebarBacklog: boolean;
  /** Itens já aceitos continuam na seção Backlog da lateral. */
  sidebarBacklogAccepted: boolean;
  /** Caminho do item planejado no topo da tela de uma execução. */
  workTrail: WorkTrail;
  commentOnClose: CommentOnClose;
  /** Tarefa vinculada a um item aparece com o número e o título dele. */
  taskItemTitle: boolean;
  /** Nome da feature (ou da tarefa planejada) nos cartões do quadro e do mural Ao vivo. */
  workOnCards: boolean;
  /** Épicos, features e tarefas planejadas na busca da paleta de comandos. */
  workInPalette: boolean;
  /** Gasto por épico, feature e tarefa planejada na tela Uso. */
  workInUsage: boolean;
  /** Aviso no Delegar quando já há tarefa parecida no mesmo projeto. */
  warnDuplicatePrompt: boolean;
  /** Dica no Delegar de que as tarefas param ao fechar o app, quando o daemon é o embutido. */
  embeddedDaemonHint: boolean;
  /** O que fazer com o daemon do app ao fechar a janela. */
  closeDaemon: CloseDaemon;
  /** Mostra índices de benchmark no seletor de modelos e na tela Uso. */
  showModelBenchmarks: boolean;
  /** Tira do título dos work items os `[colchetes]` e códigos do começo, que viram contexto. */
  workItemShortTitles: boolean;
  /** Tags que marcam um work item como bloqueado, separadas por vírgula. */
  workItemBlockedTags: string;
  language: LanguagePreference;
  agent: AgentKind;
  autonomy: DefaultAutonomy;
  /** Modelo que o Delegar escolhe para cada agent; ausente: o padrão da CLI. */
  defaultModels: Partial<Record<AgentKind, string>>;
  /** Conta do Claude Code com que o Delegar começa (nome da pasta, `claude-work`); vazio: a do daemon. */
  claudeAccount: string;
  /** Id do preset que "Executar feature" escolhe no Delegar; `DEFAULT_COORDINATOR`: o Tech lead padrão; vazio: escolha no diálogo. */
  coordinatorPreset: string;
  /** Modo com que o Delegar abre; `none`: nenhum, valem os padrões acima e o de worktree. */
  delegateMode: DelegateModeDefault;
  /** O Delegar começa com a tarefa isolada numa worktree (só em repositório git com commit). */
  delegateIsolated: boolean;
  /** A conversa nova começa numa worktree, se o projeto não disser outra coisa. */
  chatIsolated: boolean;
  /** O Delegar abre com as Opções expandidas. */
  delegateOptionsOpen: boolean;
};

const KEY = "av.settings";
export const SETTINGS_STORAGE_KEY = KEY;

export const DEFAULT_SETTINGS: UserSettings = {
  glassTransparency: "theme",
  glassBlur: "theme",
  glassShine: "theme",
  glassDepth: "theme",
  glassBackdrop: "gradient",
  theme: "system",
  preset: "carbon",
  myThemes: [],
  codeColors: "theme",
  terminalColors: "theme",
  chartColors: "app",
  appIcon: "default",
  titleFont: "theme",
  titleFontName: "",
  figureFont: "theme",
  figureFontName: "",
  uiFont: "geist",
  uiFontName: "",
  textFont: "ui",
  textFontName: "",
  codeFont: "geist-mono",
  codeFontName: "",
  accent: "preset",
  accentPlaces: [],
  mainSurface: "theme",
  mainSurfaceColor: DEFAULT_MAIN_SURFACE_COLOR,
  shape: "theme",
  fontSize: "md",
  density: "comfortable",
  panes: "theme",
  paneGap: "theme",
  detailLayout: readDetailLayout(null),
  detailWidth: 352,
  detailDensity: "inherit",
  detailsOpen: true,
  planOpen: true,
  commandOutput: true,
  companion: "off",
  companionPool: [],
  companionEvery: "chat",
  cliMascots: {},
  detailIdentity: true,
  detailModelId: false,
  detailFullPath: false,
  detailMeter: true,
  detailTokens: true,
  detailStopped: true,
  detailActiveFirst: true,
  detailExpand: false,
  detailRemember: true,
  detailMotion: false,

  radius: "none",
  reduceMotion: "system",
  textAnimation: "fade",
  textCaret: true,
  agentFaces: true,
  cliIdentity: "beside",
  faceStatusRing: false,
  cliFaces: {},
  toolGroups: "collapsed",
  toolImages: "inline",
  toolImageSize: "small",
  pluginNav: {},
  mcpApps: "line",
  nativeBrowser: true,
  browserSearch: "google",
  browserLinks: "all",
  browserTabs: "top",
  browserFollow: true,
  browserPresence: true,
  toolDiffs: "block",
  voiceInput: false,
  voiceModel: "",
  voiceLanguage: "pt",
  voiceClean: false,
  messageDuringTurn: "enter",
  transcriptLevel: "thinking",
  conversationIndex: "compact",
  quoteSelection: true,
  newMessagesLine: true,
  subtaskOpen: "beside",
  subtaskWidth: 576,
  codeFontSize: "13",
  commandResults: "16000",
  commandResultsWhen: "done",
  openTerminalOnRun: false,
  terminalFullBleed: false,
  terminalGpu: true,
  serviceLogColors: true,
  serviceLogCompact: false,
  serviceUsage: true,
  activityIndicator: "count",
  sessionMaxAge: "0",
  sessionDetails: "full",
  taskTimeout: "0",
  startupSeconds: "20",
  stallMinutes: "10",
  liveSessionMinutes: "5",
  limitWarnPercent: "80",
  summaryTime: "off",
  sessionActivity: "recent",
  commsPendingDays: "7",
  commsShowInferred: true,
  repoStatusRefreshMinutes: 5,
  closeToTray: false,
  helpBot: true,
  toolWindowStripes: true,
  stripePlaces: null,
  workbenchTabs: true,
  tabGroupStyle: "filled",
  tabGroupLine: "top",
  tabGroupActive: "theme",
  notifications: true,
  notifyCompleted: true,
  notifyFailed: true,
  notifyCancelled: false,
  notifyReview: true,
  notifyApproval: true,
  notifySubtasks: false,
  notifyJobs: true,
  notifyWorkItems: true,
  notifyChannel: "both",
  notifySound: false,
  costAlertUsd: null,
  costDisplay: "equivalent",
  openFiles: false,
  editFiles: false,
  markdownPreview: true,
  editorSplit: "horizontal",
  fileAssociations: "",
  keyboardShortcuts: true,
  keymap: {},
  titleCounts: true,
  showCostToday: true,
  showActivityButton: true,
  updateCheck: true,
  storeCheck: true,
  storeAutoUpdate: false,
  updateNews: true,
  liveJobs: true,
  liveSkin: "island",
  sidebarDensity: "compact",
  sidebarTitleLines: "2",
  sidebarDates: "relative",
  sidebarFolders: true,
  sidebarGit: true,
  sidebarFilters: false,
  sidebarJobs: false,
  boardTreeCost: true,
  boardSubtasks: false,
  boardSprint: false,
  countSubtasks: false,
  countChats: true,
  reviewFailures: "day",
  showTaskSessions: false,
  sidebarBacklog: true,
  sidebarBacklogAccepted: false,
  workTrail: "full",
  commentOnClose: "ask",
  taskItemTitle: true,
  workOnCards: true,
  workInPalette: true,
  workInUsage: true,
  warnDuplicatePrompt: true,
  embeddedDaemonHint: true,
  closeDaemon: "ask",
  showModelBenchmarks: true,
  workItemShortTitles: true,
  workItemBlockedTags: "blocked, bloqueado, bloqueada, impedido, impedida",
  // Segue o idioma do sistema: na primeira abertura o app já fala português onde o sistema fala.
  language: "system",
  agent: "claude_code",
  autonomy: "full",
  defaultModels: {},
  claudeAccount: "",
  coordinatorPreset: DEFAULT_COORDINATOR,
  delegateMode: "none",
  delegateIsolated: false,
  chatIsolated: false,
  delegateOptionsOpen: false,
};

export function isOneOf<T extends string>(values: readonly T[], value: unknown): value is T {
  return (values as readonly unknown[]).includes(value);
}

function oneOf<T extends string>(values: readonly T[], value: unknown, fallback: T): T {
  return isOneOf(values, value) ? value : fallback;
}

function bool(value: unknown, fallback: boolean): boolean {
  return typeof value === "boolean" ? value : fallback;
}

function readValue(key: string): unknown {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null");
  } catch {
    return null;
  }
}

/**
 * O nome de uma fonte instalada como o CSS o recebe: letras, números, espaço, ponto, hífen e sublinhado, até
 * [`MAX_FONT_NAME`]. O resto vira vazio: o nome vai entre aspas numa variável do CSS (`INSTALLED_FONTS`).
 */
export function fontName(value: unknown): string {
  if (typeof value !== "string") return "";
  const name = value.trim().replace(/\s+/g, " ");
  return name.length <= MAX_FONT_NAME && /^[\p{L}\p{N} ._-]*$/u.test(name) ? name : "";
}

export function loadUserSettings(): UserSettings {
  const saved = readValue(KEY);
  const values = saved && typeof saved === "object" && !Array.isArray(saved)
    ? (saved as Partial<Record<keyof UserSettings, unknown>>)
    : { agent: readValue("av.agent"), autonomy: readValue("av.autonomy") };
  return parseUserSettings(values);
}

export function parseUserSettings(values: Partial<Record<keyof UserSettings, unknown>>): UserSettings {
  const d = DEFAULT_SETTINGS;

  return {
    language: oneOf(LANGUAGES, values.language, d.language),
    glassTransparency: oneOf(GLASS_LEVELS, values.glassTransparency, d.glassTransparency),
    glassBlur: oneOf(GLASS_LEVELS, values.glassBlur, d.glassBlur),
    glassShine: oneOf(GLASS_LEVELS, values.glassShine, d.glassShine),
    glassDepth: oneOf(GLASS_LEVELS, values.glassDepth, d.glassDepth),
    glassBackdrop: oneOf(GLASS_BACKDROPS, values.glassBackdrop, d.glassBackdrop),
    theme: oneOf(THEMES, values.theme, d.theme),
    preset: isPresetTheme(values.preset) ? values.preset : d.preset,
    myThemes: readMyThemes(values.myThemes),
    codeColors: isPaletteChoice(values.codeColors) ? values.codeColors : d.codeColors,
    terminalColors: isPaletteChoice(values.terminalColors) ? values.terminalColors : d.terminalColors,
    chartColors: isChartChoice(values.chartColors) ? values.chartColors : d.chartColors,
    appIcon: isPackageItem(values.appIcon) ? values.appIcon : d.appIcon,
    titleFontName: fontName(values.titleFontName),
    titleFont: oneOf(TITLE_FONTS, values.titleFont, d.titleFont),
    figureFontName: fontName(values.figureFontName),
    figureFont: oneOf(FIGURE_FONTS, values.figureFont, d.figureFont),
    uiFont: oneOf(UI_FONTS, values.uiFont, d.uiFont),
    uiFontName: fontName(values.uiFontName),
    textFont: oneOf(TEXT_FONTS, values.textFont, d.textFont),
    textFontName: fontName(values.textFontName),
    codeFont: oneOf(CODE_FONTS, values.codeFont, d.codeFont),
    codeFontName: fontName(values.codeFontName),
    accent: oneOf(ACCENTS, values.accent, d.accent),
    accentPlaces: Array.isArray(values.accentPlaces)
      ? ACCENT_PLACES.filter((place) => (values.accentPlaces as unknown[]).includes(place))
      : d.accentPlaces,
    mainSurface: oneOf(MAIN_SURFACES, values.mainSurface, d.mainSurface),
    mainSurfaceColor: hexColor(values.mainSurfaceColor) || d.mainSurfaceColor,
    shape: oneOf(SHAPES, values.shape, d.shape),
    fontSize: oneOf(FONT_SIZES, values.fontSize, d.fontSize),
    detailLayout: readDetailLayout(values.detailLayout),
    detailWidth: typeof values.detailWidth === "number" && Number.isFinite(values.detailWidth) ? detailWidth(values.detailWidth) : d.detailWidth,
    detailDensity: oneOf(["inherit", ...DENSITIES] as const, values.detailDensity, d.detailDensity),
    planOpen: bool(values.planOpen, d.planOpen),
    commandOutput: bool(values.commandOutput, d.commandOutput),
    companion: readMascot(values.companion, values.liveSkin) ?? oneOf(COMPANIONS, values.companion, d.companion),
    companionPool: Array.isArray(values.companionPool) ? [...new Set(values.companionPool.flatMap((value) => readMascot(value, values.liveSkin) ?? []))] : d.companionPool,
    companionEvery: oneOf(COMPANION_EVERY, values.companionEvery, d.companionEvery),
    cliMascots: readCliMascots(values),
    detailsOpen: bool(values.detailsOpen, bool(readValue("av.layout.chatDetails"), d.detailsOpen)),
    detailIdentity: bool(values.detailIdentity, d.detailIdentity),
    detailModelId: bool(values.detailModelId, d.detailModelId),
    detailFullPath: bool(values.detailFullPath, d.detailFullPath),
    detailMeter: bool(values.detailMeter, d.detailMeter),
    detailTokens: bool(values.detailTokens, d.detailTokens),
    detailStopped: bool(values.detailStopped, d.detailStopped),
    detailActiveFirst: bool(values.detailActiveFirst, d.detailActiveFirst),
    detailExpand: bool(values.detailExpand, d.detailExpand),
    detailRemember: bool(values.detailRemember, d.detailRemember),
    detailMotion: bool(values.detailMotion, d.detailMotion),
    density: oneOf(DENSITIES, values.density, d.density),
    panes: oneOf(PANES, values.panes, d.panes),
    paneGap: oneOf(PANE_GAPS, values.paneGap, d.paneGap),
    radius: oneOf(RADII, values.radius, d.radius),
    reduceMotion: oneOf(MOTIONS, values.reduceMotion, d.reduceMotion),
    textAnimation: oneOf(TEXT_ANIMATIONS, values.textAnimation, d.textAnimation),
    textCaret: bool(values.textCaret, d.textCaret),
    cliIdentity: oneOf(CLI_IDENTITIES, values.cliIdentity, d.cliIdentity),
    agentFaces: bool(values.agentFaces, d.agentFaces),
    faceStatusRing: bool(values.faceStatusRing, d.faceStatusRing),
    cliFaces: readCliFaces(values.cliFaces),
    toolGroups: oneOf(TOOL_GROUPS, values.toolGroups, d.toolGroups),
    toolImages: oneOf(TOOL_IMAGES, values.toolImages, d.toolImages),
    toolImageSize: oneOf(TOOL_IMAGE_SIZES, values.toolImageSize, d.toolImageSize),
    pluginNav: values.pluginNav && typeof values.pluginNav === "object" && !Array.isArray(values.pluginNav)
      ? Object.fromEntries(Object.entries(values.pluginNav).filter(([, on]) => typeof on === "boolean"))
      : d.pluginNav,
    toolDiffs: oneOf(TOOL_DIFFS, values.toolDiffs, d.toolDiffs),
    conversationIndex: oneOf(CONVERSATION_INDEX, values.conversationIndex, d.conversationIndex),
    quoteSelection: bool(values.quoteSelection, d.quoteSelection),
    // Até a 0.39.0 era só ligado ou desligado.
    mcpApps: values.mcpApps === false ? "off" : oneOf(MCP_APPS, values.mcpApps, d.mcpApps),
    nativeBrowser: bool(values.nativeBrowser, d.nativeBrowser),
    browserSearch: oneOf(BROWSER_SEARCHES, values.browserSearch, d.browserSearch),
    browserLinks: oneOf(BROWSER_LINKS, values.browserLinks, d.browserLinks),
    browserTabs: oneOf(BROWSER_TABS, values.browserTabs, d.browserTabs),
    browserFollow: bool(values.browserFollow, d.browserFollow),
    browserPresence: bool(values.browserPresence, d.browserPresence),
    newMessagesLine: bool(values.newMessagesLine, d.newMessagesLine),
    subtaskOpen: oneOf(SUBTASK_OPENS, values.subtaskOpen, d.subtaskOpen),
    subtaskWidth: typeof values.subtaskWidth === "number" && Number.isFinite(values.subtaskWidth) ? subtaskWidth(values.subtaskWidth) : d.subtaskWidth,
    voiceInput: bool(values.voiceInput, d.voiceInput),
    voiceModel: typeof values.voiceModel === "string" && /^([\w-]+\/.{0,100})?$/.test(values.voiceModel) ? values.voiceModel : d.voiceModel,
    voiceLanguage: oneOf(["pt", "en", "es", "it", "auto"] as const, values.voiceLanguage, d.voiceLanguage),
    voiceClean: bool(values.voiceClean, d.voiceClean),
    messageDuringTurn: oneOf(MESSAGES_DURING_TURN, values.messageDuringTurn, d.messageDuringTurn),
    transcriptLevel: oneOf(TRANSCRIPT_LEVELS, values.transcriptLevel, d.transcriptLevel),
    codeFontSize: oneOf(CODE_FONT_SIZES, values.codeFontSize, d.codeFontSize),
    commandResults: oneOf(COMMAND_RESULTS, values.commandResults, d.commandResults),
    commandResultsWhen: oneOf(COMMAND_RESULTS_WHEN, values.commandResultsWhen, d.commandResultsWhen),
    openTerminalOnRun: bool(values.openTerminalOnRun, d.openTerminalOnRun),
    terminalFullBleed: bool(values.terminalFullBleed, d.terminalFullBleed),
    terminalGpu: bool(values.terminalGpu, d.terminalGpu),
    serviceLogColors: bool(values.serviceLogColors, d.serviceLogColors),
    serviceLogCompact: bool(values.serviceLogCompact, d.serviceLogCompact),
    serviceUsage: bool(values.serviceUsage, d.serviceUsage),
    activityIndicator: oneOf(ACTIVITY_INDICATORS, values.activityIndicator, d.activityIndicator),
    sessionMaxAge: oneOf(SESSION_AGES, values.sessionMaxAge, d.sessionMaxAge),
    taskTimeout: oneOf(TASK_TIMEOUTS, values.taskTimeout, d.taskTimeout),
    startupSeconds: oneOf(STARTUP_SECONDS, values.startupSeconds, d.startupSeconds),
    stallMinutes: oneOf(STALL_MINUTES, values.stallMinutes, d.stallMinutes),
    liveSessionMinutes: oneOf(LIVE_SESSION_MINUTES, values.liveSessionMinutes, d.liveSessionMinutes),
    limitWarnPercent: oneOf(LIMIT_WARN_PERCENTS, values.limitWarnPercent, d.limitWarnPercent),
    summaryTime: oneOf(SUMMARY_TIMES, values.summaryTime, d.summaryTime),
    sessionDetails: oneOf(SESSION_DETAILS, values.sessionDetails, d.sessionDetails),
    sessionActivity: oneOf(SESSION_ACTIVITY, values.sessionActivity, d.sessionActivity),
    commsPendingDays: oneOf(COMMS_PENDING_DAYS, values.commsPendingDays, d.commsPendingDays),
    commsShowInferred: bool(values.commsShowInferred, d.commsShowInferred),
    repoStatusRefreshMinutes: REPO_STATUS_REFRESH_MINUTES.find((m) => m === values.repoStatusRefreshMinutes) ?? d.repoStatusRefreshMinutes,
    closeToTray: bool(values.closeToTray, d.closeToTray),
    helpBot: bool(values.helpBot, d.helpBot),
    toolWindowStripes: bool(values.toolWindowStripes, d.toolWindowStripes),
    stripePlaces: readPlaces(values.stripePlaces),
    workbenchTabs: bool(values.workbenchTabs, d.workbenchTabs),
    tabGroupStyle: oneOf(TAB_GROUP_STYLES, values.tabGroupStyle, d.tabGroupStyle),
    tabGroupLine: oneOf(TAB_GROUP_LINES, values.tabGroupLine, d.tabGroupLine),
    tabGroupActive: oneOf(TAB_GROUP_ACTIVES, values.tabGroupActive, d.tabGroupActive),
    notifications: bool(values.notifications, d.notifications),
    notifyCompleted: bool(values.notifyCompleted, d.notifyCompleted),
    notifyFailed: bool(values.notifyFailed, d.notifyFailed),
    notifyCancelled: bool(values.notifyCancelled, d.notifyCancelled),
    notifyReview: bool(values.notifyReview, d.notifyReview),
    notifyApproval: bool(values.notifyApproval, d.notifyApproval),
    notifySubtasks: bool(values.notifySubtasks, d.notifySubtasks),
    notifyJobs: bool(values.notifyJobs, d.notifyJobs),
    notifyWorkItems: bool(values.notifyWorkItems, d.notifyWorkItems),
    notifyChannel: oneOf(NOTIFY_CHANNELS, values.notifyChannel, d.notifyChannel),
    notifySound: bool(values.notifySound, d.notifySound),
    costAlertUsd:
      typeof values.costAlertUsd === "number" && Number.isFinite(values.costAlertUsd) && values.costAlertUsd > 0
        ? values.costAlertUsd
        : d.costAlertUsd,
    costDisplay: oneOf(COST_DISPLAYS, values.costDisplay, d.costDisplay),
    openFiles: bool(values.openFiles, d.openFiles),
    editFiles: bool(values.editFiles, d.editFiles),
    markdownPreview: bool(values.markdownPreview, d.markdownPreview),
    editorSplit: oneOf(EDITOR_SPLITS, values.editorSplit, d.editorSplit),
    keyboardShortcuts: typeof values.keyboardShortcuts === "boolean" ? values.keyboardShortcuts : d.keyboardShortcuts,
    keymap: readKeymap(values.keymap),
    titleCounts: bool(values.titleCounts, d.titleCounts),
    showCostToday: bool(values.showCostToday, d.showCostToday),
    showActivityButton: bool(values.showActivityButton, d.showActivityButton),
    updateCheck: bool(values.updateCheck, d.updateCheck),
    storeCheck: bool(values.storeCheck, d.storeCheck),
    storeAutoUpdate: bool(values.storeAutoUpdate, d.storeAutoUpdate),
    updateNews: bool(values.updateNews, d.updateNews),
    liveJobs: bool(values.liveJobs, d.liveJobs),
    liveSkin: isPackageItem(values.liveSkin) || (typeof values.liveSkin === "string" && /^[a-z0-9-]{1,40}$/.test(values.liveSkin)) ? values.liveSkin : d.liveSkin,
    sidebarDensity: oneOf(DENSITIES, values.sidebarDensity, d.sidebarDensity),
    sidebarTitleLines: oneOf(["1", "2"] as const, values.sidebarTitleLines, d.sidebarTitleLines),
    sidebarDates: oneOf(["relative", "full", "hidden"] as const, values.sidebarDates, d.sidebarDates),
    sidebarFolders: bool(values.sidebarFolders, d.sidebarFolders),
    sidebarGit: bool(values.sidebarGit, d.sidebarGit),
    sidebarFilters: bool(values.sidebarFilters, d.sidebarFilters),
    sidebarJobs: bool(values.sidebarJobs, d.sidebarJobs),
    boardTreeCost: bool(values.boardTreeCost, d.boardTreeCost),
    boardSubtasks: bool(values.boardSubtasks, d.boardSubtasks),
    boardSprint: bool(values.boardSprint, d.boardSprint),
    countSubtasks: bool(values.countSubtasks, d.countSubtasks),
    countChats: bool(values.countChats, d.countChats),
    reviewFailures: oneOf(REVIEW_FAILURES, values.reviewFailures, d.reviewFailures),
    showTaskSessions: bool(values.showTaskSessions, d.showTaskSessions),
    sidebarBacklog: bool(values.sidebarBacklog, d.sidebarBacklog),
    sidebarBacklogAccepted: bool(values.sidebarBacklogAccepted, d.sidebarBacklogAccepted),
    workTrail: oneOf(WORK_TRAILS, values.workTrail, d.workTrail),
    commentOnClose: oneOf(COMMENT_ON_CLOSE, values.commentOnClose, d.commentOnClose),
    taskItemTitle: bool(values.taskItemTitle, d.taskItemTitle),
    workOnCards: bool(values.workOnCards, d.workOnCards),
    workInPalette: bool(values.workInPalette, d.workInPalette),
    workInUsage: bool(values.workInUsage, d.workInUsage),
    warnDuplicatePrompt: bool(values.warnDuplicatePrompt, d.warnDuplicatePrompt),
    embeddedDaemonHint: bool(values.embeddedDaemonHint, d.embeddedDaemonHint),
    closeDaemon: oneOf(CLOSE_DAEMONS, values.closeDaemon, d.closeDaemon),
    showModelBenchmarks: bool(values.showModelBenchmarks, d.showModelBenchmarks),
    workItemShortTitles: bool(values.workItemShortTitles, d.workItemShortTitles),
    fileAssociations: typeof values.fileAssociations === "string" ? values.fileAssociations : d.fileAssociations,
    workItemBlockedTags: typeof values.workItemBlockedTags === "string" ? values.workItemBlockedTags : d.workItemBlockedTags,
    agent: isAgentKind(values.agent) ? values.agent : d.agent,
    autonomy: values.autonomy === "read_only" ? "read_only" : d.autonomy,
    defaultModels: readModels(values.defaultModels),
    delegateMode: oneOf(DELEGATE_MODE_DEFAULTS, values.delegateMode, d.delegateMode),
    delegateIsolated: bool(values.delegateIsolated, d.delegateIsolated),
    chatIsolated: bool(values.chatIsolated, d.chatIsolated),
    delegateOptionsOpen: bool(values.delegateOptionsOpen, d.delegateOptionsOpen),
    coordinatorPreset: isPresetChoice(values.coordinatorPreset) ? values.coordinatorPreset : d.coordinatorPreset,
    claudeAccount: typeof values.claudeAccount === "string" && values.claudeAccount.length <= 120 ? values.claudeAccount : d.claudeAccount,
  };
}

function readModels(value: unknown): Partial<Record<AgentKind, string>> {
  if (!value || typeof value !== "object" || Array.isArray(value)) return {};
  const out: Partial<Record<AgentKind, string>> = {};
  for (const [agent, model] of Object.entries(value)) {
    if (isAgentKind(agent) && typeof model === "string" && model.trim() && model.length <= 120) out[agent] = model.trim();
  }
  return out;
}

/** O mascote gravado, com os que foram para a loja no endereço de agora. `undefined` num que não existe. */
function readMascot(value: unknown, skin: unknown): Mascot | undefined {
  if (isPackageItem(value) || isOneOf(MASCOTS, value)) return value;
  if (!isOneOf(MOVED_MASCOTS, value)) return undefined;
  // No visual Pixel art, ele aparecia em pixel art: na loja, esse desenho é outro item do mesmo pacote.
  return `pkg:${value}-mascot/${value}${skin === "pixel" ? "-pixel" : ""}`;
}

function readCliMascots({ cliMascots, companion, liveSkin, mascotsFrom }: Partial<Record<string, unknown>>): CliMascots {
  const saved = cliMascots && typeof cliMascots === "object" && !Array.isArray(cliMascots) ? Object.entries(cliMascots) : [];
  const chosen = Object.fromEntries(saved.flatMap(([agent, value]) => {
    const mascot = readMascot(value, liveSkin);
    return isAgentKind(agent) && mascot ? [[agent, mascot]] : [];
  }));
  // Quem já usava Um por CLI continua com os mesmos. Depois da primeira gravação, vale só o que está escolhido.
  if (companion !== "cli" || mascotsFrom === MASCOTS_FROM) return chosen;
  const team = liveSkin === "pixel" ? Object.fromEntries(Object.entries(MOVED_TEAM).map(([agent, mascot]) => [agent, `${mascot}-pixel`])) : MOVED_TEAM;
  return { ...team, ...chosen };
}

/** Só avatares bem formados; o que o app não conhece (arte de outra versão) cai no padrão ao mostrar (`shownAvatar`). */
function readCliFaces(value: unknown): Partial<Record<AgentKind, Avatar>> {
  if (!value || typeof value !== "object" || Array.isArray(value)) return {};
  const out: Partial<Record<AgentKind, Avatar>> = {};
  const text = (v: unknown) => typeof v === "string" && v.length > 0 && v.length <= 80;
  for (const [agent, raw] of Object.entries(value)) {
    if (!isAgentKind(agent) || !raw || typeof raw !== "object") continue;
    const face = raw as Record<string, unknown>;
    if ((face.kind === "art" || face.kind === "image") && text(face.id)) out[agent] = { kind: face.kind, id: face.id as string };
    else if (face.kind === "icon" && text(face.icon) && text(face.color)) {
      out[agent] = { kind: "icon", icon: face.icon as string, color: face.color as string };
    }
  }
  return out;
}

/** Gravado junto das preferências: os mascotes delas já são os da loja. */
export const MASCOTS_FROM = "store";
/** Os padrões de execução moram no daemon (ADR 0065, `lib/run-choice.ts`). */
export const RUN_KEYS = ["agent", "defaultModels", "claudeAccount"] as const satisfies readonly (keyof UserSettings)[];
/** Campos que ficam só na cópia local desta origem (ADR 0127). Campo novo fora desta lista é compartilhado. */
export const LOCAL_KEYS = ["detailsOpen", "planOpen", "detailWidth", "subtaskWidth", "terminalGpu"] as const satisfies readonly (keyof UserSettings)[];
export type LocalSettingKey = (typeof LOCAL_KEYS)[number];
export type RunSettingKey = (typeof RUN_KEYS)[number];
export type SharedSettingKey = Exclude<keyof UserSettings, LocalSettingKey | RunSettingKey>;
const NOT_SHARED = new Set<string>([...RUN_KEYS, ...LOCAL_KEYS]);
/** Todos os campos conhecidos que o daemon guarda para todas as janelas; derivado dos padrões para um campo novo nascer compartilhado. */
export const SHARED_KEYS = (Object.keys(DEFAULT_SETTINGS) as (keyof UserSettings)[]).filter((key): key is SharedSettingKey => !NOT_SHARED.has(key));
export const isLocalSettingKey = (key: string): key is LocalSettingKey => (LOCAL_KEYS as readonly string[]).includes(key);
export const isSharedSettingKey = (key: string): key is SharedSettingKey => (SHARED_KEYS as readonly string[]).includes(key);

export function saveUserSettings(settings: UserSettings) {
  const next: Record<string, unknown> = { ...settings, mascotsFrom: MASCOTS_FROM };
  for (const key of RUN_KEYS) delete next[key];
  localStorage.setItem(KEY, JSON.stringify(next));
}

/** Atributo do `<html>` de cada preferência de aparência; `public/appearance.js` repete a lista. */
export const APPEARANCE = {
  "data-av-glass-transparency": "glassTransparency",
  "data-av-glass-blur": "glassBlur",
  "data-av-glass-shine": "glassShine",
  "data-av-glass-depth": "glassDepth",
  "data-av-glass-backdrop": "glassBackdrop",
  "data-av-theme": "theme",
  "data-av-preset": "preset",
  "data-av-title-font": "titleFont",
  "data-av-figure-font": "figureFont",
  "data-av-ui-font": "uiFont",
  "data-av-text-font": "textFont",
  "data-av-code-font": "codeFont",
  "data-av-accent": "accent",
  "data-av-accent-places": "accentPlaces",
  "data-av-main-surface": "mainSurface",
  "data-av-shape": "shape",
  "data-av-font-size": "fontSize",
  "data-av-density": "density",
  "data-av-panes": "panes",
  "data-av-pane-gap": "paneGap",
  "data-av-radius": "radius",
  "data-av-motion": "reduceMotion",
  "data-av-code-size": "codeFontSize",
  "data-av-text-motion": "textAnimation",
} as const satisfies Record<`data-av-${string}`, keyof UserSettings>;

/** Variável do `<html>` com o nome de cada fonte instalada, entre aspas; `public/appearance.js` repete a lista. */
export const INSTALLED_FONTS = {
  "--av-installed-title": "titleFontName",
  "--av-installed-figure": "figureFontName",
  "--av-installed-ui": "uiFontName",
  "--av-installed-text": "textFontName",
  "--av-installed-code": "codeFontName",
} as const satisfies Record<`--av-installed-${string}`, keyof UserSettings>;

export const FONT_ROLES = ["title", "figure", "ui", "text", "code"] as const;

export function applyAppearance(root: HTMLElement, settings: UserSettings) {
  for (const [name, key] of Object.entries(APPEARANCE)) {
    // Lista vira palavras separadas por espaço, para o CSS achar cada uma com `~=`.
    const value: string | readonly string[] = settings[key];
    root.setAttribute(name, typeof value === "string" ? value : value.join(" "));
  }
  for (const role of FONT_ROLES) {
    root.style.setProperty(`--av-choice-${role}`, `var(--av-family-${settings[`${role}Font`]})`);
  }
  for (const [name, key] of Object.entries(INSTALLED_FONTS)) {
    const font = fontName(settings[key]);
    if (font) root.style.setProperty(name, `"${font}"`);
    else root.style.removeProperty(name);
  }
  const mainBg = settings.mainSurface === "custom" ? hexColor(settings.mainSurfaceColor) : "";
  if (mainBg) {
    root.setAttribute("data-av-main-tone", surfaceTone(mainBg));
    root.style.setProperty("--av-main-bg", mainBg);
  } else {
    root.removeAttribute("data-av-main-tone");
    root.style.removeProperty("--av-main-bg");
  }
  return () => {
    Object.keys(APPEARANCE).forEach((name) => root.removeAttribute(name));
    FONT_ROLES.forEach((role) => root.style.removeProperty(`--av-choice-${role}`));
    Object.keys(INSTALLED_FONTS).forEach((name) => root.style.removeProperty(name));
    root.removeAttribute("data-av-main-tone");
    root.style.removeProperty("--av-main-bg");
  };
}
