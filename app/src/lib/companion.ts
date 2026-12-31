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

/** O mascote de cada CLI até o usuário escolher outro: em **Um por CLI**, ele diz quem trabalha antes de qualquer texto. */
export const CLI_MASCOT: Record<AgentKind, BuiltinMascot> = { claude_code: "cat", codex: "octopus", omp: "owl", agy: "robot" };

/** `chosen` é o time do usuário (`cliMascots`); a CLI sem escolha fica com o dela. */
export const mascotOf = (choice: Exclude<CompanionChoice, "off">, agent: AgentKind, chosen: CliMascots): Mascot =>
  choice === "cli" ? chosen[agent] ?? CLI_MASCOT[agent] : choice;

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
