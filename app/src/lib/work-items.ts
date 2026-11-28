// Regras da janela Work Items, do board ao lado do quadro e do prompt montado a partir de um item,
// mais a preferência `av.workItems`. Os textos traduzidos chegam prontos em `labels`; nada aqui fala
// com o daemon.
import { useSyncExternalStore } from "react";
import { isTerminal, type Task, type TaskStatus, type WorkItem, type WorkItemRef } from "@/api";
import { PROVIDER_ID } from "./work-item-sources";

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

// O board do Azure não informa a ordem das colunas pela CLI: a ordem segue o fluxo comum dos
// processos (novo, em andamento, revisão, feito), e as colunas que nada reconhece ficam no meio.
const STAGES: readonly RegExp[] = [
  /new|to ?do|proposed|backlog|novo|a fazer|pendente|design/i,
  /active|doing|progress|committed|develop|andamento|fazendo|ativo|approved/i,
  /review|resolved|test|qa|homolog|valida|revis|ready|pronto/i,
  /done|closed|complete|conclu|fechad|finaliz|removed/i,
];

const stageOf = (name: string) => {
  const stage = STAGES.findIndex((pattern) => pattern.test(name));
  return stage === -1 ? 1.5 : stage;
};

/** Colunas na ordem do fluxo; empates mantêm a ordem em que apareceram. */
export function orderColumns(groups: readonly WorkItemGroup[]): WorkItemGroup[] {
  return groups
    .map((group, index) => ({ group, index, stage: group.name ? stageOf(group.name) : 4 }))
    .sort((a, b) => a.stage - b.stage || a.index - b.index)
    .map(({ group }) => group);
}

/** Identifica o item nos atributos `data-work-item` e `data-source` dos cartões. */
export const sourceKey = (provider: string, id: string) => `${provider}:${id}`;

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

/**
 * Troca nas instruções o bloco de um item (`previous`, como foi inserido) pelo de outro, no mesmo
 * lugar; `next` nulo só tira o bloco. Se o bloco anterior foi editado e não aparece inteiro, o novo
 * vai no fim e o que sobrou do anterior fica (o Delegar avisa por `otherSourceLinks`).
 */
export function replaceWorkItemBlock(prompt: string, previous: string | null, next: string | null): string {
  const at = previous ? prompt.lastIndexOf(previous) : -1;
  const before = (at === -1 ? prompt : prompt.slice(0, at)).trimEnd();
  const after = at === -1 ? "" : prompt.slice(at + previous!.length).trimStart();
  return [before, next, after].filter((part): part is string => !!part).join("\n\n");
}

// A linha de origem que `workItemPrompt` põe no fim do bloco, nos dois idiomas do app.
const SOURCE_LINE = /^(?:Origem|Source): (https?:\/\/\S+)\s*$/gm;

/** Links de origem nas instruções que não são do item vinculado, sem repetir, na ordem do texto. */
export function otherSourceLinks(prompt: string, linkedUrl: string | null): string[] {
  const found = [...prompt.matchAll(SOURCE_LINE)].map((match) => match[1]!);
  return [...new Set(found)].filter((url) => url !== linkedUrl);
}

/** `#183022` a partir do link de um work item ou issue; o próprio link se não reconhecer. */
export const itemLabelFromUrl = (url: string) => {
  const id = /\/(?:_workitems\/edit|issues)\/(\d+)/.exec(url)?.[1];
  return id ? `#${id}` : url;
};

/** O item inserido no rascunho do Delegar: o vínculo e o bloco de texto, como foi inserido. */
export interface DraftWorkItem {
  projectId: string | null;
  source: WorkItemRef;
  block: string;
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
  /** Fonte escolhida quando o projeto tem mais de uma (id de texto: embutida ou de plugin). */
  provider: string | null;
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
    provider: typeof value.provider === "string" && PROVIDER_ID.test(value.provider) ? value.provider : null,
    mine: typeof value.mine === "boolean" ? value.mine : DEFAULT_WORK_ITEMS_VIEW.mine,
    sprint: typeof value.sprint === "boolean" ? value.sprint : DEFAULT_WORK_ITEMS_VIEW.sprint,
  };
}

// A janela e o board leem a mesma preferência; o cache acompanha o texto guardado, então um
// `localStorage` limpo (ou mudado em outra aba) volta a valer.
let cachedRaw: string | null | undefined;
let cachedView: WorkItemsView = DEFAULT_WORK_ITEMS_VIEW;
const viewListeners = new Set<() => void>();

function readStored(): string | null {
  try {
    return localStorage.getItem(WORK_ITEMS_KEY);
  } catch {
    return null;
  }
}

function snapshot(): WorkItemsView {
  const raw = readStored();
  if (raw !== cachedRaw) {
    cachedRaw = raw;
    try {
      cachedView = readWorkItemsView(raw ? JSON.parse(raw) : null);
    } catch {
      cachedView = DEFAULT_WORK_ITEMS_VIEW;
    }
  }
  return cachedView;
}

export function updateWorkItemsView(patch: Partial<WorkItemsView>) {
  const next = { ...snapshot(), ...patch };
  const raw = JSON.stringify(next);
  try {
    localStorage.setItem(WORK_ITEMS_KEY, raw);
  } catch {
    // Armazenamento indisponível: vale só nesta sessão.
  }
  cachedRaw = readStored() === raw ? raw : cachedRaw;
  cachedView = next;
  viewListeners.forEach((listener) => listener());
}

function subscribeView(listener: () => void) {
  viewListeners.add(listener);
  window.addEventListener("storage", listener);
  return () => {
    viewListeners.delete(listener);
    window.removeEventListener("storage", listener);
  };
}

/** Os filtros da janela Work Items, que o board ao lado do quadro também segue. */
export function useWorkItemsView() {
  const view = useSyncExternalStore(subscribeView, snapshot, snapshot);
  return [view, updateWorkItemsView] as const;
}

/** Item escolhido em outra tela (o board ao lado do quadro) para abrir na janela Work Items. */
export interface WorkItemSelection {
  projectId: string;
  provider: string;
  id: string;
}

const SELECT_EVENT = "av:work-item-select";
let pendingSelection: WorkItemSelection | null = null;

/** Abre o item na janela Work Items, esteja ela montada ou não (a janela fechada lê ao montar). */
export function selectWorkItem(selection: WorkItemSelection) {
  updateWorkItemsView({ projectId: selection.projectId, provider: selection.provider });
  pendingSelection = selection;
  window.dispatchEvent(new CustomEvent<WorkItemSelection>(SELECT_EVENT, { detail: selection }));
}

/**
 * A escolha feita antes de a janela montar, sem consumi-la: serve ao valor inicial do estado, e o render
 * pode ser descartado e refeito (uma retomada do `lazy` interrompida por outra atualização). Quem consome
 * é o `onWorkItemSelected`, já num efeito.
 */
export function peekPendingWorkItem(): WorkItemSelection | null {
  return pendingSelection;
}

/** Segue as escolhas; a que ficou pendente antes de inscrever é entregue na hora, uma vez só. */
export function onWorkItemSelected(listener: (selection: WorkItemSelection) => void) {
  const handle = (event: Event) => {
    pendingSelection = null;
    listener((event as CustomEvent<WorkItemSelection>).detail);
  };
  window.addEventListener(SELECT_EVENT, handle);
  const pending = pendingSelection;
  pendingSelection = null;
  if (pending) listener(pending);
  return () => window.removeEventListener(SELECT_EVENT, handle);
}
