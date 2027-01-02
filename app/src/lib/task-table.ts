import type { AgentKind, Project, Task, TaskStatus } from "@/api";
import { botIdOf } from "@/lib/bot-origin";
import { taskCost, type CostDisplay } from "@/lib/cost";
import i18n from "@/lib/i18n";
import { type Origin, originOf } from "@/lib/origin";
import { projectOf } from "@/lib/projects";
import { taskName } from "@/lib/task-name";
import { taskMatcher } from "@/lib/text-search";
import { toCsv, type CsvSeparator } from "@/lib/usage-csv";

export const SORT_KEYS = ["created", "cost", "duration", "status", "agent"] as const;
export type SortKey = (typeof SORT_KEYS)[number];
export type Sort = { key: SortKey; dir: "asc" | "desc" };

/** Segundos que a tarefa rodou; `null` se ainda não começou. */
export function runSeconds(task: Task, now: number): number | null {
  if (!task.started_at) return null;
  const end = task.finished_at ? Date.parse(task.finished_at) : now;
  return Math.max(0, (end - Date.parse(task.started_at)) / 1000);
}

/** Ordena uma cópia; valores ausentes vão para o fim nos dois sentidos. */
export function sortTasks(tasks: Task[], sort: Sort, now: number, mode: CostDisplay = "equivalent"): Task[] {
  const value = (t: Task): number | string | null => {
    switch (sort.key) {
      case "created": return Date.parse(t.created_at);
      case "cost": return taskCost(t, mode);
      case "duration": return runSeconds(t, now);
      // Na ordem da vida da tarefa, como nos filtros: pelo nome interno, a ordem parece sorteada.
      case "status": return TABLE_STATUSES.indexOf(t.status);
      case "agent": return t.agent;
    }
  };
  const sign = sort.dir === "asc" ? 1 : -1;
  return [...tasks].sort((a, b) => {
    const x = value(a);
    const y = value(b);
    if (x == null && y == null) return 0;
    if (x == null) return 1;
    if (y == null) return -1;
    return (x < y ? -1 : x > y ? 1 : 0) * sign;
  });
}

/** O custo e o tempo somados das linhas à vista; o que não tem conta zero. */
export function tableTotals(tasks: Task[], now: number, mode: CostDisplay): { cost: number; seconds: number } {
  return tasks.reduce((sum, task) => ({
    cost: sum.cost + (taskCost(task, mode) ?? 0), seconds: sum.seconds + (runSeconds(task, now) ?? 0),
  }), { cost: 0, seconds: 0 });
}

export const TABLE_PERIODS = ["all", "today", "yesterday", "week", "month"] as const;
export type TablePeriod = (typeof TABLE_PERIODS)[number];

/** Filtra pelo texto (nome, pedido, função, etiquetas, id) e pelo período de criação (dia local). */
export function filterTasks(tasks: Task[], text: string, period: TablePeriod, now: Date): Task[] {
  const matches = taskMatcher(text);
  // Meia-noite local de `days` dias atrás, pelo calendário (o horário de verão muda a duração do dia).
  const dayStart = (days: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() - days).getTime();
  const since = period === "today" ? dayStart(0) : period === "yesterday" ? dayStart(1) : period === "week" ? dayStart(6) : period === "month" ? dayStart(29) : -Infinity;
  const until = period === "yesterday" ? dayStart(0) : Infinity;
  return tasks.filter((t) => {
    const at = Date.parse(t.created_at);
    return at >= since && at < until && matches(t, taskName(t), t.role ?? "", ...(t.labels ?? []));
  });
}

/** Fora de todos os projetos cadastrados (mesmo valor que o daemon aceita em `?project=`). */
export const NO_PROJECT = "none";

export const TABLE_STATUSES: readonly TaskStatus[] = ["queued", "running", "waiting", "blocked", "review", "completed", "failed", "cancelled"];
export const TABLE_AGENTS: readonly AgentKind[] = ["claude_code", "codex", "omp", "agy"];

/** Recorte da tela Tarefas; listas vazias e campos ausentes não filtram. */
export interface TableFilters {
  status: TaskStatus[];
  agent: AgentKind[];
  model?: string;
  /** Id do projeto ou `NO_PROJECT`. */
  project?: string;
  label?: string;
  /** Aberta por um bot: o id dele, ou `ANY_BOT` para qualquer um (lido da `meta` `bot.id`). */
  bot?: string;
  /** Quem pediu a tarefa. */
  origin?: Origin;
  period: TablePeriod;
  text: string;
}

