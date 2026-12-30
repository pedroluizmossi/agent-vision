import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import type { WorkflowRun, WorkflowRunItem } from "@/api";
import { WorkflowRunStatusBadge } from "@/components/workflows/WorkflowStatus";
import { useNow } from "@/hooks/use-now";
import { useWorkflowRuns } from "@/lib/daemon/workflows";
import { dateTime, relative } from "@/lib/format";
import { runTitle } from "@/lib/workflows";
import { validateRootSearch } from "@/router-search";

/** O link que abre a execução `run` na tela de Workflows. */
export const runLink = (run: string) => ({ to: "/workflows" as const, search: (s: Record<string, unknown>) => ({ ...validateRootSearch(s), tab: "runs" as const, run }) });

/** As execuções de workflow que um agendamento ou bot pediu (`origin`), das mais novas às mais antigas. */
export const useOriginRuns = (origin: string, limit = 20) => useWorkflowRuns({ origin, limit });

/** Uma execução de workflow numa lista de execuções de bot ou agendamento. */
export function OriginRunRow({ run }: { run: WorkflowRunItem }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const title = runTitle(run);
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2">
      <WorkflowRunStatusBadge run={run} />
      <Link {...runLink(run.id)} className="hover:text-primary min-w-0 flex-1 truncate text-sm font-medium" title={title}>{title}</Link>
      <span className="border-line text-muted-fg rounded-pill border px-2 text-xs leading-5">{t("workflows.badge")}</span>
      <span className="text-muted-fg text-xs tabular-nums" title={dateTime(run.started_at)}>{relative(run.started_at, now)}</span>
    </li>
  );
}

/** O estado da última execução, com o link para ela. */
export function LastRun({ id, status, label }: { id: string; status: WorkflowRun["status"]; label: string }) {
  return (
    <Link {...runLink(id)} className="no-underline" aria-label={label}><WorkflowRunStatusBadge run={{ status, waiting_since: null }} /></Link>
  );
}
