export const FILTERS = ["active", "all", "failed"] as const;
export type Filter = (typeof FILTERS)[number];

export interface RootSearch {
  filter?: Filter;
}

export function validateRootSearch(search: Record<string, unknown>): RootSearch {
  const filter = FILTERS.find((f) => f === search.filter);
  return filter && filter !== "all" ? { filter } : {};
}
