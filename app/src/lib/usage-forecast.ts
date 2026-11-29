import type { ForecastMetric, UsageForecast } from "@/api";
import type { CostDisplay } from "@/lib/user-settings";

/** A métrica da projeção segue o custo mostrado (`lib/cost.ts`). */
export function forecastMetric(mode: CostDisplay): ForecastMetric {
  return mode === "spent" ? "spent" : "equivalent";
}

export type BudgetStatus = "ok" | "risk" | "over";

/**
 * Situação do orçamento: `over` quando a mediana passa dele, `risk` quando só o p90 passa e `ok` quando
 * nem o p90 passa. `null` sem orçamento ou sem projeção.
 */
export function budgetStatus(forecast: UsageForecast, budget: number | null): BudgetStatus | null {
  if (budget == null || !forecast.total) return null;
  if (forecast.total.p50 > budget) return "over";
  return forecast.total.p90 > budget ? "risk" : "ok";
}

/**
 * Primeiro dia em que o acumulado passa do orçamento: o realizado, quando já passou (o dia em que
 * passou, não hoje), senão a mediana prevista.
 */
export function budgetCrossDay(forecast: UsageForecast, budget: number | null): string | null {
  if (budget == null) return null;
  if (forecast.realized > budget) {
    let sum = 0;
    for (const h of forecast.history) {
      if (h.day < forecast.period_start) continue;
      sum += h.value;
      if (sum > budget) return h.day;
    }
    return forecast.today;
  }
  return forecast.daily.find((d) => d.cumulative.p50 > budget)?.day ?? null;
}

export type ForecastChart = {
  /** Dias do período, na ordem. */
  days: string[];
  /** Acumulado realizado por índice de dia (até ontem), começando em 0 antes do primeiro dia. */
  realized: [number, number][];
  /** Faixa e mediana do acumulado previsto, a partir do fim de ontem. */
  p10: [number, number][];
  p50: [number, number][];
  p90: [number, number][];
  max: number;
};

/**
 * Pontos do gráfico acumulado, com x em "dias desde o começo do período" (o fim do dia `i` fica em
 * `i + 1`). O previsto parte do realizado até ontem, para as linhas se encontrarem.
 */
export function forecastChart(forecast: UsageForecast, budget: number | null): ForecastChart {
  const days: string[] = [];
  for (let d = new Date(`${forecast.period_start}T12:00:00Z`); ; d.setUTCDate(d.getUTCDate() + 1)) {
    const day = d.toISOString().slice(0, 10);
    if (day >= forecast.period_end) break;
    days.push(day);
  }
  const todayIndex = Math.max(0, days.indexOf(forecast.today));
  const values = new Map(forecast.history.map((h) => [h.day, h.value]));
  const realized: [number, number][] = [[0, 0]];
  let sum = 0;
  for (let i = 0; i < todayIndex; i++) {
    sum += values.get(days[i]) ?? 0;
    realized.push([i + 1, sum]);
  }
  const line = (q: "p10" | "p50" | "p90") => [
    [todayIndex, sum] as [number, number],
    ...forecast.daily.map((d, h) => [todayIndex + h + 1, d.cumulative[q]] as [number, number]),
  ];
  const p90 = line("p90");
  const top = Math.max(sum, forecast.realized, ...p90.map(([, v]) => v), budget ?? 0);
  return { days, realized, p10: line("p10"), p50: line("p50"), p90, max: top > 0 ? top * 1.08 : 1 };
}

export type Variability = "steady" | "uneven" | "volatile";

/** Dias que o daemon usa para medir o erro (`BACKTEST_DAYS` em `forecast.rs`). */
const BACKTEST_DAYS = 28;

/**
 * Quanto os dias variam: o erro médio de um passo do método usado em relação ao dia médio dos mesmos
 * dias em que o erro foi medido (os últimos, sem hoje, que está incompleto, nem os dias antes do
 * primeiro uso). `share` é essa fração; `null` sem erro medido ou sem gasto.
 */
export function variability(forecast: UsageForecast): { level: Variability; share: number } | null {
  const error = forecast.method === "holt_winters" ? forecast.model_mae : forecast.baseline_mae;
  const past = forecast.history.filter((h) => h.day < forecast.today);
  const first = past.findIndex((h) => h.value > 0);
  const days = (first < 0 ? [] : past.slice(first)).slice(-BACKTEST_DAYS);
  const mean = days.reduce((sum, h) => sum + h.value, 0) / Math.max(1, days.length);
  if (error == null || !(mean > 0)) return null;
  const share = error / mean;
  return { level: share < 0.25 ? "steady" : share < 0.6 ? "uneven" : "volatile", share };
}

export type ForecastBar = { realized: number; p10: number; p50: number; p90: number; budget: number | null };

/** Posições (0–100) da barra de progresso: realizado, faixa, mediana e orçamento na mesma escala. */
export function forecastBar(forecast: UsageForecast, budget: number | null): ForecastBar | null {
  const total = forecast.total;
  if (!total) return null;
  const max = Math.max(total.p90, budget ?? 0, forecast.realized) * 1.05;
  if (!(max > 0)) return null;
  const at = (value: number) => Math.min(100, Math.max(0, (value / max) * 100));
  return {
    realized: at(forecast.realized), p10: at(total.p10), p50: at(total.p50), p90: at(total.p90),
    budget: budget == null ? null : at(budget),
  };
}

/** O gráfico acumulado só vale quando ainda falta uma semana ou mais do período. */
export const CHART_MIN_DAYS = 7;
