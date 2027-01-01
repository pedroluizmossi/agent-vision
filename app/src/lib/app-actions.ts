import { canRunService, type ServiceAction } from "./services";
import { isTarget } from "./action-target";
import {
  ArrowDownIcon,
  ArrowLeftIcon,
  ArrowRightIcon,
  ListIcon,
  ArrowUpIcon,
  NetworkIcon,
  ActivityIcon,
  HammerIcon,
  PlayIcon,
  SquareIcon,
  RotateCwIcon,
  PencilIcon,
  BellIcon,
  BellOffIcon,
  BookOpenIcon,
  BotIcon,
  BotMessageSquareIcon,
  CalendarClockIcon,
  CalendarPlusIcon,
  ChartColumnIcon,
  CircleHelpIcon,
  ClipboardListIcon,
  DownloadIcon,
  FileDiffIcon,
  HistoryIcon,
  HouseIcon,
  KeyboardIcon,
  LinkIcon,
  MessageSquareIcon,
  MessageSquarePlusIcon,
  MicIcon,
  MessagesSquareIcon,
  SendIcon,
  OctagonXIcon,
  PanelBottomIcon,
  PanelLeftIcon,
  PanelsTopLeftIcon,
  PinIcon,
  PlusIcon,
  PuzzleIcon,
  RadioIcon,
  RotateCcwIcon,
  SaveIcon,
  SearchIcon,
  ServerIcon,
  SettingsIcon,
  SparklesIcon,
  SquareKanbanIcon,
  TableIcon,
  WandSparklesIcon,
  XIcon,
  WorkflowIcon,
  ZoomInIcon,
  ZoomOutIcon,
  StoreIcon,
} from "lucide-react";
import { CrowIcon } from "@/components/CrowIcon";
import { setTriageOpen } from "@/lib/worktree-triage";
import { dndUntil, nextMorning, setDnd } from "@/lib/dnd";
import { defineActions, runAction, type ActionContext, type ActionDef } from "@/lib/actions";
import { panel } from "@/lib/bottom-panel";
import { TERMINAL_SCOPE, terminalAt } from "@/lib/terminal-target";
import { toolWindows } from "@/lib/tool-windows";
import { FILES_SCOPE } from "@/lib/task-workspace";
import { TASK_ACTIONS } from "@/lib/actions/tasks";
import { SESSION_ACTIONS } from "@/lib/actions/sessions";
import { PROJECT_ACTIONS, projectOfTarget } from "@/lib/actions/projects";
import { SCHEDULE_ACTIONS } from "@/lib/actions/schedules";
import { BOT_ACTIONS } from "@/lib/actions/bots";
import { PLANNED_ACTIONS } from "@/lib/actions/planned";
import { WORK_ITEM_ACTIONS } from "@/lib/actions/work-items";
import { LINK_ACTIONS } from "@/lib/actions/links";
import { CONNECTION_ACTIONS } from "@/lib/actions/connections";
import { SKILL_ACTIONS } from "@/lib/actions/skills";
import { PACKAGE_ACTIONS } from "@/lib/actions/packages";
import { PLUGIN_ACTIONS } from "@/lib/actions/plugins";
import { API_TOKEN_ACTIONS } from "@/lib/actions/api-tokens";
import { SERVICE_ACTIONS } from "@/lib/actions/services";
import { PRESET_ACTIONS } from "@/lib/actions/presets";
import { CLI_LINK_ACTIONS } from "@/lib/actions/cli-links";
import { JOB_ACTIONS } from "@/lib/actions/jobs";

/** O evento que `conversation.stop` manda ao campo da conversa em foco (`Composer` escuta). */
export const STOP_EVENT = "av:conversation-stop";
/** O atalho de modo no campo da conversa; o `Composer` em foco troca a autonomia da próxima mensagem. */
export const MODE_EVENT = "av:conversation-mode";

const go = (id: string, to: string, def: Omit<ActionDef, "id" | "category" | "run">): ActionDef => ({
  id,
  category: "go",
  run: (ctx) => ctx.navigate(to),
  ...def,
});

