import { isAgentKind, type AgentKind } from "@/api";
import { COLUMNS, GROUPINGS, PERIODS, type Column, type Grouping, type Period } from "@/lib/board";
import { type Origin, readOrigin } from "@/lib/origin";

/** Filtros e faixas da visão Execuções, guardados no navegador (`av.board`). */
export interface ExecutionPrefs {
  agent?: AgentKind;
  /** Quem pediu a tarefa. */
  origin?: Origin;
  period: Period;
  groupBy: Grouping;
  /** Estados recolhidos. */
  collapsed: Column[];
  /** Faixas recolhidas: id do projeto, `none`, ou `label:<etiqueta>` e `nolabel` por etiqueta. */
  closedLanes: string[];
}

/** O que vem do localStorage pode ter sido editado à mão; campo desconhecido é descartado. */
export function readPrefs(raw: unknown): ExecutionPrefs {
  const value = (typeof raw === "object" && raw !== null ? raw : {}) as Record<string, unknown>;
  const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
  return {
    ...(isAgentKind(value.agent) ? { agent: value.agent } : {}),
    ...(readOrigin(value.origin) && { origin: readOrigin(value.origin) }),
    period: PERIODS.find((p) => p === value.period) ?? "week",
    groupBy: GROUPINGS.find((g) => g === value.groupBy) ?? "none",
    collapsed: COLUMNS.filter((c) => list(value.collapsed).includes(c)),
    closedLanes: list(value.closedLanes).filter((v): v is string => typeof v === "string"),
  };
}
