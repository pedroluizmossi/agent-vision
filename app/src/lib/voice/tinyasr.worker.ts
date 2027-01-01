// Reconhece um ditado. Uma instância por ditado: ao terminar o worker, a memória WASM e todo o áudio são descartados.
// O áudio chega desde o clique, antes de os modelos carregarem: a fila de mensagens o guarda até lá.
// ABI de https://github.com/dkaraush/tinyasr (Apache-2.0), com Silero VAD (MIT).
const base = "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/";

const RATE = 16_000;
/** Quanta fala a detecção de idioma quer ouvir, e quanto áudio espera por ela depois da primeira palavra. */
const DETECT_SPEECH = 3 * RATE;
const DETECT_AUDIO = 6 * RATE;
/** Antes da primeira palavra, só o fim do silêncio fica: o começo da fala pode estar nele. */
const KEPT_SILENCE = RATE;

export type Language = "pt" | "en" | "es" | "it";
/** O que orienta o reconhecimento: o nome do projeto pesa mais que o vocabulário, e ele, mais que a branch. */
export type VoiceContext = { project: string; words: string; branch: string };
export type WorkerOptions = { language: Language | "auto"; context: VoiceContext };

async function asset(path: string, hash: string) {
  const url = base + path;
  const cache = await globalThis.caches?.open("av-tinyasr-v1").catch(() => undefined);
  const saved = await cache?.match(url).catch(() => undefined);
  const response = saved ?? await fetch(url, { credentials: "omit", redirect: "error", referrerPolicy: "no-referrer" });
  if (!response.ok) throw Error(path);
  const data = await response.arrayBuffer();
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", data));
  if (Array.from(digest, b => b.toString(16).padStart(2, "0")).join("") !== hash) {
    await cache?.delete(url);
    throw Error(path);
  }
  if (!saved) await cache?.put(url, new Response(data)).catch(() => undefined);
  if (!path.endsWith(".gz")) return data;
  return new Response(new Response(data).body!.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
}

// `tinylid_speech` devolve int64, que chega como BigInt.
type Engine = { memory: WebAssembly.Memory } & Record<`tiny${string}`, (...args: number[]) => number | bigint>;

/** A versão com SIMD relaxado, mais rápida e com o mesmo resultado, onde o navegador a aceita. */
async function engine() {
  const fast = await asset("web/tinyasr-relaxed.wasm", "02f5b68c069a71596817992adfdfeb1657e979b39fdb9463c48ecbef7acf1e1d");
  return WebAssembly.validate(fast) ? fast : asset("web/tinyasr.wasm", "feaf674f85b66ff80243397f3c10f103d5eef92ffae277490601ea45af2eb0e7");
}

async function load({ language, context }: WorkerOptions) {
  const [wasm, vad, latin, english, lid] = await Promise.all([
    engine(),
    asset("models/silero_vad.onnx.gz", "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13"),
    language !== "en" && asset("models/en-es-it-pt.tzf.gz", "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20"),
    (language === "en" || language === "auto") && asset("models/en-ru-uk.tzf.gz", "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53"),
    language === "auto" && asset("models/tinylid.bin.gz", "3c5a84e8ef21c8245f07a9fe1f3ea2c0bf1366b2a2db7ecc26668d491ecf8e79"),
  ]);
  const { instance } = await WebAssembly.instantiate(wasm, { env: { now: () => performance.now() / 1000 } });
  const x = instance.exports as Engine;

  /** Empresta os dados à memória do WASM durante `use`. */
  function lend<T>(data: ArrayBufferView | ArrayBuffer, use: (ptr: number, length: number) => T): T {
    const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) : new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    const ptr = Number(x.tinyasr_alloc(bytes.byteLength));
    new Uint8Array(x.memory.buffer, ptr, bytes.byteLength).set(bytes);
    try {
      return use(ptr, bytes.byteLength);
    } finally {
      x.tinyasr_dealloc(ptr, bytes.byteLength);
    }
  }
  const text = (value: string) => new TextEncoder().encode(value + "\0");
  function read(ptr: number) {
    if (!ptr) throw Error("resposta vazia");
    const bytes = new Uint8Array(x.memory.buffer, ptr);
    return new TextDecoder().decode(bytes.subarray(0, bytes.indexOf(0)));
  }
  const err = Number(x.tinyasr_alloc(512));

  function open(lang: Language) {
    const model = lang === "en" ? english : latin;
    if (!model) throw Error("modelo ausente");
    const handle = lend(model, (m, size) => lend(vad, (v, length) => Number(x.tinyasr_load(m, size, v, length, err, 512))));
    if (!handle) throw Error(read(err));
    const session = lend(text(lang), (code) => Number(x.tinyasr_session_new(handle, code, Number(x.tinyasr_clock()), 4, 0, err, 512)));
    if (!session) throw Error(read(err));
    lend(text(context.project), (project) => lend(text(context.words), (words) => lend(text(context.branch), (branch) =>
      x.tinyasr_session_set_context(session, project, words, branch, 0))));
    return session;
  }

  const detector = lid && lend(lid, (ptr, size) => Number(x.tinylid_load(ptr, size)));
  if (lid && !detector) throw Error("detector de idioma");
  if (detector && lend(vad, (ptr, size) => x.tinylid_set_vad(detector, ptr, size))) throw Error("detector de fala");

  /** Quantas amostras de fala há no áudio. */
  const spoken = (audio: Float32Array) => lend(audio, (ptr) => lend(new Float32Array(audio.length), (out) =>
    Number(x.tinylid_speech(detector as number, ptr, audio.length, out))));
  const detect = (audio: Float32Array): Language => lend(audio, (ptr) => lend(text("pt,en,es,it"), (candidates) =>
    lend(new Uint8Array(32), (out) =>
      Number(x.tinylid_detect(detector as number, ptr, audio.length, candidates, out, 32, 0)) === 1 ? read(out) as Language : "pt")));

  let session = language === "auto" ? 0 : open(language);
  let waiting = new Float32Array(0);
  let checked = 0;
  let committed = "", preview = "", told = "";

  const join = (words: { text: string }[]) => words.map(word => word.text).join(" ");
  function take(result: number | bigint) {
    for (const event of JSON.parse(read(Number(result)))) {
      if (event.type === "partial") preview = join([...event.open, ...event.tail]);
      if (event.type === "commit" || event.type === "replace") {
        committed = [event.type === "commit" ? committed : "", join(event.words)].filter(Boolean).join(" ");
        preview = "";
      }
    }
  }
  const push = (audio: Float32Array) => take(lend(audio, (ptr) => x.tinyasr_session_push(session, ptr, audio.length)));

  /** Guarda o áudio até haver fala para escolher o idioma, e então o entrega inteiro à sessão. */
  function chooseLanguage(audio: Float32Array, last: boolean) {
    const joined = new Float32Array(waiting.length + audio.length);
    joined.set(waiting);
    joined.set(audio, waiting.length);
    waiting = joined;
    checked += audio.length;
    if (!last && checked < RATE / 2) return;
    checked = 0;
    const speech = spoken(waiting);
    if (speech <= 0) {
      waiting = waiting.slice(-KEPT_SILENCE);
      return;
    }
    if (!last && speech < DETECT_SPEECH && waiting.length < DETECT_AUDIO) return;
    session = open(detect(waiting));
    push(waiting);
    waiting = new Float32Array(0);
  }

  return (pcm: ArrayBuffer | null) => {
    const audio = new Float32Array(pcm ?? new ArrayBuffer(0));
    if (!session) chooseLanguage(audio, !pcm);
    else if (audio.length) push(audio);
    if (pcm) {
      const heard = [committed, preview].filter(Boolean).join(" ");
      if (heard !== told) postMessage({ type: "partial", text: told = heard });
      return;
    }
    if (session) take(x.tinyasr_session_finish(session));
    postMessage({ type: "done", text: committed.trim() });
  };
}

self.onmessage = ({ data }: MessageEvent<WorkerOptions>) => {
  const ready = load(data);
  const failed = (error: unknown) => {
    console.error("ditado:", error);
    postMessage({ type: "error" });
  };
  self.onmessage = ({ data: pcm }: MessageEvent<ArrayBuffer | null>) => void ready.then(process => process(pcm)).catch(failed);
  ready.then(() => postMessage({ type: "ready" }), failed);
};
