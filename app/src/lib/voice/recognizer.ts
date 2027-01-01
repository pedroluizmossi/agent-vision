// Quem transforma a fala em texto: o TinyASR, aqui no app, ou um provedor com a capacidade `speech` (um plugin, pelo daemon).
// Os dois falam o mesmo: recebem blocos de 100 ms e o `null` do fim, e respondem `ready`, `partial` e `done` ou `error`.
// O áudio pode chegar antes do `ready`: cada um o guarda até poder ler.
import { api, type Provider } from "@/api";
import { offers } from "@/lib/providers";
import type { UserSettings } from "@/lib/user-settings";
import type { VoiceContext, WorkerOptions } from "./tinyasr.worker";

export type Heard =
  | { type: "ready" }
  | { type: "partial"; text: string }
  /** `limit`: a gravação chegou ao tamanho máximo do provedor. */
  | { type: "done"; text: string; limit?: boolean }
  | { type: "error"; message?: string };

export interface Recognizer {
  /** O bloco passa a ser de quem o recebe. */
  send: (pcm: ArrayBuffer | null) => void;
  close: () => void;
}

export interface SpeechOptions {
  /** A preferência `voiceModel`: vazia é o TinyASR, e `provedor/modelo`, um plugin. */
  model: string;
  language: UserSettings["voiceLanguage"];
  context: VoiceContext;
  project?: string;
  branch?: string;
}

/** Os modelos que os plugins ligados oferecem. */
export const speechModels = (providers: readonly Provider[]) => providers.filter(provider => offers(provider, "speech")).flatMap((provider) => {
  const { models, streaming } = provider.speech;
  const choice = { plugin: provider.label, streaming };
  if (!models.length) return [{ ...choice, value: `${provider.id}/`, label: provider.label }];
  return models.map(model => ({ ...choice, value: `${provider.id}/${model.id}`, label: `${provider.label} · ${model.label}` }));
});

export function openRecognizer(options: SpeechOptions, hear: (heard: Heard) => void): Recognizer {
  return options.model ? remote(options, hear) : local(options, hear);
}

function local({ language, context }: SpeechOptions, hear: (heard: Heard) => void): Recognizer {
  const worker = new Worker(new URL("./tinyasr.worker.ts", import.meta.url), { type: "module" });
  worker.onerror = () => hear({ type: "error" });
  worker.onmessage = ({ data }: MessageEvent<Heard>) => hear(data);
  worker.postMessage({ language, context } satisfies WorkerOptions);
  return { send: pcm => worker.postMessage(pcm, pcm ? [pcm] : []), close: () => worker.terminate() };
}

/** `GET /api/speech`: o pedido, o áudio em PCM de 16 bits e `finish`. Fechar antes do `done` é desistir. */
function remote({ model, language, context, project, branch }: SpeechOptions, hear: (heard: Heard) => void): Recognizer {
  const at = model.indexOf("/");
  const socket = new WebSocket(api.speechWsUrl(), api.wsProtocols());
  const early: (string | ArrayBuffer)[] = [JSON.stringify({
    provider: model.slice(0, at), model: model.slice(at + 1) || null, language: language === "auto" ? null : language,
    project: project ?? null, branch: branch ?? null, words: [...new Set([context.project, ...context.words.split(", ")])].filter(Boolean),
  })];
  const send = (message: string | ArrayBuffer) => {
    if (socket.readyState === WebSocket.CONNECTING) early.push(message);
    else if (socket.readyState === WebSocket.OPEN) socket.send(message);
  };
  socket.onopen = () => early.splice(0).forEach(message => socket.send(message));
  socket.onmessage = ({ data }) => hear(JSON.parse(data) as Heard);
  // Depois do `done` e do cancelamento ninguém mais escuta: aqui, a conexão caiu no meio.
  socket.onclose = () => hear({ type: "error" });
  return {
    send: pcm => send(pcm ? pcm16(new Float32Array(pcm)) : '{"type":"finish"}'),
    close: () => {
      socket.onclose = null;
      socket.close();
    },
  };
}

function pcm16(samples: Float32Array) {
  const out = new DataView(new ArrayBuffer(samples.length * 2));
  samples.forEach((sample, i) => out.setInt16(i * 2, Math.round(Math.max(-1, Math.min(1, sample)) * 32_767), true));
  return out.buffer;
}
