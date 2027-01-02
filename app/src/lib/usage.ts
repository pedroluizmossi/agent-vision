import { projectOf } from "@/lib/projects";
import type { CSSProperties } from "react";
import { AGENT_LABEL, type Project, type UsageRow } from "@/api";
import { AGENT_BRAND, brandColor, providerBrand, type Brand } from "@/lib/brands";
import { projectColor } from "@/lib/project-color";
import { rowCost, type CostDisplay } from "@/lib/cost";

export const USAGE_PERIODS = [7, 30, 90] as const;
export const USAGE_GROUPS = ["project", "agent", "model"] as const;
/** `api` = equivalente em API dos planos por assinatura. */
export const USAGE_METRICS = ["cost", "tasks", "tokens", "hours", "api"] as const;
/** Origem das linhas: tarefas do av, sessões locais das CLIs ou as duas. */
export const USAGE_SOURCES = ["tasks", "sessions", "all"] as const;
export type UsagePeriod = (typeof USAGE_PERIODS)[number];
export type UsageGroup = (typeof USAGE_GROUPS)[number];
export type UsageMetric = (typeof USAGE_METRICS)[number];
export type UsageSource = (typeof USAGE_SOURCES)[number];

/** Dias buscados de uma vez: cobre o calendário do ano e o período anterior do maior período. */
export const USAGE_FETCH_DAYS = 365;

/** Grupos com cor própria no gráfico; o resto vira "outros". */
export const MAX_SERIES = 5;
export const OTHER = "\u0000other";
export const NO_PROJECT = "\u0000none";
/** Prefixo da chave do uso sem modelo informado (`isDefaultModel`); o resto da chave é o agent. */
const DEFAULT_MODEL = "\u0000default";

export function isDefaultModel(key: string): boolean {
  return key.startsWith(DEFAULT_MODEL);
}

/** Grupo que não é um item de verdade ("outros", sem projeto, modelo padrão): mostrado apagado. */
export function isSyntheticKey(key: string): boolean {
  return key.startsWith("\u0000");
}

/** Estilo que dá a cor de uma série a um elemento pintado com `bg-series`. */
export function seriesStyle(color: string): CSSProperties {
  return { "--series": color } as CSSProperties;
}

export interface UsageTotals {
  tasks: number;
  failed: number;
  cost: number;
  duration: number;
  tokensIn: number;
  tokensOut: number;
  /** Quanto os planos por assinatura custariam pela API (não entra em `cost`). */
  apiEquivalent: number;
  /** Parte de `cost` calculada pelo preço do modelo (a CLI não informou). */
  estimated: number;
  /** Tokens que ficaram fora do custo e do equivalente em API por falta de preço do modelo. */
  unpricedTokens: number;
}

export interface UsageGroupRow extends UsageTotals {
  key: string;
  label: string;
  /** 1 a 5 para os maiores grupos, 6 para os que caem em "outros". */
  series: number;
  /** Cor da série, uma cor CSS (ver `seriesColorer`). */
  color: string;
}

export interface UsageDay {
  day: string;
  total: number;
  /** Valor da métrica por série (índice 0 = série 1). Uma tarefa de duas séries conta nas duas, e a soma passa de `total`. */
  parts: number[];
}

export interface UsageSummary {
  totals: UsageTotals;
  groups: UsageGroupRow[];
  days: UsageDay[];
  /** Legenda: as séries que aparecem no gráfico, na ordem. */
  legend: { series: number; key: string; label: string; color: string }[];
}

/** Cor de "outros" e do que não tem dono (sem projeto, modelo de marca desconhecida). */
export const NEUTRAL_COLOR = "var(--ui-muted-foreground)";

/** Marca de quem gerou a linha: no agrupamento por modelo, a do modelo, se der para saber; senão, a do agent. */
function rowBrand(row: UsageRow, group: UsageGroup): Brand {
  if (group === "model" && row.model) {
    const brand = providerBrand(row.model);
    if (brand !== "other") return brand;
  }
  return row.agent ? AGENT_BRAND[row.agent] : providerBrand(row.provider);
}

/**
 * Cor de cada grupo pela identidade, não pela posição no ranking: trocar o período não troca a cor de ninguém. No
 * agent e no modelo, a cor da marca (a mesma dos chips), em tons diferentes para grupos da mesma marca; no
 * projeto, a cor do projeto (`lib/project-color.ts`), longe das cores de estado. Com `palette`, as cores que a pessoa escolheu.
 */
