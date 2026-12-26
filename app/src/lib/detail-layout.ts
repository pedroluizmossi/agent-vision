export const SECTIONS = ["environment", "github", "usage", "changes", "servers", "tree", "subagents", "background", "tools", "mcp", "notes"] as const;
export type DetailSection = typeof SECTIONS[number];
export type DetailLayout = {
  order: DetailSection[];
  hidden: DetailSection[];
  expanded: Partial<Record<DetailSection, boolean>>;
};

export const DETAIL_PRESETS = {
  essential: ["environment", "github", "usage"],
  development: ["environment", "github", "usage", "changes", "servers", "subagents", "background", "notes"],
  monitoring: ["environment", "github", "usage", "servers", "tree", "subagents", "background", "tools", "mcp"],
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
  // Subagentes da CLI entram ao lado da árvore de delegação em layouts salvos antes deles existirem, e ocultos com ela.
  if (order.includes("tree") && !order.includes("subagents")) {
    order.splice(order.indexOf("tree") + 1, 0, "subagents");
    if (hidden.includes("tree") && !hidden.includes("subagents")) hidden.push("subagents");
  }
  // Os PRs e as issues entram embaixo do ambiente, onde fica o PR da worktree.
  if (order.includes("environment") && !order.includes("github")) {
    order.splice(order.indexOf("environment") + 1, 0, "github");
    if (hidden.includes("environment")) hidden.push("github");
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
export const subtaskWidth = (n: number) => Math.round(Math.max(320, Math.min(1000, n)));
