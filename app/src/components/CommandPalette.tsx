import { useEffect, useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "@tanstack/react-router";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandGroupLabel,
  CommandInput,
  CommandItem,
  CommandItemIcon,
  CommandList,
  CommandSeparator,
} from "@ui-sdk/react/command";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogShortcut,
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import {
  BotIcon,
  ChartColumnIcon,
  FolderIcon,
  HashIcon,
  HistoryIcon,
  HouseIcon,
  KeyboardIcon,
  LayoutTemplateIcon,
  OctagonXIcon,
  PlayIcon,
  RadioIcon,
  TableIcon,
  PanelLeftIcon,
  PlusIcon,
  SearchIcon,
  SettingsIcon,
  SquareKanbanIcon,
  type LucideIcon,
  MessageCircleQuestionIcon,
  MessageSquareIcon,
  PanelBottomIcon,
} from "lucide-react";
import { toast } from "@ui-sdk/react/toast";
import { AGENT_LABEL, api, isTerminal, type Task } from "@/api";
import { StatusBadge } from "@/components/StatusBadge";
import { useProjects, useTasks, useTemplates } from "@/lib/daemon";
import { TemplatesDialog, useLaunchTemplate } from "@/components/TemplatesDialog";
import { StopAllButton } from "@/components/StopAllButton";
import {
  BOARD_SHORTCUTS,
  SHORTCUTS,
  createSequenceMatcher,
  formatKeys,
  isApple,
  isTypingTarget,
  runCommand,
  useCommand,
  type AppCommand,
  type ShortcutAction,
} from "@/lib/commands";
import { shortId } from "@/lib/format";

const RECENT_TASKS = 30;

/**
 * O texto digitado como id de tarefa: 8 ou mais dígitos hexadecimais, com ou sem hífens.
 * Devolve só os dígitos, em minúsculas; `null` quando não parece um id.
 */
function taskIdQuery(query: string): string | null {
  const text = query.trim().toLowerCase();
  if (!/^[0-9a-f-]+$/.test(text)) return null;
  const hex = text.replaceAll("-", "");
  return hex.length >= 8 && hex.length <= 32 ? hex : null;
}

