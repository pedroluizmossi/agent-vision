import type { UserSettings } from "@/lib/user-settings";

export type Phase = "start" | "loading" | "permission" | "stop" | "finishing";
export type Failure = "error" | "microphone" | "empty" | "globalError" | "refineError" | "noVoice" | "busy";

interface Capture {
  language: UserSettings["voiceLanguage"];
  conversation: boolean;
  device: string;
  phase: (value: Phase) => void;
  level: (value: number) => void;
  partial: (value: string) => void;
  result: (text: string, language: string, live: boolean) => void;
  end: (error?: Failure) => void;
}

export function capture(ui: Capture) {
  let worker: Worker;
  let context: AudioContext;
  let stream: MediaStream | undefined;
  let node: AudioWorkletNode | undefined;
  let closed = false;
  let finishing = false;

  function release() {
    stream?.getTracks().forEach(track => track.stop());
    stream = undefined;
    if (context && context.state !== "closed") void context.close();
  }
  function cancel(error?: Failure) {
    if (closed) return;
    closed = true;
    release();
    worker?.terminate();
    ui.end(error);
  }
  function finish() {
    if (finishing || closed) return;
    if (!node) return cancel();
    finishing = true;
    ui.phase("finishing");
    node.port.postMessage("flush");
  }
  async function listen() {
    ui.phase("permission");
    try {
      await context.audioWorklet.addModule("/voice-pcm.js");
      if (closed) return;
      stream = await navigator.mediaDevices.getUserMedia({
        audio: { echoCancellation: true, noiseSuppression: true, deviceId: ui.device ? { exact: ui.device } : undefined },
      });
      if (closed) return release();
      stream.getAudioTracks()[0].onended = () => cancel("microphone");
      node = new AudioWorkletNode(context, "voice-pcm", { channelCount: 1, channelCountMode: "explicit" });
      node.onprocessorerror = () => cancel("microphone");
      node.port.onmessage = ({ data: pcm }) => {
        if (closed) return;
        if (pcm === null) release();
        else {
          const samples = new Float32Array(pcm);
          const power = samples.reduce((sum, n) => sum + n * n, 0);
          ui.level(Math.min(1, 1.5 * Math.sqrt(Math.sqrt(power / samples.length))));
        }
        worker.postMessage(pcm, pcm ? [pcm] : []);
      };
      await context.resume();
      if (closed) return;
      context.createMediaStreamSource(stream).connect(node).connect(context.destination);
      ui.phase("stop");
    } catch {
      cancel("microphone");
    }
  }

  try {
    context = new AudioContext({ sampleRate: 16000 });
    worker = new Worker(new URL("./tinyasr.worker.ts", import.meta.url), { type: "module" });
    worker.onerror = () => cancel("error");
    worker.onmessage = ({ data }) => {
      if (closed) return;
      switch (data.type) {
        case "ready": return listen();
        case "error": return cancel("error");
        case "partial": return ui.partial(data.text);
        case "turn":
          ui.partial("");
          if (data.text && !finishing) ui.result(data.text, data.language, true);
          return;
        case "done":
          cancel(data.text || ui.conversation ? undefined : "empty");
          if (data.text) ui.result(data.text, data.language, false);
      }
    };
    worker.postMessage({ language: ui.language, conversation: ui.conversation });
  } catch {
    cancel("error");
    return null;
  }
  return { cancel, finish };
}
