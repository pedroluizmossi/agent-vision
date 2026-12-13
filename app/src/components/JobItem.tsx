import { MenuItem } from "@ui-sdk/react/menu";
import { RowMenu } from "@/components/menus/ActionMenu";
import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { Progress, ProgressIndicator, ProgressTrack } from "@ui-sdk/react/progress";
import { toast } from "@ui-sdk/react/toast";
import { SquareIcon } from "lucide-react";
import type { Job } from "@/api";
import { useNow } from "@/hooks/use-now";
import { cx } from "@/lib/cx";
import { elapsed, money, relative } from "@/lib/format";
import { isRunning, jobLabel, useCancelJob } from "@/lib/jobs";
import { defineControl } from "@/lib/control-actions";

const detailsAction = defineControl("jobItem.details", "contextMenu.details");
const cancelAction = defineControl("jobItem.cancel", "activity.cancel");


const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/** Para onde leva um job do diário: a origem que ele resume. Os outros não têm tela própria. */
function jobLink(job: Job): ReactNode | null {
  const [kind, ...rest] = job.target.split(":");
  if (!job.kind.startsWith("journal.")) return null;
  if (kind === "task" && rest[0]) return <Link to="/tasks/$taskId" params={{ taskId: rest[0] }} search={(s) => s} className="hover:underline">{job.subject ?? rest[0]}</Link>;
  if (kind === "project" && rest[0]) return <Link to="/projects/$projectId" params={{ projectId: rest[0] }} search={(s) => s} className="hover:underline">{job.subject ?? rest[0]}</Link>;
  if (kind === "session" && rest.length >= 2) {
    const [agent, ...id] = rest;
    return <Link to="/sessions/$agent/$sessionId" params={{ agent, sessionId: id.join(":") }} search={(s) => s} className="hover:underline">{job.subject ?? id.join(":")}</Link>;
  }
  return null;
}

/** Um job: tipo, origem, andamento, custo, tempo, erro e o botão de cancelar. */
export function JobItem({ job, className }: { job: Job; className?: string }) {
  const { t } = useTranslation();
  const now = useNow(isRunning(job) ? 1000 : 60_000);
  const cancel = useCancelJob();
  const [details, setDetails] = useState(false);
  const stop = () => cancel.mutate(job.id, { onError: (e) => toast.error(t("activity.cancelError"), { description: e.message }) });
  const label = jobLabel(job);
  const subject = jobLink(job) ?? job.subject;
  const progress = job.progress;
  const time = isRunning(job)
    ? elapsed(now - Date.parse(job.started_at))
    : relative(job.finished_at ?? job.started_at, now);
  const cancelActionProps = cancelAction.bind(stop, { disabled: job.cancel_requested || cancel.isPending });
  return (
    <RowMenu items={<>
      <MenuItem {...detailsAction.item(() => setDetails(!details))}>{t("contextMenu.details")}</MenuItem>
      {isRunning(job) && job.cancellable && <MenuItem className="text-failed"
        {...cancelActionProps.item}>{t("activity.cancel")}</MenuItem>}
    </>}><li className={cx("flex min-w-0 flex-col gap-1 px-3 py-2", className)} aria-label={label}>
      <span className="flex min-w-0 items-center gap-2 text-sm">
        <span className="min-w-0 flex-1 truncate font-medium">{label}</span>
        {isRunning(job) && job.cancellable && (
          <Button
            aria-label={t("activity.cancelJob", { job: label })}
            title={t("activity.cancel")}
            {...cancelActionProps.button}
            className={ghost}
          >
            <SquareIcon aria-hidden className="size-3.5" />
          </Button>
        )}
      </span>
      {details && <p className="text-muted-fg break-all text-xs">{job.target} · {job.id}</p>}
      {subject && <span className="text-muted-fg truncate text-xs">{subject}</span>}
      {isRunning(job) && (
        <Progress
          value={progress && progress.total > 0 ? progress.step : null}
          max={progress?.total || 100}
          aria-label={t("activity.progress", { job: label })}
        >
          <ProgressTrack className="bg-muted h-1 overflow-hidden rounded-pill">
            <ProgressIndicator className="bg-running h-full rounded-pill data-indeterminate:w-1/3 data-indeterminate:motion-safe:animate-pulse" />
          </ProgressTrack>
        </Progress>
      )}
      <span className="text-muted-fg flex flex-wrap items-center gap-x-2 text-xs tabular-nums">
        <span className={cx(job.status === "failed" && "text-failed", job.status === "done" && "text-completed")}>
          {job.cancel_requested && isRunning(job) ? t("activity.cancelling") : t(`activity.status.${job.status}`)}
        </span>
        {progress && isRunning(job) && <span>{t("activity.step", { step: progress.step, total: progress.total })}</span>}
        {job.cost_usd != null && <span>{money(job.cost_usd)}</span>}
        <span>{time}</span>
      </span>
      {job.error && <span role="note" className="text-failed text-xs [overflow-wrap:anywhere]">{job.error}</span>}
    </li></RowMenu>
  );
}
