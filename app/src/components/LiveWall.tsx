import { useScope } from "@/lib/workspaces";
import { SegmentedControl, SegmentedControlItem, SegmentedControlIndicator } from "@ui-sdk/react/segmented-control";
import { LayoutGridIcon, ListIcon, PinIcon, PinOffIcon } from "lucide-react";
import { projectOf } from "@/lib/projects";
import { stalledFor } from "@/lib/stall";
import { LiveTimeline } from "./LiveTimeline";
import { useEffect, useMemo, useState, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { ActivityIcon, RadioIcon, ServerIcon } from "lucide-react";
import { AGENT_LABEL, isSettled, type ActiveSession, type Task } from "@/api";
import { useChats, useRunningActivity, useProjects, useTasks } from "@/lib/daemon";
import { isUserChat } from "@/lib/chats";
import { byStart } from "@/lib/live";
import { logPatterns } from "@/lib/log-format";
import { hasProcess, useServiceProfiles, useResourceUsage, useServices } from "@/lib/services";
import { useActiveSessions } from "@/lib/sessions";
import { useUserSettings } from "@/lib/settings-context";
import { isRunning, useJobs } from "@/lib/jobs";
import { JobItem } from "./JobItem";
import { count } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { waitsForYou } from "./WaitReason";
import { cardButton, type CardFrame } from "./live-wall/card";
import { SUBTASK_LINGER_MS } from "./live-wall/helpers";
import { ServiceCard } from "./live-wall/ServiceCard";
import { SessionCard } from "./live-wall/SessionCard";
import { LiveCard } from "./live-wall/LiveCard";
import { LiveEmpty } from "./live-wall/LiveEmpty";
import { SectionTitle, WallSelect } from "./live-wall/WallControls";

/** Até este número de cartões numa seção, eles ficam mais altos para ocupar a tela. */
const ROOMY_MAX = 3;

const GRID = "flex flex-wrap items-start gap-3";
// Log precisa de largura: os cartões de serviço são mais largos que os de tarefa.
const SERVICE_GRID = "grid gap-3 [grid-template-columns:repeat(auto-fit,minmax(min(100%,34rem),1fr))]";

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
