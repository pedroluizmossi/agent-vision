import type { FileDiff, Task } from "@/api";

/** Tarefas que valem comparar com `task`: reenvios ligados a ela e as do mesmo prompt. */
export function compareCandidates(task: Task, tasks: Task[]): Task[] {
  const prompt = task.prompt.trim().toLowerCase();
  return tasks.filter(
    (other) =>
      other.id !== task.id &&
      !other.parent_id &&
      (other.retry_of === task.id || task.retry_of === other.id || other.prompt.trim().toLowerCase() === prompt),
  );
}

export type FileSide = "both" | "left" | "right";

/** Une as listas de arquivos alterados das duas tarefas, dizendo quem mexeu em cada um. */
export function mergeFiles(left: FileDiff[], right: FileDiff[]): { path: string; side: FileSide; left?: FileDiff; right?: FileDiff }[] {
  const map = new Map<string, { path: string; left?: FileDiff; right?: FileDiff }>();
  for (const f of left) map.set(f.path, { path: f.path, left: f });
  for (const f of right) map.set(f.path, { ...(map.get(f.path) ?? { path: f.path }), right: f });
  return [...map.values()]
    .map((entry) => ({ ...entry, side: (entry.left && entry.right ? "both" : entry.left ? "left" : "right") as FileSide }))
    .sort((a, b) => a.path.localeCompare(b.path));
}
