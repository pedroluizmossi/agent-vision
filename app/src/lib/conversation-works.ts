// O que a conversa chamou e ainda está em andamento: as tarefas que ela delegou e as execuções de workflow que pediu.
// Regras puras; a tela só consulta e desenha o que sai daqui.
import { isSettled, type Task, type WorkflowRunItem } from "@/api";
import { isAssistantConversation } from "@/lib/assistant";
import {
  attentionTaskKey,
  attentionTaskStamp,
  isAttentionDismissed,
  waitsPermission,
  type DismissedAttention,
} from "@/lib/home-tasks";
import { runStatus, WORKFLOW_RUN_META } from "@/lib/workflows";

/** Uma falha fica visível por este tempo depois de terminar. */
export const FAILURE_WINDOW_MS = 24 * 60 * 60 * 1000;

/** Chave e carimbo da falha de uma execução de workflow no `av.attention.dismissed`. */
export const attentionRunKey = (id: string) => `workflow:${id}`;
export const attentionRunStamp = (run: Pick<WorkflowRunItem, "status" | "finished_at">) => `${run.status}|${run.finished_at ?? ""}`;

export type WorkGroup = "waiting" | "failed" | "running";

export interface ConversationWorkBase {
  id: string;
  group: WorkGroup;
  /** Chave e carimbo no `av.attention.dismissed`. */
  key: string;
  stamp: string;
}

export interface ConversationTaskWork extends ConversationWorkBase {
  kind: "task";
  task: Task;
}

export interface ConversationRunWork extends ConversationWorkBase {
  kind: "run";
  run: WorkflowRunItem;
}

export type ConversationWork = ConversationTaskWork | ConversationRunWork;

export interface ConversationWorksInput {
  task: Task;
  /** A árvore a que a conversa pertence (ela e o que delegou, em qualquer nível). */
  tree?: ReadonlyArray<Task>;
  /** As execuções pedidas por esta conversa. */
  runs?: ReadonlyArray<WorkflowRunItem>;
  /** As execuções aprovadas pelos planos da conversa (`planLeads`): o cartão do plano já as mostra. */
  leads?: readonly string[];
  dismissed?: DismissedAttention;
  now: number;
}

const GROUP_ORDER: Record<WorkGroup, number> = { waiting: 0, failed: 1, running: 2 };

/** Terminou há menos de 24 horas. */
const withinWindow = (finished: string | null | undefined, fallback: string, now: number) => {
  const at = Date.parse(finished ?? fallback);
  return Number.isFinite(at) && now - at < FAILURE_WINDOW_MS;
};

const activity = (at: string | null | undefined, fallback?: string | null) => {
  const value = Date.parse(at ?? fallback ?? "");
  return Number.isFinite(value) ? value : 0;
};

/** Os itens visíveis na caixa, na ordem: espera você, falhou, em andamento; dentro do grupo, o mais novo primeiro. */
export function conversationWorks({ task, tree = [], runs = [], leads = [], dismissed = {}, now }: ConversationWorksInput): ConversationWork[] {
  const byId = new Map(tree.map((other) => [other.id, other]));
  const leadSet = new Set(leads);
  // Se um dos planos é a própria conversa (orquestração direta), tudo o que ela delegou já está no cartão.
  const underLead = (other: Task) => {
    for (let id: string | null = other.id; id; id = byId.get(id)?.parent_id ?? null) {
      if (leadSet.has(id)) return true;
    }
    return false;
  };
  const below = (other: Task) => {
    for (let id: string | null = other.parent_id; id; id = byId.get(id)?.parent_id ?? null) {
      if (id === task.id) return true;
    }
    return false;
  };
  const retried = new Set(tree.flatMap((other) => (other.retry_of ? [other.retry_of] : [])));
  const resumed = new Set(runs.flatMap((run) => (run.resumed_from ? [run.resumed_from] : [])));
  const works: ConversationWork[] = [];

  for (const other of tree) {
    if (other.id === task.id) continue;
    if (other.meta?.[WORKFLOW_RUN_META]) continue;
    const direct = other.parent_id === task.id;
    const deeperWaiting = !direct && below(other) && waitsPermission(other);
    if (!direct && !deeperWaiting) continue;
    if (underLead(other)) continue;
    const key = attentionTaskKey(other.id);
    const stamp = attentionTaskStamp(other);
    if (waitsPermission(other) || other.status === "blocked") {
      works.push({ kind: "task", group: "waiting", id: other.id, task: other, key, stamp });
    } else if (other.status === "failed") {
      if (!withinWindow(other.finished_at, other.created_at, now)) continue;
      if (isAttentionDismissed(dismissed, key, stamp)) continue;
      if (retried.has(other.id)) continue;
      works.push({ kind: "task", group: "failed", id: other.id, task: other, key, stamp });
    } else if (!isSettled(other.status)) {
      works.push({ kind: "task", group: "running", id: other.id, task: other, key, stamp });
    }
  }

  if (isAssistantConversation(task)) {
    for (const run of runs) {
      if (run.origin_id !== task.id) continue;
      const key = attentionRunKey(run.id);
      const stamp = attentionRunStamp(run);
      const status = runStatus(run);
      if (status === "waiting_human") {
        works.push({ kind: "run", group: "waiting", id: run.id, run, key, stamp });
      } else if (status === "failed") {
        if (!withinWindow(run.finished_at, run.started_at, now)) continue;
        if (isAttentionDismissed(dismissed, key, stamp)) continue;
        if (resumed.has(run.id)) continue;
        works.push({ kind: "run", group: "failed", id: run.id, run, key, stamp });
      } else if (status === "running") {
        works.push({ kind: "run", group: "running", id: run.id, run, key, stamp });
      }
    }
  }

  const timeOf = (work: ConversationWork) => work.kind === "task"
    ? activity(work.task.finished_at, work.task.started_at ?? work.task.created_at)
    : activity(work.run.started_at);
  return works.sort((a, b) => GROUP_ORDER[a.group] - GROUP_ORDER[b.group] || timeOf(b) - timeOf(a));
}
