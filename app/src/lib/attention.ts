import type { RemoteTask, Task } from "@/api";
import { asksUser } from "./asked-question";
import { awaitsPlan } from "./assistant";
import { waitsPermission } from "./home-tasks";
import { taskName } from "./task-name";
import { remoteStep, taskOf } from "./remote-tasks";

/** O que o usuário responde ou destrava. */
export type AnswerKind = "permission" | "blocked" | "question";
export type AttentionKind = AnswerKind | "failed" | "review";

/** Por que a tarefa espera o usuário, ou `null` quando não espera. */
export function attentionKind(task: Task): AttentionKind | null {
  if (waitsPermission(task)) return "permission";
  if (task.status === "blocked") return "blocked";
  if (asksUser(task)) return "question";
  // Sem plano aprovado não há entrega: a orquestração direta espera a aprovação, que tem a linha dela.
  if (task.status === "review" && !awaitsPlan(task)) return "review";
  if (task.status === "failed") return "failed";
  return null;
}

/** Uma tarefa de outra máquina parada à espera de uma resposta ou de uma decisão do usuário, sem contar o que ela deixou pronto. */
export function remoteAsks(remote: RemoteTask): boolean {
  if (remote.delivery === "unsure" || remote.pending.some((p) => p.error)) return true;
  if (remote.pending.length || remote.detached || remote.withheld || remote.delivery !== "accepted") return false;
  const kind = attentionKind(taskOf(remote));
  return kind === "permission" || kind === "blocked" || kind === "question";
}

/**
 * Uma tarefa de outra máquina que espera o usuário. A de um passo de workflow só espera por uma resposta: a revisão é na tarefa daqui, e a
 * falha é da execução. A que já tem um pedido na fila espera a máquina, e a de uma máquina removida, ou de
 * um projeto que ela deixou de liberar, é só para ler, a não ser que falte decidir se ela chegou.
 */
export function remoteWaits(remote: RemoteTask): boolean {
  if (remoteAsks(remote)) return true;
  if (remoteStep(remote) || remote.pending.length || remote.detached || remote.withheld) return false;
  return remote.delivery === "rejected" || (remote.delivery === "accepted" && attentionKind(taskOf(remote)) !== null);
}

const ANSWER_ORDER: AnswerKind[] = ["permission", "blocked", "question"];
const when = (task: Task) => Date.parse(task.finished_at ?? task.created_at);
const newest = (a: Task, b: Task) => when(b) - when(a);

export interface AttentionSections {
  answer: { task: Task; kind: AnswerKind }[];
  failed: Task[];
  review: Task[];
}

/** O que trava um agent vem antes; em cada parte, o mais novo primeiro. */
export function attentionSections(tasks: readonly Task[]): AttentionSections {
  const sections: AttentionSections = { answer: [], failed: [], review: [] };
  for (const task of tasks) {
    const kind = attentionKind(task);
    if (kind === "failed") sections.failed.push(task);
    else if (kind === "review") sections.review.push(task);
    else if (kind) sections.answer.push({ task, kind });
  }
  sections.answer.sort((a, b) => ANSWER_ORDER.indexOf(a.kind) - ANSWER_ORDER.indexOf(b.kind) || newest(a.task, b.task));
  sections.failed.sort(newest);
  sections.review.sort(newest);
  return sections;
}

export interface ReviewBatch {
  key: string;
  /** O nome do lote; `null` numa tarefa sozinha. */
  title: string | null;
  /** `name` é o título sem o começo que o lote já diz. */
  rows: { task: Task; name: string }[];
}

/** "Melhoria no app: a câmera". Uma palavra só (`fix: ...`) é o tipo da mudança, e não o nome de um lote. */
const PREFIX = /^(\S+\s[^:]*?):\s+(\S.*)$/;

/**
 * Junta as revisões do mesmo lote: as do mesmo projeto com o mesmo começo de título ("Lote: parte") e, sem isso, as que a
 * mesma conversa delegou. O que não tem par fica sozinho. A ordem é a da tarefa mais nova de cada lote.
 */
export function reviewBatches(tasks: readonly Task[], projectOf: (task: Task) => string | undefined, names: ReadonlyMap<string, string>): ReviewBatch[] {
  const split = tasks.map((task) => {
    const match = PREFIX.exec(taskName(task));
    return {
      task,
      name: taskName(task),
      prefix: match && { key: `prefix:${projectOf(task) ?? ""}:${match[1]}`, title: match[1]!, rest: match[2]! },
      root: task.root_id && names.has(task.root_id) ? { key: `root:${task.root_id}`, title: names.get(task.root_id)! } : null,
    };
  });
  const count = (keys: (string | undefined)[]) => {
    const total = new Map<string, number>();
    for (const key of keys) if (key) total.set(key, (total.get(key) ?? 0) + 1);
    return total;
  };
  const prefixes = count(split.map((row) => row.prefix?.key));
  const byPrefix = (row: (typeof split)[number]) => row.prefix && prefixes.get(row.prefix.key)! > 1 ? row.prefix : null;
  const roots = count(split.map((row) => byPrefix(row) ? undefined : row.root?.key));
  const batches = new Map<string, ReviewBatch>();
  for (const row of split) {
    const prefix = byPrefix(row);
    const group = prefix ?? (row.root && roots.get(row.root.key)! > 1 ? row.root : null);
    const key = group?.key ?? row.task.id;
    const batch = batches.get(key) ?? { key, title: group?.title ?? null, rows: [] };
    batch.rows.push({ task: row.task, name: prefix?.rest ?? row.name });
    batches.set(key, batch);
  }
  return [...batches.values()];
}
