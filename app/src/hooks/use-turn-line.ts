import { useEffect, useMemo, useState } from "react";
import type { UIMessage } from "@tanstack/ai";
import type { Task } from "@/api";
import { turnStatus, type CallInLine, type PartialMode, type TurnStatus } from "@/lib/turn-status";

type ToolStatus = Extract<TurnStatus, { kind: "tool" }>;

/** Quanto a última ferramenta fica na linha depois de acabar: numa sequência rápida, a próxima chega antes disso. */
export const TOOL_HOLD_MS = 1000;

/**
 * O que a linha acima do campo mostra, ou `null` sem linha. Ela não sai da tela no meio do turno: numa sequência de comandos,
 * aparecer e sumir a cada um mudava a altura do campo e a conversa pulava junto. Entre uma ferramenta e outra, segura a última
 * por um instante e só depois diz **Trabalhando…**. O que pede atenção (permissão, falha do provedor) entra na hora.
 */
export function useTurnLine(task: Task, messages: ReadonlyArray<UIMessage>, partialMode?: PartialMode): TurnStatus | null {
  const now = useMemo(() => turnStatus(task, messages, partialMode), [task, messages, partialMode]);
  const [last, setLast] = useState<{ task: string; tool: ToolStatus } | null>(null);
  const tool = now?.kind === "tool" ? now : null;
  // Entre uma ferramenta e outra do subagente, o que sobra na linha é a chamada que o abriu.
  const between = now?.kind === "working" || now?.kind === "thinking" || now?.kind === "writing"
    || (tool != null && last?.tool.parent === tool.id);
  const held = between && last?.task === task.id ? last.tool : null;
  if (tool && !held ? last?.tool !== tool : last && !held) setLast(tool && { task: task.id, tool });
  useEffect(() => {
    if (!held) return;
    const timer = setTimeout(() => setLast(null), TOOL_HOLD_MS);
    return () => clearTimeout(timer);
  }, [held]);
  return useMemo(() => {
    if (held) return { ...held, ended: true };
    // Antes da primeira coisa do agent, quem diz que ele trabalha é a conversa.
    const answer = messages.at(-1);
    return now?.kind === "working" && !(answer?.role === "assistant" && answer.parts.length > 0) ? null : now;
  }, [held, now, messages]);
}

/** O que a conversa deixa de repetir, porque a linha já mostra. */
export function useCallInLine(line: TurnStatus | null): CallInLine {
  const call = line?.kind === "tool" ? line.id : line?.kind === "background" ? line.call?.id ?? null : null;
  // Com o agent livre, **Trabalhando…** na conversa diria o contrário da linha.
  const busy = line?.kind === "tool" || line?.kind === "working" || line?.kind === "background";
  return useMemo(() => ({ call, busy }), [call, busy]);
}
