import { isSettled, type AgentKind, type Project, type Task, type TaskEvent, type TaskFilter } from "@/api";
import { toolSummary } from "@/lib/format";
import { isListed, WITH_CHATS } from "@/lib/chats";
import { citedNames } from "@/lib/message";
import { type Origin, originOf } from "@/lib/origin";
import { projectOf } from "@/lib/projects";

/** Grupos da visão Execuções, um por estado da tarefa, na ordem da tela. */
export const COLUMNS = ["running", "review", "waiting", "blocked", "queued", "failed", "cancelled", "completed"] as const;
export type Column = (typeof COLUMNS)[number];

/** Até quando olhar para trás nas tarefas paradas. */
export const PERIODS = ["day", "week", "all"] as const;
export type Period = (typeof PERIODS)[number];

/** O recorte do quadro. Faz parte da chave das consultas, então só tem valores estáveis. */
export interface BoardFilter {
  /** Id do projeto, ou `"none"` para as tarefas fora de todos os projetos. */
  project?: string;
  agent?: AgentKind;
  q?: string;
  /** Só tarefas com esta etiqueta. */
  label?: string;
  /** Quem pediu a tarefa. */
  origin?: Origin;
  period: Period;
  /** Só as tarefas principais: as subtarefas ficam resumidas na linha da mãe. */
  roots?: boolean;
  /** Também os chats do usuário e o que eles delegaram (Configurações → Quadro e contagens). */
  chats?: boolean;
}

/** Concluída numa worktree que ainda não foi mesclada nem descartada. */
export const inReview = (task: Task) => task.status === "review";

export const columnOf = (task: Task): Column => task.status;

export const columnQuery = (column: Column): Pick<TaskFilter, "status"> => ({ status: column });

export function periodStart(period: Period, now = Date.now()): string | undefined {
  if (period === "all") return undefined;
  const start = new Date(now);
  if (period === "day") start.setHours(0, 0, 0, 0);
  else start.setDate(start.getDate() - 7);
  return start.toISOString();
}

export function toTaskFilter(filter: BoardFilter, now = Date.now()): TaskFilter {
  return {
    project: filter.project,
    agent: filter.agent,
    q: filter.q?.trim() || undefined,
    since: periodStart(filter.period, now),
    label: filter.label || undefined,
    origin: filter.origin,
    roots: filter.roots || undefined,
    ...(filter.chats ? WITH_CHATS : {}),
  };
}

/** O mesmo critério do daemon, para o WebSocket saber em quais listas a tarefa cabe. */
export function matchesBoard(task: Task, filter: BoardFilter, projects: Project[], now = Date.now()): boolean {
  if (task.chat && !(filter.chats && isListed(task))) return false;
  if (filter.roots && task.parent_id) return false;
  if (filter.agent && task.agent !== filter.agent) return false;
  if (filter.project) {
    const project = projectOf(task.origin_dir ?? task.cwd, projects);
    if (filter.project === "none" ? project : project?.id !== filter.project) return false;
  }
  const q = filter.q?.trim().toLowerCase();
  if (q && !`${task.prompt} ${citedNames(task.parts)} ${task.role ?? ""} ${task.title ?? ""}`.toLowerCase().includes(q)) return false;
  if (filter.origin && originOf(task.origin) !== filter.origin) return false;
  if (filter.label && !task.labels?.includes(filter.label)) return false;
  const since = periodStart(filter.period, now);
  if (since && isSettled(task.status) && task.status !== "review") {
    return [task.finished_at, task.worktree?.merged_at].some((at) => Date.parse(at ?? "") >= Date.parse(since));
  }
  return true;
}

export type Activity = { kind: "tool" | "message" | "thinking"; text: string };

const firstLine = (text: string) => text.split("\n").find((line) => line.trim())?.trim() ?? "";

/**
 * O que a tarefa está fazendo agora, pelo evento mais recente que diz algo: a ferramenta em
 * uso, o começo da última mensagem ou o raciocínio. `null` antes de o agent responder ao turno.
 */
