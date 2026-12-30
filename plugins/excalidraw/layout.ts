/**
 * O que o agent descreve por relação, e não por coordenada: a seta que liga duas formas (`from`, `to`) e a moldura em volta de
 * alguns elementos (`children`). Aqui isso vira o que o Excalidraw guarda, e se refaz quando o agent move uma das partes. O que o
 * usuário move no editor, o próprio Excalidraw ajusta.
 */
import type { ExcalidrawElement } from "./store.ts";

type Point = [number, number];
type Elements = Map<string, ExcalidrawElement>;
type Bound = { id: string; type: string };

/** O que o agent pediu para um elemento. `undefined` é "não falou nisso"; `null` em `from` ou `to` solta a ponta. */
export interface Wants {
  from?: string | null;
  to?: string | null;
  children?: string[];
  /** A moldura veio sem tamanho: ela se ajusta aos elementos de dentro. */
  fit?: boolean;
}

const BINDABLE = new Set(["rectangle", "ellipse", "diamond", "text", "image", "frame", "magicframe", "embeddable", "iframe"]);
const FRAMES = new Set(["frame", "magicframe"]);
/** Folga entre a ponta da seta e a forma. */
const GAP = 6;
const FRAME_PADDING = 24;

const round = (n: number) => Math.round(n * 100) / 100;
const center = (e: ExcalidrawElement): Point => [e.x + e.width / 2, e.y + e.height / 2];
const bindingOf = (arrow: ExcalidrawElement, end: "startBinding" | "endBinding") =>
  (arrow[end] as { elementId?: string } | null | undefined)?.elementId;
const boundTo = (arrow: ExcalidrawElement) => [bindingOf(arrow, "startBinding"), bindingOf(arrow, "endBinding")];

/** Separa do elemento o que não é campo do Excalidraw. */
export function takeWants(raw: Record<string, unknown>, type: unknown): { plain: Record<string, unknown>; wants?: Wants } {
  const { from, to, children, ...plain } = raw;
  if (from === undefined && to === undefined && children === undefined && type !== "frame") return { plain };
  const name = typeof raw.id === "string" ? ` em ${raw.id}` : "";
  if ((from !== undefined || to !== undefined) && type !== "arrow") throw new Error(`\`from\` e \`to\` só valem numa seta (\`arrow\`)${name}.`);
  if (children !== undefined && type !== "frame") throw new Error(`\`children\` só vale numa moldura (\`frame\`)${name}.`);
  for (const end of [from, to]) if (end !== undefined && end !== null && typeof end !== "string") throw new Error(`\`from\` e \`to\` são ids de formas${name}.`);
  if (children !== undefined && !(Array.isArray(children) && children.every((c) => typeof c === "string"))) throw new Error(`\`children\` é uma lista de ids${name}.`);
  return {
    plain,
    wants: {
      from: from as Wants["from"], to: to as Wants["to"], children: children as string[] | undefined,
      fit: children !== undefined && ["x", "y", "width", "height"].every((key) => raw[key] === undefined),
    },
  };
}

/** Onde a reta do centro da forma até `toward` sai dela, com a folga da ponta. */
export function edgePoint(shape: ExcalidrawElement, toward: Point): Point {
  const [cx, cy] = center(shape);
  // Um centro sobre o outro não dá direção: sai por cima.
  const same = toward[0] === cx && toward[1] === cy;
  const [dx, dy] = same ? [0, -1] : [toward[0] - cx, toward[1] - cy];
  const w = Math.max(shape.width / 2, 1);
  const h = Math.max(shape.height / 2, 1);
  const [ax, ay] = [Math.abs(dx) / w, Math.abs(dy) / h];
  const out = 1 / (shape.type === "ellipse" ? Math.hypot(ax, ay) : shape.type === "diamond" ? ax + ay : Math.max(ax, ay));
  const k = out + GAP / Math.hypot(dx, dy);
  return [cx + dx * k, cy + dy * k];
}

/** O meio do caminho da seta, onde fica o rótulo dela. */
export function arrowMiddle(arrow: ExcalidrawElement): Point {
  const points = arrow.points ?? [[0, 0]];
  const half = (axis: 0 | 1) => (Math.min(...points.map((p) => p[axis])) + Math.max(...points.map((p) => p[axis]))) / 2;
  return [arrow.x + half(0), arrow.y + half(1)];
}

