import type { AgentKind, TaskStatus } from "@/api";
import { type Origin, readOrigin } from "@/lib/origin";
import { storeGroup, type StoreGroup } from "@/lib/package-id";
import { TABLE_AGENTS, TABLE_PERIODS, TABLE_STATUSES, type TableFilters, type TablePeriod } from "@/lib/task-table";

export const FILTERS = ["active", "yours", "all", "failed"] as const;
export type Filter = (typeof FILTERS)[number];

export interface RootSearch {
  filter?: Filter;
}

export function validateRootSearch(search: Record<string, unknown>): RootSearch {
  const filter = FILTERS.find((f) => f === search.filter);
  return filter && filter !== "all" ? { filter } : {};
}

/** Recorte da tela `#/tasks` na URL; listas viram texto separado por vírgula (`?status=failed,running`). */
export interface TaskTableSearch {
  status?: string;
  agent?: string;
  model?: string;
  project?: string;
  label?: string;
  bot?: string;
  origin?: Origin;
  period?: Exclude<TablePeriod, "all">;
  q?: string;
}

function list<T extends string>(value: unknown, allowed: readonly T[]): T[] {
  const parts = Array.isArray(value) ? value : typeof value === "string" ? value.split(",") : [];
  return allowed.filter((a) => parts.some((p) => typeof p === "string" && p.trim() === a));
}

/** O texto de um parâmetro. O router lê `?q=404` e `?label=true`, escritos à mão, como número e booleano. */
export const searchText = (value: unknown): string =>
  typeof value === "string" ? value : typeof value === "number" || typeof value === "boolean" ? String(value) : "";

const text = (value: unknown) => (searchText(value).trim() ? searchText(value) : undefined);
/** Um id nunca é só um número. */
const idText = (value: unknown) => (typeof value === "string" ? text(value) : undefined);

export function tableFiltersFromSearch(search: Record<string, unknown>): TableFilters {
  const period = TABLE_PERIODS.find((p) => p === search.period) ?? "all";
  return {
    status: list<TaskStatus>(search.status, TABLE_STATUSES),
    agent: list<AgentKind>(search.agent, TABLE_AGENTS),
    model: text(search.model),
    project: idText(search.project),
    label: text(search.label),
    bot: idText(search.bot),
    origin: readOrigin(search.origin),
    period,
    text: searchText(search.q),
  };
}

/** Só os filtros em uso, para a URL ficar curta. */
export function tableSearchFromFilters(f: TableFilters): TaskTableSearch {
  const out: TaskTableSearch = {};
  if (f.status.length) out.status = f.status.join(",");
  if (f.agent.length) out.agent = f.agent.join(",");
  if (f.model) out.model = f.model;
  if (f.project) out.project = f.project;
  if (f.label) out.label = f.label;
  if (f.bot) out.bot = f.bot;
  if (f.origin) out.origin = f.origin;
  if (f.period !== "all") out.period = f.period;
  if (f.text) out.q = f.text;
  return out;
}

export const validateTaskTableSearch = (search: Record<string, unknown>): TaskTableSearch =>
  tableSearchFromFilters(tableFiltersFromSearch(search));

export type StoreType = StoreGroup | "all";
/** O que está aberto em `#/store`: a aba, o tipo e, por cima, uma coleção ou um pacote. Descobrir e tudo são o padrão, e não entram na URL. */
export interface StoreSearch {
  tab?: "discover" | "collections" | "installed";
  type?: StoreType;
  collection?: string;
  item?: string;
}

export function validateStoreSearch({ tab, type, collection, item }: Record<string, unknown>): StoreSearch {
  const kind = storeGroup(type);
  return {
    ...((tab === "installed" || tab === "collections") && { tab }),
    ...(kind && { type: kind }),
    ...(typeof collection === "string" && collection && { collection }),
    ...(typeof item === "string" && item && { item }),
  };
}
