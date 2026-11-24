import type { Task } from "@/api";

/** Prompts recentes das tarefas do usuário, sem repetir, do mais novo ao mais antigo. */
export function recentPrompts(tasks: Task[], limit = 15): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const task of tasks) {
    if (task.parent_id) continue;
    const prompt = task.prompt.trim();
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
