import type { UIMessage } from "@tanstack/ai";
import type { AgentKind, Task, TaskEvent } from "@/api";
import { metadataOf } from "@/lib/transcript";
import type { TurnStatus } from "@/lib/turn-status";
import type { BuiltinMascot, CliMascots, CompanionChoice, Mascot } from "@/lib/user-settings";
import { workKind, type WorkKind } from "@/lib/work-summary";

/**
 * O companheiro do campo da conversa: o gesto dele e os blocos do turno saem do que a tarefa e a conversa já dizem.
 * Ele nunca mostra um trabalho que não existe.
 */
export type CompanionMood =
  | "thinking" | "writing" | "reading" | "command" | "working"
  | "asking" | "background" | "retry" | "done" | "failed" | "resting"
  /** Devia estar trabalhando, mas parou de dar sinal: cochilou. */
  | "stalled";

/** O mascote de uma CLI até o usuário escolher outro. */
export const DEFAULT_MASCOT: BuiltinMascot = "owl";

/** `chosen` é o time do usuário (`cliMascots`); a CLI sem escolha fica com o mascote do app. */
export const mascotOf = (choice: Exclude<CompanionChoice, "off" | "shuffle">, agent: AgentKind, chosen: CliMascots): Mascot =>
  choice === "cli" ? chosen[agent] ?? DEFAULT_MASCOT : choice;

/** Com **Sortear**, o mascote de uma conversa: o mesmo `seed` dá sempre o mesmo, na conversa e no Mundo, sem guardar nada. */
export function drawMascot(pool: readonly Mascot[], seed: string): Mascot {
  let hash = 0x811c9dc5;
  for (let i = 0; i < seed.length; i++) hash = Math.imul(hash ^ seed.charCodeAt(i), 0x01000193);
  // Sem esta mistura, textos que só mudam no fim cairiam quase sempre em vizinhos.
  hash = Math.imul(hash ^ (hash >>> 15), 0x2c1b3c6d);
  return pool[((hash ^ (hash >>> 13)) >>> 0) % pool.length] ?? DEFAULT_MASCOT;
}

const TOOL_MOOD: Record<WorkKind, CompanionMood> = {
  command: "command", edit: "writing", read: "reading", search: "reading", web: "reading", thinking: "thinking", other: "working",
};

export function companionMood(status: Task["status"], line: TurnStatus | null, asking: boolean): CompanionMood {
  if (status === "running") {
    if (!line) return "working";
    if (line.kind === "permission") return "asking";
    return line.kind === "tool" ? TOOL_MOOD[workKind(line.name)] : line.kind;
  }
  if (asking) return "asking";
  return status === "failed" ? "failed" : "resting";
}

/** O gesto de quem só se conhece pelos últimos eventos, como no Ao vivo: a última coisa que ele fez. */
export function activityMood(events: readonly TaskEvent[] | undefined): CompanionMood {
  for (const event of [...(events ?? [])].reverse()) {
    if (event.type === "tool_call") return TOOL_MOOD[workKind(event.name)];
    if (event.type === "message") return "writing";
    if (event.type === "thinking") return "thinking";
    if (event.type === "user_message") break;
  }
  return "working";
}

export interface CompanionBlock {
  id: string;
  kind: WorkKind;
  failed: boolean;
}

/**
 * As ferramentas que o agent usou neste turno, na ordem. As dos subagentes ficam de fora. Uma mensagem que entra no meio do
 * turno não recomeça a fila: quem diz onde ele começou é o `started_at` da tarefa.
 */
export function companionTrail(messages: ReadonlyArray<UIMessage>, startedAt: string | null): CompanionBlock[] {
  const start = startedAt ? Date.parse(startedAt) : null;
  const turns: CompanionBlock[][] = [];
  for (let i = messages.length - 1; i >= 0; i--) {
    const message = messages[i]!;
    if (message.role !== "assistant") {
      if (start == null) break;
      continue;
    }
    const { turn, parents } = metadataOf(message) ?? {};
    if (start != null && turn && Date.parse(turn.lastAt ?? turn.startedAt) < start) break;
    const failed = new Set(message.parts.flatMap((p) => (p.type === "tool-result" && p.state === "error" ? [p.toolCallId] : [])));
    turns.unshift(message.parts.flatMap((p) =>
      p.type === "tool-call" && !parents?.[p.id] ? [{ id: p.id, kind: workKind(p.name), failed: failed.has(p.id) }] : []));
  }
  return turns.flat();
}

/** Blocos seguidos do mesmo tipo e com o mesmo resultado, num só. */
export interface CompanionGroup extends CompanionBlock {
  count: number;
}

/** Os últimos `limit` grupos do turno, e quantas ferramentas ficaram antes deles. */
export function groupTrail(trail: readonly CompanionBlock[], limit: number): { groups: CompanionGroup[]; hidden: number } {
  const all: CompanionGroup[] = [];
  for (const block of trail) {
    const last = all.at(-1);
    if (last && last.kind === block.kind && last.failed === block.failed) last.count++;
    else all.push({ ...block, count: 1 });
  }
  const groups = all.slice(-limit);
  return { groups, hidden: trail.length - groups.reduce((sum, group) => sum + group.count, 0) };
}
