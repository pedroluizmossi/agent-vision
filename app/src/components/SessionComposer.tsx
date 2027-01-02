import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "@tanstack/react-router";
import type { UIMessage } from "@tanstack/ai";
import { Textarea } from "@ui-sdk/react/textarea";
import { AGENT_LABEL, api, type AgentKind, type Autonomy, type Project } from "@/api";
import { conversationRoute } from "@/lib/chats";
import { useAgents, useContinueSession, usePrefetchModels } from "@/lib/daemon";
import { clearDraft, sessionDraftScope, useDraftState, useDropEmptyDraft } from "@/lib/drafts";
import { useSessionElsewhere, type LocalSession } from "@/lib/sessions";
import { useUserSettings } from "@/lib/settings-context";
import { NO_OPTIONS } from "@/lib/task-chat";
import { useSessionDraft } from "@/lib/task-workspace";
import { workbenchTabs } from "@/lib/workbench-tabs";
import { userHistory } from "@/lib/transcript";
import { ComposerLine, LineAutonomy, LineSelect } from "./ComposerLine";
import { AttachButton, MESSAGE_FIELD, MessageBox, SendButton, TurnOptionsButton, useAttachmentDraft, useFileMention, useHistoryKeys } from "./ComposerParts";
import { useContextDraft } from "./ContextChips";
import { AgentFace } from "./TaskFace";

/**
 * O campo de resposta de uma sessão local. A sessão é só lida: a primeira mensagem a continua como chat e abre a
 * conversa dele. Outro agent recebe o histórico como contexto (ADR 0049).
 */
export function SessionComposer({ session, project, messages }: {
  session: LocalSession;
  project: Project | undefined;
  messages: ReadonlyArray<UIMessage>;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const settings = useUserSettings();
  const scope = sessionDraftScope(session.agent, session.id);
  const { text, setText, forget } = useSessionDraft(session.agent, session.id);
  const [chosen, setChosen] = useDraftState<AgentKind | null>(scope, "agent", null);
  const [chosenAutonomy, setAutonomy] = useDraftState<Autonomy | null>(scope, "autonomy", null);
  const [options, setOptions] = useDraftState(scope, "options", NO_OPTIONS);
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useDraftState(scope, "sending", false);
  const start = useContinueSession();
  const prefetch = usePrefetchModels();
  const agents = (useAgents().data ?? []).filter((a) => a.available).map((a) => a.kind);
  const agent = chosen ?? session.agent;
  const agentOk = agents.includes(agent);
  const autonomy = chosenAutonomy ?? project?.defaults?.autonomy ?? settings.autonomy;
  const draft = useAttachmentDraft((file) => api.uploadPendingAttachment(file), false, scope, { text, setText });
  const context = useContextDraft({ projectId: project?.id, scope });
  useDropEmptyDraft(scope, text !== "" || draft.pending.length > 0 || context.hasItems);
  const history = useMemo(() => userHistory(messages), [messages]);
  const keys = useHistoryKeys(history, text, setText, context.recall);
  const mention = useFileMention(project?.id, text, setText, undefined, undefined, context);
  const elsewhere = useSessionElsewhere(session);
  const canSend = agentOk && (text.trim() !== "" || context.hasItems) && !context.over && !context.busy && !sending && !draft.uploading;

  // Dois envios antes de a tela redesenhar abririam duas conversas na mesma sessão.
  const inFlight = useRef(false);
  const send = async () => {
    if (!canSend || inFlight.current) return;
    inFlight.current = true;
    setError(null);
    setSending(true);
    try {
      const parts = await context.resolve();
      const task = await start.mutateAsync({
        agent: session.agent,
        sessionId: session.id,
        to: agent,
        prompt: text.trim(),
        ...(parts.length && { parts }),
        autonomy,
        chat: true,
        ...(options.model ? { model: options.model } : {}),
        ...(options.effort ? { effort: options.effort } : {}),
        ...(draft.ready.length ? { attachments: draft.ready.map((a) => a.name) } : {}),
      });
      context.clear();
      clearDraft(scope);
      forget();
      const to = conversationRoute(task);
      workbenchTabs.replaceActive(`/sessions/${session.agent}/${session.id}`, to.replace("$taskId", task.id));
      void navigate({ to, params: { taskId: task.id }, search: (s) => s });
    } catch (e) {
      setError((e instanceof Error && e.message) || t("session.continueError"));
    } finally {
      inFlight.current = false;
      setSending(false);
    }
  };

  return (
    <form
      aria-label={t("session.reply")}
      className="min-h-0 max-w-full overflow-y-auto overscroll-y-contain pt-2 pb-3"
      style={{ width: "var(--av-transcript-w, 100%)" }}
      onSubmit={(e) => {
        e.preventDefault();
        void send();
      }}
      onDragOver={draft.onDragOver}
      onDrop={draft.onDrop}
    >
      <div className="mx-auto flex max-w-4xl flex-col gap-2 px-4 md:px-8">
        {elsewhere && <p role="status" className="text-cancelled px-2 text-xs">{t(`session.elsewhere.${elsewhere}`)}</p>}
        <MessageBox
          draft={draft}
          label={t("panel.chatPrompt")}
          error={error ?? draft.error}
          start={<>
            <AttachButton draft={draft} />
            {mention.picker}
          </>}
          end={<>
            <TurnOptionsButton
              agent={agentOk ? agent : null}
              account={agent === session.agent ? session.account : undefined}
              base={{ autonomy, model: null, effort: null }}
              options={options}
              setOptions={setOptions}
            />
            <SendButton disabled={!canSend} label={t("session.replySend")} title={t("session.replySend")} />
          </>}
        >
          {context.chips}
          <Textarea
            readOnly={context.busy}
            autoResize
            submitShortcut="enter"
            value={text}
            ref={mention.ref}
            onValueChange={(value) => {
              mention.detect(value);
              keys.onChange(value);
            }}
            onBlur={mention.onBlur}
            onKeyDown={keys.onKeyDown}
            onPaste={draft.onPaste}
            placeholder={t("session.replyPlaceholder")}
            className={MESSAGE_FIELD}
          />
        </MessageBox>
        <ComposerLine>
          <LineSelect
            label={t("session.continueWith")}
            title={t(agent === session.agent ? "session.resumeHint" : "session.handoffHint", { agent: AGENT_LABEL[session.agent] })}
            value={agent}
            items={[session.agent, ...agents.filter((kind) => kind !== session.agent)].map((kind) => ({
              value: kind,
              label: AGENT_LABEL[kind],
              detail: t(kind === session.agent ? "session.resumeHint" : "session.handoffHint", { agent: AGENT_LABEL[session.agent] }),
            }))}
            icon={<AgentFace agent={agent} size="xs" />}
            tone={agent === session.agent ? undefined : "changed"}
            onChange={(value) => {
              setChosen(value as AgentKind);
              prefetch(value as AgentKind);
              // Modelo e esforço são do catálogo de cada CLI.
              setOptions(NO_OPTIONS);
            }}
          />
          <LineAutonomy value={autonomy} onChange={setAutonomy} />
        </ComposerLine>
      </div>
    </form>
  );
}

/** No lugar do campo quando a sessão já é de uma conversa do app: responder é lá, e não numa segunda cópia. */
export function SessionOwner({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  return (
    <p role="note" className="text-muted-fg border-line flex flex-wrap items-center justify-center gap-2 border-t px-4 py-3 text-sm">
      {t("session.owned")}
      <Link to="/tasks/$taskId" params={{ taskId }} search={(s) => s} className="text-primary underline">{t("session.openOwner")}</Link>
    </p>
  );
}
