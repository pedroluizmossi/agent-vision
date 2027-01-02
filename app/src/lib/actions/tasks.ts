import {
  ArrowRightLeftIcon,
  ClipboardCopyIcon,
  CodeIcon,
  ColumnsIcon,
  DownloadIcon,
  ExternalLinkIcon,
  ForwardIcon,
  GitBranchIcon, HashIcon,
  GitForkIcon,
  MessageCircleQuestionIcon,
  GitMergeIcon,
  GitPullRequestArrowIcon,
  GitPullRequestIcon,
  RefreshCwIcon,
  WrenchIcon,
  LinkIcon,
  MessageSquareReplyIcon,
  MessageSquareTextIcon,
  PencilIcon,
  PencilLineIcon,
  PinIcon,
  PinOffIcon,
  PlayIcon,
  RotateCcwIcon,
  RotateCwIcon,
  SquareIcon,
  SquareKanbanIcon,
  SquareTerminalIcon,
  Trash2Icon,
  CircleCheckIcon,
} from "lucide-react";
import { providerOf } from "@/lib/providers";
import { isIdle, isSettled, type Task, type TaskSummary } from "@/api";
import { handoffBlock } from "@/lib/handoff";
import type { ActionContext, ActionDef } from "@/lib/actions";
import { runAction } from "@/lib/actions";
import { bulkApplies, canMessage } from "@/lib/bulk";
import i18n from "@/lib/i18n";
import { sourceCommentText } from "@/lib/work-item-sources";
import { keepsWork } from "@/lib/workflows";
import { waitText } from "@/components/WaitReason";

/**
 * As operações de uma tarefa (ou chat), declaradas uma vez. O alvo é só dado (`{ kind: "task", task }`); quem
 * executa é o `TaskActionHost`, montado uma vez no shell, que também é dono dos diálogos (cancelar, apagar,
 * renomear, revisar, comentar no item). Botões (`ActionButton`), o menu de contexto (`MenuItems`), o "Mais" da
 * tela (`ActionMenuItem`) e agents resolvem a mesma regra.
 */
/**
 * A tarefa inteira, ou o resumo que o painel inicial recebe (`summary`). As ações que precisam do resto
 * (fixar, encerrar, renomear...) só aparecem com a tarefa inteira.
 */
/** `quote` é um trecho da conversa que a ação leva para o campo dela (a pergunta paralela). */
export type TaskTarget = { kind: "task"; task: Task; summary?: undefined; quote?: string } | { kind: "task"; task: TaskSummary; summary: true };

export type TaskData = TaskSummary & Partial<Task>;

export function isTaskTarget(value: unknown): value is TaskTarget {
  return !!value && typeof value === "object" && "kind" in value && value.kind === "task"
    && "task" in value && !!value.task && typeof value.task === "object";
}

export const taskOf = ({ payload }: Pick<ActionContext, "payload">): TaskData | undefined =>
  isTaskTarget(payload) ? payload.task : undefined;

export const fullTaskOf = ({ payload }: Pick<ActionContext, "payload">): Task | undefined =>
  isTaskTarget(payload) && !payload.summary ? payload.task : undefined;

/** A tarefa parada, com a worktree de pé e sem PR já encerrado: dá para abrir ou atualizar o pull request. */
export const canPublish = (task: Task) =>
  isSettled(task.status) && task.worktree?.state === "active" && (!task.pull || task.pull.state === "open");

/** O nome de encerrar/reabrir no estado da tarefa. */
export function closeTitle(task: TaskData) {
  const settled = isSettled(task.status);
  return task.closed_at ? (settled ? "taskClose.reopen" : "taskClose.undo") : (settled ? "taskClose.close" : "taskClose.closeWhenDone");
}

type Def = Omit<ActionDef, "category" | "contextual" | "menu" | "visible"> & {
  menu?: [group: number, order: number];
  /** Só com a tarefa inteira (o resumo não traz o campo de que a regra ou a execução precisam). */
  full?: boolean;
  visible?: (task: Task) => boolean;
};

