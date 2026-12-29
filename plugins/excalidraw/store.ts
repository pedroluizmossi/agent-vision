import { mkdirSync, readFileSync, renameSync, writeFileSync, existsSync, unlinkSync } from "node:fs";
import { join } from "node:path";
import { randomBytes } from "node:crypto";

export interface BoardMeta {
  id: string;
  title: string;
  project_id: string | null;
  created_at: string;
  updated_at: string;
  element_count: number;
}

export interface ExcalidrawElement {
  id: string;
  type: "rectangle" | "ellipse" | "diamond" | "text" | "arrow" | "line" | "freedraw";
  x: number;
  y: number;
  width: number;
  height: number;
  angle: number;
  strokeColor: string;
  backgroundColor: string;
  fillStyle: string;
  strokeWidth: number;
  strokeStyle: string;
  roughness: number;
  opacity: number;
  groupIds: string[];
  frameId: string | null;
  roundness: { type: number } | null;
  seed: number;
  version: number;
  versionNonce: number;
  isDeleted: boolean;
  boundElements: unknown[] | null;
  updated: number;
  link: string | null;
  locked: boolean;
  text?: string;
  fontSize?: number;
  fontFamily?: number;
  textAlign?: string;
  verticalAlign?: string;
  points?: [number, number][];
  [key: string]: unknown;
}

export interface ExcalidrawScene {
  type: "excalidraw";
  version: 2;
  source: string;
  elements: ExcalidrawElement[];
  appState: Record<string, unknown>;
  files: Record<string, unknown>;
}

const VALID_TYPES = new Set(["rectangle", "ellipse", "diamond", "text", "arrow", "line", "freedraw"]);

function makeId(): string {
  return randomBytes(6).toString("hex");
}

/** Agora, e sempre depois de `before`: é por este instante que o editor sabe se o quadro mudou. */
function later(before: string): string {
  return new Date(Math.max(Date.now(), Date.parse(before) + 1 || 0)).toISOString();
}

function makeSeed(): number {
  return Math.floor(Math.random() * 2_000_000_000);
}

export function normalizeElement(raw: Record<string, unknown>, defaultRoughness = 1): ExcalidrawElement {
  const type = typeof raw.type === "string" && VALID_TYPES.has(raw.type)
    ? (raw.type as ExcalidrawElement["type"])
    : "rectangle";
  const now = Date.now();
  const x = typeof raw.x === "number" && Number.isFinite(raw.x) ? raw.x : 0;
  const y = typeof raw.y === "number" && Number.isFinite(raw.y) ? raw.y : 0;
  const text = typeof raw.text === "string" ? raw.text : undefined;
  const fontSize = typeof raw.fontSize === "number" && Number.isFinite(raw.fontSize) ? raw.fontSize : 18;
  const defaultW = type === "text" ? Math.max(80, (text?.length ?? 4) * fontSize * 0.6) : 180;
  const defaultH = type === "text" ? Math.max(28, (text?.split("\n").length ?? 1) * fontSize * 1.35) : 90;
  const width = typeof raw.width === "number" && Number.isFinite(raw.width) ? raw.width : defaultW;
  const height = typeof raw.height === "number" && Number.isFinite(raw.height) ? raw.height : defaultH;
  let points = Array.isArray(raw.points) ? (raw.points as [number, number][]) : undefined;
  if ((type === "arrow" || type === "line") && (!points || points.length < 2)) {
    points = [[0, 0], [width || 140, height || 0]];
  }
  return {
    ...raw,
    id: typeof raw.id === "string" && raw.id.trim() ? raw.id.trim().slice(0, 64) : makeId(),
    type,
    x,
    y,
    width,
    height,
    angle: typeof raw.angle === "number" ? raw.angle : 0,
    strokeColor: typeof raw.strokeColor === "string" ? raw.strokeColor : "#1e1e1e",
    backgroundColor: typeof raw.backgroundColor === "string" ? raw.backgroundColor : "transparent",
    fillStyle: typeof raw.fillStyle === "string" ? raw.fillStyle : "solid",
    strokeWidth: typeof raw.strokeWidth === "number" ? raw.strokeWidth : 2,
    strokeStyle: typeof raw.strokeStyle === "string" ? raw.strokeStyle : "solid",
    roughness: typeof raw.roughness === "number" ? raw.roughness : defaultRoughness,
    opacity: typeof raw.opacity === "number" ? raw.opacity : 100,
    groupIds: Array.isArray(raw.groupIds) ? (raw.groupIds as string[]) : [],
    frameId: typeof raw.frameId === "string" ? raw.frameId : null,
    roundness: raw.roundness !== undefined ? (raw.roundness as { type: number } | null) : (type === "rectangle" ? { type: 3 } : null),
    seed: typeof raw.seed === "number" ? raw.seed : makeSeed(),
    version: typeof raw.version === "number" ? raw.version : 1,
    versionNonce: typeof raw.versionNonce === "number" ? raw.versionNonce : makeSeed(),
    isDeleted: raw.isDeleted === true,
    boundElements: Array.isArray(raw.boundElements) ? raw.boundElements : null,
    updated: now,
    link: typeof raw.link === "string" ? raw.link : null,
    locked: raw.locked === true,
    ...(text !== undefined ? { text, fontSize, fontFamily: typeof raw.fontFamily === "number" ? raw.fontFamily : 5, textAlign: typeof raw.textAlign === "string" ? raw.textAlign : "left", verticalAlign: typeof raw.verticalAlign === "string" ? raw.verticalAlign : "top" } : {}),
    // Sem estes, o Excalidraw não desenha o texto.
    ...(type === "text" ? {
      text: text ?? "",
      originalText: typeof raw.originalText === "string" && raw.text === undefined ? raw.originalText : text ?? "",
      lineHeight: typeof raw.lineHeight === "number" ? raw.lineHeight : LINE_HEIGHT,
      autoResize: raw.autoResize !== false,
      containerId: typeof raw.containerId === "string" ? raw.containerId : null,
      fontSize,
      fontFamily: typeof raw.fontFamily === "number" ? raw.fontFamily : 5,
    } : {}),
    ...(points !== undefined ? { points } : {}),
  };
}

