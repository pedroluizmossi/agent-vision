import { panelsAsText } from "@/lib/agent-panel-text";
import { TaskByIdMenu } from "@/components/menus/TaskMenu";
import { useMemo, useState, type ReactNode } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { DailySummaryDialog } from "./DailySummaryDialog";
import { Onboarding } from "./Onboarding";
import { NewChatForm } from "./NewChatForm";
import { Field, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import {
  ArrowRightIcon,
  CheckIcon,
  CircleAlertIcon,
  CircleCheckIcon,
  EyeIcon,
  EyeOffIcon,
  GitBranchIcon,
  GripVerticalIcon,
  LayoutDashboardIcon,
  RotateCcwIcon,
  SendIcon,
  SlidersHorizontalIcon,
  CircleStopIcon,
  XIcon,
} from "lucide-react";
import { AGENT_LABEL, type PendingApproval, type Project, type Task, type TaskSummary } from "@/api";
import { Ago, TaskDuration } from "./LiveTime";
import { useChatDraft } from "@/hooks/use-chat-draft";
import { useNow } from "@/hooks/use-now";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { asksUser as asks, questionText } from "@/lib/asked-question";
import { coveredByRequests, usePendingApprovals } from "@/lib/assistant";
import { useDismissedAttention } from "@/lib/dismissed-attention";
import { agentStats, type AgentStat } from "@/lib/agent-stats";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { SegmentedControl, SegmentedControlItem, SegmentedControlIndicator } from "@ui-sdk/react/segmented-control";
import { Collapsible, CollapsibleTrigger, CollapsiblePanel } from "@ui-sdk/react/collapsible";
import { needsAttention, useWorkIndex } from "@/lib/planned-work";
import { UsageLimitsPanel } from "./UsageLimits";
import { PlannedWorkRow } from "./PlannedWorkRow";
import { CommsPendingPanel } from "./CommsPending";
import { RepoStatusBlock } from "./RepoStatusBlock";
import { BotsHomeBlock } from "./bots/BotsHome";
import { modelBrand } from "@/lib/brands";
import { runAction } from "@/lib/actions";
import { conversationRoute } from "@/lib/chats";
import { useAgents, useDashboardTasks, useModelName, useProjects, useSchedules, useSubmitTask, useTasks, useUsage } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { useDraftState } from "@/lib/drafts";
import { useFlip } from "@/lib/use-flip";
import { PluginWidget, useContributions } from "./PluginSurfaces";
import { HOME_ZONES, readHomeLayout, useHomeLayout, type HomeBlock, type HomeLayout, type HomeZone } from "@/lib/layout";
import { count, cost, elapsed, fromNow } from "@/lib/format";
import { upcomingSchedules } from "@/lib/bots-home";
import { nextRunOf } from "@/lib/schedules";
import { projectOf } from "@/lib/projects";
import { useRunChoice } from "@/lib/run-choice";
import { useUserSettings } from "@/lib/settings-context";
import {
  attentionTaskKey,
  attentionTaskStamp,
  attentionWorkKey,
  attentionWorkStamp,
  homeTasks,
  homeTitle,
  isAttentionDismissed,
  isTaskDismissed,
  waitsPermission,
  type DismissedAttention,
} from "@/lib/home-tasks";
import { RemoteWaiting, useRemoteWaiting } from "./remote/RemoteWaiting";
import { RowNow } from "./board/executions/RowNow";
import { waitsForYou } from "./WaitReason";
import { HomeOverview } from "./HomeOverview";
import { plainText } from "@/lib/work-item-list";
import type { DelegatePrefill } from "@/lib/ask-agent";
import { BlocksItem, BlocksList, BlocksRoot } from "./board/blocks-parts";
import { ActionButton } from "./ActionButton";
import { FailureActions } from "./FailureActions";
import { AgentChip, BrandDot, StatusBadge, StatusDot } from "./StatusBadge";
import { AgentFace, TaskCli, TaskMark } from "./TaskFace";
import { PlainButton } from "@/components/PlainButton";

const ROWS = 5;
/** Cada linha lê o diff da própria tarefa: com centenas à espera, desenhar todas travava a abertura. */
const ATTENTION_ROWS = 20;
const NO_APPROVALS: PendingApproval[] = [];

export function Dashboard() {
  const { t } = useTranslation();
  const tasks = useTasks();
  const dashboard = useDashboardTasks();
  const planned = needsAttention(useWorkIndex(true).items).sort((a, b) => Number(b.status === "in_review") - Number(a.status === "in_review"));
  const projectsQuery = useProjects();
  const projects = projectsQuery.data ?? [];
  const agents = useAgents().data ?? [];
  const widgets = useContributions("dashboard");
  const widgetKeys = widgets.map((item) => item.key);
  const [layout, setLayout] = useHomeLayout(widgetKeys);
  const [editing, setEditing] = useState(false);
  const [dismissed, setDismissed] = useDismissedAttention();
  const { data: approvals = NO_APPROVALS } = usePendingApprovals();
  // As da primeira página só entram se a lista própria falhou: trocar uma pela outra faria a tela pular na abertura.
  const list = dashboard.data ?? (dashboard.isPending ? undefined : tasks.data);

  const elsewhere = useRemoteWaiting();
  const costMode = useCostDisplay();
  const { active, attention, recent } = useMemo(() => homeTasks(list ?? []), [list]);
  const visibleAttention = useMemo(() => {
    const asking = coveredByRequests(approvals);
    return attention.filter((task) => !isTaskDismissed(dismissed, task) && !(task.status === "review" && asking.has(task.id)));
  }, [attention, dismissed, approvals]);
  const visiblePlanned = useMemo(
    () => planned.filter((item) => !isAttentionDismissed(dismissed, attentionWorkKey(item.id), attentionWorkStamp(item))),
    [planned, dismissed],
  );
  const dismissedCount = attention.filter((task) => isTaskDismissed(dismissed, task)).length + (planned.length - visiblePlanned.length);
  const waiting = approvals.length + visibleAttention.length + visiblePlanned.length;
  const dismissTask = (task: TaskSummary) =>
    setDismissed({ ...dismissed, [attentionTaskKey(task.id)]: attentionTaskStamp(task) });
  const dismissWork = (item: (typeof planned)[number]) =>
    setDismissed({ ...dismissed, [attentionWorkKey(item.id)]: attentionWorkStamp(item) });
  // O agent parado esperando permissão não se dispensa: responder ou recusar é o que o tira da lista.
  const canDismissAll = visiblePlanned.length > 0 || visibleAttention.some((task) => !waitsPermission(task));
  const dismissAllAttention = () => {
    const next: DismissedAttention = { ...dismissed };
    for (const task of visibleAttention) if (!waitsPermission(task)) next[attentionTaskKey(task.id)] = attentionTaskStamp(task);
    for (const item of planned) next[attentionWorkKey(item.id)] = attentionWorkStamp(item);
    setDismissed(next);
  };
  const restoreDismissed = () => {
    const next: DismissedAttention = { ...dismissed };
    for (const task of attention) delete next[attentionTaskKey(task.id)];
    for (const item of planned) delete next[attentionWorkKey(item.id)];
    setDismissed(next);
  };
  // Tarefa cuja revisão está aberta; a versão do cache vale enquanto o diálogo fica aberto.
  // Cada bloco da visão geral; o layout salvo decide onde e se aparece.
  const content: Record<HomeBlock, ReactNode> = {
    overview: <HomeOverview attention={waiting} />,
    chat: <HomeComposer projects={projects} offline={projectsQuery.isError} />,
    agentStats: <AgentPerformance />,
    limits: <UsageLimitsPanel alertsOnly />,
    commsPending: <FoldedWidget title={t("home.commsPending")}><CommsPendingPanel /></FoldedWidget>,
    repoStatus: <RepoStatusBlock />,
    bots: <HomeSchedules tasks={tasks.data ?? []} />,
    now: (
      <section aria-label={t("home.now")} className="flex flex-col gap-6">
        <RemoteWaiting remotes={elsewhere.data ?? []} />
        <Panel
          title={t("home.attention")}
          limit={ATTENTION_ROWS}
          headerAction={(
            <div className="flex items-center gap-3">
              {dismissedCount > 0 && (
                <PlainButton
                  onClick={restoreDismissed}
                  className="text-muted-fg hover:text-fg cursor-pointer text-xs hover:underline"
                >
                  {t("home.restoreDismissed", { count: dismissedCount })}
                </PlainButton>
              )}
              {canDismissAll && (
                <PlainButton
                  onClick={dismissAllAttention}
                  className="text-muted-fg hover:text-fg cursor-pointer text-xs hover:underline"
                >
                  {t("home.dismissAll")}
                </PlainButton>
              )}
            </div>
          )}
        >
          {[
            ...approvals.map(({ task, actions }) => (
              <TaskRow
                key={`approval-${task.id}`}
                task={task}
                projects={projects}
                time={<Ago iso={actions.at(-1)!.created_at} />}
                note={actions[0]!.summary}
                reason={<span className="text-waiting">{t("home.attentionReason.approval")}</span>}
                action={(
                  <Button render={<Link to={conversationRoute(task)} params={{ taskId: task.id }} search={(s) => s} />} className="no-underline">
                    {t("home.permission")}
                    <ArrowRightIcon aria-hidden />
                  </Button>
                )}
              />
            )),
            ...visibleAttention.map((task) => {
              const title = homeTitle(task);
              const failed = task.status === "failed";
              const review = task.status === "review" && !task.asking && task.worktree;
              const primaryAction = review ? (
                <ActionButton id="task.review" target={{ kind: "task", task, summary: true }} aria-label={t("home.review", { title })}>
                  <GitBranchIcon aria-hidden /> <span>{t("home.inspect")}</span>
                </ActionButton>
              ) : failed ? (
                <FailureActions task={task} compact title={title} />
              ) : (
                <Button render={<Link to={conversationRoute(task)} params={{ taskId: task.id }} search={(s) => s} />} className="no-underline">
                  {t(waitsForYou(task) ? "home.permission" : asks(task) ? "home.reply" : "home.inspect")}
                  <ArrowRightIcon aria-hidden />
                </Button>
              );
              return (
                <TaskRow
                  key={task.id}
                  task={task}
                  projects={projects}
                  time={<Ago iso={task.finished_at ?? task.started_at ?? task.created_at} />}
                  reason={review ? <span className="text-primary">{t("home.attentionReason.review")}</span>
                    : failed ? <span className="text-failed">{t("home.attentionReason.failed")}</span>
                    : waitsForYou(task) || asks(task) ? false : undefined}
                  action={(
                    <>
                      {primaryAction}
                      {!waitsPermission(task) && (
                        <Button
                          type="button"
                          onClick={() => dismissTask(task)}
                          aria-label={t("home.dismissItem", { title })}
                          title={t("home.dismiss")}
                          className="text-muted-fg hover:text-fg border-transparent bg-transparent px-1.5 shadow-none"
                        >
                          <XIcon aria-hidden className="size-3.5" />
                        </Button>
                      )}
                    </>
                  )}
                />
              );
            }),
            ...visiblePlanned.map((item) => (
              <PlannedWorkRow
                key={`work-${item.id}`}
                item={item}
                projects={projects}
                onDismiss={() => dismissWork(item)}
              />
            )),
          ]}
        </Panel>
        {!waiting && dismissedCount > 0 && (
          <div className="text-muted-fg flex items-center justify-between gap-2 text-xs">
            <span>{t("home.attention")}</span>
            <PlainButton
              onClick={restoreDismissed}
              className="hover:text-fg cursor-pointer hover:underline"
            >
              {t("home.restoreDismissed", { count: dismissedCount })}
            </PlainButton>
          </div>
        )}
        <Panel title={t("home.active")} live>
          {active.map((task) => (
            <TaskRow
              key={task.id}
              task={task}
              projects={projects}
              time={<TaskDuration task={task} />}
              action={
                <ActionButton id="task.cancel" target={{ kind: "task", task, summary: true }} aria-label={t("home.cancel", { title: homeTitle(task) })}
                  hint={t("task.cancel")} className="text-failed">
                  <CircleStopIcon aria-hidden />
                </ActionButton>
              }
            />
          ))}
        </Panel>
        {dashboard.isError && <p role="alert" className="text-failed text-sm">{t("home.partial")}</p>}
        {!active.length && !waiting && !elsewhere.data?.length && !elsewhere.isPending && dashboard.isSuccess && (
          <p className="text-muted-fg flex items-center gap-2 text-sm">
            <CircleCheckIcon aria-hidden className="text-completed size-4" />{t("home.nothingPending")}
          </p>
        )}
      </section>
    ),
    recent: recent.length > 0 && (
      <section aria-label={t("home.recent")}>
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-base font-semibold">{t("home.recent")}</h2>
          <Link to="/tasks" search={{ status: "completed" }} className="text-muted-fg text-xs no-underline hover:underline">{t("home.viewAll")}</Link>
        </div>
        <FlipList>{recent.slice(0, ROWS).map((task) => (
          <li key={task.id} data-flip-id={task.id} className="border-line flex items-center gap-3 border-b py-1.5">
            <TaskByIdMenu id={task.id}><Link to={conversationRoute(task)} params={{ taskId: task.id }} search={(s) => s} title={task.title || task.prompt} className="min-w-0 flex-1 truncate text-sm no-underline hover:underline">{homeTitle(task)}</Link></TaskByIdMenu>
            <StatusBadge status={task.status} />
            <span className="text-muted-fg text-xs tabular-nums">{costText(taskParts(task), costMode) ?? "—"}</span>
          </li>
        ))}</FlipList>
      </section>
    ),
    agents: agents.some((agent) => !agent.available) && (
      <Panel title={t("home.agents")}>
        {agents.map((agent) => (
          <li key={agent.kind} className="border-line flex items-center gap-2 rounded-lg border px-3 py-2.5 text-sm">
            {agent.available ? (
              <CircleCheckIcon aria-hidden className="text-completed size-4 shrink-0" />
            ) : (
              <CircleAlertIcon aria-hidden className="text-failed size-4 shrink-0" />
            )}
            <AgentFace agent={agent.kind} size="xs" />
            <span className="font-medium">{AGENT_LABEL[agent.kind]}</span>
            <span className="text-muted-fg ml-auto truncate text-xs">
              {agent.available ? t("home.agentAvailable") : t("home.agentMissing", { binary: agent.binary })}
            </span>
          </li>
        ))}
      </Panel>
    ),
  };
  const titles: Record<HomeBlock, string> = {
    overview: t("home.overview"),
    chat: t("chat.newTitle"),
    now: t("home.now"),
    agentStats: t("home.perf"),
    limits: t("limits.title"),
    commsPending: t("home.commsPending"),
    repoStatus: t("home.repoStatus"),
    bots: t("home.bots"),
    recent: t("home.recent"),
    agents: t("home.agents"),
  };
  for (const widget of widgets) {
    titles[widget.key] = widget.label;
    content[widget.key] = <PluginWidget item={widget} />;
  }
  const shown = (zone: HomeZone) => layout.zones[zone].filter((block) => !layout.hidden.includes(block));
  const [top, main, side] = [shown("top"), shown("main"), shown("side")];
  const place = (block: HomeBlock) => (
    <div key={block} className="@container min-w-0 empty:hidden">
      {content[block]}
    </div>
  );

  return (
    <section className="@container/home min-h-0 min-w-0 overflow-y-auto overscroll-y-contain">
      <div className="mx-auto flex max-w-[100rem] flex-col gap-6 p-4 @3xl/home:p-6 @6xl/home:px-8">
        <header className="flex flex-wrap items-end justify-between gap-3">
          <div>
            <h1 className="text-2xl font-semibold">{t("home.title")}</h1>
            <p className="text-muted-fg mt-1 text-sm">{t(editing ? "home.layout.hint" : "home.subtitle")}</p>
          </div>
          <div className="flex flex-wrap gap-2">
            {editing && (
              <Button onClick={() => setLayout(null)}>
                <RotateCcwIcon aria-hidden /> {t("home.layout.reset")}
              </Button>
            )}
            <Button
              aria-pressed={editing}
              onClick={() => setEditing(!editing)}
              className={editing ? "bg-primary text-primary-fg border-primary" : undefined}
            >
              {editing ? <CheckIcon aria-hidden /> : <LayoutDashboardIcon aria-hidden />}
              {t(editing ? "home.layout.done" : "home.layout.edit")}
            </Button>
            {!editing && <DailySummaryDialog />}
            {!editing && (
              <Button className="border-transparent bg-transparent no-underline shadow-none" render={<Link to="/board" search={(s) => s} />}>
                {t("home.seeAll")} <ArrowRightIcon aria-hidden />
              </Button>
            )}
          </div>
        </header>
        {projectsQuery.isSuccess && tasks.isSuccess && <Onboarding agents={agents} projects={projects} tasks={tasks.data ?? []} />}

        {editing ? (
          <LayoutEditor extras={widgetKeys} layout={layout} titles={titles} onChange={setLayout} />
        ) : (
          <>
            {top.map(place)}
            {(main.length > 0 || side.length > 0) && (
              <div
                className={cx(
                  "grid items-start gap-6",
                  main.length > 0 && side.length > 0 && "@min-[56rem]/home:grid-cols-[minmax(0,1.85fr)_minmax(0,1fr)]",
                )}
              >
                {main.length > 0 && <div className="flex min-w-0 flex-col gap-6">{main.map(place)}</div>}
                {side.length > 0 && <div className="flex min-w-0 flex-col gap-6">{side.map(place)}</div>}
              </div>
            )}
            {top.length + main.length + side.length === 0 && (
              <p className="text-muted-fg border-line rounded-lg border border-dashed px-3 py-6 text-center text-sm">
                {t("home.layout.allHidden")}
              </p>
            )}
          </>
        )}
      </div>
    </section>
  );
}

/** Modo de edição: arrastar blocos entre as zonas (ou Espaço e setas) e mostrar ou esconder cada um. */
function LayoutEditor({
  extras,
  layout,
  titles,
  onChange,
}: {
  extras: HomeBlock[];
  layout: HomeLayout;
  titles: Record<HomeBlock, string>;
  onChange: (next: HomeLayout) => void;
}) {
  const { t } = useTranslation();
  const toggle = (block: HomeBlock) =>
    onChange({
      ...layout,
      hidden: layout.hidden.includes(block)
        ? layout.hidden.filter((b) => b !== block)
        : [...layout.hidden, block],
    });
  const zoneName = (zone: string) => t(`home.layout.zone.${zone}`);

  return (
    <BlocksRoot
      aria-label={t("home.layout.label")}
      lists={layout.zones}
      order={() => [...HOME_ZONES]}
      onChange={(lists) => onChange(readHomeLayout({ zones: lists, hidden: layout.hidden }, extras))}
      itemLabel={(key) => titles[key as HomeBlock]}
      listLabel={zoneName}
      message={(m) => t(`board.message.${m.type}`, { label: m.label, list: m.list })}
      className="grid items-start gap-4 md:grid-cols-3"
    >
      {(state) =>
        HOME_ZONES.map((zone) => (
          <section
            key={zone}
            aria-label={zoneName(zone)}
            className="border-line bg-muted/40 flex flex-col gap-1 rounded-xl border p-2"
          >
            <h2 className="px-1 text-base font-semibold">{zoneName(zone)}</h2>
            <p className="text-muted-fg px-1 text-xs">{t(`home.layout.zoneHint.${zone}`)}</p>
            <BlocksList
              value={zone}
              aria-label={zoneName(zone)}
              data-empty-label={t("home.layout.empty")}
              className={cx(
                "flex min-h-20 flex-col gap-2 rounded-lg p-1",
                "data-over:bg-primary/10 data-over:outline-primary data-over:outline-2 data-over:outline-dashed",
                "empty:before:text-muted-fg empty:before:p-2 empty:before:text-xs empty:before:content-[attr(data-empty-label)]",
              )}
            >
              {(state.lists[zone] ?? []).map((key) => {
                const block = key as HomeBlock;
                const hidden = layout.hidden.includes(block);
                return (
                  <BlocksItem
                    key={block}
                    value={block}
                    tabIndex={0}
                    className={cx(
                      "border-line bg-bg flex cursor-grab touch-none items-center gap-2 rounded-lg border px-2 py-2 text-sm select-none",
                      "focus-visible:outline-primary focus-visible:outline-2 data-moving:border-dashed data-moving:opacity-40",
                    )}
                  >
                    <GripVerticalIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
                    <span className={cx("min-w-0 flex-1 truncate", hidden && "text-muted-fg line-through")}>
                      {titles[block]}
                    </span>
                    <Button
                      aria-pressed={!hidden}
                      aria-label={t("home.layout.visible", { block: titles[block] })}
                      title={t(hidden ? "home.layout.hidden" : "home.layout.shown")}
                      onClick={() => toggle(block)}
                      className="text-muted-fg size-7 shrink-0 border-transparent bg-transparent p-0 shadow-none"
                    >
                      {hidden ? <EyeOffIcon aria-hidden className="size-4" /> : <EyeIcon aria-hidden className="size-4" />}
                    </Button>
                  </BlocksItem>
                );
              })}
            </BlocksList>
          </section>
        ))
      }
    </BlocksRoot>
  );
}

function HomeSchedules({ tasks }: { tasks: Task[] }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const now = useNow(30_000);
  const next = upcomingSchedules(useSchedules().data ?? [], 1)[0];
  return (
    <Collapsible open={open} onOpenChange={setOpen}>
      <CollapsibleTrigger>{t("home.bots")}</CollapsibleTrigger>
      {!open && next && (
        <div className="text-muted-fg mt-1 flex items-center justify-between gap-2 text-xs">
          <span className="truncate">{next.name}</span>
          <span className="shrink-0">{fromNow(nextRunOf(next)!, now)}</span>
        </div>
      )}
      <CollapsiblePanel><BotsHomeBlock tasks={tasks} /></CollapsiblePanel>
    </Collapsible>
  );
}

function FoldedWidget({ title, children }: { title: string; children: ReactNode }) {
  return (
    <Collapsible>
      <CollapsibleTrigger>{title}</CollapsibleTrigger>
      <CollapsiblePanel>{children}</CollapsiblePanel>
    </Collapsible>
  );
}

const HOME_DRAFT = "home";

function HomeComposer({ projects, offline }: { projects: Project[]; offline: boolean }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [mode, setMode] = useDraftState(HOME_DRAFT, "mode", "ask");
  const [expanded, setExpanded] = useState(false);
  const draft = useChatDraft("home");
  return (
    <section aria-label={t("chat.newTitle")} className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <SegmentedControl aria-label={t("home.mode")} value={mode} onValueChange={(v) => v && setMode(v)}>
          <SegmentedControlIndicator />
          <SegmentedControlItem value="ask">{t("home.mode.ask")}</SegmentedControlItem>
          <SegmentedControlItem value="delegate">{t("delegate.submit")}</SegmentedControlItem>
          <SegmentedControlItem value="coordinate">{t("orch.short")}</SegmentedControlItem>
        </SegmentedControl>
        <Button aria-label={t("home.quick.more")} title={t("home.quick.more")} aria-expanded={expanded}
          onClick={() => setExpanded(!expanded)} className="text-muted-fg hover:text-fg aria-expanded:bg-muted size-8 border-transparent bg-transparent p-0 shadow-none">
          <SlidersHorizontalIcon aria-hidden />
        </Button>
      </div>
      <div hidden={mode === "delegate"}>
        <NewChatForm
          scope={HOME_DRAFT}
          coordinate={mode === "coordinate"}
          className="max-w-none p-0"
          heading={false}
          showOptions={expanded && mode !== "delegate"}
          input={draft}
          onStarted={(task) => void navigate({ to: "/chat/$taskId", params: { taskId: task.id }, search: (s) => s })}
        />
      </div>
      <div hidden={mode !== "delegate"}>
        <QuickDelegate projects={projects} offline={offline} draft={draft} expanded={expanded} />
      </div>
    </section>
  );
}

function QuickDelegate({ projects, offline, draft: { prompt, setPrompt, clear }, expanded }: {
  projects: Project[]; offline: boolean; draft: ReturnType<typeof useChatDraft>; expanded: boolean;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const settings = useUserSettings();
  const agents = useAgents().data ?? [];
  const submitTask = useSubmitTask();
  const [lastProject, setLastProject] = usePersistentState<string | null>("av.lastProject", null);
  const [chosen, setChosen] = useState<string | null>(null);

  const [error, setError] = useState<string | null>(null);
  const known = (id: string | null) => (id && projects.some((p) => p.id === id) ? id : null);
  const projectId = known(chosen) ?? known(lastProject) ?? projects[0]?.id ?? null;
  const project = projects.find((p) => p.id === projectId);
  const agentKind = useRunChoice({ cwd: project?.path })?.agent ?? settings.agent;
  const missing = agents.find((a) => a.kind === agentKind)?.available === false;
  const disabled = offline || projects.length === 0;
  const canSubmit = !disabled && !missing && !!project && prompt.trim() !== "" && !submitTask.isPending;

  const submit = async () => {
    if (!canSubmit || !project) return;
    setError(null);
    try {
      const task = await submitTask.mutateAsync({
        agent: agentKind,
        prompt,
        cwd: project.path,
        autonomy: settings.autonomy,
      });
      setLastProject(project.id);
      clear(prompt);
      toast.success(t("delegate.submitted"), { description: task.prompt.slice(0, 80) });
      void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s });
    } catch (e) {
      setError(e instanceof Error && e.message ? e.message : t("home.quick.error"));
    }
  };

  // O texto e o projeto seguem para o Delegar completo (e saem daqui, para não ficarem em dois lugares).
  const moreOptions = () => {
    const prefill: DelegatePrefill = { kind: "prefill", prompt: prompt.trim() ? prompt : "", cwd: project?.path ?? "" };
    runAction("tasks.delegate", prefill);
    setPrompt("");
  };

  const hint = offline
    ? t("home.quick.offline")
    : projects.length === 0
      ? t("delegate.noProject")
      : missing
        ? t("home.quick.missing", { agent: AGENT_LABEL[agentKind] })
        : t("home.quick.hint");

  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <Field disabled={disabled}>
        <FieldLabel className="sr-only">{t("home.quick.prompt")}</FieldLabel>
        <Textarea
          autoResize
          className="max-h-48 min-h-20"
          rows={2}
          value={prompt}
          disabled={disabled}
          placeholder={t("home.quick.placeholder")}
          onValueChange={setPrompt}
          onKeyDown={(event) => {
            if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
              event.preventDefault();
              void submit();
            }
          }}
        />
        <FieldDescription>{hint}</FieldDescription>
        {error && <FieldError match>{error}</FieldError>}
      </Field>
      <div className="flex flex-wrap items-center gap-2">
        <Select
          value={projectId}
          disabled={disabled}
          onValueChange={(value) => setChosen(typeof value === "string" ? value : null)}
          items={projects.map((p) => ({ value: p.id, label: p.name }))}
          placeholder={t("delegate.chooseProject")}
        >
          <SelectTrigger aria-label={t("delegate.project")} className="max-w-56 min-w-0 justify-between">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {projects.map((p) => (
              <SelectItem key={p.id} value={p.id}>
                {p.name}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <span className="text-muted-fg flex items-center gap-1.5 text-xs">
          <AgentFace agent={agentKind} size="xs" />
          <AgentChip agent={agentKind} />
          <span>{t(`delegate.autonomy.${settings.autonomy}`)}</span>
        </span>
        {expanded && (
          <Button type="button" onClick={moreOptions} disabled={disabled}>
            <SlidersHorizontalIcon aria-hidden /> {t("delegate.title")}
          </Button>
        )}
        <div className="ml-auto">
          <Button type="submit" disabled={!canSubmit} className="bg-primary text-primary-fg border-primary">
            <SendIcon aria-hidden /> {t("home.quick.send")}
          </Button>
        </div>
      </div>
    </form>
  );
}

const PERF_DAYS = 30;

/** Taxa sem falha (canceladas fora), custo e duração médios por agent e pelos modelos mais usados no último mês. */
function AgentPerformance() {
  const { t } = useTranslation();
  const [view, setView] = useState("agents");
  const usage = useUsage(PERF_DAYS);
  const stats = agentStats(usage.data ?? [], undefined, useCostDisplay());
  return (
    <section aria-label={t("home.perf")} className="min-w-0">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-base font-semibold">{t("home.perf")}</h2>
        <Link to="/usage" search={(s) => s} className="text-muted-fg text-xs no-underline hover:underline">{t("home.analysis")}</Link>
      </div>
      <p className="text-muted-fg mt-0.5 text-xs">{t("home.perf.hint", { count: PERF_DAYS })}</p>
      {usage.isLoadingError ? (
        <p role="alert" className="text-failed mt-2 text-sm">
          {t("usage.error")}
        </p>
      ) : stats.agents.length === 0 ? (
        <p className="text-muted-fg border-line mt-2 rounded-lg border border-dashed px-3 py-4 text-sm">
          {usage.isPending ? t("home.perf.loading") : t("home.perf.empty")}
        </p>
      ) : (
        <>
          <SegmentedControl className="mt-3" aria-label={t("home.perf")} value={view} onValueChange={(v) => v && setView(v)}>
            <SegmentedControlIndicator />
            <SegmentedControlItem value="agents">{t("home.agents")}</SegmentedControlItem>
            <SegmentedControlItem value="models">{t("home.models")}</SegmentedControlItem>
          </SegmentedControl>
          {view === "agents" ? (
            <ul aria-label={t("home.perf.byAgent")} className="mt-2 flex flex-col gap-1.5">
              {stats.agents.map((stat) => (
                <PerfRow key={stat.key} stat={stat} label={AGENT_LABEL[stat.agent]} face={<AgentFace agent={stat.agent} size="xs" fallback={<BrandDot brand={modelBrand(stat.agent, stat.model)} />} />} />
              ))}
            </ul>
          ) : (
            <ul aria-label={t("home.perf.byModel")} className="mt-1.5 flex flex-col gap-1.5">
              {stats.models.map((stat) => (
                <ModelPerfRow key={stat.key} stat={stat} />
              ))}
            </ul>
          )}
        </>
      )}
    </section>
  );
}

function ModelPerfRow({ stat }: { stat: AgentStat }) {
  const { t } = useTranslation();
  const name = useModelName(stat.agent, stat.model);
  return <PerfRow stat={stat} label={stat.model ? (name ?? stat.model) : t("usage.defaultModel")} agent />;
}

/** `face`: o rosto da CLI na linha do agent (some com os rostos desligados, e fica a bolinha da marca). */
function PerfRow({ stat, label, agent, face }: { stat: AgentStat; label: string; agent?: boolean; face?: ReactNode }) {
  const { t } = useTranslation();
  const brand = modelBrand(stat.agent, stat.model);
  return (
    <li aria-label={label} className="border-line flex flex-col gap-1.5 border-b py-2 text-sm last:border-0">
      <div className="flex min-w-0 items-center gap-2">
        {face ?? <BrandDot brand={brand} />}
        <span className="min-w-0 truncate font-medium">{label}</span>
        {agent && <span className="text-muted-fg shrink-0 text-xs">{AGENT_LABEL[stat.agent]}</span>}
        <span className="text-muted-fg ml-auto shrink-0 text-xs tabular-nums">
          {t("home.perf.tasks", { count: stat.tasks })}
        </span>
      </div>
      <div aria-hidden className="bg-muted h-1.5 overflow-hidden rounded-pill">
        <div
          data-brand={brand}
          className="av-bar bg-brand h-full rounded-pill"
          style={{ width: `${Math.round((stat.noFailureRate ?? 0) * 100)}%` }}
        />
      </div>
      <dl className="text-muted-fg grid grid-cols-3 gap-2 text-xs">
        <PerfFigure
          label={t("home.perf.noFailures")}
          value={stat.noFailureRate == null ? "—" : t("home.perf.rate", { rate: stat.noFailureRate })}
        />
        <PerfFigure label={t("home.perf.avgCost")} value={cost(stat.avgCostUsd) ?? "—"} />
        <PerfFigure label={t("home.perf.avgDuration")} value={elapsed(stat.avgDurationS * 1000)} />
      </dl>
      {stat.cancelled > 0 && (
        <p className="text-muted-fg text-xs">{t("home.perf.cancelled", { count: stat.cancelled })}</p>
      )}
    </li>
  );
}

function PerfFigure({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0">
      <dt className="truncate">{label}</dt>
      <dd className="text-fg font-medium tabular-nums">{value}</dd>
    </div>
  );
}

function Panel({
  title,
  limit = Infinity,
  live,
  headerAction,
  children,
}: {
  title: string;
  /** Quantas linhas aparecem de início; o resto vem aos poucos, por um botão. */
  limit?: number;
  live?: boolean;
  headerAction?: ReactNode;
  children: ReactNode[];
}) {
  const { t } = useTranslation();
  const [shown, setShown] = useState(limit);
  if (!children.length) return null;
  const hidden = children.length - shown;
  return (
    <section aria-label={title} className="min-w-0">
      <div className="flex items-center justify-between gap-2">
        <h2 className="flex items-center gap-2 text-base font-semibold">
          {title}
          <span className="bg-muted text-muted-fg rounded-pill px-2 text-xs tabular-nums">{count(children.length)}</span>
        </h2>
        {headerAction ?? (live && <Link to="/live" search={(s) => s} className="text-muted-fg text-xs no-underline hover:underline">{t("home.live")}</Link>)}
      </div>
      <FlipList>{hidden > 0 ? children.slice(0, shown) : children}</FlipList>
      {hidden > 0 && (
        <Button onClick={() => setShown(shown + limit)} className="mt-2 w-full text-xs">
          {t("home.attentionMore", { count: Math.min(limit, hidden) })}
        </Button>
      )}
    </section>
  );
}

/** A lista de tarefas de uma seção da Home; as linhas deslizam quando a ordem muda. */
function FlipList({ children }: { children: ReactNode[] }) {
  const flip = useFlip<HTMLUListElement>({ enter: false });
  return <ul ref={flip} className="mt-2 flex flex-col gap-1.5">{children}</ul>;
}

function TaskRow({
  task,
  projects,
  time,
  action,
  reason,
  note,
}: {
  task: TaskSummary;
  projects: Project[];
  time: ReactNode;
  action: ReactNode;
  reason?: ReactNode;
  /** O que ela pede, no lugar da pergunta do fim do turno. */
  note?: string;
}) {
  const { t } = useTranslation();
  const project = projectOf(task.cwd, projects);
  const price = costText(taskParts(task), useCostDisplay());
  const title = homeTitle(task);
  const summary = task.summary && plainText(panelsAsText(task.summary));
  const asked = note ?? questionText(task) ?? (task.asking ? summary : null);
  return (
    <li data-flip-id={task.id} className="av-enter border-line hover:bg-muted relative flex flex-wrap items-center gap-3 rounded-lg border p-3 transition-colors">
      <TaskByIdMenu id={task.id}><TaskMark task={task} metadata />
      <div className="min-w-0 flex-[1_1_13rem]">
        <Link
          to={conversationRoute(task)}
          params={{ taskId: task.id }}
          search={(s) => s}
          title={task.title || task.prompt}
          aria-label={t("home.open", { title })}
          className={cx("block truncate text-sm font-medium no-underline after:absolute after:inset-0", task.role && "capitalize")}
        >
          {title}
        </Link>
        {task.status === "failed" ? (
          <p className="text-failed truncate text-xs">
            {[task.failure && t(`failure.${task.failure}.title`), summary].filter(Boolean).join(" ")}
          </p>
        ) : (
          <RowNow task={task} compact />
        )}
        {asked && <p className="text-muted-fg truncate text-xs">{asked}</p>}
        <p className="text-muted-fg mt-1.5 flex flex-wrap items-center gap-2 text-xs">
          <StatusDot status={task.status} />
          <TaskCli task={task} />
          {project && <span className="truncate">{project.name}</span>}
          {task.worktree && <span className="max-w-48 truncate font-mono" title={task.worktree.branch}>{task.worktree.branch}</span>}
          {price && <span className="tabular-nums">{price}</span>}
          <span className="shrink-0">{reason ?? t(`task.status.${task.status}`)}</span>
          <span className="ml-auto shrink-0 tabular-nums">{time}</span>
        </p>
      </div>
      {action && <div className="relative z-1 ms-auto flex shrink-0 items-center gap-1.5">{action}</div>}</TaskByIdMenu>
    </li>
  );
}