/** Refaz as pontas presas de uma seta. Os pontos do meio ficam onde estavam. */
function route(arrow: ExcalidrawElement, elements: Elements): ExcalidrawElement {
  const [start, end] = boundTo(arrow).map((id) => (id ? elements.get(id) : undefined));
  // A seta em cotovelo tem um caminho que só o editor sabe traçar.
  if ((!start && !end) || arrow.elbowed === true || !arrow.points || arrow.points.length < 2) return arrow;
  const path = arrow.points.map(([x, y]): Point => [arrow.x + x, arrow.y + y]);
  const straight = path.length === 2;
  const first = start ? edgePoint(start, straight ? (end ? center(end) : path[1]!) : path[1]!) : path[0]!;
  const last = end ? edgePoint(end, straight ? (start ? center(start) : path[0]!) : path.at(-2)!) : path.at(-1)!;
  const next = [first, ...path.slice(1, -1), last];
  const points = next.map(([x, y]): Point => [round(x - first[0]), round(y - first[1])]);
  const span = (axis: 0 | 1) => round(Math.max(...points.map((p) => p[axis])) - Math.min(...points.map((p) => p[axis])));
  return { ...arrow, x: round(first[0]), y: round(first[1]), points, width: span(0), height: span(1) };
}

const moved = (a: ExcalidrawElement | undefined, b: ExcalidrawElement) => !a || a.x !== b.x || a.y !== b.y || a.width !== b.width || a.height !== b.height;

/**
 * Aplica as relações depois de uma mudança do agent. `before`: o quadro como estava. `patched`: o que ele posicionou à mão nesta
 * chamada, que não anda junto com a moldura. `touch` dá a versão nova a cada elemento que mudar aqui.
 */
export function arrange(
  elements: Elements,
  before: Elements,
  wants: Map<string, Wants>,
  patched: ReadonlySet<string>,
  touch: (element: ExcalidrawElement) => ExcalidrawElement,
): void {
  const alive = (id: string | undefined) => {
    const element = id ? elements.get(id) : undefined;
    return element && !element.isDeleted ? element : undefined;
  };
  const change = (element: ExcalidrawElement, fields: Partial<ExcalidrawElement>) => void elements.set(element.id, touch({ ...element, ...fields }));
  const all = () => [...elements.values()].filter((e) => !e.isDeleted);

  // Uma moldura que anda leva o que tem dentro, com os rótulos.
  for (const frame of all()) {
    const old = before.get(frame.id);
    if (!FRAMES.has(frame.type) || !old || (old.x === frame.x && old.y === frame.y)) continue;
    const inside = new Set(all().filter((e) => e.frameId === frame.id && !patched.has(e.id)).map((e) => e.id));
    for (const e of all()) {
      if (inside.has(e.id) || (typeof e.containerId === "string" && inside.has(e.containerId))) change(e, { x: e.x + frame.x - old.x, y: e.y + frame.y - old.y });
    }
  }

  for (const [id, { children, fit }] of wants) {
    const frame = alive(id);
    if (!frame || !children) continue;
    const inside = children.map((child) => {
      const element = alive(child);
      if (!element || FRAMES.has(element.type)) throw new Error(`A moldura ${id} não pode ter \`${child}\`: não há esse elemento no quadro, ou ele é outra moldura.`);
      return element;
    });
    const keep = new Set(children);
    for (const e of all()) {
      const owner = typeof e.containerId === "string" ? e.containerId : e.id;
      const frameId = keep.has(owner) ? id : e.frameId === id ? null : e.frameId;
      if (frameId !== e.frameId) change(e, { frameId });
    }
    if (fit && inside.length) {
      const x = Math.min(...inside.map((e) => e.x)) - FRAME_PADDING;
      const y = Math.min(...inside.map((e) => e.y)) - FRAME_PADDING;
      const width = Math.max(...inside.map((e) => e.x + e.width)) + FRAME_PADDING - x;
      const height = Math.max(...inside.map((e) => e.y + e.height)) + FRAME_PADDING - y;
      change(elements.get(id)!, { x, y, width, height });
    }
  }
  for (const e of all()) if (e.frameId && elements.get(e.frameId)?.isDeleted) change(e, { frameId: null });

  const rebound = new Set<string>();
  for (const [id, { from, to }] of wants) {
    const arrow = alive(id);
    if (!arrow || (from === undefined && to === undefined)) continue;
    const bind = (end: string | null | undefined, now: unknown) => {
      if (end === undefined) return now ?? null;
      if (end === null) return null;
      const shape = alive(end);
      if (!shape || !BINDABLE.has(shape.type)) throw new Error(`A seta ${id} não pode ligar \`${end}\`: não há essa forma no quadro.`);
      return { elementId: end, focus: 0, gap: GAP };
    };
    const next = { ...arrow, startBinding: bind(from, arrow.startBinding), endBinding: bind(to, arrow.endBinding) };
    const [a, b] = boundTo(next);
    if (a && a === b) throw new Error(`A seta ${id} liga \`${a}\` a ela mesma.`);
    change(next, {});
    rebound.add(id);
  }
  for (const arrow of all()) {
    if (arrow.type !== "arrow") continue;
    const gone = (end: "startBinding" | "endBinding") => !!bindingOf(arrow, end) && !alive(bindingOf(arrow, end));
    if (gone("startBinding") || gone("endBinding")) {
      change(arrow, { ...(gone("startBinding") && { startBinding: null }), ...(gone("endBinding") && { endBinding: null }) });
    }
  }

  // Cada forma também guarda as setas presas a ela: é por ali que o editor as leva junto.
  for (const shape of all()) {
    const bound = (shape.boundElements ?? []) as Bound[];
    const kept = bound.filter((b) => !rebound.has(b.id) || boundTo(elements.get(b.id)!).includes(shape.id));
    const added = [...rebound].filter((id) => boundTo(elements.get(id)!).includes(shape.id) && !bound.some((b) => b.id === id));
    if (added.length || kept.length !== bound.length) change(shape, { boundElements: [...kept, ...added.map((id) => ({ id, type: "arrow" }))] });
  }

  for (const arrow of all()) {
    if (arrow.type !== "arrow") continue;
    const follows = rebound.has(arrow.id) || patched.has(arrow.id) || boundTo(arrow).some((id) => id && elements.get(id) && moved(before.get(id), elements.get(id)!));
    const next = follows ? route(arrow, elements) : arrow;
    if (next === arrow || (!moved(arrow, next) && JSON.stringify(next.points) === JSON.stringify(arrow.points))) continue;
    const [from, to] = [arrowMiddle(arrow), arrowMiddle(next)];
    change(next, {});
    for (const label of all()) if (label.containerId === arrow.id) change(label, { x: label.x + to[0] - from[0], y: label.y + to[1] - from[1] });
  }
}

