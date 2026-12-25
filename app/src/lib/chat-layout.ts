/**
 * Layout da conversa (ADR 0066): cada peça do cabeçalho e do campo tem um id, os lugares que aceita e um lugar
 * padrão. A tela entrega o conteúdo de cada peça e pergunta daqui o que vai em cada lugar. Peça essencial muda de
 * lugar, mas não se esconde. As peças de plugins (`plugin.<id>/<ação>`) entram pelo mesmo caminho.
 */
import type { PluginAction } from "@/api";

export const CHAT_SLOTS = ["status", "actions", "view", "above", "tools", "send", "line"] as const;
export type ChatSlot = (typeof CHAT_SLOTS)[number];
/** Os lugares que ficam no campo: sem ele (tarefa encerrada), o que está ali volta ao cabeçalho. */
const COMPOSER_SLOTS: readonly ChatSlot[] = ["above", "tools", "send", "line"];

const HEADER: readonly ChatSlot[] = ["status", "actions", "view"];
const ANYWHERE: readonly ChatSlot[] = [...HEADER, "tools", "send", "line"];
const BOX: readonly ChatSlot[] = ["tools", "send"];
const INFO: readonly ChatSlot[] = ["line", "tools", "send"];

type Spec = { slot: ChatSlot; slots: readonly ChatSlot[]; required?: boolean };

/** Na ordem padrão dentro de cada lugar. */
const SPECS = {
  state: { slot: "status", slots: ANYWHERE },
  pin: { slot: "status", slots: ANYWHERE },
  origin: { slot: "status", slots: ANYWHERE },
  folder: { slot: "status", slots: ANYWHERE },
  mode: { slot: "status", slots: ANYWHERE },
  cost: { slot: "status", slots: ANYWHERE },
  // Os avisos e o cancelar não vão para o campo, que dá lugar ao pedido de permissão.
  alerts: { slot: "status", slots: HEADER, required: true },
  result: { slot: "status", slots: ANYWHERE },
  review: { slot: "actions", slots: ANYWHERE },
  terminal: { slot: "actions", slots: ANYWHERE },
  export: { slot: "actions", slots: ANYWHERE },
  cancel: { slot: "actions", slots: HEADER, required: true },
  close: { slot: "actions", slots: ANYWHERE },
  promote: { slot: "actions", slots: ANYWHERE },
  open: { slot: "actions", slots: ANYWHERE },
  more: { slot: "actions", slots: ANYWHERE },
  level: { slot: "view", slots: ANYWHERE },
  files: { slot: "view", slots: ANYWHERE },
  details: { slot: "view", slots: ANYWHERE },
  plan: { slot: "above", slots: ["above"] },
  // Traz os pedidos do assistente que esperam o clique do usuário.
  coordination: { slot: "above", slots: ["above"], required: true },
  queue: { slot: "above", slots: ["above"], required: true },
  activity: { slot: "above", slots: ["above"] },
  attach: { slot: "tools", slots: BOX },
  reference: { slot: "tools", slots: BOX },
  commands: { slot: "tools", slots: BOX },
  model: { slot: "send", slots: BOX },
  stop: { slot: "send", slots: BOX, required: true },
  send: { slot: "send", slots: BOX, required: true },
  agent: { slot: "line", slots: INFO },
  directory: { slot: "line", slots: INFO },
  // Diz o que o agent pode fazer com a próxima mensagem, e o atalho de alternar vale mesmo sem ela à vista.
  autonomy: { slot: "line", slots: INFO, required: true },
  answered: { slot: "line", slots: INFO },
  context: { slot: "line", slots: INFO },
} satisfies Record<string, Spec>;

export type BuiltinPiece = keyof typeof SPECS;
export type PluginPiece = `plugin.${string}`;
export type ChatPiece = BuiltinPiece | PluginPiece;
export const CHAT_PIECES = Object.keys(SPECS) as BuiltinPiece[];

/** Uma ação de plugin que pode aparecer na conversa, com o lugar que o autor sugere. */
export type PluginPieceSpec = { key: PluginPiece; slot?: PluginAction["slot"] };
const PLUGIN: Spec = { slot: "actions", slots: [...ANYWHERE, "above"] };

