// Regras puras da janela Work Items e do prompt montado a partir de um item. Os textos traduzidos
// chegam prontos em `labels`; nada aqui fala com o daemon.
import { isTerminal, type Task, type TaskStatus, type WorkItem } from "@/api";

/** Um grupo da lista: a coluna do board (Azure Boards) ou, sem ela, o estado do item. */
export interface WorkItemGroup {
  /** Vazio quando o item não tem coluna nem estado. */
  name: string;
  items: WorkItem[];
}

/** Agrupa pela coluna do board (ou pelo estado), na ordem em que cada grupo aparece na lista. */
export function groupWorkItems(items: readonly WorkItem[]): WorkItemGroup[] {
  const groups = new Map<string, WorkItem[]>();
  for (const item of items) {
    const name = item.column ?? item.state ?? "";
    const group = groups.get(name);
    if (group) group.push(item);
    else groups.set(name, [item]);
  }
  return [...groups].map(([name, grouped]) => ({ name, items: grouped }));
}

/** O que as tarefas de um item dizem, para o selo da lista. */
export interface SourceTasksSummary {
  count: number;
  /** Na fila ou rodando agora. */
  active: number;
  /** Estado que o selo mostra: rodando se alguma está ativa, senão o da mais recente. */
  status: TaskStatus;
  /** Da mais recente à mais antiga. */
  tasks: Task[];
}

/** Tarefas por id do item de origem. `tasks` vem do daemon já filtrado pelo provedor e pelo projeto. */
export function summarizeSourceTasks(tasks: readonly Task[]): Map<string, SourceTasksSummary> {
  const byItem = new Map<string, Task[]>();
  for (const task of tasks) {
    const id = task.source?.id;
    if (!id) continue;
    const list = byItem.get(id);
    if (list) list.push(task);
    else byItem.set(id, [task]);
  }
  const out = new Map<string, SourceTasksSummary>();
  for (const [id, list] of byItem) {
    const sorted = [...list].sort((a, b) => b.created_at.localeCompare(a.created_at));
    const active = sorted.filter((t) => !isTerminal(t.status));
    out.set(id, {
      count: sorted.length,
      active: active.length,
      status: active.some((t) => t.status === "running") ? "running" : (active[0] ?? sorted[0]!).status,
      tasks: sorted,
    });
  }
  return out;
}

export interface WorkItemPromptLabels {
  /** "Origem": rótulo do link no fim. */
  source: string;
  parent: string;
  children: string;
  comments: string;
  /** Data do comentário já formatada no idioma ativo. */
  date: (iso: string) => string;
}

const relativeLine = (r: { id: string; title: string; kind: string | null; state: string | null }) =>
  `${r.kind ? `${r.kind} ${r.id}` : `#${r.id}`}: ${r.title}${r.state ? ` (${r.state})` : ""}`;

/**
 * Instruções iniciais a partir do item: título, descrição, pai, filhos, os últimos comentários e o
 * link de origem. Só entra o que o item tem.
 */
export function workItemPrompt(item: WorkItem, labels: WorkItemPromptLabels) {
  const parts: string[] = [item.title];
  if (item.body?.trim()) parts.push(item.body.trim());
  if (item.parent) parts.push(`## ${labels.parent}\n\n${relativeLine(item.parent)}`);
  if (item.children.length > 0) {
    parts.push(`## ${labels.children}\n\n${item.children.map((c) => `- ${relativeLine(c)}`).join("\n")}`);
  }
  if (item.comments.length > 0) {
    const comments = item.comments.map((c) => {
      const who = [c.author, c.created_at && labels.date(c.created_at)].filter(Boolean).join(", ");
      return `${who ? `**${who}:** ` : ""}${c.body}`;
    });
    parts.push(`## ${labels.comments}\n\n${comments.join("\n\n")}`);
  }
  parts.push(`${labels.source}: ${item.url}`);
  return parts.join("\n\n");
}

/** Payload de `runCommand("delegate")` que abre o Delegar com o item já escolhido. */
export interface DelegateWorkItem {
  kind: "work-item";
  projectId: string;
  item: WorkItem;
}

export const isDelegateWorkItem = (value: unknown): value is DelegateWorkItem =>
  typeof value === "object" && value !== null
  && (value as DelegateWorkItem).kind === "work-item"
  && typeof (value as DelegateWorkItem).projectId === "string"
  && typeof (value as DelegateWorkItem).item === "object";

/** Filtros da janela, guardados em `av.workItems` (preferência de UI). */
export interface WorkItemsView {
  /** Projeto escolhido; `null` segue o da tela aberta. */
  projectId: string | null;
  /** Fonte escolhida quando o projeto tem GitHub e Azure DevOps. */
  provider: "github" | "azure_devops" | null;
  /** Só os atribuídos a quem está logado na CLI. */
  mine: boolean;
  /** Só a sprint atual do time (Azure DevOps com time configurado). */
  sprint: boolean;
}

export const WORK_ITEMS_KEY = "av.workItems";
export const DEFAULT_WORK_ITEMS_VIEW: WorkItemsView = { projectId: null, provider: null, mine: true, sprint: true };

/** Confere o que veio do armazenamento; campos estranhos voltam ao padrão. */
export function readWorkItemsView(raw: unknown): WorkItemsView {
  if (!raw || typeof raw !== "object") return DEFAULT_WORK_ITEMS_VIEW;
  const value = raw as Record<string, unknown>;
  return {
    projectId: typeof value.projectId === "string" ? value.projectId : null,
    provider: value.provider === "github" || value.provider === "azure_devops" ? value.provider : null,
    mine: typeof value.mine === "boolean" ? value.mine : DEFAULT_WORK_ITEMS_VIEW.mine,
    sprint: typeof value.sprint === "boolean" ? value.sprint : DEFAULT_WORK_ITEMS_VIEW.sprint,
  };
}
