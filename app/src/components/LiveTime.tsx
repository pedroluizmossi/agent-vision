import { isSettled, type Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { duration, elapsed, relative } from "@/lib/format";
import { treeMs } from "@/lib/task-tree";

/*
 * Tempos que andam sozinhos. Cada um tem o próprio relógio, para o passar do tempo redesenhar só o texto e
 * não a tela ou a lista em volta. O relógio de 1 s só roda enquanto algo está em andamento.
 */
const TICK = 1000;
const SLOW = 30_000;

/** Há quanto tempo foi `iso`. A menor unidade é o minuto, então o relógio é lento. */
export function Ago({ iso }: { iso: string }) {
  return <>{relative(iso, useNow(SLOW))}</>;
}

/** A duração da tarefa, correndo enquanto o trabalho não acabou. */
export function TaskDuration({ task }: { task: Task }) {
  return <>{duration(task, useNow(isSettled(task.status) ? SLOW : TICK))}</>;
}

/** O tempo da árvore, correndo enquanto alguma tarefa dela não acabou. */
export function TreeDuration({ tasks }: { tasks: readonly Task[] }) {
  const now = useNow(tasks.every((task) => isSettled(task.status)) ? SLOW : TICK);
  const ms = treeMs(tasks, now);
  return ms == null ? null : <>{elapsed(ms)}</>;
}