/** A tarefa carregada mais recente cujo id começa com `hex`; senão, busca no daemon quando o id está completo. */
async function findTaskById(hex: string, loaded: readonly Task[]): Promise<Task | null> {
  const match = loaded.find((task) => task.id.replaceAll("-", "").toLowerCase().startsWith(hex));
  if (match) return match;
  if (hex.length !== 32) return null;
  const uuid = `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
  try {
    return await api.task(uuid);
  } catch {
    return null;
  }
}

type Action = { value: string; label: string; icon: LucideIcon; keywords?: string[]; keys?: readonly string[] };

export function CommandPalette({ keyboardShortcuts }: { keyboardShortcuts: boolean }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const [helpOpen, setHelpOpen] = useState(false);
  const [query, setQuery] = useState("");
  const projects = useProjects().data ?? [];
  const tasks = useTasks().data ?? [];
  const templates = useTemplates().data ?? [];
  const { launch } = useLaunchTemplate();
  const idQuery = taskIdQuery(query);
  const recent = useMemo(() => tasks.filter((task) => !task.parent_id).slice(0, RECENT_TASKS), [tasks]);

  useCommand("shortcuts", () => setHelpOpen(true));
  useGlobalShortcuts(keyboardShortcuts, (action) => {
    if (action === "shortcuts") setHelpOpen(true);
    else if (action === "home") void navigate({ to: "/" });
    else if (action === "board") void navigate({ to: "/board" });
    else if (action === "sessions") void navigate({ to: "/sessions" });
    else if (action === "toggleSidebar") runCommand("toggle-sidebar");
  });

  const keysOf = (action: ShortcutAction) => SHORTCUTS.find((s) => s.action === action)?.keys;
  const go: Action[] = [
    { value: "go:home", label: t("palette.home"), icon: HouseIcon, keys: keysOf("home") },
    { value: "go:board", label: t("palette.board"), icon: SquareKanbanIcon, keys: keysOf("board") },
    { value: "go:table", label: t("table.title"), icon: TableIcon, keywords: ["tasks", "tarefas", "lista", "table"] },
    { value: "go:live", label: t("nav.live"), icon: RadioIcon, keywords: ["live", "ao vivo", "mural"] },
    { value: "go:usage", label: t("nav.usage"), icon: ChartColumnIcon, keywords: ["cost", "custo", "usage"] },
    { value: "go:sessions", label: t("palette.sessions"), icon: HistoryIcon, keys: keysOf("sessions") },
  ];
  const actions: Action[] = [
    { value: "cmd:delegate", label: t("palette.delegate"), icon: PlusIcon, keywords: ["new", "nova", "task"], keys: keysOf("delegate") },
    { value: "cmd:stop-all", label: t("stopAll.title"), icon: OctagonXIcon, keywords: ["stop", "parar", "cancel", "cancelar"] },
    { value: "cmd:templates", label: t("templates.title"), icon: LayoutTemplateIcon, keywords: ["template", "modelo"] },
    { value: "cmd:presets", label: t("presets.title"), icon: BotIcon, keywords: ["preset"] },
    { value: "cmd:settings", label: t("settings.title"), icon: SettingsIcon, keywords: ["preferences", "preferências"] },
    { value: "cmd:toggle-sidebar", label: t("palette.toggleSidebar"), icon: PanelLeftIcon, keys: keysOf("toggleSidebar") },
    { value: "cmd:toggle-panel", label: t("panel.toggle"), icon: PanelBottomIcon, keywords: ["terminal", "chat", "painel", "panel"], keys: keysOf("togglePanel") },
    { value: "cmd:new-chat", label: t("panel.newChat"), icon: MessageSquareIcon, keywords: ["chat", "conversa", "conversation"] },
    { value: "cmd:help", label: t("help.palette"), icon: MessageCircleQuestionIcon, keywords: ["ajuda", "help", "code-index", "pergunta", "question"] },
    { value: "cmd:shortcuts", label: t("palette.shortcuts"), icon: KeyboardIcon, keywords: ["keyboard", "hotkeys", "teclado"], keys: keysOf("shortcuts") },
  ];

  const run = (value: string) => {
    setOpen(false);
    const [kind, id] = [value.slice(0, value.indexOf(":")), value.slice(value.indexOf(":") + 1)];
    if (kind === "go") void navigate({ to: id === "home" ? "/" : id === "board" ? "/board" : id === "usage" ? "/usage" : id === "live" ? "/live" : id === "table" ? "/tasks" : "/sessions" });
    else if (kind === "cmd") {
      // O diálogo da paleta precisa fechar antes que outro diálogo modal abra.
      setTimeout(() => (id === "shortcuts" ? setHelpOpen(true) : runCommand(id as AppCommand)), 0);
    } else if (kind === "project") void navigate({ to: "/projects/$projectId", params: { projectId: id } });
    else if (kind === "task") void navigate({ to: "/tasks/$taskId", params: { taskId: id } });
    else if (kind === "template") {
      const template = templates.find((tpl) => tpl.id === id);
      if (template) void launch(template);
    } else if (kind === "search") void navigate({ to: "/search", search: query.trim() ? { q: query.trim() } : {} });
    else if (kind === "open-id") {
      void findTaskById(id, tasks).then((task) => {
        if (task) void navigate({ to: "/tasks/$taskId", params: { taskId: task.id } });
        else toast.error(t("palette.taskNotFound", { id: query.trim() }));
      });
    }
  };

  const apple = isApple();
  const item = (action: Action) => (
    <CommandItem key={action.value} value={action.value} label={action.label} keywords={action.keywords}>
      <CommandItemIcon><action.icon aria-hidden /></CommandItemIcon>
      <span className="min-w-0 flex-1 truncate">{action.label}</span>
      {keyboardShortcuts && action.keys && <Keys keys={formatKeys(action.keys, apple)} />}
    </CommandItem>
  );

  return (
    <>
      <Dialog open={open} onOpenChange={(next) => {
        if (next) setQuery("");
        setOpen(next);
      }}>
        <DialogTrigger shortcut="mod+k" aria-label={t("palette.open")} title={t("palette.open")}
          className="text-muted-fg gap-2">
          <SearchIcon aria-hidden />
          <span className="hidden 2xl:inline">{t("palette.search")}</span>
          <DialogShortcut className="hidden text-xs opacity-70 2xl:inline" />
        </DialogTrigger>
        <DialogBackdrop />
        <DialogContent className="flex max-h-[min(36rem,calc(100dvh-4rem))] w-[min(40rem,calc(100vw-2rem))] flex-col gap-3 self-start mt-[10vh]">
          <DialogTitle className="sr-only">{t("palette.title")}</DialogTitle>
          <Command onAction={run} query={query} onQueryChange={setQuery} className="flex min-h-0 flex-col gap-2">
            <div className="border-line flex items-center gap-2 border-b pb-2">
              <SearchIcon aria-hidden className="text-muted-fg size-4" />
              <CommandInput aria-label={t("palette.input")} placeholder={t("palette.placeholder")}
                className="min-w-0 flex-1 border-0 bg-transparent shadow-none outline-none" />
            </div>
            <CommandEmpty className="text-muted-fg p-4 text-center text-sm">{t("palette.empty")}</CommandEmpty>
            <CommandList className="min-h-0 overflow-y-auto">
              {idQuery && (
                <CommandGroup>
                  <CommandItem value={`open-id:${idQuery}`} label={query} keywords={[query]}>
                    <CommandItemIcon><HashIcon aria-hidden /></CommandItemIcon>
                    <span className="min-w-0 flex-1 truncate">{t("palette.openTaskId", { id: query.trim() })}</span>
                  </CommandItem>
                </CommandGroup>
              )}
              {query.trim() && (
                <CommandGroup>
                  <CommandItem value="search:" label={query} keywords={[query]}>
                    <CommandItemIcon><SearchIcon aria-hidden /></CommandItemIcon>
                    <span className="min-w-0 flex-1 truncate">{t("palette.searchAll", { query: query.trim() })}</span>
                  </CommandItem>
                </CommandGroup>
              )}
              <CommandGroup>
                <CommandGroupLabel>{t("palette.group.go")}</CommandGroupLabel>
                {go.map(item)}
              </CommandGroup>
              <CommandSeparator />
              <CommandGroup>
                <CommandGroupLabel>{t("palette.group.actions")}</CommandGroupLabel>
                {actions.map(item)}
              </CommandGroup>
              {templates.length > 0 && <CommandSeparator />}
              {templates.length > 0 && (
                <CommandGroup>
                  <CommandGroupLabel>{t("templates.group")}</CommandGroupLabel>
                  {templates.map((template) => (
                    <CommandItem key={template.id} value={`template:${template.id}`} label={template.name}
                      keywords={[template.prompt.slice(0, 200)]}>
                      <CommandItemIcon><PlayIcon aria-hidden /></CommandItemIcon>
                      <span className="min-w-0 flex-1 truncate">{t("templates.runItem", { name: template.name })}</span>
                    </CommandItem>
                  ))}
                </CommandGroup>
              )}
              {projects.length > 0 && <CommandSeparator />}
              {projects.length > 0 && (
                <CommandGroup>
                  <CommandGroupLabel>{t("palette.group.projectPages")}</CommandGroupLabel>
                  {projects.map((project) => (
                    <CommandItem key={project.id} value={`project:${project.id}`} label={project.name} keywords={[project.path]}>
                      <CommandItemIcon><FolderIcon aria-hidden /></CommandItemIcon>
                      <span className="min-w-0 flex-1 truncate">{project.name}</span>
                      <span className="text-muted-fg truncate text-xs">{project.path}</span>
                    </CommandItem>
                  ))}
                </CommandGroup>
              )}
              {recent.length > 0 && <CommandSeparator />}
              {recent.length > 0 && (
                <CommandGroup>
                  <CommandGroupLabel>{t("palette.group.tasks")}</CommandGroupLabel>
                  {recent.map((task) => (
                    <CommandItem key={task.id} value={`task:${task.id}`} label={task.prompt}
                      keywords={[task.id, AGENT_LABEL[task.agent], task.role ?? ""].filter(Boolean)}>
                      <span className="min-w-0 flex-1 truncate">{task.prompt}</span>
                      <span className="text-muted-fg font-mono text-xs">{shortId(task.id)}</span>
                      <StatusBadge status={task.status} />
                    </CommandItem>
                  ))}
                </CommandGroup>
              )}
            </CommandList>
          </Command>
        </DialogContent>
      </Dialog>
      <TemplatesDialog />
      <StopAllButton active={tasks.filter((task) => !task.parent_id && !isTerminal(task.status)).length} />
      <ShortcutsDialog open={helpOpen} onOpenChange={setHelpOpen} enabled={keyboardShortcuts} />
    </>
  );
}

function ShortcutsDialog({ open, onOpenChange, enabled }: { open: boolean; onOpenChange: (open: boolean) => void; enabled: boolean }) {
  const { t } = useTranslation();
  const apple = isApple();
  const boardHeading = useId();
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="flex max-h-[calc(100dvh-2rem)] w-[min(28rem,calc(100vw-2rem))] flex-col gap-4 overflow-y-auto">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{t("palette.shortcuts")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">
            {t(enabled ? "shortcuts.description" : "shortcuts.disabled")}
          </DialogDescription>
        </div>
        <dl className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-2 text-sm">
          {SHORTCUTS.map((shortcut) => (
            <div key={shortcut.action} className="contents">
              <dt className={enabled || shortcut.action === "palette" ? undefined : "text-muted-fg line-through"}>
                {t(`shortcuts.${shortcut.action}`)}
              </dt>
              <dd><Keys keys={formatKeys(shortcut.keys, apple)} /></dd>
            </div>
          ))}
        </dl>
        <section aria-labelledby={boardHeading} className="space-y-2">
          <h3 id={boardHeading} className="text-sm font-semibold">{t("shortcuts.boardSection")}</h3>
          <dl className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-2 text-sm">
            {BOARD_SHORTCUTS.map((shortcut) => (
              <div key={shortcut.action} className="contents">
                <dt className={enabled ? undefined : "text-muted-fg line-through"}>{t(`shortcuts.${shortcut.action}`)}</dt>
                <dd className="flex items-center gap-1">
                  {formatKeys(shortcut.keys, apple).map((key, i) => (
                    <span key={key} className="flex items-center gap-1">
                      {i > 0 && <span className="text-muted-fg text-xs">{t("shortcuts.or")}</span>}
                      <Keys keys={[key]} />
                    </span>
                  ))}
                </dd>
              </div>
            ))}
          </dl>
        </section>
        <div className="flex justify-end">
          <DialogClose>{t("shortcuts.close")}</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function Keys({ keys }: { keys: string[] }) {
  return (
    <span className="flex items-center gap-1">
      {keys.map((key, i) => (
        <kbd key={`${i}-${key}`} className="border-line bg-muted text-muted-fg rounded-sm border px-1.5 py-px font-mono text-xs">
          {key}
        </kbd>
      ))}
    </span>
  );
}

/** Teclas soltas fora de campos de texto e de diálogos abertos. O `n` é do gatilho do Delegar. */
function useGlobalShortcuts(enabled: boolean, onAction: (action: ShortcutAction) => void) {
  const [matcher] = useState(() => createSequenceMatcher());
  const [handler] = useState(() => ({ current: onAction }));
  handler.current = onAction;
  useEffect(() => {
    if (!enabled) return;
    const listener = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey) return;
      if (isTypingTarget(event.target)) return;
      if (document.querySelector("dialog[open], [role='dialog'], [role='alertdialog']")) return;
      const action = matcher(event.key, Date.now());
      if (!action || action === "delegate" || action === "palette") return;
      event.preventDefault();
      handler.current(action);
    };
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, [enabled, matcher, handler]);
}
