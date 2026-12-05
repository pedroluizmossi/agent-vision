import { useMemo, useRef, useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  ArrowDownIcon,
  CodeIcon,
  ColumnsIcon,
  EllipsisIcon,
  FileTextIcon,
  FolderOpenIcon,
  MessageSquareReplyIcon,
  PanelRightIcon,
  PencilLineIcon,
  RotateCcwIcon,
  SquareIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
  createAlertDialogController,
} from "@ui-sdk/react/alert-dialog";
import { createDialogController } from "@ui-sdk/react/dialog";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuSub, MenuSubContent, MenuSubTrigger, MenuTrigger } from "@ui-sdk/react/menu";
import { Button } from "@ui-sdk/react/button";
import {
  ScrollArea,
  ScrollAreaContent,
  ScrollAreaScrollbar,
  ScrollAreaScrollToEnd,
  ScrollAreaThumb,
  ScrollAreaViewport,
} from "@ui-sdk/react/scroll-area";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@ui-sdk/react/segmented-control";
import { toast } from "@ui-sdk/react/toast";
import { useNavigate } from "@tanstack/react-router";
import { AGENT_LABEL, isIdle, isSettled, succeeded, type Task, type TaskEvent } from "@/api";
import { childProgress, deliveryReasonKey, openDeliveries } from "@/lib/task-tree";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useCancelTask, useDeleteTask, useDeliveries, useRetryDeliveries, useModelName, useRetryTask, useTaskTree, useTasks } from "@/lib/daemon";
import { terminalsQuery } from "@/lib/terminals";
import { MAX_COMPARE, compareCandidates } from "@/lib/compare";
import { cost, count, dateTime, shortId } from "@/lib/format";
import { costText, taskCost, taskParts, useCostDisplay } from "@/lib/cost";
import { useTaskChat } from "@/lib/task-chat";
import { taskHeading, taskName } from "@/lib/task-name";
import { cx } from "@/lib/cx";
import { pointerFocusProps } from "@/lib/pointer-focus";
import { useElementWidth } from "@/hooks/use-element-width";
import { useTaskWorkspace } from "@/lib/task-workspace";
import { useTaskDetailsOpen } from "@/lib/layout";
import { modelBrand, type Brand } from "@/lib/brands";
import { TaskDuration, TreeDuration } from "./LiveTime";
import { AgentChip, BrandDot, StatusBadge } from "./StatusBadge";
import { TaskWorkTrail } from "./WorkTrail";
import { ClosedBadge, ClosedNotice, CloseTaskButton } from "./TaskClose";
import { TaskSource } from "./TaskSource";
import { CopyButton } from "./CopyButton";
import { EXPORT_ITEMS, ExportMenu, useTaskExport } from "./TaskExport";
import { useOpenInEditor } from "./OpenInEditor";
import { SourceCommentDialog } from "./SourceCommentDialog";
import { runCommand } from "@/lib/commands";
import { Confirm, ReviewDialog } from "./ReviewDialog";
import { OpenTerminalButton } from "./OpenTerminalButton";
import { EditorSplit, FilesPanel, FilesSplit, useTaskFiles } from "./TaskFiles";
import { TaskTree } from "./TaskTree";
import { TaskModelUsage } from "./TaskModelUsage";
import { PinButton, TaskNotes } from "./TaskNotes";
import { ResumeInterrupted } from "./ResumeInterrupted";
import { TaskTools } from "./TaskTools";
import { TaskCriteria } from "./TaskCriteria";
import { StartNowButton, WaitReason } from "./WaitReason";
import { FailureHint } from "./FailureHint";
import { StallBadge } from "./StallBadge";
import { QuestionBadge } from "./QuestionBadge";
import { SubtaskTalk } from "./SubtaskTalk";
import { FollowUpButton } from "./FollowUpButton";
import { timeoutLabel } from "@/lib/timeout";
import { sourceCommentLabel } from "@/lib/work-item-sources";
import { TaskLabels } from "./TaskLabels";
import { RESULT_ID, Transcript, type TaskResult } from "./Transcript";
import { Composer } from "./Composer";
import { PromoteChatButton, RenameTaskButton } from "./ConversationActions";
import { TaskTimeline } from "./TaskTimeline";
import { TranscriptLevelMenu } from "./TranscriptLevelMenu";
import { SummaryPanel } from "./SummaryPanel";
import { taskTitle } from "@/lib/task-actions";
import { CommsPanel } from "./CommsPanel";
import { pluginOrigin } from "@/lib/task-origin";

