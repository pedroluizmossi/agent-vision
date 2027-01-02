import type { TFunction } from "i18next";
import i18n from "@/lib/i18n";
import { money } from "@/lib/format";
import type { UsageMetric } from "@/lib/usage";

/** Número curto (12 mil, 1,2 mi) no idioma ativo, para tokens. */
export const compact = (n: number) =>
  new Intl.NumberFormat(i18n.resolvedLanguage, { notation: "compact", maximumFractionDigits: 1 }).format(n);

/** O número curto com o sinal (+12 mil, -3 mil), para uma diferença. */
export const compactChange = (n: number) =>
  new Intl.NumberFormat(i18n.resolvedLanguage, { notation: "compact", maximumFractionDigits: 1, signDisplay: "exceptZero" }).format(n);

/** Horas com até uma casa decimal ("1,5 h"). */
export const hoursText = (hours: number, t: TFunction) =>
  t("usage.hours", { value: hours.toLocaleString(i18n.resolvedLanguage, { maximumFractionDigits: 1 }) });

/** Valor de uma métrica como texto: dólar, contagem, tokens curtos ou horas. */
export function formatMetric(value: number, metric: UsageMetric, t: TFunction): string {
  switch (metric) {
    case "cost": return money(value);
    case "api": return t("usage.apiEquivalentValue", { cost: money(value) });
    // A média e as linhas de grade podem ter fração: uma casa basta.
    case "tasks": return value.toLocaleString(i18n.resolvedLanguage, { maximumFractionDigits: 1 });
    case "tokens": return compact(value);
    case "hours": return hoursText(value, t);
  }
}

/** Variação percentual com seta ("↑ 23%"); `null` quando não há base de comparação. */
export function changeText(ratio: number | null): string | null {
  if (ratio == null) return null;
  const percent = Math.round(Math.abs(ratio) * 100);
  if (percent === 0) return "= 0%";
  return `${ratio > 0 ? "↑" : "↓"} ${percent.toLocaleString(i18n.resolvedLanguage)}%`;
}
