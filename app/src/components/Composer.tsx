import { AssistantActions } from "./AssistantActions";
import { canResume } from "@/lib/bulk";
import { assistantMention, isAssistantConversation, isDirectOrchestration, showsAssistantActions } from "@/lib/assistant";
import { useEffect, useMemo, useRef, useState } from "react";
import type { UIMessage } from "@tanstack/ai";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "@ui-sdk/react/toast";
import { ArrowDownIcon, ArrowUpIcon, BrainIcon, CornerRightDownIcon, CheckIcon, HourglassIcon, ListPlusIcon, LoaderCircleIcon, PencilIcon, RotateCcwIcon, SendHorizontalIcon, ShieldQuestionIcon, SquareIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Textarea } from "@ui-sdk/react/textarea";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { AGENT_LABEL, api, isIdle, isSettled, type Attachment, type Autonomy, type Task } from "@/api";
import type { ProviderRetry } from "@/bindings/core";
import { answeredByField, optionAnswer, questionsForUser, type AnswerChoice } from "@/lib/asked-question";
import { nextMode } from "@/lib/autonomy";
import { useAgentFeature, useBots, useCancelTask, useClaudeAccounts, useModels, useMoveToBackground, useProjects, useQueueAction, useRunBot, useTaskTree, useUnqueueMessage, useTaskEvents } from "@/lib/daemon";
import { botMention } from "@/lib/bot-mention";
import { useContextDraft } from "./ContextChips";
import { DueCommands, useDueCommands } from "./CommandResults";
import { refreshTaskCommands, splitCommandResults } from "@/lib/command-results";
import type { BotContinuation } from "./BotRequestCards";
import { MODE_EVENT, STOP_EVENT } from "@/lib/app-actions";
import { planOf, visiblePlan } from "@/lib/plan";
import { ConversationUsage } from "./ConversationUsage";
import { commandsOf, isCommand } from "@/lib/slash-commands";
import { useUserSettings } from "@/lib/settings-context";
import { useSlashCommands } from "./SlashCommandPicker";
import { QUESTION_TOOL } from "@/lib/questions";
import { openPermission } from "@/lib/transcript";
import { backgroundKind, runningBackground } from "@/lib/background";
import { useSubagentScope } from "./SubagentScope";
import { turnStatus, type PartialMode, type TurnStatus } from "@/lib/turn-status";
import { PermissionCard } from "./PermissionCard";
import { retryText } from "./WaitReason";
import { PlanBox } from "./PlanBox";
import { modelSwitchRereads, taskCacheTtl } from "@/lib/prompt-cache";
import { useWarmOnTyping } from "@/lib/warm";
import { cx } from "@/lib/cx";
import { shortDetail } from "@/lib/work-steps";
import { taskRoots } from "./ChangedFiles";
import { shiftImageMarks } from "@/lib/image-marks";
import { useNow } from "@/hooks/use-now";
import { basename, count, elapsed, timeOfDay } from "@/lib/format";
import { projectOf } from "@/lib/projects";
import { useFlip } from "@/lib/use-flip";
import type { Startup } from "@/lib/agent-startup";
import { StartupHelp } from "./StartupHelp";
import { taskDraftScope, useDraftState } from "@/lib/drafts";
import { useTaskDraft } from "@/lib/task-workspace";
import { runsCommand } from "@/lib/permissions";
import { catalogName } from "@/lib/model-variants";
import { answeredAsChosen, changedOptions, NO_OPTIONS, queuedEffort, type LastRequest, type TurnOptions } from "@/lib/task-chat";
import { ComposerLine, LineAutonomy } from "./ComposerLine";
import {
  AttachButton,
  TOOL_BUTTON,
  MESSAGE_FIELD,
  MessageBox,
  SendButton,
  TurnOptionsButton,
  imagesOf,
  useAttachmentDraft,
  useFileMention,
  useHistoryKeys,
} from "./ComposerParts";
import { AnswerOptions, AnswerQuestion } from "./AnswerQuestion";
import { AgentFace } from "./TaskFace";

/**
 * Campo para continuar a conversa. Com a tarefa rodando, a mensagem vai para a fila do daemon e entra no
 * turno depois da etapa atual (ou espera o fim dele, por `messageDuringTurn`); parada, vai na hora, com as opções do turno (modelo e esforço no botão, autonomia na linha). O
 * texto só sai do campo quando o envio dá certo. ↑ e ↓ com o campo vazio (ou mostrando o histórico)
 * percorrem os pedidos anteriores. Arquivos de qualquer tipo entram por colar, arrastar ou pelo
 * botão; `@` (ou o botão **Arquivo**) cita um arquivo do projeto.
 */
