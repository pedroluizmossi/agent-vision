// A conversa do projeto: uma tarefa comum na raiz do projeto, com o preset coordenador (ADR 0018), que o app
// reconhece pela chave de `meta` gravada no envio. As subtarefas que ela delega aparecem agrupadas pelo que
// esperam de quem olha.
import { isIdle, isSettled, type Autonomy, type Preset, type Task } from "@/api";

/** Chave e valor de `meta` que marcam a conversa do projeto (o reenvio copia; as subtarefas não herdam). */
export const CONVERSATION_META = { "av.conversation": "project" } as const;

export const isProjectConversation = (task: Pick<Task, "meta" | "parent_id">): boolean =>
  !task.parent_id && Object.entries(CONVERSATION_META).every(([key, value]) => task.meta?.[key] === value);

/** O usuário deu a conversa por encerrada e o turno já acabou. */
export const conversationClosed = (task: Pick<Task, "closed_at" | "status">): boolean =>
  task.closed_at != null && isSettled(task.status);

/** As conversas abertas, da mais recente para a mais antiga; a primeira é a que a tela mostra. */
export function openConversations(tasks: readonly Task[]): Task[] {
  return tasks
    .filter((task) => isProjectConversation(task) && !conversationClosed(task))
    .sort((a, b) => b.created_at.localeCompare(a.created_at) || b.id.localeCompare(a.id));
}

/** Autonomia de quem coordena: a do preset, mas total só por escolha de quem envia (como no modo Coordenado). */
export const coordinatorAutonomy = (preset: Pick<Preset, "autonomy"> | undefined, fallback: Autonomy): Autonomy => {
  const autonomy = preset?.autonomy ?? fallback;
  return autonomy === "full" ? "edit" : autonomy;
};

export const SUBTASK_GROUPS = ["yours", "review", "running", "idle", "closed"] as const;
export type SubtaskGroup = (typeof SUBTASK_GROUPS)[number];

/** Por que a subtarefa espera o usuário: pergunta aberta, aprovação de ferramenta, entrega retida ou falha. */
export type YourTurnReason = "question" | "permission" | "held" | "failed";

export interface SubtaskEntry {
  task: Task;
  /** Só no grupo `yours`. */
  reason?: YourTurnReason;
}

/** Encerrada: cancelada, dada por encerrada pelo usuário, ou com a worktree já mesclada ou descartada. */
function closed(task: Task): boolean {
  if (task.status === "cancelled") return true;
  if (!isSettled(task.status)) return false;
  return task.closed_at != null || (task.worktree != null && task.worktree.state !== "active");
}

function yourTurn(task: Task): YourTurnReason | null {
  if (task.status === "running" && task.waiting === "permission") return "permission";
  if (task.status === "blocked") return "held";
  // Gravada no fim do turno que perguntou e limpa no começo do próximo (ADR 0026).
  if (task.asking) return "question";
  // Como no filtro "Sua vez" da lateral: a falha espera alguém decidir entre reenviar, continuar ou encerrar.
  if (task.status === "failed") return "failed";
  return null;
}

/** O grupo de uma subtarefa. Encerrada vence a pergunta que ficou sem resposta. */
export function subtaskGroup(task: Task): { group: SubtaskGroup; reason?: YourTurnReason } {
  if (closed(task)) return { group: "closed" };
  const reason = yourTurn(task);
  if (reason) return { group: "yours", reason };
  if (task.status === "review") return { group: "review" };
  // `waiting`: o turno acabou, mas as subtarefas dela ainda trabalham.
  if (!isIdle(task.status) || task.status === "waiting") return { group: "running" };
  return { group: "idle" };
}

/**
 * As tarefas abaixo de `rootId` (filhas e netas, sem a própria raiz) por grupo, na ordem de `SUBTASK_GROUPS`,
 * cada grupo na ordem em que as tarefas foram criadas. Grupos vazios ficam de fora.
 */
export function groupSubtasks(tasks: readonly Task[], rootId: string): { group: SubtaskGroup; entries: SubtaskEntry[] }[] {
  const byGroup = new Map<SubtaskGroup, SubtaskEntry[]>();
  const sorted = tasks
    .filter((task) => task.id !== rootId && (task.root_id === rootId || task.parent_id === rootId))
    .sort((a, b) => a.created_at.localeCompare(b.created_at) || a.id.localeCompare(b.id));
  for (const task of sorted) {
    const { group, reason } = subtaskGroup(task);
    const list = byGroup.get(group) ?? [];
    list.push(reason ? { task, reason } : { task });
    byGroup.set(group, list);
  }
  return SUBTASK_GROUPS.flatMap((group) => {
    const entries = byGroup.get(group);
    return entries ? [{ group, entries }] : [];
  });
}
