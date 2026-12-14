import { categories, pages } from "virtual:av-docs";

export type DocTopic = string;
const byId = new Map(pages.map((page) => [page.id, page]));
export const groups = Object.keys(categories).map((group) => ({
  group, entries: pages.filter((page) => page.category === group),
}));

export function isDocTopic(value: unknown): value is DocTopic {
  return typeof value === "string" && byId.has(value);
}

export const panelDocs = Object.fromEntries(pages.flatMap((page) =>
  page.panels.map((panel) => [panel, page.id] as const),
));

const routes = pages.flatMap((page) => page.routes.map((route) => ({
  parts: route.split("/"), id: page.id,
}))).sort((a, b) => b.parts.filter((p) => !p.startsWith("$")).length - a.parts.filter((p) => !p.startsWith("$")).length);

export function docForRoute(path: string): DocTopic {
  const segments = (path.replace(/\/$/, "") || "/").split("/");
  return routes.find(({ parts }) => parts.length === segments.length &&
    parts.every((part, i) => part === segments[i] || (part.startsWith("$") && segments[i])))?.id
    ?? routes.find(({ parts }) => parts.join("/") === "/")!.id;
}

export function guidePath(topic: DocTopic) {
  return byId.get(topic)!.path;
}
