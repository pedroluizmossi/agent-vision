// O que aconteceu na conversa da janela Assistente com ela fora da vista: é o que marca o botão dela na faixa. O que a
// pessoa já viu fica guardado no navegador, para a marca sobreviver a recarregar; a conversa em si vem sempre do daemon.
import { useLayoutEffect, useSyncExternalStore } from "react";
import { useRouterState } from "@tanstack/react-router";
import { isIdle, type Task } from "@/api";
import { useLooking } from "@/hooks/use-looking";
import { askedQuestion, questionsForUser } from "@/lib/asked-question";
import { usePendingApprovals } from "@/lib/assistant";
import { useTask } from "@/lib/daemon";
import { useConversationShown } from "@/lib/shown-conversation";

/** Por que o botão está marcado. Os três primeiros esperam o usuário; os outros só contam o que acabou. */
export type AssistantMark = "request" | "permission" | "question" | "failed" | "reply";

export const awaitsUser = (mark: AssistantMark) => mark !== "failed" && mark !== "reply";

/** Até onde a pessoa viu a conversa. */
export interface SeenConversation {
  chat: string;
  /** O fim de turno mais novo já conferido. */
  end: string | null;
  /** O que acabou fora da vista e ainda não foi visto. */
  news: "reply" | "failed" | null;
  /** As perguntas e os pedidos já vistos que continuam esperando. */
  asked: string[];
}

interface Ask { kind: "request" | "permission" | "question"; key: string }

const REQUEST = "request:";

/** O que a conversa espera do usuário agora. `requests`: os ids dos pedidos do assistente. */
function asksOf(task: Task, requests: readonly string[]): Ask[] {
  if (task.closed_at) return [];
  return [
    ...requests.map((id): Ask => ({ kind: "request", key: REQUEST + id })),
    ...(task.waiting === "permission" ? [{ kind: "permission", key: `permission:${task.turns}` } as const] : []),
    ...questionsForUser(task).map(({ number }): Ask => ({ kind: "question", key: `question:${number ?? task.finished_at}` })),
  ];
}

const newer = (end: string, than: string | null) => !than || Date.parse(end) > Date.parse(than);

/**
 * O que foi visto depois desta atualização. Uma conversa sem registro (a primeira abertura depois de atualizar o app, ou uma nova) começa em
 * dia. `requests` é `undefined` quando a lista de pedidos não pôde ser lida: o que se sabia deles continua valendo.
 */
export function trackSeen(before: SeenConversation | null, task: Task, requests: readonly string[] | undefined, inView: boolean): SeenConversation {
  const known = before?.chat === task.id ? before : null;
  const keys = [
    ...asksOf(task, requests ?? []).map(({ key }) => key),
    ...(requests ? [] : known?.asked.filter((key) => key.startsWith(REQUEST)) ?? []),
  ];
  const end = isIdle(task.status) ? task.finished_at : null;
  if (!known || inView) return { chat: task.id, end: end ?? known?.end ?? null, news: null, asked: keys };
  // O que foi respondido sai: o mesmo motivo pode voltar no mesmo turno.
  const seen = { ...known, asked: known.asked.filter((key) => keys.includes(key)) };
  if (!end || !newer(end, known.end)) return seen;
  const news = task.status === "failed" ? "failed"
    // Cancelar não é resposta, e o turno que acaba perguntando já marca como pergunta.
    : task.status === "cancelled" ? known.news
    : task.asking && askedQuestion(task.summary) ? null
    : "reply";
  return { ...seen, end, news };
}

export function markOf(seen: SeenConversation | null, task: Task, requests: readonly string[] | undefined): AssistantMark | null {
  if (seen?.chat !== task.id) return null;
  return asksOf(task, requests ?? []).find(({ key }) => !seen.asked.includes(key))?.kind ?? seen.news;
}

/** Um valor do `localStorage` que várias peças da tela leem ao mesmo tempo, também em outra janela do app. */
function shared<T>(key: string, valid: (value: unknown) => value is T) {
  const listeners = new Set<() => void>();
  let raw: string | null = null;
  let value: T | null = null;
  const read = (): T | null => {
    let next: string | null;
    try {
      next = localStorage.getItem(key);
    } catch {
      // Armazenamento indisponível: vale o que está na memória.
      return value;
    }
    if (next === raw) return value;
    raw = next;
    try {
      const parsed: unknown = JSON.parse(next ?? "null");
      value = valid(parsed) ? parsed : null;
    } catch {
      value = null;
    }
    return value;
  };
  const set = (next: T | null) => {
    value = next;
    try {
      const text = JSON.stringify(next);
      localStorage.setItem(key, text);
      raw = text;
    } catch {
      // Segue só em memória.
    }
    listeners.forEach((listener) => listener());
  };
  const subscribe = (listener: () => void) => {
    const other = (event: StorageEvent) => { if (event.key === key || event.key === null) listener(); };
    listeners.add(listener);
    window.addEventListener("storage", other);
    return () => {
      listeners.delete(listener);
      window.removeEventListener("storage", other);
    };
  };
  return { read, set, use: () => useSyncExternalStore(subscribe, read) };
}

const chatStore = shared("av.help.chat", (value): value is string => typeof value === "string" && value !== "");
const seenStore = shared("av.help.seen", (value): value is SeenConversation => {
  const seen = value as SeenConversation | null;
  return typeof seen?.chat === "string" && Array.isArray(seen.asked);
});

/** A conversa aberta na janela Assistente. */
export const useHelpChat = () => [chatStore.use(), chatStore.set] as const;

/** A conversa e os pedidos dela, do cache que o WebSocket já mantém. `ready`: dá para dizer o que é novo. */
function useHelpConversation(enabled: boolean) {
  const chat = chatStore.use();
  const id = enabled ? chat : null;
  const task = useTask(id ?? "").data;
  // Quem relê de tempos em tempos é o **Aguardando você**, que está sempre na tela.
  const approvals = usePendingApprovals({ enabled: !!id, recheck: false });
  const requests = approvals.data?.find((item) => item.task.id === id)?.actions.map((action) => action.id)
    ?? (approvals.data ? [] : undefined);
  return { id, task: id && task ? task : null, requests, ready: !approvals.isPending };
}

/** Acompanha o que a pessoa viu da conversa. Roda uma vez, na casca do app, com ou sem o botão na tela. */
export function AssistantNewsHost() {
  const { id, task, requests, ready } = useHelpConversation(true);
  const href = useRouterState({ select: (state) => state.location.href });
  const shown = useConversationShown(id);
  const looking = useLooking();
  const inView = looking && !!id && (shown || href.includes(id));
  const asked = requests?.join();
  // Antes da pintura: o que chega com a conversa à vista não pisca no botão.
  useLayoutEffect(() => {
    if (!task || !ready) return;
    const before = seenStore.read();
    const next = trackSeen(before, task, asked === undefined ? undefined : asked.split(",").filter(Boolean), inView);
    if (JSON.stringify(next) !== JSON.stringify(before)) seenStore.set(next);
  }, [task, ready, asked, inView]);
  return null;
}

/** O que a conversa do Assistente tem de novo para o usuário; `null` sem novidade. */
export function useAssistantMark(enabled: boolean): AssistantMark | null {
  const { task, requests, ready } = useHelpConversation(enabled);
  const seen = seenStore.use();
  return task && ready ? markOf(seen, task, requests) : null;
}
