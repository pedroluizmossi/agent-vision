import { useEffect, useEffectEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import {
  Menu, MenuContent, MenuGroupLabel, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuSeparator, MenuTrigger,
} from "@ui-sdk/react/menu";
import { ArrowUpRightIcon, MessageSquareTextIcon, SlidersHorizontalIcon } from "lucide-react";
import { api, type AgentKind } from "@/api";
import { panel } from "@/lib/bottom-panel";
import { useTask } from "@/lib/daemon";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { isOneOf, NARRATION_INTERVALS, NARRATION_MODES } from "@/lib/user-settings";

type LocalSource = { agent: AgentKind; id: string };
type Narration = { text: string; taskId?: string; session?: LocalSource };
type Connection = "connecting" | "ready" | "unavailable" | "modelUnavailable";

const sourceClass = "text-muted-fg hover:text-fg focus-visible:outline-ring inline-flex w-fit items-center gap-1 text-xs underline-offset-2 hover:underline";

function localSource(value: unknown): LocalSource | undefined {
  if (!value || typeof value !== "object") return undefined;
  const { agent, id } = value as { agent?: unknown; id?: unknown };
  if ((agent === "codex" || agent === "claude_code" || agent === "omp") && typeof id === "string" && id) return { agent, id };
}

function NarrationSource({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  const source = useTask(taskId).data;
  if (!source) return null;
  const label = <>{t("live.narrator.source")} <ArrowUpRightIcon aria-hidden className="size-3" /></>;
  return source.chat
    ? <button type="button" className={sourceClass} onClick={() => panel.openChat(taskId)}>{label}</button>
    : <Link to="/tasks/$taskId" params={{ taskId }} className={sourceClass}>{label}</Link>;
}

/** O socket fica aberto enquanto o mural está montado. A narração vem pronta do daemon. */
export function LiveNarrator() {
  const { t, i18n } = useTranslation();
  const { liveNarrationMode: mode, liveNarrationInterval: interval } = useUserSettings();
  const update = useUpdateUserSettings();
  const enabled = mode !== "off";
  const language = i18n.resolvedLanguage?.startsWith("pt") ? "pt-BR" : "en";
  const voiceSupported = typeof window.speechSynthesis?.speak === "function" && typeof SpeechSynthesisUtterance === "function";
  const [connection, setConnection] = useState<Connection>("connecting");
  const [narration, setNarration] = useState<Narration | null>(null);
  const [voiceFailed, setVoiceFailed] = useState(false);
  const speaking = useRef<SpeechSynthesisUtterance | null>(null);

  useEffect(() => () => {
    if (!speaking.current) return;
    speaking.current = null;
    window.speechSynthesis.cancel();
  }, [mode, language]);

  const receiveNarration = useEffectEvent((next: Narration) => {
    setNarration(next);
    if (mode !== "voice" || !voiceSupported) return;
    const synthesis = window.speechSynthesis;
    if (speaking.current) {
      speaking.current = null;
      synthesis.cancel();
    }
    const utterance = new SpeechSynthesisUtterance(next.text);
    utterance.lang = language === "en" ? "en-US" : language;
    speaking.current = utterance;
    utterance.onend = () => {
      if (speaking.current !== utterance) return;
      speaking.current = null;
      setVoiceFailed(false);
    };
    utterance.onerror = () => {
      if (speaking.current !== utterance) return;
      speaking.current = null;
      setVoiceFailed(true);
    };
    try {
      synthesis.speak(utterance);
    } catch {
      speaking.current = null;
      setVoiceFailed(true);
    }
  });

  useEffect(() => {
    if (!enabled) {
      setNarration(null);
      return;
    }
    let disposed = false;
    let retry = 1000;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let socket: WebSocket | undefined;

    const reconnect = () => {
      if (disposed || timer !== undefined) return;
      setConnection("unavailable");
      timer = setTimeout(() => {
        timer = undefined;
        connect();
      }, retry);
      retry = Math.min(15_000, retry * 2);
    };
    const connect = () => {
      if (disposed) return;
      setConnection("connecting");
      try {
        const ws = new WebSocket(api.liveNarrationWsUrl(Number(interval), language), api.wsProtocols());
        socket = ws;
        ws.onopen = () => {
          if (!disposed) setConnection("ready");
        };
        ws.onmessage = ({ data }) => {
          if (disposed || typeof data !== "string") return;
          let frame: { kind?: unknown; text?: unknown; task_id?: unknown; session?: unknown } | null;
          try {
            frame = JSON.parse(data);
          } catch {
            return;
          }
          if (!frame) return;
          if (frame.kind === "ready") {
            retry = 1000;
            setConnection("ready");
          } else if (frame.kind === "unavailable") {
            retry = 1000;
            setConnection("modelUnavailable");
          } else if (frame.kind === "narration" && typeof frame.text === "string" && frame.text.trim()) {
            retry = 1000;
            setConnection("ready");
            receiveNarration({
              text: frame.text,
              taskId: typeof frame.task_id === "string" ? frame.task_id : undefined,
              session: localSource(frame.session),
            });
          }
        };
        ws.onclose = reconnect;
      } catch {
        reconnect();
      }
    };
    connect();
    return () => {
      disposed = true;
      clearTimeout(timer);
      socket?.close();
    };
  }, [enabled, interval, language]);

  const notice = connection === "ready"
    ? narration ? null : t("live.narrator.waiting")
    : t(`live.narrator.${connection}`);
  const settings = t("live.narrator.settings");
  return (
    <aside aria-label={t("live.narrator.title")} className="bg-[var(--av-surface)] border-line flex shrink-0 items-start gap-3 rounded-lg border px-3 py-2">
      <div className="bg-muted text-muted-fg mt-0.5 grid size-7 shrink-0 place-items-center rounded-md">
        <MessageSquareTextIcon aria-hidden className="size-4" />
      </div>
      <div className="min-w-0 flex-1">
        <h2 className="text-xs font-medium">{t("live.narrator.title")}</h2>
        {enabled ? (
          <>
            <div role="status" className="mt-0.5 [overflow-wrap:anywhere]">
              {narration && <p className="text-sm leading-relaxed">{narration.text}</p>}
              {notice && <p className="text-muted-fg text-xs">{notice}</p>}
              {mode === "voice" && (!voiceSupported || voiceFailed) && (
                <p className="text-muted-fg text-xs">{t("live.narrator.voiceUnavailable")}</p>
              )}
            </div>
            {narration?.taskId && <NarrationSource taskId={narration.taskId} />}
            {narration?.session && (
              <Link to="/sessions/$agent/$sessionId" params={{ agent: narration.session.agent, sessionId: narration.session.id }} className={sourceClass}>
                {t("live.narrator.source")} <ArrowUpRightIcon aria-hidden className="size-3" />
              </Link>
            )}
          </>
        ) : <p className="text-muted-fg mt-0.5 text-xs">{t("live.narrator.off")}</p>}
      </div>
      <Menu>
        <MenuTrigger aria-label={settings} title={settings} className="text-muted-fg size-7 border-transparent bg-transparent p-1 shadow-none">
          <SlidersHorizontalIcon aria-hidden className="size-4" />
        </MenuTrigger>
        <MenuContent className="min-w-44">
          <MenuRadioGroup value={mode} onValueChange={(value) => {
            if (!isOneOf(NARRATION_MODES, value)) return;
            setVoiceFailed(false);
            update({ liveNarrationMode: value });
          }}>
            <MenuGroupLabel>{t("live.narrator.mode")}</MenuGroupLabel>
            {NARRATION_MODES.map((value) => (
              <MenuRadioItem key={value} value={value} disabled={value === "voice" && !voiceSupported}>
                <MenuItemIndicator />
                {t(`live.narrator.${value}`)}
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
          <MenuSeparator />
          <MenuRadioGroup value={interval} onValueChange={(value) => {
            if (isOneOf(NARRATION_INTERVALS, value)) update({ liveNarrationInterval: value });
          }}>
            <MenuGroupLabel>{t("live.narrator.interval")}</MenuGroupLabel>
            {NARRATION_INTERVALS.map((value) => (
              <MenuRadioItem key={value} value={value} disabled={!enabled}>
                <MenuItemIndicator />
                {t("live.narrator.seconds", { count: Number(value) })}
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        </MenuContent>
      </Menu>
    </aside>
  );
}
