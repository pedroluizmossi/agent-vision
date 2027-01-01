import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { UseQueryResult } from "@tanstack/react-query";
import type { WorkflowRunItem } from "@/api";
import { WorkflowRunDetail } from "@/components/workflows/WorkflowRunDetail";
import { WorkflowRunStatusBadge } from "@/components/workflows/WorkflowStatus";
import { useNow } from "@/hooks/use-now";
import { projectName } from "@/lib/bot-links";
import { cx } from "@/lib/cx";
import { useProjects } from "@/lib/daemon";
import { duration, relative } from "@/lib/format";
import { useScope } from "@/lib/workspaces";
import { isOpenRun, runRatio, runStatus, runTitle, sortRuns } from "@/lib/workflows";
import { PlainButton } from "@/components/PlainButton";

/** As execuções (as que esperam você primeiro) e, ao lado, a escolhida. Segue o espaço de trabalho escolhido no cabeçalho. */
export function WorkflowRuns({ runs, selected, onSelect }: {
  runs: UseQueryResult<WorkflowRunItem[]>;
  selected?: string;
  onSelect: (id: string) => void;
}) {
  const { t } = useTranslation();
  const scope = useScope();
  const projects = useProjects().data;
  const list = sortRuns(runs.data ?? []).filter((run) => scope.includes(run.project));
  // Sem escolha, abre a primeira e fica nela: a lista muda de ordem quando uma termina, e o detalhe não pode pular.
  const [first, setFirst] = useState<string>();
  const validFirst = first && list.some((run) => run.id === first) ? first : undefined;
  if (!validFirst && list[0]) setFirst(list[0].id);
  const current = selected ?? validFirst ?? list[0]?.id;
  if (runs.isLoadingError) return <p role="alert" className="text-failed text-sm">{runs.error.message}</p>;
  if (runs.isPending) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("workflows.loading")}</p>;
  if (list.length === 0 && !selected) return <p className="text-muted-fg text-sm">{t("workflows.noRuns")}</p>;
  return (
    <div className="grid items-start gap-4 lg:grid-cols-[minmax(16rem,22rem)_minmax(0,1fr)]">
      <ul aria-label={t("workflows.tab.runs")} className="border-line divide-line flex max-h-64 flex-col divide-y overflow-y-auto rounded-lg border lg:max-h-[calc(100dvh-16rem)]">
        {list.map((run) => (
          <RunRow key={run.id} run={run} project={projectName(projects, run.project)}
            selected={run.id === current} onSelect={() => onSelect(run.id)} />
        ))}
      </ul>
      {current && <WorkflowRunDetail key={current} id={current} onOpen={onSelect} />}
    </div>
  );
}

function RunRow({ run, project, selected, onSelect }: {
  run: WorkflowRunItem;
  project: string;
  selected: boolean;
  onSelect: () => void;
}) {
  const { t } = useTranslation();
  const open = isOpenRun(run.status);
  const now = useNow(open ? 1_000 : 60_000);
  const { progress } = run;
  return (
    <li>
      <PlainButton aria-current={selected || undefined} onClick={onSelect}
        className={cx("hover:bg-muted/60 flex w-full flex-col gap-1.5 p-3 text-start", selected && "bg-muted")}>
        <span className="flex items-center justify-between gap-2">
          <span className="truncate text-sm font-medium">{runTitle(run)}</span>
          <WorkflowRunStatusBadge run={run} />
        </span>
        {open && progress.total > 0 && (
          <span aria-hidden className="bg-muted rounded-pill block h-1 overflow-hidden">
            <span className={cx("av-bar rounded-pill block h-full", runStatus(run) === "waiting_human" ? "bg-waiting" : "bg-running")} style={{ width: `${runRatio(progress) * 100}%` }} />
          </span>
        )}
        <span className="text-muted-fg flex flex-wrap gap-x-2 text-xs tabular-nums">
          <span className="truncate">{project}</span>
          <span>{t("workflows.progress", { done: progress.done + progress.failed, total: progress.total })}</span>
          <span>{open ? duration(run, now) : relative(run.started_at, now)}</span>
        </span>
      </PlainButton>
    </li>
  );
}
