import { useMemo } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@ui-sdk/react/menu";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { EllipsisIcon, ExternalLinkIcon, RotateCcwIcon, SquareIcon } from "lucide-react";
import { isTerminal, type Project, type Task, type TaskStatus } from "@/api";
import { useNow } from "@/hooks/use-now";
import { useProjects, useTaskCounts, useTasks } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { count, duration, relative } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { taskTitle, useTaskActions } from "@/lib/task-actions";
import { BoardCard, BoardList, BoardRoot } from "./board/board-parts";
import { AgentChip, STATUS_BG } from "./StatusBadge";

const COLUMNS: TaskStatus[] = ["queued", "running", "completed", "failed", "cancelled"];
const ALL = "all";

// Soltar em Cancelada interrompe uma tarefa ativa; soltar em Na fila reenvia uma parada.
function dropAction(from: string, to: string): "cancel" | "retry" | null {
  if (to === "cancelled" && !isTerminal(from as TaskStatus)) return "cancel";
  if (to === "queued" && isTerminal(from as TaskStatus)) return "retry";
  return null;
}

export function Board({ projectId }: { projectId?: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const tasks = useTasks();
  const counts = useTaskCounts().data;
  const projects = useProjects().data ?? [];
  const actions = useTaskActions();
  const now = useNow();

  const all = tasks.data;
  const { lists, byId } = useMemo(() => {
    const shown = (all ?? []).filter((task) => !projectId || projectOf(task.cwd, projects)?.id === projectId);
    return {
      byId: new Map(shown.map((task) => [task.id, task])),
      lists: Object.fromEntries(
        COLUMNS.map((status) => [status, shown.filter((task) => task.status === status).map((task) => task.id)]),
      ),
    };
  }, [all, projects, projectId]);

  return (
    <section className="flex min-h-0 min-w-0 flex-col">
      <header className="border-line flex flex-wrap items-end justify-between gap-3 border-b px-4 py-4 md:px-8">
        <div className="min-w-0">
          <h1 className="text-xl font-semibold">{t("board.title")}</h1>
          <p className="text-muted-fg mt-1 text-sm">{t("board.subtitle")}</p>
        </div>
        <Select
          value={projectId ?? ALL}
          onValueChange={(value) => {
            if (typeof value !== "string") return;
            if (value === ALL) void navigate({ to: "/board", search: (s) => s });
            else void navigate({ to: "/board/$projectId", params: { projectId: value }, search: (s) => s });
          }}
          items={[{ value: ALL, label: t("board.allProjects") }, ...projects.map((p) => ({ value: p.id, label: p.name }))]}
        >
          <SelectTrigger aria-label={t("board.project")} className="min-w-48 justify-between">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ALL}>{t("board.allProjects")}</SelectItem>
            {projects.map((p) => (
              <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>
            ))}
          </SelectContent>
        </Select>
      </header>

      <BoardRoot
        aria-label={t("board.label")}
        lists={lists}
        accepts={(_key, from, to) => dropAction(from, to) !== null}
        onMove={({ key, from, to }) => {
          const task = byId.get(key);
          const action = dropAction(from, to);
          if (task && action) void actions[action](task);
        }}
        itemLabel={(key) => {
          const task = byId.get(key);
          return task && taskTitle(task);
        }}
        listLabel={(list) => t(`task.status.${list as TaskStatus}`)}
        message={(m) => t(`board.message.${m.type}`, { label: m.label, list: m.list })}
        className="flex min-h-0 flex-1 gap-3 overflow-x-auto p-4 md:px-8"
      >
        {(state) =>
          COLUMNS.map((status) => {
            const ids = state.lists[status] ?? [];
            const loaded = lists[status]?.length ?? 0;
            const total = projectId ? undefined : counts?.[status];
            const hint = status === "cancelled" ? "cancel" : status === "queued" ? "retry" : null;
            return (
              <section
                key={status}
                aria-label={t(`task.status.${status}`)}
                className="group/col border-line bg-muted/40 flex min-h-0 min-w-48 flex-1 flex-col rounded-xl border"
              >
                <h2 className="flex items-center gap-2 px-3 pt-3 pb-1 text-sm font-semibold">
                  <span aria-hidden className={cx("size-2 rounded-full", STATUS_BG[status])} />
                  {t(`task.status.${status}`)}
                  <span className="text-muted-fg ml-auto text-xs font-normal tabular-nums">
                    {total != null && total > loaded
                      ? t("board.countOf", { shown: loaded, total })
                      : count(loaded)}
                  </span>
                </h2>
                {hint && (
                  <p className="text-primary hidden px-3 text-xs font-medium group-has-data-accepts/col:block">
                    {t(`board.drop.${hint}`)}
                  </p>
                )}
                <BoardList
                  value={status}
                  aria-label={t(`task.status.${status}`)}
                  data-empty-label={t("board.empty")}
                  className={cx(
                    "m-1 flex min-h-24 flex-1 flex-col gap-2 overflow-y-auto overscroll-y-contain rounded-lg p-1",
                    "outline-primary -outline-offset-2 data-accepts:outline-2 data-accepts:outline-dashed data-over:bg-primary/10",
                    "empty:before:text-muted-fg empty:before:p-2 empty:before:text-xs empty:before:content-[attr(data-empty-label)]",
                  )}
                >
                  {ids.map((id) => {
                    const task = byId.get(id);
                    return task && <TaskCard key={id} task={task} projects={projects} now={now} />;
                  })}
                </BoardList>
              </section>
            );
          })
        }
      </BoardRoot>

      {tasks.hasNextPage && (
        <div className="border-line border-t px-4 py-2 md:px-8">
          <Button onClick={() => void tasks.fetchNextPage()} disabled={tasks.isFetchingNextPage} className="text-xs">
            {t(tasks.isFetchingNextPage ? "board.loadingOlder" : "board.loadOlder")}
          </Button>
        </div>
      )}
    </section>
  );
}

