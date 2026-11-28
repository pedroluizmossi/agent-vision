import type { TFunction } from "i18next";
import { taskCost, type CostDisplay } from "@/lib/cost";
import { AGENT_LABEL, type Project, type Task } from "@/api";
import { money } from "@/lib/format";
import { projectOf } from "@/lib/usage";
import { taskTitle } from "@/lib/task-actions";

export const SUMMARY_PERIODS = ["today", "yesterday", "week"] as const;
export type SummaryPeriod = (typeof SUMMARY_PERIODS)[number];

/** Início e fim (local) do período. */
export function periodRange(period: SummaryPeriod, now: Date): [Date, Date] {
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  if (period === "today") return [start, now];
  if (period === "yesterday") return [new Date(start.getTime() - 86_400_000), start];
  return [new Date(start.getTime() - 6 * 86_400_000), now];
}

/** Tarefas do usuário criadas no período, agrupadas por projeto, num Markdown para colar em status/daily. */
export function dailySummary(
  tasks: Task[], projects: Project[], period: SummaryPeriod, now: Date, t: TFunction, mode: CostDisplay = "equivalent",
): string {
  const [from, to] = periodRange(period, now);
  const inRange = tasks.filter((task) => {
    const at = Date.parse(task.created_at);
    return !task.parent_id && at >= from.getTime() && at < to.getTime() + 1;
  });
  const lines = [`## ${t(`summary.heading.${period}`)}`, ""];
  if (inRange.length === 0) return [...lines, t("summary.none")].join("\n");
  const total = inRange.reduce((sum, task) => sum + (taskCost(task, mode) ?? 0), 0);
  const done = inRange.filter((task) => task.status === "completed").length;
  const failed = inRange.filter((task) => task.status === "failed").length;
  lines.push(t("summary.totals", { count: inRange.length, done, failed, cost: money(total) }), "");
  const groups = new Map<string, Task[]>();
  for (const task of inRange) {
    const name = projectOf(task.cwd, projects)?.name ?? t("summary.outside");
    groups.set(name, [...(groups.get(name) ?? []), task]);
  }
  for (const [name, list] of [...groups.entries()].sort(([a], [b]) => a.localeCompare(b))) {
    lines.push(`### ${name}`, "");
    for (const task of list) {
      const mark = task.status === "completed" ? "x" : " ";
      const state = task.status === "completed" ? "" : ` _(${t(`task.status.${task.status}`)})_`;
      const result = task.summary?.trim().split("\n", 1)[0].slice(0, 160);
      lines.push(`- [${mark}] ${taskTitle(task).split("\n", 1)[0]} — ${AGENT_LABEL[task.agent]}${state}${result ? `: ${result}` : ""}`);
    }
    lines.push("");
  }
  return lines.join("\n").trimEnd();
}

/** Notas de versão: tarefas mescladas no período, por projeto, com o commit de cada uma. */
export function releaseNotes(tasks: Task[], projects: Project[], period: SummaryPeriod, now: Date, t: TFunction): string {
  const [from, to] = periodRange(period, now);
  const merged = tasks.filter((task) => {
    if (task.worktree?.state !== "merged") return false;
    const at = Date.parse(task.finished_at ?? task.created_at);
    return at >= from.getTime() && at < to.getTime() + 1;
  });
  const lines = [`## ${t(`notes.heading.${period}`)}`, ""];
  if (merged.length === 0) return [...lines, t("notes.none")].join("\n");
  const groups = new Map<string, Task[]>();
  for (const task of merged) {
    const name = projectOf(task.cwd, projects)?.name ?? t("summary.outside");
    groups.set(name, [...(groups.get(name) ?? []), task]);
  }
  for (const [name, list] of [...groups.entries()].sort(([a], [b]) => a.localeCompare(b))) {
    lines.push(`### ${name}`, "");
    for (const task of list) {
      const commit = task.worktree?.commit ? ` (\`${task.worktree.commit.slice(0, 7)}\`)` : "";
      lines.push(`- ${taskTitle(task).split("\n", 1)[0]}${commit} — ${AGENT_LABEL[task.agent]}`);
    }
    lines.push("");
  }
  return lines.join("\n").trimEnd();
}
