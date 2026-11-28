import { useMemo, useRef, useState } from "react";
import { Link } from "@tanstack/react-router";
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
  SendIcon,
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
import { Field, FieldError, FieldLabel } from "@ui-sdk/react/field";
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
import { Separator } from "@ui-sdk/react/separator";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { useNavigate } from "@tanstack/react-router";
import { AGENT_LABEL, isTerminal, type Task, type TaskEvent } from "@/api";
import { useNow } from "@/hooks/use-now";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useCancelTask, useDeleteTask, useModelName, usePromoteChat, useRetryTask, useTaskTree, useTasks } from "@/lib/daemon";
import { MAX_COMPARE, compareCandidates } from "@/lib/compare";
import { cost, count, dateTime, duration, shortId } from "@/lib/format";
import { costText, taskCost, taskParts, useCostDisplay } from "@/lib/cost";
import { taskChatErrorKey, useTaskChat } from "@/lib/task-chat";
import { cx } from "@/lib/cx";
import { useTaskWorkspace } from "@/lib/task-workspace";
import { useTaskDetailsOpen } from "@/lib/layout";
import { modelBrand, type Brand } from "@/lib/brands";
import { AgentChip, BrandDot, StatusBadge } from "./StatusBadge";
import { WorkItemLink } from "./WorkItems";
import { CopyButton } from "./CopyButton";
import { EXPORT_ITEMS, ExportMenu, useTaskExport } from "./TaskExport";
import { useOpenInEditor } from "./OpenInEditor";
import { SourceCommentDialog } from "./SourceCommentDialog";
import { runCommand } from "@/lib/commands";
import { ReviewDialog } from "./ReviewDialog";
import { OpenTerminalButton } from "./OpenTerminalButton";
import { EditorSplit, FilesPanel, FilesSplit, useTaskFiles } from "./TaskFiles";
import { TaskTree } from "./TaskTree";
import { PinButton, TaskNotes } from "./TaskNotes";
import { ResumeInterrupted } from "./ResumeInterrupted";
import { TaskTools } from "./TaskTools";
import { TaskCriteria } from "./TaskCriteria";
import { StartNowButton, WaitReason } from "./WaitReason";
import { FailureHint } from "./FailureHint";
import { StallBadge } from "./StallBadge";
import { FollowUpButton } from "./FollowUpButton";
import { timeoutLabel } from "@/lib/timeout";
import { sourceCommentLabel, sourceItemLabel } from "@/lib/work-item-sources";
import { TaskLabels } from "./TaskLabels";
import { RESULT_ID, Transcript, type TaskResult } from "./Transcript";
import { TaskTimeline } from "./TaskTimeline";
import { CommsPanel } from "./CommsPanel";
import { pluginOrigin } from "@/lib/task-origin";

type TaskViewMode = "conversation" | "timeline" | "comms";
const VIEW_MODES: readonly TaskViewMode[] = ["conversation", "timeline", "comms"];

