import { useEffect, useEffectEvent, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { skipToken, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Menu, MenuContent, MenuGroupLabel, MenuItemIndicator, MenuRadioGroup, MenuRadioItem, MenuSeparator, MenuTrigger,
} from "@ui-sdk/react/menu";
import { ArrowUpRightIcon, AudioLinesIcon, ChevronDownIcon, ChevronUpIcon, MessageSquareOffIcon, MessageSquareTextIcon } from "lucide-react";
import { api, isAgentKind, type AgentKind } from "@/api";
import { panel } from "@/lib/bottom-panel";
import { cx } from "@/lib/cx";
import { useTask } from "@/lib/daemon";
import { timeOfDay } from "@/lib/format";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { isOneOf, NARRATION_INTERVALS, NARRATION_MODES } from "@/lib/user-settings";
import { AgentChip } from "./StatusBadge";
import { defineControl } from "@/lib/control-actions";

const openChatAction = defineControl("liveNarrator.openChat", "contextMenu.actions");
const lessAction = defineControl("liveNarrator.less", "live.narrator.less");


type LocalSource = { agent: AgentKind; id: string };
type Narration = { text: string; taskId?: string; session?: LocalSource };
type NarrationEntry = Narration & { id: number; receivedAt: string };
type Connection = "connecting" | "ready" | "unavailable" | "modelUnavailable";

const historyKey = ["live-narration-history"] as const;
// O histórico é de todas as origens; cada cartão mostra as dele e o painel, as de quem não está no mural.
const historyLimit = 40;
const panelLimit = 12;
const compactLimit = 3;
const cardLimit = 2;
const sourceClass = "text-muted-fg hover:text-fg focus-visible:outline-ring inline-flex w-fit items-center gap-1 text-xs underline-offset-2 hover:underline";

function localSource(value: unknown): LocalSource | undefined {
  if (!value || typeof value !== "object") return undefined;
  const { agent, id } = value as { agent?: unknown; id?: unknown };
  if (isAgentKind(agent) && typeof id === "string" && id) return { agent, id };
}

/** A chave do cartão do mural de onde a fala veio (`task:<id>` ou `session:<agent>:<id>`), igual à do `LiveWall`. */
export function narrationKey(entry: Narration): string | null {
  if (entry.session) return `session:${entry.session.agent}:${entry.session.id}`;
  return entry.taskId ? `task:${entry.taskId}` : null;
}

function useNarrationHistory() {
  return useQuery<NarrationEntry[]>({ queryKey: historyKey, queryFn: skipToken, gcTime: Infinity }).data ?? [];
}

/** As falas mais recentes de um cartão, numa faixa no topo dele. `keys`: o cartão e as subtarefas dentro dele. */
export function CardNarration({ keys }: { keys: readonly string[] }) {
  const { t } = useTranslation();
  const entries = useNarrationHistory().filter((entry) => keys.includes(narrationKey(entry) ?? "")).slice(0, cardLimit);
  if (entries.length === 0) return null;
  return (
    <ol role="list" aria-label={t("live.narrator.card")} aria-live="polite" aria-relevant="additions"
      className="border-line bg-muted/25 flex flex-col gap-1 border-b px-3 py-1.5 text-xs">
      {entries.map((entry, index) => (
        <li key={entry.id} className="av-text-enter flex min-w-0 items-start gap-2">
          <MessageSquareTextIcon aria-hidden className="text-primary mt-0.5 size-3.5 shrink-0" />
          <time dateTime={entry.receivedAt} className="text-muted-fg shrink-0 tabular-nums">{timeOfDay(entry.receivedAt)}</time>
          <p className={cx("min-w-0 line-clamp-2 [overflow-wrap:anywhere]", index === 0 ? "font-medium" : "text-muted-fg")}>{entry.text}</p>
        </li>
      ))}
    </ol>
  );
}

function NarrationRow({ entry, latest }: { entry: NarrationEntry; latest: boolean }) {
  const { t } = useTranslation();
  const { session, taskId } = entry;
  const task = useTask(taskId ?? "").data;
  const agent = session?.agent ?? task?.agent;
  const label = <>{t("live.narrator.source")} <ArrowUpRightIcon aria-hidden className="size-3" /></>;
  return (
    <li className={cx("av-text-enter border-line flex min-w-0 flex-col gap-1.5 rounded-md border px-3 py-2",
      latest && "border-s-primary bg-muted/25 border-s-2 @2xl:col-span-2",
    )}>
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
        {agent && <AgentChip agent={agent} />}
        <time dateTime={entry.receivedAt} className="text-muted-fg text-xs tabular-nums">{timeOfDay(entry.receivedAt)}</time>
        <div className="ms-auto">
          {session ? (
            <Link to="/sessions/$agent/$sessionId" params={{ agent: session.agent, sessionId: session.id }} className={sourceClass}>{label}</Link>
          ) : taskId && task && (task.chat
            ? <button type="button" className={sourceClass} {...openChatAction.button(() => panel.openChat(taskId))}>{label}</button>
            : <Link to="/tasks/$taskId" params={{ taskId }} className={sourceClass}>{label}</Link>)}
        </div>
      </div>
      <p className={cx("text-sm leading-relaxed [overflow-wrap:anywhere]", latest ? "font-medium" : "text-muted-fg")}>{entry.text}</p>
    </li>
  );
}

export type NarrationState = {
  mode: (typeof NARRATION_MODES)[number];
  interval: (typeof NARRATION_INTERVALS)[number];
  connection: Connection;
  voiceSupported: boolean;
  voiceFailed: boolean;
  setVoiceFailed: (failed: boolean) => void;
};

/**
 * A conexão com o narrador do daemon: o socket fica aberto enquanto o mural está montado e a narração está
 * ligada. A narração vem pronta; as falas vão para o histórico (cache do Query), que os cartões
 * ([`CardNarration`]) e o balão ([`NarratorFeed`]) leem.
 */
export function useLiveNarration(): NarrationState {
  const { i18n } = useTranslation();
  const { liveNarrationMode: mode, liveNarrationInterval: interval } = useUserSettings();
  const enabled = mode !== "off";
  const language = i18n.resolvedLanguage?.startsWith("pt") ? "pt-BR" : "en";
  const voiceSupported = typeof window.speechSynthesis?.speak === "function" && typeof SpeechSynthesisUtterance === "function";
  const [connection, setConnection] = useState<Connection>("connecting");
  const client = useQueryClient();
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
      return;
    }
    let disposed = false;
    // As falas gravadas no diário: o mural não começa vazio ao recarregar. As que chegam ao vivo ficam na frente.
    void api.journal({ level: "speech", limit: historyLimit }).then((entries) => {
      if (disposed) return;
      const seed: NarrationEntry[] = entries.map((entry, index) => ({
        id: -(index + 1),
        text: entry.text,
        receivedAt: entry.created_at,
        taskId: entry.target.kind === "task" ? entry.target.task_id : undefined,
        session: entry.target.kind === "session" ? { agent: entry.target.agent, id: entry.target.session_id } : undefined,
      }));
      client.setQueryData<NarrationEntry[]>(historyKey, (previous = []) => {
        const oldest = previous.at(-1)?.receivedAt;
        const older = oldest ? seed.filter((entry) => entry.receivedAt < oldest) : seed;
        return [...previous, ...older].slice(0, historyLimit);
      });
    }, () => {});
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

  return { mode, interval, connection, voiceSupported, voiceFailed, setVoiceFailed };
}