export function Composer({
  task,
  columnWidth,
  inputRef,
  startup,
  partialMode,
  history,
  lastRequest,
  closed,
  onSend,
  messages = [],
  continuing: continuation = null,
  onContinuingChange,
}: {
  task: Task;
  columnWidth?: number | string;
  inputRef?: React.Ref<HTMLTextAreaElement>;
  startup: Startup | null;
  partialMode?: PartialMode;
  history: string[];
  lastRequest: LastRequest | null;
  closed: boolean;
  onSend: (text: string, attachments: Attachment[], options: TurnOptions, question?: number) => Promise<unknown>;
  /** A conversa: dela saem a linha do que o turno faz e o pedido de permissão aberto, que fica no lugar do campo. */
  messages?: ReadonlyArray<UIMessage>;
  /**
   * "Responder ao bot" do cartão no histórico (`useBotRequestItems`): quem monta a conversa guarda, e o próximo
   * `@<bot>` daquele bot continua a mesma execução. Mudou para um pedido, o campo ganha o foco.
   */
  continuing?: BotContinuation | null;
  onContinuingChange?: (next: BotContinuation | null) => void;
}) {
  const { t } = useTranslation();
  const running = !isIdle(task.status);
  const enters = useUserSettings().messageDuringTurn === "enter";
  const { text, setText } = useTaskDraft(task);
  const scope = taskDraftScope(task.id);
  const status = useMemo(() => {
    const now = turnStatus(task, messages, partialMode);
    return now?.kind === "tool" ? { ...now, detail: shortDetail(now.detail, taskRoots(task)) } : now;
  }, [task, messages, partialMode]);
  const events = useTaskEvents(task.id).data;
  const working = useSubagentScope()?.rows.some((row) => row.status === "running") ?? false;
  const background = useMemo(() => backgroundKind(runningBackground(task, events), working), [task, events, working]);
  const permission = useMemo(() => task.status === "running" ? openPermission(messages) : null, [task.status, messages]);
  // As perguntas que o agent registrou, e a do fim do turno, em que a outra resposta é o próprio campo.
  const questions = questionsForUser(task);
  const asked = questions.find((q) => q.number == null)?.asked;
  // Com uma pergunta registrada aberta, a mensagem do campo é a resposta dela, até o usuário dizer que não é.
  const [choice, setChoice] = useState<AnswerChoice & { task: string }>({ task: task.id });
  const target = answeredByField(questions, choice.task === task.id ? choice : {});
  const tree = useTaskTree(task).data;
  const plan = useMemo(
    () => planOf(messages, { task, subtasks: tree?.filter((other) => other.id !== task.id && isBelow(tree, other, task.id)) }),
    [messages, task, tree],
  );
  const shownPlan = visiblePlan(plan, task, running);
  // O texto atual, lido depois de um `await`: o do render do clique perderia o que foi digitado enquanto isso.
  const textRef = useRef(text);
  textRef.current = text;
  const appendText = (extra: string) => {
    if (!extra) return;
    const current = textRef.current;
    setText(current.trim() ? `${current.trimEnd()}\n\n${extra}` : extra);
  };
  const stopper = useStop(task, appendText);
  const formRef = useRef<HTMLFormElement>(null);
  const stopRef = useRef(stopper.stop);
  stopRef.current = stopper.stop;
  // Esc no campo chega aqui pela ação `conversation.stop` (`lib/app-actions.ts`), sem listener de teclado próprio.
  useEffect(() => {
    const form = formRef.current;
    if (!form) return;
    const onStop = () => void stopRef.current();
    form.addEventListener(STOP_EVENT, onStop);
    const onMode = () => modeRef.current();
    form.addEventListener(MODE_EVENT, onMode);
    return () => {
      form.removeEventListener(STOP_EVENT, onStop);
      form.removeEventListener(MODE_EVENT, onMode);
    };
  }, []);
  const canContinue = running || canResume(task);
  const blocked = closed || !canContinue;
  const draft = useAttachmentDraft((file) => api.uploadAttachment(task.id, file), blocked, scope, { text, setText });
  const keys = useHistoryKeys(history, text, setText);
  const project = projectOf(task.origin_dir ?? task.cwd, useProjects().data ?? []);
  const slash = useSlashCommands(task.agent, useMemo(() => commandsOf(messages), [messages]), text, setText, inputRef, TOOL_BUTTON);
  // `@bot` (issue #57): a mensagem que começa com a menção vira pedido ao bot, aberto como subtarefa desta conversa.
  const bots = useBots(!blocked).data;
  const runBot = useRunBot();
  const mentioned = useMemo(() => (bots ? botMention(text, bots) : null), [bots, text]);
  // Levar as últimas mensagens desta conversa no pedido ao bot (o daemon monta o texto).
  const [botContext, setBotContext] = useState(true);
  // "Responder" no cartão: o próximo `@bot` daquele bot continua a mesma execução em vez de abrir outra.
  const continuing = continuation?.task === task.id ? continuation : null;
  const setContinuing = (next: BotContinuation | null) => onContinuingChange?.(next);
  useEffect(() => {
    if (!continuation?.id || continuation.task !== task.id) return;
    requestAnimationFrame(() => {
      const el = formRef.current?.querySelector("textarea");
      el?.focus();
      el?.setSelectionRange(el.value.length, el.value.length);
    });
  }, [continuation?.id, continuation?.task, task.id]);
  const continues = continuing != null && mentioned?.bot.id === continuing.botId;
  // `@assistente` chama o assistente de dentro desta conversa; na dele próprio, é só texto.
  const toAssistant = isAssistantConversation(task) ? null : assistantMention(text);
  // Bot, assistente e comando da CLI têm outro destino: não respondem a pergunta.
  const answering = blocked || mentioned || toAssistant != null || isCommand(text) ? undefined : target;
  const context = useContextDraft(project?.id, task.id, scope);
  const mention = useFileMention(project?.id, text, setText, slash.ref, bots, context);
  // O resultado dos comandos que o usuário executou pela conversa: o daemon o junta à próxima mensagem.
  const due = useDueCommands(task.id);
  const queryClient = useQueryClient();
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [options, setOptions] = useDraftState(scope, "options", NO_OPTIONS);
  const has = useAgentFeature();
  // Rodando, só o esforço muda, e a partir do que a fila já pediu.
  const turnBase = running ? { ...task, effort: queuedEffort(task) } : task;
  const canSubmit = !blocked && !sending && !draft.uploading && (text.trim() !== "" || draft.ready.length > 0 || (due.length > 0 && !answering));
  const warm = useWarmOnTyping(task, !blocked);
  const accounts = useClaudeAccounts(task.agent === "claude_code").data?.accounts;
  // A troca de modelo que relê a conversa sem cache espera a confirmação aqui (ADR 0028, fase 3).
  const [rereading, setRereading] = useState<TurnOptions | null>(null);
  // O atalho de modo (`conversation.cycleMode`) troca a autonomia da próxima mensagem, como o menu da linha de baixo.
  const modeRef = useRef(() => {});
  modeRef.current = () => setOptions((o) => ({ ...o, autonomy: nextMode(o.autonomy ?? task.autonomy) }));
  const chooseOptions = (next: TurnOptions) => {
    const model = next.model;
    const switching = model !== undefined && model !== (options.model ?? task.model ?? "");
    if (switching && modelSwitchRereads(task, model, taskCacheTtl(task, accounts), Date.now())) setRereading(next);
    else setOptions(next);
  };

  /** Devolve ao campo o que não foi, antes do que foi digitado enquanto o envio corria. */
  const giveBack = (value: string, images = 0) => setText([value, shiftImageMarks(textRef.current, images)].filter((part) => part.trim()).join("\n\n"));

  const deliver = async (value: string, attachments: Attachment[], turn: TurnOptions, restore: () => void, withContext = false, question?: number) => {
    setSending(true);
    setError(null);
    try {
      await onSend(withContext ? await context.resolve(value) : value, attachments, turn, question);
      if (withContext) context.clear();
      return true;
    } catch (e) {
      restore();
      setError((e as Error).message);
      return false;
    } finally {
      setSending(false);
      void refreshTaskCommands(queryClient, task.id);
    }
  };

  /** O pedido ao assistente (`@assistente`): ele abre a conversa dele como subtarefa desta, e a resposta volta por entrega. */
  const askAssistant = async (prompt: string, value: string) => {
    setSending(true);
    setError(null);
    setText("");
    keys.reset();
    try {
      await api.askAssistant(task.id, prompt);
      toast.success(t("assistant.mention.sent"));
    } catch (e) {
      giveBack(value);
      setError((e as Error).message);
    } finally {
      setSending(false);
    }
  };

  /** O pedido ao bot citado: a resposta volta à conversa pela entrega do daemon, não por este turno. */
  const askBot = async (botId: string, prompt: string, value: string) => {
    setSending(true);
    setError(null);
    setText("");
    keys.reset();
    const continueId = continuing?.botId === botId ? continuing.id : undefined;
    try {
      await runBot.mutateAsync({
        botId,
        input: { prompt, source: "manual", parent_id: task.id, context: botContext, continue_id: continueId },
      });
      setContinuing(null);
    } catch (e) {
      giveBack(value);
      setError((e as Error).message);
    } finally {
      setSending(false);
    }
  };

  const submit = () => {
    if (!canSubmit) return;
    const value = text.trim();
    const asked = bots ? botMention(value, bots) : null;
    if (asked) {
      if (context.hasItems) {
        setError(t("context.bot"));
        return;
      }
      if (draft.ready.length > 0) {
        setError(t("bots.mention.noAttachments"));
        return;
      }
      void askBot(asked.bot.id, asked.prompt, value);
      return;
    }
    // Um bot com esse nome vem antes: foi o usuário que o chamou assim.
    if (toAssistant != null) {
      if (!toAssistant) return setError(t("assistant.mention.empty"));
      if (context.hasItems || draft.ready.length > 0) return setError(t("assistant.mention.textOnly"));
      void askAssistant(toAssistant, value);
      return;
    }
    const ready = draft.ready;
    const turn = changedOptions(turnBase, running ? { effort: options.effort } : options);
    const kept = draft.take();
    setText("");
    keys.reset();
    void deliver(value, ready, turn, () => {
      giveBack(value, imagesOf(kept).length);
      draft.restore(kept);
    }, context.hasItems, answering?.number).then((sent) => {
      if (sent) setOptions(running ? ({ effort: _, ...rest }) => rest : NO_OPTIONS);
    });
  };

  const failedTurn = !running && (task.status === "failed" || task.status === "cancelled");
  const placeholder = closed
    ? t("task.composer.worktreeClosed")
    : !canContinue
      ? t("task.composer.noSession")
      : answering
        ? t(answering.asked.options.length ? "question.fieldPlaceholder" : "question.answerPlaceholder")
      : running
        ? t(enters ? "task.composer.enterPlaceholder" : "task.composer.queuePlaceholder")
        : t("task.composer.placeholder");
  // O comando da CLI espera o fim do turno mesmo assim.
  const queues = running && (!enters || isCommand(text));
  const sendLabel = queues ? "task.composer.queue" : running ? "task.composer.enter" : "task.composer.send";
  const shownError = error ?? draft.error;
  // Na orquestração direta é a aprovação do plano que muda a autonomia (ADR 0076).
  const ownMode = isDirectOrchestration(task);
  const changeMode = !running && !blocked && !permission && !ownMode;

  // Com um plano à vista, a linha fica dentro da faixa dele: passo e comando dizem juntos onde o agent está.
  const statusLine = status && status.kind !== "working" ? (
    <TurnStatusLine
      background={background}
      status={status}
      question={permission?.tool === QUESTION_TOOL}
      action={status.kind === "tool" && runsCommand(status.name) && has(task.agent, "to_background")
        ? <ToBackgroundButton key={status.id} taskId={task.id} /> : null}
    />
  ) : null;

  return (
    <form
      ref={formRef}
      data-scope="conversation"
      data-conversation-mode={changeMode ? "" : undefined}
      data-conversation-stop={stopper.can && running && !permission ? "" : undefined}
      className={cx("min-h-0 max-w-full overflow-y-auto overscroll-y-contain pt-2 pb-3", columnWidth == null && "px-4 md:px-8")}
      style={{ width: columnWidth }}
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
      onDragOver={draft.onDragOver}
      onDrop={draft.onDrop}
    >
      <div className={cx("mx-auto flex max-w-4xl flex-col gap-2", columnWidth != null && "px-4 md:px-8")}>
        {startup && <StartupHelp key={`startup-${task.id}`} agent={task.agent} startup={startup} />}
        {shownPlan && <PlanBox key={task.id} plan={shownPlan} running={running} task={task}
          onDismissed={() => formRef.current?.querySelector("textarea")?.focus()}>{statusLine}</PlanBox>}
        {showsAssistantActions(task) && <AssistantActions task={task} prepare={(draft = t("orch.recover")) => {
          if (!textRef.current.includes(draft)) appendText(draft);
          requestAnimationFrame(() => formRef.current?.querySelector("textarea")?.focus());
        }} />}
        <QueueList task={task} onEdit={appendText} />
        {toAssistant != null && !mentioned && !blocked && (
          <p className="text-muted-fg text-xs">{t("assistant.mention.asks")}</p>
        )}
        {mentioned && !blocked && (
          <div className="text-muted-fg flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
            <span>{t(continues ? "bots.mention.continues" : "bots.mention.asks", { bot: mentioned.bot.name })}</span>
            {continues && (
              <Button className="h-auto border-transparent bg-transparent px-1 py-0 text-xs underline shadow-none" onClick={() => setContinuing(null)}>
                {t("bots.mention.newRequest")}
              </Button>
            )}
            <label className="inline-flex items-center gap-1.5">
              <Checkbox checked={botContext} onCheckedChange={(on) => setBotContext(on === true)}>
                <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
              </Checkbox>
              {t("bots.mention.context")}
            </label>
          </div>
        )}
        {!shownPlan && statusLine}
        {failedTurn && lastRequest && canContinue && !closed && (
          <div>
            <Button
              className="text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 text-xs shadow-none"
              onClick={() => void deliver(lastRequest.text, lastRequest.attachments, changedOptions(turnBase, options), () => {})
                .then((sent) => { if (sent) setOptions(NO_OPTIONS); })} disabled={sending}
            >
              <RotateCcwIcon aria-hidden className="size-3.5" /> {t("task.composer.retry")}
            </Button>
          </div>
        )}
        {!blocked && questions.filter((q) => q.number != null).map((question) => (
          <section key={question.number} aria-label={t("question.registered", { number: question.number })} className={cx("rounded-md border p-2", question.number === target?.number ? "border-waiting/50" : "border-line")}>
            {/* Um campo só: a resposta escrita sai do campo da conversa. Sem ele (um pedido aberto), o cartão tem o seu. */}
            <AnswerQuestion task={task} question={question} written={permission ? undefined : question.number === target?.number ? null : (
              <Button
                className="text-muted-fg h-auto self-start border-transparent bg-transparent px-0 py-0 text-xs underline shadow-none"
                onClick={() => {
                  setChoice({ task: task.id, number: question.number! });
                  formRef.current?.querySelector<HTMLTextAreaElement>(".av-message-box textarea")?.focus();
                }}
              >
                {t("question.answerInField")}
              </Button>
            )} />
          </section>
        ))}
        {asked && !running && !blocked && (
          <AnswerOptions asked={asked} disabled={sending} onAnswer={(option) => void deliver(optionAnswer(option), [], {}, () => {})} />
        )}
        {/* O pedido de permissão aberto toma o lugar do campo: é para onde o olho vai (ADR 0028, fase B da conversa). */}
        {permission ? <PermissionCard key={permission.requestId} entry={permission} taskId={task.id} docked /> : <MessageBox
          draft={draft}
          label={t("task.composer.label")}
          error={shownError}
          start={
            <>
              <AttachButton draft={draft} />
              {!blocked && mention.picker}
              {!blocked && slash.picker}
            </>
          }
          end={
            <>
              {!blocked && (!running || has(task.agent, "live_effort")) && (
                <TurnOptionsButton agent={task.agent} account={task.account} base={turnBase} options={running ? { effort: options.effort } : options} effortOnly={running}
                  setOptions={running ? ({ effort }) => setOptions({ ...options, effort }) : chooseOptions} />
              )}
              {running && stopper.can && (
                <Button
                  aria-label={t("task.composer.stop")}
                  title={t("task.composer.stopHint")}
                  onClick={() => void stopper.stop()} disabled={stopper.busy}
                  className="text-failed size-8 shrink-0 p-0"
                >
                  <SquareIcon aria-hidden className="size-3.5 fill-current" />
                </Button>
              )}
              <SendButton
                disabled={!canSubmit}
                label={t(sendLabel)}
                title={t(running ? sendLabel : "task.composer.sendHint")}
                confirm={t("task.composer.sendConfirm")}
                icon={queues ? <ListPlusIcon aria-hidden className="size-4" /> : undefined}
              />
            </>
          }
        >
          {answering && (
            <div className="text-muted-fg flex min-w-0 items-center gap-1.5 px-3 pt-2 text-xs">
              <span className="text-waiting shrink-0 font-medium">{t("question.answering", { number: answering.number })}</span>
              <span className="min-w-0 flex-1 truncate" title={answering.asked.question}>{answering.asked.question}</span>
              <Button
                className="text-muted-fg h-auto shrink-0 border-transparent bg-transparent p-0.5 shadow-none"
                aria-label={t("question.notAnswer")}
                title={t("question.notAnswer")}
                onClick={() => setChoice({ task: task.id, aside: Math.max(...questions.map((q) => q.number ?? 0)) })}
              >
                <XIcon aria-hidden className="size-3.5" />
              </Button>
            </div>
          )}
          {context.chips}
          {!blocked && <DueCommands task={task.id} commands={due} />}
          <Textarea
            ref={mention.ref}
            autoResize
            submitShortcut="enter"
            value={text}
            onValueChange={(value) => {
              mention.detect(value);
              slash.detect(value);
              keys.onChange(value);
              if (value.trim()) warm();
            }}
            onBlur={mention.onBlur}
            onKeyDown={keys.onKeyDown}
            onPaste={draft.onPaste}
            disabled={blocked}
            readOnly={sending && context.hasItems}
            placeholder={placeholder}
            className={MESSAGE_FIELD}
          />
        </MessageBox>}
        <ConversationLine
          task={task}
          folder={project?.name ?? basename(task.cwd)}
          autonomy={running || ownMode ? task.autonomy : options.autonomy ?? task.autonomy}
          onAutonomy={running || blocked || ownMode ? undefined : (autonomy) => setOptions({ ...options, autonomy })}
        />
      </div>
      <ModelSwitchConfirm
        open={rereading != null}
        onClose={(confirmed) => {
          if (confirmed && rereading) setOptions(rereading);
          setRereading(null);
        }}
      />
    </form>
  );
}