export function currentActivity(events: TaskEvent[] | undefined): Activity | null {
  for (const event of [...(events ?? [])].reverse()) {
    switch (event.type) {
      case "tool_call":
        return { kind: "tool", text: [event.name, firstLine(toolSummary(event.input))].filter(Boolean).join(" · ") };
      case "message":
        if (firstLine(event.text)) return { kind: "message", text: firstLine(event.text) };
        break;
      case "thinking":
        return { kind: "thinking", text: firstLine(event.text) };
      case "user_message":
      case "delivery":
      case "watched":
      case "panel_refused":
        return null;
    }
  }
  return null;
}

/** Como a lista se divide em faixas. */
export const GROUPINGS = ["none", "project", "label"] as const;
export type Grouping = (typeof GROUPINGS)[number];

/** Uma faixa do agrupamento por etiqueta; `label` nulo junta as tarefas sem etiqueta. */
export interface LabelLane {
  label: string | null;
  lists: Record<Column, string[]>;
}

const emptyLists = () => Object.fromEntries(COLUMNS.map((column) => [column, []])) as unknown as Record<Column, string[]>;

/**
 * Reparte as colunas já carregadas em faixas por etiqueta, na ordem alfabética, com as sem
 * etiqueta no fim. Uma tarefa com várias etiquetas aparece em cada faixa; a ordem dentro de
 * cada coluna é a que veio do daemon.
 */
export function groupByLabel(columns: Record<Column, readonly Task[]>): LabelLane[] {
  const lanes = new Map<string | null, Record<Column, string[]>>();
  for (const column of COLUMNS) {
    for (const task of columns[column]) {
      const labels = task.labels?.length ? [...new Set(task.labels)] : [null];
      for (const label of labels) {
        let lists = lanes.get(label);
        if (!lists) lanes.set(label, (lists = emptyLists()));
        lists[column].push(task.id);
      }
    }
  }
  return [...lanes.entries()]
    .map(([label, lists]) => ({ label, lists }))
    .sort((a, b) => (a.label === null ? 1 : b.label === null ? -1 : a.label.localeCompare(b.label)));
}

/**
 * Raízes que têm subtarefas entre as tarefas carregadas no quadro: as subtarefas também viram
 * cartões e trazem `root_id`, então dá para saber quem delegou sem buscar nenhuma árvore.
 */
export function rootsWithSubtasks(tasks: Iterable<Task>): Set<string> {
  const roots = new Set<string>();
  for (const task of tasks) if (task.root_id && task.root_id !== task.id) roots.add(task.root_id);
  return roots;
}

/** Para onde as teclas de navegação levam o foco da lista. */
export type CursorMove = "up" | "down" | "left" | "right";

export interface CursorPosition {
  group: number;
  row: number;
}

/**
 * A próxima linha em foco, dados os tamanhos dos grupos na ordem da tela. Para cima e para baixo a lista é
 * uma só; para os lados, vai à primeira linha do grupo vizinho que tenha linhas. Sem foco, começa na
 * primeira linha; nas bordas, fica onde está.
 */
export function moveCursor(sizes: readonly number[], at: CursorPosition | null, move: CursorMove): CursorPosition | null {
  const neighbor = (from: number, step: number) => {
    for (let g = from + step; g >= 0 && g < sizes.length; g += step) if (sizes[g]! > 0) return g;
    return null;
  };
  if (!at) {
    const first = neighbor(-1, 1);
    return first === null ? null : { group: first, row: 0 };
  }
  if (move === "down" && at.row + 1 < sizes[at.group]!) return { ...at, row: at.row + 1 };
  if (move === "up" && at.row > 0) return { ...at, row: at.row - 1 };
  const group = neighbor(at.group, move === "down" || move === "right" ? 1 : -1);
  if (group === null) return at;
  return { group, row: move === "up" ? sizes[group]! - 1 : 0 };
}
