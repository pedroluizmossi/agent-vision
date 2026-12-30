/**
 * Os quadros em disco: um `.excalidraw` por quadro e um índice com os metadados.
 *
 * - **O que vem do agent** passa por `normalizeElement`: ele manda só o que importa, e o resto é completado e conferido.
 * - **O que vem do editor** é guardado como veio (imagem, frame, embed, campos novos do Excalidraw): só se confere o que a junção
 *   das edições usa, `id`, `type` e `version`.
 * - O apagado fica marcado por um dia, para uma tela aberta com a versão antiga não o trazer de volta. Depois sai do arquivo, e a
 *   imagem que nenhum elemento usa sai na mesma hora.
 */
import { mkdirSync, readFileSync, renameSync, writeFileSync, existsSync, unlinkSync } from "node:fs";
import { join } from "node:path";
import { createHash, randomBytes } from "node:crypto";
import { arrange, arrowMiddle, imageSize, takeWants, type Wants } from "./layout.ts";

export interface BoardMeta {
  id: string;
  title: string;
  project_id: string | null;
  created_at: string;
  updated_at: string;
  element_count: number;
  /** O `updated_at` da cena que a imagem PNG guardada mostra. */
  snapshot_at?: string;
}

export interface ExcalidrawElement {
  id: string;
  /** Os de `VALID_TYPES`, e o que mais o editor criar (`image`, `frame`, `embeddable`…). */
  type: string;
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

/** Os tipos que um agent cria. */
const VALID_TYPES = new Set(["rectangle", "ellipse", "diamond", "text", "arrow", "line", "freedraw", "frame"]);
const FILL_STYLES = ["solid", "hachure", "cross-hatch", "zigzag"];
const STROKE_STYLES = ["solid", "dashed", "dotted"];
/** O lado maior de uma imagem que o agent pôs sem dizer o tamanho. */
const IMAGE_SIDE = 480;
const DELETED_TTL_MS = 24 * 60 * 60 * 1000;
/** Teto de um quadro em disco, com as imagens. */
const MAX_SCENE_BYTES = 32 * 1024 * 1024;
/**
 * Um pedaço da cena a caminho do editor. O daemon descarta uma linha do plugin acima de 1 MiB, e o base64 aumenta um terço (sem
 * nada para escapar).
 */
const PART_BYTES = 512 * 1024;
/** Pedaços e tamanho de cada um numa imagem que chega do editor. */
const MAX_FILE_PARTS = 16;
const MAX_FILE_PART_CHARS = 1024 * 1024;
/** Cenas que chegam em pedaços ao mesmo tempo. A que o editor largou no meio sai quando outra precisa do lugar. */
const MAX_SCENE_UPLOADS = 4;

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

/** Os pontos que um agent mandou. Um par inválido deixaria o quadro sem abrir no editor. */
function checkPoints(raw: unknown, id: unknown): [number, number][] {
  if (Array.isArray(raw) && raw.every((p) => Array.isArray(p) && p.length >= 2 && Number.isFinite(p[0]) && Number.isFinite(p[1]))) {
    return raw as [number, number][];
  }
  throw new Error(`\`points\` inválido${typeof id === "string" ? ` em ${id}` : ""}: use uma lista de pares de números, como [[0, 0], [40, 20]].`);
}

/** Completa e confere um elemento escrito por um agent. `existing`: o elemento que ele está mudando. */
export function normalizeElement(raw: Record<string, unknown>, defaultRoughness = 1, existing?: ExcalidrawElement): ExcalidrawElement {
  // Um tipo que só o editor cria (imagem, frame) continua o mesmo.
  const type = existing && !VALID_TYPES.has(existing.type)
    ? existing.type
    : typeof raw.type === "string" && VALID_TYPES.has(raw.type) ? raw.type : "rectangle";
  const now = Date.now();
  const x = typeof raw.x === "number" && Number.isFinite(raw.x) ? raw.x : 0;
  const y = typeof raw.y === "number" && Number.isFinite(raw.y) ? raw.y : 0;
  const text = typeof raw.text === "string" ? raw.text : undefined;
  const fontSize = typeof raw.fontSize === "number" && Number.isFinite(raw.fontSize) ? raw.fontSize : 18;
  let points = raw.points === undefined || raw.points === null ? undefined : checkPoints(raw.points, raw.id);
  if (type === "freedraw" && (points?.length ?? 0) < (existing?.type === "freedraw" ? 1 : 2)) {
    throw new Error("Um elemento `freedraw` precisa de `points` com pelo menos 2 pontos.");
  }
  const span = (axis: 0 | 1) => Math.max(...points!.map((p) => p[axis])) - Math.min(...points!.map((p) => p[axis]));
  const defaultW = type === "freedraw" ? span(0) : type === "text" ? Math.max(80, (text?.length ?? 4) * fontSize * 0.6) : 180;
  const defaultH = type === "freedraw" ? span(1) : type === "text" ? Math.max(28, (text?.split("\n").length ?? 1) * fontSize * 1.35) : 90;
  const width = typeof raw.width === "number" && Number.isFinite(raw.width) ? raw.width : defaultW;
  const height = typeof raw.height === "number" && Number.isFinite(raw.height) ? raw.height : defaultH;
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
    fillStyle: FILL_STYLES.includes(raw.fillStyle as string) ? raw.fillStyle as string : "solid",
    strokeWidth: typeof raw.strokeWidth === "number" ? raw.strokeWidth : 2,
    strokeStyle: STROKE_STYLES.includes(raw.strokeStyle as string) ? raw.strokeStyle as string : "solid",
    roughness: typeof raw.roughness === "number" ? raw.roughness : defaultRoughness,
    opacity: typeof raw.opacity === "number" && Number.isFinite(raw.opacity) ? Math.min(100, Math.max(0, raw.opacity)) : 100,
    groupIds: Array.isArray(raw.groupIds) ? raw.groupIds.filter((g): g is string => typeof g === "string") : [],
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
      // `text` traz as quebras que a largura da caixa pede; `originalText`, só as que alguém escreveu.
      originalText: typeof raw.originalText === "string" ? raw.originalText : text ?? "",
      lineHeight: typeof raw.lineHeight === "number" ? raw.lineHeight : LINE_HEIGHT,
      autoResize: raw.autoResize !== false,
      containerId: typeof raw.containerId === "string" ? raw.containerId : null,
      fontSize,
      fontFamily: typeof raw.fontFamily === "number" ? raw.fontFamily : 5,
    } : {}),
    ...(points !== undefined ? { points } : {}),
    // A moldura não tem preenchimento nem traço à mão: é assim que o editor a cria.
    ...(type === "frame" ? { name: typeof raw.name === "string" ? raw.name : text ?? null, backgroundColor: "transparent", fillStyle: "solid", roughness: 0, roundness: null } : {}),
    // Sem a pressão de cada ponto, o Excalidraw precisa simulá-la.
    ...(type === "freedraw" && !Array.isArray(raw.pressures) ? { pressures: [], simulatePressure: true } : {}),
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
    const middle = shape.type === "arrow" ? arrowMiddle(shape) : [shape.x + shape.width / 2, shape.y + shape.height / 2] as const;
    byId.set(shape.id, { ...plain, boundElements: label ? bound : [...bound, { id, type: "text" }] } as ExcalidrawElement);
    byId.set(id, normalizeElement({
      ...label, id, type: "text", text, originalText: text, fontSize, width, height, containerId: shape.id, textAlign: "center", verticalAlign: "middle",
      // Agrupado ou emoldurado, o rótulo vai com a forma.
      groupIds: shape.groupIds, frameId: shape.frameId,
      x: middle[0] - width / 2, y: middle[1] - height / 2,
      strokeColor: label?.strokeColor ?? shape.strokeColor, isDeleted: !text || shape.isDeleted, version: (label?.version ?? 0) + 1, versionNonce: undefined,
    }, defaultRoughness));
  }
  return [...byId.values()];
}

