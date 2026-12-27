// Achar e voltar a um ponto da conversa: o índice ao lado, a busca, os saltos entre pedidos e o aviso do que chegou com a
// pessoa fora. Fica por cima da área que rola, e a posição da leitura mora aqui: rolar não redesenha a conversa.
import { useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { UIMessage } from "@tanstack/ai";
import { ArrowUpIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { Task } from "@/api";
import { useActionHandler } from "@/lib/actions";
import { conversationIndex, entryOf, findMessages, findRanges, pendingEntries, type IndexEntry } from "@/lib/conversation-index";
import { messageAt } from "@/lib/scroll-memory";
import { useUserSettings } from "@/lib/settings-context";
import { scrollToMessage } from "@/lib/transcript-reveal";
import { ConversationFind, useFindHighlight } from "./ConversationFind";
import { ConversationIndex } from "./ConversationIndex";

/** A mensagem que a pessoa lê: a do começo da área visível, ou a última quando a conversa está no fim. */
function useReadingMessage(viewport: HTMLElement | null, last: string | undefined) {
  const [message, setMessage] = useState<string>();
  useEffect(() => {
    if (!viewport) return;
    let frame = 0;
    const read = () => {
      frame = 0;
      const bottom = viewport.scrollHeight - viewport.scrollTop - viewport.clientHeight < 24;
      setMessage(bottom ? last : messageAt(viewport, viewport.getBoundingClientRect().top + 48)?.dataset.message);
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

/** A linha "Novo desde que você saiu" ainda está acima do que aparece na tela. */
function useAbove(viewport: HTMLElement | null, message: string | undefined, seen: () => void) {
  const [above, setAbove] = useState(false);
  useEffect(() => {
    if (!viewport || !message) { setAbove(false); return; }
    const check = () => {
      const line = viewport.querySelector("[data-new-messages]");
      // Sem a linha montada, a mensagem está antes do pedaço da conversa que a tela já tem.
      const hidden = !line || line.getBoundingClientRect().top < viewport.getBoundingClientRect().top;
      setAbove(hidden);
      if (!hidden) seen();
    };
    // Depois de a conversa voltar ao ponto de leitura.
    const timer = setTimeout(check, 150);
    viewport.addEventListener("scroll", check, { passive: true });
    return () => { clearTimeout(timer); viewport.removeEventListener("scroll", check); };
  }, [viewport, message, seen]);
  return above;
}

export function ConversationNavigator({ task, tree, messages, running, viewport, newFrom, onSubtask }: {
  task: Task;
  tree: readonly Task[];
  messages: ReadonlyArray<UIMessage>;
  running: boolean;
  viewport: HTMLElement | null;
  newFrom: string | undefined;
  onSubtask: (id: string) => void;
}) {
  const { t } = useTranslation();
  const mode = useUserSettings().conversationIndex;
  const entries = useMemo(() => conversationIndex(messages, task, tree, running), [messages, task, tree, running]);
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
  const found = useMemo(() => findMessages(messages, query), [messages, query]);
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
    const list = findMessages(messages, text);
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
  const pending = pendingEntries(entries);
  const [lastPending, setLastPending] = useState<string>();
  const nextPending = () => {
    const next = pending[(pending.findIndex((entry) => entry.key === lastPending) + 1) % pending.length];
    if (!next) return;
    setLastPending(next.key);
    openEntry(next);
  };
  const ready = () => !!viewport;
  useActionHandler("conversation.find", () => {
    if (!find) before.current = document.activeElement;
    setFind((was) => ({ query: was?.query ?? "", focus: (was?.focus ?? 0) + 1 }));
  }, ready);
  useActionHandler("conversation.previous", () => jump(-1), () => requests.length > 0);
  useActionHandler("conversation.next", () => jump(1), () => requests.length > 0);
  useActionHandler("conversation.pending", nextPending, () => pending.length > 0);

  const [seen, setSeen] = useState<string>();
  const markSeen = useCallback(() => setSeen(newFrom), [newFrom]);
  const above = useAbove(viewport, seen === newFrom ? undefined : newFrom, markSeen);

  return (
    <div className="pointer-events-none absolute inset-0 z-[1]">
      {mode !== "off" && (
        <ConversationIndex viewport={viewport} messages={messages} compact={mode === "compact"} entries={entries} current={current}
          found={query.trim() ? new Set(found) : null} newFrom={newFrom} onOpen={openEntry} />
      )}
      {find && <ConversationFind query={find.query} onQuery={search} at={at} total={found.length} onStep={step} onClose={closeFind} focus={find.focus} />}
      {above && newFrom && (
        <Button onClick={() => { go(newFrom); markSeen(); }}
          className="bg-bg text-primary pointer-events-auto absolute end-18 bottom-4 h-8 px-3 text-xs shadow-lg">
          <ArrowUpIcon aria-hidden className="size-3.5" /> {t("conversationNav.new")}
        </Button>
      )}
    </div>
  );
}
