import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Progress, ProgressIndicator, ProgressTrack } from "@ui-sdk/react/progress";
import { toast } from "@ui-sdk/react/toast";
import { SquareIcon } from "lucide-react";
import type { Job } from "@/api";
import { money } from "@/lib/format";
import { isRunning, jobLabel, useCancelJob } from "@/lib/jobs";
import { defineControl } from "@/lib/control-actions";

const cancelJobAction = defineControl("jobStatusLine.cancelJob", "activity.cancelJob");


/** Andamento de um job na tela que o pediu: o texto, a barra, o custo até agora e o botão de cancelar. */
export function JobStatusLine({ job, text }: { job: Job | undefined; text: string }) {
  const { t } = useTranslation();
  const cancel = useCancelJob();
  const progress = job && isRunning(job) ? job.progress : undefined;
  const label = job ? jobLabel(job) : text;
  return (
    <div role="status" className="flex flex-col gap-1.5 text-sm">
      <span className="text-muted-fg flex flex-wrap items-center gap-x-2">
        <span>{job?.cancel_requested ? t("activity.cancelling") : text}</span>
        {progress && <span className="tabular-nums">{t("activity.step", { step: progress.step, total: progress.total })}</span>}
        {job?.cost_usd != null && <span className="tabular-nums">{money(job.cost_usd)}</span>}
        {job && isRunning(job) && job.cancellable && (
          <Button
            aria-label={t("activity.cancelJob", { job: label })}
            {...cancelJobAction.button(() => cancel.mutate(job.id, { onError: (e) => toast.error(t("activity.cancelError"), { description: e.message }) }), { disabled: job.cancel_requested || cancel.isPending })}
            className="text-muted-fg h-auto gap-1 border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none"
          >
            <SquareIcon aria-hidden className="size-3" /> {t("activity.cancel")}
          </Button>
        )}
      </span>
      <Progress value={progress && progress.total > 0 ? progress.step : null} max={progress?.total || 100} aria-label={label}>
        <ProgressTrack className="bg-muted h-1 max-w-80 overflow-hidden rounded-pill">
          <ProgressIndicator className="bg-running h-full rounded-pill data-indeterminate:w-1/3 data-indeterminate:motion-safe:animate-pulse" />
        </ProgressTrack>
      </Progress>
    </div>
  );
}
