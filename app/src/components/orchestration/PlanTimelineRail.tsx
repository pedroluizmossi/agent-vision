import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { AGENT_LABEL, type PlanState } from "@/api";
import { planTimeline } from "@/lib/orchestration";
import { dateTime, money, relative } from "@/lib/format";
import { useNow } from "@/hooks/use-now";
import { cx } from "@/lib/cx";

type TimelineEntry = ReturnType<typeof planTimeline>[number];

function entryTone(entry: TimelineEntry): string {
  if (entry.outcome) {
    if (entry.outcome.event === "accepted" || entry.outcome.event === "review_approved" || entry.outcome.event === "check_passed") {
      return "bg-completed";
    }
    if (entry.outcome.event === "check_failed" || entry.outcome.event === "changes" || entry.outcome.event === "review_changes") {
      return "bg-failed";
    }
    return "bg-waiting";
  }
  if (entry.detail) {
    if (entry.detail.action === "pause" || entry.detail.action === "cancel") return "bg-waiting";
    if (entry.detail.ok === true) return "bg-completed";
    if (entry.detail.ok === false) return "bg-failed";
    return "bg-primary";
  }
  if (entry.step) {
    return entry.step.action === "retry" || entry.step.action === "fallback" ? "bg-waiting" : "bg-primary";
  }
  return "bg-muted-fg";
}

export function describeTimelineEntry(
  plan: PlanState,
  entry: TimelineEntry,
  t: TFunction,
): string {
  const tasks = plan.items.filter((item) => item.kind === "task");
  if (entry.outcome) {
    const item = tasks.find((i) => i.id === entry.outcome!.item);
    return t(`orch.outcome.${entry.outcome.event}`, {
      name: item?.title ?? entry.outcome.item.slice(0, 8),
      agent: entry.outcome.agent ? AGENT_LABEL[entry.outcome.agent] : t("orch.someone"),
    });
  }
  if (entry.detail) {
    // Nas etapas e na troca de perfil o valor é um id: vale o nome, se o plano ainda o tem.
    const id = entry.detail.value;
    const value = entry.detail.action === "run_stage" || entry.detail.action === "skip_stage"
      ? plan.finish_runs?.find((run) => run.stage_id === id)?.label
      : entry.detail.action === "profile" ? (plan.profile?.id === id ? plan.profile?.name : null)
      : typeof id === "number" ? money(id) : id;
    const target = tasks.find((i) => i.execution_id === entry.detail!.target);
    return [
      t(`plan.log.${entry.detail.action}`),
      target?.title,
      value,
      entry.detail.command,
      entry.detail.ok != null && t(entry.detail.ok ? "plan.passed" : "plan.invalid"),
    ]
      .filter(Boolean)
      .join(" · ");
  }
  if (entry.step) {
    const row = plan.tasks.find((r) => r.id === entry.step!.agent);
    const item = tasks.find((i) => i.id === entry.step!.item);
    return t(`orch.step.${entry.step.action}`, {
      name: item?.title ?? entry.step.item.slice(0, 8),
      agent: row ? AGENT_LABEL[row.agent] : entry.step.agent.slice(0, 8),
    });
  }
  return "";
}

/** Linha do tempo vertical com trilho e marcadores coloridos por tipo de evento. */
export function PlanTimelineRail({ plan, limit = 14 }: { plan: PlanState; limit?: number }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const entries = planTimeline(plan).slice(0, limit);
  if (!entries.length) return null;
  return (
    <ol aria-label={t("plan.history")} className="relative space-y-3 ps-4 before:bg-line before:absolute before:inset-y-1.5 before:start-[5px] before:w-px">
      {entries.map((entry, i) => (
        <li key={`${entry.at}-${i}`} className="relative text-xs">
          <span
            aria-hidden
            className={cx(
              "ring-surface absolute -start-4 top-1 size-2.5 rounded-pill ring-2",
              entryTone(entry),
            )}
          />
          <p className="text-fg leading-snug break-words">{describeTimelineEntry(plan, entry, t)}</p>
          <time
            dateTime={entry.at}
            title={dateTime(entry.at)}
            className="text-muted-fg mt-0.5 block text-[11px] tabular-nums"
          >
            {relative(entry.at, now)}
          </time>
        </li>
      ))}
    </ol>
  );
}
