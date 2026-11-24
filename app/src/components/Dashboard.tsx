import { useEffect, useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import {
  ArrowRightIcon,
  CheckIcon,
  CircleAlertIcon,
  CircleCheckIcon,
  EyeIcon,
  EyeOffIcon,
  GripVerticalIcon,
  LayoutDashboardIcon,
  RotateCcwIcon,
  SquareIcon,
} from "lucide-react";
import { AGENT_LABEL, isTerminal, type Project, type Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { useAgents, useProjects, useTaskCounts, useTasks } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { HOME_ZONES, readHomeLayout, useHomeLayout, type HomeBlock, type HomeLayout, type HomeZone } from "@/lib/layout";
import { cost, count, duration, money, relative } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { taskTitle, useTaskActions } from "@/lib/task-actions";
import { BlocksItem, BlocksList, BlocksRoot } from "./board/blocks-parts";
import { GitSummary } from "./ProjectSidebar";
import { AgentChip, STATUS_BG } from "./StatusBadge";

const ROWS = 5;

export function Dashboard() {
  const { t } = useTranslation();
  const tasks = useTasks();
  const counts = useTaskCounts().data;
  const projects = useProjects().data ?? [];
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
  const completedToday = finishedToday.filter((task) => task.status === "completed").length;
  const failedToday = finishedToday.filter((task) => task.status === "failed").length;
  const paidToday = list.filter((task) => task.cost_usd != null && Date.parse(task.created_at) >= dayStart);
  const costToday = paidToday.reduce((sum, task) => sum + (task.cost_usd ?? 0), 0);

  const active = list
    .filter((task) => !isTerminal(task.status))
    .sort((a, b) => Number(b.status === "running") - Number(a.status === "running"));
  const retried = new Set(list.map((task) => task.retry_of));
  const attention = list.filter((task) => task.status === "failed" && !retried.has(task.id));
  const recent = list.filter((task) => task.status === "completed");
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
            value={count(counts?.running ?? 0)}
            detail={t("home.stat.queued", { count: counts?.queued ?? 0 })}
          />
          <Stat
            dot="bg-completed"
            label={t("home.stat.completedToday")}
            value={count(completedToday)}
            detail={t("home.stat.total", { count: counts?.completed ?? 0 })}
          />
          <Stat
            dot="bg-failed"
            label={t("home.stat.failedToday")}
            value={count(failedToday)}
            detail={t("home.stat.total", { count: counts?.failed ?? 0 })}
          />
          <Stat
            label={t("home.stat.costToday")}
            value={money(costToday)}
            detail={paidToday.length ? t("home.stat.costTasks", { count: paidToday.length }) : t("home.stat.noCost")}
          />
        </dl>
      </section>
    ),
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
                <SquareIcon aria-hidden />
              </Button>
            }
          />
        ))}
      </Panel>
    ),
    attention: (
      <Panel
        title={t("home.attention")}
        hint={t("home.attentionHint")}
        total={attention.length}
        empty={t("home.attentionEmpty")}
      >
        {attention.slice(0, ROWS).map((task) => (
          <TaskRow
            key={task.id}
            task={task}
            projects={projects}
            line={task.summary ?? (task.role ? task.prompt : null)}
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
        ))}
      </Panel>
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
              task.cost_usd != null && (
                <span className="text-muted-fg shrink-0 text-xs tabular-nums">{cost(task.cost_usd)}</span>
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
            {!editing && (
              <Button render={<Link to="/board" search={(s) => s} />}>
                {t("home.seeAll")} <ArrowRightIcon aria-hidden />
              </Button>
            )}
          </div>
        </header>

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

function Stat({ dot, label, value, detail }: { dot?: string; label: string; value: string; detail: string }) {
  return (
    <div className="border-line rounded-xl border p-4">
      <dt className="text-muted-fg flex items-center gap-2 text-xs font-medium">
        {dot && <span aria-hidden className={cx("size-2 rounded-pill", dot)} />}
        {label}
      </dt>
      <dd className="mt-1.5 text-2xl font-semibold tabular-nums">{value}</dd>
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
        <ul className="mt-2 flex flex-col gap-1.5">{children}</ul>
      )}
    </section>
  );
}

function TaskRow({
  task,
  projects,
  line,
  time,
  action,
}: {
  task: Task;
  projects: Project[];
  line: string | null;
  time: string;
  action: ReactNode;
}) {
  const { t } = useTranslation();
  const project = projectOf(task.cwd, projects);
  return (
    <li className="border-line hover:bg-muted relative flex items-center gap-3 rounded-lg border px-3 py-2.5">
      <span
        aria-hidden
        className={cx(
          "size-2 shrink-0 rounded-pill",
          STATUS_BG[task.status],
          task.status === "running" && "animate-pulse motion-reduce:animate-none",
        )}
      />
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
          <AgentChip agent={task.agent} />
          {project && <span className="truncate">{project.name}</span>}
          <span className="sr-only">{t(`task.status.${task.status}`)}</span>
          <span className="ml-auto shrink-0 tabular-nums">{time}</span>
        </p>
      </div>
      {action && <div className="relative z-1 flex shrink-0 items-center">{action}</div>}
    </li>
  );
}