export function TaskView({ task, events }: { task: Task; events: TaskEvent[] }) {
  const { t } = useTranslation();
  const now = useNow();
  const navigate = useNavigate();
  const chat = useTaskChat(task, events);
  const cancel = useCancelTask();
  const retry = useRetryTask();
  const { workspace: { filesOpen, message }, update } = useTaskWorkspace(task);
  const setFilesOpen = (open: boolean) => update((state) => ({ ...state, filesOpen: open }));
  const filesTrigger = useRef<HTMLButtonElement>(null);
  const detailsTrigger = useRef<HTMLButtonElement>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  const referenceFile = (reference: string) => {
    update((state) => ({
      ...state,
      message: state.message.trim() ? `${state.message.trimEnd()}\n${reference} ` : `${reference} `,
    }));
    composer.current?.focus();
  };
  const files = useTaskFiles(task, referenceFile);

  const [technical, setTechnical] = usePersistentState("av.showTechnical", false);
  const [storedView, setView] = usePersistentState<TaskViewMode>("av.taskView", "conversation");
  const view: TaskViewMode = VIEW_MODES.includes(storedView) ? storedView : "conversation";
  // Recolher os detalhes deixa mais espaço para a conversa; vale para todas as tarefas.
  const [detailsOpen, setDetailsOpen] = useTaskDetailsOpen();
  const modelName = useModelName(task.agent, task.model);
  const running = !isTerminal(task.status);
  const worktree = task.worktree ?? null;
  const plugin = pluginOrigin(task.meta);
  // Sem a worktree não existe mais a pasta onde a sessão do agent foi gravada.
  const worktreeClosed = worktree != null && worktree.state !== "active";
  const chatErrorKey = taskChatErrorKey(chat.error);
  const treeQuery = useTaskTree(task);
  const tree = useMemo(() => treeQuery.data ?? [], [treeQuery.data]);
  const taskAgents = useMemo(() => new Map([...tree, task].map((other) => [other.id, other.agent])), [tree, task]);
  const compareWith = compareCandidates(task, useTasks().data ?? []);
  const below = descendants(tree, task.id);
  // Soma só o que está abaixo desta tarefa; cada nível vê o custo do seu pedaço da árvore.
  const costMode = useCostDisplay();
  const treeCost = below.reduce((sum, other) => sum + (taskCost(other, costMode) ?? 0), taskCost(task, costMode) ?? 0);
  const shownCost = costText(taskParts(task), costMode);
  const spentText = task.cost_usd == null ? null
    : task.cost_estimated ? t("task.costEstimated", { cost: cost(task.cost_usd) }) : cost(task.cost_usd);
  const split = costMode === "equivalent" && task.cost_usd != null && task.api_equivalent_usd != null;

  const result: TaskResult | null = isTerminal(task.status) && task.summary
    ? { text: task.summary, failed: task.status !== "completed" }
    : null;
  const showResult = () => {
    if (view !== "conversation") setView("conversation");
    const smooth = !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    requestAnimationFrame(() =>
      document.getElementById(RESULT_ID)?.scrollIntoView({ block: "start", behavior: smooth ? "smooth" : "auto" }),
    );
  };
  const ghost = "text-muted-fg h-auto border-transparent bg-transparent px-1 py-0 text-xs shadow-none";

  return (
    <section className="relative flex min-h-0 min-w-0">
      <div className="grid min-h-0 min-w-0 flex-1 grid-rows-[minmax(0,max-content)_minmax(min(20%,4rem),1fr)_minmax(0,max-content)]">
      <header className="border-line flex min-h-0 flex-col gap-3 overflow-y-auto overscroll-y-contain border-b px-4 py-3 md:px-8">
        <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-3">
              <h1 title={task.prompt} className="line-clamp-2 max-w-full min-w-0 text-xl font-semibold break-words">
                {task.prompt}
              </h1>
              <StatusBadge status={task.status} className="text-sm" />
              <PinButton task={task} />
              {task.chat && <ChatBadge task={task} />}
              <WaitReason task={task} className="text-sm" />
              <StartNowButton task={task} />
              <StallBadge task={task} className="text-sm" />
            </div>
            <div className="text-muted-fg mt-1.5 flex flex-wrap items-center gap-2 text-sm">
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
              {result && (
                <Button onClick={showResult} className={cx(ghost, result.failed ? "text-failed" : "text-completed")}>
                  <ArrowDownIcon aria-hidden /> {t(result.failed ? "task.goToReason" : "task.goToResult")}
                </Button>
              )}
              <Button
                ref={filesTrigger}
                aria-expanded={filesOpen}
                aria-controls="task-files"
                onClick={() => setFilesOpen(!filesOpen)}
                className={ghost}
              >
                <FolderOpenIcon aria-hidden /> {t("taskFiles.title")}
              </Button>
              <Button
                ref={detailsTrigger}
                aria-expanded={detailsOpen}
                aria-controls="task-details"
                onClick={() => setDetailsOpen(!detailsOpen)}
                className={ghost}
              >
                <PanelRightIcon aria-hidden />
                {t(detailsOpen ? "layout.hideDetails" : "layout.showDetails")}
              </Button>
            </div>
          </div>
          {running ? (
            <div className="flex flex-wrap gap-2">
              {worktree && <ReviewDialog task={task} worktree={worktree} />}
              <ExportMenu task={task} />
              <Button
                className="text-failed"
                data-agent-confirm={t("task.cancelConfirm")}
                onClick={() =>
                  cancel.mutateAsync(task.id).catch((e: Error) =>
                    toast.error(t("task.cancelError"), { description: e.message }),
                  )
                }
              >
                <SquareIcon /> {t("task.cancel")}
              </Button>
            </div>
          ) : (
            <div className="flex flex-wrap gap-2">
              {worktree && <ReviewDialog task={task} worktree={worktree} />}
              {task.session_id && !worktreeClosed && (
                <OpenTerminalButton
                  target={{ agent: task.agent, cwd: worktree?.dir ?? task.cwd, session_id: task.session_id }}
                />
              )}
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
              <FollowUpButton task={task} />
              <MoreActions task={task} compareWith={compareWith} subtasks={below.length} />
            </div>
          )}
        </div>

        <ResumeInterrupted task={task} />
        <FailureHint task={task} />
      </header>

      <FilesSplit
        open={filesOpen}
        main={<EditorSplit files={files}>
          <ScrollArea stickToEnd aria-label={t(`task.view.${view}`)} className="relative min-h-0 min-w-0 flex-1 rounded-none border-0">
            <ScrollAreaViewport className="h-full overscroll-y-contain">
              <ScrollAreaContent className="mx-auto flex max-w-4xl flex-col gap-4 px-4 py-5 md:px-8">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <h2 className="sr-only">{t(`task.view.${view}`)}</h2>
                  <SegmentedControl
                    aria-label={t("task.view")}
                    value={view}
                    onValueChange={(value) => value && setView(value as TaskViewMode)}
                    className="text-xs"
                  >
                    <SegmentedControlIndicator />
                    <SegmentedControlItem value="conversation">{t("task.view.conversation")}</SegmentedControlItem>
                    <SegmentedControlItem value="timeline">{t("task.view.timeline")}</SegmentedControlItem>
                    <SegmentedControlItem value="comms">{t("task.view.comms")}</SegmentedControlItem>
                  </SegmentedControl>
                  {view === "conversation" && (
                    <label className="text-muted-fg flex items-center gap-2 text-xs">
                      <Switch checked={technical} onCheckedChange={setTechnical}>
                        <SwitchThumb />
                      </Switch>
                      {t("task.technicalDetails")}
                    </label>
                  )}
                </div>
                <Separator decorative />
                {view === "comms" ? (
                  <CommsPanel node={{ kind: "task", id: task.id }} taskAgents={taskAgents} />
                ) : view === "timeline" ? (
                  <TaskTimeline task={task} events={events} />
                ) : (
                  <Transcript messages={chat.messages} running={running} showTechnical={technical} result={result} />
                )}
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

      <Composer
        text={message}
        setText={(text) => update((state) => ({ ...state, message: text }))}
        inputRef={composer}
        disabled={running}
        canContinue={task.session_id != null}
        closed={worktreeClosed}
        onSend={(text) => chat.sendMessage(text)}
        error={chatErrorKey ? t(chatErrorKey) : (chat.error?.message ?? null)}
      />
      </div>

      {detailsOpen && (
        <aside
          id="task-details"
          aria-label={t("task.details")}
          // Em telas estreitas o painel cobre a conversa; a partir de lg fica ao lado.
          className="border-line bg-bg absolute inset-y-0 end-0 z-10 flex w-[min(22rem,100%)] flex-col overflow-y-auto overscroll-y-contain border-s shadow-lg lg:static lg:w-80 lg:shadow-none xl:w-88"
        >
          <div className="border-line flex items-center justify-between gap-2 border-b px-4 py-2.5">
            <h2 className="text-sm font-semibold">{t("task.details")}</h2>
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
          <div className="flex flex-col gap-5 px-4 py-4">
            <dl className="grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
              <Meta label={t("task.directory")} value={task.cwd} mono wide />
              {plugin && <Meta label={t("task.createdBy")} value={t("task.createdByPlugin", { id: plugin })} wide />}
              {task.source && (
                <div className="col-span-2 min-w-0">
                  <dt className="text-muted-fg text-xs">{sourceItemLabel(t, task.source.provider)}</dt>
                  <dd className="mt-0.5 flex min-w-0">
                    <WorkItemLink source={task.source} />
                  </dd>
                </div>
              )}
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
                  ? (modelName !== task.model ? `${modelName} (${task.model})` : modelName)
                  : task.model || t("task.defaultModel")}
                brand={modelBrand(task.agent, task.model)}
                wide
              />
              <Meta label={t("task.autonomy")} value={t(`task.autonomy.${task.autonomy}`)} />
              <Meta label={t("task.duration")} value={duration(task, now)} />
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
              {task.timeout_secs ? (
                <Meta label={t("task.timeout")} value={task.timeout_secs % 60 === 0 ? timeoutLabel(task.timeout_secs / 60, t) : `${task.timeout_secs} s`} />
              ) : null}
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
        </aside>
      )}
    </section>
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
  const promote = usePromoteChat();
  return (
    <span className="text-muted-fg flex items-center gap-2 text-xs">
      <span className="border-line rounded-pill border px-2 py-0.5">{t("task.chatBadge")}</span>
      <Button
        disabled={promote.isPending}
        title={t("panel.promoteHint")}
        onClick={() =>
          promote
            .mutateAsync(task.id)
            .then(() => toast.success(t("panel.promoted")))
            .catch((e: Error) => toast.error(t("panel.promoteError"), { description: e.message }))
        }
        className="h-auto px-2 py-0.5 text-xs"
      >
        {t("panel.promote")}
      </Button>
    </span>
  );
}

export function Composer({
  text,
  setText,
  inputRef,
  disabled,
  canContinue,
  closed,
  onSend,
  error,
}: {
  text: string;
  setText: (text: string) => void;
  inputRef: React.Ref<HTMLTextAreaElement>;
  disabled: boolean;
  canContinue: boolean;
  closed: boolean;
  onSend: (text: string) => Promise<void>;
  error: string | null;
}) {
  const { t } = useTranslation();
  const blocked = disabled || !canContinue || closed;
  const submit = async () => {
    const value = text.trim();
    if (!value || blocked) return;
    setText("");
    await onSend(value);
  };

  return (
    <form
      className="border-line min-h-0 overflow-y-auto overscroll-y-contain border-t px-4 py-3 md:px-8"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      <div className="mx-auto flex max-w-4xl items-end gap-2">
        <Field className="flex-1" invalid={error != null}>
          <FieldLabel className="sr-only">{t("task.composer.label")}</FieldLabel>
          <Textarea
            ref={inputRef}
            autoResize
            submitShortcut="enter"
            value={text}
            onValueChange={setText}
            disabled={blocked}
            placeholder={
              closed
                ? t("task.composer.worktreeClosed")
                : !canContinue
                ? t("task.composer.noSession")
                : disabled
                  ? t("task.composer.wait")
                  : t("task.composer.placeholder")
            }
            className="max-h-48 min-h-10 w-full"
          />
          {error && <FieldError match>{error}</FieldError>}
        </Field>
        <Button
          type="submit"
          disabled={blocked || !text.trim()}
          aria-label={t("task.composer.send")}
          data-agent-confirm={t("task.composer.sendConfirm")}
        >
          <SendIcon />
        </Button>
      </div>
    </form>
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
  value: string;
  mono?: boolean;
  wide?: boolean;
  brand?: Brand;
}) {
  return (
    <div className={cx("min-w-0", wide && "col-span-2 sm:max-w-md")}>
      <dt className="text-muted-fg text-xs">{label}</dt>
      <dd className={cx("mt-0.5 truncate tabular-nums", mono && "font-mono text-xs leading-5")} title={value}>
        {brand && <BrandDot brand={brand} className="mr-1.5 align-middle" />}
        {value}
      </dd>
    </div>
  );
}
