import { AGENT_LABEL, type Project, type UsageRow } from "@/api";

export const USAGE_PERIODS = [7, 30, 90] as const;
export const USAGE_GROUPS = ["project", "agent", "model"] as const;
export const USAGE_METRICS = ["cost", "tasks"] as const;
/** Origem das linhas: tarefas do av, sessões locais das CLIs ou as duas. */
export const USAGE_SOURCES = ["tasks", "sessions", "all"] as const;
export type UsagePeriod = (typeof USAGE_PERIODS)[number];
export type UsageGroup = (typeof USAGE_GROUPS)[number];
export type UsageMetric = (typeof USAGE_METRICS)[number];
export type UsageSource = (typeof USAGE_SOURCES)[number];

/** Quanto as linhas custariam pela API (planos por assinatura); 0 quando nenhuma informa. */
/** Grupos com cor própria no gráfico; o resto vira "outros". */
export const MAX_SERIES = 5;
export const OTHER = "\u0000other";
export const NO_PROJECT = "\u0000none";
export const DEFAULT_MODEL = "\u0000default";

export interface UsageTotals {
  tasks: number;
  failed: number;
  cost: number;
  duration: number;
  tokensIn: number;
  tokensOut: number;
  /** Quanto os planos por assinatura custariam pela API (não entra em `cost`). */
  apiEquivalent: number;
}

export interface UsageGroupRow extends UsageTotals {
  key: string;
  label: string;
  /** 1 a 5 para os maiores grupos, 6 para os que caem em "outros". */
  series: number;
}

export interface UsageDay {
  day: string;
  total: number;
  /** Valor da métrica por série (índice 0 = série 1). */
  parts: number[];
}

export interface UsageSummary {
  totals: UsageTotals;
  groups: UsageGroupRow[];
  days: UsageDay[];
  /** Legenda: as séries que aparecem no gráfico, na ordem. */
  legend: { series: number; key: string; label: string }[];
}

/** Projeto cuja pasta contém `cwd` (o mais específico), como o daemon faz nos filtros. */
export function projectOf(cwd: string, projects: Project[]): Project | null {
  let best: Project | null = null;
  for (const project of projects) {
    const root = project.path.replace(/\/+$/, "");
    if ((cwd === root || cwd.startsWith(`${root}/`)) && (!best || root.length > best.path.length)) best = project;
  }
  return best;
}

export function groupKey(row: UsageRow, group: UsageGroup, projects: Project[]): [string, string] {
  if (group === "agent") return [row.agent, AGENT_LABEL[row.agent]];
  if (group === "model") return row.model ? [row.model, row.model] : [DEFAULT_MODEL, ""];
  const project = projectOf(row.cwd, projects);
  return project ? [project.id, project.name] : [NO_PROJECT, ""];
}

/** Dias locais `AAAA-MM-DD` de `period` dias até `today`, inclusive. */
export function periodDays(period: number, today: Date): string[] {
  const out: string[] = [];
  for (let i = period - 1; i >= 0; i--) {
    const d = new Date(today.getFullYear(), today.getMonth(), today.getDate() - i);
    out.push(`${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`);
  }
  return out;
}

export function summarizeUsage(
  rows: UsageRow[],
  projects: Project[],
  group: UsageGroup,
  metric: UsageMetric,
  period: number,
  today: Date,
): UsageSummary {
  const value = (t: UsageTotals) => (metric === "cost" ? t.cost : t.tasks);
  const totals: UsageTotals = { tasks: 0, failed: 0, cost: 0, duration: 0, tokensIn: 0, tokensOut: 0, apiEquivalent: 0 };
  const byGroup = new Map<string, UsageGroupRow>();
  for (const row of rows) {
    const [key, label] = groupKey(row, group, projects);
    const entry = byGroup.get(key) ?? { key, label, tasks: 0, failed: 0, cost: 0, duration: 0, tokensIn: 0, tokensOut: 0, apiEquivalent: 0, series: 0 };
    entry.tasks += row.tasks;
    entry.failed += row.failed;
    entry.cost += row.cost_usd;
    entry.duration += row.duration_s;
    entry.tokensIn += row.tokens_in ?? 0;
    entry.tokensOut += row.tokens_out ?? 0;
    entry.apiEquivalent += row.api_equivalent_usd ?? 0;
    byGroup.set(key, entry);
    totals.tasks += row.tasks;
    totals.failed += row.failed;
    totals.cost += row.cost_usd;
    totals.duration += row.duration_s;
    totals.tokensIn += row.tokens_in ?? 0;
    totals.tokensOut += row.tokens_out ?? 0;
    totals.apiEquivalent += row.api_equivalent_usd ?? 0;
  }
  const groups = [...byGroup.values()].sort((a, b) => value(b) - value(a) || b.tasks - a.tasks || a.label.localeCompare(b.label));
  groups.forEach((g, i) => (g.series = i < MAX_SERIES ? i + 1 : MAX_SERIES + 1));
  const seriesOf = new Map(groups.map((g) => [g.key, g.series]));

  const days = periodDays(period, today).map<UsageDay>((day) => ({ day, total: 0, parts: Array(MAX_SERIES + 1).fill(0) }));
  const index = new Map(days.map((d, i) => [d.day, i]));
  for (const row of rows) {
    const i = index.get(row.day);
    if (i === undefined) continue;
    const amount = metric === "cost" ? row.cost_usd : row.tasks;
    const series = seriesOf.get(groupKey(row, group, projects)[0])!;
    days[i].parts[series - 1] += amount;
    days[i].total += amount;
  }

  const legend = groups.slice(0, MAX_SERIES).map((g) => ({ series: g.series, key: g.key, label: g.label }));
  if (groups.length > MAX_SERIES) legend.push({ series: MAX_SERIES + 1, key: OTHER, label: "" });
  return { totals, groups, days, legend };
}
