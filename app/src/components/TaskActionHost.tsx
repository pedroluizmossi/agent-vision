import { portable } from "@/lib/message";
import { Suspense, lazy, useEffect, useState } from "react";
import { handoffBlock, handoffOf, openHandoff } from "@/lib/handoff";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "@tanstack/react-router";
import { createDialogController } from "@ui-sdk/react/dialog";
import { Dialog, DialogBackdrop, DialogContent, DialogTitle } from "@ui-sdk/react/dialog";
import { AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle } from "@ui-sdk/react/alert-dialog";
import { toast } from "@ui-sdk/react/toast";
import { conversationRoute } from "@/lib/chats";
import { AGENT_LABEL, ApiError, api, isIdle, isSettled, type Feature, type Task } from "@/api";
import { invalidateActions, runAction, useActionHandler, type ActionContext } from "@/lib/actions";
import { fullTaskOf, isTaskTarget, taskOf, type TaskData } from "@/lib/actions/tasks";
import { MAX_COMPARE, compareCandidates } from "@/lib/compare";
import {
  useAnnotateTask, useCancelTask, useCloseTask, useMergeWorktree, usePromoteChat, useRetryDeliveries, useRetryTask,
  useAgentFeature, useDeleteTask, useTask, useTaskPull, useTaskTree, useTasks,
} from "@/lib/daemon";
import { openExternal } from "@/lib/links";
import { refreshTaskCommands } from "@/lib/command-results";
import { followUpPrompt } from "@/lib/follow-up";
import { useUserSettings } from "@/lib/settings-context";
import { descendants } from "@/lib/task-tree";
import { taskName, taskRequest } from "@/lib/task-name";
import { taskTitle } from "@/lib/task-actions";
import { useOpenTerminal } from "@/lib/terminals";
import { RenameForm } from "./ConversationActions";
import { copyText } from "./menus/ActionMenu";
import { PullTextDialog } from "./PullTextDialog";
import { SourceCommentDialog } from "./SourceCommentDialog";
import { exportTask, type ExportAction } from "./TaskExport";
import { taskSearch } from "./board/executions/list-view";

// Os que mostram diff e conversa trazem o Markdown e o realce de código: só carregam quando abrem.
const ReviewDialog = lazy(() => import("./ReviewDialog").then((m) => ({ default: m.ReviewDialog })));
const AsideDialog = lazy(() => import("./SessionDialogs").then((m) => ({ default: m.AsideDialog })));
const ForkDialog = lazy(() => import("./SessionDialogs").then((m) => ({ default: m.ForkDialog })));

type Modal = { kind: "cancel" | "review"; task: TaskData } | { kind: "delete" | "rename" | "fork" | "pull"; task: Task }
  | { kind: "aside"; task: Task; quote?: string };

/**
 * Quem executa as ações de tarefa (`lib/actions/tasks.ts`), montado uma vez no shell. Nenhuma linha registra
 * handler: o alvo diz a tarefa, e os diálogos (cancelar, apagar, renomear, revisar, comentar) ficam aqui.
 */
