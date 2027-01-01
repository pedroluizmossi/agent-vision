import { MenuItem } from "@ui-sdk/react/menu";
import { TaskMenu } from "@/components/menus/TaskMenu";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { RefreshCwIcon, Trash2Icon } from "lucide-react";
import { api, isIdle, isSettled } from "@/api";
import { useDiscardWorktree } from "@/lib/daemon";
import { bytes, relative } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";
import { worktreeDelivery } from "@/lib/worktree-delivery";
import { cx } from "@/lib/cx";
import { StatusBadge } from "./StatusBadge";

/** Worktrees abertas das tarefas, com tamanho e idade, para liberar espaço; e pastas órfãs. */
export function WorktreesPanel() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const report = useQuery({ queryKey: ["worktrees"], queryFn: api.worktrees, staleTime: 0 });
  const discard = useDiscardWorktree();
  const [confirming, setConfirming] = useState<string | null>(null);
  const now = Date.now();
  const open = report.data?.open ?? [];
  const total = open.reduce((sum, w) => sum + (w.size_bytes ?? 0), 0);

  const remove = async (id: string) => {
    setConfirming(null);
    try {
      await discard.mutateAsync(id);
      toast.success(t("worktrees.discarded"));
      await qc.invalidateQueries({ queryKey: ["worktrees"] });
    } catch (e) {
      toast.error(t("review.discardError"), { description: e instanceof Error ? e.message : undefined });
    }
  };

  return (
    <section aria-labelledby="worktrees-title" className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <h3 id="worktrees-title" className="text-sm font-medium">{t("worktrees.title")}</h3>
        <Button
          aria-label={t("worktrees.refresh")}
          title={t("worktrees.refresh")}
          onClick={() => void report.refetch()} disabled={report.isFetching}
          className="text-muted-fg h-auto border-transparent bg-transparent p-1 shadow-none"
        >
          <RefreshCwIcon aria-hidden className="size-3.5" />
        </Button>
      </div>
      {report.isPending && <p className="text-muted-fg text-sm">{t("worktrees.loading")}</p>}
      {report.isError && <p role="alert" className="text-failed text-sm">{t("worktrees.error")}</p>}
      {report.data && (
        <>
          <p className="text-muted-fg text-sm">
            {open.length === 0 ? t("worktrees.none") : t("worktrees.summary", { count: open.length, size: bytes(total) })}
          </p>
          {open.length > 0 && (
            <ul aria-label={t("worktrees.title")} className="border-line divide-line flex flex-col divide-y rounded-lg border">
              {open.map(({ task, size_bytes, size_partial }) => {
                const delivery = worktreeDelivery(task.worktree, t);
                return (
                <li key={task.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2 text-sm">
                  <TaskMenu task={task} extra={<MenuItem className="text-failed" onSelect={() => setConfirming(task.id)} disabled={!isSettled(task.status) || discard.isPending}>{t("worktrees.discard", { branch: task.worktree?.branch })}</MenuItem>}><span className="flex min-w-0 flex-1 flex-col">
                    <Link to="/tasks/$taskId" params={{ taskId: task.id }} className="truncate">{taskTitle(task)}</Link>
                    <span className="text-muted-fg truncate font-mono text-xs">{task.worktree?.branch}</span>
                    {delivery && <span className={cx("text-xs", delivery.delivered ? "text-muted-fg" : "text-cancelled")}>{delivery.text}</span>}
                  </span>
                  <StatusBadge status={task.status} />
                  <span className="text-muted-fg text-xs tabular-nums">{relative(task.created_at, now)}</span>
                  <span className="text-xs tabular-nums">
                    {size_bytes == null ? t("worktrees.missing") : `${size_partial ? "≥ " : ""}${bytes(size_bytes)}`}
                  </span>
                  {confirming === task.id ? (
                    <>
                    <Button onClick={() => setConfirming(null)}>{t("task.cancel")}</Button>
                    <Button
                      className="text-failed"
                      onClick={() => void remove(task.id)} data-agent-confirm={t("worktrees.confirm", { branch: task.worktree?.branch })}
                    >
                      <Trash2Icon aria-hidden /> {t("worktrees.confirm", { branch: task.worktree?.branch })}
                    </Button>
                    </>
                  ) : (
                    <Button
                      title={isSettled(task.status) ? undefined : t(isIdle(task.status) ? "review.unsettled" : "review.running")}
                      aria-label={t("worktrees.discard", { branch: task.worktree?.branch })}
                      onClick={() => setConfirming(task.id)} disabled={!isSettled(task.status) || discard.isPending}
                      className="text-failed"
                    >
                      <Trash2Icon aria-hidden />
                    </Button>
                  )}</TaskMenu>
                </li>
                );
              })}
            </ul>
          )}
          {report.data.orphans.length > 0 && (
            <div className="flex flex-col gap-1">
              <p className="text-sm">{t("worktrees.orphans", { count: report.data.orphans.length })}</p>
              <ul className="text-muted-fg font-mono text-xs">
                {report.data.orphans.map((path) => <li key={path} className="truncate">{path}</li>)}
              </ul>
            </div>
          )}
        </>
      )}
    </section>
  );
}
