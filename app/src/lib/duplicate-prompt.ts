import { isSettled, succeeded, type Task } from "@/api";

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

export const similarPrompts = (a: string, b: string) => similar(normalizePrompt(a), normalizePrompt(b));

/** Compara dois pedidos já normalizados. */
function similar(x: string, y: string): boolean {
  if (!x || !y) return false;
  if (x === y) return true;
  const [short, long] = x.length <= y.length ? [x, y] : [y, x];
  return short.length >= MIN_CONTAINED && long.includes(short);
}

const normalized = new WeakMap<Task, string>();

/** O pedido da tarefa normalizado, guardado: a comparação e as buscas rodam a cada tecla, e ele não muda. */
export function normalizedPrompt(task: Task): string {
  let text = normalized.get(task);
  if (text === undefined) normalized.set(task, (text = normalizePrompt(task.prompt)));
  return text;
}

// Tarefa do usuário (sem pai) no mesmo projeto, ativa ou concluída há menos de 24 h.
// Prefere a que roda, depois as outras ativas, depois a concluída mais recente.
export function findDuplicate(
  prompt: string,
  tasks: Task[],
  inProject: (cwd: string) => boolean,
  now: number,
): Task | null {
  const wanted = normalizePrompt(prompt);
  if (!wanted) return null;
  const rank = (task: Task) => (task.status === "running" ? 0 : !isSettled(task.status) ? 1 : 2);
  const when = (task: Task) => Date.parse(task.finished_at ?? task.created_at);
  const candidates = tasks.filter((task) => {
    if (task.parent_id) return false;
    if (succeeded(task.status)) {
      const at = when(task);
      if (!Number.isFinite(at) || now - at > RECENT_MS) return false;
    } else if (isSettled(task.status)) {
      return false;
    }
    // Isolada, ela roda numa worktree fora do projeto: vale a pasta de origem.
    return similar(wanted, normalizedPrompt(task)) && inProject(task.origin_dir ?? task.cwd);
  });
  candidates.sort((a, b) => rank(a) - rank(b) || when(b) - when(a));
  return candidates[0] ?? null;
}