const task = ({ menu, visible, full, ...def }: Def): ActionDef => ({
  ...def,
  category: "tasks",
  contextual: true,
  menu: menu && { kind: "task", group: menu[0], order: menu[1] },
  visible: (ctx) => {
    const task = full ? fullTaskOf(ctx) : taskOf(ctx);
    if (!task) return false;
    // O resumo tem os campos das regras sem `full`; o que falta nele conta como ausente.
    return visible?.(task as Task) ?? true;
  },
});

export const TASK_ACTIONS: ActionDef[] = [
  task({ id: "task.open", title: "board.open", icon: ExternalLinkIcon, menu: [0, 0] }),
  task({
    id: "task.edit", full: true, title: "task.editRetry", icon: PencilLineIcon, menu: [0, 1],
    visible: (task) => !keepsWork(task),
    run: (ctx) => { runAction("tasks.delegate", taskOf(ctx)); },
  }),
  task({ id: "task.rename", full: true, title: "task.rename", icon: PencilIcon, menu: [0, 2] }),
  task({
    id: "task.review", title: "review.open", icon: GitBranchIcon, menu: [0, 3],
    visible: (task) => !!task.worktree && task.worktree.state !== "discarded",
  }),
  // Os dois só aparecem na CLI que os atende (`AgentInfo.features`): quem sabe é o `TaskActionHost`.
  task({ id: "task.aside", full: true, title: "aside.title", icon: MessageCircleQuestionIcon, menu: [0, 5], visible: (task) => !!task.session_id && !task.closed_at }),
  task({
    id: "task.fork", full: true, title: "fork.title", icon: GitForkIcon, menu: [0, 6],
    visible: (task) => !!task.session_id && isIdle(task.status) && !task.parent_id && (!task.worktree || task.worktree.state === "active"),
  }),
  // Só um chat do painel: põe no quadro e nas listas.
  task({ id: "task.promote", full: true, title: "panel.promote", icon: SquareKanbanIcon, menu: [0, 4], visible: (task) => !!task.chat }),
  task({ id: "task.pin", full: true, title: "task.pin", icon: PinIcon, menu: [1, 0], visible: (task) => !task.pinned }),
  task({ id: "task.unpin", full: true, title: "task.unpin", icon: PinOffIcon, menu: [1, 0], visible: (task) => !!task.pinned }),
  task({ id: "task.export", title: "export.download", icon: DownloadIcon, menu: [1, 1] }),
  task({ id: "task.copyPrompt", full: true, title: "task.copyPrompt", icon: ClipboardCopyIcon, menu: [1, 2] }),
  task({ id: "task.copyId", title: "task.copyId", icon: HashIcon }),
  task({ id: "task.copyMarkdown", title: "export.copy", icon: ClipboardCopyIcon, menu: [1, 3] }),
  task({ id: "task.copyChat", title: "export.copyChat", icon: MessageSquareTextIcon, menu: [1, 4] }),
  task({ id: "task.copyLink", title: "export.copyLink", icon: LinkIcon, menu: [1, 5] }),
  task({ id: "task.openEditor", title: "editor.open", icon: CodeIcon, menu: [1, 6] }),
  task({
    id: "task.openTerminal", full: true, title: "terminal.open", icon: SquareTerminalIcon, menu: [1, 7],
    visible: (task) => !task.closed_at && canMessage(task),
  }),
  // A conversa parou (cota, login): segue noutra CLI, com o histórico da sessão como contexto (ADR 0049).
  task({
    id: "task.handoff", full: true, title: "session.handoff", icon: ArrowRightLeftIcon, menu: [1, 8],
    visible: (task) => handoffBlock(task) === null,
  }),
  // Reenviar abre uma tarefa nova; a encerrada pelo usuário só reabre.
  task({
    id: "task.retry", title: "task.retry", icon: RotateCcwIcon, menu: [2, 0],
    visible: (task) => bulkApplies("retry", task) && !task.closed_at,
  }),
  task({
    // No botão (ao lado da conversa) para já; no menu e pela paleta, o host pergunta antes.
    id: "task.cancel", title: "task.cancel", icon: SquareIcon, menu: [2, 1], destructive: true,
    confirm: () => "task.cancelConfirm",
    visible: (task) => bulkApplies("cancel", task),
  }),
  task({
    id: "task.merge", title: "review.merge", icon: GitMergeIcon, menu: [2, 2], confirm: () => "review.mergeTitle",
    visible: (task) => bulkApplies("merge", task) && !!task.worktree,
  }),
  // O pull request da tarefa isolada (ADR 0038): publicar é sempre pedido do usuário. Ao abrir, quem confirma é o diálogo
  // que mostra o texto.
  task({
    id: "task.pull.publish", full: true, title: "pull.open", icon: GitPullRequestArrowIcon, menu: [2, 5],
    confirm: (ctx) => taskOf(ctx)?.pull ? "pull.updateConfirm" : undefined,
    titleFor: (ctx) => taskOf(ctx)?.pull ? "pull.update" : ctx.surface === "button" ? "pull.open" : "pull.checkAndOpen",
    visible: (task) => canPublish(task),
  }),
  // Só no provedor que lê e troca o texto de um PR aberto (`Provider.pulls`).
  task({
    id: "task.pull.edit", full: true, title: "pull.edit", icon: PencilLineIcon, menu: [2, 5],
    visible: (task) => task.pull?.state === "open" && isSettled(task.status) && !!providerOf(task.pull.provider)?.pulls?.edit_text,
  }),
  task({
    id: "task.pull.fix", full: true, title: "pull.fix", icon: WrenchIcon, menu: [2, 6],
    visible: (task) => task.pull?.state === "open" && (task.pull.checks?.failed ?? 0) > 0 && canMessage(task),
  }),
  task({
    id: "task.pull.refresh", full: true, title: "pull.refresh", icon: RefreshCwIcon,
    visible: (task) => task.pull?.state === "open",
  }),
  task({
    id: "task.pull.view", full: true, title: "pull.view", icon: GitPullRequestIcon, menu: [1, 8],
    visible: (task) => !!task.pull,
  }),
  task({
    // Só a fila pode ser furada; o segundo plano é trabalho da CLI, e o daemon não pula as dependências de um item planejado.
    id: "task.startNow", title: "wait.startNow", icon: PlayIcon, menu: [2, 3],
    visible: (task) => task.status === "queued" && !(task.waiting === "dependency" && !task.after) && waitText(task, i18n.t) != null,
  }),
  task({
    // Encerrar e reabrir: o nome segue o estado. Em revisão, encerrar espera a revisão acabar.
    id: "task.toggleClosed", full: true, title: "taskClose.close", icon: CircleCheckIcon, menu: [2, 4],
    titleFor: (ctx) => { const task = taskOf(ctx); return task && closeTitle(task); },
    enabled: (ctx) => { const task = taskOf(ctx); return !!task && !(task.status === "review" && !task.closed_at); },
  }),
  task({
    // "Continuar em tarefa nova": o Delegar com o pedido, o resultado e os arquivos como contexto.
    id: "task.continue", full: true, title: "followUp.button", icon: ForwardIcon, menu: [3, 0],
    visible: (task) => isIdle(task.status) && !task.closed_at && !keepsWork(task),
  }),
  task({ id: "task.compare", full: true, title: "compare.open", icon: ColumnsIcon, menu: [3, 1], visible: (task) => !keepsWork(task) }),
  task({
    id: "task.comment", full: true, title: "sourceComment.open.other", icon: MessageSquareReplyIcon, menu: [3, 2],
    labelFor: (ctx) => { const source = taskOf(ctx)?.source; return source ? sourceCommentText(source.provider) : undefined; },
    visible: (task) => !!task.source,
  }),
  // A sessão que o reinício do daemon interrompeu continua de onde parou.
  task({ id: "task.resume", full: true, title: "resume.button", icon: RotateCwIcon, visible: (task) => !!task.interrupted && !!task.session_id }),
  task({ id: "task.retryDelivery", title: "task.retryDelivery", icon: RotateCcwIcon }),
  task({
    id: "task.delete", full: true, title: "task.delete", icon: Trash2Icon, menu: [4, 0], destructive: true,
    visible: (task) => bulkApplies("delete", task),
  }),
];