const LINE_HEIGHT = 1.25;
const CONTAINERS = new Set(["rectangle", "ellipse", "diamond", "arrow"]);

/**
 * O agent escreve o rótulo na própria forma (`text` num retângulo). No Excalidraw ele é outro elemento, preso à forma: cria-o,
 * ou atualiza o que já existe.
 */
export function bindLabels(elements: ExcalidrawElement[], defaultRoughness = 1): ExcalidrawElement[] {
  const byId = new Map(elements.map((e) => [e.id, e]));
  for (const shape of elements) {
    if (!CONTAINERS.has(shape.type) || typeof shape.text !== "string") continue;
    const { text, fontSize = 18, fontFamily: _family, textAlign: _align, verticalAlign: _vertical, ...plain } = shape;
    const bound = (plain.boundElements ?? []) as { id: string; type: string }[];
    const label = bound.map((b) => byId.get(b.id)).find((e) => e?.type === "text");
    const id = label?.id ?? makeId();
    const lines = text.split("\n");
    const width = Math.max(...lines.map((line) => line.length)) * fontSize * 0.6;
    const height = lines.length * fontSize * LINE_HEIGHT;
    byId.set(shape.id, { ...plain, boundElements: label ? bound : [...bound, { id, type: "text" }] } as ExcalidrawElement);
    byId.set(id, normalizeElement({
      ...label, id, type: "text", text, fontSize, width, height, containerId: shape.id, textAlign: "center", verticalAlign: "middle",
      x: shape.x + (shape.width - width) / 2, y: shape.y + (shape.height - height) / 2,
      strokeColor: label?.strokeColor ?? shape.strokeColor, isDeleted: !text || shape.isDeleted, version: (label?.version ?? 0) + 1, versionNonce: undefined,
    }, defaultRoughness));
  }
  return [...byId.values()];
}

/** Grava ao lado e troca: uma queda no meio não deixa o arquivo pela metade. */
function replaceFile(path: string, data: string | Buffer): void {
  const next = `${path}.tmp`;
  writeFileSync(next, data);
  renameSync(next, path);
}

