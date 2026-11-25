import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { Task, TaskCounts } from "@/api";
import { COLUMNS, type BoardFilter, type Column } from "@/lib/board";
import { useBoardColumn } from "@/lib/daemon";
import { STATUS_BG } from "@/components/StatusBadge";

export const COLUMN_BG: Record<Column, string> = { ...STATUS_BG, review: "bg-primary" };

export function columnTotal(counts: TaskCounts | undefined, column: Column): number | undefined {
  if (!counts) return undefined;
  if (column === "review") return counts.review;
  if (column === "completed") return counts.completed - counts.review;
  return counts[column];
}

export function useColumnLabel() {
  const { t } = useTranslation();
  return (column: Column) => (column === "review" ? t("board.column.review") : t(`task.status.${column}`));
}

/** O que todas as formas de montar as colunas repassam aos cartões. */
export interface ColumnsView {
  collapsed: Column[];
  onToggleColumn: (column: Column) => void;
  /** Clicar numa etiqueta de um cartão filtra o quadro por ela. */
  onLabel: (label: string) => void;
  /** Presente só no modo de seleção. */
  selection?: Selection;
  /** O cartão em foco pelo teclado. */
  cursor: string | null;
  onCursor: (id: string) => void;
}

export interface Selection {
  active: boolean;
  selected: ReadonlySet<string>;
  start: () => void;
  stop: () => void;
  set: (ids: readonly string[], on: boolean) => void;
  /** Marca ou desmarca um cartão; com `range`, o intervalo desde o último marcado na coluna. */
  pick: (column: readonly string[], id: string, on: boolean, range: boolean) => void;
  /** Cada grupo de colunas informa as tarefas que carregou; devolve a limpeza. */
  register: (source: string, tasks: Map<string, Task>) => () => void;
  tasks: () => Task[];
}

/** Uma consulta por coluna, sempre na mesma ordem, e as tarefas carregadas por id. */
export function useColumnQueries(filter: BoardFilter, pageSize: number) {
  const queries = {
    queued: useBoardColumn(filter, "queued", pageSize),
    running: useBoardColumn(filter, "running", pageSize),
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
