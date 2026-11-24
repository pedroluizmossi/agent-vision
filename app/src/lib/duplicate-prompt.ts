import type { Task } from "@/api";

/** Tamanho mínimo, já normalizado, para "um contém o outro" contar como parecido. */
export const MIN_CONTAINED = 30;
/** Por quanto tempo uma tarefa concluída ainda conta como repetição. */
export const RECENT_MS = 24 * 60 * 60 * 1000;

/** Sem acentos, em minúsculas e com os espaços colapsados. */
export function normalizePrompt(text: string): string {
  return text
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/\s+/g, " ")
    .trim();
}

export function similarPrompts(a: string, b: string): boolean {
  const x = normalizePrompt(a);
  const y = normalizePrompt(b);
  if (!x || !y) return false;
  if (x === y) return true;
  const [short, long] = x.length <= y.length ? [x, y] : [y, x];
  return short.length >= MIN_CONTAINED && long.includes(short);
}

// Tarefa do usuário (sem pai) no mesmo projeto, na fila, rodando ou concluída há menos de 24 h.
// Prefere a que roda, depois a da fila, depois a concluída mais recente.
export function findDuplicate(
  prompt: string,
  tasks: Task[],
  inProject: (cwd: string) => boolean,
  now: number,
): Task | null {
  if (!normalizePrompt(prompt)) return null;
  const rank = (task: Task) => (task.status === "running" ? 0 : task.status === "queued" ? 1 : 2);
  const when = (task: Task) => Date.parse(task.finished_at ?? task.created_at);
  const candidates = tasks.filter((task) => {
    if (task.parent_id) return false;
    if (task.status === "completed") {
      const at = when(task);
      if (!Number.isFinite(at) || now - at > RECENT_MS) return false;
    } else if (task.status !== "running" && task.status !== "queued") {
      return false;
    }
    return inProject(task.cwd) && similarPrompts(prompt, task.prompt);
  });
  candidates.sort((a, b) => rank(a) - rank(b) || when(b) - when(a));
  return candidates[0] ?? null;
}
