import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { MicIcon, SquareIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";

type Phase = "start" | "loading" | "permission" | "stop" | "finishing";
type Failure = "error" | "microphone" | "empty";

export function VoiceInput({ insert }: { insert: (text: string) => void }) {
  const { t } = useTranslation();
  const [phase, setPhase] = useState<Phase>("start");
  const [failure, setFailure] = useState<Failure>();
  const [preview, setPreview] = useState("");
  const [seconds, setSeconds] = useState(0);
  const active = useRef<{ cancel: () => void; finish: () => void } | null>(null);
  const idle = phase === "start";
  const recording = phase === "stop";

  useEffect(() => {
    if (!failure) return;
    const timer = window.setTimeout(() => setFailure(undefined), 8000);
    return () => window.clearTimeout(timer);
  }, [failure]);

  useEffect(() => {
    function hide() {
      if (document.hidden) active.current?.cancel();
    }
    function escape(event: KeyboardEvent) {
      if (event.key === "Escape" && active.current) {
        event.stopPropagation();
        active.current.cancel();
      }
    }
    document.addEventListener("visibilitychange", hide);
    window.addEventListener("keydown", escape, true);
    return () => {
      document.removeEventListener("visibilitychange", hide);
      window.removeEventListener("keydown", escape, true);
      active.current?.cancel();
    };
  }, []);

  function start() {
    if (active.current) return;
    setFailure(undefined);
    setPreview("");
    setSeconds(0);
    setPhase("loading");
    let worker: Worker;
    let context: AudioContext;
    let stream: MediaStream | undefined;
    let node: AudioWorkletNode | undefined;
    let timer: number | undefined;
    let closed = false;
    let finishing = false;

    function release() {
      window.clearInterval(timer);
      stream?.getTracks().forEach(track => track.stop());
      if (context && context.state !== "closed") void context.close();
    }
    function close(error?: Failure) {
      if (closed) return;
      closed = true;
      active.current = null;
      release();
      worker?.terminate();
      setPhase("start");
      setFailure(error);
    }
    function finish() {
      if (!node || finishing || closed) return;
      finishing = true;
      setPhase("finishing");
      node.port.postMessage("flush");
    }
    active.current = { cancel: () => close(), finish };
    try {
      context = new AudioContext({ sampleRate: 16000 });
      worker = new Worker(new URL("../lib/voice/tinyasr.worker.ts", import.meta.url), { type: "module" });
    } catch {
      close("error");
      return;
    }
    worker.onerror = () => close("error");
    worker.onmessage = async ({ data }) => {
      if (closed) return;
      if (data.type === "error") return close("error");
      if (data.type === "partial") return setPreview(data.text);
      if (data.type === "done") {
        close(data.text ? undefined : "empty");
        if (data.text) insert(data.text);
        return;
      }
      if (data.type !== "ready") return;
      setPhase("permission");
      try {
        await context.audioWorklet.addModule("/voice-pcm.js");
        if (closed) return;
        stream = await navigator.mediaDevices.getUserMedia({ audio: true });
        if (closed) return release();
        stream.getAudioTracks()[0].onended = () => close("microphone");
        node = new AudioWorkletNode(context, "voice-pcm", { channelCount: 1, channelCountMode: "explicit" });
        node.onprocessorerror = () => close("microphone");
        node.port.onmessage = ({ data: pcm }) => {
          if (closed) return;
          if (pcm === null) release();
          worker.postMessage(pcm, pcm ? [pcm] : []);
        };
        await context.resume();
        if (closed) return;
        context.createMediaStreamSource(stream).connect(node).connect(context.destination);
        setPhase("stop");
        timer = window.setInterval(() => setSeconds(value => value + 1), 1000);
      } catch {
        close("microphone");
      }
    };
  }

  return (
    <div className="relative flex items-center">
      {(!idle || failure) && (
        <span role={failure ? "alert" : "status"} className="absolute bottom-full left-0 z-10 mb-1 w-52 rounded-md border border-line bg-muted p-2 text-xs shadow">
          {failure ? t(`voice.${failure}`) : recording ? preview.slice(-150) || t("voice.stop") : t(`voice.${phase}`)}
        </span>
      )}
      {(idle || recording) && (
        <Button type="button" title={t(`voice.${phase}`)} aria-label={t(`voice.${phase}`)}
          className="h-8 shrink-0 rounded-md px-2" onClick={() => idle ? start() : active.current?.finish()}>
          {idle ? <MicIcon aria-hidden className="size-4" /> : <>
            <SquareIcon aria-hidden className="size-3.5 fill-current text-failed" />
            <span className="text-xs tabular-nums">{Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, "0")}</span>
          </>}
        </Button>
      )}
      {!idle && <Button type="button" aria-label={t("voice.cancel")} title={t("voice.cancel")}
        className="size-8 rounded-md p-0" onClick={() => active.current?.cancel()}>
        <XIcon aria-hidden className="size-4" />
      </Button>}
    </div>
  );
}