/**
 * Junta duas edições do mesmo quadro: de cada elemento fica a versão mais nova. O que foi apagado continua na lista, marcado, e
 * por isso não volta.
 */
export function mergeElements(saved: ExcalidrawElement[], incoming: ExcalidrawElement[]): ExcalidrawElement[] {
  const merged = new Map(saved.map((e) => [e.id, e]));
  for (const element of incoming) {
    const other = merged.get(element.id);
    if (!other || element.version >= other.version) merged.set(element.id, element);
  }
  return [...merged.values()];
}

export class BoardStore {
  #dir: string;
  #boardsDir: string;
  #indexPath: string;

  constructor(dataDir: string) {
    this.#dir = dataDir;
    this.#boardsDir = join(dataDir, "boards");
    this.#indexPath = join(dataDir, "index.json");
    mkdirSync(this.#boardsDir, { recursive: true });
  }

  #readIndex(): BoardMeta[] {
    if (!existsSync(this.#indexPath)) return [];
    // Um índice ilegível é um erro: tratado como vazio, o próximo quadro criado apagaria a lista dos outros.
    const parsed: unknown = JSON.parse(readFileSync(this.#indexPath, "utf8"));
    if (!Array.isArray(parsed)) throw new Error("O índice dos quadros está ilegível.");
    return parsed as BoardMeta[];
  }

  #writeIndex(items: BoardMeta[]): void {
    replaceFile(this.#indexPath, JSON.stringify(items, null, 2));
  }

  #boardPath(id: string): string {
    if (!/^[a-zA-Z0-9_-]{1,64}$/.test(id)) throw new Error("ID de quadro inválido.");
    return join(this.#boardsDir, `${id}.excalidraw`);
  }

  #snapshotPath(id: string): string {
    if (!/^[a-zA-Z0-9_-]{1,64}$/.test(id)) throw new Error("ID de quadro inválido.");
    return join(this.#boardsDir, `${id}.png`);
  }

  saveSnapshot(id: string, pngBase64: string): number {
    if (!this.#readIndex().some((b) => b.id === id)) throw new Error(`Quadro não encontrado: ${id}`);
    const clean = pngBase64.replace(/^data:image\/png;base64,/, "").trim();
    if (!clean) throw new Error("Snapshot vazio.");
    const buf = Buffer.from(clean, "base64");
    if (buf.length === 0 || buf.length > 384 * 1024) {
      throw new Error("Snapshot PNG passou do limite de 384 KiB.");
    }
    replaceFile(this.#snapshotPath(id), buf);
    return buf.length;
  }

  getSnapshot(id: string): string | null {
    const path = this.#snapshotPath(id);
    if (!existsSync(path)) return null;
    return readFileSync(path).toString("base64");
  }

  list(projectId?: string | null): BoardMeta[] {
    const all = this.#readIndex().sort((a, b) => b.updated_at.localeCompare(a.updated_at));
    if (!projectId) return all;
    return all.filter((b) => !b.project_id || b.project_id === projectId);
  }

  get(id: string): { meta: BoardMeta; scene: ExcalidrawScene } | null {
    const meta = this.#readIndex().find((b) => b.id === id);
    if (!meta) return null;
    const path = this.#boardPath(id);
    if (!existsSync(path)) return null;
    const scene = JSON.parse(readFileSync(path, "utf8")) as ExcalidrawScene;
    return { meta, scene };
  }

  create(
    title: string,
    elements: Record<string, unknown>[] = [],
    projectId: string | null = null,
    defaultRoughness = 1,
  ): { meta: BoardMeta; scene: ExcalidrawScene } {
    const id = makeId();
    const now = new Date().toISOString();
    const normalized = bindLabels(elements.map((e) => normalizeElement(e, defaultRoughness)), defaultRoughness);
    const scene: ExcalidrawScene = {
      type: "excalidraw",
      version: 2,
      source: "agent-vision-excalidraw",
      elements: normalized,
      appState: { viewBackgroundColor: "transparent", gridSize: 20 },
      files: {},
    };
    const meta: BoardMeta = {
      id,
      title: title.trim().slice(0, 120) || "Quadro sem título",
      project_id: projectId,
      created_at: now,
      updated_at: now,
      element_count: normalized.filter((e) => !e.isDeleted).length,
    };
    const index = this.#readIndex();
    replaceFile(this.#boardPath(id), JSON.stringify(scene, null, 2));
    index.push(meta);
    this.#writeIndex(index);
    return { meta, scene };
  }

  /** `base`: o `updated_at` da cena que o editor tinha aberta. Se o quadro mudou desde então, as duas edições se juntam. */
  saveScene(id: string, sceneInput: Partial<ExcalidrawScene>, title?: string, base?: string): { meta: BoardMeta; scene: ExcalidrawScene; merged: boolean } {
    const index = this.#readIndex();
    const idx = index.findIndex((b) => b.id === id);
    if (idx === -1) throw new Error(`Quadro não encontrado: ${id}`);
    const existing = this.get(id)?.scene;
    const incoming = Array.isArray(sceneInput.elements)
      ? sceneInput.elements.map((e) => normalizeElement(e as Record<string, unknown>))
      : existing?.elements ?? [];
    const merged = base !== undefined && base !== index[idx].updated_at;
    const elements = merged ? mergeElements(existing?.elements ?? [], incoming) : incoming;
    const scene: ExcalidrawScene = {
      type: "excalidraw",
      version: 2,
      source: "agent-vision-excalidraw",
      elements,
      appState: { ...(existing?.appState ?? {}), ...(sceneInput.appState ?? {}) },
      files: { ...(existing?.files ?? {}), ...(sceneInput.files ?? {}) },
    };
    replaceFile(this.#boardPath(id), JSON.stringify(scene, null, 2));
    const updated: BoardMeta = {
      ...index[idx],
      ...(title !== undefined && title.trim() ? { title: title.trim().slice(0, 120) } : {}),
      updated_at: later(index[idx].updated_at),
      element_count: elements.filter((e) => !e.isDeleted).length,
    };
    index[idx] = updated;
    this.#writeIndex(index);
    return { meta: updated, scene, merged };
  }

  updateElements(
    id: string,
    ops: { add?: Record<string, unknown>[]; update?: Record<string, unknown>[]; remove?: string[] },
    defaultRoughness = 1,
  ): { meta: BoardMeta; scene: ExcalidrawScene } {
    const found = this.get(id);
    if (!found) throw new Error(`Quadro não encontrado: ${id}`);
    const removeSet = new Set(ops.remove ?? []);
    // Marcado como apagado, e não tirado: o editor aberto ainda tem o elemento e o traria de volta.
    let elements = found.scene.elements.map((e) => removeSet.has(e.id) && !e.isDeleted ? { ...e, isDeleted: true, version: e.version + 1 } : e);
    if (ops.update?.length) {
      const byId = new Map(elements.map((e) => [e.id, e]));
      for (const patch of ops.update) {
        if (typeof patch.id !== "string") continue;
        const prev = byId.get(patch.id);
        if (!prev) continue;
        const next = normalizeElement({ ...prev, ...patch, version: prev.version + 1, versionNonce: undefined }, defaultRoughness);
        byId.set(patch.id, next);
      }
      elements = [...byId.values()];
    }
    if (ops.add?.length) {
      for (const item of ops.add) {
        elements.push(normalizeElement(item, defaultRoughness));
      }
    }
    return this.saveScene(id, { elements: bindLabels(elements, defaultRoughness) });
  }

  rename(id: string, title: string): BoardMeta {
    const index = this.#readIndex();
    const idx = index.findIndex((b) => b.id === id);
    if (idx === -1) throw new Error(`Quadro não encontrado: ${id}`);
    index[idx] = {
      ...index[idx],
      // Sem mexer em `updated_at`, que diz se o desenho mudou.
      title: title.trim().slice(0, 120) || index[idx].title,
    };
    this.#writeIndex(index);
    return index[idx];
  }

  delete(id: string): boolean {
    const index = this.#readIndex();
    const next = index.filter((b) => b.id !== id);
    if (next.length === index.length) return false;
    this.#writeIndex(next);
    const path = this.#boardPath(id);
    if (existsSync(path)) unlinkSync(path);
    const snap = this.#snapshotPath(id);
    if (existsSync(snap)) unlinkSync(snap);
    return true;
  }
}
