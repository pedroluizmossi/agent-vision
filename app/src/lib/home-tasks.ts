import { isSettled, type PlannedWorkItem, type TaskSummary } from "@/api";
import { asksUser, openQuestions } from "./asked-question";
import { itemTitle, taskName } from "./task-name";
import { plainText } from "./work-item-list";

export type DismissedAttention = Record<string, string>;

export const attentionTaskKey = (id: string) => `task:${id}`;
export const attentionWorkKey = (id: string) => `work:${id}`;

/** Carimbo do motivo de atenção: se o estado mudar (novo turno, nova pergunta, erro), o item volta a aparecer. */
export const attentionTaskStamp = (task: TaskSummary) =>
  `${task.status}|${task.waiting ?? ""}|${task.asking ? 1 : 0}|${task.started_at ?? ""}|${task.finished_at ?? ""}`
  + openQuestions(task).map((q) => `|#${q.number}`).join("");

export const attentionWorkStamp = (item: PlannedWorkItem) =>
  `${item.status}|${item.revision}|${item.note ?? ""}`;

/** O agent parado no meio do turno, esperando a resposta: esse item não se dispensa. */
export const waitsPermission = (task: Pick<TaskSummary, "status" | "waiting">) =>
  task.status === "running" && task.waiting === "permission";

/** A tarefa saiu da lista porque o usuário a dispensou. Uma dispensa antiga não esconde quem espera permissão. */
export const isTaskDismissed = (dismissed: DismissedAttention, task: TaskSummary) =>
  !waitsPermission(task) && isAttentionDismissed(dismissed, attentionTaskKey(task.id), attentionTaskStamp(task));

export const isAttentionDismissed = (dismissed: DismissedAttention, key: string, stamp: string) =>
  dismissed[key] === stamp;

const finishedAt = (task: TaskSummary) => Date.parse(task.finished_at ?? task.created_at);
const newest = (a: TaskSummary, b: TaskSummary) => finishedAt(b) - finishedAt(a);

export function homeTitle(task: TaskSummary) {
  const title = task.title?.trim() || itemTitle(task) || task.role;
  if (title) return title;
  const name = taskName(task);
  const text = plainText(name) || name;
  if (text.length <= 72) return text;
  const first = text.match(/^.{15,71}?[.!?](?=\s)/u)?.[0];
  return first ?? text.slice(0, 71).replace(/\s+\S*$/, "").trimEnd() + "…";
}

export function homeTasks(tasks: TaskSummary[]) {
  const retried = new Set(tasks.map((task) => task.retry_of));
  const attention: TaskSummary[] = [];
  const active: TaskSummary[] = [];
  const recent: TaskSummary[] = [];
  for (const task of tasks) {
    if (task.status === "failed" && retried.has(task.id)) continue;
    if (task.status === "failed" || task.status === "review" || task.status === "blocked"
      || asksUser(task) || waitsPermission(task)) {
      attention.push(task);
    } else if (!isSettled(task.status)) active.push(task);
    else if (task.status === "completed") recent.push(task);
  }
  const priority = (task: TaskSummary) => task.waiting === "permission" ? 0 : task.status === "failed" ? 1 : asksUser(task) || task.status === "blocked" ? 2 : 3;
  attention.sort((a, b) => priority(a) - priority(b) || newest(a, b));
  active.sort((a, b) => Number(b.status === "running") - Number(a.status === "running"));
  return { attention, active, recent: recent.sort(newest) };
}
