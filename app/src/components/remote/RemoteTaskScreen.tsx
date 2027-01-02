import { useMemo, useState, type ReactNode } from "react";
import { useNavigate } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { ArrowDownIcon, CheckIcon, ExternalLinkIcon, MonitorIcon, SquareIcon, Trash2Icon } from "lucide-react";
import {
  AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle, AlertDialogTrigger,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { ScrollArea, ScrollAreaContent, ScrollAreaScrollbar, ScrollAreaScrollToEnd, ScrollAreaThumb, ScrollAreaViewport } from "@ui-sdk/react/scroll-area";
import { toast } from "@ui-sdk/react/toast";
import { useReadingPoint } from "@/hooks/use-reading-point";
import { useScrollToEnd } from "@/hooks/use-scroll-to-end";
import { useRemoteAction, useDeleteRemote, useRemoteEvents, useRemoteTasks, useResolveRemote, useTaskPartial } from "@/lib/daemon";
import { RemoteConversation } from "@/lib/daemon/remote-conversation";
import { costText, taskParts, useCostDisplay } from "@/lib/cost";
import { cx } from "@/lib/cx";
import { dateTimeShort } from "@/lib/format";
import { externalHttpsUrl, openExternal } from "@/lib/links";
import { useNoticePlace } from "@/lib/notice-open";
import { pointerFocusProps } from "@/lib/pointer-focus";
import { canCancelRemote, lastKnown, onlyCopy, remoteAgent, remoteBlock, remoteRunning, remoteState, remoteStep, taskOf } from "@/lib/remote-tasks";
import { taskHeading } from "@/lib/task-name";
import { createTranscript, updateTranscript, userHistory, withPartial, type TranscriptMessage } from "@/lib/transcript";
import { isSettled, succeeded, type RemoteTask } from "@/api";
import { ConversationHeader } from "@/components/ConversationHeader";
import { TaskCli, TaskFace, TaskFaceLine } from "@/components/TaskFace";
import { Transcript, type TaskResult } from "@/components/Transcript";
import { TranscriptLevelMenu } from "@/components/TranscriptLevelMenu";
import { RemoteOriginBadge } from "@/components/workflows/WorkflowOrigin";
import { RemoteComposer } from "./RemoteComposer";
import { RemotePublish } from "./RemotePublish";
import { RemoteReviewDialog } from "./RemoteReviewDialog";
import { LastConfirmed, RemoteStatus, deletionText } from "./RemoteStatus";

/** A conversa de uma tarefa de outra máquina. O id só existe nas rotas dela: nada aqui pede `/api/tasks`. */
export function RemoteTaskScreen({ remoteId }: { remoteId: string }) {
  const { t } = useTranslation();
  const tasks = useRemoteTasks();
  const remote = tasks.data?.find((other) => other.id === remoteId);
  if (tasks.isPending) return <p role="status" className="av-shimmer text-muted-fg p-8 text-sm">{t("router.loadingScreen")}</p>;
  if (!remote) {
    return <p role={tasks.isError ? "alert" : undefined} className={cx("p-8 text-sm", tasks.isError ? "text-failed" : "text-muted-fg")}>
      {tasks.isError ? tasks.error.message : t("remote.notFound")}
    </p>;
  }
  return <Conversation key={remote.id} remote={remote} />;
}

function Conversation({ remote }: { remote: RemoteTask }) {
  const { t } = useTranslation();
  const task = taskOf(remote);
  const eventsQuery = useRemoteEvents(remote);
  const events = useMemo(() => eventsQuery.data ?? [], [eventsQuery.data]);
  const transcript = useMemo(() => createTranscript(), []);
  const messages = useMemo(() => updateTranscript(transcript, task, events), [transcript, task, events]);
  const history = useMemo(() => userHistory(messages), [messages]);
  const act = useRemoteAction(remote.id);
  const reading = useReadingPoint(remote.id, eventsQuery.isSuccess);
  const { controller, scrollToEnd } = useScrollToEnd(reading.viewport);
  useNoticePlace(remote.id, scrollToEnd);
  const agent = remoteAgent(remote);
  const running = remoteRunning(remote);
  const spent = costText(taskParts(task), useCostDisplay());
  const settled = isSettled(task.status);
  const result: TaskResult | null = remote.task?.summary && settled ? { text: remote.task.summary, failed: !succeeded(task.status), reply: false } : null;
  const pull = remote.task?.pull;
  const pullUrl = pull && externalHttpsUrl(pull.url)?.href;
  const worktree = remote.task?.worktree;
  const cancelBlock = remoteBlock(remote, "cancel");
  const origin = remoteStep(remote);

  return (
    <RemoteConversation value={act.mutateAsync}>
      <section aria-label={t("remote.conversation", { machine: remote.machine_name })}
        className="grid h-full min-h-0 min-w-0 flex-1 grid-cols-[minmax(0,1fr)] grid-rows-[max-content_minmax(min(20%,4rem),1fr)_minmax(0,max-content)]">
        <ConversationHeader
          lead={agent && <span className="flex items-center gap-1.5"><TaskFace task={task} size="md" status={remoteState(remote) === "task" ? task.status : undefined} /><TaskCli task={task} /></span>}
          title={<h1 title={task.prompt} className="min-w-0 flex-[1_1_10rem] truncate text-base font-semibold">{taskHeading(task)}</h1>}
          status={<>
            <RemoteStatus remote={remote} className="text-sm" />
            <span className="border-line text-fg inline-flex min-w-0 items-center gap-1 rounded-pill border px-2 py-px text-xs font-medium">
              <MonitorIcon aria-hidden className="text-muted-fg size-3.5 shrink-0" /><span className="sr-only">{t("machines.machine")}: </span><span className="truncate">{remote.machine_name}</span>
            </span>
            {origin && <RemoteOriginBadge run={origin.run} />}
            <span className="text-muted-fg flex min-w-0 flex-wrap items-center gap-x-2 text-xs">
              <span className="truncate">{remote.project_name}</span>
              <span>{t(`delegate.autonomy.${task.autonomy}`)}</span>
              {spent && <span className="tabular-nums">{spent}</span>}
              <LastConfirmed remote={remote} />
            </span>
          </>}
          actions={<>
            {worktree && <RemoteReviewDialog remote={remote} worktree={worktree} />}
            {worktree?.state === "active" && <RemotePublish remote={remote} />}
            {pull && pullUrl && (
              <Button onClick={() => void openExternal(pullUrl)} title={pullUrl}><ExternalLinkIcon aria-hidden /> <span>#{pull.number}</span></Button>
            )}
            {canCancelRemote(remote) && (
              <Button className="text-failed" disabled={act.isPending || !!cancelBlock} title={cancelBlock ? t(cancelBlock, { machine: remote.machine_name }) : undefined}
                onClick={() => act.mutate({ type: "cancel" }, { onError: (e) => toast.error(t("task.cancelError"), { description: e.message }) })}>
                <SquareIcon aria-hidden /> {t("task.cancel")}
              </Button>
            )}
            <DeleteRemote remote={remote} />
          </>}
          view={<TranscriptLevelMenu />}
        >
          <Notices remote={remote} />
        </ConversationHeader>
        <ScrollArea stickToEnd controller={controller} aria-label={t("panel.conversation")} className="relative min-h-0 min-w-0 rounded-none border-0">
          <ScrollAreaViewport ref={reading.ref} onScroll={(e) => reading.onScroll(e.currentTarget)} className="h-full overscroll-y-contain" {...pointerFocusProps}>
            <ScrollAreaContent className="mx-auto flex max-w-4xl flex-col gap-4 px-4 py-4 md:px-8">
              {remote.trimmed && <p className="text-muted-fg text-center text-xs">{t("remote.trimmed")}</p>}
              {eventsQuery.isError && <p role="alert" className="text-failed text-sm">{eventsQuery.error.message}</p>}
              <LiveRemote id={remote.id} messages={messages} running={running} windowed openAt={reading.openAt} result={result} permissionDock permissionOpen
                animateNew={eventsQuery.isSuccess} face={agent && <TaskFaceLine task={task} />} />
            </ScrollAreaContent>
          </ScrollAreaViewport>
          <ScrollAreaScrollbar><ScrollAreaThumb /></ScrollAreaScrollbar>
          <ScrollAreaScrollToEnd aria-label={t("task.scrollToEnd")}
            className="bg-bg absolute right-6 bottom-3 transition-opacity not-data-visible:pointer-events-none not-data-visible:opacity-0">
            <ArrowDownIcon aria-hidden />
          </ScrollAreaScrollToEnd>
        </ScrollArea>
        <RemoteComposer remote={remote} events={events} messages={messages} history={history} onSent={scrollToEnd} />
      </section>
    </RemoteConversation>
  );
}

/** A resposta ao vivo por cima da conversa. Sem `taskId`: anexos, imagens e arquivos ficam na máquina. */
function LiveRemote({ id, messages, running, ...props }: { id: string; messages: TranscriptMessage[]; running: boolean } & Omit<Parameters<typeof Transcript>[0], "messages" | "running" | "taskId">) {
  const partial = useTaskPartial(id);
  const visible = useMemo(() => withPartial(messages, running ? partial : null), [messages, running, partial]);
  return <Transcript {...props} messages={visible} running={running} />;
}

/** O que o usuário precisa saber ou decidir antes de ler a conversa. */
function Notices({ remote }: { remote: RemoteTask }) {
  const { t } = useTranslation();
  const resolve = useResolveRemote(remote.id);
  const navigate = useNavigate();
  const state = remoteState(remote);
  const machine = remote.machine_name;
  const decide = (resend: boolean) => resolve.mutate(resend, {
    // Enviar de novo cria outra tarefa: é ela que interessa agora.
    onSuccess: ({ id, machine_id }) => {
      if (id !== remote.id) void navigate({ to: "/machines/$machineId/tasks/$remoteId", params: { machineId: machine_id, remoteId: id }, search: (s) => s });
    },
    onError: (e) => toast.error(t("remote.resolveError"), { description: e.message }),
  });
  const box = (children: ReactNode, tone = "border-line") => <div role="status" className={cx("flex flex-col gap-2 rounded-lg border p-3 text-sm", tone)}>{children}</div>;
  if (remote.delivery === "unsure") {
    return box(<>
      <p className="font-medium">{t("remote.unsure.title")}</p>
      <p className="text-muted-fg">{t("remote.unsure.text", { machine })}</p>
      <div className="flex flex-wrap gap-2">
        <Button onClick={() => decide(true)} disabled={resolve.isPending || remote.detached} title={remote.detached ? t("remote.unsure.detached", { machine }) : undefined}>{t("remote.unsure.resend")}</Button>
        <Button onClick={() => decide(false)} disabled={resolve.isPending}>{t("remote.unsure.close")}</Button>
      </div>
      {remote.detached && <p className="text-muted-fg text-xs">{t("remote.unsure.detached", { machine })}</p>}
    </>, "border-blocked/60");
  }
  if (remote.delivery === "rejected") return box(<><p className="text-failed font-medium">{t("remote.rejected", { machine })}</p><p className="break-words">{remote.error}</p></>, "border-failed/60");
  if (remote.delivery === "cancelled") return box(<><p className="font-medium">{t("remote.cancelled")}</p><p className="text-muted-fg break-words">{remote.error ?? t("remote.cancelledUnsent", { machine })}</p></>);
  if (remote.detached) return box(<p>{t("remote.detachedNote", { machine })}</p>);
  if (remote.withheld) return box(<p>{t("remote.withheldNote", { machine, since: dateTimeShort(lastKnown(remote)) })}</p>);
  if (state === "waiting" && !remote.online) return box(<p>{t("remote.waitingNote", { machine })}</p>);
  if (remote.delivery === "accepted" && !remote.online) return box(<p>{t("remote.offlineNote", { machine, since: dateTimeShort(lastKnown(remote)) })}</p>);
  return null;
}

function DeleteRemote({ remote }: { remote: RemoteTask }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const remove = useDeleteRemote();
  const [onlyHere, setOnlyHere] = useState(false);
  const machine = remote.machine_name;
  const local = onlyCopy(remote);
  const blocked = onlyHere ? null : remoteBlock(remote, "delete");
  return (
    <AlertDialog onOpenChange={(open, details) => {
      if (open) return setOnlyHere(false);
      if (details.returnValue !== "confirm") return;
      remove.mutateAsync({ remote, force: onlyHere }).then(
        (gone) => { if (gone) void navigate({ to: "/", search: (s) => s }); else toast.info(deletionText(remote, t)); },
        (e: Error) => toast.error(t("remote.delete.error"), { description: e.message }),
      );
    }}>
      <AlertDialogTrigger disabled={remove.isPending} className="text-failed"><Trash2Icon aria-hidden /> {t("remote.delete.action")}</AlertDialogTrigger>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("remote.delete.title")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          {t(local ? "remote.delete.local" : remote.online ? "remote.delete.both" : "remote.delete.offline", { machine })}
        </AlertDialogDescription>
        {!local && (
          <label className="flex items-start gap-2 text-sm">
            <Checkbox checked={onlyHere} onCheckedChange={(on) => setOnlyHere(on === true)}><CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator></Checkbox>
            <span>{t("remote.delete.onlyHere", { machine })}</span>
          </label>
        )}
        {blocked && <p role="status" className="text-cancelled text-sm">{t(blocked, { machine })}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" disabled={!!blocked} title={blocked ? t(blocked, { machine }) : undefined} className="text-failed disabled:opacity-50">{t("remote.delete.action")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
