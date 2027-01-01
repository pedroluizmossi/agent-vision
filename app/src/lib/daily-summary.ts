import { panelsAsText } from "@/lib/agent-panel-text";
import type { TFunction } from "i18next";
import { taskCost, type CostDisplay } from "@/lib/cost";
import { AGENT_LABEL, api, succeeded, type Project, type Task } from "@/api";
import { WITH_CHATS } from "@/lib/chats";
import { money } from "@/lib/format";
import i18n from "@/lib/i18n";
import { csvDate } from "@/lib/task-table";
import { projectOf } from "@/lib/projects";
import { taskTitle } from "@/lib/task-actions";

export const SUMMARY_PERIODS = ["today", "yesterday", "week"] as const;
export type SummaryPeriod = (typeof SUMMARY_PERIODS)[number];

/** Início e fim (local) do período. */
export function periodRange(period: SummaryPeriod, now: Date): [Date, Date] {
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  if (period === "today") return [start, now];
  // Pelo calendário, não por 24 h: na troca do horário de verão o dia tem 23 ou 25 horas.
  if (period === "yesterday") return [new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1), start];
  return [new Date(now.getFullYear(), now.getMonth(), now.getDate() - 6), now];
}

/** O instante está no período: o fim entra só quando é "agora"; ontem termina antes da meia-noite de hoje. */
function within(at: number, [from, to]: [Date, Date], period: SummaryPeriod): boolean {
  return at >= from.getTime() && (period === "yesterday" ? at < to.getTime() : at <= to.getTime());
}

/** O teto de `GET /api/tasks` por página. */
const SUMMARY_PAGE = 1000;

/** Tudo do maior período (a semana), com ou sem os chats: as páginas das listas podem não chegar até o começo dele. */
export async function summaryTasks(chats: boolean, now = new Date()): Promise<Task[]> {
  const filter = { since: periodRange("week", now)[0].toISOString(), ...(chats ? WITH_CHATS : {}) };
  const all: Task[] = [];
  for (;;) {
    const page = await api.tasks(SUMMARY_PAGE, all.at(-1)?.id, filter);
    all.push(...page);
    if (page.length < SUMMARY_PAGE) return all;
  }
}

function groupByProject(tasks: Task[], projects: Project[], t: TFunction): [string, Task[]][] {
  const groups = new Map<Project | undefined, Task[]>();
  for (const task of tasks) {
    const project = projectOf(task.origin_dir ?? task.cwd, projects);
    const list = groups.get(project);
    if (list) list.push(task);
    else groups.set(project, [task]);
  }
  // Dois projetos podem ter o mesmo nome: a pasta diz qual é qual.
  const label = (project: Project | undefined) => {
    if (!project) return t("summary.outside");
    const repeated = [...groups.keys()].some((other) => other && other !== project && other.name === project.name);
    return repeated ? `${project.name} (${project.path})` : project.name;
  };
  return [...groups].map(([project, list]): [string, Task[]] => [label(project), list]).sort(([a], [b]) => a.localeCompare(b));
}

/** Diz quantos do total são chats: sem isso, uma conversa passaria por tarefa. */
export function withChats(totals: string, tasks: Task[], t: TFunction): string {
  const chats = tasks.filter((task) => task.chat).length;
  return chats > 0 ? `${totals} ${t("summary.chats", { count: chats })}` : totals;
}

/** Tarefas e chats do usuário criados no período, agrupados por projeto, num Markdown para colar em status/daily. */
export function dailySummary(
  tasks: Task[], projects: Project[], period: SummaryPeriod, now: Date, t: TFunction, mode: CostDisplay = "equivalent",
): string {
  const range = periodRange(period, now);
  const inRange = tasks.filter((task) => !task.parent_id && within(Date.parse(task.created_at), range, period));
  const lines = [`## ${t(`summary.heading.${period}`)}`, ""];
  if (inRange.length === 0) return [...lines, t("summary.none")].join("\n");
  const total = inRange.reduce((sum, task) => sum + (taskCost(task, mode) ?? 0), 0);
  const done = inRange.filter((task) => succeeded(task.status)).length;
  const failed = inRange.filter((task) => task.status === "failed").length;
  lines.push(withChats(t("summary.totals", { count: inRange.length, done, failed, cost: money(total) }), inRange, t), "");
  for (const [name, list] of groupByProject(inRange, projects, t)) {
    lines.push(`### ${name}`, "");
    for (const task of list) {
      const mark = succeeded(task.status) ? "x" : " ";
      const state = succeeded(task.status) ? "" : ` _(${t(`task.status.${task.status}`)})_`;
      const result = panelsAsText(task.summary?.trim() ?? "").split("\n", 1)[0];
      lines.push(`- [${mark}] ${taskTitle(task).split("\n", 1)[0]} — ${AGENT_LABEL[task.agent]}${state}${result ? `: ${result.length > 160 ? `${result.slice(0, 159).trimEnd()}…` : result}` : ""}`);
    }
    lines.push("");
  }
  return lines.join("\n").trimEnd();
}

/** Notas de versão: tarefas mescladas no período, por projeto, com o commit de cada uma. */
export function releaseNotes(tasks: Task[], projects: Project[], period: SummaryPeriod, now: Date, t: TFunction): string {
  const range = periodRange(period, now);
  const merged = tasks.filter((task) =>
    task.worktree?.state === "merged" && within(Date.parse(task.worktree.merged_at ?? task.finished_at ?? task.created_at), range, period));
  const lines = [`## ${t(`notes.heading.${period}`)}`, ""];
  if (merged.length === 0) return [...lines, t("notes.none")].join("\n");
  for (const [name, list] of groupByProject(merged, projects, t)) {
    lines.push(`### ${name}`, "");
    for (const task of list) {
      const commit = task.worktree?.commit ? ` (\`${task.worktree.commit.slice(0, 7)}\`)` : "";
      lines.push(`- ${taskTitle(task).split("\n", 1)[0]}${commit} — ${AGENT_LABEL[task.agent]}`);
    }
    lines.push("");
  }
  return lines.join("\n").trimEnd();
}

/** O arquivo leva o dia em que foi baixado: o de ontem não cobre o de hoje. */
export const summaryFileName = (kind: "summary" | "notes", today: Date) =>
  `agent-vision-${i18n.t(`summary.file.${kind}`)}-${csvDate(today).slice(0, 10)}.md`;
