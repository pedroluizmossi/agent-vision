/**
 * Abrir, gravar e recarregar o quadro da tela, sem perder nada quando o usuário e os agents mexem juntos. Não conhece o React nem
 * o Excalidraw: `tests/session.test.ts` roda direto no Node.
 *
 * - **Uma gravação por vez.** O que o usuário desenha enquanto uma está em curso espera a próxima.
 * - **A base só avança quando a tela tem tudo o que foi gravado.** Se a gravação juntou a edição de um agent, ela fica parada (e as
 *   seguintes também se juntam) até o quadro ser relido.
 * - **Uma cena lida só vai para a tela se nada foi desenhado durante a leitura**, e nunca no meio de um traço (`idle`).
 * - Uma gravação que falhou continua pendente, e o quadro não é trocado nem relido por cima dela.
 */

export interface BoardMeta {
  id: string;
  title: string;
  element_count: number;
  updated_at: string;
  snapshot_at?: string;
}

export interface SaveReply {
  meta: BoardMeta;
  merged: boolean;
}

export interface SessionDeps<Data extends { meta: BoardMeta }, Scene> {
  load(id: string): Promise<Data>;
  save(id: string, base: string, scene: Scene): Promise<SaveReply>;
  /** Põe a cena na tela. `same`: é o quadro que já estava nela. */
  show(data: Data, same: boolean): void;
  /** Resolve quando o usuário não está no meio de um traço nem de um texto. */
  idle(): Promise<void>;
  /** O quadro foi apagado por outra pessoa ou agent. */
  onGone(id: string): void;
  onStatus(status: "loading" | "ready" | "pending" | "saving" | "saved", meta?: BoardMeta): void;
  onError(error: unknown, doing: "load" | "save"): void;
}

export const isGone = (error: unknown) => error instanceof Error && error.message.includes("Quadro não encontrado");

/** Sinaliza que a troca de quadro parou porque o atual ainda não foi gravado. */
export class UnsavedError extends Error {}

export class BoardSession<Data extends { meta: BoardMeta }, Scene> {
  #deps: SessionDeps<Data, Scene>;
  #delay: number;
  #current: { id: string; updatedAt: string } | null = null;
  #pending: { id: string; scene: Scene } | null = null;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #running: Promise<boolean> | null = null;
  /** A tela não tem o que um agent mudou. */
  #stale = false;
  #opening = 0;
  #seq = 0;
  #edits = 0;

  constructor(deps: SessionDeps<Data, Scene>, delay = 600) {
    this.#deps = deps;
    this.#delay = delay;
  }

  /** O quadro na tela, na versão que ela mostra. */
  get current(): { id: string; updatedAt: string } | null {
    return this.#current;
  }

  /** Há desenho por gravar, ou a tela está atrás do que foi gravado. */
  get dirty(): boolean {
    return !!this.#pending || !!this.#running || this.#stale;
  }