const ALONG: Record<string, number> = { left: 0, top: 0, center: 0.5, middle: 0.5, right: 1, bottom: 1 };

/** O rótulo acompanha a forma que o agent moveu ou redimensionou. */
function followShape(label: ExcalidrawElement, before: ExcalidrawElement, after: ExcalidrawElement): ExcalidrawElement {
  const line = after.type === "arrow";
  const [from, to] = line ? [arrowMiddle(before), arrowMiddle(after)] : [[before.x, before.y], [after.x, after.y]];
  const dx = to[0]! - from[0]! + (line ? 0 : (after.width - before.width) * (ALONG[label.textAlign ?? "center"] ?? 0.5));
  const dy = to[1]! - from[1]! + (line ? 0 : (after.height - before.height) * (ALONG[label.verticalAlign ?? "middle"] ?? 0.5));
  return dx || dy ? touch({ ...label, x: label.x + dx, y: label.y + dy }) : label;
}

/** Uma versão nova do elemento, que vence a que o editor tem aberta. */
function touch(element: ExcalidrawElement): ExcalidrawElement {
  return { ...element, version: element.version + 1, versionNonce: makeSeed(), updated: Date.now() };
}

/** Junta a `byId` o que o agent criou e refaz setas e molduras. `wants`: o que ele pediu para os que já existiam. */
function applyWants(
  byId: Map<string, ExcalidrawElement>,
  before: Map<string, ExcalidrawElement>,
  add: Record<string, unknown>[],
  wants: Map<string, Wants>,
  patched: ReadonlySet<string>,
  defaultRoughness: number,
): ExcalidrawElement[] {
  for (const raw of add) {
    const { plain, wants: wanted } = takeWants(raw, raw.type);
    const element = normalizeElement(plain, defaultRoughness);
    byId.set(element.id, element);
    if (wanted) wants.set(element.id, wanted);
  }
  arrange(byId, before, wants, patched, touch);
  return [...byId.values()];
}

