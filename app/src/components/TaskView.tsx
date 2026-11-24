import { useRef } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import {
  ArrowDownIcon,
  ChevronsDownUpIcon,
  ChevronsUpDownIcon,
  CopyIcon,
  FolderOpenIcon,
  RotateCcwIcon,
  SendIcon,
  SquareIcon,
  Trash2Icon, PencilLineIcon, ColumnsIcon } from "lucide-react";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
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
import { useCancelTask, useDeleteTask, useModelName, useRetryTask, useTaskTree, useTasks } from "@/lib/daemon";
import { MAX_COMPARE, compareCandidates } from "@/lib/compare";
import { cost, count, dateTime, duration, shortId } from "@/lib/format";
import { taskChatErrorKey, useTaskChat } from "@/lib/task-chat";
import { cx } from "@/lib/cx";
import { useTaskWorkspace } from "@/lib/task-workspace";
import { useTaskDetailsOpen } from "@/lib/layout";
import { modelBrand, type Brand } from "@/lib/brands";
import { AgentChip, BrandDot, StatusBadge } from "./StatusBadge";
import { WorkItemLink } from "./WorkItems";
import { Markdown } from "./Content";
import { ExportMenu } from "./TaskExport";
import { OpenInEditor } from "./OpenInEditor";
import { SourceCommentDialog } from "./SourceCommentDialog";
import { runCommand } from "@/lib/commands";
import { ReviewDialog } from "./ReviewDialog";
import { OpenTerminalButton } from "./OpenTerminalButton";
import { EditorSplit, FilesPanel, FilesSplit, useTaskFiles } from "./TaskFiles";
import { TaskTree } from "./TaskTree";
import { PinButton, TaskNotes } from "./TaskNotes";
import { ResumeInterrupted } from "./ResumeInterrupted";
import { TaskCriteria } from "./TaskCriteria";
import { StartNowButton, WaitReason } from "./WaitReason";
import { FailureHint } from "./FailureHint";
import { StallBadge } from "./StallBadge";
import { FollowUpButton } from "./FollowUpButton";
import { timeoutLabel } from "@/lib/timeout";
import { TaskLabels } from "./TaskLabels";
import { Transcript } from "./Transcript";
import { TaskTimeline } from "./TaskTimeline";

