import { useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { useParams } from "@tanstack/react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { BotMessageSquareIcon, PlusIcon, SettingsIcon, XIcon } from "lucide-react";
import { api, type Project } from "@/api";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { runAction } from "@/lib/actions";
import { keys as queryKeys, useChats, useProjects, useSubmitTask, useTask } from "@/lib/daemon";
import { clearDraft, useDraftState, useDropEmptyDraft } from "@/lib/drafts";
import { changedOptions, NO_OPTIONS } from "@/lib/task-chat";
import { projectOf } from "@/lib/projects";
import { ChatView } from "./ChatView";
import { AttachButton, MESSAGE_FIELD, MessageBox, SendButton, TurnOptionsButton, useAttachmentDraft, useFileMention, useHistoryKeys } from "./ComposerParts";
import { ToolWindowMenu, useToolWindow } from "./workbench/ToolWindowMenu";

const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";
/** Valor do seletor para a conversa sem projeto (só o code-index). */
const NONE = "none";

/** Tamanho do painel, em px. O CSS ainda limita ao que cabe na janela. */
interface Size {
  w: number;
  h: number;
}
const DEFAULT_SIZE: Size = { w: 416, h: 608 };
const MIN_SIZE: Size = { w: 320, h: 360 };
const STEP = 32;

function clampSize(value: unknown): Size {
  const v = value as Partial<Size> | null;
  const num = (n: unknown, fallback: number, min: number) =>
    typeof n === "number" && Number.isFinite(n) ? Math.max(min, Math.round(n)) : fallback;
  return { w: num(v?.w, DEFAULT_SIZE.w, MIN_SIZE.w), h: num(v?.h, DEFAULT_SIZE.h, MIN_SIZE.h) };
}

/** Projeto da tela atual (visão do projeto, quadro do projeto ou tarefa), se houver. */
function useScreenProject(projects: Project[]): Project | null {
  const params = useParams({ strict: false }) as { projectId?: string; taskId?: string };
  const task = useTask(params.taskId ?? "").data;
  if (params.projectId) return projects.find((p) => p.id === params.projectId) ?? null;
  if (task) return projectOf(task.origin_dir ?? task.cwd, projects) ?? null;
  return null;
}

/**
 * Chat de ajuda flutuante. Cada conversa é uma tarefa `chat` do preset "Assistente code-index"
 * (criado na primeira pergunta se não existir). Sem projeto, roda na pasta própria do assistente e
 * responde só pelo code-index; com projeto, também lê os arquivos dele. A conversa aberta e o
 * tamanho do painel ficam guardados.
 */
export function HelpPanel({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation();
  const projects = useProjects().data ?? [];
  const [chatId, setChatId] = usePersistentState<string | null>("av.help.chat", null);
  const [saved, setSaved] = usePersistentState<Size>("av.layout.help", DEFAULT_SIZE, 300);
  const size = clampSize(saved);
  const chat = useTask(chatId ?? "");
  const conversation = chatId && chat.data ? chat.data : null;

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
          <BotMessageSquareIcon aria-hidden className="size-4" />
        </span>
        <div className="flex min-w-0 flex-col">
          <h2 className="text-sm font-medium">{t("help.title")}</h2>
          <p className="text-muted-fg truncate text-xs">{t("help.subtitle")}</p>
        </div>
        <div className="ms-auto flex items-center">
          {conversation && (
            <Button className={ghost} aria-label={t("help.newConversation")} title={t("help.newConversation")} onClick={() => setChatId(null)}>
              <PlusIcon aria-hidden className="size-4" />
            </Button>
          )}
          <ToolWindowMenu id="help" />
          <Button className={ghost} aria-label={t("help.close")} title={t("help.close")} onClick={onClose}>
            <XIcon aria-hidden className="size-4" />
          </Button>
        </div>
      </header>
      <div className="min-h-0 flex-1">
        {conversation
          ? <ChatView task={conversation} compact />
          : <NewQuestion projects={projects} onStarted={setChatId} />}
      </div>
    </section>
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

function NewQuestion({ projects, onStarted }: { projects: Project[]; onStarted: (taskId: string) => void }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const submit = useSubmitTask();
  const screen = useScreenProject(projects);
  // A escolha feita aqui vale para as próximas conversas; sem escolha, sugere o projeto da tela.
  const [stored, setStored] = usePersistentState<string | null>("av.help.project", null);
  const choice = stored ?? screen?.id ?? NONE;
  const project = choice === NONE ? null : (projects.find((p) => p.id === choice) ?? null);
  const [question, setQuestion] = useDraftState(HELP_DRAFT, "prompt", "");
  const [error, setError] = useState<string | null>(null);
  const [options, setOptions] = useDraftState(HELP_DRAFT, "options", NO_OPTIONS);
  // Cobre também a busca do preset, antes do envio: `submit.isPending` só vale depois dela.
  const [sending, setSending] = useDraftState(HELP_DRAFT, "sending", false);
  const draft = useAttachmentDraft((file) => api.uploadPendingAttachment(file), false, HELP_DRAFT, { text: question, setText: setQuestion });
  useDropEmptyDraft(HELP_DRAFT, question !== "" || draft.pending.length > 0);
  const history = [...new Set((useChats().data ?? []).map((chat) => chat.prompt.trim()).filter(Boolean))];
  const historyKeys = useHistoryKeys(history, question, setQuestion);
  const mention = useFileMention(project?.id, question, setQuestion);
  // O preset do assistente só é buscado (e criado, na primeira vez) quando o usuário abre as opções.
  const [wantAssistant, setWantAssistant] = useState(false);
  const assistant = useQuery({ queryKey: ["code-index-assistant"], queryFn: api.codeIndexAssistant, enabled: wantAssistant, staleTime: 60_000 }).data;
  const connection = useQuery({ queryKey: queryKeys.codeIndexSettings, queryFn: api.codeIndex, staleTime: 60_000 }).data;
  const indexReady = connection ? connection.settings.enabled && !connection.connection.problem : true;
  // Sem projeto e sem índice, o assistente não teria de onde tirar a resposta.
  const nothingToRead = !project && !indexReady;
  const canSend = !nothingToRead && question.trim() !== "" && !sending && !draft.uploading;
  const suggestions = project
    ? [t("help.suggestion.where"), t("help.suggestion.project", { project: project.name }), t("help.suggestion.who", { project: project.name })]
    : [t("help.suggestion.where"), t("help.suggestion.repo"), t("help.suggestion.lib")];

  const send = async (text: string) => {
    if (nothingToRead || !text.trim() || sending) return;
    setError(null);
    setSending(true);
    try {
      const { preset, cwd } = await api.codeIndexAssistant();
      void qc.invalidateQueries({ queryKey: queryKeys.presets });
      const changed = changedOptions(preset, options);
      const task = await submit.mutateAsync({
        agent: preset.agent,
        ...(changed.model !== undefined ? { model: changed.model } : {}),
        ...(changed.effort !== undefined ? { effort: changed.effort } : {}),
        autonomy: preset.autonomy,
        preset_id: preset.id,
        chat: true,
        chat_kind: "help",
        cwd: project?.path ?? cwd,
        prompt: text.trim(),
        ...(draft.ready.length ? { attachments: draft.ready.map((a) => a.name) } : {}),
      });
      clearDraft(HELP_DRAFT);
      onStarted(task.id);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSending(false);
    }
  };

  return (
    <form
      aria-label={t("help.ask")}
      className="flex h-full flex-col gap-3 overflow-y-auto p-3"
      onSubmit={(e) => {
        e.preventDefault();
        void send(question);
      }}
      onDragOver={draft.onDragOver}
      onDrop={draft.onDrop}
    >
      <div className="flex flex-col gap-2 text-sm">
        <p>{t("help.greeting")}</p>
        {!indexReady && (
          <div className="bg-queued/10 text-queued flex items-start gap-2 rounded-md p-2 text-xs">
            <p className="flex-1">{project ? t("help.noIndex") : t("help.noIndexNoProject")}</p>
            <Button className="h-auto shrink-0 px-2 py-1 text-xs" onClick={() => runAction("app.settings")}>
              <SettingsIcon aria-hidden className="size-3.5" /> {t("help.configure")}
            </Button>
          </div>
        )}
      </div>
      <ul aria-label={t("help.suggestions")} className="flex flex-col gap-1.5">
        {suggestions.map((text) => (
          <li key={text}>
            <button
              type="button"
              onClick={() => void send(text)} disabled={nothingToRead || sending}
              className="border-line hover:bg-muted w-full rounded-md border px-3 py-2 text-start text-sm disabled:opacity-50"
            >
              {text}
            </button>
          </li>
        ))}
      </ul>
      <div className="mt-auto flex flex-col gap-2">
        <MessageBox
          draft={draft}
          label={t("help.question")}
          error={error ?? draft.error}
          start={
            <>
              <AttachButton draft={draft} />
              {mention.picker}
            </>
          }
          end={
            <>
              <TurnOptionsButton
                agent={assistant?.preset.agent ?? null}
                base={assistant?.preset ?? { autonomy: "read_only", model: null, effort: null }}
                options={options}
                setOptions={setOptions}
                onOpen={() => setWantAssistant(true)}
              />
              <SendButton disabled={!canSend} label={sending ? t("help.sending") : t("help.send")} />
            </>
          }
        >
          <Textarea
            autoResize
            submitShortcut="enter"
            value={question}
            ref={mention.ref}
            onValueChange={(value) => {
              mention.detect(value);
              historyKeys.onChange(value);
            }}
            onBlur={mention.onBlur}
            onKeyDown={historyKeys.onKeyDown}
            onPaste={draft.onPaste}
            placeholder={t("help.placeholder")}
            className={MESSAGE_FIELD}
          />
        </MessageBox>
        <Select
          value={choice}
          onValueChange={(value) => typeof value === "string" && setStored(value)}
          items={[{ value: NONE, label: t("help.noProject") }, ...projects.map((p) => ({ value: p.id, label: p.name }))]}
        >
          <SelectTrigger aria-label={t("help.context")} title={t("help.contextHint")} className="h-8 min-w-0 justify-between text-xs">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={NONE}>{t("help.noProject")}</SelectItem>
            {projects.map((p) => <SelectItem key={p.id} value={p.id}>{p.name}</SelectItem>)}
          </SelectContent>
        </Select>
      </div>
    </form>
  );
}
