import { useScope } from "@/lib/workspaces";
import { ActionButton } from "./ActionButton";
import { SessionMenu } from "@/components/menus/SessionMenu";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { DesktopBadge } from "./DesktopBadge";
import { SegmentedControl, SegmentedControlItem, SegmentedControlIndicator } from "@ui-sdk/react/segmented-control";
import { Select, SelectTrigger, SelectValue, SelectContent, SelectItem } from "@ui-sdk/react/select";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { LayoutGridIcon, ListIcon, PinIcon, PinOffIcon } from "lucide-react";
import { plainText } from "@/lib/work-item-list";
import { projectOf } from "@/lib/projects";
import { stalledFor } from "@/lib/stall";
import { Markdown } from "./Content";
import { LiveTimeline } from "./LiveTimeline";
import { memo, useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { ActivityIcon, AlertTriangleIcon, BrainIcon, CheckCircle2Icon, ChevronDownIcon, ChevronRightIcon, ExternalLinkIcon, HourglassIcon, WrenchIcon, Maximize2Icon, Minimize2Icon, RadioIcon, ScrollTextIcon, SendIcon, ServerIcon } from "lucide-react";
import { AGENT_LABEL, isSettled, succeeded, type ActiveSession, type Project, type Service, type ServiceUsage, type Task } from "@/api";
import { useChats, useRunningActivity, useProjects, useTaskActivity, useTasks } from "@/lib/daemon";
import { isUserChat } from "@/lib/chats";
import { openExternal } from "@/lib/links";
import { toolAction, toolDetail, activityItems, byStart, liveLines, minutesSince, type LiveLine } from "@/lib/live";
import { logPatterns } from "@/lib/log-format";
import { useServiceTail, type TailEntry } from "@/lib/service-live";
import {
  SERVICE_DOT,
  hasProcess,
  portUrl,
  selectService,
  type ServiceAction,
  usePendingServiceActions,
  useServiceAction,
  useServiceProfiles,
  useResourceUsage,
  useServices,
  usageParts,
} from "@/lib/services";
import { useActiveSessions } from "@/lib/sessions";
import { subagentDuration, subagentRows, useCliSubagents, type SubagentRow } from "@/lib/cli-subagents";
import { backgroundCount } from "@/lib/sidebar-sessions";
import { toolWindows } from "@/lib/tool-windows";
import { useUserSettings } from "@/lib/settings-context";
import { isRunning, useJobs } from "@/lib/jobs";
import { JobItem } from "./JobItem";
import { runAction } from "@/lib/actions";
import { count, compactCount, basename, duration, elapsed, relative, shortId } from "@/lib/format";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { taskTitle } from "@/lib/task-actions";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { AgentChip, StatusBadge } from "./StatusBadge";
import { AgentFace, TaskFace, TaskCli, TaskMark } from "./TaskFace";
import { TaskWorkChip } from "./WorkTrail";
import { waitText, waitsForYou, WaitReason } from "./WaitReason";
import { StallBadge } from "./StallBadge";
import { QuestionBadge } from "./QuestionBadge";

/** Uma subtarefa que terminou segue na faixa da tarefa mãe por este tempo. */
const SUBTASK_LINGER_MS = 5 * 60_000;
/** Quantos pontos a faixa de ajudantes mostra recolhida. */
const HELPER_DOTS = 8;
/** Quantas tarefas terminadas o mural vazio lista. */
const RECENT_LIMIT = 5;
/** Até este número de cartões numa seção, eles ficam mais altos para ocupar a tela. */
const ROOMY_MAX = 3;
const CARD = "border-line flex min-w-0 flex-col rounded-lg border";
const GRID = "flex flex-wrap items-start gap-3";
// Log precisa de largura: os cartões de serviço são mais largos que os de tarefa.
const SERVICE_GRID = "grid gap-3 [grid-template-columns:repeat(auto-fit,minmax(min(100%,34rem),1fr))]";
const cardButton = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/** Altura do cartão: a tela toda no foco, mais alto com poucos cartões, compacto na grade cheia. */
const cardSize = (focused: boolean, roomy: boolean, compact: boolean) =>
  focused ? "h-full min-h-0" : compact ? "w-full" : roomy ? "max-h-[max(22rem,60vh)] flex-[1_1_26rem]" : "max-h-96 flex-[1_1_24rem]";

interface CardFrame {
  compact: boolean;
  pin?: ReactNode;
  projectName?: string;

  /** O cartão ocupa a tela inteira (modo foco). */
  focused: boolean;
  /** Poucos cartões na seção: mais altura para cada um. */
  roomy: boolean;
  onFocus: () => void;
}

/**
 * Mural: serviços com processo no daemon (fim do log pelo WebSocket de cada um) numa faixa própria,
 * e as tarefas ativas (atividade pelo WebSocket) e as sessões locais das CLIs mexidas há
 * pouco (relidas a cada 30 s). Os ajudantes de cada cartão (subagents de uma sessão, subtarefas e
 * subagentes da CLI de uma tarefa) ficam numa faixa dentro dele, e não como cartões soltos. Com poucos cartões eles
 * crescem para ocupar a tela; o modo foco mostra um só, na área inteira, até sair (botão ou Esc),
 * com os ajudantes numa coluna ao lado.
 */
export function LiveWall() {
  const { t } = useTranslation();
  // Cartões que entram, saem e mudam de lugar conforme tarefas, sessões e serviços começam e terminam.
  const flipServices = useFlip<HTMLUListElement>();
  const flipAgents = useFlip<HTMLUListElement>();
  const scope = useScope();
  const projects = useProjects().data ?? [];
  const boardTasks = useTasks(true, scope.param).data;
  const chats = useChats(true, scope.param).data;
  // Chats do usuário ficam fora de `useTasks` e fora das sessões locais (`skipped`); entram aqui junto
  // com as tarefas para aparecerem enquanto trabalham e nas recém-terminadas.
  const tasks = useMemo(() => {
    const byId = new Map<string, Task>();
    for (const task of boardTasks ?? []) byId.set(task.id, task);
    for (const chat of chats ?? []) if (isUserChat(chat) && !byId.has(chat.id)) byId.set(chat.id, chat);
    return [...byId.values()];
  }, [boardTasks, chats]);
  const minutes = Number(useUserSettings().liveSessionMinutes);
  const sessionsQuery = useActiveSessions(minutes);
  // A sessão de uma tarefa do av já está no mural como a própria tarefa. O daemon manda da mais ativa para
  // a menos. Dentro de cada grupo, a ordem de início evita mover o cartão a cada linha de log.
  const sessions = (sessionsQuery.data ?? []).filter((session) => !session.task_id && scope.includes(projectOf(session.cwd, projects)?.id)).sort(byStart);
  // As subtarefas aparecem na faixa da tarefa mãe; ligado, ganham também um cartão próprio.
  const [subtaskCards, setSubtaskCards] = usePersistentState("av.live.subtaskCards", false);
  const { running, active, hasSubtasks, children } = useMemo(() => {
    const running = tasks.filter((task) => !isSettled(task.status));
    const ids = new Set(running.map((task) => task.id));
    const nested = (task: Task) => !!task.parent_id && ids.has(task.parent_id);
    // Sem a mãe no mural, a subtarefa vira cartão.
    const active = subtaskCards ? running : running.filter((task) => !nested(task));
    const children = new Map<string, Task[]>();
    for (const task of tasks) {
      if (!task.parent_id) continue;
      const group = children.get(task.parent_id) ?? [];
      group.push(task);
      children.set(task.parent_id, group);
    }
    return { running, active, hasSubtasks: running.some(nested), children };
  }, [tasks, subtaskCards]);

  const services = (useServices().data ?? [])
    .filter((service) => scope.includes(service.project_id) && hasProcess(service.status))
    .sort((a, b) => (a.started_at ?? "").localeCompare(b.started_at ?? ""));
  const { serviceUsage: showUsage, liveJobs } = useUserSettings();
  const jobs = (useJobs().data ?? []).filter(isRunning);
  const jobStrip = liveJobs ? jobs : [];
  const usage = useResourceUsage(showUsage && services.length > 0).data;
  const profiles = useServiceProfiles().data;
  // Estável entre renders: trocar de padrões faz o cartão reler o log.
  const patterns = useMemo(() => logPatterns(profiles).lines, [profiles]);
  const busy = running.length > 0 || sessions.length > 0 || services.length > 0 || jobStrip.length > 0;
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!busy) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [busy]);

  const subtasksOf = (parent: Task) => (children.get(parent.id) ?? []).filter((task) =>
    !isSettled(task.status) || (!!task.finished_at && now - Date.parse(task.finished_at) < SUBTASK_LINGER_MS),
  );
  const [savedView, setView] = usePersistentState("av.live.view", "grid");
  const view = savedView === "list" ? "list" : "grid";
  const [filter, setFilter] = useState("all");
  const [project, setProject] = useState("");
  const [agent, setAgent] = useState("");
  const [pinned, setPinned] = useState<string[]>([]);
  const threshold = Number(useUserSettings().stallMinutes);
  const activity = useRunningActivity(threshold > 0 && running.some((task) => task.status === "running")).data;
  const cards: {
    key: string;
    kind: "service" | "agent";
    state: "servicesFilter" | "running" | "waitingFilter" | "other";
    alert?: boolean;
    projectId?: string;
    task?: Task;
    session?: ActiveSession;
    render: (frame: CardFrame) => ReactNode;
  }[] = [
    ...services.map((service) => ({
      key: `service:${service.id}`,
      kind: "service" as const,
      state: "servicesFilter" as const,
      projectId: service.project_id,
      render: (frame: CardFrame) => (
        <ServiceCard
          key={service.id}
          service={service}
          usage={showUsage ? usage?.services[service.id] : undefined}
          project={projects.find((p) => p.id === service.project_id)}
          patterns={patterns}
          now={now}
          {...frame}
        />
      ),
    })),
    ...active.map((task) => ({
      key: `task:${task.id}`,
      kind: "agent" as const,
      task,
      projectId: projectOf(task.origin_dir ?? task.cwd, projects)?.id,
      state: task.status === "running" && !waitsForYou(task) ? "running" as const : "waitingFilter" as const,
      alert: task.status === "blocked" || task.asking || waitsForYou(task) || stalledFor(task, activity, threshold, now) != null,
      render: (frame: CardFrame) => (
        <LiveCard key={task.id} task={task} subtasks={subtasksOf(task)} now={now} {...frame} />
      ),
    })),
    ...sessions.map((session) => ({
      key: `session:${session.agent}:${session.id}`,
      kind: "agent" as const,
      session,
      projectId: projectOf(session.cwd, projects)?.id,
      state: session.phase === "waiting" ? "waitingFilter" as const
        : session.phase === "running" || session.phase === "background" ? "running" as const : "other" as const,
      alert: session.recent?.at(-1)?.kind === "error",
      render: (frame: CardFrame) => <SessionCard key={`${session.agent}:${session.id}`} session={session} now={now} {...frame} />,
    })),
  ];
  const [collapsed, setCollapsed] = usePersistentState<{ services?: boolean; agents?: boolean; jobs?: boolean }>("av.live.collapsed", {});
  const toggle = (section: "services" | "agents" | "jobs") => setCollapsed((all) => ({ ...all, [section]: !all[section] }));
  const [focusKey, setFocusKey] = useState<string | null>(null);
  // O cartão em foco pode sumir (tarefa terminou, serviço parou): o mural volta sozinho.
  const focused = cards.find((card) => card.key === focusKey);
  const scoped = cards.filter((card) => (!project || project === card.projectId)
    && (!agent || agent === (card.task ?? card.session)?.agent));
  const filters = ["all", "running", "waitingFilter", "servicesFilter", "alerts"];
  type Card = (typeof cards)[number];
  const matches = (card: Card, value: string) => value === "all" || (value === "alerts" ? card.alert : card.state === value);
  const visible = scoped.filter((card) => matches(card, filter));
  const serviceCards = visible.filter((card) => card.kind === "service");
  const compactByDefault = (card: Card) =>
    !card.alert && !pinned.includes(card.key) && (card.state === "waitingFilter" || card.session?.phase === "ended");
  const priority = (card: Card) => {
    if (pinned.includes(card.key)) return 0;
    if (card.alert) return 1;
    if (card.state === "running") return 2;
    return compactByDefault(card) ? 4 : 3;
  };
  const agentCards = visible.filter((card) => card.kind === "agent").sort((a, b) => priority(a) - priority(b));
  const frame = (card: Card, total: number): CardFrame => {
    const fixed = pinned.includes(card.key);
    const Pin = fixed ? PinOffIcon : PinIcon;
    const name = card.session?.title || (card.task ? taskTitle(card.task) : t("session.untitled"));
    const label = t(fixed ? "live.unpin" : "live.pin", { name });
    return {
      focused: false,
      compact: view === "list" || (compactByDefault(card) && filter === "all"),
      roomy: total <= ROOMY_MAX,
      projectName: projects.find((p) => p.id === card.projectId)?.name,
      onFocus: () => setFocusKey(card.key),
      pin: card.kind === "agent" && (
        <Button className={cx(cardButton, fixed && "text-primary")} aria-label={label} title={label} aria-pressed={fixed}
          onClick={() => setPinned((prev) => fixed ? prev.filter((key) => key !== card.key) : [...prev, card.key])}>
          <Pin aria-hidden className="size-3.5" />
        </Button>
      ),
    };
  };
  const reset = () => { setAgent(""); setProject(""); setFilter("all"); };
  const filtered = !!project || !!agent || filter !== "all";
  const timeline = (!serviceCards.length || !collapsed.agents) && view === "grid" && agentCards.length <= ROOMY_MAX
    && agentCards.some(({ task, session }) => task || session?.started_at || session?.recent.some((line) => line.at));
  const leaveOnEscape = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !focused) return;
    event.stopPropagation();
    setFocusKey(null);
  };

  return (
    <section
      className={cx("@container/wall flex min-h-0 flex-col gap-4 px-4 py-6 md:px-8", focused ? "h-full overflow-hidden" : "overflow-y-auto")}
      onKeyDown={leaveOnEscape}
    >
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0">
          <h1 className="flex items-center gap-2 text-xl font-semibold">
            <RadioIcon aria-hidden className="text-running size-5" /> {t("live.title")}
          </h1>
          <p className="text-muted-fg text-sm">{t("live.hint", { count: minutes })}</p>
        </div>
        <div className="flex flex-wrap items-center gap-3">
          {!focused && (
            <SegmentedControl aria-label={t("live.view")} value={view} onValueChange={(v) => v && setView(v)}>
              <SegmentedControlIndicator />
              <SegmentedControlItem value="grid"><LayoutGridIcon aria-hidden className="size-3.5" />{t("live.grid")}</SegmentedControlItem>
              <SegmentedControlItem value="list"><ListIcon aria-hidden className="size-3.5" />{t("live.list")}</SegmentedControlItem>
            </SegmentedControl>
          )}
          {hasSubtasks && !focused && (
            <label className="flex items-center gap-2 text-sm">
              <Switch checked={subtaskCards} onCheckedChange={setSubtaskCards} aria-label={t("live.subtaskCards")}>
                <SwitchThumb />
              </Switch>
              {t("live.subtaskCards")}
            </label>
          )}
        </div>
      </header>
      {!focused && (busy || filtered) && (
        <div className="border-line flex flex-wrap items-center gap-2 border-b pb-3">
          <div role="group" aria-label={t("live.filter")} className="flex flex-wrap gap-1">
            {filters.map((value) => (
              <Button key={value} aria-pressed={filter === value} onClick={() => setFilter(value)}
                className="text-muted-fg aria-pressed:bg-muted aria-pressed:text-fg aria-pressed:border-line h-8 border-transparent bg-transparent px-2 shadow-none">
                {t(`live.${value}`)}{" "}
                <span className={cx("tabular-nums", value === "running" && "text-running", value === "alerts" && "text-failed")}>
                  {count(scoped.filter((card) => matches(card, value)).length)}
                </span>
              </Button>
            ))}
          </div>
          <div className="ms-auto flex flex-wrap gap-2">
            <WallSelect name={t("live.filterProject")} label={t("live.projects")} value={project} change={setProject}
              options={projects.map((p) => ({ value: p.id, label: p.name }))} />
            <WallSelect name={t("live.filterAgent")} label={t("live.providers")} value={agent} change={setAgent}
              options={Object.entries(AGENT_LABEL).map(([value, label]) => ({ value, label }))} />
          </div>
        </div>
      )}
      {sessionsQuery.isError && <p role="alert" className="text-failed text-sm">{t("live.sessionsError")}</p>}
      {filtered && visible.length === 0 && !focused ? (
        <div className="text-muted-fg flex flex-wrap items-center justify-center gap-3 py-8 text-sm">
          {t("live.noMatches")} <Button onClick={reset}>{t("live.reset")}</Button>
        </div>
      ) : !busy ? (
        !sessionsQuery.isPending && <LiveEmpty tasks={tasks} />
      ) : focused ? (
        <ul aria-label={t("live.title")} className="grid min-h-0 flex-1 grid-cols-1 grid-rows-1">
          {focused.render({ compact: false, projectName: projects.find((p) => p.id === focused.projectId)?.name, focused: true, roomy: false, onFocus: () => setFocusKey(null) })}
        </ul>
      ) : (
        <>
          {!filtered && jobStrip.length > 0 && (
            <section aria-labelledby="live-jobs" className="flex flex-col gap-2">
              <SectionTitle id="live-jobs" open={!collapsed.jobs} onToggle={() => toggle("jobs")}>
                <ActivityIcon aria-hidden className="size-3.5" /> {t("live.jobs", { count: jobStrip.length })}
              </SectionTitle>
              {!collapsed.jobs && (
                <ul aria-labelledby="live-jobs" className="grid grid-cols-[repeat(auto-fill,minmax(18rem,1fr))] gap-2">
                  {jobStrip.map((job) => <JobItem key={job.id} job={job} className="border-line rounded-lg border" />)}
                </ul>
              )}
            </section>
          )}
          <div className={cx("grid min-w-0 grid-cols-1 items-start gap-4 empty:hidden", timeline && "@min-[62rem]/wall:grid-cols-[minmax(0,1fr)_20rem]")}>
            {agentCards.length > 0 && (
              <section aria-labelledby={serviceCards.length ? "live-agents" : undefined} className="flex min-w-0 flex-col gap-2">
                {/* Só há o que separar (e recolher) quando as duas faixas aparecem. */}
                {serviceCards.length > 0 && (
                  <SectionTitle id="live-agents" open={!collapsed.agents} onToggle={() => toggle("agents")}>
                    {t("live.agents", { count: agentCards.length })}
                  </SectionTitle>
                )}
                {(serviceCards.length === 0 || !collapsed.agents) && (
                  <ul ref={flipAgents} aria-label={t("live.title")} className={view === "list" ? "flex flex-col gap-2" : GRID}>
                    {agentCards.map((card) => card.render(frame(card, agentCards.length)))}
                  </ul>
                )}
              </section>
            )}
            {timeline && (
              <LiveTimeline tasks={agentCards.flatMap((c) => c.task ?? [])} sessions={agentCards.flatMap((c) => c.session ?? [])} focus={setFocusKey} />
            )}
          </div>
          {serviceCards.length > 0 && (
            <section aria-labelledby="live-services" className="flex flex-col gap-2">
              <SectionTitle id="live-services" open={!collapsed.services} onToggle={() => toggle("services")}>
                <ServerIcon aria-hidden className="size-3.5" /> {t("live.services", { count: serviceCards.length })}
              </SectionTitle>
              {!collapsed.services && (
                <ul ref={flipServices} aria-labelledby="live-services" className={view === "list" ? "grid gap-2" : SERVICE_GRID}>
                  {serviceCards.map((card) => card.render(frame(card, serviceCards.length)))}
                </ul>
              )}
            </section>
          )}
          {!filtered && visible.length <= ROOMY_MAX && <LiveEmpty tasks={tasks} recentOnly />}
        </>
      )}
    </section>
  );
}

