import { useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import { AlertTriangleIcon, CircleAlertIcon, CircleCheckIcon, EyeIcon, EyeOffIcon, LoaderIcon, PlusIcon, SparklesIcon, XIcon } from "lucide-react";
import { api } from "@/api";
import { PlainButton } from "@/components/PlainButton";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { runAction } from "@/lib/actions";
import { ASSISTANT_CONVERSATION, ASSISTANT_LEVEL, ASSISTANT_ROLE } from "@/lib/assistant";
import { cx } from "@/lib/cx";
import { useAgents, useProjects, useSubmitTask, useTask } from "@/lib/daemon";
import { clearDraft, useDraftState, useDropEmptyDraft } from "@/lib/drafts";
import { useRunChoice } from "@/lib/run-choice";
import { useScreenContext, type ScreenContext } from "@/lib/screen-context";
import { useUserSettings } from "@/lib/settings-context";
import { useShownConversation } from "@/lib/shown-conversation";
import { problemTarget, problemText } from "@/lib/problems";
import { useRunInTerminal } from "@/lib/terminals";
import { useSystemProblems } from "@/lib/use-system-problems";
import { ChatView } from "./ChatView";
import { AttachButton, MESSAGE_FIELD, MessageBox, SendButton, useAttachmentDraft } from "./ComposerParts";
import { ToolWindowMenu, useToolWindow } from "./workbench/ToolWindowMenu";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/** Tamanho do painel, em px. O CSS ainda limita ao que cabe na janela. */
interface Size {
  w: number;
  h: number;
}
const DEFAULT_SIZE: Size = { w: 416, h: 608 };
const MIN_SIZE: Size = { w: 320, h: 360 };
const STEP = 32;
/** Quantos problemas aparecem antes de "ver mais". */
const PROBLEMS_SHOWN = 3;

function clampSize(value: unknown): Size {
  const v = value as Partial<Size> | null;
  const num = (n: unknown, fallback: number, min: number) =>
    typeof n === "number" && Number.isFinite(n) ? Math.max(min, Math.round(n)) : fallback;
  return { w: num(v?.w, DEFAULT_SIZE.w, MIN_SIZE.w), h: num(v?.h, DEFAULT_SIZE.h, MIN_SIZE.h) };
}

/**
 * O assistente ao lado de qualquer tela (ADR 0104). A conversa é a mesma do chat do assistente, com o nível **perguntar**:
 * nada muda sem o clique. A mensagem leva a tela em que o usuário está, à vista e desligável. Antes da primeira pergunta, o
 * painel mostra a saúde do agent-vision, que não depende de agent nenhum.
 */
export function HelpPanel({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation();
  const [chatId, setChatId] = usePersistentState<string | null>("av.help.chat", null);
  const [saved, setSaved] = usePersistentState<Size>("av.layout.help", DEFAULT_SIZE, 300);
  const [withScreen, setWithScreen] = usePersistentState("av.help.screen", true);
  const size = clampSize(saved);
  const chat = useTask(chatId ?? "");
  const conversation = chatId && chat.data ? chat.data : null;
  useShownConversation(conversation?.id);
  const screen = useScreenContext(chatId);
  // A mesma tela não se repete a cada mensagem: só vai de novo quando muda.
  const told = useRef<string | null>(null);
  const decorate = (text: string) => {
    if (!withScreen || !screen || told.current === screen.line) return text;
    told.current = screen.line;
    return text + "\n\n" + screen.line;
  };

  // Flutuando, fica presa no canto inferior direito com tamanho próprio; encaixada, ocupa a posição.
  const floating = useToolWindow()?.floating ?? true;

  return (
    <section
      aria-label={t("help.title")}
      style={floating ? { width: size.w, height: size.h } : undefined}
      className={floating
        ? "border-line bg-bg fixed right-14 bottom-4 z-40 flex max-h-[calc(100dvh-6rem)] max-w-[calc(100vw-2rem)] flex-col overflow-hidden rounded-lg border shadow-xl"
        : "bg-bg flex h-full min-h-0 min-w-0 flex-col"}
    >
      {floating && <ResizeGrip size={size} onResize={setSaved} />}
      <header className="border-line flex items-center gap-2 border-b py-2 ps-5 pe-3">
        <span className="bg-primary/15 text-primary rounded-pill flex size-7 shrink-0 items-center justify-center">
          <SparklesIcon aria-hidden className="size-4" />
        </span>
        <div className="flex min-w-0 flex-col">
          <h2 className="text-sm font-medium">{t("help.title")}</h2>
          <p className="text-muted-fg truncate text-xs">{t("help.subtitle")}</p>
        </div>
        <div className="ms-auto flex items-center">
          {conversation && (
            <Button className={ghost} aria-label={t("help.newConversation")} title={t("help.newConversation")}
              onClick={() => { told.current = null; setChatId(null); }}>
              <PlusIcon aria-hidden className="size-4" />
            </Button>
          )}
          <ToolWindowMenu id="help" />
          <Button className={ghost} aria-label={t("help.close")} title={t("help.close")} onClick={onClose}>
            <XIcon aria-hidden className="size-4" />
          </Button>
        </div>
      </header>
      {screen && <ScreenBar screen={screen} on={withScreen} onChange={setWithScreen} />}
      <div className="min-h-0 flex-1">
        {conversation
          ? <ChatView task={conversation} compact decorate={decorate} />
          : <NewQuestion screen={withScreen ? screen : null} decorate={decorate} onFailed={() => { told.current = null; }} onStarted={setChatId} />}
      </div>
    </section>
  );
}

/** O que o assistente sabe da tela, e o botão que tira isso da mensagem. */
function ScreenBar({ screen, on, onChange }: { screen: ScreenContext; on: boolean; onChange: (on: boolean) => void }) {
  const { t } = useTranslation();
  const Icon = on ? EyeIcon : EyeOffIcon;
  return (
    <PlainButton aria-pressed={on} title={t(on ? "help.screen.on" : "help.screen.off")} onClick={() => onChange(!on)}
      className={cx("border-line hover:bg-muted/60 flex w-full items-center gap-1.5 border-b px-5 py-1.5 text-start text-xs", on ? "text-fg" : "text-muted-fg")}>
      <Icon aria-hidden className={cx("size-3.5 shrink-0", on && "text-primary")} />
      <span className="text-muted-fg shrink-0">{t(on ? "help.screen.seeing" : "help.screen.hidden")}</span>
      <span className={cx("min-w-0 truncate", on ? "font-medium" : "line-through")}>{screen.label}</span>
    </PlainButton>
  );
}

/**
 * Alça no canto superior esquerdo: o painel fica preso no canto inferior direito, então arrastar para
 * cima e para a esquerda aumenta. Setas mudam de 32 em 32 px; duplo clique volta ao tamanho padrão.
 */
function ResizeGrip({ size, onResize }: { size: Size; onResize: (size: Size) => void }) {
  const { t } = useTranslation();
  const drag = useRef<{ x: number; y: number; size: Size } | null>(null);
  const resize = (next: Size) => onResize(clampSize({
    w: Math.min(next.w, window.innerWidth - 32),
    h: Math.min(next.h, window.innerHeight - 96),
  }));

  const onPointerDown = (e: ReactPointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, y: e.clientY, size };
  };
  const onPointerMove = (e: ReactPointerEvent<HTMLButtonElement>) => {
    const start = drag.current;
    if (!start) return;
    resize({ w: start.size.w + (start.x - e.clientX), h: start.size.h + (start.y - e.clientY) });
  };
  const onPointerUp = (e: ReactPointerEvent<HTMLButtonElement>) => {
    drag.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
  };
  const onKeyDown = (e: ReactKeyboardEvent<HTMLButtonElement>) => {
    const delta = { ArrowLeft: [STEP, 0], ArrowRight: [-STEP, 0], ArrowUp: [0, STEP], ArrowDown: [0, -STEP] }[e.key];
    if (!delta) return;
    e.preventDefault();
    resize({ w: size.w + delta[0], h: size.h + delta[1] });
  };

  return (
    <button
      type="button"
      aria-label={t("help.resize")}
      title={t("help.resizeHint")}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
      onKeyDown={onKeyDown}
      onDoubleClick={() => onResize(DEFAULT_SIZE)}
      className="group focus-visible:outline-primary absolute top-0 left-0 z-10 size-4 cursor-nwse-resize touch-none rounded-tl-lg focus-visible:outline-2"
    >
      <span aria-hidden className="border-muted-fg/60 group-hover:border-primary absolute top-1 left-1 size-2 border-t-2 border-l-2" />
    </button>
  );
}

const HELP_DRAFT = "help";

const suggestionsFor = (screen: ScreenContext | null) => [
  ...(screen ? ["help.suggestion." + screen.kind] : []), "help.suggestion.waiting", "help.suggestion.ask", "help.suggestion.schedule",
];

function NewQuestion({ screen, decorate, onFailed, onStarted }: {
  screen: ScreenContext | null;
  decorate: (text: string) => string;
  /** O envio não saiu: a tela precisa ir de novo na próxima. */
  onFailed: () => void;
  onStarted: (taskId: string) => void;
}) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const submit = useSubmitTask();
  const agents = useAgents();
  const ready = agents.isPending || (agents.data ?? []).some((agent) => agent.available);
  const choice = useRunChoice({});
  const [question, setQuestion] = useDraftState(HELP_DRAFT, "prompt", "");
  const [error, setError] = useState<string | null>(null);
  // Cobre também a abertura do assistente, antes do envio: `submit.isPending` só vale depois dela.
  const [sending, setSending] = useDraftState(HELP_DRAFT, "sending", false);
  const draft = useAttachmentDraft((file) => api.uploadPendingAttachment(file), false, HELP_DRAFT, { text: question, setText: setQuestion });
  useDropEmptyDraft(HELP_DRAFT, question !== "" || draft.pending.length > 0);
  const canSend = ready && question.trim() !== "" && !sending && !draft.uploading;

  const send = async (text: string) => {
    if (!ready || !text.trim() || sending) return;
    setError(null);
    setSending(true);
    try {
      const { preset, cwd } = await api.openAssistant({ agent: choice?.agent ?? settings.agent });
      const task = await submit.mutateAsync({
        agent: preset.agent,
        prompt: decorate(text.trim()),
        cwd,
        autonomy: "read_only",
        preset_id: preset.id,
        chat: true,
        // No painel toda mudança pede o clique; o usuário afrouxa na própria conversa.
        meta: { [ASSISTANT_ROLE]: ASSISTANT_CONVERSATION, [ASSISTANT_LEVEL]: "ask" },
        ...(draft.ready.length ? { attachments: draft.ready.map((a) => a.name) } : {}),
      });
      clearDraft(HELP_DRAFT);
      onStarted(task.id);
    } catch (e) {
      onFailed();
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSending(false);
    }
  };

  return (
    <form
      aria-label={t("help.ask")}
      className="flex h-full flex-col gap-4 overflow-y-auto p-3"
      onSubmit={(e) => {
        e.preventDefault();
        void send(question);
      }}
      onDragOver={draft.onDragOver}
      onDrop={draft.onDrop}
    >
      <Health onAsk={ready && !sending ? (text) => void send(text) : undefined} />
      <div className="flex flex-col gap-2">
        <p className="px-1 text-sm">{t(ready ? "help.greeting" : "help.noAgent")}</p>
        {ready && (
          <ul aria-label={t("help.suggestions")} className="flex flex-col gap-1.5">
            {suggestionsFor(screen).map((key) => (
              <li key={key}>
                <PlainButton onClick={() => void send(t(key))} disabled={sending}
                  className="border-line hover:bg-muted w-full rounded-md border px-3 py-2 text-start text-sm disabled:opacity-50">
                  {t(key)}
                </PlainButton>
              </li>
            ))}
          </ul>
        )}
      </div>
      <div className="mt-auto flex flex-col gap-1.5">
        <MessageBox
          draft={draft}
          label={t("help.question")}
          error={error ?? draft.error}
          start={<AttachButton draft={draft} />}
          end={<SendButton disabled={!canSend} label={sending ? t("help.sending") : t("help.send")} />}
        >
          <Textarea
            autoResize
            submitShortcut="enter"
            value={question}
            onValueChange={setQuestion}
            onPaste={draft.onPaste}
            placeholder={t("help.placeholder")}
            className={MESSAGE_FIELD}
          />
        </MessageBox>
        <p className="text-muted-fg px-1 text-xs">{t("help.askFirst")}</p>
      </div>
    </form>
  );
}

