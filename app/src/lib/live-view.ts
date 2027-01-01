// Como o usuário quer ver o Canvas do Ao vivo: o arranjo, o que cada cartão mostra, as cores e as vistas salvas.
import { USER_KEY, type CommsFlowCard } from "@/lib/comms";
import { sameSize, type Grow } from "@/lib/live-chats";

export const ARRANGES = ["down", "right", "team", "state"] as const;
export type Arrange = (typeof ARRANGES)[number];
/** Os campos do cartão, na ordem de fábrica. */
export const CARD_FIELDS = ["ask", "now", "time", "cost", "diff"] as const;
export type CardField = (typeof CARD_FIELDS)[number];
export const CARD_COLORS = ["state", "agent", "team", "none"] as const;
export const CARD_LINES = ["step", "curve"] as const;
export const BACKGROUNDS = ["dots", "grid", "none"] as const;
export const HIGHLIGHTS = ["all", "diff", "cost"] as const;

export interface LiveView {
  arrange: Arrange;
  /** Todos os campos, na ordem do cartão; os de `hidden` guardam o lugar deles. */
  order: CardField[];
  hidden: CardField[];
  /** O número de mensagens, ao lado do nome. */
  messages: boolean;
  /** Quem não tem isto fica apagado. */
  highlight: (typeof HIGHLIGHTS)[number];
  color: (typeof CARD_COLORS)[number];
  lines: (typeof CARD_LINES)[number];
  background: (typeof BACKGROUNDS)[number];
  /** O que terminou agora. */
  finished: boolean;
}

export const DEFAULT_VIEW: LiveView = {
  arrange: "down", order: [...CARD_FIELDS], hidden: [], messages: true, highlight: "all", color: "state", lines: "step", background: "dots", finished: true,
};

const only = (...shown: CardField[]) => CARD_FIELDS.filter((field) => !shown.includes(field));

/** As vistas que vêm com o app. O nome delas está em `live.look.view.*`. */
export const BUILTIN_VIEWS = {
  all: DEFAULT_VIEW,
  code: { ...DEFAULT_VIEW, arrange: "team", hidden: only("ask", "diff"), highlight: "diff", color: "team", finished: false },
  costs: { ...DEFAULT_VIEW, arrange: "state", hidden: only("time", "cost"), highlight: "cost" },
  screen: { ...DEFAULT_VIEW, arrange: "right", hidden: only("now"), messages: false, finished: false },
} satisfies Record<string, LiveView>;
export type BuiltinView = keyof typeof BUILTIN_VIEWS;

export const CARD_SIZES = { small: only("now"), medium: only("ask", "now", "time"), full: [] } satisfies Record<string, CardField[]>;
export type CardSize = keyof typeof CARD_SIZES;

const sameSet = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((item) => b.includes(item));
export const cardSize = (view: LiveView) => (Object.keys(CARD_SIZES) as CardSize[]).find((size) => sameSet(CARD_SIZES[size], view.hidden)) ?? null;

export const sameView = (a: LiveView, b: LiveView) =>
  (Object.keys(DEFAULT_VIEW) as (keyof LiveView)[]).every((key) =>
    key === "hidden" ? sameSet(a.hidden, b.hidden) : key === "order" ? a.order.join() === b.order.join() : a[key] === b[key]);

export interface SavedView {
  id: string;
  name: string;
  view: LiveView;
}

/** O que fica guardado: a vista na tela, de qual ela saiu e as do usuário. */
export interface LiveViews {
  view: LiveView;
  active: string;
  saved: SavedView[];
}
export const DEFAULT_VIEWS: LiveViews = { view: DEFAULT_VIEW, active: "all", saved: [] };

const record = (value: unknown): Record<string, unknown> => (value && typeof value === "object" ? value as Record<string, unknown> : {});
const oneOf = <T extends string>(options: readonly T[], value: unknown, fallback: T): T => (options.includes(value as T) ? value as T : fallback);
const bool = (value: unknown, fallback: boolean) => (typeof value === "boolean" ? value : fallback);

/** O gravado pode ser de outra versão: o que não se entende volta ao padrão, e um campo novo entra no fim. */
export function readView(value: unknown): LiveView {
  const raw = record(value);
  const d = DEFAULT_VIEW;
  const fields = (list: unknown) => [...new Set(Array.isArray(list) ? list : [])].filter((field): field is CardField => CARD_FIELDS.includes(field as CardField));
  const order = fields(raw.order);
  return {
    arrange: oneOf(ARRANGES, raw.arrange, d.arrange),
    order: [...order, ...CARD_FIELDS.filter((field) => !order.includes(field))],
    hidden: fields(raw.hidden),
    messages: bool(raw.messages, d.messages),
    highlight: oneOf(HIGHLIGHTS, raw.highlight, d.highlight),
    color: oneOf(CARD_COLORS, raw.color, d.color),
    lines: oneOf(CARD_LINES, raw.lines, d.lines),
    background: oneOf(BACKGROUNDS, raw.background, d.background),
    finished: bool(raw.finished, d.finished),
  };
}

export function readViews(value: unknown): LiveViews {
  const raw = record(value);
  const saved = (Array.isArray(raw.saved) ? raw.saved : []).map(record)
    .flatMap(({ id, name, view }) => (typeof id === "string" && typeof name === "string" && name ? [{ id, name, view: readView(view) }] : []));
  return { view: readView(raw.view), active: typeof raw.active === "string" ? raw.active : "all", saved };
}

