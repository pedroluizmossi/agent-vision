import type { Task } from "@/api";

/** Nome de uma tarefa: o que o usuário deu ou a primeira linha do pedido. */
export function taskName(task: Pick<Task, "prompt" | "title">): string {
  const title = task.title?.trim();
  if (title) return title;
  return task.prompt.trim().split("\n")[0] ?? "";
}
