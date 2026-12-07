import { useEffect, useState, type ReactNode } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { DailySummaryDialog } from "./DailySummaryDialog";
import { Onboarding } from "./Onboarding";
import { NewChatForm } from "./NewChatForm";
import { Field, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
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
} from "lucide-react";
import { AGENT_LABEL, isSettled, ongoingCount, succeeded, type Project, type Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { agentStats, type AgentStat } from "@/lib/agent-stats";
import { costText, taskCost, taskParts, useCostDisplay } from "@/lib/cost";
import { useCostToday } from "@/lib/cost-today";
import { UsageLimitsPanel } from "./UsageLimits";
import { PlannedWorkPanel } from "./PlannedWorkPanel";
import { CommsPendingPanel } from "./CommsPending";
import { RepoStatusBlock } from "./RepoStatusBlock";
import { BotsHomeBlock } from "./bots/BotsHome";
import { modelBrand } from "@/lib/brands";
import { runCommand } from "@/lib/commands";
import { useAgents, useModelName, useProjects, useSubmitTask, useTaskCounts, useTasks, useUsage } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { useFlip } from "@/lib/use-flip";
import { HOME_ZONES, readHomeLayout, useHomeLayout, type HomeBlock, type HomeLayout, type HomeZone } from "@/lib/layout";
import { cost, count, duration, elapsed, money, relative } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { useUserSettings } from "@/lib/settings-context";
import { taskTitle, useTaskActions } from "@/lib/task-actions";
import { inReview } from "@/lib/board";
import type { DelegatePrefill } from "@/lib/ask-agent";
import { BlocksItem, BlocksList, BlocksRoot } from "./board/blocks-parts";
import { ReviewDialog } from "./ReviewDialog";
import { GitSummary } from "./ProjectSidebar";
import { AgentChip, BrandDot, StatusDot } from "./StatusBadge";
import { AgentFace, TaskMark } from "./TaskFace";

const ROWS = 5;

export function Dashboard() {
  const { t } = useTranslation();
  const tasks = useTasks();
  const counts = useTaskCounts().data;
  const projectsQuery = useProjects();
  const projects = projectsQuery.data ?? [];
  const agents = useAgents().data ?? [];
  const now = useNow();
  const actions = useTaskActions();
  const [layout, setLayout] = useHomeLayout();
  const [editing, setEditing] = useState(false);
  const list = tasks.data ?? [];

  const dayStart = new Date(now).setHours(0, 0, 0, 0);
  const oldest = list.at(-1);
  // Os números de hoje saem das tarefas carregadas: busca páginas até passar do começo do dia.
  const partial = !!tasks.hasNextPage && !!oldest && Date.parse(oldest.created_at) >= dayStart;
  const { isFetchingNextPage, fetchNextPage } = tasks;
  useEffect(() => {
    if (partial && !isFetchingNextPage) void fetchNextPage();
  }, [partial, isFetchingNextPage, fetchNextPage]);

  const finishedToday = list.filter((task) => task.finished_at && Date.parse(task.finished_at) >= dayStart);
  const completedToday = finishedToday.filter((task) => succeeded(task.status)).length;
  const failedToday = finishedToday.filter((task) => task.status === "failed").length;
  const costMode = useCostDisplay();
  // Uso de hoje das tarefas e das sessões locais das CLIs, pelo momento do consumo (como a tela Uso).
  const today = useCostToday(now);

  const active = list
    .filter((task) => !isSettled(task.status))
    .sort((a, b) => Number(b.status === "running") - Number(a.status === "running"));
  const retried = new Set(list.map((task) => task.retry_of));
  // Falhas não reenviadas e concluídas à espera de revisão (a mesma regra da coluna do quadro).
  // As falhas vêm antes, para uma fila de revisões não escondê-las; cada grupo, mais recente primeiro.
  const finishedAt = (task: Task) => Date.parse(task.finished_at ?? task.created_at);
  const newest = (a: Task, b: Task) => finishedAt(b) - finishedAt(a);
  const attention = [
    ...list.filter((task) => task.status === "failed" && !retried.has(task.id)).sort(newest),
    ...list.filter(inReview).sort(newest),
  ];
  // Tarefa cuja revisão está aberta; a versão do cache vale enquanto o diálogo fica aberto.
  const [reviewingId, setReviewingId] = useState<string | null>(null);
  const reviewing = reviewingId ? list.find((task) => task.id === reviewingId) : undefined;
  const recent = list.filter((task) => succeeded(task.status));
  const activeIn = (project: Project) =>
    active.filter((task) => projectOf(task.cwd, projects)?.id === project.id).length;

  // Cada bloco da visão geral; o layout salvo decide onde e se aparece.
  const content: Record<HomeBlock, ReactNode> = {
    stats: (
      <section aria-label={t("home.stats")}>
        <dl className="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
          <Stat
            dot="bg-running"
            label={t("home.stat.running")}
            value={count(ongoingCount(counts))}
            detail={[
              t("home.stat.queued", { count: counts?.queued ?? 0 }),
              counts?.waiting && t("task.tree.count.waiting", { count: counts.waiting }),
              counts?.blocked && t("task.tree.count.blocked", { count: counts.blocked }),
            ].filter(Boolean).join(" · ")}
          />
          <Stat
            dot="bg-completed"
            label={t("home.stat.completedToday")}
            value={count(completedToday)}
            detail={t("home.stat.total", { count: (counts?.completed ?? 0) + (counts?.review ?? 0) })}
          />
          <Stat
            dot="bg-failed"
            label={t("home.stat.failedToday")}
            value={count(failedToday)}
            detail={t("home.stat.total", { count: counts?.failed ?? 0 })}
          />
          <Stat
            label={t("home.stat.costToday")}
            value={money(today.total ?? 0)}
            detail={today.sessions
              ? t("home.stat.costTasksSessions", { tasks: today.tasks, sessions: today.sessions, count: today.sessions })
              : today.tasks ? t("home.stat.costTasks", { count: today.tasks }) : t("home.stat.noCost")}
          />
        </dl>
      </section>
    ),
    chat: <HomeChat />,
    quickDelegate: <QuickDelegate projects={projects} offline={projectsQuery.isError} />,
    agentStats: <AgentPerformance />,
    limits: <UsageLimitsPanel />,
    commsPending: <CommsPendingPanel />,
    plannedWork: <PlannedWorkPanel />,
    repoStatus: <RepoStatusBlock />,
    bots: <BotsHomeBlock tasks={list} />,
    active: (
      <Panel title={t("home.active")} total={active.length} empty={t("home.activeEmpty")}>
        {active.slice(0, ROWS).map((task) => (
          <TaskRow
            key={task.id}
            task={task}
            projects={projects}
            line={task.role ? task.prompt : null}
            time={duration(task, now)}
            action={
              <Button
                aria-label={t("home.cancel", { title: taskTitle(task) })}
                title={t("task.cancel")}
                data-agent-confirm={t("task.cancelConfirm")}
                onClick={() => actions.cancel(task)}
                className="text-failed"
              >
                <CircleStopIcon aria-hidden />
              </Button>
            }
          />
        ))}
      </Panel>
    ),
    attention: (
      <>
        <Panel
          title={t("home.attention")}
          hint={t("home.attentionHint")}
          total={attention.length}
          empty={t("home.attentionEmpty")}
        >
          {attention.slice(0, ROWS).map((task) =>
            inReview(task) ? (
              <TaskRow
                key={task.id}
                task={task}
                projects={projects}
                reason={<span className="text-primary font-medium">{t("home.attentionReason.review")}</span>}
                line={task.summary ?? (task.role ? task.prompt : null)}
                time={relative(task.finished_at ?? task.created_at, now)}
                action={
                  <Button
                    aria-label={t("home.review", { title: taskTitle(task) })}
                    title={t("review.open")}
                    onClick={() => setReviewingId(task.id)}
                  >
                    <GitBranchIcon aria-hidden />
                  </Button>
                }
              />
            ) : (
              <TaskRow
                key={task.id}
                task={task}
                projects={projects}
                reason={<span className="text-failed font-medium">{t("home.attentionReason.failed")}</span>}
                line={task.failure ? `${t(`failure.${task.failure}.title`)} ${task.summary ?? ""}`.trim() : task.summary ?? (task.role ? task.prompt : null)}
                time={relative(task.finished_at ?? task.created_at, now)}
                action={
                  <Button
                    aria-label={t("home.retry", { title: taskTitle(task) })}
                    title={t("task.retry")}
                    onClick={() => actions.retry(task)}
                  >
                    <RotateCcwIcon aria-hidden />
                  </Button>
                }
              />
            ),
          )}
        </Panel>
        {reviewing?.worktree && (
          <ReviewDialog
            task={reviewing}
            worktree={reviewing.worktree}
            open
            onOpenChange={(open) => !open && setReviewingId(null)}
          />
        )}
      </>
    ),
    recent: (
      <Panel title={t("home.recent")} empty={t("home.recentEmpty")}>
        {recent.slice(0, ROWS).map((task) => (
          <TaskRow
            key={task.id}
            task={task}
            projects={projects}
            line={task.summary ?? (task.role ? task.prompt : null)}
            time={relative(task.finished_at ?? task.created_at, now)}
            action={
              taskCost(task, costMode) != null && (
                <span className="text-muted-fg shrink-0 text-xs tabular-nums">{costText(taskParts(task), costMode)}</span>
              )
            }
          />
        ))}
      </Panel>
    ),
    projects: (
      <Panel title={t("home.projects")}>
        {projects.map((project) => {
          const working = activeIn(project);
          return (
            <li
              key={project.id}
              className="border-line hover:bg-muted relative flex items-center gap-3 rounded-lg border px-3 py-2.5"
            >
              <div className="min-w-0 flex-1">
                <Link
                  to="/board/$projectId"
                  params={{ projectId: project.id }}
                  search={(s) => s}
                  aria-label={t("home.projectBoard", { name: project.name })}
                  className="block truncate text-sm font-medium no-underline after:absolute after:inset-0"
                >
                  {project.name}
                </Link>
                <GitSummary project={project} />
              </div>
              {working > 0 ? (
                <span className="bg-running/15 text-running min-w-5 shrink-0 rounded-pill px-1.5 text-center text-xs font-medium tabular-nums">
                  <span className="sr-only">{t("sidebar.activeTasks", { count: working })}</span>
                  <span aria-hidden>{count(working)}</span>
                </span>
              ) : (
                <span className="text-muted-fg shrink-0 text-xs">{t("home.projectIdle")}</span>
              )}
            </li>
          );
        })}
      </Panel>
    ),
    agents: (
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
    stats: t("home.stats"),
    chat: t("home.chat"),
    quickDelegate: t("home.quick"),
    agentStats: t("home.perf"),
    limits: t("limits.title"),
    commsPending: t("home.commsPending"),
    plannedWork: t("home.plannedWork"),
    repoStatus: t("home.repoStatus"),
    bots: t("home.bots"),
    active: t("home.active"),
    attention: t("home.attention"),
    recent: t("home.recent"),
    projects: t("home.projects"),
    agents: t("home.agents"),
  };
  const shown = (zone: HomeZone) => layout.zones[zone].filter((block) => !layout.hidden.includes(block));
  const [top, main, side] = [shown("top"), shown("main"), shown("side")];
  const place = (block: HomeBlock) => (
    <div key={block} className="@container min-w-0">
      {content[block]}
    </div>
  );

  return (
    <section className="min-h-0 min-w-0 overflow-y-auto overscroll-y-contain">
      <div className="mx-auto flex max-w-6xl flex-col gap-6 p-4 md:p-8">
        <header className="flex flex-wrap items-end justify-between gap-3">
          <div>
            <h1 className="text-xl font-semibold">{t("home.title")}</h1>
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
              <Button render={<Link to="/board" search={(s) => s} />}>
                {t("home.seeAll")} <ArrowRightIcon aria-hidden />
              </Button>
            )}
          </div>
        </header>
        {projectsQuery.isSuccess && tasks.isSuccess && <Onboarding agents={agents} projects={projects} tasks={list} />}

        {editing ? (
          <LayoutEditor layout={layout} titles={titles} onChange={setLayout} />
        ) : (
          <>
            {top.map(place)}
            {(main.length > 0 || side.length > 0) && (
              <div
                className={cx(
                  "grid items-start gap-6",
                  main.length > 0 && side.length > 0 && "xl:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]",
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
  layout,
  titles,
  onChange,
}: {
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
      onChange={(lists) => onChange(readHomeLayout({ zones: lists, hidden: layout.hidden }))}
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
            <h2 className="px-1 text-sm font-semibold">{zoneName(zone)}</h2>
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

/** Delegar sem abrir o diálogo: projeto, prompt e o agent e a autonomia padrão das preferências. */
/** O começo de um chat na Home: o primeiro envio abre a conversa na tela de chat. */
function HomeChat() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  return (
    <section aria-label={t("home.chat")} className="border-line rounded-xl border p-4">
      <NewChatForm
        className="p-0"
        heading={<h2 className="text-sm font-semibold">{t("chat.newTitle")}</h2>}
        onStarted={(task) => void navigate({ to: "/chat/$taskId", params: { taskId: task.id }, search: (s) => s })}
      />
    </section>
  );
}

function QuickDelegate({ projects, offline }: { projects: Project[]; offline: boolean }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const settings = useUserSettings();
  const agents = useAgents().data ?? [];
  const submitTask = useSubmitTask();
  const [lastProject, setLastProject] = usePersistentState<string | null>("av.lastProject", null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [prompt, setPrompt] = useState("");
  const [error, setError] = useState<string | null>(null);
  // Autonomia total vale só para o próximo envio: nunca fica ligada sem querer (como no Delegar).
  const [full, setFull] = useState(false);
  const autonomy = full ? "full" : settings.autonomy;
  const known = (id: string | null) => (id && projects.some((p) => p.id === id) ? id : null);
  const projectId = known(chosen) ?? known(lastProject) ?? projects[0]?.id ?? null;
  const project = projects.find((p) => p.id === projectId);
  const missing = agents.find((a) => a.kind === settings.agent)?.available === false;
  const disabled = offline || projects.length === 0;
  const canSubmit = !disabled && !missing && !!project && prompt.trim() !== "" && !submitTask.isPending;

  const submit = async () => {
    if (!canSubmit || !project) return;
    setError(null);
    try {
      const task = await submitTask.mutateAsync({
        agent: settings.agent,
        prompt,
        cwd: project.path,
        autonomy,
      });
      setLastProject(project.id);
      setPrompt("");
      setFull(false);
      toast.success(t("delegate.submitted"), { description: task.prompt.slice(0, 80) });
      void navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s });
    } catch (e) {
      setError(e instanceof Error && e.message ? e.message : t("home.quick.error"));
    }
  };

  // O texto e o projeto seguem para o Delegar completo (e saem daqui, para não ficarem em dois lugares).
  // A autonomia total não vai junto: ela vale só para o envio rápido.
  const moreOptions = () => {
    const prefill: DelegatePrefill = { kind: "prefill", prompt: prompt.trim() ? prompt : "", cwd: project?.path ?? "" };
    runCommand("delegate", prefill);
    setPrompt("");
  };

  const hint = offline
    ? t("home.quick.offline")
    : projects.length === 0
      ? t("delegate.noProject")
      : missing
        ? t("home.quick.missing", { agent: AGENT_LABEL[settings.agent] })
        : full
          ? t("delegate.autonomyHint.full")
          : t("home.quick.hint");

  return (
    <section aria-label={t("home.quick")} className="border-line flex min-w-0 flex-col gap-3 rounded-xl border p-4">
      <h2 className="text-sm font-semibold">{t("home.quick")}</h2>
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
            rows={3}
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
            <AgentFace agent={settings.agent} size="xs" />
            <AgentChip agent={settings.agent} />
            <span className={cx(full && "text-failed font-medium")}>{t(`delegate.autonomy.${autonomy}`)}</span>
          </span>
          <label className="text-muted-fg flex items-center gap-1.5 text-xs">
            <Switch checked={full} disabled={disabled} onCheckedChange={setFull} aria-label={t("home.quick.full")}>
              <SwitchThumb />
            </Switch>
            {t("delegate.autonomy.full")}
          </label>
          <div className="ml-auto flex items-center gap-2">
            <Button type="button" disabled={disabled} onClick={moreOptions}>
              <SlidersHorizontalIcon aria-hidden /> {t("home.quick.more")}
            </Button>
            <Button type="submit" disabled={!canSubmit} className="bg-primary text-primary-fg border-primary">
              <SendIcon aria-hidden /> {t("home.quick.send")}
            </Button>
          </div>
        </div>
      </form>
    </section>
  );
}

const PERF_DAYS = 30;

/** Taxa sem falha (canceladas fora), custo e duração médios por agent e pelos modelos mais usados no último mês. */
function AgentPerformance() {
  const { t } = useTranslation();
  const usage = useUsage(PERF_DAYS);
  const stats = agentStats(usage.data ?? [], undefined, useCostDisplay());
  return (
    <section aria-label={t("home.perf")} className="min-w-0">
      <h2 className="text-sm font-semibold">{t("home.perf")}</h2>
      <p className="text-muted-fg mt-0.5 text-xs">{t("home.perf.hint", { count: PERF_DAYS })}</p>
      {usage.isError ? (
        <p role="alert" className="text-failed mt-2 text-sm">
          {t("usage.error")}
        </p>
      ) : stats.agents.length === 0 ? (
        <p className="text-muted-fg border-line mt-2 rounded-lg border border-dashed px-3 py-4 text-sm">
          {usage.isPending ? t("home.perf.loading") : t("home.perf.empty")}
        </p>
      ) : (
        <>
          <ul aria-label={t("home.perf.byAgent")} className="mt-2 flex flex-col gap-1.5">
            {stats.agents.map((stat) => (
              <PerfRow key={stat.key} stat={stat} label={AGENT_LABEL[stat.agent]} face={<AgentFace agent={stat.agent} size="xs" fallback={<BrandDot brand={modelBrand(stat.agent, stat.model)} />} />} />
            ))}
          </ul>
          {stats.models.length > 0 && (
            <>
              <h3 className="text-muted-fg mt-3 text-xs font-medium">{t("home.perf.byModel")}</h3>
              <ul aria-label={t("home.perf.byModel")} className="mt-1.5 flex flex-col gap-1.5">
                {stats.models.map((stat) => (
                  <ModelPerfRow key={stat.key} stat={stat} />
                ))}
              </ul>
            </>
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
    <li aria-label={label} className="border-line flex flex-col gap-1.5 rounded-lg border px-3 py-2 text-sm">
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

function Stat({ dot, label, value, detail }: { dot?: string; label: string; value: string; detail: string }) {
  return (
    <div className="border-line rounded-xl border p-4">
      <dt className="text-muted-fg flex items-center gap-2 text-xs font-medium">
        {dot && <span aria-hidden data-av-led className={cx("size-2 rounded-pill", dot)} />}
        {label}
      </dt>
      <dd data-av-figure className="mt-1.5 text-2xl font-semibold tabular-nums">{value}</dd>
      <dd className="text-muted-fg mt-0.5 text-xs">{detail}</dd>
    </div>
  );
}

function Panel({
  title,
  hint,
  total,
  empty,
  children,
}: {
  title: string;
  hint?: string;
  total?: number;
  empty?: string;
  children: ReactNode[];
}) {
  return (
    <section aria-label={title} className="min-w-0">
      <h2 className="flex items-baseline gap-2 text-sm font-semibold">
        {title}
        {!!total && <span className="text-muted-fg font-normal tabular-nums">{count(total)}</span>}
      </h2>
      {hint && <p className="text-muted-fg mt-0.5 text-xs">{hint}</p>}
      {children.length === 0 ? (
        empty && <p className="text-muted-fg border-line mt-2 rounded-lg border border-dashed px-3 py-4 text-sm">{empty}</p>
      ) : (
        <FlipList>{children}</FlipList>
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
  line,
  time,
  action,
  reason,
}: {
  task: Task;
  projects: Project[];
  line: string | null;
  time: string;
  action: ReactNode;
  /** Por que a linha está ali (ex.: falhou, aguardando revisão); no lugar do estado só para leitor de tela. */
  reason?: ReactNode;
}) {
  const { t } = useTranslation();
  const project = projectOf(task.cwd, projects);
  return (
    <li data-flip-id={task.id} className="av-enter border-line hover:bg-muted relative flex items-center gap-3 rounded-lg border px-3 py-2.5 transition-colors">
      <StatusDot status={task.status} />
      <div className="min-w-0 flex-1">
        <Link
          to="/tasks/$taskId"
          params={{ taskId: task.id }}
          search={(s) => s}
          aria-label={t("home.open", { title: taskTitle(task) })}
          className={cx("block truncate text-sm font-medium no-underline after:absolute after:inset-0", task.role && "capitalize")}
        >
          {taskTitle(task)}
        </Link>
        {line && <p className="text-muted-fg truncate text-xs">{line}</p>}
        <p className="text-muted-fg mt-1 flex items-center gap-2 text-xs">
          <TaskMark task={task} />
          <AgentChip agent={task.agent} />
          {project && <span className="truncate">{project.name}</span>}
          {reason ? (
            <span className="shrink-0">{reason}</span>
          ) : (
            <span className="sr-only">{t(`task.status.${task.status}`)}</span>
          )}
          <span className="ml-auto shrink-0 tabular-nums">{time}</span>
        </p>
      </div>
      {action && <div className="relative z-1 flex shrink-0 items-center">{action}</div>}
    </li>
  );
}
