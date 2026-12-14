import daemon from "../../../../docs/diagramas/fontes/arquitetura-do-daemon.json";
import app from "../../../../docs/diagramas/fontes/arquitetura-do-app.json";
import map from "../../../../docs/diagramas/arquitetura/mapa.json";
import links from "../../../../docs/diagramas/arquitetura/conexoes.json";
import message from "../../../../docs/diagramas/arquitetura/mensagem.json";
import task from "../../../../docs/diagramas/arquitetura/tarefa.json";
import delegation from "../../../../docs/diagramas/arquitetura/delegacao.json";

export type Language = "pt" | "en";
type Text = Record<Language, string>;
type Examples = { request?: object; response?: object };
export type Vertex = Text & { label: string; layer: string; icon: string; view?: string; source: string; doc?: string };
export type Link = Text & Examples & { id: string; from: string; to: string; label: string; doc?: string; source?: string };
export type Step = Text & Examples & { edge: string; title: string; title_en: string; source?: string; contract?: string };
export const scenarios: Record<"message" | "task" | "delegation", Text & { steps: Step[] }> = { message, task, delegation };
export const flows = Object.values(scenarios);
export const views: Record<string, Text & { rows: string[][] }> = map.views;

// Referências e extremidades vêm dos diagramas do archify. Uma substituição explícita
// no mapa acompanha um arquivo movido desde a revisão congelada no HTML.
const originalNodes = [...app.components, ...daemon.components];
const originalEdges = [...app.connections, ...daemon.connections];
export const vertices: Record<string, Vertex> = Object.fromEntries(Object.entries(map.nodes).map(([id, item]) => {
  const source = originalNodes.find((node) => node.id === id)?.sources[0].path;
  return [id, { source: source ?? "", ...item }];
}));

export const connections: Link[] = Object.entries(links).map(([id, item]) => {
  const edge = originalEdges.find((edge) => edge.id === id);
  return { id, from: edge?.from ?? "", to: edge?.to ?? "", ...item };
});

export function graph(view: string) {
  const positions = new Map<string, { x: number; y: number }>();
  views[view].rows.forEach((row, y) => row.forEach((id, x) => {
    if (id !== ".") positions.set(id, { x: x * 238, y: y * 146 });
  }));
  const edges = connections.filter(({ from, to }) => positions.has(from) && positions.has(to));
  return { positions, edges };
}