export interface ChatLayout {
  slots: Record<ChatSlot, ChatPiece[]>;
  hidden: ChatPiece[];
}

export const isPluginPiece = (id: unknown): id is PluginPiece =>
  typeof id === "string" && /^plugin\.[a-z][a-z0-9-]{1,31}\/[\w-]{1,64}$/.test(id);
const isPiece = (id: unknown): id is ChatPiece => (typeof id === "string" && Object.hasOwn(SPECS, id)) || isPluginPiece(id);
const specOf = (id: ChatPiece): Spec => (isPluginPiece(id) ? PLUGIN : SPECS[id as BuiltinPiece]);

export const accepts = (id: string, slot: string): boolean => isPiece(id) && specOf(id).slots.includes(slot as ChatSlot);
export const isRequired = (id: ChatPiece): boolean => specOf(id).required === true;

const emptySlots = () => Object.fromEntries(CHAT_SLOTS.map((slot) => [slot, []])) as unknown as ChatLayout["slots"];

/** Põe a peça que falta logo depois da vizinha padrão que já está no lugar; sem vizinha, no começo. */
function insertDefault(list: ChatPiece[], id: BuiltinPiece) {
  const peers = CHAT_PIECES.filter((other) => SPECS[other].slot === SPECS[id].slot);
  for (let i = peers.indexOf(id) - 1; i >= 0; i--) {
    const at = list.indexOf(peers[i]);
    if (at >= 0) return void list.splice(at + 1, 0, id);
  }
  list.unshift(id);
}

/**
 * Confere o que veio do armazenamento: sem repetidas, desconhecidas ou fora de um lugar que aceitam. Peça nova do app
 * entra no lugar padrão. A de um plugin desligado continua guardada, para voltar aonde estava.
 */
export function readChatLayout(raw: unknown): ChatLayout {
  const value = (raw ?? {}) as { slots?: Partial<Record<string, unknown>>; hidden?: unknown };
  const seen = new Set<ChatPiece>();
  const slots = emptySlots();
  for (const slot of CHAT_SLOTS) {
    const list = value.slots?.[slot];
    if (!Array.isArray(list)) continue;
    for (const id of list) {
      if (!isPiece(id) || seen.has(id) || !accepts(id, slot)) continue;
      seen.add(id);
      slots[slot].push(id);
    }
  }
  for (const id of CHAT_PIECES) if (!seen.has(id)) insertDefault(slots[SPECS[id].slot], id);
  const hidden = Array.isArray(value.hidden)
    ? [...new Set(value.hidden.filter(isPiece))].filter((id) => !isRequired(id)) : [];
  return { slots, hidden };
}

export const DEFAULT_CHAT_LAYOUT = readChatLayout(null);

/** Com as peças de plugins ligados que o usuário ainda não arrumou: no lugar sugerido, antes das do app. */
export function withPlugins(layout: ChatLayout, plugins: readonly PluginPieceSpec[]): ChatLayout {
  const placed = new Set(CHAT_SLOTS.flatMap((slot) => layout.slots[slot]));
  const missing = plugins.filter((piece) => isPluginPiece(piece.key) && !placed.has(piece.key));
  if (!missing.length) return layout;
  const slots = { ...layout.slots };
  for (const slot of CHAT_SLOTS) {
    const added = missing.filter((piece) => (piece.slot ?? PLUGIN.slot) === slot).map((piece) => piece.key);
    if (added.length) slots[slot] = slot === "actions" ? [...added, ...slots[slot]] : [...slots[slot], ...added];
  }
  return { ...layout, slots };
}

/** Sem o campo na tela, o que o usuário levou para ele volta às ações do cabeçalho. */
export function withoutComposer(layout: ChatLayout): ChatLayout {
  const moved = COMPOSER_SLOTS.flatMap((slot) => layout.slots[slot]);
  const slots = { ...layout.slots, actions: [...layout.slots.actions, ...moved] };
  for (const slot of COMPOSER_SLOTS) slots[slot] = [];
  return { ...layout, slots };
}

