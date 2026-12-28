import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { UIMessage } from "@tanstack/ai";
import { atEnd, messageAt } from "./scroll-memory";
import { metadataOf } from "./transcript";

/** Até onde a pessoa viu: a mensagem, quantas partes dela passaram pela tela e o tamanho do texto da última. */
export interface Seen { id: string; parts: number; chars: number }

/** Onde começa o que é novo: a mensagem e a parte dela. `grown`: a pessoa já tinha visto o começo da mensagem. */
export interface NewPoint { id: string; part: number; grown: boolean }

type Messages = ReadonlyArray<UIMessage>;

// Em memória, por conversa, como o ponto de leitura (`scroll-memory.ts`): recarregar o app esquece.
const marks = new Map<string, Seen>();
const MAX_MARKS = 200;
/** Espera a conversa voltar ao ponto de leitura antes de medir o que está na tela. */
export const SETTLE_MS = 150;

/** Esquece tudo: cada teste começa sem conversas vistas. */
export const forgetSeen = () => marks.clear();

function keep(taskId: string, seen: Seen | undefined) {
  if (!seen) return;
  marks.delete(taskId);
  marks.set(taskId, seen);
  if (marks.size > MAX_MARKS) marks.delete(marks.keys().next().value!);
}

const textLength = (message: UIMessage, index: number) => {
  const part = message.parts[index];
  return part?.type === "text" ? part.content.length : 0;
};

const upTo = (message: UIMessage, parts: number): Seen => ({ id: message.id, parts, chars: textLength(message, parts - 1) });

/** A conversa inteira vista. O envio otimista troca de id quando o daemon confirma: não serve de marca. */
export function seenAll(messages: Messages): Seen | undefined {
  const last = messages.findLast((message) => !message.id.startsWith("optimistic-"));
  return last && upTo(last, last.parts.length);
}

/** A marca que está mais adiante na conversa: rolar para cima não desfaz o que já foi visto. */
export function furthest(messages: Messages, a: Seen | undefined, b: Seen | undefined): Seen | undefined {
  if (!a || !b) return a ?? b;
  const [x, y] = [a, b].map((seen) => messages.findIndex((message) => message.id === seen.id)) as [number, number];
  return (y - x || b.parts - a.parts || b.chars - a.chars) > 0 ? b : a;
}

/** O que já passou pela tela: até a última parte cujo fim apareceu na área visível. */
export function seenOnScreen(viewport: HTMLElement, messages: Messages): Seen | undefined {
  if (atEnd(viewport)) return seenAll(messages);
  const bottom = viewport.getBoundingClientRect().bottom;
  const row = messageAt(viewport, bottom);
  const at = messages.findIndex((message) => message.id === row?.dataset.message);
  if (!row || at < 0) return undefined;
  const message = messages[at]!;
  if (row.getBoundingClientRect().bottom <= bottom) return upTo(message, message.parts.length);
  // As partes ficam em caixas `contents`, que não têm medida própria: vale a do último filho.
  const part = [...row.querySelectorAll<HTMLElement>("[data-part]")]
    .findLast((item) => item.lastElementChild && item.lastElementChild.getBoundingClientRect().bottom <= bottom);
  if (part) return upTo(message, Number(part.dataset.part) + 1);
  const before = messages[at - 1];
  return before ? upTo(before, before.parts.length) : { id: message.id, parts: 0, chars: 0 };
}

/** A primeira parte, a partir de `start`, que a conversa mostra num lugar próprio. Só raciocínio não conta como novidade. */
function freshPart(message: UIMessage, start: number): number | undefined {
  const parents = metadataOf(message)?.parents ?? {};
  const calls = new Set(message.parts.flatMap((part) => (part.type === "tool-call" ? part.id : [])));
  let first: number | undefined;
  for (let i = start; i < message.parts.length; i++) {
    const part = message.parts[i]!;
    // A saída aparece dentro da chamada, e o trabalho de um subagente, dentro do bloco dele.
    if (part.type === "tool-result" && calls.has(part.toolCallId)) continue;
    if (part.type === "tool-call" && parents[part.id]) continue;
    if (part.type === "text" && !part.content.trim()) continue;
    first ??= i;
    if (part.type !== "thinking") return first;
  }
  return undefined;
}

