// Os mini chats abertos nos cartões do Canvas do Ao vivo: o tamanho e o estado de cada conversa, guardados neste aparelho.

/** Tamanho do cartão com o chat aberto, em px do Canvas. */
export interface ChatSize { w: number; h: number }

export const CHAT_SIZE: ChatSize = { w: 360, h: 520 };
export const MIN_CHAT_SIZE: ChatSize = { w: 320, h: 320 };
const MAX_CHAT_SIZE: ChatSize = { w: 1200, h: 1600 };
/** Quantas conversas fora da tela continuam guardadas: uma que volta reencontra o tamanho dela, e a lista não cresce para sempre. */
const KEPT = 40;

/** O que fica guardado de uma conversa. Sem tamanho, vale o padrão; `at` é a última mudança. */
export interface SavedChat extends Partial<ChatSize> { open: boolean; at: number }
export type SavedChats = Readonly<Record<string, SavedChat>>;

/** Quanto um cartão passa do tamanho fechado; o layout dos outros sai daqui. */
export type Grow = (key: string) => ChatSize;
const NO_GROWTH: ChatSize = { w: 0, h: 0 };
export const sameSize: Grow = () => NO_GROWTH;

/** O que o cartão de uma tarefa precisa para mostrar o chat dela. */
export interface CardChatState {
  open: boolean;
  size: ChatSize;
  /** A mesma conversa está aberta ao lado, e é lá que fica o campo de mensagem. */
  beside: boolean;
  toggle: () => void;
  resize: (size: ChatSize) => void;
  /** Volta ao tamanho padrão. */
  reset: () => void;
}

const within = (value: unknown, fallback: number, min: number, max: number) =>
  typeof value === "number" && Number.isFinite(value) ? Math.min(max, Math.max(min, Math.round(value))) : fallback;

/** O tamanho guardado, dentro dos limites; o que não for número vira o padrão. */
export const chatSize = (saved: Partial<ChatSize> | undefined): ChatSize => ({
  w: within(saved?.w, CHAT_SIZE.w, MIN_CHAT_SIZE.w, MAX_CHAT_SIZE.w),
  h: within(saved?.h, CHAT_SIZE.h, MIN_CHAT_SIZE.h, MAX_CHAT_SIZE.h),
});

/** Muda as conversas de `ids`. As de `shown` (na tela) ficam sempre; das outras, só as mexidas por último. */
export function changeChats(saved: SavedChats, ids: readonly string[], change: Partial<SavedChat>, shown: ReadonlySet<string>, now: number): SavedChats {
  const next: Record<string, SavedChat> = { ...saved };
  for (const id of ids) next[id] = { ...next[id], open: next[id]?.open === true, ...change, at: now };
  const entries = Object.entries(next)
    // Fechada e no tamanho padrão é o mesmo que nunca aberta.
    .filter(([, chat]) => chat && (chat.open || chat.w !== undefined || chat.h !== undefined));
  const gone = entries.filter(([id]) => !shown.has(id)).sort(([, a], [, b]) => (b.at || 0) - (a.at || 0)).slice(KEPT);
  const dropped = new Set(gone.map(([id]) => id));
  return Object.fromEntries(entries.filter(([id]) => !dropped.has(id)));
}