function WallSelect({ name, label, value, options, change }: {
  /** O que o seletor filtra (o nome acessível); `label` é a opção "todos". */
  name: string; label: string; value: string; options: { value: string; label: string }[]; change: (v: string) => void;
}) {
  const items = [{ value: "", label }, ...options];
  return (
    <Select value={value} onValueChange={(v) => change(v ?? "")} items={items}>
      <SelectTrigger aria-label={name} title={name} className="max-w-52 text-xs"><SelectValue /></SelectTrigger>
      <SelectContent>
        {items.map((item) => <SelectItem key={item.value} value={item.value}>{item.label}</SelectItem>)}
      </SelectContent>
    </Select>
  );
}

/** Título de uma faixa do mural; clicar recolhe ou mostra os cartões dela. */
function SectionTitle({ id, open, onToggle, children }: { id: string; open: boolean; onToggle: () => void; children: ReactNode }) {
  const Chevron = open ? ChevronDownIcon : ChevronRightIcon;
  return (
    <h2 id={id} className="text-muted-fg text-xs font-medium">
      <button type="button" aria-expanded={open} onClick={onToggle} className="hover:text-fg flex items-center gap-1.5">
        <Chevron aria-hidden className="size-3.5" /> {children}
      </button>
    </h2>
  );
}

