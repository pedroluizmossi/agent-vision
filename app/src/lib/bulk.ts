import { isIdle, isSettled, type Task } from "@/api";
import { columnOf } from "@/lib/board";
import { keepsWork } from "@/lib/workflows";

/** Ações do modo de seleção do quadro, na ordem da barra. */
export const BULK_ACTIONS = ["cancel", "retry", "merge", "delete"] as const;
export type BulkAction = (typeof BULK_ACTIONS)[number];

const active = (task: Task) => !isSettled(task.status);

/** Se a ação faz sentido para a tarefa: as outras ficam de fora em vez de falhar no daemon. */
export function bulkApplies(action: BulkAction, task: Task): boolean {
  switch (action) {
    case "cancel":
      return active(task);
    case "merge":
      return columnOf(task) === "review";
    case "retry":
      return !active(task) && !keepsWork(task);
    case "delete":
      return isIdle(task.status);
  }
}

export const bulkTargets = (action: BulkAction, tasks: Task[]) => tasks.filter((task) => bulkApplies(action, task));

/**
 * Se a conversa parada pode seguir: com sessão, ou parada antes de a CLI abrir uma (falha ou cancelamento), quando a
 * mensagem abre uma sessão nova. A mesma regra do daemon (`send_locked`).
 */
export const canResume = (task: Pick<Task, "status" | "session_id">) =>
  task.session_id != null || task.status === "failed" || task.status === "cancelled";

/** Tarefas que aceitam uma nova mensagem: com a CLI fechada, que podem seguir e com a worktree (se houver) aberta. */
export const canMessage = (task: Task) =>
  !keepsWork(task) && isIdle(task.status) && canResume(task) && (!task.worktree || task.worktree.state === "active");

/**
 * Os ids entre `anchor` e `target` (inclusive) na ordem da coluna, para o Shift+clique.
 * Sem âncora na mesma coluna, só o próprio `target`.
 */
export function rangeIds(ids: readonly string[], anchor: string | null, target: string): string[] {
  const end = ids.indexOf(target);
  const start = anchor === null ? -1 : ids.indexOf(anchor);
  if (end < 0 || start < 0) return [target];
  return ids.slice(Math.min(start, end), Math.max(start, end) + 1);
}

/** A seleção sem os ids que já não estão no quadro. Devolve o mesmo Set se nada mudou. */
export function pruneSelection(selected: ReadonlySet<string>, present: ReadonlySet<string>): ReadonlySet<string> {
  for (const id of selected) {
    if (!present.has(id)) return new Set([...selected].filter((id) => present.has(id)));
  }
  return selected;
}

export interface BulkResult {
  done: Task[];
  failed: { task: Task; error: Error }[];
}

/** Roda `run` em todas as tarefas com pouca concorrência, sem parar na primeira falha. */
export async function runBulk(tasks: Task[], run: (task: Task) => Promise<unknown>, concurrency = 3): Promise<BulkResult> {
  const result: BulkResult = { done: [], failed: [] };
  const queue = [...tasks];
  const worker = async () => {
    for (let task = queue.shift(); task; task = queue.shift()) {
      try {
        await run(task);
        result.done.push(task);
      } catch (e) {
        result.failed.push({ task, error: e instanceof Error ? e : new Error(String(e)) });
      }
    }
  };
  await Promise.all(Array.from({ length: Math.max(1, Math.min(concurrency, tasks.length)) }, worker));
  return result;
}

/** As partes do aviso final, como chaves de tradução com contagem: "3 reenviadas, 1 falhou". */
export function bulkSummary(action: BulkAction, result: BulkResult): { key: string; count: number }[] {
  const parts: { key: string; count: number }[] = [];
  if (result.done.length > 0 || result.failed.length === 0) {
    parts.push({ key: `board.bulk.done.${action}`, count: result.done.length });
  }
  if (result.failed.length > 0) parts.push({ key: "board.bulk.failed", count: result.failed.length });
  return parts;
}
