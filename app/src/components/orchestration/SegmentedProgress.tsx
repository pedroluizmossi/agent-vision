import { useTranslation } from "react-i18next";
import { Progress } from "@ui-sdk/react/progress";
import type { PlanState } from "@/api";
import { PlainButton } from "@/components/PlainButton";
import { cx } from "@/lib/cx";

type PlanItem = PlanState["items"][number];

export function itemStageLabel(plan: PlanState, item: PlanItem, t: (key: string) => string): string {
  const stage = plan.stages?.[item.id];
  if (stage) return t(`orch.stage.${stage}`);
  if (item.status === "in_review" && plan.tasks.some((row) => row.id === item.execution_id && row.worktree === "merged")) {
    return t("orch.stage.integrated");
  }
  return t(`plannedWork.status.${item.status}`);
}

export function itemVisualState(plan: PlanState, item: PlanItem): "accepted" | "review" | "running" | "blocked" | "open" {
  if (item.status === "accepted") return "accepted";
  const owner = plan.tasks.find((r) => r.id === item.execution_id);
  if (owner?.status === "running") return "running";
  if (item.status === "in_review") return "review";
  if (item.status === "waiting" || owner?.status === "failed" || owner?.status === "blocked") return "blocked";
  if (item.status === "in_progress") return "running";
  return "open";
}

const SEGMENT_TONE: Record<ReturnType<typeof itemVisualState>, string> = {
  accepted: "bg-completed",
  review: "bg-waiting",
  running: "bg-running animate-pulse",
  blocked: "bg-failed",
  open: "bg-muted-fg/25",
};

/** Barra de progresso segmentada: um bloco por entrega do plano, colorido pelo estado real. */
export function SegmentedProgress({
  plan,
  selectedId,
  onSelect,
  compact = false,
}: {
  plan: PlanState;
  selectedId?: string | null;
  onSelect?: (itemId: string) => void;
  compact?: boolean;
}) {
  const { t } = useTranslation();
  const tasks = plan.items.filter((item) => item.kind === "task");
  if (!tasks.length) return null;
  const accepted = tasks.filter((item) => item.status === "accepted").length;
  const bar = cx("flex w-full min-w-0 items-center gap-1", compact ? "h-1.5" : "h-2.5");
  const progress = { "aria-label": t("orch.progress"), value: accepted, max: tasks.length };
  const segments = tasks.map((item) => {
    const state = itemVisualState(plan, item);
    return { id: item.id, tone: SEGMENT_TONE[state], label: `${item.title} · ${itemStageLabel(plan, item, t)}` };
  });
  if (!onSelect) {
    return (
      <Progress {...progress} className={bar}>
        {segments.map(({ id, tone, label }) => <span key={id} title={label} className={cx("h-full flex-1 rounded-pill", tone)} />)}
      </Progress>
    );
  }
  // Os botões ficam fora da barra: o leitor de tela não anuncia o que está dentro de um `progressbar`.
  return (
    <div className="relative w-full">
      <Progress {...progress} className="sr-only min-w-0" />
      <div role="group" aria-label={t("orch.progressItems")} className={bar}>
        {segments.map(({ id, tone, label }) => (
          <PlainButton
            key={id}
            title={label}
            aria-label={label}
            aria-pressed={selectedId === id}
            onClick={() => onSelect(id)}
            className={cx(
              "h-full flex-1 cursor-pointer rounded-pill transition-all",
              tone,
              selectedId === id ? "ring-primary ring-offset-surface ring-2 ring-offset-1" : "hover:brightness-110",
            )}
          />
        ))}
      </div>
    </div>
  );
}
