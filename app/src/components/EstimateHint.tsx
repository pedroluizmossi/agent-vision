import { useTranslation } from "react-i18next";
import { GaugeIcon } from "lucide-react";
import type { EstimateQuery } from "@/api";
import { elapsed, money } from "@/lib/format";
import { useEstimate } from "@/lib/estimate";
import { estimateCost, useCostDisplay } from "@/lib/cost";

/** Linha discreta com o custo e a duração típicos das tarefas parecidas. Some sem amostras suficientes. */
export function EstimateHint({ query, enabled, timeoutSecs = 0 }: { query: EstimateQuery; enabled: boolean; timeoutSecs?: number }) {
  const { t } = useTranslation();
  const estimate = useEstimate(query, enabled);
  const costMode = useCostDisplay();
  if (!estimate) return null;

  // Duração arredondada ao segundo (acima de 1 min) para não mostrar décimos.
  const duration = (s: number | null) => (s == null ? null : elapsed(s >= 60 ? Math.round(s) * 1000 : s * 1000));
  const { p50, p90 } = estimateCost(estimate, costMode);
  const cost = p50 != null ? money(p50) : null;
  const costMax = p90 != null ? money(p90) : null;
  const time = duration(estimate.duration_p50_s);
  const summary =
    cost && time ? t("estimate.costAndDuration", { cost, costMax, duration: time })
    : cost ? t("estimate.costOnly", { cost, costMax })
    : time ? t("estimate.durationOnly", { duration: time })
    : null;
  const samples = t("estimate.samples", {
    count: estimate.samples,
    rate: Math.round((estimate.success_rate ?? 0) * 100),
  });

  // O tempo máximo escolhido costuma cortar a tarefa quando fica abaixo da duração típica (p90).
  const tight = timeoutSecs > 0 && estimate.duration_p90_s != null && estimate.duration_p90_s > timeoutSecs;
  return (
    <>
      <p role="status" className="text-muted-fg flex items-center justify-end gap-1.5 text-xs" title={t(`estimate.basis.${estimate.basis}`)}>
        <GaugeIcon aria-hidden className="size-3.5 shrink-0" />
        <span>{summary ? t("estimate.line", { summary, samples }) : samples}</span>
      </p>
      {tight && (
        <p role="status" className="text-failed text-right text-xs">
          {t("estimate.timeoutTight", { duration: duration(estimate.duration_p90_s) })}
        </p>
      )}
    </>
  );
}