/** O estado da narração numa frase e o tom do ponto do ícone. */
function useNarrationStatus(state: NarrationState): { text: string; tone: "off" | "busy" | "ok" | "problem" } {
  const { t } = useTranslation();
  const { mode, interval, connection, voiceSupported, voiceFailed } = state;
  if (mode === "off") return { text: t("live.narrator.off"), tone: "off" };
  if (connection === "connecting") return { text: t("live.narrator.connecting"), tone: "busy" };
  if (connection !== "ready") return { text: t(`live.narrator.${connection}`), tone: "problem" };
  if (mode === "voice" && (!voiceSupported || voiceFailed)) return { text: t("live.narrator.voiceUnavailable"), tone: "problem" };
  return { text: `${t(`live.narrator.${mode}`)} · ${t("live.narrator.seconds", { count: Number(interval) })}`, tone: "ok" };
}

const TONE: Record<"busy" | "ok" | "problem", string> = {
  busy: "bg-muted-fg animate-pulse motion-reduce:animate-none",
  ok: "bg-running",
  problem: "bg-failed",
};

/**
 * O narrador num ícone: o desenho diz o modo (desligado, texto, voz), o ponto diz a conexão, e o menu
 * mostra o estado e troca modo e intervalo. Fica no cabeçalho do mural mesmo com a narração desligada.
 */
