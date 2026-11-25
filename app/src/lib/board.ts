import { isTerminal, type AgentKind, type Project, type Task, type TaskEvent, type TaskFilter } from "@/api";
import { toolSummary } from "@/lib/format";
import { projectOf } from "@/lib/projects";

/** Colunas do quadro: o estado da tarefa, com as concluídas que aguardam merge à parte. */
export const COLUMNS = ["queued", "running", "review", "completed", "failed", "cancelled"] as const;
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
  period: Period;
  /** Só as tarefas principais: as subtarefas ficam resumidas no cartão da mãe. */
  roots?: boolean;
}

/** Concluída numa worktree que ainda não foi mesclada nem descartada. */
export const inReview = (task: Task) => task.status === "completed" && task.worktree?.state === "active";

export const columnOf = (task: Task): Column => (inReview(task) ? "review" : task.status);

export function columnQuery(column: Column): Pick<TaskFilter, "status" | "review"> {
  if (column === "review") return { status: "completed", review: true };
  if (column === "completed") return { status: "completed", review: false };
  return { status: column };
}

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
    roots: filter.roots || undefined,
  };
}

/** O mesmo critério do daemon, para o WebSocket saber em quais listas a tarefa cabe. */
export function matchesBoard(task: Task, filter: BoardFilter, projects: Project[], now = Date.now()): boolean {
  if (task.chat) return false;
  if (filter.roots && task.parent_id) return false;
  if (filter.agent && task.agent !== filter.agent) return false;
  if (filter.project) {
    const project = projectOf(task.cwd, projects);
    if (filter.project === "none" ? project : project?.id !== filter.project) return false;
  }
  const q = filter.q?.trim().toLowerCase();
  if (q && !`${task.prompt} ${task.role ?? ""}`.toLowerCase().includes(q)) return false;
  if (filter.label && !task.labels?.includes(filter.label)) return false;
  const since = periodStart(filter.period, now);
  if (since && isTerminal(task.status) && !inReview(task)) {
    return Date.parse(task.finished_at ?? "") >= Date.parse(since);
  }
  return true;
}

export type DropAction = "cancel" | "retry" | "merge";

const active = (column: Column) => column === "queued" || column === "running";

/**
 * O que soltar um cartão de `from` em `to` pede ao daemon. As colunas seguem o estado da
 * tarefa, então só alguns movimentos fazem sentido: cancelar o que está ativo, reenviar o
 * que parou e mesclar o que aguarda revisão.
 */
export function dropAction(from: Column, to: Column): DropAction | null {
  if (to === "cancelled" && active(from)) return "cancel";
  if (to === "queued" && !active(from)) return "retry";
  if (from === "review" && to === "completed") return "merge";
  return null;
}

/** Aviso mostrado na coluna enquanto ela aceita o cartão arrastado. */
export const DROP_HINT: Partial<Record<Column, DropAction>> = {
  queued: "retry",
  completed: "merge",
  cancelled: "cancel",
};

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
        return null;
    }
  }
  return null;
}

/** Como o quadro se divide em faixas. */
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

/** Para onde as teclas de navegação do quadro levam o foco. */
export type CursorMove = "up" | "down" | "left" | "right";

/**
 * O próximo cartão em foco numa grade de colunas (os ids de cada coluna, na ordem da tela).
 * Sem cartão em foco (ou se ele sumiu), começa no primeiro da primeira coluna com cartões.
 * Para os lados, pula colunas vazias e mantém a linha quando dá; nas bordas, fica onde está.
 */
export function moveCursor(grid: readonly (readonly string[])[], current: string | null, move: CursorMove): string | null {
  const col = current === null ? -1 : grid.findIndex((ids) => ids.includes(current));
  if (col < 0) return grid.find((ids) => ids.length > 0)?.[0] ?? null;
  const ids = grid[col]!;
  const row = ids.indexOf(current!);
  if (move === "up") return ids[Math.max(0, row - 1)]!;
  if (move === "down") return ids[Math.min(ids.length - 1, row + 1)]!;
  const step = move === "left" ? -1 : 1;
  for (let i = col + step; i >= 0 && i < grid.length; i += step) {
    const next = grid[i]!;
    if (next.length > 0) return next[Math.min(row, next.length - 1)]!;
  }
  return current;
}
