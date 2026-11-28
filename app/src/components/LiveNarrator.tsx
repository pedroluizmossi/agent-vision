import { useEffect, useEffectEvent, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { skipToken, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Menu, MenuContent, MenuGroupLabel, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuSeparator, MenuTrigger,
} from "@ui-sdk/react/menu";
import { ArrowUpRightIcon, ChevronDownIcon, ChevronUpIcon, MessageSquareTextIcon, SlidersHorizontalIcon } from "lucide-react";
import { api, isAgentKind, type AgentKind } from "@/api";
import { panel } from "@/lib/bottom-panel";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { timeOfDay } from "@/lib/format";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { isOneOf, NARRATION_INTERVALS, NARRATION_MODES } from "@/lib/user-settings";
import { AgentChip } from "./StatusBadge";

type LocalSource = { agent: AgentKind; id: string };
type Narration = { text: string; taskId?: string; session?: LocalSource };
type NarrationEntry = Narration & { id: number; receivedAt: string };
type Connection = "connecting" | "ready" | "unavailable" | "modelUnavailable";

const historyKey = ["live-narration-history"] as const;
const historyLimit = 12;
const compactLimit = 3;
const sourceClass = "text-muted-fg hover:text-fg focus-visible:outline-ring inline-flex w-fit items-center gap-1 text-xs underline-offset-2 hover:underline";

function localSource(value: unknown): LocalSource | undefined {
  if (!value || typeof value !== "object") return undefined;
  const { agent, id } = value as { agent?: unknown; id?: unknown };
  if (isAgentKind(agent) && typeof id === "string" && id) return { agent, id };
}

function NarrationRow({ entry, latest }: { entry: NarrationEntry; latest: boolean }) {
  const { t } = useTranslation();
  const { session, taskId } = entry;
  const task = useTask(taskId ?? "").data;
  const agent = session?.agent ?? task?.agent;
  const label = <>{t("live.narrator.source")} <ArrowUpRightIcon aria-hidden className="size-3" /></>;
  return (
    <li className={cx("border-line flex min-w-0 flex-col gap-1.5 rounded-md border px-3 py-2",
      latest && "border-s-primary bg-muted/25 border-s-2 @2xl:col-span-2",
    )}>
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
        {agent && <AgentChip agent={agent} />}
        <time dateTime={entry.receivedAt} className="text-muted-fg text-xs tabular-nums">{timeOfDay(entry.receivedAt)}</time>
        <div className="ms-auto">
          {session ? (
            <Link to="/sessions/$agent/$sessionId" params={{ agent: session.agent, sessionId: session.id }} className={sourceClass}>{label}</Link>
          ) : taskId && task && (task.chat
            ? <button type="button" className={sourceClass} onClick={() => panel.openChat(taskId)}>{label}</button>
            : <Link to="/tasks/$taskId" params={{ taskId }} className={sourceClass}>{label}</Link>)}
        </div>
      </div>
      <p className={cx("text-sm leading-relaxed [overflow-wrap:anywhere]", latest ? "font-medium" : "text-muted-fg")}>{entry.text}</p>
    </li>
  );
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
  const client = useQueryClient();
  const { data: history = [] } = useQuery<NarrationEntry[]>({ queryKey: historyKey, queryFn: skipToken, gcTime: Infinity });
  const [expanded, setExpanded] = useState(false);
  const historyId = useId();
  const [voiceFailed, setVoiceFailed] = useState(false);
  const speaking = useRef<SpeechSynthesisUtterance | null>(null);

  useEffect(() => () => {
    if (!speaking.current) return;
    speaking.current = null;
    window.speechSynthesis.cancel();
  }, [mode, language]);

  const receiveNarration = useEffectEvent((next: Narration) => {
    const receivedAt = new Date().toISOString();
    client.setQueryData<NarrationEntry[]>(historyKey, (previous = []) => [
      { ...next, receivedAt, id: (previous[0]?.id ?? 0) + 1 },
      ...previous.slice(0, historyLimit - 1),
    ]);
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
      client.setQueryData<NarrationEntry[]>(historyKey, []);
      setExpanded(false);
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
  }, [client, enabled, interval, language]);

  if (!enabled) return null;

  const notice = connection === "ready"
    ? history.length ? null : t("live.narrator.waiting")
    : t(`live.narrator.${connection}`);
  const settings = t("live.narrator.settings");
  const visible = expanded ? history : history.slice(0, compactLimit);
  const HistoryIcon = expanded ? ChevronUpIcon : ChevronDownIcon;
  return (
    <aside aria-label={t("live.narrator.title")} className="@container border-line min-w-0 shrink-0 rounded-lg border px-3 py-2">
      <div className="flex flex-wrap items-center gap-2">
        <div className="bg-muted text-muted-fg grid size-7 shrink-0 place-items-center rounded-md">
          <MessageSquareTextIcon aria-hidden className="size-4" />
        </div>
        <h2 className="me-auto text-sm font-medium">{t("live.narrator.title")}</h2>
        {history.length > compactLimit && (
          <button type="button" aria-expanded={expanded} aria-controls={historyId}
            className="text-muted-fg hover:text-fg focus-visible:outline-ring inline-flex items-center gap-1 text-xs"
            onClick={() => setExpanded((previous) => !previous)}>
            {expanded ? t("live.narrator.less") : t("live.narrator.more", { count: history.length - compactLimit })}
            <HistoryIcon aria-hidden className="size-3.5" />
          </button>
        )}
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
                <MenuRadioItem key={value} value={value}>
                  <MenuItemIndicator />
                  {t("live.narrator.seconds", { count: Number(value) })}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuContent>
        </Menu>
      </div>
      {(notice || (mode === "voice" && (!voiceSupported || voiceFailed))) && (
        <div role="status" className="text-muted-fg mt-1 text-xs">
          {notice && <p>{notice}</p>}
          {mode === "voice" && (!voiceSupported || voiceFailed) && <p>{t("live.narrator.voiceUnavailable")}</p>}
        </div>
      )}
      {history.length > 0 && (
        <ol role="list" id={historyId} aria-label={t("live.narrator.history")} aria-live="polite" aria-relevant="additions"
          className="mt-2 grid max-h-[min(36vh,20rem)] gap-2 overflow-y-auto @2xl:grid-cols-2">
          {visible.map((entry, index) => <NarrationRow key={entry.id} entry={entry} latest={index === 0} />)}
        </ol>
      )}
    </aside>
  );
}
