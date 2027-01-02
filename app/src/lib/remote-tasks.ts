// As tarefas de outra máquina (ADR 0126), só as regras: em que pé está cada uma, o que dá para pedir agora e por que não.
// A máquina confere tudo de novo; aqui é para a tela não oferecer o que ela recusaria.
import { isIdle, isSettled, type AgentKind, type QueuedMessage, type TaskEvent, type RemoteAction, type RemotePermission, type RemoteTask, type Task } from "@/api";
import { questionsForUser } from "./asked-question";

export type RemoteActionType = RemoteAction["type"];

/** As permissões de um projeto, na ordem em que aparecem. */
export const REMOTE_PERMISSIONS: readonly RemotePermission[] = ["talk", "review", "worktree", "publish", "code"];

/** O passo de workflow que pediu a tarefa (`step` é o passo ou o item do laço). Um daemon que não diz isso a mostra como uma tarefa qualquer. */
export const remoteStep = (remote: RemoteTask) => (remote as RemoteTask & { workflow?: { run: string; step: string } }).workflow;

/** A permissão que cada ação pede; as que faltam vêm com a liberação do projeto (`RemoteAction::needs`). */
const NEEDS: Partial<Record<RemoteActionType, RemotePermission>> = {
  message: "talk", answer: "talk", permission: "talk", merge: "worktree", discard: "worktree", publish: "publish",
};
/** As que esperam a máquina voltar (`RemoteAction::waits`). As outras dependem do que se vê agora. */
const WAITS: ReadonlySet<RemoteActionType> = new Set(["message", "answer", "cancel", "delete"]);

export type RemoteState =
  | "waiting" | "sent" | "rejected" | "unsure" | "cancelled"
  /** Aceita e sem fim conhecido, com a ligação caída: o estado mostrado é o último que se soube. */
  | "lost"
  /** Aceita e sem fim conhecido, de uma máquina que foi removida. */
  | "detached"
  /** Aceita e sem fim conhecido, num projeto que a máquina deixou de liberar. */
  | "withheld"
  /** Vale o estado da cópia. */
  | "task";

export function remoteState(remote: RemoteTask): RemoteState {
  if (remote.delivery !== "accepted") return remote.detached && remote.delivery === "waiting" ? "detached" : remote.delivery;
  if (!remote.task) return "sent";
  if (isSettled(remote.task.status)) return "task";
  return remote.detached ? "detached" : remote.withheld ? "withheld" : remote.online ? "task" : "lost";
}

/** O agent está trabalhando agora, até onde se sabe. Sem a ligação, não se sabe. */
export const remoteRunning = (remote: RemoteTask) => remoteState(remote) === "task" && !isIdle(remote.task!.status);

const STAND_IN = { waiting: "queued", sent: "queued", accepted: "queued", rejected: "failed", unsure: "blocked", cancelled: "cancelled" } as const;
const standIns = new WeakMap<RemoteTask, Task>();

/** A CLI da tarefa; `undefined` enquanto só a máquina sabe qual é a padrão dela. */
export const remoteAgent = (remote: RemoteTask): AgentKind | undefined => remote.task?.agent ?? remote.spec.agent;

/**
 * A tarefa para quem lê `Task` (lista, filtros, conversa). Antes de a máquina aceitar não há cópia: vale o pedido, com o estado da
 * entrega no lugar do da tarefa e `agent` vazio se ninguém o escolheu.
 */
export function taskOf(remote: RemoteTask): Task {
  if (remote.task) return remote.task;
  let task = standIns.get(remote);
  if (!task) {
    const { spec } = remote;
    task = {
      id: remote.id, status: STAND_IN[remote.delivery], created_at: remote.created_at, started_at: null, finished_at: null, exit_code: null,
      session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 0, worktree: null, parent_id: null, root_id: null, title: spec.title,
      agent: remoteAgent(remote) ?? ("" as AgentKind), prompt: spec.prompt, cwd: "", role: null, model: spec.model ?? null, effort: spec.effort ?? null,
      autonomy: spec.autonomy, isolated: spec.isolated, source: null, preset_id: null, instructions: null, delegates_to: null,
    };
    standIns.set(remote, task);
  }
  return task;
}

/** Não há o que apagar do outro lado, ou não há como chegar lá: só a cópia daqui sai. */
export const onlyCopy = (remote: RemoteTask) => remote.detached || ["waiting", "rejected", "cancelled", "unsure"].includes(remote.delivery);

