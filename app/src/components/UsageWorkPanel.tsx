// Gasto do período por épico, feature ou tarefa planejada. Uma observação conta nos três níveis, então
// os níveis não se somam; o total de cada nível também não cobre as execuções avulsas.
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import type { PlannedWorkKind, UsageHistoryScope } from "@/api";
import { useProjects } from "@/lib/daemon";
import { money } from "@/lib/format";
import { WORK_KINDS, useWorkIndex } from "@/lib/planned-work";
import type { Origin } from "@/lib/origin";
import { useUsageHistorySummary } from "@/lib/usage-history";
import { WORK_KIND_ICON, WorkLink } from "./WorkTrail";

const TOP = 8;

export function UsageWorkPanel({ source, days, origin }: { source: UsageHistoryScope["source"]; days: number; origin?: Origin }) {
  const { t } = useTranslation();
  const [kind, setKind] = useState<PlannedWorkKind>("feature");
  const { query } = useUsageHistorySummary(source, days, origin);
  const index = useWorkIndex(true);
  const projects = useProjects().data ?? [];
  const all = query.data?.work ?? [];
  if (all.length === 0) return null;
  const rows = all.filter((row) => row.kind === kind).slice(0, TOP);
  const max = Math.max(...rows.map((row) => row.spent_usd ?? 0), 0);
  return (
    <section aria-labelledby="usage-work" className="flex min-w-0 flex-col gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="usage-work" className="text-sm font-semibold">{t("usage.work.title")}</h2>
        <SegmentedControl
          aria-label={t("usage.work.level")}
          value={kind}
          onValueChange={(value) => {
            const next = WORK_KINDS.find((k) => k === value);
            if (next) setKind(next);
          }}
        >
          <SegmentedControlIndicator />
          {WORK_KINDS.map((k) => (
            <SegmentedControlItem key={k} value={k}>{t(`board.planned.kind.${k}`)}</SegmentedControlItem>
          ))}
        </SegmentedControl>
      </div>
      <p className="text-muted-fg text-xs">{t("usage.work.hint")}</p>
      {rows.length === 0 ? (
        <p className="text-muted-fg border-line rounded-lg border border-dashed px-3 py-4 text-sm">{t("usage.work.empty")}</p>
      ) : (
        <ol className="flex flex-col gap-1.5 text-sm">
          {rows.map((row) => {
            const item = index.byId.get(row.id);
            const Icon = WORK_KIND_ICON[row.kind];
            const project = item ? projects.find((p) => p.id === item.project_id) : undefined;
            const spent = row.spent_usd;
            return (
              <li key={row.id} className="flex flex-col gap-0.5">
                <span className="flex min-w-0 items-center gap-2">
                  <Icon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                  {item ? (
                    <WorkLink item={item} className="min-w-0 flex-1 truncate underline-offset-2 hover:underline">{item.title}</WorkLink>
                  ) : (
                    <span className="text-muted-fg min-w-0 flex-1 truncate italic">{t("usage.work.removed")}</span>
                  )}
                  {project && <span className="text-muted-fg hidden truncate text-xs sm:inline">{project.name}</span>}
                  <span className="shrink-0 tabular-nums" title={row.unpriced_observations > 0 ? t("usage.work.unpriced", { count: row.unpriced_observations }) : undefined}>
                    {spent === null ? "—" : money(spent)}{row.unpriced_observations > 0 && spent !== null ? "+" : ""}
                  </span>
                </span>
                <span aria-hidden className="bg-muted h-1 overflow-hidden rounded-pill">
                  <span className="av-bar bg-primary block h-full" style={{ width: `${max > 0 ? ((spent ?? 0) / max) * 100 : 0}%` }} />
                </span>
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}
