import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { CheckIcon, ChevronDownIcon, MicIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { api, type Project, type Task } from "@/api";
import { useActionKeysLabel } from "@/components/ActionKeys";
import { TOOL_BUTTON } from "@/components/ComposerParts";
import { useFolderGit } from "@/components/DetailSections";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useVoiceModels } from "@/hooks/use-voice-models";
import { useActionHandler } from "@/lib/actions";
import { cx } from "@/lib/cx";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { activeCapture, capture, type Failure, type Phase, type Session } from "@/lib/voice/capture";
import { audioInputOptions } from "@/lib/voice/devices";
import { applyLive, revertLive, type LiveSlot } from "@/lib/voice/live-draft";
import { normalizeVoice, voiceContext } from "@/lib/voice/text";

/** Segurar o atalho por este tempo é falar e soltar; um toque deixa gravando até o próximo. */
const HOLD_MS = 500;
const BARS = 40;
const DEVICE_KEY = "av.voice.device";

/**
 * O ditado de uma conversa. Fica fora da caixa da mensagem, que dá lugar a um pedido de permissão no meio da fala:
 * só os botões vão para dentro dela (`buttons`). O texto entra ao vivo no rascunho e nunca é enviado daqui.
 */
export function VoiceInput({ task, project, text, setText, buttons, stopRef }: {
  task: Task;
  project?: Project;
  text: string;
  setText: (text: string) => void;
  /** Onde os botões aparecem. Sem ele, a caixa está fora da tela e a gravação segue. */
  buttons: HTMLElement | null;
  /** Encerra a gravação mantendo o texto já escrito (ex.: ao enviar a mensagem). */
  stopRef?: React.RefObject<(() => void) | null>;
}) {
  const { t } = useTranslation();
  const { voiceLanguage, voiceClean, voiceModel } = useUserSettings();
  const { model } = useVoiceModels(voiceModel);
  const previews = !voiceModel || !!model?.streaming;
  const { git } = useFolderGit(task.cwd, task.worktree ?? null);
  const [phase, setPhase] = useState<Phase>("start");
  const [ready, setReady] = useState(false);
  const [muted, setMuted] = useState(false);
  const [failure, setFailure] = useState<{ reason: Failure; detail?: string }>();
  const [preview, setPreview] = useState("");
  const [seconds, setSeconds] = useState(0);
  const [levels, setLevels] = useState<number[]>([]);
  const [device, setDevice] = usePersistentState(DEVICE_KEY, "");
  const [words, setWords] = usePersistentState(`av.voice.words.${project?.id ?? task.origin_dir ?? task.cwd}`, "", 400);
  const root = useRef<HTMLDivElement>(null);
  const active = useRef<Session>(null);
  const slot = useRef<LiveSlot | null>(null);
  const current = useRef({ text, setText });
  current.current = { text, setText };
  const recording = phase === "recording";

  useEffect(() => {
    if (!stopRef) return;
    stopRef.current = () => {
      // O texto já foi enviado pelo campo: fecha o ditado sem desfazer nem reescrever o rascunho.
      slot.current = null;
      active.current?.cancel();
    };
    return () => { stopRef.current = null; };
  }, [stopRef]);

  useEffect(() => {
    if (!recording) return;
    const timer = setInterval(() => setSeconds(value => value + 1), 1000);
    return () => clearInterval(timer);
  }, [recording]);

  useEffect(() => {
    if (!failure) return;
    const timer = setTimeout(() => setFailure(undefined), 8000);
    return () => clearTimeout(timer);
  }, [failure]);

  // Sair da conversa descarta o ditado. Esconder a janela só para de gravar: o que foi dito fica no rascunho.
  useEffect(() => {
    const hide = () => { if (document.hidden) active.current?.finish(); };
    document.addEventListener("visibilitychange", hide);
    return () => {
      document.removeEventListener("visibilitychange", hide);
      active.current?.cancel();
    };
  }, []);

  // Gravando, o Esc desta conversa é do ditado, antes de parar o turno ou fechar a janela.
  const busy = phase !== "start";
  useEffect(() => {
    const form = root.current?.closest("form");
    if (!busy || !form) return;
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.isComposing) return;
      event.preventDefault();
      event.stopPropagation();
      active.current?.cancel();
    };
    form.addEventListener("keydown", escape, true);
    return () => form.removeEventListener("keydown", escape, true);
  }, [busy]);

  function start() {
    setFailure(undefined);
    setPreview("");
    setSeconds(0);
    setLevels([]);
    setReady(false);
    setMuted(false);
    slot.current = null;
    const place = { words, project: project?.name, branch: task.worktree?.branch ?? git?.branch ?? undefined };
    let files: string[] = [];
    if (project) void api.projectFileIndex(project.id).then(index => { files = index.files ?? []; }).catch(() => {});
    const write = (next: string) => {
      if (next === current.current.text) return;
      current.current.text = next;
      current.current.setText(next);
    };
    const updateDraft = (chunk: string) => {
      const applied = applyLive(current.current.text, slot.current, chunk);
      slot.current = applied.slot;
      write(applied.text);
    };
    const revertDraft = () => {
      if (!slot.current) return;
      const restored = revertLive(current.current.text, slot.current);
      slot.current = null;
      write(restored);
    };
    active.current = capture({
      device, previews, phase: setPhase,
      speech: { model: voiceModel, language: voiceLanguage, context: voiceContext(place), project: project?.id, branch: place.branch },
      muted: setMuted,
      partial: value => {
        setPreview(value);
        updateDraft(value);
      },
      ready: () => setReady(true),
      level: value => setLevels(history => [...history.slice(1 - BARS), value]),
      result: value => {
        const normalized = normalizeVoice(value, { ...place, files }, voiceClean);
        if (normalized) {
          updateDraft(normalized);
          slot.current = null;
        } else {
          revertDraft();
        }
      },
      end: (reason, detail) => {
        revertDraft();
        active.current = null;
        setPhase("start");
        setFailure(reason && { reason, detail });
      },
    });
  }

  useActionHandler("conversation.dictate", ({ event }) => {
    // A tecla segurada se repete: o primeiro toque já começou.
    if (event?.repeat) return true;
    const running = activeCapture();
    if (running) {
      running.finish();
      return true;
    }
    start();
    if (!event) return true;
    const began = performance.now();
    const release = ({ code, type }: Event & { code?: string }) => {
      // Soltar o Ctrl antes da tecla não conta; perder o foco da janela, sim.
      if (type === "keyup" && code !== event.code) return;
      removeEventListener("keyup", release, true);
      removeEventListener("blur", release);
      if (performance.now() - began >= HOLD_MS) active.current?.finish();
    };
    addEventListener("keyup", release, true);
    addEventListener("blur", release);
    return true;
  }, undefined, undefined, () => !!root.current?.closest("form")?.contains(document.activeElement));

  const keys = useActionKeysLabel("conversation.dictate");
  const language = voiceLanguage === "auto" ? t("voice.start") : t("voice.startIn", { language: t(`voice.lang.${voiceLanguage}`) });
  const label = busy ? t("voice.stop") : language;
  const status = phase === "permission" || phase === "finishing" ? t(`voice.${phase}`)
    : muted ? t("voice.muted")
    : (!buttons && preview.slice(-220)) || t(!ready ? "voice.loading" : previews ? "voice.listen" : "voice.listenOnly");
  return (
    <div ref={root} className="grid gap-2 empty:hidden">
      {failure && <div role="alert" className="border-line bg-bg rounded-lg border p-3 text-xs">{failure.detail ?? t(failure.reason === "error" && voiceModel ? "voice.errorPlugin" : `voice.${failure.reason}`)}</div>}
      {busy && (
        <div className="border-line bg-bg grid gap-2 rounded-lg border p-3 text-xs">
          <div role="status" className={cx("max-h-20 overflow-auto text-sm break-words", muted && recording && "text-failed")}>{status}</div>
          <div className="flex items-center gap-2">
            <Button type="button" className={TOOL_BUTTON} aria-label={t("voice.cancel")} title={t("voice.cancel")} onClick={() => active.current?.cancel()}>
              <XIcon aria-hidden className="size-4" />
            </Button>
            <span className={cx("size-2 rounded-pill", recording ? "bg-failed animate-pulse motion-reduce:animate-none" : "bg-muted-fg")} aria-hidden />
            <span className="tabular-nums">{Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, "0")}</span>
            <div className="flex h-8 min-w-0 flex-1 items-center gap-0.5" aria-hidden>
              {Array.from({ length: BARS }, (_, i) => (
                <span key={i} className="bg-primary rounded-pill flex-1" style={{ height: 3 + (levels[i + levels.length - BARS] ?? 0) * 27 }} />
              ))}
            </div>
            {recording && (
              <Button type="button" data-variant="solid" aria-label={t("voice.stop")} title={t("voice.stop")} className="size-8 shrink-0 p-0" onClick={() => active.current?.finish()}>
                <CheckIcon aria-hidden className="size-4" />
              </Button>
            )}
          </div>
        </div>
      )}
      {buttons && createPortal(
        <>
          <Button type="button" className={cx(TOOL_BUTTON, busy && "text-failed!")} aria-pressed={busy} aria-label={label} title={[label, model && `· ${model.label}`, keys && `(${keys})`].filter(Boolean).join(" ")}
            onClick={() => (active.current ? active.current.finish() : start())}>
            <MicIcon aria-hidden className="size-4" />
          </Button>
          {!busy && <VoiceOptions device={device} setDevice={setDevice} words={words} setWords={setWords} keys={keys} />}
        </>,
        buttons,
      )}
    </div>
  );
}

