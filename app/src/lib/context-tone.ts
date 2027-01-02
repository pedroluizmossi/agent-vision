// As cores do contexto ocupado no anel, na barra e na composição: a mesma mudança aos 80% e aos 95% (`contextFill`).
import type { ContextLevel } from "@/lib/compaction";

/** `bar`: o total e as mensagens; `rest`: o que não é mensagem, num tom mais fraco. */
export const CONTEXT_TONE: Record<ContextLevel, { bar: string; rest: string; text: string }> = {
  ok: { bar: "bg-primary", rest: "bg-primary/50", text: "text-primary" },
  near: { bar: "bg-waiting", rest: "bg-waiting/65", text: "text-waiting" },
  full: { bar: "bg-failed", rest: "bg-failed/65", text: "text-failed" },
};
