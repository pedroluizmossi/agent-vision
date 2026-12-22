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
  ChevronRightIcon,
  ChevronUpIcon,
  EllipsisVerticalIcon,
  ExternalLinkIcon,
  FoldersIcon,
  ListCollapseIcon,
  MinusIcon,
  PanelLeftCloseIcon,
  PanelLeftOpenIcon,
  PlayIcon,
  PlusIcon,
  SearchIcon,
  ServerIcon,
  SquareIcon,
  XIcon,
} from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { Menu, MenuContextTrigger, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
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
import { TAB_BAR_CLASS } from "./TabStrip";
import { openExternal } from "@/lib/links";
import { LogFormatter, NO_PATTERNS, logPatterns } from "@/lib/log-format";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { findFrames, framePatterns } from "@/lib/stack-trace";
import { openProjectFile, useWorkspaceStore } from "@/lib/task-workspace";
import { useProjects, useTask } from "@/lib/daemon";
import { taskName } from "@/lib/task-name";
import { elapsed } from "@/lib/format";
import { firstProject, type FolderSection } from "@/lib/project-tree";
import { useScope } from "@/lib/workspaces";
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
  useCreateService,
  usePendingServiceActions,
  useServiceAction,
  useServiceProfiles,
  useServiceSuggestions,
  useResourceUsage,
  useServices,
  usageParts,
  type ServiceAction,
} from "@/lib/services";
import { toolWindows, useLayout } from "@/lib/tool-windows";
import { ServiceDialog, suggestionInput } from "./ServiceDialog";
import { useProjectSections } from "./ProjectSelect";
import { SuggestionDetail, SuggestionList } from "./ServiceSuggestionPane";
import { ThemedTerminalScreen, type OutputTransform, type TerminalLink } from "./TerminalView";
import { ToolWindowMenu, useToolWindow } from "./workbench/ToolWindowMenu";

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
 * estado que o daemon informa, à direita o log ao vivo do escolhido (o mesmo xterm dos terminais). As
 * sugestões do projeto usam as mesmas duas colunas: a lista à esquerda, a revisão da escolhida à direita.
 */