/** Largura e altura de uma imagem, pelo cabeçalho do arquivo; `null` se o formato não diz. */
export function imageSize(data: Buffer, mime: string): { width: number; height: number } | null {
  const size = (width: number, height: number) => (width > 0 && height > 0 ? { width, height } : null);
  if (mime === "image/png" && data.length >= 24) return size(data.readUInt32BE(16), data.readUInt32BE(20));
  if (mime === "image/gif" && data.length >= 10) return size(data.readUInt16LE(6), data.readUInt16LE(8));
  if (mime === "image/webp" && data.length >= 30) {
    const kind = data.toString("latin1", 12, 16);
    if (kind === "VP8X") return size(data.readUIntLE(24, 3) + 1, data.readUIntLE(27, 3) + 1);
    if (kind === "VP8 ") return size(data.readUInt16LE(26) & 0x3fff, data.readUInt16LE(28) & 0x3fff);
    if (kind === "VP8L") {
      const bits = data.readUInt32LE(21);
      return size((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1);
    }
  }
  if (mime === "image/jpeg") {
    for (let at = 2; at + 9 < data.length && data[at] === 0xff;) {
      const marker = data[at + 1]!;
      // Os quadros (SOF) trazem o tamanho; C4, C8 e CC são outras tabelas.
      if (marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker)) return size(data.readUInt16BE(at + 7), data.readUInt16BE(at + 5));
      at += 2 + data.readUInt16BE(at + 2);
    }
  }
  if (mime === "image/svg+xml") {
    const tag = /<svg\b[^>]*>/i.exec(data.toString("utf8", 0, 16 * 1024))?.[0] ?? "";
    const [w, h] = ["width", "height"].map((name) => Number(new RegExp(`\\s${name}=["']([\\d.]+)(?:px)?["']`).exec(tag)?.[1]));
    const box = /viewBox=["']\s*[-\d.]+[\s,]+[-\d.]+[\s,]+([\d.]+)[\s,]+([\d.]+)/.exec(tag);
    return (w && h && size(w, h)) || (box && size(Number(box[1]), Number(box[2]))) || null;
  }
  return null;
}
