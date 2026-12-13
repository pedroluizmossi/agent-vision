import { ActionButton } from "./ActionButton";
import { isTarget } from "@/lib/action-target";
import { copyText, MenuItems } from "./menus/ActionMenu";
import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import {
  ArrowDownToLineIcon,
  BotIcon,
  ChevronDownIcon,
  ChevronUpIcon,
  EllipsisVerticalIcon,
  ExternalLinkIcon,
  ListCollapseIcon,
  MinusIcon,
  PanelLeftCloseIcon,
  PanelLeftOpenIcon,
  PencilIcon,
  PlusIcon,
  SearchIcon,
  ServerIcon,
  TrashIcon,
  XIcon,
} from "lucide-react";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { Menu, MenuContextTrigger, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { toast } from "@ui-sdk/react/toast";
import { Toggle } from "@ui-sdk/react/toggle";
import { useNavigate, useRouterState } from "@tanstack/react-router";
import type { Terminal } from "@xterm/xterm";
import type { SearchAddon } from "@xterm/addon-search";
import { api, type Project, type Service, type ServiceSuggestion, type ServiceUsage } from "@/api";
import { useNow } from "@/hooks/use-now";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useActionHandler, type ActionContext } from "@/lib/actions";
import { colorResolver } from "@/lib/appearance";
import { cx } from "@/lib/cx";
import { openExternal } from "@/lib/links";
import { LogFormatter, NO_PATTERNS, logPatterns } from "@/lib/log-format";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { findFrames, framePatterns } from "@/lib/stack-trace";
import { openProjectFile, useWorkspaceStore } from "@/lib/task-workspace";
import { useProjects, useTask } from "@/lib/daemon";
import { taskName } from "@/lib/task-name";
import { elapsed } from "@/lib/format";
import {
  SELECTED_SERVICE_KEY,
  SERVICES_KEY,
  SERVICE_DOT,
  hasProcess,
  onServiceSelected,
  portUrl,
  runKey,
  canRunService,
  serviceControls,
  useDeleteService,
  usePendingServiceActions,
  useServiceAction,
  useServiceProfiles,
  useResourceUsage,
  useServices,
  usageParts,
  type ServiceAction,
} from "@/lib/services";
import { toolWindows, useLayout } from "@/lib/tool-windows";
import { ServiceDialog, ServiceSuggestions } from "./ServiceDialog";
import { ThemedTerminalScreen, type OutputTransform, type TerminalLink } from "./TerminalView";
import { ToolWindowMenu, useToolWindow } from "./workbench/ToolWindowMenu";
import { defineControl } from "@/lib/control-actions";

const newAction = defineControl("servicesPanel.new", "services.new");
const hideListAction = defineControl("servicesPanel.hideList", "services.hideList");
const hideAction = defineControl("servicesPanel.hide", "services.hide");
const createFirstAction = defineControl("servicesPanel.createFirst", "services.createFirst");
const newInProjectAction = defineControl("servicesPanel.newInProject", "services.newInProject");
const deleteAction = defineControl("servicesPanel.delete", "services.delete");
const openTaskAction = defineControl("servicesPanel.openTask", "contextMenu.actions");
const logOfAction = defineControl("servicesPanel.logOf", "contextMenu.actions");
const openPortAction = defineControl("servicesPanel.openPort", "services.openPort");
const copyUrlAction = defineControl("servicesPanel.copyUrl", "contextMenu.copyUrl");
const editAction = defineControl("servicesPanel.edit", "services.edit");
const scrollEndAction = defineControl("servicesPanel.scrollEnd", "services.scrollEnd");
const searchAction = defineControl("servicesPanel.search", "services.search");
const dismissErrorAction = defineControl("servicesPanel.dismissError", "services.dismissError");
const searchPreviousAction = defineControl("servicesPanel.searchPrevious", "services.searchPrevious");
const searchNextAction = defineControl("servicesPanel.searchNext", "services.searchNext");
const searchCloseAction = defineControl("servicesPanel.searchClose", "services.searchClose");


const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

const dotOf = (service: Service) =>
  service.status === "exited" && service.exit_code === 0 ? "bg-completed" : SERVICE_DOT[service.status];

const ignoreExit = () => {};

interface Group {
  project: Project | null;
  projectId: string;
  services: Service[];
}

