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

type Engine = { memory: WebAssembly.Memory } & Record<`tinyasr_${string}`, (...args: number[]) => number>;

async function load() {
  const [wasm, model, vad] = await Promise.all([
    asset("web/tinyasr.wasm", "feaf674f85b66ff80243397f3c10f103d5eef92ffae277490601ea45af2eb0e7"),
    asset("models/en-es-it-pt.tzf.gz", "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20"),
    asset("models/silero_vad.onnx.gz", "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13"),
  ]);
  const { instance } = await WebAssembly.instantiate(wasm, { env: { now: () => performance.now() / 1000 } });
  const x = instance.exports as Engine;
  function copy(data: ArrayBuffer) {
    const ptr = x.tinyasr_alloc(data.byteLength);
    new Uint8Array(x.memory.buffer, ptr, data.byteLength).set(new Uint8Array(data));
    return ptr;
  }
  const err = x.tinyasr_alloc(512);
  const a = copy(model), v = copy(vad);
  const models = x.tinyasr_load(a, model.byteLength, v, vad.byteLength, err, 512);
  x.tinyasr_dealloc(a, model.byteLength);
  x.tinyasr_dealloc(v, vad.byteLength);
  if (!models) throw Error();
  const lang = copy(new TextEncoder().encode("pt\0").buffer);
  const session = x.tinyasr_session_new(models, lang, x.tinyasr_clock(), 4, 0, err, 512);
  if (!session) throw Error();

  let committed = "", preview = "";
  type Word = { text: string };
  const join = (words: Word[]) => words.map(word => word.text).join(" ");
  return (pcm: ArrayBuffer | null) => {
    let result: number;
    if (pcm) {
      const ptr = copy(pcm);
      result = x.tinyasr_session_push(session, ptr, pcm.byteLength / 4);
      x.tinyasr_dealloc(ptr, pcm.byteLength);
    } else {
      result = x.tinyasr_session_finish(session);
    }
    if (!result) throw Error();
    const bytes = new Uint8Array(x.memory.buffer, result);
    const events = JSON.parse(new TextDecoder().decode(bytes.subarray(0, bytes.indexOf(0))));
    for (const event of events) {
      if (event.type === "partial") preview = join([...event.open, ...event.tail]);
      if (event.type === "commit" || event.type === "replace") {
        committed = [event.type === "commit" ? committed : "", join(event.words)].filter(Boolean).join(" ");
        preview = "";
      }
    }
    if (!pcm || events.length) postMessage({ type: pcm ? "partial" : "done", text: [committed, pcm && preview].filter(Boolean).join(" ").trim() });
  };
}

load().then(process => {
  self.onmessage = event => process(event.data);
  postMessage({ type: "ready" });
}).catch(() => postMessage({ type: "error" }));