/** Apagar já foi pedido, e falta a máquina confirmar. */
export const deletionPending = (remote: RemoteTask) => remote.pending.some((p) => p.action.type === "delete" && !p.error);

/** Por que a ação não está disponível agora (chave do i18n, com `machine`); `null`: pode. */
export function remoteBlock(remote: RemoteTask, type: RemoteActionType): string | null {
  // A worktree aberta iria junto, e isso pede a permissão dela. A cópia daqui sempre pode sair, com `force`.
  if (type === "delete") {
    return !onlyCopy(remote) && remote.task?.worktree?.state === "active" && !remote.permissions.includes("worktree") ? "remote.block.delete" : null;
  }
  if (remote.delivery === "rejected" || remote.delivery === "cancelled") return `remote.block.${remote.delivery}`;
  if (remote.detached) return "remote.block.detached";
  // Um pedido que ainda não foi aceito só dá para cancelar.
  if (remote.delivery !== "accepted" || !remote.task) {
    return type === "cancel" && (remote.delivery === "waiting" || remote.delivery === "sent" || remote.delivery === "accepted") ? null : "remote.block.notAccepted";
  }
  if (remote.withheld) return "remote.block.withheld";
  const needs = NEEDS[type];
  if (needs && !remote.permissions.includes(needs)) return `remote.block.${needs}`;
  return WAITS.has(type) || remote.online ? null : "remote.block.offline";
}

/** Há o que cancelar: ainda não acabou, nem aqui nem lá. Sem a liberação do projeto, o botão fica à vista com o motivo. */
export const canCancelRemote = (remote: RemoteTask) =>
  [null, "remote.block.withheld"].includes(remoteBlock(remote, "cancel")) && (!remote.task || !isSettled(remote.task.status)) && !remote.pending.some((p) => p.action.type === "cancel" && !p.error);

/**
 * As mensagens que a máquina aceitou e que esperam a vez na fila dela. A mesma mensagem passa do pedido para a fila e da fila para a
 * conversa em avisos separados, sem um id em comum: a que já se vê num dos outros dois lugares não entra aqui.
 */
export function queuedThere(remote: RemoteTask, events: readonly TaskEvent[]): QueuedMessage[] {
  const queue = remote.task?.queue ?? [];
  if (!queue.length) return queue;
  const read = events.flatMap((event) => (event.type === "user_message" ? [event] : []));
  const sent = remote.pending.flatMap(({ action, error }) => (action.type === "message" && !error ? [action.text] : []));
  /** Cada uma vale por uma só: duas mensagens iguais são duas. */
  const take = <T,>(list: T[], test: (item: T) => boolean) => {
    const at = list.findIndex(test);
    if (at >= 0) list.splice(at, 1);
    return at >= 0;
  };
  return queue.filter((item) =>
    !take(read, (event) => event.text === item.text && Date.parse(event.ts) >= Date.parse(item.created_at)) && !take(sent, (text) => text === item.text));
}

/** As perguntas que ainda faltam responder. A resposta que já saiu daqui e espera a máquina não é pedida de novo. */
export function questionsThere(remote: RemoteTask) {
  const answered = new Set(remote.pending.flatMap(({ action, error }) => (action.type === "answer" && !error ? [action.number] : [])));
  return questionsForUser(taskOf(remote)).filter((question) => question.number == null || !answered.has(question.number));
}

/** A máquina ainda não disse que parou: a tarefa pode estar rodando lá. */
export const mayStillRun = (remote: RemoteTask) =>
  remote.delivery !== "rejected" && remote.delivery !== "cancelled" && !(remote.task && isSettled(remote.task.status));

/** O que se sabe de uma máquina vale até aqui: a última confirmação ou, sem nenhuma, o pedido. */
export const lastKnown = (remote: RemoteTask) => remote.confirmed_at ?? remote.created_at;

/**
 * A resposta de um pedido pode chegar depois de o WebSocket já ter trazido um estado mais novo: aceitá-la levaria a tarefa de volta
 * ao passado, e o fim dela seria avisado de novo.
 */
export function olderThan(answer: RemoteTask, known: RemoteTask): boolean {
  if (answer.last_seq !== known.last_seq) return answer.last_seq < known.last_seq;
  return Date.parse(answer.confirmed_at ?? "") < Date.parse(known.confirmed_at ?? "");
}
