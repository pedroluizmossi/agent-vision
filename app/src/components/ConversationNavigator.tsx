// Achar e voltar a um ponto da conversa: o índice ao lado, a busca, os saltos entre pedidos e o aviso do que chegou com a
// pessoa fora. Fica por cima da área que rola, e a posição da leitura mora aqui: rolar não redesenha a conversa.
import { useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import type { UIMessage } from "@tanstack/ai";
import type { Task } from "@/api";
import { useActionHandler } from "@/lib/actions";
import { conversationIndex, entryOf, findMessages, findRanges, pendingEntries, type IndexEntry } from "@/lib/conversation-index";
import { type Origin, ORIGINS } from "@/lib/origin";
import type { NewPoint } from "@/lib/last-seen";
import { atEnd, messageAt } from "@/lib/scroll-memory";
import { useUserSettings } from "@/lib/settings-context";
import { scrollToMessage } from "@/lib/transcript-reveal";
import { ConversationFind, useFindHighlight } from "./ConversationFind";
import { ConversationIndex } from "./ConversationIndex";
import { NewMessagesButton } from "./NewMessagesButton";

/** A mensagem que a pessoa lê: a do começo da área visível, ou a última quando a conversa está no fim. */
function useReadingMessage(viewport: HTMLElement | null, last: string | undefined) {
  const [message, setMessage] = useState<string>();
  useEffect(() => {
    if (!viewport) return;
    let frame = 0;
    const read = () => {
      frame = 0;
      setMessage(atEnd(viewport) ? last : messageAt(viewport, viewport.getBoundingClientRect().top + 48)?.dataset.message);
    };
    const later = () => { frame ||= requestAnimationFrame(read); };
    read();
    viewport.addEventListener("scroll", later, { passive: true });
    return () => {
      viewport.removeEventListener("scroll", later);
      cancelAnimationFrame(frame);
    };
  }, [viewport, last]);
  return [message, setMessage] as const;
}

const inSplit = (el: Element | null) => !!el?.closest("[data-workbench-split]");

export function ConversationNavigator({ task, tree, messages, running, viewport, newFrom, notice, onDismissNotice, onSubtask }: {
  task: Task;
  tree: readonly Task[];
  messages: ReadonlyArray<UIMessage>;
  running: boolean;
  viewport: HTMLElement | null;
  newFrom: NewPoint | undefined;
  /** O aviso de novidade ainda vale nesta visita. */
  notice: boolean;
  onDismissNotice: () => void;
  onSubtask: (id: string) => void;
}) {
  const mode = useUserSettings().conversationIndex;
  const all = useMemo(() => conversationIndex(messages, task, tree, running), [messages, task, tree, running]);
  const [origin, setOrigin] = useState<Origin>();
  // A escolhida continua na lista mesmo sem nada dela (outra conversa, uma volta): o índice mostra que está vazio.
  const origins = useMemo(() => ORIGINS.filter((one) => one === origin || all.some((entry) => entry.origin === one)), [all, origin]);
  const entries = useMemo(() => (origin ? all.filter((entry) => entry.origin === origin) : all), [all, origin]);
  const [reading, setReading] = useReadingMessage(viewport, messages.at(-1)?.id);
  const current = entryOf(entries, reading);

  const go = useCallback((message: string) => {
    if (!viewport) return;
    scrollToMessage(viewport, message);
    setReading(message);
  }, [viewport, setReading]);
  const openEntry = (entry: IndexEntry) => {
    if (entry.task) onSubtask(entry.task.id);
    else go(entry.message);
  };

  // --- Busca ---
  const [find, setFind] = useState<{ query: string; focus: number } | null>(null);
  const query = useDeferredValue(find?.query ?? "");
  // A busca conta só o que o filtro do índice mostra.
  const searched = useMemo(() => {
    if (!origin) return messages;
    const shown = new Set(entries.flatMap((entry) => entry.messages));
    return messages.filter((message) => shown.has(message.id));
  }, [messages, entries, origin]);
  const found = useMemo(() => findMessages(searched, query), [searched, query]);
  const [picked, setPicked] = useState<string>();
  const at = Math.max(0, found.indexOf(picked ?? ""));
  const hit = found[at];
  useFindHighlight(viewport, query, found, hit);
  const show = useCallback((message: string, text: string) => {
    setPicked(message);
    if (viewport) scrollToMessage(viewport, message, (row) => findRanges(row, text)[0]?.getBoundingClientRect());
  }, [viewport]);
  const search = (text: string) => {
    setFind((was) => ({ query: text, focus: was?.focus ?? 0 }));
    // Começa pelo que está na tela, como a busca do navegador, e continua no resultado atual enquanto ele servir.
    const list = findMessages(searched, text);
    const from = messages.findIndex((message) => message.id === (picked ?? reading));
    const next = list.find((id) => messages.findIndex((message) => message.id === id) >= from) ?? list[0];
    if (next) show(next, text);
  };
  const step = (by: 1 | -1) => {
    const next = found[(at + by + found.length) % found.length];
    if (next) show(next, query);
  };
  const before = useRef<Element | null>(null);
  const closeFind = () => {
    setFind(null);
    setPicked(undefined);
    // De volta a quem tinha o foco, para seguir escrevendo de onde parou.
    if (before.current instanceof HTMLElement && before.current.isConnected) before.current.focus({ preventScroll: true });
  };

  // --- Saltos ---
  const requests = entries.filter((entry) => entry.kind === "request");
  const jump = (by: 1 | -1) => {
    const here = current < 0 ? entries.length : current;
    const position = (entry: IndexEntry) => entries.indexOf(entry);
    const next = by > 0 ? requests.find((entry) => position(entry) > here) : requests.findLast((entry) => position(entry) < here);
    if (next) go(next.message);
  };
  // O que espera o usuário não se esconde com o filtro.
  const pending = pendingEntries(all);
  const [lastPending, setLastPending] = useState<string>();
  const nextPending = () => {
    const next = pending[(pending.findIndex((entry) => entry.key === lastPending) + 1) % pending.length];
    if (!next) return;
    setLastPending(next.key);
    openEntry(next);
  };
  const ready = () => !!viewport;
  // Com a tela dividida há duas conversas montadas: vale a do lado que tem o foco.
  const mine = () => !!viewport && inSplit(viewport) === inSplit(document.activeElement);
  useActionHandler("conversation.find", () => {
    if (!find) before.current = document.activeElement;
    setFind((was) => ({ query: was?.query ?? "", focus: (was?.focus ?? 0) + 1 }));
  }, ready, undefined, mine);
  useActionHandler("conversation.previous", () => jump(-1), () => requests.length > 0, undefined, mine);
  useActionHandler("conversation.next", () => jump(1), () => requests.length > 0, undefined, mine);
  useActionHandler("conversation.pending", nextPending, () => pending.length > 0, undefined, mine);

  // A pergunta em aberto vale sempre; a falha, só quando faz parte do que é novo.
  const newEntry = entryOf(all, newFrom?.id);
  const urgent = pending.findLast((entry) => entry.asking) ?? pending.findLast((entry) => newEntry >= 0 && all.indexOf(entry) >= newEntry);

  return (
    <div className="pointer-events-none absolute inset-0 z-[1]">
      {mode !== "off" && (
        <ConversationIndex viewport={viewport} messages={messages} compact={mode === "compact"} entries={entries} current={current}
          found={query.trim() ? new Set(found) : null} newFrom={newFrom?.id} onOpen={openEntry} origin={origin} origins={origins} onOrigin={setOrigin} />
      )}
      {find && <ConversationFind query={find.query} onQuery={search} at={at} total={found.length} onStep={step} onClose={closeFind} focus={find.focus} origin={origin} />}
      {notice && newFrom && (
        <NewMessagesButton viewport={viewport} messages={messages} point={newFrom} pending={urgent} dismiss={onDismissNotice}
          onSubtask={onSubtask} onReading={setReading} />
      )}
    </div>
  );
}
