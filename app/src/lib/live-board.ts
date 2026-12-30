import { isSettled, type Task } from "@/api";
import { openQuestions } from "@/lib/asked-question";
import { attentionSections, type AttentionSections } from "@/lib/attention";

/** Uma equipe em andamento: quem começou e, embaixo, o que foi delegado, com a profundidade de cada um. */
export interface LiveTeam {
  root: Task;
  members: { task: Task; depth: number }[];
}

/** Uma pergunta de um turno que já acabou só fica no Ao vivo por este tempo; depois, segue na caixa do cabeçalho. */
const ANSWER_MS = 24 * 60 * 60_000;
/** Por quanto tempo o que terminou aparece. */
const FINISHED_MS = 60 * 60_000;

const settledAt = (task: Task) => (task.finished_at ? Date.parse(task.finished_at) : 0);

/** Trabalha ou vai trabalhar sem ajuda. O bloqueado espera o usuário, e aparece só no que precisa dele. */
const moving = (task: Task) => !isSettled(task.status) && task.status !== "blocked";

/** As equipes com alguém trabalhando ou na fila. Quem já terminou fica se terminou depois que a raiz começou. */
export function liveTeams(tasks: readonly Task[]): LiveTeam[] {
  const byId = new Map(tasks.map((task) => [task.id, task]));
  const children = new Map<string, Task[]>();
  const roots: Task[] = [];
  for (const task of tasks) {
    if (task.parent_id && byId.has(task.parent_id)) children.set(task.parent_id, [...(children.get(task.parent_id) ?? []), task]);
    else roots.push(task);
  }
  const byCreated = (a: Task, b: Task) => a.created_at.localeCompare(b.created_at);
  const under = (task: Task, depth: number): LiveTeam["members"] =>
    (children.get(task.id) ?? []).sort(byCreated).flatMap((child) => [{ task: child, depth }, ...under(child, depth + 1)]);
  return roots.flatMap((root) => {
    const all = under(root, 1);
    if (![root, ...all.map(({ task }) => task)].some(moving)) return [];
    const since = root.started_at ? Date.parse(root.started_at) : 0;
    return [{ root, members: all.filter(({ task }) => !isSettled(task.status) || settledAt(task) >= since) }];
  }).sort((a, b) => byCreated(a.root, b.root));
}

/** O que espera o usuário agora. A pergunta com que uma subtarefa terminou é de quem a delegou, e não dele. */
export function liveAnswers(tasks: readonly Task[], now: number): AttentionSections["answer"] {
  return attentionSections(tasks).answer.filter(({ task, kind }) =>
    !(kind === "question" && task.parent_id && openQuestions(task).length === 0)
    && (!isSettled(task.status) || now - settledAt(task) < ANSWER_MS));
}

/** As tarefas e conversas do usuário que acabaram há pouco e não esperam resposta, da mais nova à mais velha. */
export function justFinished(tasks: readonly Task[], now: number, busy: ReadonlySet<string>): Task[] {
  return tasks
    .filter((task) => !task.parent_id && isSettled(task.status) && !busy.has(task.id) && now - settledAt(task) < FINISHED_MS)
    .sort((a, b) => settledAt(b) - settledAt(a));
}
