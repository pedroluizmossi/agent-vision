import type { AgentKind, Project, Task, UsageRow } from "@/api";
import { rowCost, taskCost, type CostDisplay } from "@/lib/cost";
import { isSettled, succeeded } from "@/api";
import { periodDays, projectOf } from "@/lib/usage";

export const HEALTH_PERIODS = [7, 30, 90] as const;
export type HealthPeriod = (typeof HEALTH_PERIODS)[number];
export const DEFAULT_HEALTH_PERIOD: HealthPeriod = 30;
export const RECENT_FAILURES = 5;

export const HEALTH_SORT_KEYS = ["group", "tasks", "success", "cost", "duration"] as const;
export type HealthSortKey = (typeof HEALTH_SORT_KEYS)[number];
export interface HealthSort {
  key: HealthSortKey;
  dir: "asc" | "desc";
}

export function validPeriod(value: unknown): HealthPeriod {
  return HEALTH_PERIODS.includes(value as HealthPeriod) ? (value as HealthPeriod) : DEFAULT_HEALTH_PERIOD;
}

/** Números de um período. `null` quando não há base para calcular (sem tarefas terminadas, por exemplo). */
export interface HealthNumbers {
  tasks: number;
  /** Concluídas ÷ terminadas (0 a 1). */
  success: number | null;
  cost: number;
  /** Custo das concluídas ÷ quantidade de concluídas. */
  avgCost: number | null;
  /** Duração mediana em segundos das tarefas terminadas. */
  medianDuration: number | null;
}

export interface HealthGroup {
  key: string;
  agent: AgentKind;
  model: string | null;
  tasks: number;
  success: number | null;
  cost: number;
  medianDuration: number | null;
}

export interface HealthSummary {
  current: HealthNumbers;
  previous: HealthNumbers;
  groups: HealthGroup[];
  /** Custo por dia do período atual, do mais antigo para hoje. */
  days: { day: string; cost: number }[];
  failures: Task[];
}