export function TaskActionHost() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const tasks = useTasks().data;
  const ask = useUserSettings().commentOnClose === "ask";
  const retry = useRetryTask();
  const cancel = useCancelTask();
  const merge = useMergeWorktree();
  const pull = useTaskPull();
  const annotate = useAnnotateTask();
  const close = useCloseTask();
  const promote = usePromoteChat();
  const deliveries = useRetryDeliveries();
  const terminal = useOpenTerminal();
  const [modal, setModal] = useState<Modal>();
  const [commenting, setCommenting] = useState<Task>();
  const [rebuilding, setRebuilding] = useState<{ task: Task; message: string }>();
  const [comment] = useState(() => createDialogController());
  // Uma operação por tarefa de cada vez: o botão e o item do menu da mesma tarefa ficam desligados juntos.
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => { invalidateActions(); }, [busy]);
  useEffect(() => { if (commenting) comment.open(); }, [commenting, comment]);

  const track = <T,>(key: string, work: () => Promise<T>) => {
    setBusy((prev) => new Set(prev).add(key));
    return work().finally(() => setBusy((prev) => {
      const next = new Set(prev);
      next.delete(key);
      return next;
    }));
  };
  const error = (key: string) => (e: Error) => void toast.error(t(key), { description: e.message });
  const free = (op: string) => (ctx: ActionContext) => { const task = taskOf(ctx); return !!task && !busy.has(`${op}:${task.id}`); };
  // A visão e o item abertos são do Quadro e não vão para a tela da tarefa.
  const open = (task: TaskData) => void navigate({ to: conversationRoute(task), params: { taskId: task.id }, search: taskSearch });

  // As listas abaixo são fixas: os hooks rodam sempre na mesma ordem.
  const handleData = (id: string, run: (task: TaskData, ctx: ActionContext) => unknown, op?: string) =>
    useActionHandler(id, (ctx) => {
      const task = taskOf(ctx);
      if (!task) return false;
      void run(task, ctx);
    }, op ? free(op) : undefined);
  // As que precisam da tarefa inteira (a definição já as esconde com o resumo).
  const handle = (id: string, run: (task: Task, ctx: ActionContext) => unknown, op?: string) =>
    useActionHandler(id, (ctx) => {
      const task = fullTaskOf(ctx);
      if (!task) return false;
      void run(task, ctx);
    }, op ? free(op) : undefined);

  const doCancel = (task: TaskData) => track(`cancel:${task.id}`, () => cancel.mutateAsync(task.id))
    .then(() => void toast(t("board.cancelled")), error("task.cancelError"));
  const doExport = (action: ExportAction) => (task: TaskData) => track(`export:${task.id}`, () => exportTask(task, action, t));

  handleData("task.open", open);
  handle("task.rename", (task) => setModal({ kind: "rename", task }));
  handleData("task.review", (task) => setModal({ kind: "review", task }));
  handle("task.delete", (task) => setModal({ kind: "delete", task }));
  // O botão fica ao lado da tarefa e carrega a confirmação para agents; no menu e na paleta, pergunta antes.
  handleData("task.cancel", (task, ctx) => ctx.surface === "button" ? doCancel(task) : setModal({ kind: "cancel", task }), "cancel");
  handleData("task.retry", (task, ctx) => track(`retry:${task.id}`, () => retry.mutateAsync(task.id)).then((next) => {
    // Quem está na tarefa vai para a nova; das listas, só o aviso.
    if (ctx.params.taskId === task.id) open(next);
    else toast.success(t("home.retried"));
  }, error("task.retryError")), "retry");
  handleData("task.merge", (task) => track(`merge:${task.id}`, () => merge.mutateAsync(task.id))
    .then(() => void toast.success(t("board.merged", { title: taskTitle(task).split("\n", 1)[0] })), error("review.mergeError")), "merge");
  // Commits de fora no branch do PR: o daemon avisa (`publish_warn`) e refazer o branch pede confirmação.
  const publishPull = (task: Task, rebuild?: boolean) => track(`pull:${task.id}`, () => pull.publish(task.id, rebuild ? { rebuild } : undefined))
    .then((saved) => void toast.success(t("pull.updated", { number: saved.pull?.number })), (e: Error) => {
      if (!rebuild && e instanceof ApiError && e.code === "publish_warn") setRebuilding({ task, message: e.message });
      else error("pull.publishError")(e);
    });
  // Abrir passa pela revisão do texto; atualizar só leva os commits, e o texto do PR fica como está.
  handle("task.pull.publish", (task) => task.pull ? publishPull(task) : setModal({ kind: "pull", task }), "pull");
  handle("task.pull.edit", (task) => setModal({ kind: "pull", task }), "pull");
  handle("task.pull.fix", (task) => track(`pull:${task.id}`, () => pull.fix(task.id))
    .then(() => void toast.success(t("pull.fixSent")), error("pull.fixError")), "pull");
  handle("task.pull.refresh", (task) => track(`pull:${task.id}`, () => pull.refresh(task.id)).catch(error("pull.refreshError")), "pull");
  handle("task.pull.view", (task) => { if (task.pull) void openExternal(task.pull.url); });
  const pin = (task: Task) => track(`pin:${task.id}`, () => annotate.mutateAsync({ id: task.id, pinned: !task.pinned }))
    .catch(error("task.annotateError"));
  handle("task.pin", pin, "pin");
  handle("task.unpin", pin, "pin");
  handleData("task.export", doExport("download"), "export");
  handleData("task.copyMarkdown", doExport("copy"), "export");
  handleData("task.copyChat", doExport("copy-chat"), "export");
  handleData("task.copyLink", doExport("link"), "export");
  handleData("task.copyId", (task) => copyText(task.id));
  handle("task.copyPrompt", (task) => copyText(taskRequest(task)));
  handleData("task.openEditor", (task) => api.openTaskInEditor(task.id).then(
    (r) => void toast.success(t("editor.opened"), { description: r.opened }), error("editor.error")));
  handle("task.openTerminal", (task) => track(`terminal:${task.id}`, () => terminal.mutateAsync({
    agent: task.agent, cwd: task.worktree?.dir ?? task.cwd, session_id: task.session_id, task_id: task.id,
  })).catch(error("terminal.openError")), "terminal");
  handle("task.handoff", (task) => { if (!handoffBlock(task)) openHandoff(handoffOf(task)); });
  handle("task.promote", (task) => track(`promote:${task.id}`, () => promote.mutateAsync(task.id))
    .then(() => void toast.success(t("panel.promoted")), error("panel.promoteError")), "promote");
  handleData("task.startNow", (task) => track(`start:${task.id}`, () => api.startNow(task.id))
    .then(() => void toast.success(t("wait.startedNow")), error("wait.startNowError")), "start");
  handle("task.toggleClosed", (task) => track(`close:${task.id}`, () => close.mutateAsync({ id: task.id, closed: !task.closed_at }))
    .then((saved) => {
      // Com item vinculado, encerrar abre o comentário para o usuário revisar; nada sai sozinho.
      if (ask && !saved.commented_at && saved.closed_at && isSettled(saved.status) && saved.source) setCommenting(saved);
    }, error("taskClose.error")), "close");
  // Cópia nova a cada pedido: a mesma tarefa de novo também reabre o diálogo.
  handle("task.comment", (task) => setCommenting({ ...task }));
  handle("task.continue", (task) => track(`continue:${task.id}`, async () => {
    // Sem worktree aberta não há diff para listar; a revisão falhar não impede continuar.
    const files = task.worktree?.state === "active" ? await api.taskReview(task.id).then((r) => r.files, () => []) : [];
    runAction("tasks.delegate", { kind: "prefill", prompt: followUpPrompt(task, files, t), parts: portable(task.parts), cwd: task.cwd });
  }), "continue");
  handle("task.resume", (task) => track(`resume:${task.id}`, () => api.sendMessage(task.id, t("resume.message")))
    .then(() => {
      void refreshTaskCommands(queryClient, task.id);
      toast.success(t("resume.done"));
    }, error("resume.error")), "resume");
  handleData("task.retryDelivery", (task) => track(`delivery:${task.id}`, () => deliveries.mutateAsync(task.id))
    .catch(error("task.retryDeliveryError")), "delivery");
  useActionHandler("task.compare", (ctx) => {
    const task = fullTaskOf(ctx);
    if (!task) return false;
    const ids = [task.id, ...compareCandidates(task, tasks ?? []).map((c) => c.id)].slice(0, MAX_COMPARE);
    void navigate({ to: "/compare", search: { ids: ids.join(",") } });
  }, undefined, (ctx) => {
    const task = fullTaskOf(ctx);
    return !!task && compareCandidates(task, tasks ?? []).length > 0;
  });
  const has = useAgentFeature();
  // A CLI que não atende o recurso não mostra a ação.
  const session = (id: string, kind: "aside" | "fork", feature: Feature) => useActionHandler(id, (ctx) => {
    const task = fullTaskOf(ctx);
    if (!task) return false;
    setModal({ kind, task, quote: isTaskTarget(ctx.payload) && !ctx.payload.summary ? ctx.payload.quote : undefined });
  }, undefined, (ctx) => { const task = fullTaskOf(ctx); return !!task && has(task.agent, feature); });
  session("task.aside", "aside", "side_question");
  session("task.fork", "fork", "fork_conversation");
  useEffect(() => { invalidateActions(); }, [has]);
  // A lista de tarefas muda quem tem com o que comparar.
  useEffect(() => { invalidateActions(); }, [tasks]);

  const dismiss = () => setModal(undefined);
  return <>
    {commenting?.source && <SourceCommentDialog key={commenting.id} task={commenting} controller={comment} />}
    <Suspense>{modal?.kind === "review" && <MenuReview task={modal.task} close={dismiss} />}</Suspense>
    {modal?.kind === "rename" && <Dialog open onOpenChange={(next) => { if (!next) dismiss(); }}>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        <RenameForm task={modal.task} close={dismiss} heading={<DialogTitle>{t("task.rename")}</DialogTitle>} />
      </DialogContent>
    </Dialog>}
    <Suspense>{modal?.kind === "aside" && <AsideDialog task={modal.task} quote={modal.quote} close={dismiss} />}</Suspense>
    <Suspense>{modal?.kind === "fork" && <ForkDialog task={modal.task} close={dismiss} opened={(next) => {
      dismiss();
      open(next);
    }} />}</Suspense>
    {modal?.kind === "pull" && <PullTextDialog task={modal.task} close={dismiss} save={({ title, body }, seen) => track(`pull:${modal.task.id}`, async () => {
      if (!modal.task.pull) {
        const saved = await pull.publish(modal.task.id, { title, body });
        toast.success(t("pull.opened", { number: saved.pull?.number }));
        return;
      }
      await pull.edit(modal.task.id, {
        ...(title !== seen.title && { title }), ...(body !== seen.body && { body }), seen: { title: seen.title, body: seen.body },
      });
      toast.success(t("pull.edited", { number: modal.task.pull.number }));
    })} />}
    {modal?.kind === "delete" && <RemoveDialog task={modal.task} close={dismiss} />}
    {rebuilding && <AlertDialog open onOpenChange={(next, details) => {
      if (next) return;
      setRebuilding(undefined);
      if (details.returnValue === "confirm") void publishPull(rebuilding.task, true);
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle>{t("pull.rebuildTitle")}</AlertDialogTitle>
        <AlertDialogDescription>{rebuilding.message}</AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("task.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" data-agent-confirm={t("pull.rebuild")} className="text-failed">{t("pull.rebuild")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>}
    {modal?.kind === "cancel" && <CancelDialog task={modal.task} close={dismiss} cancel={(task) => void doCancel(task)} />}
  </>;
}

/** A revisão aberta por um menu segue a tarefa ao vivo: a linha do menu só entrega o retrato do clique. */
function MenuReview({ task, close }: { task: TaskData; close: () => void }) {
  const live = useTask(task.id).data ?? task;
  const worktree = live.worktree ?? task.worktree;
  return worktree && <ReviewDialog task={live} worktree={worktree} open onOpenChange={(next) => { if (!next) close(); }} />;
}

/** Segue a tarefa ao vivo, como a revisão: se ela termina com o diálogo aberto, "Cancelar tudo" trava. */
function CancelDialog({ task, close, cancel }: { task: TaskData; close: () => void; cancel: (task: TaskData) => void }) {
  const { t } = useTranslation();
  const live = useTask(task.id).data ?? task;
  return (
    <AlertDialog open onOpenChange={(open, details) => {
      if (open) return;
      close();
      if (details.returnValue === "confirm" && !isSettled(live.status)) cancel(live);
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle>{t("task.cancelAllTitle")}</AlertDialogTitle>
        <AlertDialogDescription>{t("contextMenu.stop", { name: taskName(live) })}</AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("shortcuts.close")}</AlertDialogClose>
          <AlertDialogClose value="confirm" data-agent-confirm={t("task.cancelConfirm")} disabled={isSettled(live.status)}
            className="text-failed">{t("task.cancelAll")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function RemoveDialog({ task, close }: { task: Task; close: () => void }) {
  const live = useTask(task.id).data ?? task;
  const tree = useTaskTree(live);
  return <DeleteTaskDialog task={live} subtasks={tree.data && descendants(tree.data, task.id).length} close={close} />;
}

function DeleteTaskDialog({ task, subtasks, close }: {
  task: Task; subtasks?: number; close: () => void;
}) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { taskId } = useParams({ strict: false });
  const remove = useDeleteTask();
  return (
    <AlertDialog open onOpenChange={(open, details) => {
      if (open) return;
      close();
      if (details.returnValue !== "confirm" || !isIdle(task.status)) return;
      remove.mutateAsync(task.id)
        .then(() => taskId === task.id && void navigate({ to: "/", search: (s) => s }))
        .catch((e: Error) => toast.error(t("task.deleteError"), { description: e.message }));
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("task.deleteTitle")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">
          <strong>{taskName(task)}</strong>{" "}
          {t("task.deleteDescription", { agent: AGENT_LABEL[task.agent] })}
          {subtasks == null ? " " + t("contextMenu.deleteChildren")
            : subtasks > 0 && " " + t("task.deleteSubtasks", { count: subtasks })}
        </AlertDialogDescription>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("task.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" disabled={!isIdle(task.status)} data-agent-confirm={t("task.deleteTitle")} className="text-failed">{t("task.deleteConfirm")}</AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