function serviceHandler(action: ServiceAction): ActionDef["forTarget"] {
  return (payload) => {
    if (!isTarget(payload, "service") || !payload.source) return;
    const { service, busy, perform } = payload.source;
    return {
      enabled: () => service.id === payload.id && canRunService(service, action, busy),
      run: () => perform(action),
    };
  };
}

const botPayload = ({ payload, params }: ActionContext) => {
  if (payload !== undefined && !isTarget(payload, "bot")) return payload;
  const botId = payload?.id ?? params.botId;
  return botId ? { botId } : undefined;
};

// Diálogos também recebem preenchimentos de projeto ou agendamento, sem o discriminante de um alvo.
const acceptsBot = ({ payload }: ActionContext) => payload === undefined || isTarget(payload, "bot")
  || (!!payload && typeof payload === "object" && !("kind" in payload));

/** Ações do app; as do quadro só valem com ele montado (`Board` registra quem trata). */
export const APP_ACTIONS: ActionDef[] = [
  go("go.home", "/", { title: "palette.home", description: "shortcuts.home", icon: HouseIcon, keys: ["g h"] }),
  go("go.orchestration", "/orchestration", { title: "orch.title", icon: NetworkIcon, keywords: ["planos", "agents", "plans", "assistente"] }),
  go("go.board", "/board", { title: "palette.board", description: "shortcuts.board", icon: SquareKanbanIcon, keys: ["g b"] }),
  go("go.table", "/tasks", { title: "table.title", icon: TableIcon, keywords: ["tasks", "tarefas", "lista", "table"] }),
  go("go.live", "/live", { title: "nav.live", icon: RadioIcon, keywords: ["live", "ao vivo", "mural"] }),
  go("go.usage", "/usage", { title: "nav.usage", icon: ChartColumnIcon, keywords: ["cost", "custo", "usage"] }),
  go("go.bots", "/bots", { title: "bots.action.open", icon: BotMessageSquareIcon, keywords: ["bots", "robôs", "automação", "automation"] }),
  go("go.links", "/links", { title: "links.action.open", icon: LinkIcon, keywords: ["links", "vínculos", "projetos", "bots"] }),
  go("go.schedules", "/schedules", {
    title: "schedules.action.open",
    icon: CalendarClockIcon,
    keywords: ["schedule", "agenda", "agendamentos", "cron", "recorrência", "recurring"],
  }),
  go("go.workflows", "/workflows", {
    title: "workflows.open",
    icon: WorkflowIcon,
    keywords: ["workflow", "workflows", "fluxo", "automação", "automation", "passos", "steps"],
  }),
  {
    // Só com a tela de workflows aberta: é ela que mostra o diálogo.
    id: "workflows.new",
    title: "workflows.new",
    icon: WorkflowIcon,
    category: "tasks",
    keywords: ["workflow", "fluxo", "novo", "new"],
  },
  {
    // Só com o editor de um workflow aberto e com mudança por salvar.
    id: "workflows.save",
    title: "workflows.saveAction",
    category: "tasks",
    keys: ["mod+s"],
    allowIn: ["input", "editor"],
  },
  go("go.store", "/store", { title: "store.action.open", icon: StoreIcon, keywords: ["store", "loja", "temas", "themes", "mascotes", "visuais", "marketplace"] }),
  go("go.sessions", "/sessions", { title: "palette.sessions", description: "shortcuts.sessions", icon: HistoryIcon, keys: ["g s"] }),
  {
    // O chat como porta de entrada, na tela principal; a pasta começa no projeto da rota, quando ela diz qual é.
    id: "go.newChat",
    title: "chat.new",
    description: "shortcuts.newChat",
    icon: MessageSquarePlusIcon,
    category: "go",
    keywords: ["chat", "conversa", "conversation", "nova", "new", "claude"],
    keys: ["c", "mod+shift+o"],
    run: (ctx) => {
      const id = projectOfTarget(ctx)?.id ?? ctx.params.projectId;
      ctx.navigate("/chat", id ? { project: id } : undefined);
    },
  },
  {
    id: "go.projectConversation",
    title: "projectConversation.action",
    icon: MessagesSquareIcon,
    category: "go",
    keywords: ["conversation", "conversa", "coordinator", "coordenador", "chat", "project", "projeto"],
    // Vale onde a rota diz o projeto (a página dele, o quadro dele).
    enabled: (ctx) => !!ctx.params.projectId,
    run: (ctx) => ctx.navigate(`/projects/${ctx.params.projectId}/conversation`),
  },
  {
    id: "palette.open",
    title: "shortcuts.palette",
    icon: SearchIcon,
    category: "help",
    keys: ["mod+k"],
    always: true,
    allowIn: ["input"],
    palette: false,
  },
  ...([["hour", BellOffIcon], ["morning", BellOffIcon], ["off", BellIcon]] as const).map(([until, icon]): ActionDef => ({
    id: `app.dnd.${until}`,
    title: `dnd.${until}`,
    icon,
    category: "view",
    keywords: ["não perturbe", "do not disturb", "silenciar", "mute", "notificações", "notifications"],
    visible: () => until !== "off" || dndUntil() != null,
    run: () => setDnd(until === "off" ? null : until === "hour" ? Date.now() + 3_600_000 : nextMorning(Date.now())),
  })),
  {
    id: "help.docs",
    title: "docs.title",
    icon: BookOpenIcon,
    category: "help",
    keywords: ["docs", "ajuda", "guia", "manual", "help", "por dentro"],
  },
  {
    id: "help.news",
    title: "news.action",
    description: "news.description",
    icon: SparklesIcon,
    category: "help",
    keywords: ["changelog", "novidades", "versão", "version", "release", "notas", "what's new", "sobre", "about"],
  },
  {
    id: "help.update",
    title: "news.check",
    description: "news.checkDescription",
    icon: DownloadIcon,
    category: "help",
    keywords: ["atualizar", "atualização", "update", "upgrade", "versão nova", "new version"],
  },
  {
    id: "help.setup",
    title: "setup.action",
    description: "setup.actionDescription",
    icon: WandSparklesIcon,
    category: "help",
    keywords: ["setup", "onboarding", "assistente", "configurar", "wizard", "primeiros passos", "idioma", "language", "tema", "theme"],
  },
  {
    id: "help.shortcuts",
    title: "palette.shortcuts",
    description: "shortcuts.shortcuts",
    icon: KeyboardIcon,
    category: "help",
    keywords: ["keyboard", "hotkeys", "teclado"],
    keys: ["?"],
  },
  {
    id: "tasks.delegate",
    title: "palette.delegate",
    description: "shortcuts.delegate",
    icon: PlusIcon,
    category: "tasks",
    keywords: ["new", "nova", "task"],
    keys: ["n"],
  },
  {
    id: "tasks.stopAll",
    title: "stopAll.title",
    icon: OctagonXIcon,
    category: "tasks",
    keywords: ["stop", "parar", "cancel", "cancelar"],
  },
  { id: "tasks.presets", title: "presets.title", icon: BotIcon, category: "tasks", keywords: ["preset"] },
  {
    id: "bots.edit", title: "bots.action.edit", category: "tasks", icon: PencilIcon, contextual: true,
    menu: { kind: "bot", group: 0, order: 1 },
    visible: ({ payload }) => isTarget(payload, "bot"),
    run: (ctx) => runAction("bots.new", botPayload(ctx)),
  },
  {
    id: "bots.new",
    title: "bots.action.new",
    icon: BotIcon,
    category: "tasks",
    keywords: ["bot", "novo", "new", "criar", "create", "automação"],
  },
  {
    // Na tela de um bot, o diálogo já começa nele.
    id: "bots.run",
    menu: { kind: "bot", group: 0, order: 0, title: "bots.action.ask" },
    visible: acceptsBot,
    title: "bots.action.runPalette",
    icon: SendIcon,
    category: "tasks",
    keywords: ["bot", "pedir", "ask", "run", "rodar", "executar"],
    input: botPayload,
  },
  {
    // Na tela de um bot, o agendamento já começa com ele como alvo.
    id: "schedules.new",
    menu: { kind: "bot", group: 0, order: 2, title: "home.bots.newSchedule" },
    visible: acceptsBot,
    title: "schedules.action.new",
    icon: CalendarPlusIcon,
    category: "tasks",
    keywords: ["schedule", "agendar", "agenda", "cron", "recorrência", "todo dia", "daily"],
    input: botPayload,
  },
  {
    // Esc no campo da conversa para o turno, como no Claude Desktop. O formulário em foco trata (`Composer`):
    // só ele sabe devolver a fila à caixa. Sem turno rodando, a tecla segue para quem mais a use.
    id: "conversation.stop",
    title: "task.composer.stop",
    description: "shortcuts.conversationStop",
    category: "tasks",
    keys: ["escape"],
    scope: "conversation",
    allowIn: ["input"],
    palette: false,
    run: (ctx) => {
      const from = ctx.event?.target instanceof Element ? ctx.event.target : document.activeElement;
      const form = from?.closest("[data-conversation-stop]");
      if (!form) return false;
      form.dispatchEvent(new Event(STOP_EVENT));
      return true;
    },
  },
  // Tratadas pela conversa aberta (`ConversationNavigator`). Sem uma, as teclas seguem para quem mais as use.
  ...(
    [
      ["conversation.find", "conversationNav.find", ["mod+f"], SearchIcon, ["buscar", "procurar", "find", "search", "conversa"]],
      ["conversation.previous", "conversationNav.previous", ["alt+arrowup"], ArrowUpIcon, ["pedido", "anterior", "previous", "prompt"]],
      ["conversation.next", "conversationNav.next", ["alt+arrowdown"], ArrowDownIcon, ["pedido", "seguinte", "next", "prompt"]],
      ["conversation.pending", "conversationNav.pending", ["alt+p"], CircleHelpIcon, ["pergunta", "falha", "pendência", "question", "failure"]],
    ] as const
  ).map(([id, title, keys, icon, keywords]): ActionDef => ({
    id, title, icon, keys: [...keys], keywords: [...keywords], category: "tasks", allowIn: ["input"],
  })),
  {
    // Como o Shift+Tab do Claude Code, sem tirar do Shift+Tab a volta do foco: troca o modo da próxima mensagem.
    id: "conversation.cycleMode",
    title: "shortcuts.cycleMode",
    description: "shortcuts.cycleModeDescription",
    category: "tasks",
    keys: ["alt+m"],
    scope: "conversation",
    allowIn: ["input"],
    palette: false,
    run: (ctx) => {
      const from = ctx.event?.target instanceof Element ? ctx.event.target : document.activeElement;
      const form = from?.closest("[data-conversation-mode]");
      if (!form) return false;
      form.dispatchEvent(new Event(MODE_EVENT));
      return true;
    },
  },
  {
    // Tratada pela conversa aberta com o ditado ligado (`VoiceInput`).
    id: "conversation.dictate",
    title: "voice.action",
    description: "voice.actionDescription",
    icon: MicIcon,
    category: "tasks",
    keys: ["mod+shift+space"],
    keywords: ["voz", "voice", "microfone", "microphone", "ditar", "dictation", "falar"],
    allowIn: ["input"],
  },
  {
    id: "app.settings",
    title: "settings.title",
    icon: SettingsIcon,
    category: "view",
    keywords: ["preferences", "preferências"],
  },
  {
    id: "view.toggleSidebar",
    title: "palette.toggleSidebar",
    description: "shortcuts.toggleSidebar",
    icon: PanelLeftIcon,
    category: "view",
    keys: ["[", "alt+1"],
    run: () => toolWindows.toggle("projects", { focus: true }),
  },
  {
    id: "view.togglePanel",
    title: "panel.toggle",
    description: "shortcuts.togglePanel",
    icon: PanelBottomIcon,
    category: "view",
    keywords: ["terminal", "chat", "painel", "panel"],
    keys: ["mod+j", "alt+2"],
    // Do terminal ou de um campo dá para esconder o painel sem tirar o foco antes.
    allowIn: ["input", "editor", "terminal"],
    run: () => panel.toggle(),
  },
  {
    id: "view.newChat",
    title: "panel.newChatInPanel",
    icon: MessageSquareIcon,
    category: "view",
    keywords: ["chat", "conversa", "conversation"],
    run: () => panel.newChat(),
  },
  {
    id: "help.assistant",
    title: "help.palette",
    icon: SparklesIcon,
    category: "help",
    keywords: ["ajuda", "help", "assistente", "assistant", "pergunta", "question"],
    keys: ["alt+3"],
    allowIn: ["input", "editor", "terminal"],
    run: () => toolWindows.toggle("help", { focus: true }),
  },
  {
    id: "view.toggleServices",
    title: "services.toggle",
    icon: ServerIcon,
    category: "window",
    keywords: ["services", "serviços", "run", "rodar", "executar", "log"],
    keys: ["alt+4"],
    allowIn: ["input", "editor", "terminal"],
    run: () => toolWindows.toggle("services", { focus: true }),
  },
  {
    id: "view.toggleWorkItems",
    title: "workItems.toggle",
    icon: ClipboardListIcon,
    category: "window",
    keywords: ["work items", "azure", "boards", "issues", "sprint", "backlog", "itens"],
    keys: ["alt+5"],
    allowIn: ["input", "editor", "terminal"],
    run: () => toolWindows.toggle("workItems", { focus: true }),
  },
  {
    id: "view.toggleActivity",
    title: "activity.toggle",
    icon: ActivityIcon,
    category: "window",
    keywords: ["activity", "atividade", "jobs", "background", "segundo plano", "rodando", "running"],
    keys: ["alt+6"],
    allowIn: ["input", "editor", "terminal"],
    run: () => toolWindows.toggle("activity", { focus: true }),
  },
  {
    id: "view.toggleReview",
    title: "reviewQueue.toggle",
    icon: FileDiffIcon,
    category: "window",
    keywords: ["review", "revisão", "revisar", "merge", "mesclar", "diff", "conflito", "conflict"],
    keys: ["alt+7"],
    allowIn: ["input", "editor", "terminal"],
    run: () => toolWindows.toggle("review", { focus: true }),
  },
  {
    id: "view.openTriage",
    title: "triage.open",
    icon: CrowIcon,
    category: "window",
    keywords: ["coveiro", "gravedigger", "triagem", "triage", "worktree", "descartar", "discard", "limpar", "clean", "corvo", "crow"],
    // A janela Revisão é quem mostra a tela.
    run: () => {
      toolWindows.show("review", { focus: true });
      setTriageOpen(true);
    },
  },
  {
    id: "view.togglePluginWindow",
    title: "plugins.toggleWindow",
    icon: PuzzleIcon,
    category: "window",
  },
  {
    id: "view.togglePluginWindowLeft",
    title: "plugins.toggleWindowLeft",
    icon: PuzzleIcon,
    category: "window",
  },
  {
    id: "view.togglePluginWindowBottom",
    title: "plugins.toggleWindowBottom",
    icon: PuzzleIcon,
    category: "window",
  },
  {
    id: "window.hideAll",
    title: "toolWindow.hideAll",
    icon: PanelsTopLeftIcon,
    category: "window",
    keywords: ["janelas", "windows", "foco", "focus", "zen"],
    keys: ["mod+shift+f12"],
    allowIn: ["input", "editor", "terminal"],
    run: () => toolWindows.hideAll(),
  },
  {
    id: "window.hideActive",
    title: "toolWindow.hideActive",
    category: "window",
    keys: ["shift+escape"],
    allowIn: ["input", "editor", "terminal"],
    palette: false,
    enabled: (ctx) => ctx.scopes.some((scope) => scope.startsWith("tool:")),
    run: (ctx) => {
      const scope = ctx.scopes.find((s) => s.startsWith("tool:"));
      if (!scope) return false;
      toolWindows.hide(scope.slice("tool:".length));
    },
  },
  {
    id: "window.reset",
    title: "toolWindow.reset",
    icon: RotateCcwIcon,
    category: "window",
    keywords: ["layout", "janelas", "windows", "padrão", "default"],
    run: () => toolWindows.reset(),
  },
  {
    id: "tabs.close",
    title: "tabs.closeAction",
    icon: XIcon,
    category: "window",
    keywords: ["aba", "tab", "fechar", "close"],
    keys: ["alt+w"],
    allowIn: ["input", "editor", "terminal"],
  },
  {
    id: "tabs.next",
    title: "tabs.nextAction",
    icon: ArrowRightIcon,
    category: "window",
    keywords: ["aba", "tab", "próxima", "next"],
    keys: ["mod+alt+arrowright"],
    allowIn: ["input", "editor", "terminal"],
  },
  {
    id: "tabs.prev",
    title: "tabs.prevAction",
    icon: ArrowLeftIcon,
    category: "window",
    keywords: ["aba", "tab", "anterior", "previous"],
    keys: ["mod+alt+arrowleft"],
    allowIn: ["input", "editor", "terminal"],
  },
  {
    id: "tabs.reopen",
    title: "tabs.reopenAction",
    icon: RotateCcwIcon,
    category: "window",
    keywords: ["aba", "tab", "reabrir", "reopen", "fechada", "closed"],
    keys: ["alt+shift+t"],
    allowIn: ["input", "editor", "terminal"],
  },
  {
    id: "tabs.moveLeft",
    title: "tabs.moveLeftAction",
    icon: ArrowLeftIcon,
    category: "window",
    keywords: ["aba", "tab", "mover", "move", "ordem", "reorder", "esquerda", "left"],
    keys: ["alt+shift+pageup"],
    allowIn: ["input", "editor", "terminal"],
  },
  {
    id: "tabs.moveRight",
    title: "tabs.moveRightAction",
    icon: ArrowRightIcon,
    category: "window",
    keywords: ["aba", "tab", "mover", "move", "ordem", "reorder", "direita", "right"],
    keys: ["alt+shift+pagedown"],
    allowIn: ["input", "editor", "terminal"],
  },
  {
    id: "tabs.list",
    title: "tabs.listAction",
    icon: ListIcon,
    category: "window",
    keywords: ["aba", "tab", "lista", "list", "buscar", "search", "abertas", "open"],
    keys: ["alt+shift+a"],
    allowIn: ["input", "editor", "terminal"],
  },
  {
    id: "tabs.togglePin",
    title: "tabs.togglePinAction",
    icon: PinIcon,
    category: "window",
    keywords: ["aba", "tab", "fixar", "pin", "desafixar", "unpin"],
  },
  {
    id: "tabs.closeOthers",
    title: "tabs.closeOthers",
    icon: XIcon,
    category: "window",
    keywords: ["aba", "tab", "fechar", "outras", "close", "others"],
  },
  {
    id: "tabs.closeAll",
    title: "tabs.closeAll",
    icon: XIcon,
    category: "window",
    keywords: ["aba", "tab", "fechar", "todas", "close", "all"],
  },
  // Tratadas pela janela Serviços (`ServicesPanel`), no serviço escolhido nela. Teclas de função
  // como no IntelliJ: valem também com o foco no log, onde as letras soltas vão para o processo.
  ...(
    [
      ["services.start", "services.actionStart", ["shift+f10"], PlayIcon, "services.start", serviceHandler("start")],
      ["services.stop", "services.actionStop", ["mod+f2"], SquareIcon, "services.stop", serviceHandler("stop")],
      ["services.restart", "services.actionRestart", ["mod+f5"], RotateCwIcon, "services.restart", serviceHandler("restart")],
      // Sem tecla padrão: não sobra uma de função livre que faça sentido; o usuário escolhe em Atalhos.
      ["services.prepare", "services.actionPrepare", [], HammerIcon, "services.prepareOnly", serviceHandler("prepare")],
      // Só com o foco na janela Serviços: fora dela, Ctrl+F segue para quem estiver em foco.
      ["services.find", "services.actionFind", ["mod+f"]],
      // Sem tecla padrão: alternar o log compacto é raro e não há uma livre que lembre a ação.
      ["services.compact", "services.actionCompact", []],
      // Sem tecla padrão: recolher a lista é ocasional; o usuário escolhe em Atalhos.
      ["services.toggleList", "services.actionToggleList", []],
    ] as const
  ).map(([id, title, keys, icon, menuTitle, forTarget], order): ActionDef => ({
    id, icon, forTarget,
    visible: id === "services.prepare" ? ({ payload }) =>
      payload === undefined || (isTarget(payload, "service") && !!payload.prepare) : undefined,
    menu: menuTitle ? { kind: "service", group: 0, order, title: menuTitle } : undefined,
    title,
    category: "services",
    keys: [...keys],
    scope: "tool:services",
    allowIn: id === "services.find" ? ["terminal", "input"] : ["terminal"],
    palette: false,
  })),
  // Só com o foco num terminal. Ctrl+F e Ctrl+K puros são do shell e das TUIs.
  {
    id: "terminal.find",
    title: "terminal.find",
    icon: SearchIcon,
    category: "terminal",
    keys: ["mod+shift+f"],
    scope: TERMINAL_SCOPE,
    allowIn: ["terminal", "input"],
    palette: false,
    run: (ctx) => {
      const terminal = terminalAt(ctx.event?.target);
      if (!terminal) return false;
      terminal.find();
    },
  },
  {
    // Só com um arquivo em edição (`TaskFiles` trata); fora disso, a tecla segue para a página.
    id: "files.save",
    title: "taskFiles.save",
    icon: SaveIcon,
    category: "view",
    keys: ["mod+s"],
    scope: FILES_SCOPE,
    allowIn: ["input", "editor"],
  },
  ...(
    [
      ["files.zoomIn", "taskFiles.zoomIn", ["mod+wheelup", "mod+="], ZoomInIcon],
      ["files.zoomOut", "taskFiles.zoomOut", ["mod+wheeldown", "mod+-"], ZoomOutIcon],
      ["files.zoomReset", "taskFiles.zoomNormal", ["mod+0"], undefined],
    ] as const
  ).map(([id, title, keys, icon]): ActionDef => ({
    id, title, icon, category: "view", keys: [...keys], wheel: true, scope: FILES_SCOPE, allowIn: ["input", "editor"],
  })),
  ...(
    [
      ["view.zoomIn", "zoom.in", ["mod+wheelup", "mod+="], ZoomInIcon],
      ["view.zoomOut", "zoom.out", ["mod+wheeldown", "mod+-"], ZoomOutIcon],
      ["view.zoomReset", "zoom.reset", ["mod+0"], undefined],
    ] as const
  ).map(([id, title, keys, icon]): ActionDef => ({
    // Num arquivo aberto, as mesmas teclas mudam só o texto dele (`files.zoom*`, de escopo mais interno).
    id, title, icon, category: "view", keys: [...keys], wheel: true, allowIn: ["input", "editor", "terminal"],
    keywords: ["zoom", "aba", "tab", "tamanho", "size", "fonte", "font"],
  })),
  {
    id: "terminal.clear",
    title: "terminal.clear",
    icon: XIcon,
    category: "terminal",
    keys: ["mod+shift+k"],
    scope: TERMINAL_SCOPE,
    allowIn: ["terminal"],
    palette: false,
    run: (ctx) => {
      const terminal = terminalAt(ctx.event?.target);
      if (!terminal) return false;
      terminal.clear();
    },
  },
  ...(
    [
      ["board.down", "shortcuts.boardDown", ["j", "arrowdown"]],
      ["board.up", "shortcuts.boardUp", ["k", "arrowup"]],
      ["board.left", "shortcuts.boardLeft", ["h", "arrowleft"]],
      ["board.right", "shortcuts.boardRight", ["l", "arrowright"]],
      ["board.open", "shortcuts.boardOpen", ["enter"]],
      ["board.select", "shortcuts.boardSelect", ["x"]],
      ["board.clear", "shortcuts.boardClear", ["escape"]],
    ] as const
  ).map(([id, title, keys]): ActionDef => ({ id, title, category: "board", keys: [...keys], scope: "board", palette: false })),
];

defineActions([...APP_ACTIONS, ...TASK_ACTIONS, ...SESSION_ACTIONS, ...PROJECT_ACTIONS, ...SCHEDULE_ACTIONS, ...BOT_ACTIONS, ...PLANNED_ACTIONS, ...WORK_ITEM_ACTIONS,
  ...LINK_ACTIONS, ...CONNECTION_ACTIONS, ...SKILL_ACTIONS, ...PLUGIN_ACTIONS, ...PACKAGE_ACTIONS, ...API_TOKEN_ACTIONS, ...SERVICE_ACTIONS, ...PRESET_ACTIONS, ...CLI_LINK_ACTIONS, ...JOB_ACTIONS]);