/** As peças à vista de um lugar, na ordem. */
export const piecesAt = (layout: ChatLayout, slot: ChatSlot): ChatPiece[] =>
  layout.slots[slot].filter((id) => !layout.hidden.includes(id));

export function togglePiece(layout: ChatLayout, id: ChatPiece): ChatLayout {
  if (isRequired(id)) return layout;
  return {
    ...layout,
    hidden: layout.hidden.includes(id) ? layout.hidden.filter((other) => other !== id) : [...layout.hidden, id],
  };
}

/** A nova arrumação do editor, que só conhece as peças à mostra nele: as de plugins ausentes ficam onde estavam. */
export function rearrange(layout: ChatLayout, lists: Partial<Record<string, readonly string[]>>): ChatLayout {
  const shown = new Set(Object.values(lists).flatMap((list) => list ?? []));
  const slots = Object.fromEntries(CHAT_SLOTS.map((slot) => [
    slot, [...(lists[slot] ?? []), ...layout.slots[slot].filter((id) => !shown.has(id))],
  ]));
  return readChatLayout({ slots, hidden: layout.hidden });
}

const FOCUS_HIDDEN: BuiltinPiece[] = [
  "pin", "origin", "folder", "mode", "cost", "export", "promote", "open", "level", "agent", "directory", "answered",
];
const TO_BOX: BuiltinPiece[] = ["terminal", "level", "files"];

/** Pontos de partida: escolher um troca a arrumação inteira, e as peças de plugins voltam ao lugar sugerido. */
export const CHAT_PRESETS = {
  standard: DEFAULT_CHAT_LAYOUT,
  focus: { ...DEFAULT_CHAT_LAYOUT, hidden: FOCUS_HIDDEN },
  atHand: readChatLayout({
    slots: Object.fromEntries(CHAT_SLOTS.map((slot) => {
      const kept = DEFAULT_CHAT_LAYOUT.slots[slot].filter((id) => !(TO_BOX as ChatPiece[]).includes(id));
      return [slot, slot === "tools" ? [...kept, ...TO_BOX] : kept];
    })),
  }),
} satisfies Record<string, ChatLayout>;

export const sameLayout = (a: ChatLayout, b: ChatLayout): boolean =>
  CHAT_SLOTS.every((slot) => a.slots[slot].join() === b.slots[slot].join()) &&
  [...a.hidden].sort().join() === [...b.hidden].sort().join();

/** Um layout que o usuário guardou com nome. O nome identifica, sem diferenciar maiúsculas. */
export interface SavedChatLayout {
  name: string;
  layout: ChatLayout;
}
export const MAX_SAVED_LAYOUTS = 12;
export const MAX_LAYOUT_NAME = 40;

const cleanName = (name: string) => name.replace(/\s+/g, " ").trim().slice(0, MAX_LAYOUT_NAME).trim();
const sameName = (a: string, b: string) => cleanName(a).toLocaleLowerCase() === cleanName(b).toLocaleLowerCase();

export const savedNamed = (list: readonly SavedChatLayout[], name: string) => list.find((saved) => sameName(saved.name, name));

/** Guarda com o nome, no lugar do que já o usa. `null` sem nome ou com a lista cheia. */
export function saveLayout(list: readonly SavedChatLayout[], name: string, layout: ChatLayout): SavedChatLayout[] | null {
  const entry = { name: cleanName(name), layout };
  if (!entry.name) return null;
  if (savedNamed(list, name)) return list.map((saved) => (sameName(saved.name, name) ? entry : saved));
  return list.length < MAX_SAVED_LAYOUTS ? [...list, entry] : null;
}

/** Confere o que veio do armazenamento, com a mesma conferência do layout em uso. */
export function readSavedLayouts(raw: unknown): SavedChatLayout[] {
  if (!Array.isArray(raw)) return [];
  return raw.reduce<SavedChatLayout[]>((list, value: unknown) => {
    const { name, layout } = (value ?? {}) as { name?: unknown; layout?: unknown };
    if (typeof name !== "string" || savedNamed(list, name)) return list;
    return saveLayout(list, name, readChatLayout(layout)) ?? list;
  }, []);
}
