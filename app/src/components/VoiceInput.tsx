import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { AudioLinesIcon, CheckIcon, ChevronDownIcon, MicIcon, SparklesIcon, Volume2Icon, VolumeXIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { api, type Task } from "@/api";
import { useUserSettings } from "@/lib/settings-context";
import { capture, type Failure, type Phase } from "@/lib/voice/capture";
import { normalizeVoice, refineVoice } from "@/lib/voice/text";
import { speak, stopSpeech } from "@/lib/voice/speech";
import { useVoiceShortcut } from "@/lib/voice/shortcut";

interface Props {
  panelHost?: HTMLDivElement | null;
  insert: (text: string) => void;
  task?: Task;
  projectId?: string;
  reply?: string;
  draft?: string;
  replace?: (text: string) => void;
  send?: (text: string) => Promise<boolean>;
}

const button = "size-8 shrink-0 rounded-md border-transparent bg-transparent p-0 shadow-none";
const panel = "rounded-lg border border-line bg-bg p-3 text-xs shadow-md motion-safe:transition-all";

export function VoiceInput(props: Props) {
  const { panelHost } = props;
  const { t } = useTranslation();
  const { voiceLanguage, voiceSpeak, voiceClean, voiceGlobal, keyboardShortcuts } = useUserSettings();
  const [phase, setPhase] = useState<Phase>("start");
  const [failure, setFailure] = useState<Failure>();
  const [preview, setPreview] = useState("");
  const [seconds, setSeconds] = useState(0);
  const [levels, setLevels] = useState<number[]>([]);
  const [live, setLive] = useState(false);
  const [options, setOptions] = useState(false);
  const [devices, setDevices] = useState<MediaDeviceInfo[]>([]);
  const [device, setDevice] = useState(() => localStorage.getItem("av.voice.device") ?? "");
  const scope = "av.voice.words." + (props.projectId ?? props.task?.cwd ?? "default");
  const [words, setWords] = useState(() => localStorage.getItem(scope) ?? "");
  const [last, setLast] = useState("");
  const [refining, setRefining] = useState(false);
  const [speaking, setSpeaking] = useState(false);
  const language = useRef(voiceLanguage === "auto" ? "pt" : String(voiceLanguage));
  const active = useRef<ReturnType<typeof capture>>(null);
  const review = useRef<AbortController | null>(null);
  const current = useRef(props);
  current.current = props;
  const idle = phase === "start";
  const recording = phase === "stop";
  const previous = useRef(props.reply);
  const sending = useRef(false);
  const root = useVoiceShortcut(voiceGlobal, () => start(false), () => active.current?.finish(),
    () => active.current ? active.current.finish() : start(false), () => setFailure("globalError"));

  useEffect(() => {
    setWords(localStorage.getItem(scope) ?? "");
  }, [scope]);

  useEffect(() => {
    if (voiceLanguage !== "auto") language.current = voiceLanguage;
  }, [voiceLanguage]);

  function read(text: string) {
    if (speak(text, language.current, () => setSpeaking(false))) setSpeaking(true);
    else setFailure("noVoice");
  }

  useEffect(() => {
    if (props.task?.status === "running" || props.task?.status === "queued") return;
    const changed = previous.current !== props.reply;
    previous.current = props.reply;
    if (changed && props.reply && (live || (idle && voiceSpeak)) && !document.hidden) read(props.reply);
  }, [props.task?.status, props.reply, live, idle, voiceSpeak]);

  useEffect(() => {
    if (!recording) return;
    const timer = window.setInterval(() => setSeconds(value => value + 1), 1000);
    return () => window.clearInterval(timer);
  }, [recording]);

  useEffect(() => {
    if (!failure) return;
    const timer = window.setTimeout(() => setFailure(undefined), 8000);
    return () => window.clearTimeout(timer);
  }, [failure]);

  useEffect(() => {
    function hide() {
      if (document.hidden) {
        active.current?.cancel();
        stopSpeech();
      }
    }
    function escape(event: KeyboardEvent) {
      if (event.key === "Escape" && (active.current || options || speaking)) {
        event.stopPropagation();
        active.current?.cancel();
        stopSpeech();
        setSpeaking(false);
        setOptions(false);
      }
    }
    function outside(event: PointerEvent) {
      if (!panelHost?.contains(event.target as Node) && !root.current?.contains(event.target as Node)) setOptions(false);
    }
    document.addEventListener("visibilitychange", hide);
    window.addEventListener("keydown", escape, true);
    document.addEventListener("pointerdown", outside);
    return () => {
      document.removeEventListener("visibilitychange", hide);
      window.removeEventListener("keydown", escape, true);
      document.removeEventListener("pointerdown", outside);
    };
  }, [root, panelHost, options, speaking]);

  useEffect(() => () => {
    active.current?.cancel();
    review.current?.abort();
    stopSpeech();
  }, []);

  function start(conversation: boolean) {
    if (active.current || review.current || document.querySelector("[data-voice-active]")) return;
    stopSpeech();
    setOptions(false);
    setSpeaking(false);
    setLast("");
    setFailure(undefined);
    setLive(conversation);
    setPreview("");
    setSeconds(0);
    setLevels([]);
    setPhase("loading");
    let files: string[] = [];
    if (props.projectId) void api.projectFileIndex(props.projectId).then(index => { files = index.files ?? []; }).catch(() => {});
    active.current = capture({
      device, conversation, language: voiceLanguage, phase: setPhase,
      level: value => setLevels(history => [...history.slice(-39), value]),
      partial: text => {
        if (text && conversation && window.speechSynthesis?.speaking) stopSpeech();
        setPreview(text);
      },
      result: (text, lang, turn) => {
        language.current = lang ?? "pt";
        const value = normalizeVoice(text, words, files, voiceClean);
        if (!value) return;
        const { send, insert } = current.current;
        if (turn && send && !sending.current && !document.hidden && !/^[/@]/.test(value.trimStart())) {
          const session = active.current;
          sending.current = true;
          void send(value).then(ok => {
            if (!ok && active.current === session) session?.cancel("busy");
          }).finally(() => { sending.current = false; });
        } else {
          if (turn) active.current?.cancel("busy");
          insert(value);
          setLast(value);
        }
      },
      end: error => {
        active.current = null;
        setPhase("start");
        setLive(false);
        setFailure(error);
        if (conversation) stopSpeech();
      },
    });
  }

  async function refine() {
    if (!props.task || !window.confirm(t("voice.confirm"))) return;
    const controller = new AbortController();
    review.current = controller;
    setRefining(true);
    try {
      const value = await refineVoice(props.task, last, controller.signal);
      if (controller.signal.aborted) return;
      if (props.draft !== current.current.draft) throw Error();
      current.current.replace?.(props.draft!.slice(0, -last.length) + value);
      setLast("");
    } catch {
      if (!controller.signal.aborted) setFailure("refineError");
    } finally {
      review.current = null;
      setRefining(false);
    }
  }

  function toggleOptions() {
    setOptions(!options);
    setFailure(undefined);
    if (!options) void navigator.mediaDevices?.enumerateDevices?.()
      .then(list => setDevices(list.filter(item => item.kind === "audioinput"))).catch(() => setFailure("microphone"));
  }

  const label = voiceLanguage === "pt" ? t("voice.start") : t("voice.startOther", { language: t(`voice.lang.${voiceLanguage}`) });
  const stop = live ? t("voice.end") : t("voice.stop");
  const controls = (<>
      {failure && !options && <div role="alert" className={panel}>{t(`voice.${failure}`)}</div>}
      {options && <div className={panel + " grid max-h-[55vh] gap-3 overflow-auto"}>
        <label className="grid gap-1">{t("voice.mic")}
          <select className="rounded-md border border-line bg-bg p-1.5" value={device}
            onChange={e => { setDevice(e.target.value); localStorage.setItem("av.voice.device", e.target.value); }}>
            <option value="">{t("voice.default")}</option>
            {devices.filter(d => d.deviceId && d.deviceId !== "default").map((d, i) =>
              <option key={d.deviceId} value={d.deviceId}>{d.label || t("voice.device", { n: i + 1 })}</option>)}
          </select>
        </label>
        <label className="grid gap-1">{t("voice.dict")}
          <textarea rows={2} maxLength={4096} value={words} className="resize-y rounded-md border border-line bg-bg p-2"
            placeholder={t("voice.example")} onChange={e => { setWords(e.target.value); localStorage.setItem(scope, e.target.value); }} />
        </label>
        {keyboardShortcuts && !voiceGlobal && <p className="text-muted-fg">{t("voice.hold")}</p>}
        {props.reply && <Button type="button" onClick={() => { setOptions(false); read(props.reply!); }}>
          <Volume2Icon aria-hidden className="size-4" />{t("voice.read")}
        </Button>}
        <p className="text-muted-fg">{t("voice.warning")}</p>
        <Button type="button" disabled={!props.send} onClick={() => start(true)}>
          <AudioLinesIcon aria-hidden className="size-4" />{t("voice.continuous")}
        </Button>
      </div>}
      {!idle && <div className={panel + " grid gap-2"}>
        <div role="status" className="max-h-20 overflow-auto break-words text-sm">
          {recording ? preview.slice(-220) || t("voice.listen") : t(`voice.${phase}`)}
        </div>
        {live && <strong className="text-failed">{t("voice.live")}</strong>}
        <div className="flex items-center gap-2">
          <Button type="button" className={button} aria-label={t("voice.cancel")} title={t("voice.cancel")} onClick={() => active.current?.cancel()}>
            <XIcon aria-hidden className="size-4" />
          </Button>
          <span className="size-2 rounded-pill bg-failed motion-safe:animate-pulse" aria-hidden />
          <span className="tabular-nums">{Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, "0")}</span>
          <div className="flex h-8 min-w-0 flex-1 items-center gap-0.5" aria-hidden>
            {Array.from({ length: 40 }, (_, i) => <span key={i} className="flex-1 rounded-pill bg-primary motion-safe:transition-[height] motion-safe:duration-100"
              style={{ height: 3 + (levels[i + levels.length - 40] ?? 0) * 27 }} />)}
          </div>
          {recording && <Button type="button" aria-label={stop} title={stop} className="size-8 rounded-pill bg-primary p-0 text-primary-fg" onClick={() => active.current?.finish()}>
            <CheckIcon aria-hidden className="size-4" />
          </Button>}
        </div>
      </div>}
  </>);
  return (
    <div ref={root} data-voice-active={!idle || undefined} className="flex items-center">
      {panelHost ? createPortal(controls, panelHost) : controls}
      {idle && <>
        <Button type="button" className={button} title={label} aria-label={label} disabled={refining} onClick={() => start(false)}>
          <MicIcon aria-hidden className="size-4" />
        </Button>
        <Button type="button" className={button + " w-5"} aria-expanded={options} title={t("voice.options")} aria-label={t("voice.options")} onClick={toggleOptions}>
          <ChevronDownIcon aria-hidden className="size-3" />
        </Button>
        {last && props.draft?.endsWith(last) && <Button type="button" className={button} title={t("voice.refine")} aria-label={t("voice.refine")} disabled={refining} onClick={refine}>
          <SparklesIcon aria-hidden className="size-4" />
        </Button>}
        {refining && <div className={panel} role="status">{t("voice.refining")}</div>}
      </>}
      {speaking && <Button type="button" className={button} aria-label={t("voice.stopSpeech")} onClick={() => { stopSpeech(); setSpeaking(false); }}>
        <VolumeXIcon aria-hidden className="size-4" />
      </Button>}
    </div>
  );
}