  /** O usuário mudou o desenho. */
  edit(scene: Scene): void {
    if (!this.#current) return;
    this.#edits++;
    this.#pending = { id: this.#current.id, scene };
    this.#deps.onStatus("pending");
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.flush(), this.#delay);
  }

  /** Grava já o que está pendente e espera a gravação em curso. `false`: alguma coisa não foi gravada. */
  flush(): Promise<boolean> {
    clearTimeout(this.#timer);
    this.#running ??= this.#drain().finally(() => {
      this.#running = null;
      if (this.#stale && this.#current && !this.#pending && !this.#opening) {
        void this.open(this.#current.id).catch((error) => this.#deps.onError(error, "load"));
      }
    });
    return this.#running;
  }

  async #drain(): Promise<boolean> {
    while (this.#pending && this.#current) {
      const { id, scene } = this.#pending;
      this.#pending = null;
      this.#deps.onStatus("saving");
      try {
        const reply = await this.#deps.save(id, this.#current.updatedAt, scene);
        if (this.#current?.id === id) {
          if (reply.merged) this.#stale = true;
          else this.#current = { id, updatedAt: reply.meta.updated_at };
        }
        this.#deps.onStatus("saved", reply.meta);
      } catch (error) {
        if (isGone(error)) {
          this.forget(id);
          this.#deps.onGone(id);
          return true;
        }
        if (this.#current?.id === id) this.#pending ??= { id, scene };
        this.#deps.onError(error, "save");
        return !this.#pending;
      }
    }
    return true;
  }

  /** Põe um quadro na tela, ou relê o que já está nela. */
  async open(id: string): Promise<void> {
    const seq = ++this.#seq;
    this.#opening++;
    try {
      for (;;) {
        // O que o usuário acabou de desenhar entra antes de a cena ser lida.
        if (!(await this.flush())) throw new UnsavedError();
        if (seq !== this.#seq) return;
        this.#deps.onStatus("loading");
        const edits = this.#edits;
        const data = await this.#deps.load(id);
        await this.#deps.idle();
        if (seq !== this.#seq) return;
        // Desenhou durante a leitura: a cena lida já é velha.
        if (edits !== this.#edits) continue;
        const same = this.#current?.id === id;
        this.#current = { id, updatedAt: data.meta.updated_at };
        this.#stale = false;
        this.#deps.show(data, same);
        this.#deps.onStatus("ready", data.meta);
        return;
      }
    } finally {
      this.#opening--;
    }
  }

  /**
   * Um agent terminou uma chamada sobre `meta`. Só o quadro da tela é relido, e só se mudou: uma leitura de outra tarefa não tira o
   * usuário do que ele está desenhando.
   */
  async touched(meta: { id: string; updated_at?: string }): Promise<void> {
    const current = this.#current;
    if (current?.id !== meta.id || (meta.updated_at && meta.updated_at <= current.updatedAt)) return;
    await this.open(meta.id);
  }

  /** O quadro não existe mais: o que havia por gravar não tem para onde ir. */
  forget(id: string): void {
    if (this.#current?.id !== id) return;
    clearTimeout(this.#timer);
    this.#current = null;
    this.#pending = null;
    this.#stale = false;
  }
}

interface ScenePart {
  rev: string;
  parts: number;
  data: string;
}

/** Junta os pedaços do `load_scene`. Se o quadro muda no meio, recomeça. */
export async function loadScene<Part extends ScenePart>(read: (part: number) => Promise<Part>): Promise<{ first: Part; scene: unknown }> {
  for (let attempt = 0; attempt < 5; attempt++) {
    const all = [await read(0)];
    while (all.length < all[0].parts) {
      const next = await read(all.length).catch((error) => {
        // O quadro pode ter encolhido, e o pedaço não existe mais.
        if (isGone(error)) throw error;
        return null;
      });
      if (next?.rev !== all[0].rev) break;
      all.push(next);
    }
    if (all.length < all[0].parts) continue;
    const chunks = all.map((part) => Uint8Array.from(atob(part.data), (c) => c.charCodeAt(0)));
    const bytes = new Uint8Array(chunks.reduce((total, chunk) => total + chunk.length, 0));
    let at = 0;
    for (const chunk of chunks) {
      bytes.set(chunk, at);
      at += chunk.length;
    }
    return { first: all[0], scene: JSON.parse(new TextDecoder().decode(bytes)) };
  }
  throw new Error("O quadro não parou de mudar durante a leitura.");
}

/** O corpo de uma chamada da interface vai até 2 MB: uma imagem maior segue em pedaços. */
export const FILE_PART_CHARS = 1024 * 1024;
/** Até aqui a cena sem as imagens vai numa chamada só, com folga para o resto dela. */
export const ONE_CALL_BYTES = 1_900_000;
/** Múltiplo de 3: cada pedaço é um base64 completo, de até 1 MiB. */
const SCENE_PART_BYTES = 768 * 1024;

/** A cena em pedaços de base64, para `save_scene_part`. */
export function sceneParts(bytes: Uint8Array): string[] {
  const parts: string[] = [];
  for (let at = 0; at < bytes.length; at += SCENE_PART_BYTES) {
    const part = bytes.subarray(at, at + SCENE_PART_BYTES);
    let binary = "";
    // De uma vez só, os argumentos estouram a pilha.
    for (let i = 0; i < part.length; i += 0x8000) binary += String.fromCharCode(...part.subarray(i, i + 0x8000));
    parts.push(btoa(binary));
  }
  return parts;
}

export function fileParts(dataURL: string, size = FILE_PART_CHARS): string[] {
  const parts: string[] = [];
  for (let at = 0; at < dataURL.length; at += size) parts.push(dataURL.slice(at, at + size));
  return parts;
}
