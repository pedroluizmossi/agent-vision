import type { UserSettings } from "@/lib/user-settings";
import type { VoiceContext, WorkerOptions } from "./tinyasr.worker";

/** `start`: parado. O microfone grava desde o clique; o modelo carrega em paralelo (`ready`). */
export type Phase = "start" | "permission" | "recording" | "finishing";
export type Failure = "error" | "microphone" | "empty" | "silence";

/** Sem palavra nova por este tempo, o ditado foi esquecido: para e guarda o que já ouviu. */
const FORGOTTEN_MS = 60_000;
/** Blocos de 100 ms em zero absoluto até avisar que o microfone está mudo. Um ambiente quieto ainda tem ruído. */
const DEAD_CHUNKS = 50;
const ZERO = 1 / 32_768;

interface Capture {
  language: UserSettings["voiceLanguage"];
  context: VoiceContext;
  device: string;
  phase: (value: Phase) => void;
  /** O modelo carregou, e a prévia já acompanha a fala. */
  ready: () => void;
  level: (value: number) => void;
  muted: (value: boolean) => void;
  partial: (value: string) => void;
  result: (text: string) => void;
  end: (reason?: Failure) => void;
}

export interface Session {
  cancel: (reason?: Failure) => void;
  finish: (reason?: Failure) => void;
}

// Um ditado por vez no app: com a tela dividida, o atalho de uma conversa para o da outra.
let current: Session | null = null;
export const activeCapture = () => current;

async function openMicrophone(device: string) {
  const audio = { echoCancellation: true, noiseSuppression: true, autoGainControl: true };
  try {
    return await navigator.mediaDevices.getUserMedia({ audio: device ? { ...audio, deviceId: { exact: device } } : audio });
  } catch (error) {
    // O microfone escolhido foi desconectado: vale o do sistema.
    if (!device || !["OverconstrainedError", "NotFoundError"].includes((error as Error)?.name)) throw error;
    return navigator.mediaDevices.getUserMedia({ audio });
  }
}

export function capture(ui: Capture): Session | null {
  if (current) return null;
  let worker: Worker | undefined;
  let context: AudioContext | undefined;
  let stream: MediaStream | undefined;
  let node: AudioWorkletNode | undefined;
  let forgotten: ReturnType<typeof setTimeout> | undefined;
  let closed = false;
  let finishing = false;
  let stopped: Failure | undefined;
  let heard = "";
  let dead = 0;

  function release() {
    clearTimeout(forgotten);
    stream?.getTracks().forEach(track => track.stop());
    stream = undefined;
    if (context && context.state !== "closed") void context.close();
  }
  function cancel(reason?: Failure) {
    if (closed) return;
    closed = true;
    if (current === session) current = null;
    release();
    worker?.terminate();
    ui.end(reason);
  }
  /** Para de gravar e espera o texto. O que o modelo ainda não leu está na fila dele. */
  function finish(reason?: Failure) {
    if (finishing || closed) return;
    if (!node) return cancel();
    finishing = true;
    stopped = reason;
    clearTimeout(forgotten);
    ui.phase("finishing");
    node.port.postMessage("flush");
  }
  function listening() {
    clearTimeout(forgotten);
    if (!finishing) forgotten = setTimeout(() => finish("silence"), FORGOTTEN_MS);
  }
  function hear(samples: Float32Array) {
    let power = 0, peak = 0;
    for (const sample of samples) {
      power += sample * sample;
      peak = Math.max(peak, Math.abs(sample));
    }
    ui.level(Math.min(1, 1.5 * Math.sqrt(Math.sqrt(power / (samples.length || 1)))));
    dead = peak > ZERO ? 0 : dead + 1;
    if (dead === 0 || dead === DEAD_CHUNKS) ui.muted(dead > 0);
  }
  async function listen(audio: AudioContext, recognizer: Worker) {
    ui.phase("permission");
    try {
      const [opened] = await Promise.all([
        openMicrophone(ui.device).then(value => {
          stream = value;
          if (closed) release();
          return value;
        }),
        audio.audioWorklet.addModule("/voice-pcm.js"),
      ]);
      if (closed) return;
      opened.getAudioTracks()[0].onended = () => finish("microphone");
      node = new AudioWorkletNode(audio, "voice-pcm", { channelCount: 1, channelCountMode: "explicit" });
      node.onprocessorerror = () => cancel("microphone");
      node.port.onmessage = ({ data: pcm }: MessageEvent<ArrayBuffer | null>) => {
        if (closed) return;
        if (pcm === null) release();
        else hear(new Float32Array(pcm));
        recognizer.postMessage(pcm, pcm ? [pcm] : []);
      };
      audio.createMediaStreamSource(opened).connect(node).connect(audio.destination);
      await audio.resume();
      if (!closed) ui.phase("recording");
    } catch {
      cancel("microphone");
    }
  }

  const session: Session = { cancel, finish };
  current = session;
  try {
    context = new AudioContext({ sampleRate: 16000 });
    worker = new Worker(new URL("./tinyasr.worker.ts", import.meta.url), { type: "module" });
    worker.onerror = () => cancel("error");
    worker.onmessage = ({ data }) => {
      if (closed) return;
      switch (data.type) {
        case "ready":
          listening();
          return ui.ready();
        case "error": return cancel("error");
        case "partial":
          if (data.text !== heard) listening();
          heard = data.text;
          return ui.partial(data.text);
        case "done":
          if (data.text) ui.result(data.text);
          cancel(stopped ?? (data.text ? undefined : "empty"));
      }
    };
    worker.postMessage({ language: ui.language, context: ui.context } satisfies WorkerOptions);
    void listen(context, worker);
  } catch {
    cancel("error");
    return null;
  }
  return session;
}
