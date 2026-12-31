import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { ArrowDownIcon, ArrowUpIcon } from "lucide-react";
import type { ModelBenchmark } from "@/api";
import type { TaskTableSearch } from "@/router-search";
import { BenchmarkCredit } from "@/components/BenchmarkCredit";
import { cheaperAlternative, matchModelBenchmark, useBenchmarkCredit, useBenchmarks } from "@/lib/benchmarks";
import { count, cost, money, percent, perMillion, score } from "@/lib/format";
import { useUserSettings } from "@/lib/settings-context";
import { NO_PROJECT as TABLE_NO_PROJECT } from "@/lib/task-table";
import {
  NO_PROJECT, OTHER, isDefaultModel, isSyntheticKey, seriesStyle, shownTotal, shownTotalApprox, totalValue,
  type UsageGroup, type UsageGroupRow, type UsageMetric, type UsagePeriod, type UsageTotals,
} from "@/lib/usage";
import { useCostDisplay } from "@/lib/cost";
import { compact, formatMetric, hoursText } from "@/lib/usage-format";
import { cx } from "@/lib/cx";
import { PlainButton } from "@/components/PlainButton";

type SortKey = "name" | "intelligence" | "tasks" | "failed" | "cost" | "avg" | "tokens" | "hours" | "api" | "share";

/** Recorte da tela de tarefas que mostra as tarefas de um grupo no período; `null` quando não há como filtrar. */
export function groupTaskSearch(group: UsageGroup, key: string, period: UsagePeriod): TaskTableSearch | null {
  if (key === OTHER) return null;
  const out: TaskTableSearch = period === 7 ? { period: "week" } : period === 30 ? { period: "month" } : {};
  if (group === "project") return { ...out, project: key === NO_PROJECT ? TABLE_NO_PROJECT : key };
  if (group === "agent") return { ...out, agent: key };
  return isDefaultModel(key) ? null : { ...out, model: key };
}