/** `task` está abaixo de `root` na árvore (filha, neta...). */
function isBelow(tree: readonly Task[], task: Task, root: string): boolean {
  const byId = new Map(tree.map((other) => [other.id, other]));
  for (let parent = task.parent_id; parent; parent = byId.get(parent)?.parent_id ?? null) {
    if (parent === root) return true;
  }
  return false;
}

/**
 * Parar o turno pelo campo. A fila volta para a caixa sem ir ao agent (como no Claude Desktop): quem parou quer
 * rever o que ia mandar. Mensagem com anexo fica na fila, porque o anexo não volta para o campo. Com subtarefas
 * ativas, parar também as cancelaria: isso fica no "Cancelar tudo" do cabeçalho, que pergunta antes.
 */
/** A tarefa tem subtarefas (em qualquer nível) ainda trabalhando: parar também as cancelaria. */
export function useActiveSubtasks(task: Task): boolean {
  const tree = useTaskTree(task).data ?? [];
  return tree.some((other) => other.id !== task.id && !isSettled(other.status) && isBelow(tree, other, task.id));
}

/** O que volta da fila para o campo: o resultado dos comandos volta à lista de pendentes, no daemon. */
const ownText = (message: string) => splitCommandResults(message).text;

function useStop(task: Task, appendText: (text: string) => void) {
  const { t } = useTranslation();
  const cancel = useCancelTask();
  const unqueue = useUnqueueMessage();
  const [busy, setBusy] = useState(false);
  const can = !useActiveSubtasks(task);
  const stop = async () => {
    if (busy || !can || isIdle(task.status)) return;
    setBusy(true);
    try {
      const back = (task.queue ?? []).filter((item) => !item.attachments?.length);
      if (back.length) {
        // Só volta para a caixa o que de fato saiu da fila: o que o daemon recusou seguiria na fila e seria
        // enviado duas vezes.
        const results = await Promise.allSettled(back.map((item) => unqueue.mutateAsync({ id: task.id, item: item.id })));
        const removed = back.filter((_, i) => results[i].status === "fulfilled");
        const joined = removed.map((item) => ownText(item.text)).filter((text) => text.trim()).join("\n\n");
        if (joined) appendText(joined);
        const refused = results.find((r): r is PromiseRejectedResult => r.status === "rejected");
        if (refused) toast.error(t("task.queue.error"), { description: refused.reason instanceof Error ? refused.reason.message : String(refused.reason) });
      }
      await cancel.mutateAsync(task.id);
    } catch (e) {
      toast.error(t("task.cancelError"), { description: e instanceof Error ? e.message : String(e) });
    } finally {
      setBusy(false);
    }
  };
  return { can, busy, stop };
}