function seriesColorer(group: UsageGroup, brands: Map<string, Set<Brand>>, palette?: SeriesPalette) {
  if (palette) return paletteColorer(palette);
  const shown = new Map<Brand, number>();
  return (g: UsageGroupRow): string => {
    if (g.series > MAX_SERIES) return NEUTRAL_COLOR;
    if (group === "project") return g.key === NO_PROJECT ? NEUTRAL_COLOR : projectColor(g.label);
    const set = brands.get(g.key);
    const brand = set?.size === 1 ? [...set][0]! : "other";
    if (brand === "other") return NEUTRAL_COLOR;
    const n = shown.get(brand) ?? 0;
    shown.set(brand, n + 1);
    return brandColor(brand, n);
  };
}

/** As cores escolhidas para os gráficos e a ordem fixa dos grupos (`seriesOrder`). */
export interface SeriesPalette {
  colors: readonly string[];
  order: ReadonlyMap<string, number>;
}

/** A ordem em que cada grupo apareceu no histórico todo: a cor sai dela, e não do ranking do período. */
export function seriesOrder(rows: UsageRow[], projects: Project[], group: UsageGroup): Map<string, number> {
  const first = new Map<string, string>();
  for (const row of rows) {
    const [key] = groupKey(row, group, projects);
    const day = first.get(key);
    if (day === undefined || row.day < day) first.set(key, row.day);
  }
  const keys = [...first].sort(([a, x], [b, y]) => x.localeCompare(y) || a.localeCompare(b));
  return new Map(keys.map(([key], i) => [key, i]));
}

/** Cada grupo na cor da vez dele; se outro do gráfico já a usa, na próxima livre. */
function paletteColorer({ colors, order }: SeriesPalette) {
  return (g: UsageGroupRow, shown: readonly UsageGroupRow[]): string => {
    if (g.series > MAX_SERIES || g.key === NO_PROJECT) return NEUTRAL_COLOR;
    const place = (one: UsageGroupRow) => order.get(one.key) ?? order.size;
    const used = new Set<number>();
    for (const one of shown.filter(({ key }) => key !== NO_PROJECT).sort((a, b) => place(a) - place(b) || a.key.localeCompare(b.key))) {
      let slot = place(one) % colors.length;
      while (used.has(slot)) slot = (slot + 1) % colors.length;
      if (one.key === g.key) return colors[slot]!;
      used.add(slot);
    }
    return NEUTRAL_COLOR;
  };
}

/** Linha sem modelo e sem consumo (cancelada antes de a CLI responder): conta no total, mas não é uso de modelo nenhum. */
export function withoutModelUse(row: UsageRow): boolean {
  return !row.model && !row.cost_usd && !row.api_equivalent_usd && !row.tokens_in && !row.tokens_out && !row.duration_s;
}

