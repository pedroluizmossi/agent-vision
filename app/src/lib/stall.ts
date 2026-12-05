import type { Task, TaskActivity } from "@/api";

/**
 * Minutos parada, se a tarefa roda há mais que `threshold` minutos sem evento; senão `null`. Esperando o usuário
 * aprovar uma ferramenta, ela não está parada: quem falta responder é ele.
 */
export function stalledFor(
  task: Pick<Task, "id" | "status" | "waiting">,
  activity: TaskActivity[] | undefined,
  threshold: number,
  now: number,
): number | null {
  if (threshold <= 0 || task.status !== "running" || task.waiting === "permission" || !activity) return null;
  const entry = activity.find((a) => a.id === task.id);
  if (!entry) return null;
  const minutes = Math.floor((now - Date.parse(entry.last_event_at)) / 60_000);
  return minutes >= threshold ? minutes : null;
}