/** O que o painel ao lado da conversa mostra; a conversa fica sempre no centro. */
type TaskPanelView = "details" | "timeline" | "comms" | "summary";
const PANEL_VIEWS: readonly TaskPanelView[] = ["details", "timeline", "comms", "summary"];

export function TaskView({ task, events }: { task: Task; events: TaskEvent[] }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const chat = useTaskChat(task, events);
  const cancel = useCancelTask();
  const retry = useRetryTask();
  const { workspace: { filesOpen, message }, update } = useTaskWorkspace(task);
  const setFilesOpen = (open: boolean) => update((state) => ({ ...state, filesOpen: open }));
  const filesTrigger = useRef<HTMLButtonElement>(null);
  const detailsTrigger = useRef<HTMLButtonElement>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  const [transcriptViewport, transcriptWidth] = useElementWidth<HTMLDivElement>(0);
  const referenceFile = (reference: string) => {
    update((state) => ({
      ...state,
      message: state.message.trim() ? `${state.message.trimEnd()}\n${reference} ` : `${reference} `,
    }));
    composer.current?.focus();
  };
  const files = useTaskFiles(task, referenceFile);

  // "conversation", de antes de a conversa ficar sempre no centro, vira "details".
  const [storedView, setView] = usePersistentState<TaskPanelView>("av.taskView", "details");
  const view: TaskPanelView = PANEL_VIEWS.includes(storedView) ? storedView : "details";
  // Recolher o painel deixa mais espaço para a conversa; vale para todas as tarefas.
  const [detailsOpen, setDetailsOpen] = useTaskDetailsOpen();
  // O que respondeu vale mais que o pedido: a CLI pode trocar de modelo.
  const model = task.model_used ?? task.model;
  const modelName = useModelName(task.agent, model);
  const running = !isIdle(task.status);
  const settled = isSettled(task.status);
  // Encerrada pelo usuário: a tela só deixa reabrir, até uma mensagem por fora (CLI, API) reabrir sozinha.
  const archived = settled && task.closed_at != null;
  // Turno aberto no terminal (ADR 0019): a tarefa roda pela CLI interativa, e a conversa entra na fila.
  const terminals = useQuery({ ...terminalsQuery, enabled: running, refetchInterval: running ? 5_000 : false });
  const inTerminal = running && !!terminals.data?.some((term) => term.task_id === task.id && term.exit_code == null);
  const worktree = task.worktree ?? null;
  const plugin = pluginOrigin(task.meta);
  // Sem a worktree não existe mais a pasta onde a sessão do agent foi gravada.
  const worktreeClosed = worktree != null && worktree.state !== "active";
  const treeQuery = useTaskTree(task);
  const tree = useMemo(() => treeQuery.data ?? [], [treeQuery.data]);
  const taskAgents = useMemo(() => new Map([...tree, task].map((other) => [other.id, other.agent])), [tree, task]);
  const compareWith = compareCandidates(task, useTasks().data ?? []);
  const below = descendants(tree, task.id);
  // Soma só o que está abaixo desta tarefa; cada nível vê o custo do seu pedaço da árvore.
  const branch = [task, ...below];
  const costMode = useCostDisplay();
  const treeCost = below.reduce((sum, other) => sum + (taskCost(other, costMode) ?? 0), taskCost(task, costMode) ?? 0);
  const shownCost = costText(taskParts(task), costMode);
  const spentText = task.cost_usd == null ? null
    : task.cost_estimated ? t("task.costEstimated", { cost: cost(task.cost_usd) }) : cost(task.cost_usd);
  const split = costMode === "equivalent" && task.cost_usd != null && task.api_equivalent_usd != null;

  const result: TaskResult | null = !running && task.summary
    ? { text: task.summary, failed: settled && !succeeded(task.status), reply: !settled }
    : null;
  const progress = childProgress(tree).get(task.id);
  // O que falta chegar são as entregas em aberto; até elas carregarem, as filhas que não acabaram.
  const deliveries = useDeliveries(task.id, task.status === "waiting").data;
  const pending = deliveries ? openDeliveries(deliveries) : progress ? progress.total - progress.settled : 0;
  const labels = useMemo(() => new Map(tree.map((other) => [other.id, taskName(other)])), [tree]);
  const activeBelow = below.filter((other) => !isSettled(other.status)).length;
  const showResult = () => {
    const smooth = !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    requestAnimationFrame(() =>
      document.getElementById(RESULT_ID)?.scrollIntoView({ block: "start", behavior: smooth ? "smooth" : "auto" }),
    );
  };
  // Escolher o que o painel mostra também o abre.
  const showPanel = (next: TaskPanelView) => {
    setView(next);
    if (!detailsOpen) setDetailsOpen(true);
  };
  const cancelTask = () =>
    cancel.mutateAsync(task.id).catch((e: Error) => toast.error(t("task.cancelError"), { description: e.message }));
  // A rota de cancelar alcança as subtarefas: com alguma ativa, o botão diz isso e pergunta antes.
  const cancelButton = activeBelow > 0 || (!running && !settled) ? (
    <Confirm
      trigger={<><SquareIcon aria-hidden /> {t("task.cancelAll")}</>}
      triggerClassName="text-failed"
      disabled={cancel.isPending}
      title={t("task.cancelAllTitle")}
      description={t("task.cancelAllDescription", { count: activeBelow })}
      confirm={t("task.cancelAll")}
      destructive
      onConfirm={() => void cancelTask()}
    />
  ) : (
    <Button
      className="text-failed"
      data-agent-confirm={t("task.cancelConfirm")}
      onClick={() => void cancelTask()}
    >
      <SquareIcon /> {t("task.cancel")}
    </Button>
  );
  const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1 py-0 text-xs shadow-none";
  const iconButton = "text-muted-fg hover:text-fg size-8 border-transparent bg-transparent p-0 shadow-none aria-expanded:text-fg";

  return (
    <section className="relative flex min-h-0 min-w-0">
      {/* Coluna `minmax(0,1fr)`: o campo mede a largura do transcript, e com a coluna `auto` ela nunca encolheria. */}
      <div className="grid min-h-0 min-w-0 flex-1 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,max-content)_minmax(min(20%,4rem),1fr)_minmax(0,max-content)]">
      {/*
        Uma linha só: título, estado e ações. Quem é o agent, o id e de onde veio a tarefa ficam no painel de
        detalhes; linha do tempo, comunicação e resumo, nas abas dele. A conversa ganha a altura.
      */}
      <header className="border-line flex min-h-0 flex-col gap-2 overflow-y-auto overscroll-y-contain border-b px-4 py-2 md:px-6">
        <TaskWorkTrail task={task} />
        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
          {/* O título guarda uma largura mínima: sem espaço, as ações descem para a linha de baixo. */}
          <div className="flex min-w-0 flex-[1_1_20rem] flex-wrap items-center gap-x-2.5 gap-y-1">
            <h1 title={task.prompt} className="min-w-0 flex-[1_1_10rem] truncate text-base font-semibold">
              {taskHeading(task)}
            </h1>
            <RenameTaskButton task={task} />
            <span className="inline-flex items-center gap-1.5">
              {!(archived && task.status === "completed") && <StatusBadge status={task.status} className="text-sm" />}
              {task.status === "waiting" && progress && (
                <span className="text-waiting text-sm tabular-nums">{t("task.childProgress", { done: progress.settled, total: progress.total })}</span>
              )}
            </span>
            <ClosedBadge task={task} />
            <PinButton task={task} />
            {task.chat && <ChatBadge task={task} />}
            <WaitReason task={task} className="text-sm" />
            <StartNowButton task={task} />
            <StallBadge task={task} className="text-sm" />
            <QuestionBadge task={task} className="text-sm" />
            {result && !result.reply && (
              <Button onClick={showResult} className={cx(ghost, result.failed ? "text-failed" : "text-completed")}>
                <ArrowDownIcon aria-hidden /> {t(result.failed ? "task.goToReason" : "task.goToResult")}
              </Button>
            )}
          </div>
          {/* Ações e botões de exibição num grupo só: quebram juntos, sem uma linha a mais para os três botões. */}
          <div className="flex flex-wrap items-center justify-end gap-2">
          {running ? (
            <div className="flex flex-wrap items-center gap-2">
              {inTerminal && (
                <>
                  <OpenTerminalButton
                    target={{ agent: task.agent, cwd: worktree?.dir ?? task.cwd, session_id: task.session_id, task_id: task.id }}
                  />
                  <span className="text-muted-fg text-sm" role="status">{t("task.inTerminal")}</span>
                </>
              )}
              {worktree && <ReviewDialog task={task} worktree={worktree} />}
              <ExportMenu task={task} />
              <CloseTaskButton key={task.id} task={task} />
              {/* Sem subtarefas ativas, parar fica ao lado de Enviar (Esc); aqui só o "Cancelar tudo", que pergunta. */}
              {activeBelow > 0 && cancelButton}
            </div>
          ) : (
            <div className="flex flex-wrap gap-2">
              {worktree && <ReviewDialog task={task} worktree={worktree} />}
              {!archived && task.session_id && !worktreeClosed && (
                <OpenTerminalButton
                  target={{ agent: task.agent, cwd: worktree?.dir ?? task.cwd, session_id: task.session_id, task_id: task.id }}
                />
              )}
              {archived ? null : settled ? (
                <Button
                  onClick={() =>
                    retry
                      .mutateAsync(task.id)
                      .then((t) =>
                        navigate({ to: "/tasks/$taskId", params: { taskId: t.id }, search: (s) => s }),
                      )
                      .catch((e: Error) =>
                        toast.error(t("task.retryError"), { description: e.message }),
                      )
                  }
                >
                  <RotateCcwIcon /> {t("task.retry")}
                </Button>
              ) : cancelButton}
              {!archived && <FollowUpButton task={task} />}
              <CloseTaskButton key={task.id} task={task} />
              <MoreActions task={task} compareWith={compareWith} subtasks={below.length} />
            </div>
          )}
          {/* O que a tela mostra: detalhe da conversa, arquivos e o painel ao lado. */}
          <div className="flex items-center gap-0.5">
            <TranscriptLevelMenu />
            <Button
              ref={filesTrigger}
              aria-expanded={filesOpen}
              aria-controls="task-files"
              aria-label={t("taskFiles.title")}
              title={t("taskFiles.title")}
              onClick={() => setFilesOpen(!filesOpen)}
              className={iconButton}
            >
              <FolderOpenIcon aria-hidden />
            </Button>
            <Button
              ref={detailsTrigger}
              aria-expanded={detailsOpen}
              aria-controls="task-details"
              aria-label={t(detailsOpen ? "layout.hideDetails" : "layout.showDetails")}
              title={t(detailsOpen ? "layout.hideDetails" : "layout.showDetails")}
              onClick={() => setDetailsOpen(!detailsOpen)}
              className={iconButton}
            >
              <PanelRightIcon aria-hidden />
            </Button>
          </div>
          </div>
        </div>

        {task.status === "blocked" && <HeldDelivery task={task} />}
        <SubtaskTalk task={task} />
        <ResumeInterrupted task={task} />
        <FailureHint task={task} />
      </header>

      <FilesSplit
        open={filesOpen}
        main={<EditorSplit files={files}>
          <ScrollArea stickToEnd aria-label={t("task.view.conversation")} className="relative min-h-0 min-w-0 flex-1 rounded-none border-0">
            {/* Rola pelo teclado (é parada de tabulação); o clique não mostra o anel de foco (ver index.css). */}
            <ScrollAreaViewport
              ref={transcriptViewport}
              className="h-full overscroll-y-contain"
              {...pointerFocusProps}
            >
              <ScrollAreaContent className="mx-auto flex max-w-4xl flex-col gap-4 px-4 py-5 md:px-8">
                <h2 className="sr-only">{t("task.view.conversation")}</h2>
                <Transcript messages={chat.messages} running={running} result={result} taskId={task.id}
                  turnCards taskLabel={(id) => labels.get(id)} awaiting={task.status === "waiting" ? pending : 0}
                  permissionDock={!archived} />
              </ScrollAreaContent>
            </ScrollAreaViewport>
            <ScrollAreaScrollbar>
              <ScrollAreaThumb />
            </ScrollAreaScrollbar>
            <ScrollAreaScrollToEnd
              aria-label={t("task.scrollToEnd")}
              className="bg-bg absolute right-6 bottom-4 transition-opacity not-data-visible:pointer-events-none not-data-visible:opacity-0"
            >
              <ArrowDownIcon />
            </ScrollAreaScrollToEnd>
          </ScrollArea>
        </EditorSplit>}
        files={
          <FilesPanel
            files={files}
            onClose={() => {
              setFilesOpen(false);
              filesTrigger.current?.focus();
            }}
          />
        }
      />

      {archived ? <ClosedNotice /> : <Composer
        task={task}
        // Arquivos e editor podem remontar a conversa. O formulário fica fora das divisórias.
        columnWidth={transcriptWidth > 0 ? transcriptWidth : undefined}
        text={message}
        setText={(text) => update((state) => ({ ...state, message: text }))}
        inputRef={composer}
        history={chat.history}
        lastRequest={chat.lastRequest}
        closed={worktreeClosed}
        onSend={chat.send}
        messages={chat.messages}
      />}
      </div>

      {detailsOpen && (
        <aside
          id="task-details"
          aria-label={t("task.details")}
          // Em telas estreitas o painel cobre a conversa; a partir de lg fica ao lado. Linha do tempo,
          // comunicação e resumo pedem mais largura que os detalhes.
          className={cx(
            "border-line bg-bg absolute inset-y-0 end-0 z-10 flex flex-col border-s shadow-lg lg:static lg:shadow-none",
            view === "details" ? "w-[min(24rem,100%)] lg:w-88 xl:w-96" : "w-[min(36rem,100%)] lg:w-[28rem] xl:w-[34rem]",
          )}
        >
          <div className="border-line flex items-center justify-between gap-2 border-b px-3 py-2">
            <SegmentedControl
              aria-label={t("task.view")}
              value={view}
              onValueChange={(value) => value && showPanel(value as TaskPanelView)}
              className="min-w-0 flex-1 text-xs"
            >
              <SegmentedControlIndicator />
              <SegmentedControlItem value="details" className="flex-auto px-1.5">{t("task.details")}</SegmentedControlItem>
              <SegmentedControlItem value="timeline" className="flex-auto px-1.5">{t("task.view.timeline")}</SegmentedControlItem>
              <SegmentedControlItem value="comms" className="flex-auto px-1.5">{t("task.view.comms")}</SegmentedControlItem>
              <SegmentedControlItem value="summary" className="flex-auto px-1.5">{t("task.view.summary")}</SegmentedControlItem>
            </SegmentedControl>
            <Button
              aria-label={t("task.closeDetails")}
              title={t("task.closeDetails")}
              onClick={() => {
                setDetailsOpen(false);
                detailsTrigger.current?.focus();
              }}
              className="text-muted-fg size-7 border-transparent bg-transparent p-0 shadow-none"
            >
              <XIcon aria-hidden />
            </Button>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto overscroll-y-contain">
          <h2 className="sr-only">{t(view === "details" ? "task.details" : `task.view.${view}`)}</h2>
          {view === "summary" ? (
            <div className="px-4 py-4"><SummaryPanel target={{ kind: "task", task_id: task.id }} title={taskTitle(task)} /></div>
          ) : view === "comms" ? (
            <div className="px-4 py-4"><CommsPanel node={{ kind: "task", id: task.id }} taskAgents={taskAgents} /></div>
          ) : view === "timeline" ? (
            <div className="px-4 py-4"><TaskTimeline task={task} events={events} /></div>
          ) : (
          <div className="flex flex-col gap-5 px-4 py-4">
            {/* Quem fez e de onde veio: saiu do cabeçalho para a conversa ganhar altura. */}
            <div className="text-muted-fg flex flex-wrap items-center gap-2 text-sm">
              <AgentChip agent={task.agent} />
              {task.role && (
                <span className="capitalize">
                  <span className="sr-only">{t("task.role")}: </span>
                  {task.role}
                </span>
              )}
              <code className="font-mono text-xs">{shortId(task.id)}</code>
              <CopyButton text={task.prompt} label={t("task.copyPrompt")} />
              {task.retry_of && (
                <Link
                  to="/tasks/$taskId"
                  params={{ taskId: task.retry_of }}
                  search={(s) => s}
                  className="text-primary text-xs underline-offset-2 hover:underline"
                >
                  {t("task.retryOf", { id: shortId(task.retry_of) })}
                </Link>
              )}
              {task.parent_id && (
                <Link
                  to="/tasks/$taskId"
                  params={{ taskId: task.parent_id }}
                  search={(s) => s}
                  className="text-primary text-xs underline-offset-2 hover:underline"
                >
                  {t("task.delegatedBy", { id: shortId(task.parent_id) })}
                </Link>
              )}
            </div>
            <dl className="grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
              <Meta label={t("task.directory")} value={task.cwd} mono wide />
              {plugin && <Meta label={t("task.createdBy")} value={t("task.createdByPlugin", { id: plugin })} wide />}
              <TaskSource key={task.id} task={task} />
              {worktree && (
                <Meta
                  label={t("task.worktree")}
                  value={t(`task.worktree.${worktree.state}`, { branch: worktree.branch })}
                  wide
                />
              )}
              <Meta
                label={t("task.model")}
                value={modelName
                  ? (modelName !== model ? `${modelName} (${model})` : modelName)
                  : model || t("task.defaultModel")}
                brand={modelBrand(task.agent, model)}
                wide
              />
              <Meta label={t("task.autonomy")} value={t(`task.autonomy.${task.autonomy}`)} />
              <Meta label={t("task.duration")} value={<TaskDuration task={task} />} />
              {below.length > 0 && branch.some((other) => other.started_at) && <Meta label={t("task.treeDuration")} value={<TreeDuration tasks={branch} />} />}
              {shownCost && <Meta label={t("task.cost")} value={costMode === "spent" ? spentText! : shownCost} />}
              {/* Com gasto e equivalente em API juntos no custo, mostra as duas partes. */}
              {split && <Meta label={t("task.spent")} value={spentText!} />}
              {task.api_equivalent_usd != null && (costMode === "spent" || split) && (
                <Meta label={t("task.apiEquivalent")} value={t("task.apiEquivalentValue", { cost: cost(task.api_equivalent_usd) })} wide />
              )}
              {below.some((other) => taskCost(other, costMode) != null) && (
                <Meta label={t("task.treeCost")} value={`${costMode === "equivalent" && [task, ...below].some((x) => (x.api_equivalent_usd ?? 0) > 0) ? "~" : ""}${cost(treeCost)}`} />
              )}
              {task.tokens && (
                <Meta
                  label={t("task.tokens")}
                  value={t("task.tokensValue", { input: count(task.tokens.input), output: count(task.tokens.output) })}
                  wide
                />
              )}
              <TaskModelUsage task={task} />
              {task.timeout_secs ? (
                <Meta label={t("task.timeout")} value={task.timeout_secs % 60 === 0 ? timeoutLabel(task.timeout_secs / 60, t) : `${task.timeout_secs} s`} />
              ) : null}
              {task.terminal && <Meta label={t("task.terminalOrigin")} value={task.terminal.client} />}
              {(task.auto_retry ?? 0) > 0 && (
                <Meta label={t("task.autoRetry")} value={t("task.autoRetryLeft", { count: task.auto_retry })} />
              )}
              {task.start_at && (
                <Meta
                  label={t("task.scheduledFor")}
                  value={t(task.repeat_daily ? "task.scheduledDaily" : "task.scheduledOnce", { when: dateTime(task.start_at) })}
                  wide
                />
              )}
              {task.after && (
                <div className="min-w-0">
                  <dt className="text-muted-fg text-xs">{t("task.after")}</dt>
                  <dd className="mt-0.5 truncate text-sm">
                    <Link to="/tasks/$taskId" params={{ taskId: task.after }} search={(s) => s} className="font-mono text-xs">
                      {shortId(task.after)}
                    </Link>
                    {task.status === "queued" && <span className="text-muted-fg ms-2 text-xs">{t("task.afterWaiting")}</span>}
                  </dd>
                </div>
              )}
            </dl>

            <TaskTree task={task} tasks={tree} />
            <TaskLabels task={task} />
            <TaskCriteria task={task} />
            <TaskTools task={task} />
            <TaskNotes task={task} />
          </div>
          )}
          </div>
        </aside>
      )}
    </section>
  );
}