/** O botão que põe o cartão na tela inteira, ou o devolve ao mural. */
function FocusButton({ name, focused, onFocus }: { name: string; focused: boolean; onFocus: () => void }) {
  const { t } = useTranslation();
  const label = focused ? t("live.unfocus") : t("live.focus", { name });
  return (
    <Button autoFocus={focused} className={cardButton} aria-label={label} title={label} aria-pressed={focused} onClick={onFocus}>
      {focused ? <Minimize2Icon aria-hidden className="size-4" /> : <Maximize2Icon aria-hidden className="size-4" />}
    </Button>
  );
}

/**
 * Mantém a lista no fim enquanto o usuário não rola para cima para ler. Rola a própria lista (e não
 * `scrollIntoView`, que também move a página e, nos navegadores novos, devolve uma Promise: devolvida
 * por um efeito, ela quebra a tela ao desmontar).
 */
function useStickToEnd<T extends HTMLElement>(dep: unknown) {
  const ref = useRef<T>(null);
  const stuck = useRef(true);
  useEffect(() => {
    const el = ref.current;
    if (el && stuck.current) el.scrollTop = el.scrollHeight;
  }, [dep]);
  const onScroll = () => {
    const el = ref.current;
    if (el) stuck.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
  };
  return { ref, onScroll };
}

