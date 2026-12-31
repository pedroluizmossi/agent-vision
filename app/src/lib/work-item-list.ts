// Como a janela Work Items apresenta a lista: título curto, bloqueio, grupos e filtros. Só apresentação: o item
// não muda, e nada aqui fala com o daemon.
import { isSettled, type WorkItem } from "@/api";
import { dueInstant } from "@/lib/format";
import { groupWorkItems, orderColumns, type SourceTasksSummary, type WorkItemsGrouping } from "./work-items";

export interface ShortTitle {
  title: string;
  /** O que saiu do começo do título, sem o que se repete na lista. */
  context: string[];
}

const BRACKET = /^\s*\[([^\]]+)\]\s*[-–:]?\s*/;
const CODE = /^\s*([A-Z][A-Z0-9]+-\d+)\s*[-–:]\s*/;
const parts = (text: string) => text.split("|").map((part) => part.trim()).filter(Boolean);

function split(title: string): ShortTitle {
  let rest = title;
  const context: string[] = [];
  for (;;) {
    const bracket = BRACKET.exec(rest);
    const match = bracket ?? CODE.exec(rest);
    if (!match) break;
    context.push(...(bracket ? parts(match[1]!) : [match[1]!]));
    rest = rest.slice(match[0].length);
  }
  return rest.trim() ? { title: rest.trim(), context } : { title, context: [] };
}

/**
 * O prefixo que a lista inteira repete (`ABC` em `[ABC] ...`): em pelo menos 3 itens e na maioria deles.
 * Vale só o primeiro, que é o do produto ou time.
 */
export function commonPrefix(titles: readonly string[]): string | null {
  const counts = new Map<string, number>();
  for (const title of titles) {
    const first = parts(BRACKET.exec(title)?.[1] ?? "")[0];
    if (first) counts.set(first, (counts.get(first) ?? 0) + 1);
  }
  const top = [...counts].sort((a, b) => b[1] - a[1])[0];
  return top && top[1] >= 3 && top[1] > titles.length / 2 ? top[0] : null;
}

/** O título sem os `[colchetes]` e códigos (`ABC-12 -`) do começo, que viram contexto. */
export function shortTitle(title: string, common: string | null): ShortTitle {
  const short = split(title);
  return { ...short, context: short.context.filter((part) => part !== common) };
}

export const parseTags = (text: string) => text.split(",").map((tag) => tag.trim().toLowerCase()).filter(Boolean);

/** A tag conta como bloqueio: é uma das escolhidas ou começa com ela (`bloqueado` pega `bloqueado-externo`). */
export function isBlockedTag(label: string, blocked: readonly string[]) {
  const tag = label.toLowerCase();
  return blocked.some((b) => tag === b || (tag.startsWith(b) && !/[\p{L}\p{N}]/u.test(tag[b.length]!)));
}

/** Markdown como texto corrido, para um resumo de poucas linhas: sem marcas, e o link vira o texto dele. */
export function plainText(markdown: string): string {
  return markdown
    .slice(0, 2000)
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/^\s*(?:#{1,6}|>|[-*+]|\d+\.)\s+/gm, "")
    .replace(/\*\*|__|`/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

/** O prazo vale até o fim do dia dele; `soon` são os próximos três dias. */
export function dueState(due: string, now: number): "late" | "soon" | "later" {
  const end = new Date(dueInstant(due));
  end.setHours(23, 59, 59, 999);
  const left = end.getTime() - now;
  return left < 0 ? "late" : left < 3 * 86_400_000 ? "soon" : "later";
}

/** Em que pé está a execução do item, pelas tarefas que saíram dele. */
export const RUN_STATES = ["user", "running", "none", "failed", "done"] as const;
export type RunState = (typeof RUN_STATES)[number];

export function runState(summary: SourceTasksSummary | undefined): RunState {
  if (!summary?.count) return "none";
  const active = summary.tasks.filter((task) => !isSettled(task.status));
  if (active.some((task) => task.status === "blocked")) return "user";
  if (active.length > 0) return "running";
  const status = summary.tasks[0]!.status;
  if (status === "review") return "user";
  return status === "completed" ? "done" : "failed";
}

export const GROUPINGS: readonly WorkItemsGrouping[] = ["column", "kind", "run"];

/** `off` junta o que está fora das colunas do board (tasks, casos de teste, épicos de outro board). */
export interface ListGroup {
  id: string;
  type: "named" | "off" | "run";
  /** Coluna ou tipo; vazio quando o item não tem. Nos outros, o texto vem da tradução. */
  name: string;
  items: WorkItem[];
}

export function groupList(
  items: readonly WorkItem[],
  grouping: WorkItemsGrouping,
  columns: readonly string[] | undefined,
  summaries: ReadonlyMap<string, SourceTasksSummary>,
): ListGroup[] {
  if (grouping === "run") {
    return RUN_STATES
      .map((state) => ({ id: `run:${state}`, type: "run" as const, name: state, items: items.filter((item) => runState(summaries.get(item.id)) === state) }))
      .filter((group) => group.items.length > 0);
  }
  if (grouping === "kind") {
    const kinds = [...new Set(items.map((item) => item.kind ?? ""))];
    return kinds.map((kind) => ({ id: `kind:${kind}`, type: "named" as const, name: kind, items: items.filter((item) => (item.kind ?? "") === kind) }));
  }
  const onBoard = (item: WorkItem) => !columns?.length || (item.column !== null && columns.includes(item.column));
  const groups: ListGroup[] = orderColumns(groupWorkItems(items.filter(onBoard)), columns)
    .filter((group) => group.items.length > 0)
    .map((group) => ({ id: `column:${group.name}`, type: "named", name: group.name, items: group.items }));
  const off = items.filter((item) => !onBoard(item));
  if (off.length > 0) groups.push({ id: "off", type: "off", name: "", items: off });
  return groups;
}

/** Vazio não filtra; dentro de um filtro basta um valor, e os dois filtros valem juntos. */
export interface ListFilters {
  kinds: string[];
  labels: string[];
  /** Só o que mudou desde que a pessoa viu. */
  fresh?: boolean;
}
export const NO_FILTERS: ListFilters = { kinds: [], labels: [] };

export function filterList(items: readonly WorkItem[], { kinds, labels, fresh }: ListFilters, isFresh: (id: string) => boolean = () => false): WorkItem[] {
  return items.filter((item) =>
    (kinds.length === 0 || (item.kind !== null && kinds.includes(item.kind)))
    && (labels.length === 0 || item.labels.some((label) => labels.includes(label)))
    && (!fresh || isFresh(item.id)));
}
