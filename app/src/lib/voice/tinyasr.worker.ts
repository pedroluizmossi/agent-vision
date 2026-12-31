// Uma instância por ditado. Ao terminar o worker, a memória WASM e todo o áudio são descartados.
// ABI de https://github.com/dkaraush/tinyasr (Apache-2.0), com Silero VAD (MIT).
const base = "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/";

async function asset(path: string, hash: string) {
  const url = base + path;
  const cache = await globalThis.caches?.open("av-tinyasr-v1").catch(() => undefined);
  const saved = await cache?.match(url).catch(() => undefined);
  const response = saved ?? await fetch(url, { credentials: "omit", redirect: "error", referrerPolicy: "no-referrer" });
  if (!response.ok) throw Error();
  const data = await response.arrayBuffer();
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", data));
  if (Array.from(digest, b => b.toString(16).padStart(2, "0")).join("") !== hash) {
    await cache?.delete(url);
    throw Error();
  }
  if (!saved) await cache?.put(url, new Response(data)).catch(() => undefined);
  if (!path.endsWith(".gz")) return data;
  return new Response(new Response(data).body!.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
}

type Engine = { memory: WebAssembly.Memory } & Record<`tiny${string}`, (...args: number[]) => number>;
type Language = "pt" | "en" | "es" | "it";
type Options = { language: Language | "auto"; conversation: boolean };

async function load({ language, conversation }: Options) {
  const [wasm, vad, latin, english, lid] = await Promise.all([
    asset("web/tinyasr.wasm", "feaf674f85b66ff80243397f3c10f103d5eef92ffae277490601ea45af2eb0e7"),
    asset("models/silero_vad.onnx.gz", "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13"),
    language !== "en" && asset("models/en-es-it-pt.tzf.gz", "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20"),
    (language === "en" || language === "auto") && asset("models/en-ru-uk.tzf.gz", "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53"),
    language === "auto" && asset("models/tinylid.bin.gz", "3c5a84e8ef21c8245f07a9fe1f3ea2c0bf1366b2a2db7ecc26668d491ecf8e79"),
  ]);
  const { instance } = await WebAssembly.instantiate(wasm, { env: { now: () => performance.now() / 1000 } });
  const x = instance.exports as Engine;
  function copy(data: ArrayBuffer) {
    const ptr = x.tinyasr_alloc(data.byteLength);
    new Uint8Array(x.memory.buffer, ptr, data.byteLength).set(new Uint8Array(data));
    return ptr;
  }
  function read(ptr: number) {
    if (!ptr) throw Error();
    const bytes = new Uint8Array(x.memory.buffer, ptr);
    return new TextDecoder().decode(bytes.subarray(0, bytes.indexOf(0)));
  }
  const err = x.tinyasr_alloc(512);
  const models = new Map<boolean, number>();
  function modelFor(en: boolean) {
    const cached = models.get(en);
    if (cached) return cached;
    const model = en ? english : latin;
    if (!model) throw Error();
    const a = copy(model), v = copy(vad);
    const handle = x.tinyasr_load(a, model.byteLength, v, vad.byteLength, err, 512);
    x.tinyasr_dealloc(a, model.byteLength);
    x.tinyasr_dealloc(v, vad.byteLength);
    if (!handle) throw Error();
    models.set(en, handle);
    return handle;
  }

  // Identifica o idioma uma vez por fala, antes de reenviar o início à sessão.
  const detector = lid && x.tinylid_load(copy(lid), lid.byteLength);
  if (lid && !detector) throw Error();
  const count = detector ? x.tinylid_num_languages(detector) : 0;
  const scores = count && x.tinylid_alloc(count * 4);
  const languages = Array.from({ length: count }, (_, i) => read(x.tinylid_language(detector || 0, i)));
  function detect(samples: Float32Array): Language {
    if (!detector) throw Error();
    const ptr = x.tinylid_alloc(samples.byteLength);
    new Float32Array(x.memory.buffer, ptr, samples.length).set(samples);
    const rc = x.tinylid_predict(detector, ptr, samples.length, 16000, 0, scores);
    x.tinylid_dealloc(ptr, samples.byteLength);
    if (rc) return "pt";
    const probabilities = new Float32Array(x.memory.buffer, scores, count);
    const score = (lang: Language) => probabilities[languages.indexOf(lang)] ?? 0;
    return (["pt", "en", "es", "it"] as const).reduce((a, b) => score(a) >= score(b) ? a : b);
  }

  let session = 0, quiet = 0, voiced = 0;
  let committed = "", preview = "";
  let current: Language = "pt";
  const buffer = new Float32Array(48000);
  let used = 0;
  function start(lang: Language) {
    current = lang;
    const ptr = copy(new TextEncoder().encode(lang + "\0").buffer);
    session = x.tinyasr_session_new(modelFor(lang === "en"), ptr, x.tinyasr_clock(), 4, 0, err, 512);
    x.tinyasr_dealloc(ptr, 3);
    if (!session) throw Error();
  }

  const join = (words: { text: string }[]) => words.map(word => word.text).join(" ");
  function process(pcm: ArrayBuffer | null) {
    let result: number;
    if (pcm) {
      const ptr = copy(pcm);
      result = x.tinyasr_session_push(session, ptr, pcm.byteLength / 4);
      x.tinyasr_dealloc(ptr, pcm.byteLength);
    } else result = x.tinyasr_session_finish(session);
    const events = JSON.parse(read(result));
    for (const event of events) {
      if (event.type === "partial") preview = join([...event.open, ...event.tail]);
      if (event.type === "commit" || event.type === "replace") {
        committed = [event.type === "commit" ? committed : "", join(event.words)].filter(Boolean).join(" ");
        preview = "";
      }
    }
    if (pcm && events.length) postMessage({ type: "partial", text: [committed, preview].filter(Boolean).join(" "), language: current });
  }
  function finish(next: boolean) {
    if (session) {
      process(null);
      x.tinyasr_session_free(session);
    }
    postMessage({ type: next ? "turn" : "done", text: committed.trim(), language: current });
    session = used = quiet = voiced = 0;
    preview = committed = "";
  }
  if (language !== "auto") start(language);
  return (pcm: ArrayBuffer | null) => {
    const samples = new Float32Array(pcm ?? new ArrayBuffer(0));
    const rms = Math.sqrt(samples.reduce((sum, n) => sum + n * n, 0) / (samples.length || 1));
    if (rms > 0.009) {
      quiet = 0;
      voiced += samples.length;
    } else quiet += samples.length;
    if (!session && language === "auto") {
      if (!voiced && pcm) return;
      const take = Math.min(buffer.length - used, samples.length);
      buffer.set(samples.subarray(0, take), used);
      used += take;
      if (pcm && used < buffer.length && quiet < 14400) return;
      if (used) {
        start(detect(buffer.subarray(0, used)));
        process(buffer.slice(0, used).buffer);
      }
      if (take < samples.length) process(samples.slice(take).buffer);
    } else {
      if (!session && language !== "auto") start(language);
      if (pcm) process(pcm);
    }
    if (!pcm) finish(false);
    else if (conversation && quiet >= 24000 && (voiced || preview || committed)) finish(true);
  };
}

self.onmessage = ({ data }: MessageEvent<Options>) => {
  load(data).then(process => {
    self.onmessage = event => process(event.data);
    postMessage({ type: "ready" });
  }).catch(() => postMessage({ type: "error" }));
};