export function ServicesPanel() {
  const { t } = useTranslation();
  const services = useServices();
  const scope = useScope();
  const allProjects = useProjects().data ?? [];
  const projects = allProjects.filter((project) => scope.includes(project.id));
  const run = useServiceAction();
  const pending = usePendingServiceActions();
  const layout = useLayout();
  const info = useToolWindow();
  const [selectedId, setSelectedId] = usePersistentState<string | null>(SELECTED_SERVICE_KEY, null);
  // A sugestão em revisão, guardada como foi mostrada: se os arquivos do projeto mudarem com ela na tela,
  // os botões ainda criam o que a pessoa leu.
  const [review, setReview] = useState<{ projectId: string; suggestion: ServiceSuggestion } | null>(null);
  const [createError, setCreateError] = useState<string | null>(null);
  const showReview = useCallback((next: typeof review) => {
    setReview(next);
    setCreateError(null);
  }, []);
  const select = useCallback((id: string) => {
    setSelectedId(id);
    showReview(null);
  }, [setSelectedId, showReview]);
  // O mural ao vivo escolhe o serviço daqui com a janela já aberta.
  useEffect(() => onServiceSelected(select), [select]);
  // A lista recolhida deixa a janela inteira para o log; a escolha fica guardada.
  const [listOpen, setListOpen] = usePersistentState("av.services.list", true);
  useActionHandler("services.toggleList", () => setListOpen((open) => !open));
  // Criar é o formulário daqui; editar e apagar são ações do serviço (`ServiceActionHost`).
  const [dialog, setDialog] = useState<DialogState>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});

  // Com um espaço de trabalho escolhido, só os serviços dos projetos dele; o escolhido (pelo mural) fica à vista.
  const list = (services.data ?? []).filter((s) => scope.includes(s.project_id) || s.id === selectedId);
  const showUsage = useUserSettings().serviceUsage;
  const usage = useResourceUsage(showUsage && list.some((s) => hasProcess(s.status))).data;
  const byId = new Map(list.map((service) => [service.id, service]));
  const selected = (selectedId ? byId.get(selectedId) : undefined) ?? list[0] ?? null;
  const groups = groupByProject(list, allProjects);
  // As pastas da lateral, só as que têm serviço; o que sobra (projeto fora do espaço ou apagado) vai no fim.
  const sections = useProjectSections(projects);
  const placed = new Set(projects.map((p) => p.id));
  const folders: FolderSection<Group>[] = [
    ...sections.map((s) => ({ ...s, items: s.items.flatMap((p) => groups.find((g) => g.projectId === p.id) ?? []) })),
    { path: "other", name: "", items: groups.filter((g) => !placed.has(g.projectId)) },
  ].filter((s) => s.items.length > 0);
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
    select(service.id);
    setErrors(({ [service.id]: _, ...rest }) => rest);
    run.mutate(
      { id: service.id, action },
      { onError: (e) => setErrors((all) => ({ ...all, [service.id]: e.message })) },
    );
  };
  const ready = (action: ServiceAction) => list.filter((s) => scope.includes(s.project_id) && canRunService(s, action, !!pending[s.id]));
  const startable = ready("start");
  const stoppable = ready("stop");
  const performAll = (action: ServiceAction, targets: Service[]) => {
    const ids = new Set(targets.map((s) => s.id));
    setErrors((all) => Object.fromEntries(Object.entries(all).filter(([id]) => !ids.has(id))));
    for (const { id, name } of targets) {
      // `mutateAsync`: o aviso do `mutate` só vale para a última chamada, e cada serviço guarda o próprio erro.
      run.mutateAsync({ id, action }).catch((e: Error) => {
        setErrors((all) => ({ ...all, [id]: e.message }));
        toast.error(t("services.allError", { name }), { description: e.message });
      });
    }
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
  const suggestProject = known(suggestFor) ?? contextProject ?? firstProject(projects)?.id ?? null;
  const empty = list.length === 0;
  const { data: suggestions, isPending: searching } = useServiceSuggestions(services.isSuccess ? suggestProject : null);
  const [suggestionsOpen, setSuggestionsOpen] = usePersistentState("av.services.suggestions", false);
  const reviewing = review && review.projectId === suggestProject ? review.suggestion : null;
  // Sem serviços não há log para mostrar: a primeira sugestão já abre em revisão.
  const first = suggestions?.[0];
  useEffect(() => {
    if (services.isSuccess && empty && !reviewing && first && suggestProject) showReview({ projectId: suggestProject, suggestion: first });
  }, [services.isSuccess, empty, reviewing, first, suggestProject, showReview]);
  const create = useCreateService();
  const createSuggested = async (start: boolean) => {
    if (!review || create.isPending) return;
    const input = suggestionInput(review.suggestion);
    // Sugestão sem nome ou comando não vira serviço: o formulário diz o que falta.
    if (typeof input === "string") return openNew(review.projectId, review.suggestion);
    setCreateError(null);
    try {
      const { id } = await create.mutateAsync({ projectId: review.projectId, input });
      select(id);
      if (start) run.mutate({ id, action: "start" }, { onError: (e) => setErrors((all) => ({ ...all, [id]: e.message })) });
    } catch (e) {
      setCreateError(e instanceof Error ? e.message : String(e));
    }
  };
  // Sem serviços, a lista é o único caminho: o recolhimento guardado não vale.
  const showList = listOpen || empty;
  const suggestionList = suggestProject && (
    <SuggestionList
      projects={projects}
      projectId={suggestProject}
      onProject={setSuggestFor}
      selected={reviewing}
      onSelect={(suggestion) => showReview({ projectId: suggestProject, suggestion })}
    />
  );

  const renderGroup = (group: Group) => (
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
            onClick={() => openNew(group.projectId)}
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
            selected={!reviewing && service.id === selected?.id}
            onSelect={() => select(service.id)}
          />
        ))}
      </ul>
    </section>
  );

  return (
    <section aria-label={t("services.title")} className="bg-bg flex h-full min-h-0 flex-col">
      <header className={TAB_BAR_CLASS}>
        <ServerIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
        <h2 className="truncate px-1 text-sm font-medium">{t("services.title")}</h2>
        <div className="ms-auto flex shrink-0 items-center gap-1">
          <Button
            aria-label={t("services.new")}
            title={t("services.new")}
            onClick={() => openNew(contextProject)}
            disabled={projects.length === 0}
            className={ghost}
          >
            <PlusIcon aria-hidden className="size-4" />
          </Button>
          {list.length > 1 && (
            <>
              <Button onClick={() => performAll("start", startable)} disabled={startable.length === 0}
                title={t("services.startAllHint")} className="h-7 gap-1 px-2 text-xs">
                <PlayIcon aria-hidden className="size-3.5" /> <span>{t("services.startAll", { count: startable.length })}</span>
              </Button>
              <Button onClick={() => performAll("stop", stoppable)} disabled={stoppable.length === 0}
                className="h-7 gap-1 px-2 text-xs">
                <SquareIcon aria-hidden className="size-3.5" /> <span>{t("services.stopAll", { count: stoppable.length })}</span>
              </Button>
            </>
          )}
          {list.length > 0 && (
            <Button
              aria-label={listOpen ? t("services.hideList") : t("services.showList")}
              title={listOpen ? t("services.hideList") : t("services.showList")}
              aria-expanded={listOpen}
              onClick={() => setListOpen(!listOpen)}
              className={ghost}
            >
              {listOpen ? <PanelLeftCloseIcon aria-hidden className="size-4" /> : <PanelLeftOpenIcon aria-hidden className="size-4" />}
            </Button>
          )}
          <ToolWindowMenu id="services" />
          <Button aria-label={t("services.hide")} title={t("services.hide")} onClick={() => toolWindows.hide("services")} className={ghost}>
            <MinusIcon aria-hidden className="size-4" />
          </Button>
        </div>
      </header>

      {services.isError ? (
        <p role="alert" className="text-failed p-4 text-sm">
          {t("services.loadError", { message: services.error.message })}
        </p>
      ) : services.isPending ? null : empty && !suggestProject ? (
        <p className="text-muted-fg p-4 text-sm">{t("services.empty")} {t("services.emptyNoProjects")}</p>
      ) : (
        <div
          className={cx(
            "grid min-h-0 flex-1",
            !showList
              ? "grid-cols-1 grid-rows-[minmax(0,1fr)]"
              : side
                ? "grid-rows-[minmax(0,2fr)_minmax(0,3fr)]"
                : "grid-cols-[minmax(14rem,20rem)_minmax(0,1fr)]",
          )}
        >
          <nav
            aria-label={empty ? t("services.suggestions") : t("services.list")}
            hidden={!showList}
            // Sem espaço no topo: o cabeçalho fixo das sugestões pararia abaixo dele, e o texto rolado apareceria na fresta.
            className={cx("border-line min-h-0 overflow-y-auto pb-1", side ? "border-b" : "border-e", !showList && "hidden")}
          >
            {folders.map((folder) => folder.name ? (
              <section key={folder.path} aria-label={t("sidebar.folder", { name: folder.name })} className="border-line border-b pt-1 last:border-0">
                <p title={folder.path} className="text-muted-fg flex min-w-0 items-center gap-1.5 px-3 py-0.5 text-xs font-semibold">
                  <FoldersIcon aria-hidden className="size-3.5 shrink-0" />
                  <span className="truncate">{folder.name}</span>
                </p>
                {folder.items.map(renderGroup)}
              </section>
            ) : folder.items.map(renderGroup))}
            {empty ? (
              <>
                {suggestionList}
                {reviewing && (
                  <Button onClick={() => openNew(suggestProject)} className={cx(ghost, "mx-2 mt-1 gap-1.5 px-2 text-xs")}>
                    <PlusIcon aria-hidden className="size-3.5" /> {t("services.manual")}
                  </Button>
                )}
              </>
            ) : (
              // Com outro projeto para escolher, a seção vale mesmo sem sugestões neste.
              (projects.length > 1 || !!suggestions?.length) && (
                <div className="border-line mt-1 border-t py-1">
                  <button
                    type="button"
                    aria-expanded={suggestionsOpen}
                    onClick={() => setSuggestionsOpen(!suggestionsOpen)}
                    className="text-muted-fg hover:text-fg focus-visible:outline-primary flex w-full items-center gap-1 px-2 py-1 text-start text-xs font-medium focus-visible:outline-2"
                  >
                    <ChevronRightIcon aria-hidden className={cx("size-3.5 shrink-0", suggestionsOpen && "rotate-90")} />
                    {suggestions ? t("services.suggestionsCount", { total: suggestions.length }) : t("services.suggestionsShort")}
                  </button>
                  {suggestionsOpen && suggestionList}
                </div>
              )
            )}
          </nav>
          {reviewing ? (
            <SuggestionDetail
              suggestion={reviewing}
              pending={create.isPending}
              error={createError}
              onCreate={(start) => void createSuggested(start)}
              onEdit={() => openNew(suggestProject, reviewing)}
            />
          ) : empty ? (
            <div className="flex flex-col items-start gap-3 p-4">
              <p className="text-muted-fg max-w-3xl text-sm">{t("services.empty")}</p>
              {/* Enquanto procura, sem botão: ele trocaria de lugar quando a primeira sugestão abrisse. */}
              {!searching && (
                <Button onClick={() => openNew(suggestProject)} className="bg-primary text-primary-fg border-primary">
                  <PlusIcon aria-hidden className="size-4" /> {t("services.manual")}
                </Button>
              )}
            </div>
          ) : selected && (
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
          onSaved={(saved) => select(saved.id)}
        />
      )}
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
      onClick={() =>
        void (task?.chat
          ? navigate({ to: "/chat/$taskId", params: { taskId } })
          : navigate({ to: "/tasks/$taskId", params: { taskId } }))} disabled={!task}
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
}: {
  service: Service;
  usage: ServiceUsage | undefined;
  selected: boolean;
  onSelect: () => void;
}) {
  const { t } = useTranslation();
  const live = hasProcess(service.status);
  // Só os serviços com processo pedem relógio (o tempo no ar).
  const now = useNow(live ? 1000 : 60_000);
  const controls = serviceControls(service.status);
  // Com o serviço no alvo, o menu também oferece editar e apagar (`lib/actions/services.ts`).
  const target = { kind: "service", id: service.id, prepare: !!service.prepare, service } as const;
  const [status, ...meta] = statusText(t, service, now, usage);
  const name = service.name;
  return (
    <Menu>
      <MenuContextTrigger
        render={<li />}
        className={cx(
          "group flex min-w-0 items-center gap-1 rounded-sm px-2 hover:bg-[var(--av-hover-surface)]",
          selected && "bg-[var(--av-surface,var(--ui-muted))] shadow-[inset_2px_0_var(--ui-primary)]",
        )}
      >
        <button
          type="button"
          aria-current={selected || undefined}
          onClick={onSelect}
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
              onClick={() => void openExternal(portUrl(service.port!))}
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
        <MenuItem onSelect={onSelect}>{t("services.logOf", { name })}</MenuItem>
        {service.port != null && <>
          <MenuItem onSelect={() => void openExternal(portUrl(service.port!))}>{t("services.openPort", { port: service.port })}</MenuItem>
          <MenuItem onSelect={() => void copyText(portUrl(service.port!))}>{t("contextMenu.copyUrl")}</MenuItem>
        </>}
        <MenuItems target={target} />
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
          <span className="text-fg max-w-64 shrink-0 truncate font-medium" title={service.name}>{service.name}</span>
          <code className="min-w-0 flex-1 truncate font-mono" title={service.command}>{service.command}</code>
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
              onClick={() => term?.scrollToBottom()} disabled={!away}
              className={cx(ghost, "p-0.5", away && "text-primary")}
            >
              <ArrowDownToLineIcon aria-hidden className="size-3.5" />
            </Button>
          )}
          {service.started_at && !searching && (
            <Button aria-label={t("services.search")} title={t("services.search")} onClick={openSearch} className={cx(ghost, "p-0.5")}>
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
            <Button aria-label={t("services.dismissError")} title={t("services.dismissError")} onClick={onDismissError} className={cx(ghost, "p-0.5")}>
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
      <Button aria-label={t("services.searchPrevious")} title={t("services.searchPrevious")} onClick={() => find("previous")} disabled={!query} className={cx(ghost, "p-0.5")}>
        <ChevronUpIcon aria-hidden className="size-4" />
      </Button>
      <Button aria-label={t("services.searchNext")} title={t("services.searchNext")} onClick={() => find("next")} disabled={!query} className={cx(ghost, "p-0.5")}>
        <ChevronDownIcon aria-hidden className="size-4" />
      </Button>
      <Button aria-label={t("services.searchClose")} title={t("services.searchClose")} onClick={onClose} className={cx(ghost, "p-0.5")}>
        <XIcon aria-hidden className="size-4" />
      </Button>
    </div>
  );
}