/** Por que a entrega está retida, e o pedido de tentar de novo. */
function HeldDelivery({ task }: { task: Task }) {
  const { t } = useTranslation();
  const retry = useRetryDeliveries();
  const held = (useDeliveries(task.id, true).data ?? []).filter((delivery) => delivery.state === "held");
  const reasons = [...new Set(held.map((delivery) => {
    const key = deliveryReasonKey(delivery);
    return key ? t(key) : delivery.reason;
  }).filter(Boolean))];
  return (
    <div role="status" className="text-blocked flex flex-wrap items-center gap-2 text-sm">
      <span className="min-w-0">{reasons.length > 0 ? reasons.join(" · ") : t("task.held")}</span>
      <Button
        disabled={retry.isPending}
        onClick={() => retry.mutateAsync(task.id).catch((e: Error) => toast.error(t("task.retryDeliveryError"), { description: e.message }))}
      >
        <RotateCcwIcon aria-hidden /> {t("task.retryDelivery")}
      </Button>
    </div>
  );
}

/** Ações menos usadas de uma tarefa encerrada, num menu só; os diálogos ficam fora dele. */
function MoreActions({ task, compareWith, subtasks }: { task: Task; compareWith: Task[]; subtasks: number }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const exportTask = useTaskExport(task);
  const openInEditor = useOpenInEditor({ task: task.id });
  const [comment] = useState(() => createDialogController());
  const [remove] = useState(newDeleteController);
  return (
    <>
      <Menu>
        <MenuTrigger>
          <EllipsisIcon aria-hidden /> {t("task.more")}
        </MenuTrigger>
        <MenuContent className="min-w-60">
          <MenuItem onSelect={() => runCommand("delegate", task)}>
            <PencilLineIcon aria-hidden className="size-3.5" /> {t("task.editRetry")}
          </MenuItem>
          {compareWith.length > 0 && (
            <MenuItem
              onSelect={() =>
                void navigate({
                  to: "/compare",
                  search: { ids: [task.id, ...compareWith.map((c) => c.id)].slice(0, MAX_COMPARE).join(",") },
                })
              }
            >
              <ColumnsIcon aria-hidden className="size-3.5" /> {t("compare.open")}
            </MenuItem>
          )}
          {task.source && (
            <MenuItem onSelect={() => comment.open()}>
              <MessageSquareReplyIcon aria-hidden className="size-3.5" /> {sourceCommentLabel(t, task.source.provider)}
            </MenuItem>
          )}
          <MenuItem onSelect={() => void openInEditor()}>
            <CodeIcon aria-hidden className="size-3.5" /> {t("editor.open")}
          </MenuItem>
          <MenuSub>
            <MenuSubTrigger>
              <FileTextIcon aria-hidden className="size-3.5" /> {t("export.menu")}
            </MenuSubTrigger>
            <MenuSubContent className="min-w-56">
              {EXPORT_ITEMS.map(({ action, label, icon: Icon }) => (
                <MenuItem key={action} onSelect={() => void exportTask(action)}>
                  <Icon aria-hidden className="size-3.5" /> {t(label)}
                </MenuItem>
              ))}
            </MenuSubContent>
          </MenuSub>
          <MenuSeparator />
          <MenuItem onSelect={() => remove.open()} className="text-failed">
            <Trash2Icon aria-hidden className="size-3.5" /> {t("task.delete")}
          </MenuItem>
        </MenuContent>
      </Menu>
      {task.source && <SourceCommentDialog task={task} controller={comment} />}
      <DeleteTaskDialog task={task} subtasks={subtasks} controller={remove} />
    </>
  );
}

