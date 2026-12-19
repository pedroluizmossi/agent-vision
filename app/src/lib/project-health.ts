import type { HealthGroup, ProjectHealth } from "@/api";

export const HEALTH_PERIODS = [7, 30, 90] as const;
export type HealthPeriod = (typeof HEALTH_PERIODS)[number];
export const DEFAULT_HEALTH_PERIOD: HealthPeriod = 30;

export const HEALTH_SORT_KEYS = ["group", "tasks", "success", "cost", "duration"] as const;
export type HealthSortKey = (typeof HEALTH_SORT_KEYS)[number];
export interface HealthSort {
  key: HealthSortKey;
  dir: "asc" | "desc";
}

export function validPeriod(value: unknown): HealthPeriod {
  return HEALTH_PERIODS.includes(value as HealthPeriod) ? (value as HealthPeriod) : DEFAULT_HEALTH_PERIOD;
}

/**
 * Variação relativa de `current` sobre `previous`. `null` quando não dá para comparar
 * (falta um dos lados ou o anterior é zero).
 */
export function change(current: number | null, previous: number | null): number | null {
  if (current == null || previous == null || previous === 0) return null;
  return (current - previous) / previous;
}

/** Ordena as linhas por coluna; vazios (`null`) sempre no fim. `label` dá o texto da coluna do grupo. */
export function sortGroups(groups: HealthGroup[], sort: HealthSort, label: (g: HealthGroup) => string): HealthGroup[] {
  const sign = sort.dir === "asc" ? 1 : -1;
  const value = (g: HealthGroup): number | string | null =>
    sort.key === "group" ? label(g)
    : sort.key === "tasks" ? g.tasks
    : sort.key === "success" ? g.success
    : sort.key === "cost" ? g.cost
    : g.median_duration;
  return [...groups].sort((a, b) => {
    const va = value(a);
    const vb = value(b);
    if (va == null || vb == null) return va == null && vb == null ? 0 : va == null ? 1 : -1;
    const diff = typeof va === "string" ? va.localeCompare(vb as string) : va - (vb as number);
    return diff * sign || label(a).localeCompare(label(b));
  });
}

/** A saúde do projeto em Markdown, para colar num status ou numa issue. */
export function healthMarkdown(
  summary: ProjectHealth,
  project: string,
  period: number,
  format: { money: (v: number) => string; percent: (v: number) => string; seconds: (v: number) => string; group: (g: Pick<HealthGroup, "agent" | "model">) => string },
  t: (key: string, values?: Record<string, unknown>) => string,
): string {
  const { current } = summary;
  const dash = "—";
  const lines = [
    `## ${t("projectHealth.mdTitle", { project, count: period })}`,
    "",
    `- ${t("projectHealth.tasks")}: ${current.tasks}`,
    `- ${t("projectHealth.success")}: ${current.success == null ? dash : format.percent(current.success)}`,
    `- ${t("projectHealth.cost")}: ${format.money(current.cost)}`,
    `- ${t("projectHealth.avgCost")}: ${current.avg_cost == null ? dash : format.money(current.avg_cost)}`,
    `- ${t("projectHealth.duration")}: ${current.median_duration == null ? dash : format.seconds(current.median_duration)}`,
  ];
  if (summary.groups.length > 0) {
    lines.push("", `| ${t("projectHealth.col.group")} | ${t("projectHealth.col.tasks")} | ${t("projectHealth.col.success")} | ${t("projectHealth.col.cost")} |`, "|---|---:|---:|---:|");
    for (const g of summary.groups) {
      lines.push(`| ${format.group(g)} | ${g.tasks} | ${g.success == null ? dash : format.percent(g.success)} | ${format.money(g.cost)} |`);
    }
  }
  if (summary.deliveries.length > 0) {
    const of = (part: number, whole: number) => (whole === 0 ? dash : `${part}/${whole}`);
    const cols = ["delivered", "accepted", "firstTry", "returned", "checks", "reviews", "cost"].map((key) => t(`projectHealth.deliveries.col.${key}`));
    lines.push("", `### ${t("projectHealth.deliveries.title")}`, "", `| ${t("projectHealth.col.group")} | ${cols.join(" | ")} |`, `|---|${cols.map(() => "---:").join("|")}|`);
    for (const g of summary.deliveries) {
      const cost = g.accepted_cost == null || g.accepted === 0 ? dash : format.money(g.accepted_cost / g.accepted);
      lines.push(`| ${format.group(g)} | ${g.delivered} | ${g.accepted} | ${of(g.first_try, g.accepted)} | ${g.returned} | ${of(g.checks_first, g.checks)} | ${of(g.reviews_approved, g.reviews)} | ${cost} |`);
    }
  }
  return lines.join("\n") + "\n";
}