/** O que o turno faz agora, numa linha acima do campo; o agent esperando você vem em destaque. */
/** A nova tentativa, com a hora dela quando falta o bastante para importar. */
function retryLine(retry: ProviderRetry, t: TFunction) {
  const text = retryText(retry, t);
  const next = retry.next_at ? Date.parse(retry.next_at) : 0;
  return next - Date.parse(retry.at) >= 5_000 ? `${text} · ${t("task.turn.retryAt", { when: timeOfDay(retry.next_at!) })}` : text;
}

/** Quanto um comando segura o agent antes de o botão aparecer: os curtos acabam antes, e o botão só piscaria. */
const TO_BACKGROUND_DELAY_MS = 3000;

/** Solta o agent do comando em andamento, como o Ctrl+B do terminal. */
function ToBackgroundButton({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  const move = useMoveToBackground();
  const [shown, setShown] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setShown(true), TO_BACKGROUND_DELAY_MS);
    return () => clearTimeout(timer);
  }, []);
  if (!shown) return null;
  return (
    <Button
      className="text-muted-fg hover:text-fg h-auto shrink-0 gap-1 border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none"
      title={t("task.turn.toBackgroundHint")}
      disabled={move.isPending || move.isSuccess}
      onClick={() => move.mutate(taskId, { onError: (e) => toast.error(t("task.turn.toBackgroundError"), { description: e.message }) })}
    >
      <CornerRightDownIcon aria-hidden /> {t("task.turn.toBackground")}
    </Button>
  );
}