/** Chat do painel aberto como tarefa: avisa que ele está fora do quadro e oferece trazê-lo. */
function ChatBadge({ task }: { task: Task }) {
  const { t } = useTranslation();
  return (
    <span className="text-muted-fg flex items-center gap-2 text-xs">
      <span className="border-line rounded-pill border px-2 py-0.5">{t("task.chatBadge")}</span>
      <PromoteChatButton task={task} className="h-auto px-2 py-0.5 text-xs" />
    </span>
  );
}

/** Tudo o que foi delegado abaixo de `id`, em qualquer nível. */
function descendants(tree: Task[], id: string): Task[] {
  const direct = tree.filter((task) => task.parent_id === id);
  return direct.flatMap((task) => [task, ...descendants(tree, task.id)]);
}

const newDeleteController = () => createAlertDialogController();

function DeleteTaskDialog({ task, subtasks, controller }: {
  task: Task;
  subtasks: number;
  controller: ReturnType<typeof newDeleteController>;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const remove = useDeleteTask();
  return (
    <AlertDialog controller={controller} onOpenChange={(open, details) => {
      if (open || details.returnValue !== "confirm") return;
      remove
        .mutateAsync(task.id)
        .then(() => navigate({ to: "/", search: (s) => s }))
        .catch((e: Error) => toast.error(t("task.deleteError"), { description: e.message }));
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("task.deleteTitle")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          {t("task.deleteDescription", { agent: AGENT_LABEL[task.agent] })}
          {subtasks > 0 && ` ${t("task.deleteSubtasks", { count: subtasks })}`}
        </AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("task.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" className="text-failed">{t("task.deleteConfirm")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function Meta({
  label,
  value,
  mono,
  wide,
  brand,
}: {
  label: string;
  value: ReactNode;
  mono?: boolean;
  wide?: boolean;
  brand?: Brand;
}) {
  return (
    <div className={cx("min-w-0", wide && "col-span-2 sm:max-w-md")}>
      <dt className="text-muted-fg text-xs">{label}</dt>
      <dd className={cx("mt-0.5 truncate tabular-nums", mono && "font-mono text-xs leading-5")} title={typeof value === "string" ? value : undefined}>
        {brand && <BrandDot brand={brand} className="mr-1.5 align-middle" />}
        {value}
      </dd>
    </div>
  );
}
