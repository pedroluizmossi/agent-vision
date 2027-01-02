import type { AgentKind, CompactionSetting, InheritedLimit, Task } from "@/api";

/** Os valores oferecidos; a API aceita qualquer um da faixa do daemon. */
export const COMPACTION_TOKENS = [100_000, 150_000, 200_000, 300_000, 400_000, 500_000, 600_000, 800_000, 1_000_000];

/** As opções do seletor: as da faixa, mais o valor salvo que não é uma delas. */
export function compactionOptions({ tokens, min, max }: Pick<CompactionSetting, "tokens" | "min" | "max">): number[] {
  const values = COMPACTION_TOKENS.filter((n) => n >= min && n <= max);
  return tokens == null || values.includes(tokens) ? values : [...values, tokens].sort((a, b) => a - b);
}

/** Até onde a conversa cresce: o limite de compactação ou, sem ele, a janela do modelo. */
export function contextCeiling(context: Task["context"]): number | undefined {
  return context?.limit?.tokens ?? context?.window;
}

export type ContextLevel = "ok" | "near" | "full";

/** Quanto do teto está ocupado, arredondado como a tela mostra, e se já é hora de avisar. `null`: sem teto conhecido. */
export function contextFill(context: Task["context"]): { percent: number; level: ContextLevel } | null {
  const ceiling = contextCeiling(context);
  if (!context || !ceiling) return null;
  const percent = Math.min(100, Math.round((context.used / ceiling) * 100));
  return { percent, level: percent >= 95 ? "full" : percent >= 80 ? "near" : "ok" };
}

/** O Antigravity vem sem conta nem modelo; o Claude Code, com um limite por conta e por modelo. */
export const inheritedKey = (l: InheritedLimit) => [l.account, l.model, l.source].join("|");

/** O valor do agent-vision passa por cima de limites diferentes por modelo. */
export const replacesModels = (setting: CompactionSetting) => setting.tokens != null && setting.inherited.some((l) => l.model);

/** Um rótulo de limite só cabe na conversa se a CLI e o valor são conhecidos. */
export function limitOrigin(task: Pick<Task, "agent" | "context">): { tokens: number; agent: AgentKind | null } | null {
  const limit = task.context?.limit;
  return limit ? { tokens: limit.tokens, agent: limit.inherited ? task.agent : null } : null;
}
