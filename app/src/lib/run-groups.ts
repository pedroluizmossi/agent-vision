import { WORKFLOW_NAME_META, WORKFLOW_RUN_META } from "@/lib/workflows";
import type { NestedTask } from "@/lib/task-tree";

/** Uma linha da lista: uma tarefa ou, com `run`, as tarefas da mesma execução de workflow. */
export interface RunGroup {
  run?: string;
  name: string;
  tasks: NestedTask[];
}

/** A chave de aberto ou fechado do grupo, ao lado das das subtarefas. */
export const runGroupKey = (run: string) => `run:${run}`;

/** Junta as tarefas da mesma execução no lugar da mais nova. A fixada fica onde a pessoa a pôs, e a que está sozinha não vira grupo. */
export function groupRuns(nested: readonly NestedTask[]): RunGroup[] {
  const runOf = ({ task }: NestedTask) => (task.pinned ? undefined : task.meta?.[WORKFLOW_RUN_META]);
  const count = new Map<string, number>();
  for (const entry of nested) {
    const run = runOf(entry);
    if (run) count.set(run, (count.get(run) ?? 0) + 1);
  }
  const groups = new Map<string, RunGroup>();
  const out: RunGroup[] = [];
  for (const entry of nested) {
    const run = runOf(entry);
    if (!run || count.get(run) === 1) {
      out.push({ name: "", tasks: [entry] });
      continue;
    }
    const group = groups.get(run);
    if (group) group.tasks.push(entry);
    else {
      const created = { run, name: entry.task.meta?.[WORKFLOW_NAME_META] ?? run.slice(0, 8), tasks: [entry] };
      groups.set(run, created);
      out.push(created);
    }
  }
  return out;
}