function VoiceOptions({ device, setDevice, words, setWords, keys }: {
  device: string;
  setDevice: (id: string) => void;
  words: string;
  setWords: (words: string) => void;
  keys: string | null;
}) {
  const { t } = useTranslation();
  const [devices, setDevices] = useState<{ value: string; label: string }[]>([]);
  const items = [{ value: "", label: t("voice.default") }, ...devices];
  const list = (open: boolean) => {
    if (open) void navigator.mediaDevices?.enumerateDevices?.().then(found => setDevices(
      audioInputOptions(found, n => t("voice.device", { n })),
    )).catch(() => {});
  };
  return (
    <Popover onOpenChange={list}>
      <PopoverTrigger render={<Button />} aria-label={t("voice.options")} title={t("voice.options")} className={cx(TOOL_BUTTON, "-ms-1 w-5")}>
        <ChevronDownIcon aria-hidden className="size-3" />
      </PopoverTrigger>
      <PopoverContent align="start" className="grid w-80 gap-3">
        <PopoverTitle className="text-sm font-semibold">{t("voice.options")}</PopoverTitle>
        <VoiceModel />
        <Field>
          <FieldLabel>{t("voice.mic")}</FieldLabel>
          <Select value={items.some(({ value }) => value === device) ? device : ""} items={items} onValueChange={(value) => typeof value === "string" && setDevice(value)}>
            <SelectTrigger aria-label={t("voice.mic")} className="w-full justify-between"><SelectValue className="min-w-0 truncate" /></SelectTrigger>
            <SelectContent>{items.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
          </Select>
        </Field>
        <Field>
          <FieldLabel>{t("voice.dict")}</FieldLabel>
          <Textarea rows={3} maxLength={4096} value={words} onValueChange={setWords} placeholder={t("voice.example")} />
          <FieldDescription>{t("voice.dictHint")}</FieldDescription>
        </Field>
        {keys && <p className="text-muted-fg text-xs">{t("voice.hold", { keys })}</p>}
      </PopoverContent>
    </Popover>
  );
}

/** O modelo do ditado. Só aparece com mais de um para escolher, ou com o escolhido fora do ar. */
function VoiceModel() {
  const { t } = useTranslation();
  const { voiceModel } = useUserSettings();
  const update = useUpdateUserSettings();
  const { items, hint } = useVoiceModels(voiceModel);
  if (items.length < 2) return null;
  return (
    <Field>
      <FieldLabel>{t("settings.voiceModel")}</FieldLabel>
      <Select value={voiceModel} items={items} onValueChange={(value) => typeof value === "string" && update({ voiceModel: value })}>
        <SelectTrigger aria-label={t("settings.voiceModel")} className="w-full justify-between"><SelectValue className="min-w-0 truncate" /></SelectTrigger>
        <SelectContent>{items.map(({ value, label }) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
      </Select>
      {voiceModel && <FieldDescription>{hint}</FieldDescription>}
    </Field>
  );
}