export function NarratorButton({ state }: { state: NarrationState }) {
  const { t } = useTranslation();
  const update = useUpdateUserSettings();
  const hasHistory = useNarrationHistory().length > 0;
  const status = useNarrationStatus(state);
  const { mode, interval, voiceSupported, setVoiceFailed } = state;
  const label = `${t("live.narrator.title")}: ${status.text}`;
  const Icon = mode === "off" ? MessageSquareOffIcon : mode === "voice" ? AudioLinesIcon : MessageSquareTextIcon;
  return (
    <Menu>
      <MenuTrigger aria-label={label} title={label}
        className={cx("relative size-8 border-transparent bg-transparent p-1.5 shadow-none", mode === "off" && "text-muted-fg")}>
        <Icon aria-hidden className="size-5" />
        {status.tone !== "off" && (
          <span aria-hidden className={cx("ring-bg absolute end-1 top-1 size-2 rounded-pill ring-2", TONE[status.tone])} />
        )}
      </MenuTrigger>
      <MenuContent className="min-w-52">
        <div role="status" className="flex max-w-64 flex-col gap-0.5 px-2 py-1.5 text-xs">
          <span className="font-medium">{t("live.narrator.title")}</span>
          <span className="text-muted-fg">{status.text}</span>
          {status.tone === "ok" && !hasHistory && <span className="text-muted-fg">{t("live.narrator.waiting")}</span>}
        </div>
        <MenuSeparator />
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
            <MenuRadioItem key={value} value={value} disabled={mode === "off"}>
              <MenuItemIndicator />
              {t("live.narrator.seconds", { count: Number(value) })}
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}

/**
 * As falas de quem não tem cartão no mural (`placed`: chaves de [`narrationKey`] dos cartões). Só aparece
 * quando há alguma; as dos cartões ficam neles ([`CardNarration`]).
 */
export function NarratorFeed({ state, placed }: { state: NarrationState; placed?: ReadonlySet<string> }) {
  const { t } = useTranslation();
  const history = useNarrationHistory().filter((entry) => !placed?.has(narrationKey(entry) ?? "")).slice(0, panelLimit);
  const [expanded, setExpanded] = useState(false);
  const historyId = useId();
  if (state.mode === "off" || history.length === 0) return null;
  const visible = expanded ? history : history.slice(0, compactLimit);
  const HistoryIcon = expanded ? ChevronUpIcon : ChevronDownIcon;
  return (
    <aside aria-label={t("live.narrator.title")} className="@container border-line min-w-0 shrink-0 rounded-lg border px-3 py-2">
      <div className="flex flex-wrap items-center gap-2">
        <MessageSquareTextIcon aria-hidden className="text-muted-fg size-4" />
        <h2 className="me-auto text-sm font-medium">{t("live.narrator.offWall")}</h2>
        {history.length > compactLimit && (
          <button type="button" aria-expanded={expanded} aria-controls={historyId}
            className="text-muted-fg hover:text-fg focus-visible:outline-ring inline-flex items-center gap-1 text-xs"
            {...lessAction.button(() => setExpanded((previous) => !previous))}>
            {expanded ? t("live.narrator.less") : t("live.narrator.more", { count: history.length - compactLimit })}
            <HistoryIcon aria-hidden className="size-3.5" />
          </button>
        )}
      </div>
      <ol role="list" id={historyId} aria-label={t("live.narrator.history")} aria-live="polite" aria-relevant="additions"
        className="mt-2 grid max-h-[min(36vh,20rem)] gap-2 overflow-y-auto @2xl:grid-cols-2">
        {visible.map((entry, index) => <NarrationRow key={entry.id} entry={entry} latest={index === 0} />)}
      </ol>
    </aside>
  );
}
