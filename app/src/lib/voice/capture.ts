import { openRecognizer, type Heard, type Recognizer, type SpeechOptions } from "./recognizer";

/** `start`: parado. O microfone grava desde o clique; o modelo carrega em paralelo (`ready`). */
export type Phase = "start" | "permission" | "recording" | "finishing";
export type Failure = "error" | "microphone" | "empty" | "silence" | "limit";

/** Sem palavra nova por este tempo, o ditado foi esquecido: para e guarda o que já ouviu. */
const FORGOTTEN_MS = 60_000;
/** Blocos de 100 ms em zero absoluto até avisar que o microfone está mudo. Um ambiente quieto ainda tem ruído. */
const DEAD_CHUNKS = 50;
const ZERO = 1 / 32_768;
/** Sem prévia, fala é o que passa bem do som de fundo: 10 dB de potência. O fundo acompanha o ambiente aos poucos. */
const ABOVE_NOISE = 10;
const NOISE_RISE = 1.01;

interface Capture {
  speech: SpeechOptions;
  /** O reconhecedor mostra o texto durante a fala. */
  previews: boolean;
  device: string;
  phase: (value: Phase) => void;
  /** O modelo carregou, e a prévia já acompanha a fala. */
  ready: () => void;
  level: (value: number) => void;
  muted: (value: boolean) => void;
  partial: (value: string) => void;
  result: (text: string) => void;
  /** `detail`: o que o reconhecedor disse da falha. */
  end: (reason?: Failure, detail?: string) => void;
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
  let recognizer: Recognizer | undefined;
  let context: AudioContext | undefined;
  let stream: MediaStream | undefined;
  let node: AudioWorkletNode | undefined;
  let forgotten: ReturnType<typeof setTimeout> | undefined;
  let closed = false;
  let finishing = false;
  let stopped: Failure | undefined;
  let heard = "";
  let dead = 0;
  let noise = Infinity;

  function release() {
    clearTimeout(forgotten);
    stream?.getTracks().forEach(track => track.stop());
    stream = undefined;
    if (context && context.state !== "closed") void context.close();
  }
  function cancel(reason?: Failure, detail?: string) {
    if (closed) return;
    closed = true;
    if (current === session) current = null;
    release();
    recognizer?.close();
    ui.end(reason, detail);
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
    noise = Math.min(noise * NOISE_RISE, power);
    if (!ui.previews && forgotten && power > noise * ABOVE_NOISE) listening();
  }
  function heed(said: Heard) {
    if (closed) return;
    switch (said.type) {
      case "ready":
        listening();
        return ui.ready();
      case "error":
        // O que a prévia já mostrava não se perde com a falha.
        if (heard) ui.result(heard);
        return cancel("error", said.message);
      case "partial":
        if (said.text !== heard) listening();
        heard = said.text;
        return ui.partial(said.text);
      case "done":
        if (said.text) ui.result(said.text);
        cancel(stopped ?? (said.limit ? "limit" : said.text ? undefined : "empty"));
    }
  }
  async function listen(audio: AudioContext, to: Recognizer) {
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
        to.send(pcm);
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
    recognizer = openRecognizer(ui.speech, heed);
    void listen(context, recognizer);
  } catch {
    cancel("error");
    return null;
  }
  return session;
}