/** Há quanto tempo a chamada roda. Fora do `role="status"`: o leitor de tela não fala cada segundo. */
function RunningFor({ since }: { since: string }) {
  const { t } = useTranslation();
  const seconds = Math.floor((useNow(1000) - Date.parse(since)) / 1000);
  // Também esconde a espera de um daemon com o relógio adiantado.
  if (!(seconds >= 1)) return null;
  return (
    <span role="timer" title={t("task.turn.since", { time: timeOfDay(since) })} className="text-muted-fg shrink-0 text-xs tabular-nums">
      {elapsed(seconds * 1000)}
    </span>
  );
}

function TurnStatusLine({ status, question = false, action = null, background }: { status: TurnStatus; question?: boolean; action?: React.ReactNode; background: "command" | "subagent" | "both" }) {
  const { t } = useTranslation();
  const spin = "animate-spin motion-reduce:animate-none";
  const [icon, text, detail, tone] =
    status.kind === "permission" ? [<ShieldQuestionIcon key="i" />, t(question ? "task.turn.question" : "task.turn.permission"), null, "text-waiting font-medium"]
    : status.kind === "background" ? [<HourglassIcon key="i" />, t(`task.turn.background.${background}`), null, "text-running"]
    : status.kind === "retry" ? [<RotateCcwIcon key="i" className={spin} />, retryLine(status.retry, t), status.retry.reason ?? null, "text-waiting"]
    : status.kind === "thinking" ? [<BrainIcon key="i" className="animate-pulse motion-reduce:animate-none" />, t("task.turn.thinking"), null, "text-muted-fg"]
    : status.kind === "writing" ? [<LoaderCircleIcon key="i" className={spin} />, t("task.turn.writing"), null, "text-muted-fg"]
    : status.kind === "tool" ? [<LoaderCircleIcon key="i" className={spin} />, t("task.turn.tool", { tool: status.name }), status.detail, "text-muted-fg"]
    : [<LoaderCircleIcon key="i" className={spin} />, t("task.turn.working"), null, "text-muted-fg"];
  return (
    // O botão desce para outra linha antes de espremer o comando, que só aparece aqui.
    <div className="flex min-w-0 flex-wrap items-center gap-x-2 [&_svg]:size-3.5 [&_svg]:shrink-0">
      <div className="flex min-w-[min(100%,22rem)] flex-1 items-center gap-2">
        <p role="status" className={cx("flex min-w-0 items-center gap-2 text-xs", tone)}>
          <span aria-hidden className="flex">{icon}</span>
          <span className="shrink-0">{text}</span>
          {detail && <span className="min-w-0 truncate font-mono" title={detail}>{detail}</span>}
          {status.kind === "tool" && status.more && (
            <span className="shrink-0" title={t("task.turn.moreHint", { count: status.more })}>+{count(status.more)}</span>
          )}
        </p>
        {status.kind === "tool" && status.since && <RunningFor key={status.id} since={status.since} />}
      </div>
      {action}
    </div>
  );
}