/** Dia local `AAAA-MM-DD` de um instante. */
export function localDay(iso: string): string | null {
  const t = Date.parse(iso);
  if (!Number.isFinite(t)) return null;
  const d = new Date(t);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

export function median(values: number[]): number | null {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const mid = sorted.length >> 1;
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
}

/** Segundos entre o início e o fim; `null` se a tarefa não chegou a rodar ou não terminou. */
export function taskSeconds(task: Task): number | null {
  if (!task.started_at || !task.finished_at) return null;
  const s = (Date.parse(task.finished_at) - Date.parse(task.started_at)) / 1000;
  return Number.isFinite(s) ? Math.max(0, s) : null;
}

/**
 * Variação relativa de `current` sobre `previous`. `null` quando não dá para comparar
 * (falta um dos lados ou o anterior é zero).
 */
export function change(current: number | null, previous: number | null): number | null {
  if (current == null || previous == null || previous === 0) return null;
  return (current - previous) / previous;
}

const groupKey = (agent: AgentKind, model: string | null) => `${agent}\u0000${model ?? ""}`;

interface TaskTotals {
  completed: number;
  terminal: number;
  completedCost: number;
  durations: number[];
}

const emptyTotals = (): TaskTotals => ({ completed: 0, terminal: 0, completedCost: 0, durations: [] });

function addTask(totals: TaskTotals, task: Task, mode: CostDisplay) {
  if (!isSettled(task.status)) return;
  totals.terminal += 1;
  if (succeeded(task.status)) {
    totals.completed += 1;
    totals.completedCost += taskCost(task, mode) ?? 0;
  }
  const s = taskSeconds(task);
  if (s != null) totals.durations.push(s);
}

/**
 * Saúde do projeto em `period` dias até `today` e no período anterior de mesmo tamanho.
 * Tarefas e custo vêm do uso agregado pelo daemon (completo); sucesso, duração e falhas vêm
 * das tarefas que o app carregou, que podem não cobrir o período inteiro.
 */
export function summarizeHealth(
  rows: UsageRow[],
  tasks: Task[],
  projects: Project[],
  projectId: string,
  period: number,
  today: Date,
  mode: CostDisplay = "equivalent",
): HealthSummary {
  const all = periodDays(period * 2, today);
  const previousDays = new Set(all.slice(0, period));
  const currentDays = all.slice(period);
  const currentSet = new Set(currentDays);
  const inProject = (cwd: string) => projectOf(cwd, projects)?.id === projectId;

  const usage = { current: { tasks: 0, cost: 0 }, previous: { tasks: 0, cost: 0 } };
  const costByDay = new Map(currentDays.map((d) => [d, 0]));
  const groups = new Map<string, { agent: AgentKind; model: string | null; tasks: number; cost: number; totals: TaskTotals }>();
  const group = (agent: AgentKind, model: string | null) => {
    const key = groupKey(agent, model);
    let entry = groups.get(key);
    if (!entry) groups.set(key, (entry = { agent, model, tasks: 0, cost: 0, totals: emptyTotals() }));
    return entry;
  };

  for (const row of rows) {
    if (!inProject(row.cwd)) continue;
    if (currentSet.has(row.day)) {
      usage.current.tasks += row.tasks;
      usage.current.cost += rowCost(row, mode);
      costByDay.set(row.day, (costByDay.get(row.day) ?? 0) + rowCost(row, mode));
      if (row.agent) {
        const entry = group(row.agent, row.model ?? null);
        entry.tasks += row.tasks;
        entry.cost += rowCost(row, mode);
      }
    } else if (previousDays.has(row.day)) {
      usage.previous.tasks += row.tasks;
      usage.previous.cost += rowCost(row, mode);
    }
  }

  const current = emptyTotals();
  const previous = emptyTotals();
  const failures: Task[] = [];
  for (const task of tasks) {
    if (!inProject(task.cwd)) continue;
    const day = localDay(task.created_at);
    if (day && currentSet.has(day)) {
      addTask(current, task, mode);
      addTask(group(task.agent, task.model || null).totals, task, mode);
      if (task.status === "failed") failures.push(task);
    } else if (day && previousDays.has(day)) {
      addTask(previous, task, mode);
    }
  }

  const numbers = (u: { tasks: number; cost: number }, t: TaskTotals): HealthNumbers => ({
    tasks: u.tasks,
    success: t.terminal ? t.completed / t.terminal : null,
    cost: u.cost,
    avgCost: t.completed ? t.completedCost / t.completed : null,
    medianDuration: median(t.durations),
  });

  const when = (task: Task) => task.finished_at ?? task.created_at;
  failures.sort((a, b) => when(b).localeCompare(when(a)));

  return {
    current: numbers(usage.current, current),
    previous: numbers(usage.previous, previous),
    groups: [...groups.entries()].map(([key, g]) => ({
      key,
      agent: g.agent,
      model: g.model,
      // Tarefas que o uso ainda não contou (carregadas depois) entram pelo menos uma vez.
      tasks: Math.max(g.tasks, g.totals.terminal),
      success: g.totals.terminal ? g.totals.completed / g.totals.terminal : null,
      cost: g.cost,
      medianDuration: median(g.totals.durations),
    })),
    days: currentDays.map((day) => ({ day, cost: costByDay.get(day) ?? 0 })),
    failures: failures.slice(0, RECENT_FAILURES),
  };
}

/** Ordena as linhas por coluna; vazios (`null`) sempre no fim. `label` dá o texto da coluna do grupo. */
export function sortGroups(groups: HealthGroup[], sort: HealthSort, label: (g: HealthGroup) => string): HealthGroup[] {
  const sign = sort.dir === "asc" ? 1 : -1;
  const value = (g: HealthGroup): number | string | null =>
    sort.key === "group" ? label(g)
    : sort.key === "tasks" ? g.tasks
    : sort.key === "success" ? g.success
    : sort.key === "cost" ? g.cost
    : g.medianDuration;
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
  summary: HealthSummary,
  project: string,
  period: number,
  format: { money: (v: number) => string; percent: (v: number) => string; seconds: (v: number) => string; group: (g: HealthGroup) => string },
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
    `- ${t("projectHealth.avgCost")}: ${current.avgCost == null ? dash : format.money(current.avgCost)}`,
    `- ${t("projectHealth.duration")}: ${current.medianDuration == null ? dash : format.seconds(current.medianDuration)}`,
  ];
  if (summary.groups.length > 0) {
    lines.push("", `| ${t("projectHealth.col.group")} | ${t("projectHealth.col.tasks")} | ${t("projectHealth.col.success")} | ${t("projectHealth.col.cost")} |`, "|---|---:|---:|---:|");
    for (const g of summary.groups) {
      lines.push(`| ${format.group(g)} | ${g.tasks} | ${g.success == null ? dash : format.percent(g.success)} | ${format.money(g.cost)} |`);
    }
  }
  return lines.join("\n") + "\n";
}
