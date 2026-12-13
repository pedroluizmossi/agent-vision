import { Fragment, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle, AlertDialogTrigger } from "@ui-sdk/react/alert-dialog";
import { DownloadIcon, RefreshCwIcon, Trash2Icon } from "lucide-react";
import { api, type UsageHistoryScope, type UsageRecalculated } from "@/api";
import { count, dateTime, money } from "@/lib/format";
import { trackStartedJob, waitForJob } from "@/lib/jobs";
import { useUsageHistorySummary } from "@/lib/usage-history";
import { defineControl } from "@/lib/control-actions";

const exportAction = defineControl("usageHistoryActions.export", "usage.history.export");


/** `null` é "sem valor medido", diferente de zero. */
function optionalMoney(usd: number | null): string {
  return usd === null ? "—" : money(usd);
}

export function UsageHistoryActions({ source, days }: { source: UsageHistoryScope["source"]; days: number }) {
  const { t } = useTranslation();
  const query = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<{ kind: "cleared" | "error" } | { kind: "recalculated"; result: UsageRecalculated } | null>(null);
  const [scope, setScope] = useState<UsageHistoryScope | null>(null);
  const [confirmRecalc, setConfirmRecalc] = useState(false);
  const { query: history, range } = useUsageHistorySummary(source, days);
  const deliveries = history.data?.deliveries;
  const partial = history.data?.coverage.some((coverage) => coverage.partial > 0 || coverage.undated > 0);
  const covered = history.data?.coverage.some((coverage) => coverage.measured > 0);
  const perform = async (action: () => Promise<void>) => {
    setStatus(null);
    setBusy(true);
    try {
      await action();
    } catch {
      setStatus({ kind: "error" });
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-label={t("usage.history.title")} className="border-line flex flex-wrap items-center gap-2 border-t pt-4">
      {history.data && (
        <div className="basis-full space-y-1 text-sm">
          {!covered && <p className="text-muted-fg">{t("usage.history.noCoverage")}</p>}
          {partial && <p className="text-muted-fg">{t("usage.history.partial")}</p>}
          {history.data.coverage.map((c) => (
            <Fragment key={c.source}>
              {c.first_observed_at && c.last_observed_at && (
                <p className="text-muted-fg">
                  {t("usage.history.observedRange", {
                    source: t(`usage.history.source.${c.source === "session" ? "sessions" : "tasks"}`),
                    from: dateTime(c.first_observed_at),
                    to: dateTime(c.last_observed_at),
                  })}
                </p>
              )}
              {c.unpriced > 0 && (
                <p className="text-muted-fg">
                  {t("usage.history.unpriced", {
                    count: c.unpriced,
                    source: t(`usage.history.source.${c.source === "session" ? "sessions" : "tasks"}`),
                    tokens: count(c.unpriced_tokens),
                  })}
                </p>
              )}
            </Fragment>
          ))}
          {source !== "sessions" && deliveries && (
            <>
              <dl className="flex flex-wrap gap-x-6 gap-y-2">
                <div><dt className="text-muted-fg">{t("usage.history.completed")}</dt><dd>{count(deliveries.completed_executions)}</dd></div>
                <div><dt className="text-muted-fg">{t("usage.history.completedSpent")}</dt><dd>{optionalMoney(deliveries.spent_usd)}</dd></div>
                <div><dt className="text-muted-fg">{t("usage.history.completedApi")}</dt><dd>{optionalMoney(deliveries.api_equivalent_usd)}</dd></div>
                <div><dt className="text-muted-fg">{t("usage.history.accepted")}</dt><dd>{count(deliveries.accepted_work_items)}</dd></div>
                <div>
                  <dt className="text-muted-fg">{t("usage.history.perDelivery")}</dt>
                  <dd>{deliveries.accepted_work_items === 0 || deliveries.accepted_spent_usd === null
                    || deliveries.accepted_without_usage > 0 || deliveries.accepted_unpriced_observations > 0
                    ? "—" : money(deliveries.accepted_spent_usd / deliveries.accepted_work_items)}</dd>
                </div>
                <div><dt className="text-muted-fg">{t("usage.history.acceptedApi")}</dt><dd>{optionalMoney(deliveries.accepted_api_equivalent_usd)}</dd></div>
                <div><dt className="text-muted-fg">{t("usage.history.failed")}</dt><dd>{optionalMoney(deliveries.failed_spent_usd)}</dd></div>
                <div><dt className="text-muted-fg">{t("usage.history.cancelled")}</dt><dd>{optionalMoney(deliveries.cancelled_spent_usd)}</dd></div>
                <div><dt className="text-muted-fg">{t("usage.history.retries")}</dt><dd>{optionalMoney(deliveries.retry_spent_usd)}</dd></div>
              </dl>
              {deliveries.attempts_without_usage > 0 && (
                <p className="text-muted-fg">{t("usage.history.withoutUsage", { count: deliveries.attempts_without_usage })}</p>
              )}
              {deliveries.unpriced_observations > 0 && (
                <p className="text-muted-fg">{t("usage.history.completedUnpriced", { count: deliveries.unpriced_observations })}</p>
              )}
            </>
          )}
        </div>
      )}
      <Button {...exportAction.button(() => perform(async () => {
        const csv = await api.exportUsageHistory(range());
        const url = URL.createObjectURL(new Blob([csv], { type: "text/csv;charset=utf-8" }));
        const link = document.createElement("a");
        link.href = url;
        link.download = "agent-vision-usage-history.csv";
        link.click();
        URL.revokeObjectURL(url);
      }), { disabled: busy })}>
        <DownloadIcon aria-hidden /> {t("usage.history.export")}
      </Button>
      <AlertDialog open={confirmRecalc} onOpenChange={(open, details) => {
        setConfirmRecalc(open);
        if (!open && details.returnValue === "confirm") {
          void perform(async () => {
            // Num job: o fim relê tudo pelo cache dos jobs (`lib/jobs.ts`).
            const job = await api.recalculateUsageHistory();
            trackStartedJob(query, job);
            const done = await waitForJob(query, job.id);
            setStatus({ kind: "recalculated", result: done.result as UsageRecalculated });
          });
        }
      }}>
        <AlertDialogTrigger disabled={busy}>
          <RefreshCwIcon aria-hidden /> {t("usage.history.recalculate")}
        </AlertDialogTrigger>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle>{t("usage.history.recalculate")}</AlertDialogTitle>
          <AlertDialogDescription>{t("usage.history.recalculateConfirm")}</AlertDialogDescription>
          <div className="flex justify-end gap-2">
            <AlertDialogClose>{t("usage.history.cancel")}</AlertDialogClose>
            <AlertDialogClose
              value="confirm"
              className="bg-primary text-primary-fg border-primary"
              data-agent-confirm={t("usage.history.recalculate")}
            >
              {t("usage.history.recalculateAction")}
            </AlertDialogClose>
          </div>
        </AlertDialogContent>
      </AlertDialog>
      <AlertDialog open={scope !== null} onOpenChange={(open, details) => {
        if (open) setScope(range());
        else {
          setScope(null);
          if (details.returnValue === "confirm" && scope) void perform(async () => {
            await api.purgeUsageHistory(scope);
            await query.invalidateQueries();
            setStatus({ kind: "cleared" });
          });
        }
      }}>
        <AlertDialogTrigger disabled={busy}><Trash2Icon aria-hidden /> {t("usage.history.clear")}</AlertDialogTrigger>
        <AlertDialogBackdrop />
        <AlertDialogContent className="modal-confirm">
          <AlertDialogTitle>{t("usage.history.clear")}</AlertDialogTitle>
          <AlertDialogDescription>
            {t("usage.history.confirm", { source: t(`usage.history.source.${scope?.source ?? source}`), count: days })}
          </AlertDialogDescription>
          <div className="flex justify-end gap-2">
            <AlertDialogClose>{t("usage.history.cancel")}</AlertDialogClose>
            <AlertDialogClose value="confirm" className="text-failed" data-agent-confirm={t("usage.history.clear")}>
              {t("usage.history.delete")}
            </AlertDialogClose>
          </div>
        </AlertDialogContent>
      </AlertDialog>
      {status?.kind === "cleared" && <p role="status" className="text-muted-fg text-sm">{t("usage.history.cleared")}</p>}
      {status?.kind === "recalculated" && (
        <p role="status" className="text-muted-fg text-sm">
          {status.result.updated === 0
            ? t("usage.history.recalculateNone")
            : t("usage.history.recalculated", {
              count: status.result.updated,
              updated: count(status.result.updated),
              reclassified: count(status.result.reclassified),
              repriced: count(status.result.repriced),
            })}
        </p>
      )}
      {status?.kind === "error" && <p role="alert" className="text-failed text-sm">{t("usage.history.error")}</p>}
    </section>
  );
}
