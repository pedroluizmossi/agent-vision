import { categories, pages } from "virtual:av-docs";
import { useId, useMemo, useState } from "react";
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
  DialogTitle,
  DialogTrigger,
} from "@ui-sdk/react/dialog";
import {
  BookOpenIcon,
  FolderIcon,
  HashIcon,
  PlayIcon,
  SearchIcon,
  SlidersHorizontalIcon,
} from "lucide-react";
import { toast } from "@ui-sdk/react/toast";
import { AGENT_LABEL, api, isSettled, type Task } from "@/api";
import { taskName } from "@/lib/task-name";
import { StatusBadge } from "@/components/StatusBadge";
import { conversationRoute, isUserChat } from "@/lib/chats";
import { useActiveChats, useChats, useProjects, useTasks, useTemplates } from "@/lib/daemon";
import { useWorkIndex } from "@/lib/planned-work";
import { useUserSettings } from "@/lib/settings-context";
import { cx } from "@/lib/cx";
import { WORK_KIND_ICON, WORK_STATUS_TEXT } from "@/components/WorkTrail";
import { TemplatesDialog, useLaunchTemplate } from "@/components/TemplatesDialog";
import { StopAllButton } from "@/components/StopAllButton";
import { Button } from "@ui-sdk/react/button";
import {
  isActionEnabled,
  runAction, useDialogAction,
  useActionCatalog,
  useShortcutConfig,
  type ActionDef,
} from "@/lib/actions";
import { GLOBAL_SCOPE, keysOf } from "@/lib/keymap";
import { ActionKeys, BindingList } from "@/components/ActionKeys";
import { shortId } from "@/lib/format";
import { SETTINGS } from "@/lib/settings-registry";
import { useNativeIntegrations } from "@/lib/plugins";
import { TaskMark } from "./TaskFace";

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

