import type { CacheTtl, ClaudeAccount, Task } from "@/api";

/** Quanto o cache de prompt do Claude Code dura sem uso, por prazo (ADR 0028). */
export const CACHE_TTL_MS: Record<CacheTtl, number> = { "5m": 5 * 60_000, "1h": 60 * 60_000 };

/**
 * O prazo do cache que vale para a tarefa: o da conta dela ou, sem conta, o da principal. Sem a lista das contas
 * (ainda carregando, daemon antigo), `null`.
 */
export function taskCacheTtl(task: Pick<Task, "account">, accounts: ReadonlyArray<ClaudeAccount> | undefined): CacheTtl | null {
  if (!accounts?.length) return null;
  const account = task.account ? accounts.find((a) => a.name === task.account) : undefined;
  return (account ?? accounts.find((a) => a.primary))?.cache_ttl_effective ?? null;
}

/**
 * O cache da conversa ainda está guardado: a tarefa roda agora, ou o último turno acabou (`finished_at`) há menos
 * que o prazo. Sem prazo conhecido, conta 1 hora: avisar à toa custa um clique, deixar de avisar custa a releitura.
 */
export function cacheWarm(task: Pick<Task, "status" | "finished_at">, ttl: CacheTtl | null, now: number): boolean {
  if (task.status === "running") return true;
  if (!task.finished_at) return false;
  const since = now - Date.parse(task.finished_at);
  return Number.isFinite(since) && since < CACHE_TTL_MS[ttl ?? "1h"];
}

/**
 * Trocar para `next` relê a conversa inteira sem cache, e o app avisa antes: tarefa do Claude Code com conversa,
 * cache quente e um modelo diferente do atual (o escolhido na tarefa e o que respondeu, que podem divergir).
 * Cada modelo tem o seu cache. `next` vazio é o padrão da CLI.
 */
export function modelSwitchRereads(
  task: Pick<Task, "agent" | "session_id" | "model" | "model_used" | "status" | "finished_at">,
  next: string,
  ttl: CacheTtl | null,
  now: number,
): boolean {
  if (task.agent !== "claude_code" || !task.session_id) return false;
  if (next === (task.model ?? "")) return false;
  if (next && next === task.model_used) return false;
  return cacheWarm(task, ttl, now);
}