/** O primeiro trecho que a pessoa não viu: dentro da resposta que cresceu ou na mensagem seguinte. */
export function firstNew(messages: Messages, seen: Seen | undefined): NewPoint | undefined {
  if (!seen) return undefined;
  const at = messages.findIndex((message) => message.id === seen.id);
  // A conversa voltou a um ponto anterior: não dá para saber o que é novo.
  if (at < 0) return undefined;
  const last = messages[at]!;
  if (last.role === "assistant") {
    const part = freshPart(last, textLength(last, seen.parts - 1) > seen.chars ? seen.parts - 1 : seen.parts);
    if (part !== undefined) return { id: last.id, part, grown: seen.parts > 0 };
  }
  const next = messages[at + 1];
  return next && { id: next.id, part: 0, grown: false };
}

/** Quantas respostas começaram depois do que a pessoa viu; a que só continuou não conta. */
export function newReplies(messages: Messages, point: NewPoint): number {
  const at = messages.findIndex((message) => message.id === point.id);
  return at < 0 ? 0 : messages.slice(point.grown ? at + 1 : at).filter((message) => message.role === "assistant").length;
}

const visible = () => document.visibilityState !== "hidden";

/**
 * O que chegou enquanto a conversa estava fechada ou a janela, escondida. A linha fica até a pessoa mandar outra mensagem; o
 * aviso (`notice`) sai antes, com `dismiss`, e só volta numa próxima visita com novidade. `current`: a conversa de agora,
 * com a resposta que ainda está sendo escrita.
 */
export function useNewSince(taskId: string, messages: Messages, viewport: HTMLElement | null, current: () => Messages) {
  const [point, setPoint] = useState(() => firstNew(current(), marks.get(taskId)));
  const [dismissed, setDismissed] = useState<NewPoint>();
  const latest = useRef(current);
  const check = useRef<() => void>(undefined);
  useLayoutEffect(() => {
    latest.current = current;
    const mark = marks.get(taskId);
    // A pessoa mandou outra mensagem: ela já está em dia.
    const sent = messages.at(-1)?.id.startsWith("optimistic-");
    if (sent) setPoint(undefined);
    // Primeira visita, ou a conversa voltou a um ponto anterior: o que já está nela não é novidade.
    if (sent || !mark || !current().some((message) => message.id === mark.id)) keep(taskId, seenAll(current()));
  });
  // O que chega com a pessoa no fim passa pela tela assim que a rolagem o acompanha.
  useEffect(() => {
    const timer = setTimeout(() => check.current?.(), SETTLE_MS);
    return () => clearTimeout(timer);
  }, [messages]);
  useLayoutEffect(() => {
    if (!viewport) return;
    let settled = false;
    let timer: ReturnType<typeof setTimeout>;
    let frame = 0;
    const read = () => {
      if (!settled || !viewport.isConnected) return;
      const now = latest.current();
      keep(taskId, furthest(now, marks.get(taskId), seenOnScreen(viewport, now)));
    };
    const settle = () => {
      clearTimeout(timer);
      timer = setTimeout(() => { settled = true; if (visible()) read(); }, SETTLE_MS);
    };
    check.current = () => { if (visible()) read(); };
    const scroll = () => { frame ||= requestAnimationFrame(() => { frame = 0; check.current?.(); }); };
    const change = () => {
      if (visible()) {
        const next = firstNew(latest.current(), marks.get(taskId));
        if (next) setPoint(next);
        settle();
      } else {
        // Até aqui a pessoa via a tela.
        read();
        settled = false;
        clearTimeout(timer);
      }
    };
    settle();
    viewport.addEventListener("scroll", scroll, { passive: true });
    document.addEventListener("visibilitychange", change);
    return () => {
      if (visible()) read();
      check.current = undefined;
      clearTimeout(timer);
      cancelAnimationFrame(frame);
      viewport.removeEventListener("scroll", scroll);
      document.removeEventListener("visibilitychange", change);
    };
  }, [taskId, viewport]);
  const dismiss = useCallback(() => setDismissed(point), [point]);
  /** A pessoa mandou uma mensagem: com o agent trabalhando ela vai para a fila, sem envio otimista na conversa. */
  const caughtUp = useCallback(() => {
    setPoint(undefined);
    keep(taskId, seenAll(latest.current()));
  }, [taskId]);
  const from = useMemo(() => (messages.some((message) => message.id === point?.id) ? point : undefined), [messages, point]);
  return { from, notice: from !== undefined && from !== dismissed, dismiss, caughtUp };
}
