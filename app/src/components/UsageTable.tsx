import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { ArrowDownIcon, ArrowUpIcon } from "lucide-react";
import type { TaskTableSearch } from "@/router-search";
import { count, cost, money } from "@/lib/format";
import { NO_PROJECT as TABLE_NO_PROJECT } from "@/lib/task-table";
import {
  DEFAULT_MODEL, NO_PROJECT, OTHER, shownTotal, shownTotalApprox, totalValue,
  type UsageGroup, type UsageGroupRow, type UsageMetric, type UsagePeriod, type UsageTotals,
} from "@/lib/usage";
import { useCostDisplay } from "@/lib/cost";
import { compact, formatMetric, hoursText } from "@/lib/usage-format";
import { cx } from "@/lib/cx";

type SortKey = "name" | "tasks" | "failed" | "cost" | "avg" | "tokens" | "hours" | "api" | "share";

/** Recorte da tela de tarefas que mostra as tarefas de um grupo no período; `null` quando não há como filtrar. */
export function groupTaskSearch(group: UsageGroup, key: string, period: UsagePeriod): TaskTableSearch | null {
  if (key === OTHER) return null;
  const out: TaskTableSearch = period === 7 ? { period: "week" } : period === 30 ? { period: "month" } : {};
  if (group === "project") return { ...out, project: key === NO_PROJECT ? TABLE_NO_PROJECT : key };
  if (group === "agent") return { ...out, agent: key };
  return key === DEFAULT_MODEL ? null : { ...out, model: key };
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
  const [sort, setSort] = useState<{ key: SortKey; desc: boolean }>({ key: "share", desc: true });
  const costMode = useCostDisplay();
  const whole = totalValue(totals, metric, costMode);
  const showApi = totals.apiEquivalent > 0;
  const showTokens = totals.tokensIn + totals.tokensOut > 0;
  const value = (g: UsageGroupRow, key: SortKey): number | string => {
    switch (key) {
      case "name": return label(g.key, g.label).toLocaleLowerCase();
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
  const header = (key: SortKey, text: string, align: "left" | "right" = "right") => {
    const active = sort.key === key;
    return (
      <th aria-sort={active ? (sort.desc ? "descending" : "ascending") : "none"} className={cx("py-2 font-medium", align === "right" && "text-right")}>
        <button type="button" onClick={() => setSort({ key, desc: active ? !sort.desc : key !== "name" })}
          className={cx("hover:text-fg inline-flex items-center gap-1", active && "text-fg")}>
          {text}
          {active && (sort.desc ? <ArrowDownIcon aria-hidden className="size-3" /> : <ArrowUpIcon aria-hidden className="size-3" />)}
        </button>
      </th>
    );
  };

  return (
    <div className="overflow-x-auto">
      <table className="w-full min-w-[40rem] text-sm">
        <caption className="sr-only">{t("usage.table", { group: t(`usage.group.${group}`) })}</caption>
        <thead className="text-muted-fg text-left text-xs">
          <tr className="border-line border-b">
            {header("name", t(`usage.group.${group}`), "left")}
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
            return (
              <tr key={g.key} onMouseEnter={() => onFocus(g.series)}
                className={cx("border-line hover:bg-muted/40 border-b transition-[opacity,background-color]", focus != null && focus !== g.series && "opacity-50")}>
                <td className="max-w-64 py-2">
                  <span className="flex items-center gap-2">
                    <span aria-hidden data-series={g.series} className="bg-series size-2.5 shrink-0 rounded-pill" />
                    {search ? (
                      <Link to="/tasks" search={search} title={t("usage.openTasks", { name })}
                        className={cx("truncate hover:underline", g.key.startsWith("\u0000") && "text-muted-fg")}>{name}</Link>
                    ) : (
                      <span className={cx("truncate", g.key.startsWith("\u0000") && "text-muted-fg")}>{name}</span>
                    )}
                  </span>
                </td>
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
                      <span data-series={g.series} className="av-bar bg-series block h-full" style={{ width: `${share * 100}%` }} />
                    </span>
                    <span className="text-muted-fg w-9 text-right text-xs tabular-nums">{Math.round(share * 100)}%</span>
                  </span>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