export function groupKey(row: UsageRow, group: UsageGroup, projects: Project[]): [string, string] {
  if (group === "agent") return row.agent ? [row.agent, AGENT_LABEL[row.agent]] : [`provider:${row.provider ?? ""}`, row.provider ?? ""];
  // Uso sem modelo informado: um grupo por CLI, com o agent (ou o provedor) no rótulo.
  if (group === "model") {
    if (row.model) return [row.model, row.model];
    const owner = row.agent ? AGENT_LABEL[row.agent] : (row.provider ?? "");
    return [`${DEFAULT_MODEL}${row.agent ?? row.provider ?? ""}`, owner];
  }
  if (row.project) return row.project.id ? [row.project.id, row.project.label ?? row.project.id] : [NO_PROJECT, ""];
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

/** Custo mostrado de um total: com `equivalent`, gasto mais equivalente em API (ver `lib/cost.ts`). */
export function shownTotal(t: UsageTotals, mode: CostDisplay): number {
  return mode === "spent" ? t.cost : t.cost + t.apiEquivalent;
}

/** O custo mostrado de um total é aproximado: tem parte estimada ou equivalente em API. */
export function shownTotalApprox(t: UsageTotals, mode: CostDisplay): boolean {
  return t.estimated > 0 || (mode === "equivalent" && t.apiEquivalent > 0);
}

/** Valor de uma linha na métrica escolhida; o custo segue o custo mostrado. Para somar tarefas de várias linhas, use `usageCounter`. */
export function metricValue(row: UsageRow, metric: UsageMetric, mode: CostDisplay = "equivalent"): number {
  switch (metric) {
    case "cost": return rowCost(row, mode);
    case "tasks": return row.tasks;
    case "tokens": return (row.tokens_in ?? 0) + (row.tokens_out ?? 0);
    case "hours": return row.duration_s / 3600;
    case "api": return row.api_equivalent_usd ?? 0;
  }
}

/** Valor de um total na métrica escolhida. */
export function totalValue(t: UsageTotals, metric: UsageMetric, mode: CostDisplay = "equivalent"): number {
  switch (metric) {
    case "cost": return shownTotal(t, mode);
    case "tasks": return t.tasks;
    case "tokens": return t.tokensIn + t.tokensOut;
    case "hours": return t.duration / 3600;
    case "api": return t.apiEquivalent;
  }
}

export type UsageCounts = Pick<UsageRow, "tasks" | "failed" | "cancelled">;

/**
 * Conta as tarefas de um total sem repetir: a mesma aparece numa linha por dia, modelo, pasta e provedor. Crie um
 * contador por total; cada chamada devolve só o que a linha traz de novo. Sem os ids (daemon antigo), vale a linha toda.
 */
export function usageCounter(): (row: UsageRow) => UsageCounts {
  const seen = { counted: new Set<string>(), failed: new Set<string>(), cancelled: new Set<string>() };
  const fresh = (row: UsageRow, kind: keyof typeof seen, fallback: number) => {
    const ids = row.subjects?.[kind];
    if (!ids) return fallback;
    const before = seen[kind].size;
    for (const id of ids) seen[kind].add(id);
    return seen[kind].size - before;
  };
  return (row) => ({
    tasks: fresh(row, "counted", row.tasks),
    failed: fresh(row, "failed", row.failed),
    cancelled: fresh(row, "cancelled", row.cancelled),
  });
}

/** Soma a métrica por chave (um dia, uma série do dia), com cada tarefa uma vez em cada chave. */
function metricSums<K>(metric: UsageMetric, mode: CostDisplay) {
  const sums = new Map<K, number>();
  const counters = new Map<K, ReturnType<typeof usageCounter>>();
  const add = (key: K, row: UsageRow) => {
    let value: number;
    if (metric === "tasks") {
      let counter = counters.get(key);
      if (!counter) counters.set(key, (counter = usageCounter()));
      value = counter(row).tasks;
    } else value = metricValue(row, metric, mode);
    sums.set(key, (sums.get(key) ?? 0) + value);
  };
  return { add, get: (key: K) => sums.get(key) ?? 0 };
}

/** Linhas do período que termina hoje (`back = 0`) ou do período imediatamente anterior (`back = 1`). */
export function rowsInPeriod(rows: UsageRow[], period: number, today: Date, back = 0): UsageRow[] {
  const end = new Date(today.getFullYear(), today.getMonth(), today.getDate() - back * period);
  const days = new Set(periodDays(period, end));
  return rows.filter((row) => days.has(row.day));
}

/** Variação relativa entre dois valores; `null` sem base de comparação. */
export function change(current: number, previous: number): number | null {
  if (previous <= 0) return null;
  return (current - previous) / previous;
}

/** Soma da métrica por dia nos `period` dias até hoje (para o calendário). */
export function dailyTotals(
  rows: UsageRow[], metric: UsageMetric, period: number, today: Date, mode: CostDisplay = "equivalent",
): { day: string; total: number }[] {
  const sums = metricSums<string>(metric, mode);
  for (const row of rows) sums.add(row.day, row);
  return periodDays(period, today).map((day) => ({ day, total: sums.get(day) }));
}

/** Dias que ganham rótulo no eixo do gráfico: todos em 7 dias, as segundas em 30 e o dia 1 em 90. */
export function axisTicks(days: string[]): number[] {
  if (days.length <= 14) return days.map((_, i) => i);
  const weekly = days.length <= 45;
  return days.flatMap((day, i) => {
    const date = new Date(`${day}T00:00:00Z`);
    return (weekly ? date.getUTCDay() === 1 : date.getUTCDate() === 1) ? [i] : [];
  });
}

export function summarizeUsage(
  rows: UsageRow[],
  projects: Project[],
  group: UsageGroup,
  metric: UsageMetric,
  period: number,
  today: Date,
  mode: CostDisplay = "equivalent",
  palette?: SeriesPalette,
): UsageSummary {
  const value = (t: UsageTotals) => totalValue(t, metric, mode);
  const totals = emptyTotals();
  const countTotal = usageCounter();
  const byGroup = new Map<string, UsageGroupRow>();
  const counters = new Map<string, ReturnType<typeof usageCounter>>();
  const brands = new Map<string, Set<Brand>>();
  // Achar o projeto de uma pasta percorre todos eles: uma vez por linha basta.
  const keyOf = new Map<UsageRow, string>();
  for (const row of rows) {
    if (group === "model" && withoutModelUse(row)) {
      addRow(totals, row, countTotal(row));
      continue;
    }
    const [key, label] = groupKey(row, group, projects);
    keyOf.set(row, key);
    const entry = byGroup.get(key) ?? { key, label, ...emptyTotals(), series: 0, color: "" };
    const counter = counters.get(key) ?? usageCounter();
    counters.set(key, counter);
    addRow(entry, row, counter(row));
    byGroup.set(key, entry);
    addRow(totals, row, countTotal(row));
    if (group !== "project") brands.set(key, (brands.get(key) ?? new Set()).add(rowBrand(row, group)));
  }
  const groups = [...byGroup.values()].sort((a, b) => value(b) - value(a) || b.tasks - a.tasks || a.label.localeCompare(b.label));
  const colorOf = seriesColorer(group, brands, palette);
  for (const [i, g] of groups.entries()) {
    g.series = i < MAX_SERIES ? i + 1 : MAX_SERIES + 1;
    g.color = colorOf(g, groups.slice(0, MAX_SERIES));
  }
  const seriesOf = new Map(groups.map((g) => [g.key, g.series]));

  const dayTotals = metricSums<string>(metric, mode);
  const dayParts = metricSums<string>(metric, mode);
  for (const row of rows) {
    dayTotals.add(row.day, row);
    const key = keyOf.get(row);
    if (key !== undefined) dayParts.add(`${row.day}:${seriesOf.get(key)!}`, row);
  }
  const days = periodDays(period, today).map<UsageDay>((day) => ({
    day, total: dayTotals.get(day), parts: Array.from({ length: MAX_SERIES + 1 }, (_, i) => dayParts.get(`${day}:${i + 1}`)),
  }));

  const legend = groups.slice(0, MAX_SERIES).map((g) => ({ series: g.series, key: g.key, label: g.label, color: g.color }));
  if (groups.length > MAX_SERIES) legend.push({ series: MAX_SERIES + 1, key: OTHER, label: "", color: NEUTRAL_COLOR });
  return { totals, groups, days, legend };
}

export function emptyTotals(): UsageTotals {
  return { tasks: 0, failed: 0, cost: 0, duration: 0, tokensIn: 0, tokensOut: 0, apiEquivalent: 0, estimated: 0, unpricedTokens: 0 };
}

function addRow(t: UsageTotals, row: UsageRow, counts: UsageCounts) {
  t.tasks += counts.tasks;
  t.failed += counts.failed;
  t.cost += row.cost_usd;
  t.duration += row.duration_s;
  t.tokensIn += row.tokens_in ?? 0;
  t.tokensOut += row.tokens_out ?? 0;
  t.apiEquivalent += row.api_equivalent_usd ?? 0;
  t.estimated += row.estimated_usd ?? 0;
  t.unpricedTokens += row.unpriced_tokens ?? 0;
}

/** Modelos com tokens sem preço, dos que mais pesam aos que menos. */
export function unpricedModels(rows: UsageRow[]): string[] {
  const sum = new Map<string, number>();
  for (const row of rows) {
    if (row.unpriced_tokens > 0) sum.set(row.model ?? "", (sum.get(row.model ?? "") ?? 0) + row.unpriced_tokens);
  }
  return [...sum].sort((a, b) => b[1] - a[1]).map(([model]) => model);
}

/** Totais de um conjunto de linhas. */
export function sumUsage(rows: UsageRow[]): UsageTotals {
  const totals = emptyTotals();
  const counter = usageCounter();
  for (const row of rows) addRow(totals, row, counter(row));
  return totals;
}
