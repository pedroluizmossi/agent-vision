import type { Task } from "@/api";
import { splitContext } from "./context-data";
import { splitScreen } from "./screen-line";

/** Prompts recentes das tarefas do usuário, sem repetir, do mais novo ao mais antigo. */
export function recentPrompts(tasks: Task[], limit = 15): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const task of tasks) {
    if (task.parent_id) continue;
    const prompt = splitContext(splitScreen(task.prompt).text).text.trim();
    const key = prompt.replace(/\s+/g, " ").toLowerCase();
    if (!prompt || seen.has(key)) continue;
    seen.add(key);
    out.push(prompt);
    if (out.length >= limit) break;
  }
  return out;
}

/** Próximo prompt ao navegar com ↑ (`step` 1) e ↓ (`step` -1) a partir da posição `index` (-1 = rascunho). */
export function stepHistory(index: number, step: 1 | -1, size: number): number {
  return Math.max(-1, Math.min(size - 1, index + step));
}

const promptKey = (prompt: string) => prompt.trim().replace(/\s+/g, " ").toLowerCase();

/** Se o prompt já está nos favoritos (ignorando espaços e maiúsculas). */
export function isFavorite(favorites: string[], prompt: string): boolean {
  const key = promptKey(prompt);
  return key !== "" && favorites.some((f) => promptKey(f) === key);
}

/** Lista nova com o prompt acrescentado no topo ou tirado, conforme já estivesse lá. */
export function toggleFavorite(favorites: string[], prompt: string): string[] {
  const key = promptKey(prompt);
  if (!key) return favorites;
  return isFavorite(favorites, prompt) ? favorites.filter((f) => promptKey(f) !== key) : [prompt.trim(), ...favorites];
}