/** Tabela por grupo: contagem, falhas, custo, tokens, horas, equivalente em API e fatia da métrica. Ordenável. */
export function UsageTable({ groups, totals, group, metric, period, countLabel, showFailures, linkTasks, focus, onFocus, label }: {
  groups: UsageGroupRow[];
  totals: UsageTotals;
  group: UsageGroup;
  metric: UsageMetric;
  period: UsagePeriod;
  countLabel: string;
  /** Sessões não falham: sem a coluna de falhas. */
  showFailures: boolean;
  /** Liga cada grupo à tela de tarefas (só quando as linhas vêm de tarefas). */
  linkTasks: boolean;
  focus: number | null;
  onFocus: (series: number | null) => void;
  label: (key: string, text: string) => string;
}) {
  const { t } = useTranslation();
  const [picked, setSort] = useState<{ key: SortKey; desc: boolean }>({ key: "share", desc: true });
  const costMode = useCostDisplay();
  const showBenchmarks = useUserSettings().showModelBenchmarks;
  const benchmarks = useBenchmarks(group === "model" && showBenchmarks);
  const benchmarkList = group === "model" && showBenchmarks ? benchmarks.data?.cache?.models : undefined;
  const credit = useBenchmarkCredit(benchmarks.data?.cache?.provider);
  const benchmarkByKey = new Map<string, ModelBenchmark>();
  if (benchmarkList && benchmarkList.length > 0) {
    for (const g of groups) {
      if (isDefaultModel(g.key) || g.key === OTHER) continue;
      const found = matchModelBenchmark(benchmarkList, g.key, g.label);
      if (found) benchmarkByKey.set(g.key, found);
    }
  }
  const showBenchmark = [...benchmarkByKey.values()].some((b) => b.intelligence_index != null);
  const whole = totalValue(totals, metric, costMode);
  const showApi = totals.apiEquivalent > 0;
  const showTokens = totals.tokensIn + totals.tokensOut > 0;
  // A coluna escolhida pode sair da tabela (Sessões não têm falhas): sem ela, vale a ordem de início.
  const gone = { failed: !showFailures, intelligence: !showBenchmark, tokens: !showTokens, api: !showApi } as Partial<Record<SortKey, boolean>>;
  const sort = gone[picked.key] ? { key: "share" as const, desc: true } : picked;
  const value = (g: UsageGroupRow, key: SortKey): number | string => {
    switch (key) {
      case "name": return label(g.key, g.label).toLocaleLowerCase();
      case "intelligence": return benchmarkByKey.get(g.key)?.intelligence_index ?? -1;
      case "tasks": return g.tasks;
      case "failed": return g.failed;
      case "cost": return shownTotal(g, costMode);
      case "avg": return g.tasks ? shownTotal(g, costMode) / g.tasks : 0;
      case "tokens": return g.tokensIn + g.tokensOut;
      case "hours": return g.duration;
      case "api": return g.apiEquivalent;
      case "share": return totalValue(g, metric, costMode);
    }
  };
  const sorted = [...groups].sort((a, b) => {
    const [x, y] = [value(a, sort.key), value(b, sort.key)];
    const order = typeof x === "string" ? x.localeCompare(y as string) : x - (y as number);
    return sort.desc ? -order : order;
  });
  // O modelo que mais pesou no período e, entre os outros usados, um de índice parecido bem mais barato.
  const topGroup = showBenchmark
    ? groups.reduce<UsageGroupRow | undefined>((top, g) =>
      benchmarkByKey.has(g.key) && (!top || totalValue(g, metric, costMode) > totalValue(top, metric, costMode)) ? g : top, undefined)
    : undefined;
  const topBenchmark = topGroup && benchmarkByKey.get(topGroup.key);
  const alternative = topGroup && cheaperAlternative(
    topBenchmark,
    groups.filter((g) => g.key !== topGroup.key).map((g) => ({ item: g, benchmark: benchmarkByKey.get(g.key) })),
  );
  const header = (key: SortKey, text: string, align: "left" | "right" = "right") => {
    const active = sort.key === key;
    return (
      <th aria-sort={active ? (sort.desc ? "descending" : "ascending") : "none"} className={cx("py-2 font-medium", align === "right" && "text-right")}>
        <PlainButton onClick={() => setSort({ key, desc: active ? !sort.desc : key !== "name" })}
          className={cx("hover:text-fg inline-flex items-center gap-1", active && "text-fg")}>
          {text}
          {active && (sort.desc ? <ArrowDownIcon aria-hidden className="size-3" /> : <ArrowUpIcon aria-hidden className="size-3" />)}
        </PlainButton>
      </th>
    );
  };

  return (
    <div className="shrink-0 overflow-x-auto">
      <table className="w-full min-w-[40rem] text-sm">
        <caption className="sr-only">{t("usage.table", { group: t(`usage.group.${group}`) })}</caption>
        <thead className="text-muted-fg text-left text-xs">
          <tr className="border-line border-b">
            {header("name", t(`usage.group.${group}`), "left")}
            {showBenchmark && header("intelligence", t("usage.intelligenceIndex"))}
            {header("tasks", countLabel)}
            {showFailures && header("failed", t("usage.failed"))}
            {header("cost", t("usage.metric.cost"))}
            {header("avg", t("usage.avgCost"))}
            {showTokens && header("tokens", t("usage.metric.tokens"))}
            {header("hours", t("usage.metric.hours"))}
            {showApi && header("api", t("usage.metric.api"))}
            {header("share", t("usage.share"))}
          </tr>
        </thead>
        <tbody onMouseLeave={() => onFocus(null)}>
          {sorted.map((g) => {
            const name = label(g.key, g.label);
            const search = linkTasks ? groupTaskSearch(group, g.key, period) : null;
            const share = whole > 0 ? totalValue(g, metric, costMode) / whole : 0;
            const bench = benchmarkByKey.get(g.key);
            const benchTooltip = bench
              ? [
                bench.engineering_index != null ? t("usage.benchmarkEngineering", { score: score(bench.engineering_index) }) : null,
                bench.tokens_per_second != null ? t("usage.benchmarkSpeed", { speed: Math.round(bench.tokens_per_second) }) : null,
                bench.ttfa_seconds != null ? t("usage.benchmarkAnswer", { seconds: Math.round(bench.ttfa_seconds) }) : null,
                bench.price ? t("usage.benchmarkPrice", { input: perMillion(bench.price.input), output: perMillion(bench.price.output) }) : null,
                bench.index_cost_usd != null ? t("usage.benchmarkIndexCost", { cost: money(bench.index_cost_usd) }) : null,
              ].filter(Boolean).join(" · ")
              : undefined;
            return (
              <tr key={g.key} onMouseEnter={() => onFocus(g.series)}
                className={cx("border-line hover:bg-muted/40 border-b transition-[opacity,background-color]", focus != null && focus !== g.series && "opacity-50")}>
                <td className="max-w-64 py-2">
                  <span className="flex items-center gap-2">
                    <span aria-hidden style={seriesStyle(g.color)} className="bg-series size-2.5 shrink-0 rounded-pill" />
                    {search ? (
                      <Link to="/tasks" search={search} title={t("usage.openTasks", { name })}
                        className={cx("truncate hover:underline", isSyntheticKey(g.key) && "text-muted-fg")}>{name}</Link>
                    ) : (
                      <span className={cx("truncate", isSyntheticKey(g.key) && "text-muted-fg")}>{name}</span>
                    )}
                  </span>
                </td>
                {showBenchmark && (
                  <td className="text-muted-fg py-2 text-right tabular-nums" title={benchTooltip}>
                    {bench?.intelligence_index != null ? score(bench.intelligence_index) : "—"}
                  </td>
                )}
                <td className="py-2 text-right tabular-nums">{count(g.tasks)}</td>
                {showFailures && (
                  <td className={cx("py-2 text-right tabular-nums", g.failed > 0 && "text-failed")}>
                    {search && g.failed > 0 ? (
                      <Link to="/tasks" search={{ ...search, status: "failed" }} className="hover:underline"
                        title={t("usage.openFailed", { name })}>{count(g.failed)}</Link>
                    ) : count(g.failed)}
                  </td>
                )}
                <td className="py-2 text-right tabular-nums"
                  title={g.estimated > 0 ? t("usage.estimatedPart", { cost: money(g.estimated) }) : undefined}>
                  {`${shownTotalApprox(g, costMode) ? "~" : ""}${money(shownTotal(g, costMode))}`}
                </td>
                <td className="py-2 text-right tabular-nums">{g.tasks ? cost(shownTotal(g, costMode) / g.tasks) : "—"}</td>
                {showTokens && <td className="py-2 text-right tabular-nums">{g.tokensIn + g.tokensOut > 0 ? compact(g.tokensIn + g.tokensOut) : "—"}</td>}
                <td className="py-2 text-right tabular-nums">{hoursText(g.duration / 3600, t)}</td>
                {showApi && <td className="py-2 text-right tabular-nums">{g.apiEquivalent > 0 ? formatMetric(g.apiEquivalent, "api", t) : "—"}</td>}
                <td className="w-36 py-2 pl-4">
                  <span className="flex items-center gap-2">
                    <span aria-hidden className="bg-muted h-1.5 flex-1 overflow-hidden rounded-pill">
                      <span className="av-bar bg-series block h-full" style={{ ...seriesStyle(g.color), width: `${share * 100}%` }} />
                    </span>
                    <span className="text-muted-fg w-9 text-right text-xs tabular-nums">{Math.round(share * 100)}%</span>
                  </span>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {topGroup && topBenchmark?.intelligence_index != null && alternative?.benchmark.intelligence_index != null && (
        <p className="text-muted-fg mt-2 text-xs">
          {t("usage.benchmarkAlternative", {
            name: label(alternative.item.key, alternative.item.label),
            target: label(topGroup.key, topGroup.label),
            score: score(alternative.benchmark.intelligence_index),
            targetScore: score(topBenchmark.intelligence_index),
            percent: percent(alternative.saving * 100),
          })}
        </p>
      )}
      {showBenchmark && (
        <p className="text-muted-fg mt-2 text-right text-xs">
          {t("usage.benchmarksAttribution")}{" "}
          <BenchmarkCredit credit={credit} />
        </p>
      )}
    </div>
  );
}
