import type { Task, WorktreeCheck } from "@/api";

/** Por que uma tarefa em revisão não entra direto no merge. */
export type MergeBlock = "conflicts" | "local" | "unreadable" | "detached" | "empty";

/** `null`: dá para mesclar, ou a conferência ainda não chegou (o daemon confere de novo ao mesclar). */
export function mergeBlock(item: WorktreeCheck | undefined): MergeBlock | null {
  if (!item) return null;
  if (!item.check) return "unreadable";
  if (item.check.conflicts.length > 0) return "conflicts";
  if (item.check.local_changes.length > 0) return "local";
  if (item.check.files === 0) return "empty";
  if (item.check.target_branch === null) return "detached";
  return null;
}

/** Só o conflito e a mudança local pedem atenção antes; o resto segue na lista normal, sem o botão de mesclar. */
export const needsFix = (block: MergeBlock | null) => block === "conflicts" || block === "local" || block === "unreadable";

/** Arquivos que mais de uma worktree aberta do mesmo repositório mudou, por caminho, com as tarefas. */
export interface Dispute {
  repo: string;
  path: string;
  tasks: string[];
}

export function disputes(checks: readonly WorktreeCheck[]): Dispute[] {
  const byFile = new Map<string, Dispute>();
  for (const { task_id, repo, check } of checks) {
    for (const path of new Set(check?.paths)) {
      const key = `${repo}\n${path}`;
      const entry = byFile.get(key) ?? { repo, path, tasks: [] };
      entry.tasks.push(task_id);
      byFile.set(key, entry);
    }
  }
  return [...byFile.values()]
    .filter((entry) => entry.tasks.length > 1)
    .sort((a, b) => b.tasks.length - a.tasks.length || a.path.localeCompare(b.path));
}

/** Divide as tarefas em revisão entre as prontas e as que precisam de conserto, na ordem do daemon. */
export function splitReview(tasks: readonly Task[], checks: ReadonlyMap<string, WorktreeCheck>) {
  const ready: Task[] = [];
  const fix: Task[] = [];
  for (const task of tasks) (needsFix(mergeBlock(checks.get(task.id))) ? fix : ready).push(task);
  return { ready, fix };
}