/** Um elemento do editor entra como veio. Sem `id`, `type` e `version`, não há como juntar as edições. */
function editorElement(raw: unknown): ExcalidrawElement {
  const element = raw as ExcalidrawElement | null;
  if (!element || typeof element !== "object" || typeof element.id !== "string" || !element.id
    || typeof element.type !== "string" || !Number.isFinite(element.version)) {
    throw new Error("A cena tem um elemento sem `id`, `type` ou `version`.");
  }
  return element;
}

const expired = (e: ExcalidrawElement) => e.isDeleted && typeof e.updated === "number" && e.updated < Date.now() - DELETED_TTL_MS;

function usedFiles(elements: ExcalidrawElement[]): Set<string> {
  return new Set(elements.flatMap((e) => (!e.isDeleted && typeof e.fileId === "string" ? [e.fileId] : [])));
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
  /** Imagens que ainda estão chegando do editor, em pedaços. */
  #uploads = new Map<string, string[]>();
  /** Cenas grandes demais para uma chamada, em pedaços de base64. */
  #scenes = new Map<string, string[]>();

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

  #writeScene(id: string, scene: ExcalidrawScene): void {
    const data = Buffer.from(JSON.stringify(scene));
    if (data.length > MAX_SCENE_BYTES) {
      throw new Error(`O quadro passou do limite de ${MAX_SCENE_BYTES / 1024 / 1024} MiB. Apague alguma imagem para salvar.`);
    }
    replaceFile(this.#boardPath(id), data);
  }

  /** `updatedAt`: o `updated_at` da cena desenhada na imagem. */
  saveSnapshot(id: string, pngBase64: string, updatedAt = ""): number {
    const index = this.#readIndex();
    const meta = index.find((b) => b.id === id);
    if (!meta) throw new Error(`Quadro não encontrado: ${id}`);
    const clean = pngBase64.replace(/^data:image\/png;base64,/, "").trim();
    if (!clean) throw new Error("Snapshot vazio.");
    const buf = Buffer.from(clean, "base64");
    if (buf.length === 0 || buf.length > 384 * 1024) {
      throw new Error("Snapshot PNG passou do limite de 384 KiB.");
    }
    // Duas telas do mesmo quadro: a atrasada não troca a imagem nova pela dela.
    if (updatedAt < (meta.snapshot_at ?? "")) return 0;
    replaceFile(this.#snapshotPath(id), buf);
    meta.snapshot_at = updatedAt;
    this.#writeIndex(index);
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

  /** Um pedaço da cena, em base64. `rev` muda com o conteúdo: pedaços de revisões diferentes não se juntam. */
  scenePart(id: string, part: number): { meta: BoardMeta; rev: string; part: number; parts: number; data: string } | null {
    const meta = this.#readIndex().find((b) => b.id === id);
    const path = this.#boardPath(id);
    if (!meta || !existsSync(path)) return null;
    const data = readFileSync(path);
    const parts = Math.max(1, Math.ceil(data.length / PART_BYTES));
    if (!Number.isInteger(part) || part < 0 || part >= parts) throw new Error("Pedaço da cena inválido.");
    const rev = createHash("sha1").update(data).digest("hex");
    return { meta, rev, part, parts, data: data.subarray(part * PART_BYTES, (part + 1) * PART_BYTES).toString("base64") };
  }

  /** Recebe um pedaço de uma imagem do quadro (o `dataURL`), e a guarda quando chega o último. */
  saveFilePart(id: string, file: { id: string; mimeType: string; created?: number }, part: number, parts: number, data: string): boolean {
    if (!/^[a-zA-Z0-9_-]{1,64}$/.test(file.id) || file.id === "__proto__") throw new Error("ID de imagem inválido.");
    if (!file.mimeType.startsWith("image/")) throw new Error("O arquivo não é uma imagem.");
    if (!Number.isInteger(parts) || parts < 1 || parts > MAX_FILE_PARTS || data.length > MAX_FILE_PART_CHARS) {
      throw new Error("A imagem é grande demais para o quadro.");
    }
    const key = `${id}/${file.id}`;
    const chunks = part === 0 ? [] : this.#uploads.get(key);
    if (!chunks || chunks.length !== part || part >= parts) throw new Error("Os pedaços da imagem chegaram fora de ordem.");
    chunks.push(data);
    if (chunks.length < parts) {
      this.#uploads.set(key, chunks);
      return false;
    }
    this.#uploads.delete(key);
    const scene = this.get(id)?.scene;
    if (!scene) throw new Error(`Quadro não encontrado: ${id}`);
    const dataURL = chunks.join("");
    if (!dataURL.startsWith("data:image/")) throw new Error("O arquivo não é uma imagem.");
    scene.files[file.id] = { id: file.id, mimeType: file.mimeType, dataURL, created: file.created ?? Date.now() };
    this.#writeScene(id, scene);
    return true;
  }

  /**
   * Recebe um pedaço de uma cena que não cabe numa chamada. `upload` é de uma gravação só: duas telas do mesmo quadro não misturam
   * os pedaços. Quem grava é `saveScene`, com o que `takeScene` devolve.
   */
  saveScenePart(id: string, upload: string, part: number, data: string): void {
    if (!/^[a-zA-Z0-9_-]{1,64}$/.test(upload)) throw new Error("Envio da cena inválido.");
    const key = `${id}/${upload}`;
    const chunks = part === 0 ? [] : this.#scenes.get(key);
    if (!chunks || chunks.length !== part) throw new Error("Os pedaços da cena chegaram fora de ordem.");
    // O base64 ocupa um terço a mais que a cena.
    if (data.length > MAX_FILE_PART_CHARS || (chunks.length + 1) * MAX_FILE_PART_CHARS > MAX_SCENE_BYTES * 4 / 3 + MAX_FILE_PART_CHARS) {
      this.#scenes.delete(key);
      throw new Error("O desenho é grande demais para o quadro.");
    }
    chunks.push(data);
    this.#scenes.set(key, chunks);
    if (this.#scenes.size > MAX_SCENE_UPLOADS) this.#scenes.delete(this.#scenes.keys().next().value!);
  }

  /** A cena que chegou em `parts` pedaços. Ela sai da espera, também se estiver incompleta. */
  takeScene(id: string, upload: string, parts: number): Partial<ExcalidrawScene> {
    const key = `${id}/${upload}`;
    const chunks = this.#scenes.get(key);
    this.#scenes.delete(key);
    if (!chunks || chunks.length !== parts) throw new Error("A cena chegou incompleta.");
    return JSON.parse(Buffer.concat(chunks.map((chunk) => Buffer.from(chunk, "base64"))).toString("utf8")) as Partial<ExcalidrawScene>;
  }

  create(
    title: string,
    elements: Record<string, unknown>[] = [],
    projectId: string | null = null,
    defaultRoughness = 1,
  ): { meta: BoardMeta; scene: ExcalidrawScene } {
    const id = makeId();
    const now = new Date().toISOString();
    const normalized = bindLabels(applyWants(new Map(), new Map(), elements, new Map(), new Set(), defaultRoughness), defaultRoughness);
    const scene: ExcalidrawScene = {
      type: "excalidraw",
      version: 2,
      source: "agent-vision-excalidraw",
      elements: normalized,
      appState: { viewBackgroundColor: "#ffffff", gridSize: 20 },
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
    this.#writeScene(id, scene);
    index.push(meta);
    this.#writeIndex(index);
    return { meta, scene };
  }

  /**
   * `base`: o `updated_at` da cena que o editor tinha aberta. Se o quadro mudou desde então, as duas edições se juntam.
   * `missing`: as imagens que a cena usa e que ainda não chegaram.
   */
  saveScene(id: string, sceneInput: Partial<ExcalidrawScene>, title?: string, base?: string): { meta: BoardMeta; scene: ExcalidrawScene; merged: boolean; missing: string[] } {
    const index = this.#readIndex();
    const idx = index.findIndex((b) => b.id === id);
    if (idx === -1) throw new Error(`Quadro não encontrado: ${id}`);
    const existing = this.get(id)?.scene;
    const incoming = Array.isArray(sceneInput.elements)
      ? sceneInput.elements.map(editorElement)
      : existing?.elements ?? [];
    const merged = base !== undefined && base !== index[idx].updated_at;
    const elements = (merged ? mergeElements(existing?.elements ?? [], incoming) : incoming).filter((e) => !expired(e));
    const used = usedFiles(elements);
    const files = Object.fromEntries(Object.entries({ ...existing?.files, ...sceneInput.files }).filter(([key]) => used.has(key)));
    const scene: ExcalidrawScene = {
      type: "excalidraw",
      version: 2,
      source: "agent-vision-excalidraw",
      elements,
      appState: { ...(existing?.appState ?? {}), ...(sceneInput.appState ?? {}) },
      files,
    };
    this.#writeScene(id, scene);
    const updated: BoardMeta = {
      ...index[idx],
      ...(title !== undefined && title.trim() ? { title: title.trim().slice(0, 120) } : {}),
      updated_at: later(index[idx].updated_at),
      element_count: elements.filter((e) => !e.isDeleted).length,
    };
    index[idx] = updated;
    this.#writeIndex(index);
    return { meta: updated, scene, merged, missing: [...used].filter((key) => !Object.hasOwn(files, key)) };
  }

  /** `ignored`: os ids de `update` e `remove` que não estão no quadro. */
  updateElements(
    id: string,
    ops: { add?: Record<string, unknown>[]; update?: Record<string, unknown>[]; remove?: string[] },
    defaultRoughness = 1,
  ): { meta: BoardMeta; scene: ExcalidrawScene; ignored: string[] } {
    const found = this.get(id);
    if (!found) throw new Error(`Quadro não encontrado: ${id}`);
    const byId = new Map(found.scene.elements.map((e) => [e.id, e]));
    const alive = (key: unknown) => {
      const element = typeof key === "string" ? byId.get(key) : undefined;
      return element && !element.isDeleted ? element : undefined;
    };
    const labelsOf = (key: string) => [...byId.values()].filter((e) => e.type === "text" && e.containerId === key && !e.isDeleted);
    const ignored: string[] = [];
    // Marcado como apagado, e não tirado: o editor aberto ainda tem o elemento e o traria de volta.
    for (const key of new Set(ops.remove)) {
      const element = alive(key);
      if (!element) {
        // O rótulo que saiu com a forma, na mesma chamada, não é um id errado.
        if (!byId.get(key)?.isDeleted || found.scene.elements.find((e) => e.id === key)?.isDeleted) ignored.push(String(key));
        continue;
      }
      for (const gone of [element, ...labelsOf(key)]) byId.set(gone.id, touch({ ...gone, isDeleted: true }));
    }
    const patched = new Set(ops.update?.map((patch) => patch.id));
    const wants = new Map<string, Wants>();
    for (const raw of ops.update ?? []) {
      const known = alive(raw.id);
      const { plain: patch, wants: wanted } = known ? takeWants(raw, known.type) : { plain: raw };
      if (known && wanted) wants.set(known.id, wanted);
      const prev = alive(patch.id);
      if (!prev) {
        ignored.push(String(patch.id));
        continue;
      }
      const next = normalizeElement({
        ...prev, ...patch, version: prev.version + 1, versionNonce: undefined, isDeleted: patch.isDeleted === true,
        ...(typeof patch.text === "string" && typeof patch.originalText !== "string" ? { originalText: patch.text } : {}),
      }, defaultRoughness, prev);
      byId.set(prev.id, next);
      for (const label of labelsOf(prev.id)) if (!patched.has(label.id)) byId.set(label.id, followShape(label, prev, next));
    }
    const before = new Map(found.scene.elements.map((e) => [e.id, e]));
    const elements = applyWants(byId, before, ops.add ?? [], wants, new Set([...patched].map(String)), defaultRoughness);
    // Nada mudou: gravar faria a imagem do quadro passar por antiga.
    if (!ops.add?.length && elements.every((e, i) => e === found.scene.elements[i])) return { ...found, ignored };
    return { ...this.saveScene(id, { elements: bindLabels(elements, defaultRoughness) }), ignored };
  }

  /** Põe uma imagem no quadro. Sem tamanho, vale o do arquivo, com o lado maior em `IMAGE_SIDE`; com um lado só, a proporção. */
  addImage(
    id: string,
    image: { mimeType: string; base64: string },
    place: { x?: number; y?: number; width?: number; height?: number; frameId?: string },
  ): { meta: BoardMeta; element: ExcalidrawElement } {
    const found = this.get(id);
    if (!found) throw new Error(`Quadro não encontrado: ${id}`);
    const data = Buffer.from(image.base64, "base64");
    const natural = imageSize(data, image.mimeType);
    if (!natural && !(place.width && place.height)) throw new Error("Não deu para saber o tamanho da imagem: diga `width` e `height`.");
    const { width: w, height: h } = natural ?? { width: place.width!, height: place.height! };
    const scale = place.width ? place.width / w : place.height ? place.height / h : Math.min(1, IMAGE_SIDE / Math.max(w, h));
    if (place.frameId && !found.scene.elements.some((e) => e.id === place.frameId && e.type === "frame" && !e.isDeleted)) {
      throw new Error(`Não há moldura \`${place.frameId}\` no quadro.`);
    }
    // O mesmo arquivo duas vezes ocupa espaço uma vez só.
    const fileId = createHash("sha1").update(data).digest("hex");
    const element: ExcalidrawElement = {
      ...normalizeElement({ x: place.x, y: place.y, width: place.width ?? w * scale, height: place.height ?? h * scale, frameId: place.frameId }, 0),
      type: "image", roundness: null, strokeColor: "transparent", fileId, status: "saved", scale: [1, 1], crop: null,
    };
    const file = { id: fileId, mimeType: image.mimeType, dataURL: `data:${image.mimeType};base64,${image.base64}`, created: Date.now() };
    const { meta } = this.saveScene(id, { elements: [...found.scene.elements, element], files: { [fileId]: file } });
    return { meta, element };
  }

  /** Uma cópia do quadro, com as imagens. A foto vai junto se ainda mostra o desenho. */
  duplicate(id: string, title?: string): BoardMeta {
    const found = this.get(id);
    if (!found) throw new Error(`Quadro não encontrado: ${id}`);
    const { snapshot_at, ...meta } = found.meta;
    const now = new Date().toISOString();
    const png = snapshot_at === meta.updated_at ? this.getSnapshot(id) : null;
    const name = title?.trim() || `${meta.title.slice(0, 112)} (cópia)`;
    const copy: BoardMeta = { ...meta, id: makeId(), title: name.slice(0, 120), created_at: now, updated_at: now, ...(png && { snapshot_at: now }) };
    this.#writeScene(copy.id, found.scene);
    if (png) replaceFile(this.#snapshotPath(copy.id), Buffer.from(png, "base64"));
    this.#writeIndex([...this.#readIndex(), copy]);
    return copy;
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
