import { TaskMenu } from "@/components/menus/TaskMenu";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { RadioIcon, SendIcon } from "lucide-react";
import { succeeded, type Task } from "@/api";
import { conversationRoute } from "@/lib/chats";
import { runAction } from "@/lib/actions";
import { relative } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";
import { cx } from "@/lib/cx";
import { StatusBadge } from "@/components/StatusBadge";
import { TaskCli, TaskMark } from "@/components/TaskFace";

/** Quantas tarefas terminadas o mural vazio lista. */
const RECENT_LIMIT = 5;

/** Nada rodando: convite para delegar e as últimas tarefas que terminaram. */
export function LiveEmpty({ tasks, recentOnly }: { tasks: Task[]; recentOnly?: boolean }) {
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
                  to={conversationRoute(task)}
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