export const viewOf = ({ saved }: LiveViews, id: string): LiveView | null =>
  (Object.hasOwn(BUILTIN_VIEWS, id) ? BUILTIN_VIEWS[id as BuiltinView] : saved.find((other) => other.id === id)?.view) ?? null;

/** As linhas do cartão, de cima para baixo. Tempo e custo vizinhos dividem uma. */
export function fieldRows(view: Pick<LiveView, "order" | "hidden">): CardField[][] {
  const rows: CardField[][] = [];
  for (const field of view.order.filter((other) => !view.hidden.includes(other))) {
    const last = rows.at(-1);
    if ((field === "time" || field === "cost") && last?.length === 1 && (last[0] === "time" || last[0] === "cost")) last.push(field);
    else rows.push([field]);
  }
  return rows;
}

/** O nome e as bordas; sem linha nenhuma, a altura é a do cartão do usuário. */
const HEAD = 38;
/** Duas linhas de texto e o vão. */
export const TEXT_ROW = 39;
export const rowHeight = (row: readonly CardField[]) => (row[0] === "ask" || row[0] === "now" ? TEXT_ROW : row.length > 1 ? 38 : 22);
/** Com tudo à vista dá 176, a altura do cartão do Fluxo. */
export const cardHeight = (rows: readonly CardField[][]) => Math.max(48, rows.reduce((total, row) => total + rowHeight(row), HEAD));

type Spot = { x: number; y: number };
type Card = Pick<CommsFlowCard, "key" | "parent">;
type HeightOf<C> = (card: C) => number;

/**
 * O organograma deitado: cada nível é uma coluna, e cada pai fica no meio dos seus. No vão entre um cartão e o de baixo passam as
 * conversas de lado (`edge-route.ts`), até quatro por vez. `height` já conta o chat aberto; `grow` diz quanto ele alarga o cartão, e só
 * quem está abaixo dele na equipe anda para o lado.
 */
export function sidePositions<C extends Card>(cards: readonly C[], height: HeightOf<C>, column: number, gap = 44, grow: Grow = sameSize): Map<string, Spot> {
  const at = new Map<string, Spot>();
  let next = 0;
  /** Devolve o meio do cartão. */
  const place = (card: C, depth: number, push: number): number => {
    const start = next;
    const middles = cards.filter((other) => other.parent === card.key).map((child) => place(child, depth + 1, push + grow(card.key).w));
    const size = height(card);
    let middle = middles.length ? (middles[0]! + middles.at(-1)!) / 2 : next + size / 2;
    // Um pai mais alto que os filhos não invade a equipe de cima.
    middle = Math.max(middle, start + size / 2);
    at.set(card.key, { x: depth * column + push, y: middle - size / 2 });
    next = Math.max(next, middle + size / 2 + gap);
    return middle;
  };
  cards.filter((card) => card.parent === null).forEach((card) => place(card, 0, 0));
  return at;
}

export interface CardColumn<C> {
  id: string;
  cards: { card: C; indent: number }[];
}

/** Uma coluna por equipe, com quem delegou em cima. Quem trabalha sozinho divide uma (`solo`), e o que terminou agora fica na última. */
export function teamColumns<C extends Card>(cards: readonly C[], zone: readonly C[]): CardColumn<C>[] {
  const under = (key: string, indent: number): CardColumn<C>["cards"] =>
    cards.filter((card) => card.parent === key).flatMap((card) => [{ card, indent }, ...under(card.key, indent + 1)]);
  const all = cards.filter((card) => card.parent === USER_KEY).map((card) => ({ id: card.key, cards: [{ card, indent: 0 }, ...under(card.key, 1)] }));
  return [
    ...all.filter((column) => column.cards.length > 1),
    { id: "solo", cards: all.filter((column) => column.cards.length === 1).flatMap((column) => column.cards) },
    { id: "finished", cards: zone.map((card) => ({ card, indent: 0 })) },
  ].filter((column) => column.cards.length > 0);
}

export const CARD_STATES = ["you", "running", "waiting", "queued", "idle", "done"] as const;
export type CardState = (typeof CARD_STATES)[number];

/** Uma coluna por estado, só as que têm alguém. */
export function stateColumns<C extends Card>(cards: readonly C[], stateOf: (card: C) => CardState): CardColumn<C>[] {
  return CARD_STATES.map((id) => ({ id, cards: cards.filter((card) => card.key !== USER_KEY && stateOf(card) === id).map((card) => ({ card, indent: 0 })) }))
    .filter((column) => column.cards.length > 0);
}

const TITLE = 32;
// A linha desce por dentro do recuo: menos do que isto e ela dá uma volta para entrar no cartão.
const INDENT = 40;

export function columnPositions<C extends Card>(columns: readonly CardColumn<C>[], height: HeightOf<C>, width: number, gap = 16, grow: Grow = sameSize): { at: Map<string, Spot>; labels: ({ id: string } & Spot)[] } {
  const at = new Map<string, Spot>();
  let x = 0;
  const labels = columns.map(({ id, cards }) => {
    const label = { id, x, y: 0 };
    let y = TITLE;
    for (const { card, indent } of cards) {
      at.set(card.key, { x: x + indent * INDENT, y });
      y += height(card) + gap;
    }
    x += width + Math.max(...cards.map(({ card, indent }) => indent * INDENT + grow(card.key).w)) + 40;
    return label;
  });
  return { at, labels };
}