type TaskViewMode = "conversation" | "timeline";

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
  const view: TaskViewMode = storedView === "timeline" ? "timeline" : "conversation";
  // Recolher os detalhes deixa mais espaço para a conversa; vale para todas as tarefas.
  const [detailsOpen, setDetailsOpen] = useTaskDetailsOpen();
  const modelName = useModelName(task.agent, task.model);
  const running = !isTerminal(task.status);
  const worktree = task.worktree ?? null;
  // Sem a worktree não existe mais a pasta onde a sessão do agent foi gravada.
  const worktreeClosed = worktree != null && worktree.state !== "active";
  const chatErrorKey = taskChatErrorKey(chat.error);
  const tree = useTaskTree(task).data ?? [];
  const compareWith = compareCandidates(task, useTasks().data ?? []);
  const below = descendants(tree, task.id);
  // Soma só o que está abaixo desta tarefa; cada nível vê o custo do seu pedaço da árvore.
  const treeCost = below.reduce((sum, other) => sum + (other.cost_usd ?? 0), task.cost_usd ?? 0);

  return (
    <section className="grid min-h-0 min-w-0 grid-rows-[minmax(0,max-content)_minmax(min(20%,4rem),1fr)_minmax(0,max-content)]">
      <header className="border-line flex min-h-0 flex-col gap-3 overflow-y-auto overscroll-y-contain border-b px-4 py-4 md:px-8">
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-3">
              <h1
                className={cx(
                  "truncate text-xl font-semibold",
                  task.role ? "capitalize" : "text-muted-fg",
                )}
              >
                {task.role || t("task.noRole")}
              </h1>
              <StatusBadge status={task.status} className="text-sm" />
              <PinButton task={task} />
              <WaitReason task={task} className="text-sm" />
              <StartNowButton task={task} />
              <StallBadge task={task} className="text-sm" />
            </div>
            <div className="text-muted-fg mt-2 flex flex-wrap items-center gap-2 text-sm">
              <AgentChip agent={task.agent} />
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
              <Button
                ref={filesTrigger}
                aria-expanded={filesOpen}
                aria-controls="task-files"
                onClick={() => setFilesOpen(!filesOpen)}
                className="text-muted-fg h-auto border-transparent bg-transparent px-1 py-0 text-xs shadow-none"
              >
                <FolderOpenIcon aria-hidden /> {t("taskFiles.title")}
              </Button>
              <Button
                aria-expanded={detailsOpen}
                aria-controls="task-details"
                onClick={() => setDetailsOpen(!detailsOpen)}
                className="text-muted-fg h-auto border-transparent bg-transparent px-1 py-0 text-xs shadow-none"
              >
                {detailsOpen ? <ChevronsDownUpIcon aria-hidden /> : <ChevronsUpDownIcon aria-hidden />}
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
              <Button onClick={() => runCommand("delegate", task)}>
                <PencilLineIcon aria-hidden /> {t("task.editRetry")}
              </Button>
              <FollowUpButton task={task} />
              {compareWith.length > 0 && (
                <Button render={<Link to="/compare" search={{ ids: [task.id, ...compareWith.map((c) => c.id)].slice(0, MAX_COMPARE).join(",") }} />}>
                  <ColumnsIcon aria-hidden /> {t("compare.open")}
                </Button>
              )}
              {task.source && <SourceCommentDialog task={task} />}
              <OpenInEditor target={{ task: task.id }} />
              <ExportMenu task={task} />
              <DeleteTaskButton task={task} subtasks={below.length} />
            </div>
          )}
        </div>

        <div id="task-details" className={detailsOpen ? "contents" : "hidden"}>
        <dl className="grid grid-cols-2 gap-x-8 gap-y-2 text-sm sm:flex sm:flex-wrap">
          <Meta label={t("task.directory")} value={task.cwd} mono wide />
          {task.source && (
            <div className="col-span-2 min-w-0 sm:max-w-md">
              <dt className="text-muted-fg text-xs">{t(`workItems.label.${task.source.provider}`)}</dt>
              <dd className="mt-0.5 flex min-w-0">
                <WorkItemLink source={task.source} />
              </dd>
            </div>
          )}
          {task.tokens && (
            <Meta label={t("task.tokens")} value={t("task.tokensValue", { input: count(task.tokens.input), output: count(task.tokens.output) })} />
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
          {worktree && (
            <Meta
              label={t("task.worktree")}
              value={t(`task.worktree.${worktree.state}`, { branch: worktree.branch })}
            />
          )}
          <Meta label={t("task.autonomy")} value={t(`task.autonomy.${task.autonomy}`)} />
          <Meta
            label={t("task.model")}
            value={modelName
              ? (modelName !== task.model ? `${modelName} (${task.model})` : modelName)
              : task.model || t("task.defaultModel")}
            brand={modelBrand(task.agent, task.model)}
          />
          <Meta label={t("task.duration")} value={duration(task, now)} />
          {task.cost_usd != null && <Meta label={t("task.cost")} value={cost(task.cost_usd)!} />}
          {below.some((other) => other.cost_usd != null) && (
            <Meta label={t("task.treeCost")} value={cost(treeCost)!} />
          )}
        </dl>

        <ResumeInterrupted task={task} />
        <FailureHint task={task} />

        <TaskTree task={task} tasks={tree} />

        <TaskLabels task={task} />

        <TaskCriteria task={task} />

        <TaskNotes task={task} />

        {isTerminal(task.status) && task.summary && (
          <Collapsible defaultOpen>
            <div className="flex items-center gap-1">
              <CollapsibleTrigger className="h-auto border-0 bg-transparent px-0 text-sm font-medium">
                {t(task.status === "completed" ? "task.result" : "task.reason")}
              </CollapsibleTrigger>
              <CopyButton
                text={task.summary}
                label={t(task.status === "completed" ? "task.copyResult" : "task.copyReason")}
              />
            </div>
            <CollapsiblePanel
              className={cx(
                "mt-2 max-h-48 overflow-y-auto rounded-lg border p-3",
                task.status === "completed" ? "border-completed/50" : "border-failed/50",
              )}
            >
              <Markdown text={task.summary} />
            </CollapsiblePanel>
          </Collapsible>
        )}
        </div>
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
                {view === "timeline" ? (
                  <TaskTimeline task={task} events={events} />
                ) : (
                  <Transcript messages={chat.messages} running={running} showTechnical={technical} />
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
    </section>
  );
}

function Composer({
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

function DeleteTaskButton({ task, subtasks }: { task: Task; subtasks: number }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const remove = useDeleteTask();
  return (
    <AlertDialog onOpenChange={(open, details) => {
      if (open || details.returnValue !== "confirm") return;
      remove
        .mutateAsync(task.id)
        .then(() => navigate({ to: "/", search: (s) => s }))
        .catch((e: Error) => toast.error(t("task.deleteError"), { description: e.message }));
    }}>
      <AlertDialogTrigger className="text-failed">
        <Trash2Icon /> {t("task.delete")}
      </AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="flex w-[min(28rem,calc(100vw-2rem))] flex-col gap-4">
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

/** Botão só com ícone que copia `text` e avisa por toast. */
function CopyButton({ text, label }: { text: string; label: string }) {
  const { t } = useTranslation();
  return (
    <Button
      aria-label={label}
      title={label}
      onClick={() =>
        navigator.clipboard.writeText(text).then(
          () => toast.success(t("task.copied")),
          (e: unknown) => toast.error(t("task.copyError"), { description: e instanceof Error ? e.message : undefined }),
        )
      }
      className="text-muted-fg h-auto border-transparent bg-transparent px-1 py-0.5 shadow-none"
    >
      <CopyIcon aria-hidden className="size-3.5" />
    </Button>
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
