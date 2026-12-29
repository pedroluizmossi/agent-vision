import { mkdirSync, readFileSync, writeFileSync, existsSync, unlinkSync } from "node:fs";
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
    ...(text !== undefined ? { text, fontSize, fontFamily: typeof raw.fontFamily === "number" ? raw.fontFamily : 1, textAlign: typeof raw.textAlign === "string" ? raw.textAlign : "left", verticalAlign: typeof raw.verticalAlign === "string" ? raw.verticalAlign : "top" } : {}),
    ...(points !== undefined ? { points } : {}),
  };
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
    try {
      const parsed = JSON.parse(readFileSync(this.#indexPath, "utf8"));
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  }

  #writeIndex(items: BoardMeta[]): void {
    writeFileSync(this.#indexPath, JSON.stringify(items, null, 2), "utf8");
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
    const clean = pngBase64.replace(/^data:image\/png;base64,/, "").trim();
    if (!clean) throw new Error("Snapshot vazio.");
    const buf = Buffer.from(clean, "base64");
    if (buf.length === 0 || buf.length > 384 * 1024) {
      throw new Error("Snapshot PNG passou do limite de 384 KiB.");
    }
    writeFileSync(this.#snapshotPath(id), buf);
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
    const normalized = elements.map((e) => normalizeElement(e, defaultRoughness));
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
    writeFileSync(this.#boardPath(id), JSON.stringify(scene, null, 2), "utf8");
    const index = this.#readIndex();
    index.push(meta);
    this.#writeIndex(index);
    return { meta, scene };
  }

  saveScene(id: string, sceneInput: Partial<ExcalidrawScene>, title?: string): { meta: BoardMeta; scene: ExcalidrawScene } {
    const index = this.#readIndex();
    const idx = index.findIndex((b) => b.id === id);
    if (idx === -1) throw new Error(`Quadro não encontrado: ${id}`);
    const existing = this.get(id)?.scene;
    const elements = Array.isArray(sceneInput.elements)
      ? sceneInput.elements.map((e) => normalizeElement(e as Record<string, unknown>))
      : existing?.elements ?? [];
    const scene: ExcalidrawScene = {
      type: "excalidraw",
      version: 2,
      source: "agent-vision-excalidraw",
      elements,
      appState: { ...(existing?.appState ?? {}), ...(sceneInput.appState ?? {}) },
      files: { ...(existing?.files ?? {}), ...(sceneInput.files ?? {}) },
    };
    writeFileSync(this.#boardPath(id), JSON.stringify(scene, null, 2), "utf8");
    const updated: BoardMeta = {
      ...index[idx],
      ...(title !== undefined && title.trim() ? { title: title.trim().slice(0, 120) } : {}),
      updated_at: new Date().toISOString(),
      element_count: elements.filter((e) => !e.isDeleted).length,
    };
    index[idx] = updated;
    this.#writeIndex(index);
    return { meta: updated, scene };
  }

  updateElements(
    id: string,
    ops: { add?: Record<string, unknown>[]; update?: Record<string, unknown>[]; remove?: string[] },
    defaultRoughness = 1,
  ): { meta: BoardMeta; scene: ExcalidrawScene } {
    const found = this.get(id);
    if (!found) throw new Error(`Quadro não encontrado: ${id}`);
    const removeSet = new Set(ops.remove ?? []);
    let elements = found.scene.elements.filter((e) => !removeSet.has(e.id));
    if (ops.update?.length) {
      const byId = new Map(elements.map((e) => [e.id, e]));
      for (const patch of ops.update) {
        if (typeof patch.id !== "string") continue;
        const prev = byId.get(patch.id);
        if (!prev) continue;
        const next = normalizeElement({ ...prev, ...patch, version: prev.version + 1 }, defaultRoughness);
        byId.set(patch.id, next);
      }
      elements = [...byId.values()];
    }
    if (ops.add?.length) {
      for (const item of ops.add) {
        elements.push(normalizeElement(item, defaultRoughness));
      }
    }
    return this.saveScene(id, { elements });
  }

  rename(id: string, title: string): BoardMeta {
    const index = this.#readIndex();
    const idx = index.findIndex((b) => b.id === id);
    if (idx === -1) throw new Error(`Quadro não encontrado: ${id}`);
    index[idx] = {
      ...index[idx],
      title: title.trim().slice(0, 120) || index[idx].title,
      updated_at: new Date().toISOString(),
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