/** A saúde do agent-vision, conferida sem agent: o que está errado, onde se resolve e, se houver quem responda, a pergunta pronta. */
function Health({ onAsk }: { onAsk?: (text: string) => void }) {
  const { t } = useTranslation();
  const { problems, connection, checking, unchecked } = useSystemProblems(true);
  const runInTerminal = useRunInTerminal("");
  // Um terminal só abre numa pasta que o daemon conhece; o login não depende de qual.
  const folder = useProjects().data?.[0]?.path;
  // Com o daemon respondendo pela metade, os problemas achados ainda valem mais do que o aviso da conexão.
  const offline = connection.state === "offline" || connection.state === "denied" || (connection.state === "degraded" && problems.length === 0);
  if (offline || ((checking || unchecked) && problems.length === 0)) {
    return (
      <p role="status" className="border-line text-muted-fg flex items-center gap-2 rounded-md border px-3 py-2 text-xs">
        {offline || !checking
          ? <><CircleAlertIcon aria-hidden className="text-failed size-4 shrink-0" />{t(offline ? "settings.system.connection." + connection.state : "help.health.unchecked")}</>
          : <><LoaderIcon aria-hidden className="size-4 shrink-0 animate-spin" />{t("help.health.checking")}</>}
      </p>
    );
  }
  if (problems.length === 0) {
    return (
      <p role="status" className="border-line text-muted-fg flex items-center gap-2 rounded-md border px-3 py-2 text-xs">
        <CircleCheckIcon aria-hidden className="text-completed size-4 shrink-0" />{t("help.health.ok")}
      </p>
    );
  }
  return (
    <section aria-label={t("help.health.title")} className="border-line rounded-md border">
      <ul className="divide-line flex flex-col divide-y">
        {problems.slice(0, PROBLEMS_SHOWN).map((problem) => {
          const text = problemText(t, problem);
          const login = problem.remedies.find((remedy) => remedy.action === "login")?.command;
          const Icon = problem.severity === "error" ? CircleAlertIcon : AlertTriangleIcon;
          return (
            <li key={problem.id} className="flex flex-col gap-1 px-3 py-2 text-xs">
              <span className="flex min-w-0 items-start gap-2">
                <Icon aria-hidden className={cx("mt-px size-3.5 shrink-0", problem.severity === "error" ? "text-failed" : "text-queued")} />
                <span className="min-w-0 break-words">{text}</span>
              </span>
              <span className="flex gap-3 ps-5.5">
                {login && folder && (
                  <PlainButton className="text-primary font-medium hover:underline" title={t("failure.loginHint", { command: login })}
                    onClick={() => void runInTerminal(folder, login, { block: "login", reveal: true })}>{t("failure.login")}</PlainButton>
                )}
                <PlainButton className="text-primary hover:underline" onClick={() => runAction("app.settings", problemTarget(problem))}>{t("help.health.open")}</PlainButton>
                {onAsk && <PlainButton className="text-primary hover:underline" onClick={() => onAsk(t("help.health.question", { problem: text }))}>{t("help.health.ask")}</PlainButton>}
              </span>
            </li>
          );
        })}
      </ul>
      {problems.length > PROBLEMS_SHOWN && (
        <PlainButton className="border-line text-muted-fg hover:text-fg w-full border-t px-3 py-1.5 text-start text-xs"
          onClick={() => runAction("app.settings", { tab: "system" })}>
          {t("help.health.more", { count: problems.length - PROBLEMS_SHOWN })}
        </PlainButton>
      )}
    </section>
  );
}
