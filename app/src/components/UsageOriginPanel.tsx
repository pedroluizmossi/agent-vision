// O gasto do período por quem pediu. As origens somam o total; clicar numa delas filtra a tela por ela.
import { useTranslation } from "react-i18next";
import { PlainButton } from "@/components/PlainButton";
import { cx } from "@/lib/cx";
import type { UsageHistoryScope } from "@/api";
import type { UsageOriginSpend } from "@/bindings/core";
import { useCostDisplay } from "@/lib/cost";
import { money } from "@/lib/format";
import { type Origin, originOf } from "@/lib/origin";
import { compact } from "@/lib/usage-format";
import { useUsageHistorySummary } from "@/lib/usage-history";

const sum = (a: number | null, b: number | null) => (a === null && b === null ? null : (a ?? 0) + (b ?? 0));

/** Uma linha por origem que a tela conhece: a ausente e a de uma versão mais nova são a mesma. */
function merged(rows: readonly UsageOriginSpend[]) {
  const out = new Map<Origin, Omit<UsageOriginSpend, "origin"> & { key: Origin }>();
  for (const { origin, ...row } of rows) {
    const key = originOf(origin);
    const same = out.get(key);
    out.set(key, same ? {
      key, spent_usd: sum(same.spent_usd, row.spent_usd), api_equivalent_usd: sum(same.api_equivalent_usd, row.api_equivalent_usd),
      tokens_in: same.tokens_in + row.tokens_in, tokens_out: same.tokens_out + row.tokens_out,
      observations: same.observations + row.observations, unpriced_observations: same.unpriced_observations + row.unpriced_observations,
    } : { key, ...row });
  }
  return [...out.values()];
}

export function UsageOriginPanel({ source, days, origin, onPick }: {
  source: UsageHistoryScope["source"];
  days: number;
  /** A origem que já filtra a tela. A divisão continua a do período inteiro. */
  origin?: Origin;
  onPick: (origin: Origin | undefined) => void;
}) {
  const { t } = useTranslation();
  const mode = useCostDisplay();
  const rows = merged(useUsageHistorySummary(source, days).query.data?.by_origin ?? []);
  if (rows.length === 0) return null;
  const shown = rows.map((row) => {
    const known = row.spent_usd !== null || (mode === "equivalent" && row.api_equivalent_usd !== null);
    return { ...row, cost: known ? (row.spent_usd ?? 0) + (mode === "equivalent" ? row.api_equivalent_usd ?? 0 : 0) : null };
  }).sort((a, b) => (b.cost ?? 0) - (a.cost ?? 0));
  const total = shown.reduce((sum, row) => sum + (row.cost ?? 0), 0);
  return (
    <section aria-labelledby="usage-origin" className="flex min-w-0 flex-col gap-2">
      <h2 id="usage-origin" className="text-sm font-semibold">{t("usage.origin.title")}</h2>
      <p className="text-muted-fg text-xs">{t("usage.origin.hint")}</p>
      <ol className="flex flex-col gap-1.5 text-sm">
        {shown.map((row) => {
          const share = total > 0 ? (row.cost ?? 0) / total : 0;
          const picked = origin === row.key;
          return (
            <li key={row.key} className={cx(origin && !picked && "opacity-50")}>
              <PlainButton aria-pressed={picked} onClick={() => onPick(picked ? undefined : row.key)} className="hover:text-primary flex w-full flex-col gap-0.5 text-start">
                <span className="flex min-w-0 items-center gap-3">
                  <span className="min-w-0 flex-1 truncate">{t(`origin.${row.key}`)}</span>
                  <span className="text-muted-fg shrink-0 text-xs tabular-nums">{t("usage.origin.tokens", { tokens: compact(row.tokens_in + row.tokens_out) })}</span>
                  <span className="shrink-0 tabular-nums" title={row.unpriced_observations > 0 ? t("usage.work.unpriced", { count: row.unpriced_observations }) : undefined}>
                    {row.cost === null ? "—" : money(row.cost)}{row.unpriced_observations > 0 && row.cost !== null ? "+" : ""}
                  </span>
                  <span className="text-muted-fg w-9 shrink-0 text-end text-xs tabular-nums">{Math.round(share * 100)}%</span>
                </span>
                <span aria-hidden className="bg-muted h-1 overflow-hidden rounded-pill">
                  <span className="av-bar bg-primary block h-full" style={{ width: `${share * 100}%` }} />
                </span>
              </PlainButton>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
