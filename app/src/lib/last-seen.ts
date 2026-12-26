import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { UIMessage } from "@tanstack/ai";

/** Até onde a pessoa viu: a última mensagem e quantas partes ela tinha (a resposta pode crescer depois). */
interface Seen { id: string; parts: number }

// Em memória, por conversa, como o ponto de leitura (`scroll-memory.ts`): recarregar o app esquece.
const marks = new Map<string, Seen>();
const MAX_MARKS = 200;

/** Esquece tudo: cada teste começa sem conversas vistas. */
export const forgetSeen = () => marks.clear();

function remember(taskId: string, messages: ReadonlyArray<UIMessage>) {
  // O envio otimista troca de id quando o daemon confirma.
  const last = messages.findLast((message) => !message.id.startsWith("optimistic-"));
  if (!last) return;
  marks.delete(taskId);
  marks.set(taskId, { id: last.id, parts: last.parts.length });
  if (marks.size > MAX_MARKS) marks.delete(marks.keys().next().value!);
}

/** A primeira mensagem com algo que a pessoa não viu. A que cresceu conta inteira: a linha entra antes dela. */
export function firstNew(messages: ReadonlyArray<UIMessage>, seen: { id: string; parts: number } | undefined): string | undefined {
  if (!seen) return undefined;
  const at = messages.findIndex((message) => message.id === seen.id);
  // A conversa voltou a um ponto anterior: não dá para saber o que é novo.
  if (at < 0) return undefined;
  const last = messages[at]!;
  return last.role === "assistant" && last.parts.length > seen.parts ? last.id : messages[at + 1]?.id;
}

const visible = () => document.visibilityState !== "hidden";

/** O que chegou enquanto a conversa estava fechada ou a janela, escondida. Some quando a pessoa manda outra mensagem. */
export function useNewSince(taskId: string, messages: ReadonlyArray<UIMessage>): string | undefined {
  const [from, setFrom] = useState(() => firstNew(messages, marks.get(taskId)));
  const latest = useRef(messages);
  useLayoutEffect(() => {
    latest.current = messages;
    // A pessoa mandou outra mensagem: ela já está em dia.
    if (messages.at(-1)?.id.startsWith("optimistic-")) setFrom(undefined);
    if (visible()) remember(taskId, messages);
  }, [taskId, messages]);
  useEffect(() => {
    const change = () => {
      if (visible()) {
        const next = firstNew(latest.current, marks.get(taskId));
        if (next) setFrom(next);
      }
      remember(taskId, latest.current);
    };
    document.addEventListener("visibilitychange", change);
    return () => document.removeEventListener("visibilitychange", change);
  }, [taskId]);
  return useMemo(() => {
    const at = messages.findIndex((message) => message.id === from);
    if (at < 0) return undefined;
    return from;
  }, [messages, from]);
}