/** Nada rodando: convite para delegar e as últimas tarefas que terminaram. */
function LiveEmpty({ tasks, recentOnly }: { tasks: Task[]; recentOnly?: boolean }) {
  const { t } = useTranslation();
  const now = Date.now();
  const recent = tasks
    .filter((task) => succeeded(task.status) || task.status === "failed")
    .sort((a, b) => (b.finished_at ?? b.created_at).localeCompare(a.finished_at ?? a.created_at))
    .slice(0, RECENT_LIMIT);
  return (
    <div className={recentOnly ? "empty:hidden" : "flex flex-col items-center gap-6 py-10"}>
      {!recentOnly && <div className="flex max-w-md flex-col items-center gap-3 text-center">
        <span className="bg-muted text-muted-fg flex size-12 items-center justify-center rounded-pill">
          <RadioIcon aria-hidden className="size-6" />
        </span>
        <h2 className="text-base font-semibold">{t("live.emptyTitle")}</h2>
        <p className="text-muted-fg text-sm">{t("live.emptyText")}</p>
        <Button className="bg-primary text-primary-fg border-primary" onClick={() => runAction("tasks.delegate")}>
          <SendIcon aria-hidden className="size-4" /> {t("live.delegate")}
        </Button>
      </div>}
      {recent.length > 0 && (
        <section aria-labelledby="live-recent" className={cx("flex w-full flex-col gap-2", !recentOnly && "max-w-2xl")}>
          <h3 id="live-recent" className="text-muted-fg text-xs font-medium">{t("live.recent")}</h3>
          <ul aria-labelledby="live-recent" className="border-line divide-line flex flex-col divide-y rounded-lg border">
            {recent.map((task) => (
              <li key={task.id}>
                <TaskMenu task={task}><Link
                  to={task.chat ? "/chat/$taskId" : "/tasks/$taskId"}
                  params={{ taskId: task.id }}
                  className="hover:bg-muted flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2 text-sm no-underline"
                >
                  <StatusBadge status={task.status} />
                  <TaskMark task={task} metadata showName />
                  <TaskCli task={task} />
                  <span className="min-w-0 flex-1 truncate">{taskTitle(task)}</span>
                  <time dateTime={task.finished_at ?? task.created_at} className="text-muted-fg shrink-0 text-xs tabular-nums">
                    {relative(task.finished_at ?? task.created_at, now)}
                  </time>
                </Link></TaskMenu>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

/** Selo que separa as tarefas e chats do av das sessões abertas direto na CLI. */
function SourceBadge({ kind = "task" }: { kind?: "task" | "chat" | "session" }) {
  const { t } = useTranslation();
  const label = kind === "session" ? t("live.badgeSession") : kind === "chat" ? t("live.badgeChat") : t("live.badgeTask");
  return (
    <span className="border-line text-muted-fg rounded-pill border px-2 py-px text-xs whitespace-nowrap">
      {label}
    </span>
  );
}

const LEVEL_CLASS: Record<NonNullable<TailEntry["level"]>, string> = {
  error: "text-failed font-medium",
  warn: "text-cancelled font-medium",
  info: "text-muted-fg",
  debug: "text-muted-fg opacity-70",
};

/** Uma entrada do log numa linha: nível, logger e mensagem; o stack trace vira um resumo embaixo. */
function LogEntry({ entry, wrap }: { entry: TailEntry; wrap: boolean }) {
  const { t } = useTranslation();
  const tone = entry.level === "error" ? "text-failed" : undefined;
  const text = wrap ? "break-words whitespace-pre-wrap" : "truncate";
  return (
    <li className="grid grid-cols-[3.25rem_minmax(0,9rem)_minmax(0,1fr)] gap-x-2">
      {entry.label ? (
        <>
          <span className={entry.level ? LEVEL_CLASS[entry.level] : "text-muted-fg"}>{entry.label}</span>
          <span className="text-muted-fg truncate" title={entry.logger}>{entry.logger}</span>
          <span className={cx(text, tone)} title={wrap ? undefined : entry.message}>{entry.message}</span>
        </>
      ) : (
        <span className={cx("col-span-3", text)} title={wrap ? undefined : entry.message}>{entry.message}</span>
      )}
      {entry.extra > 0 && (
        <span className={cx("text-muted-fg col-span-2 col-start-2 flex min-w-0 gap-2", entry.level === "error" && "text-failed/80")}>
          <span className={text} title={wrap ? undefined : entry.detail}>{entry.detail}</span>
          {entry.extra > 1 && <span className="shrink-0">{t("live.moreLines", { count: entry.extra - 1 })}</span>}
        </span>
      )}
    </li>
  );
}

/** Um serviço com processo no daemon: estado, fim do log ao vivo e os controles de parar e reiniciar. */
function ServiceCard({
  service,
  usage,
  project,
  patterns,
  now,
  focused,
  roomy,
  compact,
  onFocus,
}: { service: Service; usage?: ServiceUsage; project?: Project; patterns: readonly RegExp[]; now: number } & CardFrame) {
  const { t } = useTranslation();
  const resources = usageParts(t, usage);
  const entries = useServiceTail(service, patterns);
  const action = useServiceAction();
  const pending = usePendingServiceActions()[service.id];
  const target = {
    kind: "service" as const, id: service.id,
    source: { service, busy: !!pending, perform: (kind: ServiceAction) => action.mutate({ id: service.id, action: kind }) },
  };
  const started = service.started_at ? Date.parse(service.started_at) : NaN;
  const last = entries.at(-1);
  const list = useStickToEnd<HTMLOListElement>(`${compact}:${last?.n}:${last?.extra}:${focused}`);
  const openLog = () => {
    selectService(service.id);
    toolWindows.show("services", { focus: true });
  };
  return (
    <li aria-label={service.name} data-flip-id={`service:${service.id}`} className={cx(CARD, cardSize(focused, roomy, compact))}>
      <div className="border-line flex flex-col gap-1 border-b px-3 py-2">
        <div className="flex items-center gap-2">
          <ServerIcon role="img" aria-label={t("live.badgeService")} className="text-muted-fg size-4 shrink-0" />
          <span className="min-w-0 flex-1 truncate text-sm font-medium" title={service.name}>{service.name}</span>
          <span className="flex shrink-0">
            <Button
              className={cardButton}
              aria-label={t("live.serviceLog", { name: service.name })}
              title={t("live.serviceLog", { name: service.name })}
              onClick={openLog}
            >
              <ScrollTextIcon aria-hidden className="size-4" />
            </Button>
            <ActionButton id="services.restart" target={target} iconOnly label={t("services.restartNamed", { name: service.name })} className={cardButton} />
            <ActionButton id="services.stop" target={target} iconOnly label={t("services.stopNamed", { name: service.name })} className={cardButton} />
            <FocusButton name={service.name} focused={focused} onFocus={onFocus} />
          </span>
        </div>
        <div className="text-muted-fg flex flex-wrap items-center gap-x-3 gap-y-0.5 text-xs tabular-nums">
          <span className="text-fg flex items-center gap-1.5">
            <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", SERVICE_DOT[service.status])} />
            {t(`services.status.${service.status}`)}
          </span>
          {service.port != null && (
            <button
              type="button"
              className="hover:text-fg flex shrink-0 items-center gap-1 font-mono underline-offset-2 hover:underline"
              aria-label={t("services.openPort", { port: service.port })}
              onClick={() => void openExternal(portUrl(service.port!))}
            >
              :{service.port} <ExternalLinkIcon aria-hidden className="size-3" />
            </button>
          )}
          {Number.isFinite(started) && <span>{t("services.uptime", { duration: elapsed(now - started) })}</span>}
          {resources.length > 0 && <span title={t("services.usage")}>{resources.join(" · ")}</span>}
          {service.pid != null && <span>{t("services.pid", { pid: service.pid })}</span>}
          {project && <span className="min-w-0 truncate" title={project.path}>{project.name}</span>}
        </div>
      </div>
      {action.isError && <p role="alert" className="text-failed px-3 pt-2 text-xs">{action.error.message}</p>}
      <ol
        ref={list.ref}
        onScroll={list.onScroll}
        tabIndex={0}
        aria-label={t("live.serviceLines")}
        className="min-h-0 flex-1 overflow-y-auto px-3 py-2 font-mono text-xs leading-5"
      >
        {entries.length === 0 && <li className="text-muted-fg font-sans">{t("live.serviceNoLines")}</li>}
        {(compact ? entries.slice(-1) : entries).map((entry) => <LogEntry key={entry.n} entry={entry} wrap={focused} />)}
      </ol>
    </li>
  );
}

type HelperState = "active" | "idle" | "done" | "failed";

const HELPER_DOT: Record<HelperState, string> = {
  active: "bg-running motion-safe:animate-pulse",
  idle: "border-muted-fg border",
  done: "border-completed border",
  failed: "bg-failed",
};

/** O ponto do estado de um ajudante: cheio enquanto trabalha, vazado depois. */
function HelperDot({ state }: { state: HelperState }) {
  const { t } = useTranslation();
  return (
    <span
      role="img"
      aria-label={t(`live.helper.${state}`)}
      title={t(`live.helper.${state}`)}
      className={cx("size-2 shrink-0 rounded-pill", HELPER_DOT[state])}
    />
  );
}

/**
 * A faixa de ajudantes de um cartão (subagents de uma sessão, ou subtarefas e subagentes da CLI de uma tarefa): aberta (o
 * padrão), uma linha para cada um; recolhida, só a contagem e um ponto por ajudante.
 */
function HelperStrip({ label, states, children }: { label: string; states: HelperState[]; children: ReactNode }) {
  // Aberta por padrão: o que os ajudantes estão fazendo é o que se veio ver.
  const [open, setOpen] = useState(true);
  const flip = useFlip<HTMLUListElement>();
  const Chevron = open ? ChevronDownIcon : ChevronRightIcon;
  return (
    <div className="border-line border-b text-xs">
      <button
        type="button"
        aria-expanded={open}
        aria-label={label}
        onClick={() => setOpen(!open)}
        className="text-muted-fg hover:text-fg flex w-full items-center gap-2 px-3 py-1.5 text-left"
      >
        <Chevron aria-hidden className="size-3.5 shrink-0" />
        <span className="font-medium">{label}</span>
        <span aria-hidden className="flex items-center gap-1">
          {states.slice(0, HELPER_DOTS).map((state, i) => (
            <span key={i} className={cx("size-2 rounded-pill", HELPER_DOT[state])} />
          ))}
          {states.length > HELPER_DOTS && <span>+{states.length - HELPER_DOTS}</span>}
        </span>
      </button>
      {open && <ul ref={flip} aria-label={label} className="max-h-32 overflow-y-auto pb-1.5">{children}</ul>}
    </div>
  );
}

/** Um ajudante na faixa: estado, de quem é, a última coisa que fez e o tempo. */
function HelperRow({ flipId, state, meta, title, last, time, face, children }: {
  /** Identidade do ajudante para a animação da faixa (`useFlip`). */
  flipId: string;
  /** O rosto do ajudante (`TaskFace`), depois do ponto de estado. */
  face?: ReactNode;
  state: HelperState;
  meta?: ReactNode;
  title: string;
  last?: string;
  time: string;
  /** O link para a tela do ajudante, em volta do título. */
  children: (title: ReactNode) => ReactNode;
}) {
  return (
    <li aria-label={title} data-flip-id={flipId} className={cx("flex min-w-0 items-center gap-2 px-3 py-0.5", state !== "active" && "text-muted-fg")}>
      <HelperDot state={state} />
      {face}
      {children(<span className="truncate font-medium" title={title}>{title}</span>)}
      <span className="text-muted-fg min-w-0 flex-1 truncate" title={last}>{last}</span>
      {meta && <span className="text-muted-fg hidden shrink-0 font-mono sm:inline">{meta}</span>}
      <span className="text-muted-fg shrink-0 tabular-nums">{time}</span>
    </li>
  );
}

/** Um ajudante no modo foco: o cabeçalho dele e as próprias últimas linhas. */
function HelperPanel({ flipId, state, meta, title, time, lines, empty, face, children }: {
  flipId: string;
  face?: ReactNode;
  state: HelperState;
  meta?: ReactNode;
  title: string;
  time: string;
  lines: (Pick<LiveLine, "kind" | "text"> & { seq?: number; at?: string | null })[];
  empty: string;
  children: (title: ReactNode) => ReactNode;
}) {
  return (
    <li aria-label={title} data-flip-id={flipId} className="border-line flex flex-col rounded-md border">
      <div className="border-line flex min-w-0 items-center gap-2 border-b px-2.5 py-1.5 text-xs">
        <HelperDot state={state} />
        {face}
        {children(<span className="truncate font-medium" title={title}>{title}</span>)}
        <span className="flex-1" />
        {meta && <span className="text-muted-fg shrink-0 font-mono">{meta}</span>}
        <span className="text-muted-fg shrink-0 tabular-nums">{time}</span>
      </div>
      <ol className="space-y-1 px-2.5 py-1.5 text-xs">
        {lines.length === 0 && <li className="text-muted-fg">{empty}</li>}
        <ActivityList lines={lines} />
      </ol>
    </li>
  );
}

/** A coluna de ajudantes do modo foco, ao lado da atividade do cartão. */
function HelperColumn({ label, children }: { label: string; children: ReactNode }) {
  const flip = useFlip<HTMLUListElement>();
  return (
    <aside aria-label={label} className="border-line flex min-h-0 flex-col gap-2 overflow-y-auto border-t p-3 md:border-s md:border-t-0">
      <h3 className="text-muted-fg text-xs font-medium">{label}</h3>
      <ul ref={flip} className="flex flex-col gap-2">{children}</ul>
    </aside>
  );
}

/** Com ajudantes, o corpo do cartão em foco se divide: a atividade e a coluna deles. */
const focusBody = (split: boolean) =>
  cx(
    "grid min-h-0 flex-1",
    split ? "grid-rows-[minmax(0,3fr)_minmax(0,2fr)] md:grid-cols-[minmax(0,3fr)_minmax(0,2fr)] md:grid-rows-1" : "grid-rows-[minmax(0,1fr)]",
  );

const helperLink = "flex max-w-[45%] min-w-0 shrink-0 no-underline hover:underline";

/** Uma subtarefa como ajudante da tarefa mãe: na faixa (linha) ou no foco (painel com as linhas dela). */
function SubtaskHelper({ task, now, panel }: { task: Task; now: number; panel?: boolean }) {
  const { t } = useTranslation();
  const live = !isSettled(task.status);
  const events = useTaskActivity(task.id, true).data ?? [];
  const lines = liveLines(events, panel ? 12 : 1);
  const state: HelperState = live ? "active" : task.status === "failed" ? "failed" : "done";
  const title = taskTitle(task);
  const link = (label: ReactNode) => (
    <TaskMenu task={task}><Link to="/tasks/$taskId" params={{ taskId: task.id }} className={helperLink}>{label}</Link></TaskMenu>
  );
  const shared = { flipId: task.id, state, title, meta: <TaskCli task={task} variant="plain" />, time: duration(task, now), face: <TaskFace task={task} size="xs" metadata /> };
  return panel ? (
    <HelperPanel {...shared} lines={lines} empty={waitText(task, t) ?? t("live.waiting")}>{link}</HelperPanel>
  ) : (
    <HelperRow {...shared} last={lines.at(-1)?.text ?? (live ? waitText(task, t) ?? "" : "")}>{link}</HelperRow>
  );
}

/** Um subagente da CLI como ajudante da tarefa: o link abre a conversa dele ao lado da conversa da tarefa. */
function CliSubagentHelper({ task, row, now, panel }: { task: Task; row: SubagentRow; now: number; panel?: boolean }) {
  const { t } = useTranslation();
  const subagent = row.subagent!;
  const time = subagentDuration(subagent, row.status, now);
  const link = (label: ReactNode) => (
    <Link to={task.chat ? "/chat/$taskId" : "/tasks/$taskId"} params={{ taskId: task.id }} search={{ subagent: subagent.id }} className={helperLink}>{label}</Link>
  );
  const shared = { flipId: subagent.id, state: SUBAGENT_HELPER[row.status], title: row.title, meta: row.agentType ?? subagent.model, time: time == null ? "" : elapsed(time) };
  return panel ? (
    <HelperPanel {...shared} lines={subagent.last ? [subagent.last] : []} empty={t("live.waiting")}>{link}</HelperPanel>
  ) : (
    <HelperRow {...shared} last={subagent.last?.text}>{link}</HelperRow>
  );
}

const SUBAGENT_HELPER: Record<SubagentRow["status"], HelperState> = { running: "active", completed: "done", failed: "failed", stopped: "idle" };

function SessionCard({ session, now, focused, roomy, compact, pin, projectName, onFocus }: { session: ActiveSession; now: number } & CardFrame) {
  const { t } = useTranslation();
  const idle = minutesSince(session.last_event_at, now);
  const title = session.title || t("session.untitled");
  const { liveCardLines } = useUserSettings();
  const recent = session.recent ?? [];
  // Fora do foco, só as últimas; no foco, tudo o que o daemon mandou.
  const lines = focused ? recent : recent.slice(-Number(liveCardLines));
  const calls = lines.filter((line) => line.kind === "tool").length;
  const started = session.started_at ? Date.parse(session.started_at) : NaN;
  // Pela última linha, e não só pela quantidade: no teto, a quantidade não muda mais e a lista pararia de rolar.
  const list = useStickToEnd<HTMLOListElement>(`${compact}:${recent.length}:${lines.at(-1)?.text}:${focused}`);
  // Subagentes também na ordem do início, e não da última atividade.
  const children = [...(session.children ?? [])].sort(byStart).map((child) => {
    const childIdle = minutesSince(child.last_event_at, now);
    return {
      key: child.id,
      state: (childIdle < 1 ? "active" : "idle") as HelperState,
      title: child.title || t("session.untitled"),
      meta: child.model,
      time: childIdle < 1 ? t("live.justNow") : t("live.minutesAgo", { count: childIdle }),
      lines: child.recent ?? [],
      link: (label: ReactNode) => (
        <SessionMenu session={{ agent: session.agent, id: child.id }}><Link to="/sessions/$agent/$sessionId" params={{ agent: session.agent, sessionId: child.id }} className={helperLink}>
          {label}
        </Link></SessionMenu>
      ),
    };
  });
  const helpersLabel = t("live.subagents", { count: children.length });
  return (
    <li data-compact={compact || undefined} aria-label={title} data-flip-id={`session:${session.agent}:${session.id}`} className={cx(CARD, cardSize(focused, roomy, compact))}>
      <div className={cx("border-line flex items-center gap-1 pe-1.5", (!compact || lines.length > 0) && "border-b")}>
        <SessionMenu session={session}><Link
          to="/sessions/$agent/$sessionId"
          params={{ agent: session.agent, sessionId: session.id }}
          className="hover:bg-muted flex min-w-0 flex-1 flex-wrap items-center gap-2 px-3 py-2 no-underline"
        >
          <AgentFace agent={session.agent} size="xs" />
          <AgentChip agent={session.agent} />
          <span className="min-w-0 flex-[1_1_9rem] truncate text-sm font-medium">{title}</span>
          {session.cwd && <span className="text-muted-fg max-w-40 truncate text-xs" title={session.cwd}>{projectName ?? basename(session.cwd)}</span>}
          {session.model && <span className="text-muted-fg max-w-40 truncate font-mono text-xs">{session.model}</span>}
          {session.desktop?.effort && <span className="text-muted-fg text-xs">{session.desktop.effort}</span>}
          {session.desktop && <DesktopBadge desktop={session.desktop} />}
          {compact ? (
            <time className="text-muted-fg text-xs tabular-nums" dateTime={session.last_event_at}>
              {idle < 1 ? t("live.justNow") : t("live.minutesAgo", { count: idle })}
            </time>
          ) : !session.desktop && <SourceBadge kind="session" />}
          {session.phase === "background" && (
            <span
              title={t("live.sessionBackgroundHint", { count: backgroundCount(session) })}
              className="text-running inline-flex items-center gap-1 text-xs"
            >
              <HourglassIcon aria-hidden className="size-3" />
              <span aria-hidden>{t("live.sessionPhase.background", { count: backgroundCount(session) })}</span>
              <span className="sr-only">{t("live.sessionBackgroundHint", { count: backgroundCount(session) })}</span>
            </span>
          )}
          {session.phase && session.phase !== "background" && (
            <span className={session.phase === "running" ? "text-running text-xs" : "text-muted-fg text-xs"}>
              {t(`live.sessionPhase.${session.phase}`)}
            </span>
          )}
          {session.phase === "running" && <span aria-hidden className="bg-running size-2 shrink-0 animate-pulse rounded-pill motion-reduce:animate-none" />}
          {!session.phase && idle < 1 && (
            <span
              role="img"
              aria-label={t("live.activeNow")}
              title={t("live.activeNow")}
              className="bg-running size-2 shrink-0 animate-pulse rounded-pill motion-reduce:animate-none"
            />
          )}
        </Link></SessionMenu>
        {pin}
        <FocusButton name={title} focused={focused} onFocus={onFocus} />
      </div>
      {children.length > 0 && !focused && (
        <HelperStrip label={helpersLabel} states={children.map((c) => c.state)}>
          {children.map(({ key, lines: childLines, link, ...row }) => (
            <HelperRow key={key} flipId={key} {...row} last={childLines.at(-1)?.text}>{link}</HelperRow>
          ))}
        </HelperStrip>
      )}
      {(!compact || lines.length > 0) && <div className={focusBody(focused && children.length > 0)}>
        <ol
          ref={list.ref}
          onScroll={list.onScroll}
          aria-label={t("live.activity")}
          className="min-h-0 space-y-2 overflow-y-auto px-3 py-2 text-xs [&>li:last-child]:font-medium"
        >
          {lines.length === 0 && <li className="text-muted-fg">{t("live.noLines")}</li>}
          <ActivityList lines={compact ? lines.slice(-1) : lines} compact={compact} />
        </ol>
        {focused && children.length > 0 && (
          <HelperColumn label={helpersLabel}>
            {children.map(({ key, link, ...panel }) => (
              <HelperPanel key={key} flipId={key} {...panel} empty={t("live.noLines")}>{link}</HelperPanel>
            ))}
          </HelperColumn>
        )}
      </div>}
      {!compact && <div className="border-line text-muted-fg flex flex-wrap justify-between gap-x-3 border-t px-3 py-1.5 text-xs tabular-nums">
        <span>{calls > 0 && <>{t("live.calls")} · {count(calls)}</>}</span>
        <span className="flex shrink-0 gap-2">
          {session.phase !== "ended" && Number.isFinite(started) && <span>{t("live.openFor", { duration: elapsed(now - started) })}</span>}
          <time dateTime={session.last_event_at}>{idle < 1 ? t("live.justNow") : t("live.minutesAgo", { count: idle })}</time>
        </span>
      </div>}
    </li>
  );
}

function LiveCard({ task, subtasks, now, focused, roomy, compact, pin, projectName, onFocus }: {
  task: Task;
  subtasks: Task[];
  now: number;
} & CardFrame) {
  const { t } = useTranslation();
  const price = costText(taskParts(task), useCostDisplay());
  const { liveCardLines } = useUserSettings();
  const events = useTaskActivity(task.id, true).data ?? [];
  // No foco cabe mais histórico.
  const lines = liveLines(events, focused ? 80 : Number(liveCardLines));
  // Pela última linha: no teto de linhas, a quantidade não muda mais e a lista pararia de rolar.
  const list = useStickToEnd<HTMLOListElement>(`${compact}:${lines.at(-1)?.seq}:${lines.length}:${focused}`);
  // O que terminou segue na faixa pelo mesmo tempo de uma subtarefa.
  const subagents = subagentRows([], useCliSubagents(task).list).filter((row) =>
    row.status === "running" || now - Date.parse(row.subagent!.last_event_at) < SUBTASK_LINGER_MS);
  const helpers = subtasks.length + subagents.length;
  const helpersLabel = [
    subtasks.length > 0 && t("live.subtaskCount", { count: subtasks.length }),
    subagents.length > 0 && t("live.subagents", { count: subagents.length }),
  ].filter(Boolean).join(" · ");
  const stateOf = (sub: Task): HelperState => (!isSettled(sub.status) ? "active" : sub.status === "failed" ? "failed" : "done");
  return (
    <li data-compact={compact || undefined} aria-label={taskTitle(task)} data-flip-id={`task:${task.id}`} className={cx(CARD, cardSize(focused, roomy, compact))}>
      <div className="border-line flex flex-wrap items-center gap-2 border-b px-3 py-2">
        <TaskMenu task={task}><TaskMark task={task} metadata showName size="md" status={task.status} />
        <TaskCli task={task} />
        <Link
          to={task.chat ? "/chat/$taskId" : "/tasks/$taskId"}
          params={{ taskId: task.id }}
          className="min-w-0 flex-[1_1_9rem] truncate text-sm font-medium no-underline hover:underline"
        >
          {taskTitle(task)}
        </Link>
        <span className="text-muted-fg max-w-48 truncate text-xs">{[projectName ?? basename(task.cwd), task.model_used ?? task.model].filter(Boolean).join(" · ")}</span>
        <SourceBadge kind={task.chat ? "chat" : "task"} />
        {waitsForYou(task) ? <WaitReason task={task} /> : <StatusBadge status={task.status} />}
        <StallBadge task={task} />
        <QuestionBadge task={task} />
        {pin}
        <FocusButton name={taskTitle(task)} focused={focused} onFocus={onFocus} />
        <TaskWorkChip task={task} className="basis-full" /></TaskMenu>
      </div>
      {helpers > 0 && !focused && (
        <HelperStrip label={helpersLabel} states={[...subtasks.map(stateOf), ...subagents.map((row) => SUBAGENT_HELPER[row.status])]}>
          {subtasks.map((sub) => <SubtaskHelper key={sub.id} task={sub} now={now} />)}
          {subagents.map((row) => <CliSubagentHelper key={row.key} task={task} row={row} now={now} />)}
        </HelperStrip>
      )}
      <div className={focusBody(focused && helpers > 0)}>
        <ol
          ref={list.ref}
          onScroll={list.onScroll}
          aria-label={t("live.activity")}
          className="min-h-0 space-y-2 overflow-y-auto px-3 py-2 text-xs [&>li:last-child]:font-medium"
        >
          {!lines.length && !waitsForYou(task) && <li className="text-muted-fg">{waitText(task, t) ?? t("live.waiting")}</li>}
          <ActivityList lines={compact ? lines.slice(-1) : lines} compact={compact} />
        </ol>
        {focused && helpers > 0 && (
          <HelperColumn label={helpersLabel}>
            {subtasks.map((sub) => <SubtaskHelper key={sub.id} task={sub} now={now} panel />)}
            {subagents.map((row) => <CliSubagentHelper key={row.key} task={task} row={row} now={now} panel />)}
          </HelperColumn>
        )}
      </div>
      <div className="border-line text-muted-fg flex flex-wrap justify-between gap-x-2 border-t px-3 py-1.5 text-xs tabular-nums">
        <span className="font-mono">{shortId(task.id)}</span>
        {task.tokens && <span>{t("live.tokens", { value: compactCount(task.tokens.input + task.tokens.output) })}</span>}
        <span>{duration(task, now)}{price ? ` · ${price}` : ""}</span>
      </div>
    </li>
  );
}

const wallMarkdown = { img: ({ alt }: { alt?: string }) => <span>{alt}</span> };
const WallMessage = memo(function WallMessage({ text }: { text: string }) {
  return <Markdown text={text} components={wallMarkdown} className="text-[13px]" />;
});

type ActivityLine = Pick<LiveLine, "kind" | "text"> & { seq?: number; at?: string | null };

/**
 * A atividade de um cartão: a fala do agent em destaque, os pedidos do usuário num balão e as chamadas de
 * ferramenta seguidas num bloco que abre os detalhes de cada chamada.
 */
function ActivityList({ lines, compact }: { lines: ReadonlyArray<ActivityLine>; compact?: boolean }) {
  const { t } = useTranslation();
  return activityItems(lines).map((item) => {
    if (item.kind === "tools") {
      const last = item.tools.at(-1)!.line.text;
      const detail = toolDetail(last);
      return (
        <li key={item.key} className="bg-muted/40 rounded-md px-2 py-1 last:bg-running/10">
          <Collapsible>
            <CollapsibleTrigger title={last} className="flex w-full min-w-0 items-center gap-2 text-start text-xs">
              <WrenchIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
              <span className="truncate">{t(`live.tool.${toolAction(last)}`)}</span>
              {detail && <span className="text-muted-fg min-w-0 truncate font-mono">{detail}</span>}
              {item.tools.length > 1 && <span className="text-muted-fg ms-auto shrink-0">{t("live.calls")} · {count(item.tools.length)}</span>}
            </CollapsibleTrigger>
            <CollapsiblePanel>
              {item.tools.map(({ key, line }) => (
                <pre key={key} className="border-line text-muted-fg border-t py-1.5 font-mono text-xs whitespace-pre-wrap wrap-anywhere">{line.text}</pre>
              ))}
            </CollapsiblePanel>
          </Collapsible>
        </li>
      );
    }
    const { line } = item;
    const label = <span className="sr-only">{t(`live.kind.${line.kind}`)}:</span>;
    if (compact) return <li key={item.key} className="truncate" title={line.text}>{label}{plainText(line.text)}</li>;
    switch (line.kind) {
      case "agent":
        return (
          <li key={item.key} className="av-text-enter border-primary/60 text-fg border-s-2 ps-2 text-[13px] leading-relaxed break-words">
            {label}<WallMessage text={line.text} />
          </li>
        );
      case "user":
        return (
          <li key={item.key} className="av-text-enter bg-primary/10 text-fg rounded-md px-2 py-1 text-[13px] leading-relaxed break-words">
            <span aria-hidden className="text-muted-fg me-1.5 text-xs font-medium">{t("live.kind.user")}</span>
            {label}<WallMessage text={line.text} />
          </li>
        );
      case "result":
        return (
          <li key={item.key} className="av-text-enter text-fg flex items-start gap-1.5 text-[13px] leading-relaxed break-words">
            <CheckCircle2Icon aria-hidden className="text-completed mt-1 size-3.5 shrink-0" />
            <div className="min-w-0">{label}<WallMessage text={line.text} /></div>
          </li>
        );
      case "error":
        return (
          <li key={item.key} className="av-text-enter text-failed flex items-start gap-1.5 break-words">
            <AlertTriangleIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
            <span className="line-clamp-3 min-w-0">{label}{line.text}</span>
          </li>
        );
      default:
        return (
          <li key={item.key} className="av-text-enter text-muted-fg flex items-start gap-1.5 italic">
            <BrainIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
            <span className="line-clamp-2 min-w-0">{label}{line.text}</span>
          </li>
        );
    }
  });
}
