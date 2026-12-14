import { useEffectiveProjects } from "@/lib/workspaces";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { FileTextIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Select, SelectContent, SelectItem, SelectLabel, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { Textarea } from "@ui-sdk/react/textarea";
import { AGENT_LABEL, api, isIdle, type AgentKind, type Attachment, type PlannedWorkChildInput, type PlannedWorkItem } from "@/api";
import { attachmentLabel, canOpenInTab, isImage, useAttachment } from "@/lib/attachments";
import { eventsQuery, useAgents, useModels, useSendMessage, useSubmitTask, useTask, useTaskPartial } from "@/lib/daemon";
import {
  ASSISTANT_INSTRUCTIONS, assistantPrompt, assistantReplies, liveReplyText, parseAssistantReply,
  sameDraftValue, validProposal, type WorkDraft, type WorkProposal,
} from "@/lib/planned-work-assistant";
import { useUserSettings } from "@/lib/settings-context";
import { AttachButton, MESSAGE_FIELD, MessageBox, SendButton, useAttachmentDraft, useFileMention, useHistoryKeys } from "./ComposerParts";
import { Markdown } from "./Content";
import { ModelFields } from "./ModelFields";

interface Exchange {
  question: string;
  attachments: Attachment[];
  prompt: string;
  draft: WorkDraft;
  turn: number;
}

export function PlannedWorkAssistant({ open, projectId, itemId, items, draft, apply, initialQuestion = "" }: {
  open: boolean;
  projectId: string;
  itemId?: string;
  items: PlannedWorkItem[];
  draft: WorkDraft;
  apply: (proposal: WorkProposal) => void;
  initialQuestion?: string;
}) {
  const { t } = useTranslation();
  const heading = useId();
  const settings = useUserSettings();
  const project = useEffectiveProjects().find((candidate) => candidate.id === projectId);
  const agentsQuery = useAgents();
  const agents = (agentsQuery.data ?? []).filter((agent) => agent.available);
  const preferred = project?.defaults?.agent ?? settings.agent;
  const [selection, setSelection] = useState<{ agent: AgentKind; model?: string | null; effort?: string | null }>();
  const [question, setQuestion] = useState(initialQuestion);
  const [taskId, setTaskId] = useState("");
  const [exchanges, setExchanges] = useState<Exchange[]>([]);
  const log = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const submit = useSubmitTask();
  const send = useSendMessage();
  const taskQuery = useTask(taskId);
  const task = taskQuery.data;
  const eventsQueryResult = useQuery({ ...eventsQuery(taskId), enabled: !!taskId });
  const events = eventsQueryResult.data;
  const partial = useTaskPartial(taskId);
  const replies = useMemo(() => assistantReplies(events ?? []), [events]);
  const conversation = task ?? submit.data;
  const agent = conversation?.agent ?? agents.find(({ kind }) => kind === (selection?.agent ?? preferred))?.kind ?? agents[0]?.kind;
  const choices = selection?.agent === agent ? selection : undefined;
  const model = choices?.model !== undefined ? choices.model : (agent && settings.defaultModels[agent]) || null;
  const effort = choices?.effort ?? null;
  const { data: catalog } = useModels(agent ?? preferred, false);
  const usedModel = conversation?.model_used ?? conversation?.model;
  const modelName = usedModel
    ? catalog?.find(({ id }) => id === usedModel)?.name ?? usedModel
    : catalog?.find(({ default: isDefault }) => isDefault)?.name ?? t("delegate.defaultModel");
  const sessionLabel = conversation && t("plannedWork.assistant.session", {
    agent: AGENT_LABEL[conversation.agent], model: modelName,
  });
  const current = exchanges.at(-1);
  const terminal = !!current && (!!replies.get(current.prompt)?.status ||
    (!!task && task.turns === current.turn && isIdle(task.status)));
  const pending = !!current && !terminal && task !== null && !taskQuery.isError;
  const restart = !!taskId && (task === null || (terminal && !task?.session_id));
  const [requestPending, setRequestPending] = useState(false);
  const attachments = useAttachmentDraft(
    (file) => taskId ? api.uploadAttachment(taskId, file) : api.uploadPendingAttachment(file),
    requestPending || restart || !project || !agent,
  );
  const history = useMemo(() => exchanges.map(({ question }) => question).reverse(), [exchanges]);
  const historyKeys = useHistoryKeys(history, question, setQuestion);
  const mention = useFileMention(project?.id, question, historyKeys.onChange);
  const canSend = (!!question.trim() || attachments.ready.length > 0) && !!project && !requestPending && !pending && !restart && !attachments.uploading &&
    (taskId ? !!task : !!agent);
  const error = taskQuery.error ?? eventsQueryResult.error ?? agentsQuery.error;
  const partialText = pending && current && replies.has(current.prompt) && partial && !partial.thinking
    ? liveReplyText(partial.text) : "";

  useEffect(() => {
    const element = log.current;
    if (element && follow.current) element.scrollTop = element.scrollHeight;
  }, [exchanges, events, terminal, partialText]);

  const ask = async () => {
    const text = question.trim();
    if (!canSend || !agent || !project) return;
    const prompt = assistantPrompt(text || t("plannedWork.assistant.attachmentOnly"), draft, items, itemId, (task?.turns ?? 0) + 1);
    const ready = attachments.ready;
    const files = ready.length ? { attachments: ready.map(({ name }) => name) } : {};
    const kept = attachments.take();
    setRequestPending(true);
    try {
      const response = taskId ? await send.mutateAsync({ id: taskId, text: prompt, ...files }) : await submit.mutateAsync({
        agent,
        model,
        effort,
        cwd: project.path,
        chat: true,
        chat_kind: "planning",
        autonomy: "read_only",
        isolated: false,
        delegates_to: [],
        connections: [],
        skills: [],
        prompt,
        instructions: ASSISTANT_INSTRUCTIONS,
        role: t("plannedWork.assistant.title"),
        ...files,
      });
      follow.current = true;
      setTaskId(response.id);
      setExchanges((previous) => [...previous, { question: text, attachments: ready, prompt, draft, turn: response.turns }]);
      setQuestion((latest) => latest.trim() === text ? "" : latest);
      historyKeys.reset();
    } catch {
      attachments.restore(kept);
    } finally {
      setRequestPending(false);
    }
  };

  return (
    <section aria-labelledby={heading} className="border-line bg-muted/30 flex h-110 min-w-0 flex-col gap-3 rounded-lg border p-3 lg:h-full lg:min-h-0">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <h3 id={heading} className="text-sm font-semibold">{t("plannedWork.assistant.title")}</h3>
        {taskId ? (
          <span className="text-muted-fg min-w-0 truncate text-xs" title={sessionLabel}>{sessionLabel}</span>
        ) : agent && (
          <fieldset disabled={requestPending} className="grid w-full min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,8.5rem),1fr))] gap-2">
            <div className="flex min-w-0 flex-col gap-[calc(var(--ui-spacing)*1.5)]">
              <Select value={agent} items={agents.map(({ kind, label }) => ({ value: kind, label }))}
                onValueChange={(value) => { if (value && value !== agent) setSelection({ agent: value }); }}>
                <SelectLabel>{t("plannedWork.assistant.agent")}</SelectLabel>
                <SelectTrigger className="w-full"><SelectValue /></SelectTrigger>
                <SelectContent>{agents.map(({ kind, label }) => <SelectItem key={kind} value={kind}>{label}</SelectItem>)}</SelectContent>
              </Select>
            </div>
            <ModelFields agent={agent} enabled={open && agents.some(({ kind }) => kind === agent)} model={model} effort={effort}
              onModelChange={(value) => setSelection((previous) => ({
                agent, effort: previous?.agent === agent ? previous.effort : null, model: value,
              }))}
              onEffortChange={(value) => setSelection((previous) => ({
                agent, model: previous?.agent === agent ? previous.model : undefined, effort: value,
              }))} />
          </fieldset>
        )}
      </header>
      <div ref={log} tabIndex={0} role="log" aria-labelledby={heading} className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto overscroll-contain [overflow-wrap:anywhere]"
        onScroll={(event) => {
          const { scrollHeight, scrollTop, clientHeight } = event.currentTarget;
          follow.current = scrollHeight - scrollTop - clientHeight < 32;
        }}>
        {exchanges.length === 0 && <p className="text-muted-fg text-sm">{t("plannedWork.assistant.hint")}</p>}
        {exchanges.map((exchange) => {
          const reply = replies.get(exchange.prompt);
          const isCurrent = exchange === current;
          const status = reply?.status ?? (isCurrent && terminal ? task?.status : undefined);
          const failure = status === "failed" || status === "cancelled";
          // O turno acabou bem, mesmo que a tarefa ainda espere subtarefas ou revisão.
          const answered = !!status && isIdle(status) && !failure;
          const raw = reply?.result ?? (reply?.messages.length ? reply.messages.join("\n\n") : undefined) ??
            (answered && isCurrent ? task?.summary : undefined) ?? "";
          const { text, proposals } = answered ? parseAssistantReply(raw)
            : { text: liveReplyText(raw), proposals: [] };
          return (
            <div key={exchange.prompt} className="flex flex-col gap-2">
              <div className="bg-muted max-w-full self-end rounded-lg px-3 py-2 text-sm">
                <p className="whitespace-pre-wrap">{exchange.question}</p>
                {exchange.attachments.length > 0 && (
                  <ul aria-label={t("task.composer.attachments")} className="mt-2 flex flex-wrap gap-2">
                    {exchange.attachments.map((attachment) => (
                      <SentAttachment key={attachment.name} taskId={taskId} attachment={attachment} />
                    ))}
                  </ul>
                )}
              </div>
              {text && <Markdown text={text} className="text-sm" />}
              {proposals.filter((proposal) => validProposal(proposal, draft, items, itemId)).map((proposal) => (
                <Proposal key={proposal.field} proposal={proposal} draft={draft} base={exchange.draft} items={items} apply={apply} />
              ))}
              {failure && <p className="text-failed text-sm">{reply?.error ?? (isCurrent ? task?.summary : null) ?? t("plannedWork.assistant.failed")}</p>}
              {answered && !text && proposals.length === 0 && <p className="text-muted-fg text-sm">{t("plannedWork.assistant.noAnswer")}</p>}
            </div>
          );
        })}
        {partialText && <Markdown text={partialText} className="text-sm" live />}
        {pending && !partialText && <p role="status" className="text-muted-fg text-sm">{t("plannedWork.assistant.waiting")}</p>}
      </div>
      {error && <p role="alert" className="text-failed text-sm">{error.message}</p>}
      {!agent && agentsQuery.isSuccess && !taskId && <p className="text-muted-fg text-sm">{t("plannedWork.assistant.noAgent")}</p>}
      {restart && <Button onClick={() => {
        setTaskId("");
        setExchanges([]);
        attachments.take();
        historyKeys.reset();
        send.reset();
        submit.reset();
      }} disabled={requestPending}>{t("plannedWork.assistant.restart")}</Button>}
      <form className="max-h-[60%] overflow-y-auto overscroll-contain"
        onSubmit={(event) => { event.preventDefault(); void ask(); }}
        onDragOver={attachments.onDragOver}
        onDrop={attachments.onDrop}>
        <MessageBox
          draft={attachments}
          label={t("plannedWork.assistant.question")}
          error={submit.error?.message ?? send.error?.message ?? attachments.error}
          start={<><AttachButton draft={attachments} />{mention.picker}</>}
          end={<SendButton disabled={!canSend} label={t("plannedWork.assistant.send")} confirm={t("plannedWork.assistant.send")} />}
        >
          <Textarea
            ref={mention.ref}
            autoResize
            submitShortcut="enter"
            value={question}
            onValueChange={(value) => {
              mention.detect(value);
              historyKeys.onChange(value);
            }}
            onBlur={mention.onBlur}
            onKeyDown={historyKeys.onKeyDown}
            onPaste={attachments.onPaste}
            placeholder={t("plannedWork.assistant.placeholder")}
            className={MESSAGE_FIELD}
          />
        </MessageBox>
      </form>
    </section>
  );
}

/** Um anexo enviado: miniatura ou cartão, que abre numa aba nova. SVG fica só na miniatura, sem abrir como documento
 * (`canOpenInTab`); a imagem que o navegador não desenha vira o cartão. */
function SentAttachment({ taskId, attachment }: { taskId: string; attachment: Attachment }) {
  const { t } = useTranslation();
  const { url, type } = useAttachment(taskId, attachment.name);
  const [broken, setBroken] = useState(false);
  const name = attachmentLabel(attachment.name);
  const content = isImage(attachment.mime) && !broken
    ? <img src={url ?? undefined} alt={name} onError={() => setBroken(true)} className="size-16 object-cover" />
    : <><FileTextIcon aria-hidden className="ms-2 size-4 shrink-0" /><span className="py-2 pe-2">{name}</span></>;
  return (
    <li className="border-line bg-bg max-w-full overflow-hidden rounded-md border text-xs">
      {!url ? <span className="block px-2 py-2">{name}</span>
        : canOpenInTab(type) ? (
          <a href={url} target="_blank" rel="noreferrer" aria-label={t("transcript.openAttachment", { name })}
            className="flex items-center gap-2">{content}</a>
        ) : <span className="flex items-center gap-2">{content}</span>}
    </li>
  );
}

function Proposal({ proposal, draft, base, items, apply }: {
  proposal: WorkProposal;
  draft: WorkDraft;
  base: WorkDraft;
  items: PlannedWorkItem[];
  apply: (proposal: WorkProposal) => void;
}) {
  const { t } = useTranslation();
  const { field, value } = proposal;
  const label = t(`plannedWork.${{
    title: "itemTitle", description: "description", criteria: "criteria", parent_id: "parent",
    dependencies: "dependencies", children: "children.title",
  }[field]}`);
  const titleOf = (id: string) => items.find((item) => item.id === id)?.title ?? id;
  const display = proposal.field === "parent_id" ? (proposal.value === null ? t("plannedWork.noParent") : titleOf(proposal.value))
    : proposal.field === "dependencies" ? (proposal.value.map(titleOf).join("\n") || t("plannedWork.noDependencies"))
    : proposal.field === "children" ? null
    : proposal.value || t("plannedWork.assistant.clear");
  const unchanged = sameDraftValue(draft[field], value);
  const stale = draft.kind !== base.kind || !sameDraftValue(draft[field], base[field]);
  return (
    <div className="border-line bg-bg flex flex-col gap-2 rounded-lg border px-3 py-2">
      <p className="text-xs font-semibold">{t("plannedWork.assistant.proposal", { field: label })}</p>
      {proposal.field === "children" && proposal.value.length > 0
        ? <ProposedChildren children={proposal.value} />
        : <p className="text-sm whitespace-pre-wrap">{display ?? t("plannedWork.children.empty")}</p>}
      {unchanged || stale ? <p className="text-muted-fg text-xs">{t(unchanged ? "plannedWork.assistant.inDraft" : "plannedWork.assistant.stale")}</p> : (
        <Button className="self-start" aria-label={t("plannedWork.assistant.applyField", { field: label })} onClick={() => apply(proposal)}>
          {t("plannedWork.assistant.apply")}
        </Button>
      )}
    </div>
  );
}

function ProposedChildren({ children }: { children: PlannedWorkChildInput[] }) {
  const { t } = useTranslation();
  const occurrences = new Map<string, number>();
  return (
    <ul className="flex flex-col gap-2 border-s border-line ps-3 text-sm">
      {children.map((child) => {
        const identity = JSON.stringify([child.kind, child.title]);
        const occurrence = (occurrences.get(identity) ?? 0) + 1;
        occurrences.set(identity, occurrence);
        return (
          <li key={`${identity}:${occurrence}`} className="flex flex-col gap-1">
            <p><span className="text-muted-fg text-xs">{t(`plannedWork.kind.${child.kind}`)} · </span>{child.title}</p>
            {child.description && <p className="whitespace-pre-wrap">{child.description}</p>}
            {!!child.criteria?.length && (
              <ul aria-label={t("plannedWork.criteria")} className="list-disc ps-5">
                {child.criteria.map((criterion) => <li key={criterion}>{criterion}</li>)}
              </ul>
            )}
            {!!child.children?.length && <ProposedChildren children={child.children} />}
          </li>
        );
      })}
    </ul>
  );
}