/** Trocar de modelo com o cache quente: a próxima resposta relê a conversa inteira, mais lenta e mais cara. */
function ModelSwitchConfirm({ open, onClose }: { open: boolean; onClose: (confirmed: boolean) => void }) {
  const { t } = useTranslation();
  return (
    <AlertDialog open={open} onOpenChange={(next, details) => {
      if (!next) onClose(details.returnValue === "confirm");
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("task.composer.modelSwitch.title")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{t("task.composer.modelSwitch.description")}</AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("task.composer.modelSwitch.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" data-variant="solid">{t("task.composer.modelSwitch.confirm")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/**
 * O que vale na conversa: agent e pasta (fixos), autonomia do próximo envio e o anel de uso
 * ({@link ConversationUsage}). O modelo que respondeu só aparece se não for o escolhido.
 */
function ConversationLine({ task, folder, autonomy, onAutonomy }: {
  task: Task;
  folder: string;
  autonomy: Autonomy;
  onAutonomy?: (value: Autonomy) => void;
}) {
  const { t } = useTranslation();
  const known = useModels(task.agent, false, task.account).data ?? [];
  const answered = task.model_used && !answeredAsChosen(known, task.model ?? null, task.model_used)
    ? catalogName(known, task.model_used) ?? task.model_used
    : null;
  return (
    <ComposerLine>
      <span className="inline-flex items-center gap-1"><AgentFace agent={task.agent} size="xs" />{AGENT_LABEL[task.agent]}</span>
      <span className="max-w-64 min-w-0 truncate" title={task.cwd}>{folder}</span>
      <LineAutonomy value={autonomy} changed={autonomy !== task.autonomy} onChange={onAutonomy} />
      {answered && <span title={t("task.context.modelHint")}>{t("task.context.answered", { model: answered })}</span>}
      <ConversationUsage task={task} />
    </ComposerLine>
  );
}

/**
 * Mensagens esperando o turno acabar, numa faixa acima do campo: **Editar** traz o texto de volta para a caixa (e
 * tira da fila), o X só tira. Mensagem com anexo não volta para o campo, porque o anexo não cabe nele.
 */
function QueueList({ task, onEdit }: { task: Task; onEdit: (text: string) => void }) {
  const { t } = useTranslation();
  const unqueue = useUnqueueMessage();
  const act = useQueueAction();
  const failed = (e: Error) => toast.error(t("task.queue.error"), { description: e.message });
  const flip = useFlip<HTMLOListElement>();
  const queue = task.queue ?? [];
  if (!queue.length) return null;
  const held = task.status === "failed" || task.status === "cancelled";
  const busy = unqueue.isPending || act.isPending;
  return (
    <section aria-label={t("task.queue.title", { count: queue.length })} className="flex flex-col gap-1.5">
      <h3 className="text-muted-fg text-xs font-medium">{t("task.queue.title", { count: queue.length })}</h3>
      {held && <p className="text-cancelled text-xs">{t("task.queue.held")}</p>}
      {/* A fila pode ter mudado no daemon (mensagem já enviada): a recusa aparece em vez de sumir. */}
      <ol ref={flip} className="flex flex-col gap-1">
        {queue.map((item, i) => (
          <li key={item.id} data-flip-id={item.id} className="bg-muted flex items-center gap-2 rounded-md px-3 py-1.5 text-sm">
            <QueuedText text={item.text} />
            {item.at_turn_end && task.status === "running" && (
              <span role="status" className="text-muted-fg shrink-0 text-xs" title={t("task.queue.atTurnEndHint", { agent: AGENT_LABEL[task.agent] })}>
                {t("task.queue.atTurnEnd")}
              </span>
            )}
            {item.enter_turn && !item.at_turn_end && task.status === "running" && (
              <span role="status" className="text-muted-fg shrink-0 text-xs">{t("task.queue.enters")}</span>
            )}
            {item.effort !== undefined && (
              <span className="text-muted-fg shrink-0 text-xs">
                {t("task.queue.effort", { effort: item.effort ? t(`delegate.effort.${item.effort}`, { defaultValue: item.effort }) : t("task.composer.defaultModelShort") })}
              </span>
            )}
            {!!item.attachments?.length && (
              <span className="text-muted-fg shrink-0 text-xs">{t("task.queue.attachments", { count: item.attachments.length })}</span>
            )}
            <QueueButton label={t("task.queue.sendNow")} disabled={busy} onClick={() => act.mutate({ id: task.id, item: item.id }, { onError: failed })}>
              <SendHorizontalIcon aria-hidden className="size-3.5" />
            </QueueButton>
            {queue.length > 1 && (
              <>
                <QueueButton label={t("task.queue.up")} disabled={busy || i === 0} onClick={() => act.mutate({ id: task.id, item: item.id, to: i - 1 }, { onError: failed })}>
                  <ArrowUpIcon aria-hidden className="size-3.5" />
                </QueueButton>
                <QueueButton label={t("task.queue.down")} disabled={busy || i === queue.length - 1} onClick={() => act.mutate({ id: task.id, item: item.id, to: i + 1 }, { onError: failed })}>
                  <ArrowDownIcon aria-hidden className="size-3.5" />
                </QueueButton>
              </>
            )}
            {!item.attachments?.length && (
              <QueueButton
                label={t("task.queue.edit")}
                disabled={busy}
                onClick={() => unqueue.mutateAsync({ id: task.id, item: item.id }).then(() => onEdit(ownText(item.text)), failed)}
              >
                <PencilIcon aria-hidden className="size-3.5" />
              </QueueButton>
            )}
            <QueueButton label={t("task.queue.remove")} disabled={busy} onClick={() => unqueue.mutate({ id: task.id, item: item.id }, { onError: failed })}>
              <XIcon aria-hidden className="size-3.5" />
            </QueueButton>
          </li>
        ))}
      </ol>
    </section>
  );
}

/** O texto na fila, com o resultado dos comandos que vai junto dito em poucas palavras. */
function QueuedText({ text: whole }: { text: string }) {
  const { t } = useTranslation();
  const { text, results } = splitCommandResults(whole);
  return (
    <>
      <span className="min-w-0 flex-1 truncate" title={whole}>{text || results.map((r) => r.command.trim()).join(", ")}</span>
      {results.length > 0 && <span className="text-muted-fg shrink-0 text-xs">{t("commandResults.queued", { count: results.length })}</span>}
    </>
  );
}

function QueueButton({ label, disabled, onClick, children }: { label: string; disabled: boolean; onClick: () => void; children: React.ReactNode }) {
  return (
    <Button
      className="text-muted-fg h-auto shrink-0 border-transparent bg-transparent p-0.5 shadow-none"
      aria-label={label}
      title={label}
      onClick={onClick} disabled={disabled}
    >
      {children}
    </Button>
  );
}
