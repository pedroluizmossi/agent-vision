import { useTranslation } from "react-i18next";
import { count } from "@/lib/format";
import { planDecisions, usePlans } from "@/lib/orchestration";

/**
 * O indicador da Orquestração na barra: quantas decisões os planos abertos esperam e se há agents rodando.
 * Lê os mesmos planos da central (o cache do Query é um só) e não mostra nada sem plano aberto.
 */
export function PlanPulse() {
  const { t } = useTranslation();
  const { rows } = usePlans();
  const decisions = rows.reduce((sum, row) => sum + (row.plan ? planDecisions(row.plan).length : 0), 0);
  const running = rows.reduce((sum, row) => sum + (row.summary?.running.length ?? 0), 0);
  if (!decisions && !running) return null;
  return decisions ? (
    <span role="status" aria-label={t("orch.pulse.decisions", { count: decisions })} title={t("orch.pulse.decisions", { count: decisions })}
      className="bg-primary text-primary-fg rounded-pill px-1.5 text-[0.6875rem] leading-4 font-semibold tabular-nums">{count(decisions)}</span>
  ) : (
    <span role="status" aria-label={t("orch.pulse.running", { count: running })} title={t("orch.pulse.running", { count: running })}
      className="bg-running size-1.5 rounded-pill" />
  );
}