export function CommandPalette() {
  const { t, i18n } = useTranslation();
  const language = i18n.resolvedLanguage?.startsWith("pt") ? "pt" : "en";
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const native = useNativeIntegrations(open);
  const [helpOpen, setHelpOpen] = useState(false);
  const [query, setQuery] = useState("");
  const projects = useProjects().data ?? [];
  const tasks = useTasks().data ?? [];
  const templates = useTemplates().data ?? [];
  const showWork = useUserSettings().workInPalette;
  const work = useWorkIndex(showWork && open).items;
  const { launch } = useLaunchTemplate();
  const idQuery = taskIdQuery(query);
  const chats = useChats(open).data;
  const activeChats = useActiveChats().data ?? [];
  const recent = useMemo(() => [...tasks.filter((task) => !task.parent_id), ...(chats ?? []).filter(isUserChat)]
    .sort((a, b) => b.created_at.localeCompare(a.created_at)).slice(0, RECENT_TASKS), [tasks, chats]);

  useDialogAction("help.shortcuts", () => setHelpOpen(true));
  useDialogAction("palette.open", () => {
    if (!open) setQuery("");
    setOpen(!open);
  });
  const catalog = useActionCatalog();
  const { keymap, enabled: keyboardShortcuts } = useShortcutConfig();
  const available = catalog.filter((def) => isActionEnabled(def.id, undefined, "palette"));
  const go = available.filter((def) => def.category === "go");
  const actions = available.filter((def) => def.category !== "go" && def.category !== "board");

  const run = (value: string) => {
    setOpen(false);
    const [kind, id] = [value.slice(0, value.indexOf(":")), value.slice(value.indexOf(":") + 1)];
    if (kind === "action") {
      // O diálogo da paleta precisa fechar antes que outro diálogo modal abra.
      setTimeout(() => runAction(id, undefined, "palette"), 0);
    } else if (kind === "project") void navigate({ to: "/projects/$projectId", params: { projectId: id } });
    else if (kind === "task") {
      const task = recent.find((other) => other.id === id);
      void navigate({ to: task ? conversationRoute(task) : "/tasks/$taskId", params: { taskId: id } });
    }
    else if (kind === "work") {
      const [projectId, item] = id.split("/");
      if (projectId && item) void navigate({ to: "/board/$projectId", params: { projectId }, search: (s) => ({ ...s, view: "plan", item }) });
    }
    else if (kind === "template") {
      const template = templates.find((tpl) => tpl.id === id);
      if (template) void launch(template);
    } else if (kind === "setting") setTimeout(() => runAction("app.settings", { field: id }), 0);
    else if (kind === "doc") setTimeout(() => runAction("help.docs", id, "palette"), 0);
    else if (kind === "search") void navigate({ to: "/search", search: query.trim() ? { q: query.trim() } : {} });
    else if (kind === "open-id") {
      void findTaskById(id, tasks).then((task) => {
        if (task) void navigate({ to: conversationRoute(task), params: { taskId: task.id } });
        else toast.error(t("palette.taskNotFound", { id: query.trim() }));
      });
    }
  };

  const item = (def: ActionDef) => {
    const label = def.label ?? t(def.title);
    const keys = keysOf(def, keymap);
    return (
      <CommandItem key={def.id} value={`action:${def.id}`} label={label} keywords={def.keywords}>
        {def.icon && <CommandItemIcon><def.icon aria-hidden /></CommandItemIcon>}
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {(keyboardShortcuts || def.always) && keys.length > 0 && <BindingList bindings={keys.slice(0, 1)} />}
      </CommandItem>
    );
  };

  return (
    <>
      <Dialog open={open} onOpenChange={(next) => {
        if (next) setQuery("");
        setOpen(next);
      }}>
        <DialogTrigger aria-label={t("palette.open")} title={t("palette.open")}
          className="text-muted-fg gap-2">
          <SearchIcon aria-hidden />
          <span className="hidden 2xl:inline">{t("palette.search")}</span>
          <ActionKeys id="palette.open" first className="hidden opacity-70 2xl:flex" />
        </DialogTrigger>
        <DialogBackdrop />
        <DialogContent className="modal-md mt-[10vh] max-h-[min(36rem,calc(100dvh-4rem))] gap-0 self-start overflow-hidden p-0">
          <DialogTitle className="sr-only">{t("palette.title")}</DialogTitle>
          <Command onAction={run} query={query} onQueryChange={setQuery}>
            <div className="px-4">
              <SearchIcon aria-hidden />
              <CommandInput aria-label={t("palette.input")} placeholder={t("palette.placeholder")} className="h-12" />
            </div>
            {/* O CommandEmpty fica no DOM (região aria-live) mesmo vazio: o espaço só entra com o texto. */}
            <CommandEmpty className="text-center not-empty:py-6">{t("palette.empty")}</CommandEmpty>
            <CommandList className="p-2">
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
                    <CommandItem key={task.id} value={`task:${task.id}`} label={taskName(task)}
                      keywords={[task.id, AGENT_LABEL[task.agent], task.role ?? ""].filter(Boolean)}>
                      <TaskMark task={task} />
                      <span className="min-w-0 flex-1 truncate">{taskName(task)}</span>
                      <span className="text-muted-fg font-mono text-xs">{shortId(task.id)}</span>
                      <StatusBadge status={task.status} />
                    </CommandItem>
                  ))}
                </CommandGroup>
              )}
              {/* Itens planejados só com texto digitado, como as configurações: a lista pode ser longa. */}
              {query.trim() && work.length > 0 && <CommandSeparator />}
              {query.trim() && work.length > 0 && (
                <CommandGroup>
                  <CommandGroupLabel>{t("palette.group.plannedWork")}</CommandGroupLabel>
                  {work.map((entry) => {
                    const Icon = WORK_KIND_ICON[entry.kind];
                    const project = projects.find((p) => p.id === entry.project_id);
                    return (
                      <CommandItem key={entry.id} value={`work:${entry.project_id}/${entry.id}`} label={entry.title}
                        keywords={[t(`plannedWork.kind.${entry.kind}`), project?.name ?? "", entry.description].filter(Boolean)}>
                        <CommandItemIcon><Icon aria-hidden /></CommandItemIcon>
                        <span className="min-w-0 flex-1 truncate">{entry.title}</span>
                        {project && <span className="text-muted-fg truncate text-xs">{project.name}</span>}
                        <span className={cx("shrink-0 text-xs", WORK_STATUS_TEXT[entry.status])}>{t(`plannedWork.status.${entry.status}`)}</span>
                      </CommandItem>
                    );
                  })}
                </CommandGroup>
              )}
              {/* Só com texto digitado: são dezenas de linhas, que encheriam a paleta vazia. */}
              {query.trim() && <CommandSeparator />}
              {query.trim() && (
                <CommandGroup>
                  <CommandGroupLabel>{t("palette.group.settings")}</CommandGroupLabel>
                  {SETTINGS.map((def) => {
                    if (!native && def.section === "codeIndex") return null;
                    const label = t(def.label);
                    const section = t(`settings.tab.${def.section}`);
                    return (
                      <CommandItem key={def.id} value={`setting:${def.id}`} label={label}
                        keywords={[section, def.description ? t(def.description) : ""].filter(Boolean)}>
                        <CommandItemIcon><SlidersHorizontalIcon aria-hidden /></CommandItemIcon>
                        <span className="min-w-0 flex-1 truncate">{label}</span>
                        <span className="text-muted-fg truncate text-xs">{section}</span>
                      </CommandItem>
                    );
                  })}
                </CommandGroup>
              )}
              {query.trim() && (
                <CommandGroup>
                  <CommandGroupLabel>{t("docs.title")}</CommandGroupLabel>
                  {pages.map((page) => (
                    <CommandItem key={page.id} value={`doc:${page.id}`} label={page[language]}
                      keywords={[page.pt, page.en, categories[page.category][language], ...page.keywords]}>
                      <CommandItemIcon><BookOpenIcon aria-hidden /></CommandItemIcon>
                      <span className="min-w-0 flex-1 truncate">{page[language]}</span>
                      <span className="text-muted-fg text-xs">{t("docs.title")}</span>
                    </CommandItem>
                  ))}
                </CommandGroup>
              )}
            </CommandList>
          </Command>
        </DialogContent>
      </Dialog>
      <TemplatesDialog />
      <StopAllButton active={[...tasks, ...activeChats].filter((task) => !task.parent_id && !isSettled(task.status)).length} />
      <ShortcutsDialog open={helpOpen} onOpenChange={setHelpOpen} />
    </>
  );
}

function ShortcutsDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const { t } = useTranslation();
  const boardHeading = useId();
  const catalog = useActionCatalog();
  const { keymap, enabled } = useShortcutConfig();
  const bound = catalog.filter((def) => keysOf(def, keymap).length > 0);
  const list = (defs: ActionDef[]) => (
    <dl className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-2 text-sm">
      {defs.map((def) => (
        <div key={def.id} className="contents">
          <dt className={enabled || def.always ? undefined : "text-muted-fg line-through"}>{def.label ?? t(def.description ?? def.title)}</dt>
          <dd><BindingList bindings={keysOf(def, keymap)} className="justify-end" /></dd>
        </div>
      ))}
    </dl>
  );
  const scoped = bound.filter((def) => (def.scope ?? GLOBAL_SCOPE) !== GLOBAL_SCOPE);
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        <div className="space-y-1">
          <DialogTitle className="text-lg font-semibold">{t("palette.shortcuts")}</DialogTitle>
          <DialogDescription className="text-muted-fg text-sm">
            {t(enabled ? "shortcuts.description" : "shortcuts.disabled")}
          </DialogDescription>
        </div>
        {list(bound.filter((def) => (def.scope ?? GLOBAL_SCOPE) === GLOBAL_SCOPE))}
        {scoped.some((def) => def.scope === "board") && (
          <section aria-labelledby={boardHeading} className="space-y-2">
            <h3 id={boardHeading} className="text-sm font-semibold">{t("shortcuts.boardSection")}</h3>
            {list(scoped.filter((def) => def.scope === "board"))}
          </section>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={() => {
            onOpenChange(false);
            setTimeout(() => runAction("app.settings", { tab: "shortcuts" }), 0);
          }}>{t("shortcuts.customize")}</Button>
          <DialogClose>{t("shortcuts.close")}</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}