function groupByProject(services: Service[], projects: Project[]): Group[] {
  const groups = new Map<string, Group>();
  for (const service of services) {
    const group = groups.get(service.project_id) ?? {
      project: projects.find((p) => p.id === service.project_id) ?? null,
      projectId: service.project_id,
      services: [],
    };
    group.services.push(service);
    groups.set(service.project_id, group);
  }
  const byName = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: "base" });
  return [...groups.values()]
    .map((g) => ({ ...g, services: [...g.services].sort((a, b) => byName(a.name, b.name)) }))
    .sort((a, b) => byName(a.project?.name ?? "", b.project?.name ?? ""));
}

type DialogState = {
  key: number;
  service: Service | null;
  projectId: string | null;
  suggestion?: ServiceSuggestion;
} | null;

/**
 * A janela Serviços, como Services/Run do IntelliJ: à esquerda os serviços de cada projeto com o
 * estado que o daemon informa, à direita o log ao vivo do escolhido (o mesmo xterm dos terminais).
 */
export function ServicesPanel() {
  const { t } = useTranslation();
  const services = useServices();
  const projects = useProjects().data ?? [];
  const run = useServiceAction();
  const pending = usePendingServiceActions();
  const remove = useDeleteService();
  const layout = useLayout();
  const info = useToolWindow();
  const [selectedId, setSelectedId] = usePersistentState<string | null>(SELECTED_SERVICE_KEY, null);
  // O mural ao vivo escolhe o serviço daqui com a janela já aberta.
  useEffect(() => onServiceSelected(setSelectedId), [setSelectedId]);
  // A lista recolhida deixa a janela inteira para o log; a escolha fica guardada.
  const [listOpen, setListOpen] = usePersistentState("av.services.list", true);
  useActionHandler("services.toggleList", () => setListOpen((open) => !open));
  const [dialog, setDialog] = useState<DialogState>(null);
  const [deleting, setDeleting] = useState<Service | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});

  const list = services.data ?? [];
  const showUsage = useUserSettings().serviceUsage;
  const usage = useResourceUsage(showUsage && list.some((s) => hasProcess(s.status))).data;
  const byId = new Map(list.map((service) => [service.id, service]));
  const selected = (selectedId ? byId.get(selectedId) : undefined) ?? list[0] ?? null;
  const groups = groupByProject(list, projects);
  // Nas laterais a janela é estreita: a lista fica em cima do log.
  const side = (layout.windows.services?.anchor ?? "bottom") !== "bottom" && !info?.maximized && !info?.floating;

  const serviceFor = ({ payload }: ActionContext) => {
    if (payload === undefined) return selected;
    return isTarget(payload, "service") ? byId.get(payload.id) : undefined;
  };
  const available = (action: ServiceAction) => (ctx: ActionContext) => {
    const service = serviceFor(ctx);
    return !!service && canRunService(service, action, !!pending[service.id]);
  };
  const perform = (action: ServiceAction) => (ctx: ActionContext) => {
    const service = serviceFor(ctx);
    if (!service) return false;
    setSelectedId(service.id);
    setErrors(({ [service.id]: _, ...rest }) => rest);
    run.mutate(
      { id: service.id, action },
      { onError: (e) => setErrors((all) => ({ ...all, [service.id]: e.message })) },
    );
  };
  useActionHandler("services.start", perform("start"), available("start"));
  useActionHandler("services.stop", perform("stop"), available("stop"));
  useActionHandler("services.restart", perform("restart"), available("restart"));
  useActionHandler("services.prepare", perform("prepare"), available("prepare"));

  const openNew = (projectId: string | null = null, suggestion?: ServiceSuggestion) =>
    setDialog((d) => ({ key: (d?.key ?? 0) + 1, service: null, projectId, suggestion }));
  // Projeto do contexto: o do serviço escolhido ou o da tela de projeto aberta.
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const routeProject = /^\/projects\/([^/]+)/.exec(pathname)?.[1] ?? null;
  const known = (id: string | null | undefined) => (id && projects.some((p) => p.id === id) ? id : null);
  const contextProject = known(selected?.project_id) ?? known(routeProject);
  const [suggestFor, setSuggestFor] = useState<string | null>(null);
  const suggestProject = known(suggestFor) ?? known(routeProject) ?? projects[0]?.id ?? null;
  const openEdit = (service: Service) => setDialog((d) => ({ key: (d?.key ?? 0) + 1, service, projectId: null }));

  return (
    <section aria-label={t("services.title")} className="bg-bg flex h-full min-h-0 flex-col">
      <header className="border-line flex min-w-0 items-center gap-1 border-b px-2 py-1">
        <ServerIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        <h2 className="truncate px-1 text-sm font-medium">{t("services.title")}</h2>
        <div className="ms-auto flex shrink-0 items-center gap-1">
          <Button
            aria-label={t("services.new")}
            title={t("services.new")}
            {...newAction.button(() => openNew(contextProject), { disabled: projects.length === 0 })}
            className={ghost}
          >
            <PlusIcon aria-hidden className="size-4" />
          </Button>
          {list.length > 0 && (
            <Button
              aria-label={listOpen ? t("services.hideList") : t("services.showList")}
              title={listOpen ? t("services.hideList") : t("services.showList")}
              aria-expanded={listOpen}
              {...hideListAction.button(() => setListOpen(!listOpen))}
              className={ghost}
            >
              {listOpen ? <PanelLeftCloseIcon aria-hidden className="size-4" /> : <PanelLeftOpenIcon aria-hidden className="size-4" />}
            </Button>
          )}
          <ToolWindowMenu id="services" />
          <Button aria-label={t("services.hide")} title={t("services.hide")} {...hideAction.button(() => toolWindows.hide("services"))} className={ghost}>
            <MinusIcon aria-hidden className="size-4" />
          </Button>
        </div>
      </header>

      {services.isError ? (
        <p role="alert" className="text-failed p-4 text-sm">
          {t("services.loadError", { message: services.error.message })}
        </p>
      ) : services.isPending ? null : list.length === 0 ? (
        <div className="text-muted-fg flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center text-sm">
          <ServerIcon aria-hidden className="size-6" />
          <p>{t("services.empty")}</p>
          {projects.length === 0 && <p className="text-xs">{t("services.emptyNoProjects")}</p>}
          <Button {...createFirstAction.button(() => openNew(suggestProject), { disabled: projects.length === 0 })} className="bg-primary text-primary-fg border-primary">
            <PlusIcon aria-hidden /> {t("services.createFirst")}
          </Button>
          {suggestProject && (
            <div className="flex w-full max-w-md flex-col gap-2">
              {projects.length > 1 && (
                <Select
                  value={suggestProject}
                  onValueChange={(value) => typeof value === "string" && setSuggestFor(value)}
                  items={projects.map((p) => ({ value: p.id, label: p.name }))}
                >
                  <SelectTrigger aria-label={t("services.suggestionsFor")} className="min-w-0 justify-between text-xs">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {projects.map((p) => (
                      <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
              <ServiceSuggestions projectId={suggestProject} onPick={(picked) => openNew(suggestProject, picked)} />
            </div>
          )}
        </div>
      ) : (
        <div
          className={cx(
            "grid min-h-0 flex-1",
            !listOpen
              ? "grid-cols-1 grid-rows-[minmax(0,1fr)]"
              : side
                ? "grid-rows-[minmax(0,2fr)_minmax(0,3fr)]"
                : "grid-cols-[minmax(14rem,20rem)_minmax(0,1fr)]",
          )}
        >
          <nav
            aria-label={t("services.list")}
            hidden={!listOpen}
            className={cx("border-line min-h-0 overflow-y-auto py-1", side ? "border-b" : "border-e", !listOpen && "hidden")}
          >
            {groups.map((group) => (
              <section key={group.projectId} aria-labelledby={`services-${group.projectId}`} className="py-1">
                <div className="flex min-w-0 items-center pe-2">
                  <h3
                    id={`services-${group.projectId}`}
                    title={group.project?.path}
                    className="text-muted-fg min-w-0 flex-1 truncate px-3 py-1 text-xs font-medium tracking-wide uppercase"
                  >
                    {group.project?.name ?? t("services.unknownProject")}
                  </h3>
                  {group.project && (
                    <Button
                      aria-label={t("services.newInProject", { name: group.project.name })}
                      title={t("services.newInProject", { name: group.project.name })}
                      {...newInProjectAction.button(() => openNew(group.projectId))}
                      className={cx(ghost, "p-0.5")}
                    >
                      <PlusIcon aria-hidden className="size-3.5" />
                    </Button>
                  )}
                </div>
                <ul>
                  {group.services.map((service) => (
                    <ServiceRow
                      key={service.id}
                      service={service}
                      usage={showUsage ? usage?.services[service.id] : undefined}
                      selected={service.id === selected?.id}
                      onSelect={() => setSelectedId(service.id)}
                      onEdit={() => openEdit(service)}
                      onDelete={() => {
                        remove.reset();
                        setDeleting(service);
                      }}
                    />
                  ))}
                </ul>
              </section>
            ))}
          </nav>
          {selected && (
            <ServiceLog
              service={selected}
              error={errors[selected.id]}
              onDismissError={() => setErrors(({ [selected.id]: _, ...rest }) => rest)}
            />
          )}
        </div>
      )}

      {dialog && (
        <ServiceDialog
          key={dialog.key}
          open
          onOpenChange={(open) => !open && setDialog(null)}
          service={dialog.service}
          projects={projects}
          projectId={dialog.projectId}
          suggestion={dialog.suggestion}
          onSaved={(saved) => setSelectedId(saved.id)}
        />
      )}
      <AlertDialog open={deleting !== null} onOpenChange={(open) => !open && setDeleting(null)}>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle className="text-lg font-semibold">
            {t("services.deleteTitle", { name: deleting?.name ?? "" })}
          </AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg flex flex-col gap-2 text-sm">
            <span>{t("services.deleteDescription")}</span>
            {deleting && hasProcess(deleting.status) && (
              <span className="text-failed">{t("services.deleteRunning")}</span>
            )}
          </AlertDialogDescription>
          {remove.error && <p role="alert" className="text-failed text-sm">{remove.error.message}</p>}
          <div className="flex justify-end gap-2">
            <AlertDialogClose>{t("services.cancel")}</AlertDialogClose>
            <Button
              className="text-failed"
              {...deleteAction.button(() =>
                deleting &&
                remove.mutate(deleting, { onSuccess: () => setDeleting(null) }), { disabled: remove.isPending })}
            >
              <TrashIcon aria-hidden /> {t("services.delete")}
            </Button>
          </div>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  );
}

function statusText(t: TFunction, service: Service, now: number, usage?: ServiceUsage) {
  const parts = [t(`services.status.${service.status}`)];
  if (service.started_at && service.pid != null) {
    parts.push(t("services.uptime", { duration: elapsed(now - Date.parse(service.started_at)) }));
    parts.push(...usageParts(t, usage));
    parts.push(t("services.pid", { pid: service.pid }));
  }
  if (service.exit_code != null && !hasProcess(service.status)) parts.push(t("services.exitCode", { code: service.exit_code }));
  return parts;
}

/** A conversa (ou tarefa) que subiu o serviço pelas ferramentas MCP (ADR 0032): o serviço para quando ela é encerrada. */
function StartedBy({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const task = useTask(taskId).data;
  const label = t("services.startedBy", { title: task ? taskName(task) : taskId.slice(0, 8) });
  return (
    <Button
      aria-label={label}
      title={label}
      {...openTaskAction.button(() =>
        void (task?.chat
          ? navigate({ to: "/chat/$taskId", params: { taskId } })
          : navigate({ to: "/tasks/$taskId", params: { taskId } })), { disabled: !task })}
      className={ghost}
    >
      <BotIcon aria-hidden className="size-4" />
    </Button>
  );
}

function ServiceRow({
  service,
  usage,
  selected,
  onSelect,
  onEdit,
  onDelete,
}: {
  service: Service;
  usage: ServiceUsage | undefined;
  selected: boolean;
  onSelect: () => void;
  onEdit: () => void;
  onDelete: () => void;
}) {
  const { t } = useTranslation();
  const live = hasProcess(service.status);
  // Só os serviços com processo pedem relógio (o tempo no ar).
  const now = useNow(live ? 1000 : 60_000);
  const controls = serviceControls(service.status);
  const target = { kind: "service", id: service.id, prepare: !!service.prepare } as const;
  const [status, ...meta] = statusText(t, service, now, usage);
  const name = service.name;

  const logOfActionProps = logOfAction.bind(onSelect);
  const openPortActionProps = openPortAction.bind(() => void openExternal(portUrl(service.port!)));
  return (
    <Menu>
      <MenuContextTrigger render={<li />} className={cx("group flex min-w-0 items-center gap-1 px-2", selected && "bg-muted")}>
        <button
          type="button"
          aria-current={selected || undefined}
          {...logOfActionProps.button}
          title={service.command}
          className="focus-visible:outline-primary flex min-w-0 flex-1 flex-col items-start gap-0.5 rounded-md px-1 py-1.5 text-start focus-visible:outline-2"
        >
          <span className="flex max-w-full min-w-0 items-center gap-2">
            <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", dotOf(service))} />
            <span className="truncate text-sm font-medium">{name}</span>
          </span>
          <span className="text-muted-fg max-w-full truncate ps-4 text-xs tabular-nums">
            {[status, ...meta].join(" · ")}
          </span>
        </button>
        <div className="flex shrink-0 items-center">
          {service.started_by && live && <StartedBy taskId={service.started_by} />}
          {service.port != null && (
            <Button
              aria-label={t("services.openPort", { port: service.port })}
              title={portUrl(service.port)}
              {...openPortActionProps.button}
              className={cx(ghost, "gap-1 text-xs tabular-nums")}
            >
              :{service.port}
              <ExternalLinkIcon aria-hidden className="size-3" />
            </Button>
          )}
          {controls.stop || service.status === "stopping" ? (
            <ActionButton id="services.stop" target={target} iconOnly label={t("services.stopNamed", { name })}
              className={cx(ghost, "text-failed")} />
          ) : (
            <ActionButton id="services.start" target={target} iconOnly label={t("services.startNamed", { name })}
              className={cx(ghost, "text-running")} />
          )}
          <ActionButton id="services.restart" target={target} iconOnly label={t("services.restartNamed", { name })} className={ghost} />
          <MenuTrigger aria-label={t("services.options", { name })} title={t("services.options", { name })} className={ghost}>
            <EllipsisVerticalIcon aria-hidden className="size-4" />
          </MenuTrigger>
        </div>
      </MenuContextTrigger>
      <MenuContent className="min-w-40">
        <MenuItem {...logOfActionProps.item}>{t("services.logOf", { name })}</MenuItem>
        {service.port != null && <>
          <MenuItem {...openPortActionProps.item}>{t("services.openPort", { port: service.port })}</MenuItem>
          <MenuItem {...copyUrlAction.item(() => void copyText(portUrl(service.port!)))}>{t("contextMenu.copyUrl")}</MenuItem>
        </>}
        <MenuItems target={target} />
        <MenuItem {...editAction.item(onEdit)}>
          <PencilIcon aria-hidden /> {t("services.edit")}
        </MenuItem>
        <MenuItem {...deleteAction.item(onDelete)}>
          <TrashIcon aria-hidden /> {t("services.delete")}
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}

function ServiceLog({
  service,
  error,
  onDismissError,
}: {
  service: Service;
  error: string | undefined;
  onDismissError: () => void;
}) {
  const { t } = useTranslation();
  const label = t("services.logOf", { name: service.name });
  const links = useStackTraceLinks(service.project_id, service.cwd);
  const [term, setTerm] = useState<Terminal>();
  const [searching, setSearching] = useState(false);
  const search = useRef<HTMLInputElement>(null);
  const openSearch = () => {
    setSearching(true);
    requestAnimationFrame(() => search.current?.select());
  };
  useActionHandler("services.find", () => {
    if (!service.started_at) return false;
    openSearch();
  });
  // O xterm acompanha o fim sozinho; rolar para cima para ler segura a tela, e o botão volta ao fim.
  const [away, setAway] = useState(false);
  useEffect(() => {
    if (!term) return;
    const check = () => setAway(term.buffer.active.viewportY < term.buffer.active.baseY);
    check();
    const subscription = term.onScroll(check);
    return () => {
      subscription.dispose();
      setAway(false);
    };
  }, [term]);
  const updateSettings = useUpdateUserSettings();
  const { compact, format, formatKey } = useLogFormat();
  const toggleCompact = (on = !compact) => updateSettings({ serviceLogCompact: on });
  useActionHandler("services.compact", () => toggleCompact());
  return (
    <section aria-label={label} className="grid min-h-0 min-w-0 grid-rows-[max-content_minmax(0,1fr)]">
      <div className="flex min-w-0 flex-col gap-1 px-3 pt-2">
        <div className="text-muted-fg flex min-w-0 items-center gap-3 text-xs">
          <span className="text-fg truncate font-medium">{service.name}</span>
          <code className="min-w-0 truncate font-mono" title={service.command}>{service.command}</code>
          {service.cwd && <code className="shrink-0 font-mono" title={service.cwd}>{service.cwd}/</code>}
          {service.started_at && (
            <Toggle
              pressed={compact}
              onPressedChange={toggleCompact}
              aria-label={t("services.compact")}
              title={t("services.compactHint")}
              className={cx(ghost, "ms-auto p-0.5 data-pressed:bg-muted data-pressed:text-fg")}
            >
              <ListCollapseIcon aria-hidden className="size-3.5" />
            </Toggle>
          )}
          {service.started_at && (
            <Button
              aria-label={t("services.scrollEnd")}
              title={away ? t("services.scrollEndAway") : t("services.scrollEndFollowing")}
              {...scrollEndAction.button(() => term?.scrollToBottom(), { disabled: !away })}
              className={cx(ghost, "p-0.5", away && "text-primary")}
            >
              <ArrowDownToLineIcon aria-hidden className="size-3.5" />
            </Button>
          )}
          {service.started_at && !searching && (
            <Button aria-label={t("services.search")} title={t("services.search")} {...searchAction.button(openSearch)} className={cx(ghost, "p-0.5")}>
              <SearchIcon aria-hidden className="size-3.5" />
            </Button>
          )}
        </div>
        {searching && service.started_at && (
          <LogSearch
            term={term}
            inputRef={search}
            onClose={() => {
              setSearching(false);
              term?.focus();
            }}
          />
        )}
        {error && (
          <div role="alert" className="border-failed/40 bg-failed/10 flex items-start gap-2 rounded-md border px-2 py-1 text-xs">
            <span className="min-w-0 flex-1 break-words">{t("services.actionError", { message: error })}</span>
            <Button aria-label={t("services.dismissError")} title={t("services.dismissError")} {...dismissErrorAction.button(onDismissError)} className={cx(ghost, "p-0.5")}>
              <XIcon aria-hidden className="size-3.5" />
            </Button>
          </div>
        )}
      </div>
      {service.started_at ? (
        // Cada execução tem o próprio fluxo; trocar a chave reconecta e começa o log do zero.
        <ThemedTerminalScreen
          // Mudar as cores ou o modo compacto refaz a tela: reconectar traz o scrollback de novo.
          runKey={`${runKey(service)}:${formatKey}`}
          id={service.id}
          url={api.serviceWsUrl(service.id)}
          queryKey={SERVICES_KEY}
          label={label}
          autoFocus={false}
          onExit={ignoreExit}
          links={links}
          onTerminal={setTerm}
          searchable
          transform={format}
        />
      ) : (
        <div className="text-muted-fg flex flex-col items-center justify-center gap-3 p-6 text-center text-sm">
          <p>{t("services.neverRan")}</p>
          <ActionButton id="services.start" target={{ kind: "service", id: service.id }} />
        </div>
      )}
    </section>
  );
}

// Linhas de stack trace viram link pelos padrões dos perfis de linguagem. O daemon resolve o arquivo;
// classe de biblioteca (404) não abre nada.
function useStackTraceLinks(projectId: string, cwd: string) {
  const { t } = useTranslation();
  const profiles = useServiceProfiles().data;
  const store = useWorkspaceStore();
  const navigate = useNavigate();
  const patterns = useRef(framePatterns(profiles));
  useEffect(() => {
    patterns.current = framePatterns(profiles);
  }, [profiles]);
  return useCallback(
    (text: string): TerminalLink[] =>
      findFrames(text, patterns.current).map((frame) => ({
        start: frame.start,
        end: frame.end,
        activate: () => {
          api
            .resolveSource(projectId, { profile: frame.profile, symbol: frame.symbol, file: frame.file, cwd })
            .then((found) => {
              if (!found) return;
              openProjectFile(store, projectId, found.path, frame.line ?? undefined);
              void navigate({ to: "/projects/$projectId", params: { projectId } });
            })
            .catch((e: Error) => toast.error(t("services.openSourceError", { file: frame.file, message: e.message })));
        },
      })),
    [projectId, cwd, store, navigate, t],
  );
}

/**
 * Cores e forma compacta do log, pelas preferências e pelos padrões dos perfis (`lib/log-format.ts`).
 * O serviço não guarda o perfil que o sugeriu: os padrões de todos os perfis valem. `formatKey` muda
 * quando a tela precisa ser refeita (preferência mudou ou os perfis chegaram).
 */
function useLogFormat() {
  const settings = useUserSettings();
  const profiles = useServiceProfiles();
  const patterns = useRef(NO_PATTERNS);
  useEffect(() => {
    patterns.current = logPatterns(profiles.data);
  }, [profiles.data]);
  const color = settings.serviceLogColors;
  const compact = settings.serviceLogCompact;
  const format = useCallback(
    (write: (text: string) => void): OutputTransform =>
      new LogFormatter(write, { color, compact, patterns: () => patterns.current }),
    [color, compact],
  );
  const loaded = profiles.isPending ? "-" : "p";
  return {
    compact,
    format: color || compact ? format : undefined,
    formatKey: `${color ? "c" : ""}${compact ? "k" : ""}:${loaded}`,
  };
}

// O addon de busca só carrega quando a busca abre (fora da carga da abertura).
function LogSearch({
  term,
  inputRef,
  onClose,
}: {
  term: Terminal | undefined;
  inputRef: RefObject<HTMLInputElement | null>;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [addon, setAddon] = useState<SearchAddon>();
  const [result, setResult] = useState<{ index: number; count: number } | null>(null);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!term) return;
    let disposed = false;
    let loaded: SearchAddon | undefined;
    void import("@xterm/addon-search").then(({ SearchAddon }) => {
      if (disposed) return;
      loaded = new SearchAddon({ highlightLimit: 1000 });
      term.loadAddon(loaded);
      loaded.onDidChangeResults(({ resultIndex, resultCount }) => setResult({ index: resultIndex, count: resultCount }));
      setAddon(loaded);
    });
    return () => {
      disposed = true;
      loaded?.clearDecorations();
      loaded?.dispose();
      setAddon(undefined);
      // Outro terminal (outro serviço ou outra execução): o "3/10" da busca anterior não vale mais.
      setResult(null);
    };
  }, [term]);

  const options = () => {
    const colors = colorResolver(box.current ?? document.body);
    const active = colors.resolve("--ui-primary").hex;
    const match = colors.resolve("--cancelled").hex;
    colors.done();
    return {
      decorations: {
        matchBackground: match,
        matchOverviewRuler: match,
        activeMatchBackground: active,
        activeMatchColorOverviewRuler: active,
      },
    };
  };
  const find = (direction: "next" | "previous", text = query, incremental = false) => {
    if (!addon) return;
    if (!text) {
      addon.clearDecorations();
      setResult(null);
      return;
    }
    if (direction === "next") addon.findNext(text, { ...options(), incremental });
    else addon.findPrevious(text, options());
  };

  const status = !query || !result
    ? null
    : result.count === 0
      ? t("services.searchNone")
      : result.index < 0
        ? t("services.searchMany", { count: result.count })
        : t("services.searchCount", { index: result.index + 1, count: result.count });

  return (
    <div ref={box} role="search" className="flex min-w-0 items-center gap-1">
      <Input
        ref={inputRef}
        aria-label={t("services.search")}
        placeholder={t("services.search")}
        value={query}
        spellCheck={false}
        onValueChange={(text) => {
          setQuery(text);
          find("next", text, true);
        }}
        onKeyDown={(event) => {
          if (event.key === "Escape") {
            // Marcar como tratado impede que o Esc global (devolver o foco à tela) também aja.
            event.preventDefault();
            onClose();
          } else if (event.key === "Enter") {
            event.preventDefault();
            find(event.shiftKey ? "previous" : "next");
          }
        }}
        className="h-7 min-w-0 flex-1 font-mono text-xs"
      />
      <span role="status" className="text-muted-fg shrink-0 text-xs tabular-nums">{status}</span>
      <Button aria-label={t("services.searchPrevious")} title={t("services.searchPrevious")} {...searchPreviousAction.button(() => find("previous"), { disabled: !query })} className={cx(ghost, "p-0.5")}>
        <ChevronUpIcon aria-hidden className="size-4" />
      </Button>
      <Button aria-label={t("services.searchNext")} title={t("services.searchNext")} {...searchNextAction.button(() => find("next"), { disabled: !query })} className={cx(ghost, "p-0.5")}>
        <ChevronDownIcon aria-hidden className="size-4" />
      </Button>
      <Button aria-label={t("services.searchClose")} title={t("services.searchClose")} {...searchCloseAction.button(onClose)} className={cx(ghost, "p-0.5")}>
        <XIcon aria-hidden className="size-4" />
      </Button>
    </div>
  );
}
