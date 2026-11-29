import { describe, expect, it } from "vitest";
import type { UsageForecast } from "@/api";
import { budgetCrossDay, budgetStatus, forecastBar, forecastChart, forecastMetric, variability } from "./usage-forecast";

const q = (p50: number, spread = 2) => ({ p10: p50 - spread, p50, p90: p50 + spread });

function forecast(over: Partial<UsageForecast> = {}): UsageForecast {
  return {
    metric: "equivalent", method: "weekly_mean", period_start: "2026-11-27", period_end: "2026-12-01", today: "2026-11-29",
    history_days: 30, realized: 7, total: q(27),
    history: [{ day: "2026-11-27", value: 2 }, { day: "2026-11-28", value: 4 }, { day: "2026-11-29", value: 1 }],
    daily: [
      { day: "2026-11-29", value: q(4), cumulative: q(10) },
      { day: "2026-11-30", value: q(5), cumulative: q(27) },
    ],
    model_mae: null, baseline_mae: 1, over_budget: null, unpriced_tokens: 0, ...over,
  };
}

describe("projeção do uso", () => {
  it("a métrica segue o custo mostrado", () => {
    expect(forecastMetric("spent")).toBe("spent");
    expect(forecastMetric("equivalent")).toBe("equivalent");
  });

  it("classifica o orçamento pela mediana e pelo p90", () => {
    expect(budgetStatus(forecast(), null)).toBeNull();
    expect(budgetStatus(forecast({ total: null }), 10)).toBeNull();
    expect(budgetStatus(forecast(), 26)).toBe("over");
    expect(budgetStatus(forecast(), 28)).toBe("risk");
    expect(budgetStatus(forecast(), 30)).toBe("ok");
  });

  it("acha o dia em que a mediana passa do orçamento", () => {
    expect(budgetCrossDay(forecast(), 20)).toBe("2026-11-30");
    expect(budgetCrossDay(forecast(), 100)).toBeNull();
  });

  it("orçamento já estourado mostra o dia em que o realizado passou, não hoje", () => {
    // Realizado no período: 2 em 27/11 e 4 em 28/11 (acumulado 6 passa de 5).
    expect(budgetCrossDay(forecast(), 5)).toBe("2026-11-28");
    // Dias antes do período não contam no acumulado.
    const before = forecast({ history: [{ day: "2026-11-20", value: 50 }, ...forecast().history] });
    expect(budgetCrossDay(before, 5)).toBe("2026-11-28");
  });

  it("o previsto parte do realizado até ontem", () => {
    const chart = forecastChart(forecast(), 40);
    expect(chart.days).toEqual(["2026-11-27", "2026-11-28", "2026-11-29", "2026-11-30"]);
    expect(chart.realized).toEqual([[0, 0], [1, 2], [2, 6]]);
    expect(chart.p50).toEqual([[2, 6], [3, 10], [4, 27]]);
    expect(chart.max).toBeCloseTo(40 * 1.08);
  });
});

describe("variação e barra da projeção", () => {
  it("compara o erro com o dia médio, sem contar hoje", () => {
    // Dias completos: 2 e 4 (média 3); erro da referência 1 → um terço.
    expect(variability(forecast())).toEqual({ level: "uneven", share: 1 / 3 });
    expect(variability(forecast({ baseline_mae: 0.3 }))?.level).toBe("steady");
    expect(variability(forecast({ baseline_mae: 3 }))?.level).toBe("volatile");
    expect(variability(forecast({ method: "holt_winters", model_mae: null }))).toBeNull();
  });

  it("dias zerados antes do primeiro uso não baixam o dia médio", () => {
    const zeros = Array.from({ length: 10 }, (_, i) => ({ day: `2026-11-${String(10 + i).padStart(2, "0")}`, value: 0 }));
    expect(variability(forecast({ history: [...zeros, ...forecast().history] }))).toEqual({ level: "uneven", share: 1 / 3 });
  });

  it("põe realizado, faixa, mediana e orçamento na mesma escala", () => {
    const bar = forecastBar(forecast(), 50)!;
    expect(bar.budget).toBeCloseTo(100 / 1.05);
    expect(bar.p50).toBeCloseTo((27 / 52.5) * 100);
    expect(bar.realized).toBeLessThan(bar.p10);
    expect(forecastBar(forecast({ total: null }), 50)).toBeNull();
    expect(forecastBar(forecast(), null)?.p90).toBeCloseTo(100 / 1.05);
  });
});
