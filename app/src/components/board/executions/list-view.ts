import { useMemo } from "react";
import type { Task } from "@/api";
import { COLUMNS, type BoardFilter, type Column } from "@/lib/board";
import { useBoardColumn } from "@/lib/daemon";
import type { WorkIndex } from "@/lib/planned-work";

/** O que todas as formas de montar a lista repassam às linhas. */
export interface ListView {
  collapsed: readonly Column[];
  onToggleColumn: (column: Column) => void;
  /** Clicar numa etiqueta filtra a lista por ela. */
  onLabel: (label: string) => void;
  /** Abre o item planejado no painel de detalhe. */
  onItem: (id: string) => void;
  /** Presente só no modo de seleção. */
  selection?: Selection;
  /** A linha em foco pelo teclado. */
  cursor: string | null;
  onCursor: (id: string) => void;
  /** O planejamento; `null` esconde a coluna do item, e sem `ready` ainda não dá para dizer "avulsa". */
  work: { index: WorkIndex; ready: boolean } | null;
}

export interface Selection {
  active: boolean;
  selected: ReadonlySet<string>;
  start: () => void;
  stop: () => void;
  set: (ids: readonly string[], on: boolean) => void;
  /** Marca ou desmarca uma linha; com `range`, o intervalo desde a última marcada no grupo. */
  pick: (column: readonly string[], id: string, on: boolean, range: boolean) => void;
  /** Cada lista informa as tarefas que carregou; devolve a limpeza. */
  register: (source: string, tasks: Map<string, Task>) => () => void;
  tasks: () => Task[];
}

/** Uma consulta por estado, sempre na mesma ordem, e as tarefas carregadas por id. */
export function useColumnQueries(filter: BoardFilter, pageSize: number) {
  const queries = {
    queued: useBoardColumn(filter, "queued", pageSize),
    running: useBoardColumn(filter, "running", pageSize),
    waiting: useBoardColumn(filter, "waiting", pageSize),
    blocked: useBoardColumn(filter, "blocked", pageSize),
    review: useBoardColumn(filter, "review", pageSize),
    completed: useBoardColumn(filter, "completed", pageSize),
    failed: useBoardColumn(filter, "failed", pageSize),
    cancelled: useBoardColumn(filter, "cancelled", pageSize),
  } satisfies Record<Column, unknown>;

  const { lists, byId } = useMemo(() => {
    const byId = new Map<string, Task>();
    const lists = {} as Record<Column, string[]>;
    for (const column of COLUMNS) {
      const tasks = queries[column].data ?? [];
      for (const task of tasks) byId.set(task.id, task);
      lists[column] = tasks.map((task) => task.id);
    }
    return { lists, byId };
    // As consultas mudam de identidade a cada render; o que importa são os dados.
  }, COLUMNS.map((column) => queries[column].data));
  return { queries, lists, byId };
}

export type ColumnQuery = ReturnType<typeof useBoardColumn>;

/** A busca da URL ao sair para a tarefa: a visão e o item abertos são só do Quadro. */
export function taskSearch<T extends object>(search: T): T {
  return { ...search, view: undefined, item: undefined };
}

// Larguras das células, iguais no cabeçalho e nas linhas. O que some em largura menor segue nos detalhes.
export const CELL = {
  agent: "hidden w-36 shrink-0 @2xl:block",
  title: "min-w-0 flex-[3] basis-0",
  item: "hidden w-44 shrink-0 @5xl:block",
  project: "hidden w-32 shrink-0 @6xl:block",
  // Em largura menor, o que ela faz agora desce para baixo do título.
  now: "order-last min-w-0 flex-[2] basis-full @xl:order-none @xl:basis-0",
  time: "hidden w-24 shrink-0 @3xl:block",
  cost: "hidden w-20 shrink-0 @4xl:block",
  actions: "flex w-32 shrink-0 justify-end gap-1",
} as const;