function TaskCard({ task, projects, now }: { task: Task; projects: Project[]; now: number }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const actions = useTaskActions();
  const title = taskTitle(task);
  const project = projectOf(task.cwd, projects);
  const done = isTerminal(task.status);
  const open = () => navigate({ to: "/tasks/$taskId", params: { taskId: task.id }, search: (s) => s });

  return (
    <BoardCard
      value={task.id}
      className={cx(
        "border-line bg-bg relative flex shrink-0 cursor-grab touch-none flex-col gap-1.5 overflow-hidden rounded-lg border py-2.5 pr-2 pl-4 select-none",
        "hover:border-input data-dragging:border-dashed data-dragging:opacity-40",
      )}
    >
      <span aria-hidden className={cx("absolute inset-y-0 left-0 w-1", STATUS_BG[task.status])} />
      <div className="flex items-start gap-1">
        <Link
          to="/tasks/$taskId"
          params={{ taskId: task.id }}
          search={(s) => s}
          draggable={false}
          className={cx(
            "min-w-0 flex-1 text-sm font-medium no-underline after:absolute after:inset-0",
            task.role ? "truncate capitalize" : "line-clamp-2",
          )}
        >
          {title}
        </Link>
        <Menu
          onAction={(value) => {
            if (value === "open") void open();
            else if (value === "cancel") void actions.cancel(task);
            else if (value === "retry") void actions.retry(task);
          }}
        >
          <MenuTrigger
            aria-label={t("board.actions", { title })}
            className="text-muted-fg relative z-1 size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none"
          >
            <EllipsisIcon aria-hidden className="size-3.5" />
          </MenuTrigger>
          <MenuContent className="min-w-44">
            <MenuItem value="open">
              <ExternalLinkIcon aria-hidden className="size-3.5" />
              {t("board.open")}
            </MenuItem>
            {done ? (
              <MenuItem value="retry">
                <RotateCcwIcon aria-hidden className="size-3.5" />
                {t("task.retry")}
              </MenuItem>
            ) : (
              <MenuItem value="cancel" className="text-failed" data-agent-confirm={t("task.cancelConfirm")}>
                <SquareIcon aria-hidden className="size-3.5" />
                {t("task.cancel")}
              </MenuItem>
            )}
          </MenuContent>
        </Menu>
      </div>
      {task.role && <p className="text-muted-fg line-clamp-2 text-xs leading-snug">{task.prompt}</p>}
      <p className="text-muted-fg flex items-center gap-2 text-xs">
        <AgentChip agent={task.agent} />
        {project && <span className="truncate">{project.name}</span>}
        <span className="ml-auto shrink-0 tabular-nums">
          {done ? relative(task.finished_at ?? task.created_at, now) : duration(task, now)}
        </span>
      </p>
    </BoardCard>
  );
}
