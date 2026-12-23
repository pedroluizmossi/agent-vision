export const SECTIONS = ["environment", "usage", "changes", "servers", "tree", "background", "tools", "mcp", "notes"] as const;
export type DetailSection = typeof SECTIONS[number];
export type DetailLayout = {
  order: DetailSection[];
  hidden: DetailSection[];
  expanded: Partial<Record<DetailSection, boolean>>;
};

export const DETAIL_PRESETS = {
  essential: ["environment", "usage"],
  development: ["environment", "usage", "changes", "servers", "background", "notes"],
  monitoring: ["environment", "usage", "servers", "tree", "background", "tools", "mcp"],
  complete: SECTIONS,
} satisfies Record<string, readonly DetailSection[]>;

export function detailPreset(visible: readonly DetailSection[]): DetailLayout {
  return { order: [...SECTIONS], hidden: SECTIONS.filter(id => !visible.includes(id)), expanded: {} };
}

export function readDetailLayout(raw: unknown): DetailLayout {
  const value = (raw ?? {}) as Partial<DetailLayout>;
  const ids = (items: unknown) => Array.isArray(items)
    ? [...new Set(items.filter((id): id is DetailSection => SECTIONS.includes(id)))] : [];
  const order = ids(value.order);
  const hidden = ids(value.hidden);
  // Os servidores MCP ficavam dentro de Ferramentas: um layout de antes os mantém ali perto, e ocultos com elas.
  if (order.includes("tools") && !order.includes("mcp")) {
    order.splice(order.indexOf("tools") + 1, 0, "mcp");
    if (hidden.includes("tools") && !hidden.includes("mcp")) hidden.push("mcp");
  }
  const expanded: DetailLayout["expanded"] = {};
  for (const id of SECTIONS) {
    const open = value.expanded?.[id];
    if (typeof open === "boolean") expanded[id] = open;
    if (!order.includes(id)) order.push(id);
  }
  return { order, expanded, hidden };
}

export const detailWidth = (n: number) => Math.round(Math.max(280, Math.min(640, n)));
