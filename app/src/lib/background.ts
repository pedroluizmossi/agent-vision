import type { BackgroundTask, Task, TaskEvent } from "@/api";

/** Um comando em segundo plano com a hora em que ele apareceu na lista. */
export interface RunningBackground extends BackgroundTask {
  since: string;
}

/**
 * Os comandos que a CLI deixou em segundo plano agora (ADR 0032): a lista do último `background_tasks`, cada um com
 * o momento do primeiro evento em que entrou. Só com a tarefa `running`: o segundo plano segura o turno, e a tarefa
 * assentada (também a que o daemon assentou depois de cair) não tem nada rodando.
 */
export function runningBackground(task: Pick<Task, "status">, events: readonly TaskEvent[] | undefined): RunningBackground[] {
  if (task.status !== "running" || !events) return [];
  let since = new Map<string, string>();
  let current: BackgroundTask[] = [];
  for (const event of events) {
    if (event.type !== "background_tasks") continue;
    const next = new Map<string, string>();
    for (const item of event.tasks) next.set(item.task_id, since.get(item.task_id) ?? event.ts);
    since = next;
    current = event.tasks;
  }
  return current.map((item) => ({ ...item, since: since.get(item.task_id)! }));
}

/** O que segura o turno: comandos, subagentes ou os dois. Sem a lista (a CLI ainda não a mandou), comandos. */
export function backgroundKind(items: readonly Pick<BackgroundTask, "kind">[]): "command" | "subagent" | "both" {
  const subagents = items.filter(isSubagent).length;
  return subagents === 0 ? "command" : subagents === items.length ? "subagent" : "both";
}

/** O que está em segundo plano é um subagente da CLI, e não um comando. */
export const isSubagent = (item: Pick<BackgroundTask, "kind">) => item.kind === "local_agent";