export const ANY_BOT = "any";

export const EMPTY_FILTERS: TableFilters = { status: [], agent: [], period: "all", text: "" };

export function hasFilters(f: TableFilters): boolean {
  return f.status.length > 0 || f.agent.length > 0 || !!f.model || !!f.project || !!f.label || !!f.bot || !!f.origin || f.period !== "all" || f.text.trim() !== "";
}

/** Aplica o recorte inteiro; texto e período seguem `filterTasks`. */
export function filterTable(tasks: Task[], f: TableFilters, projects: Project[], now: Date): Task[] {
  const status = new Set(f.status);
  const agent = new Set(f.agent);
  return filterTasks(tasks, f.text, f.period, now).filter((t) => {
    if (status.size > 0 && !status.has(t.status)) return false;
    if (agent.size > 0 && !agent.has(t.agent)) return false;
    // O modelo escolhido no envio ou, sem ele, o que a CLI usou (o mesmo critério do Uso).
    if (f.model && t.model !== f.model && t.model_used !== f.model) return false;
    if (f.label && !(t.labels ?? []).includes(f.label)) return false;
    if (f.origin && originOf(t.origin) !== f.origin) return false;
    if (f.bot) {
      const bot = botIdOf(t);
      if (f.bot === ANY_BOT ? !bot : bot !== f.bot) return false;
    }
    if (f.project) {
      const project = projectOf(t.origin_dir ?? t.cwd, projects);
      if (f.project === NO_PROJECT ? project : project?.id !== f.project) return false;
    }
    return true;
  });
}

/** Valores distintos nas tarefas carregadas, mais o escolhido (que pode não estar entre elas). */
function distinct(values: Iterable<string>, selected?: string): string[] {
  const set = new Set(values);
  if (selected) set.add(selected);
  return [...set].sort((a, b) => a.localeCompare(b));
}

export const modelOptions = (tasks: Task[], selected?: string) =>
  distinct(tasks.flatMap((t) => [t.model, t.model_used].filter((m): m is string => !!m)), selected);

export const labelOptions = (tasks: Task[], selected?: string) =>
  distinct(tasks.flatMap((t) => t.labels ?? []), selected);

/** Os bots que abriram as tarefas carregadas, com o nome gravado na mais nova; o escolhido entra mesmo sem tarefa. */
export function botOptions(tasks: Task[], selected?: string): { id: string; name: string }[] {
  const names = new Map<string, string>();
  for (const task of tasks) {
    const id = botIdOf(task);
    if (id && !names.has(id)) names.set(id, task.meta?.["bot.name"]?.trim() || id.slice(0, 8));
  }
  if (selected && selected !== ANY_BOT && !names.has(selected)) names.set(selected, selected.slice(0, 8));
  return [...names].map(([id, name]) => ({ id, name })).sort((a, b) => a.name.localeCompare(b.name));
}

/** Data local `AAAA-MM-DD HH:MM`, que as planilhas reconhecem nos dois idiomas. */
export function csvDate(value: string | Date): string {
  const d = new Date(value);
  if (!Number.isFinite(d.getTime())) return "";
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

export interface TableCsvOptions {
  separator: CsvSeparator;
  now: number;
  headers: { task: string; id: string; created: string; status: string; agent: string; duration: string; cost: string };
  title: (task: Task) => string;
  status: (status: TaskStatus) => string;
  agent: (agent: AgentKind) => string;
  /** O custo da coluna segue o custo mostrado; sem ele, gasto + equivalente em API. */
  costMode?: CostDisplay;
}

/** As linhas na ordem da tabela, com as colunas visíveis (tempo em segundos, custo em dólar sem símbolo). */
export function tableCsv(rows: Task[], o: TableCsvOptions): string {
  const h = o.headers;
  const lines = rows.map((t) => {
    const seconds = runSeconds(t, o.now);
    return [
      o.title(t), t.id, csvDate(t.created_at), o.status(t.status), o.agent(t.agent),
      seconds == null ? "" : Math.round(seconds), taskCost(t, o.costMode ?? "equivalent") ?? "",
    ];
  });
  return toCsv([[h.task, h.id, h.created, h.status, h.agent, h.duration, h.cost], ...lines], o.separator);
}

export const tableCsvName = (today: Date) => `agent-vision-${i18n.t("table.csv.file")}-${csvDate(today).slice(0, 10)}.csv`;
