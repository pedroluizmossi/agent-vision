import type { Autonomy } from "@/api";

/** Os níveis na ordem do poder, como o daemon os compara (ADR 0050). */
export const AUTONOMIES: readonly Autonomy[] = ["read_only", "full"];

/** O outro nível, para o atalho do campo da conversa (como o Shift+Tab do Claude Code). */
export const nextMode = (current: Autonomy): Autonomy => (current === "full" ? "read_only" : "full");
