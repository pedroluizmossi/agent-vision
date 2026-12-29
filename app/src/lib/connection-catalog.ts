// Servidores MCP para começar uma conexão: o diálogo preenche o formulário e o usuário completa a credencial. Os de um
// serviço que tem plugin vêm do manifesto dele (`contributes.connections`); aqui ficam os que não têm. Só sugestão; o
// daemon valida tudo ao salvar.
import type { ConnectionInput, PluginInfo } from "@/api";

export interface CatalogEntry {
  id: string;
  /** Nome do produto, igual nos dois idiomas. */
  label: string;
  input: ConnectionInput;
}

const base = { description: "", everywhere: false, terminal: true, enabled: true } as const;

const KNOWN: readonly CatalogEntry[] = [
  {
    id: "context7",
    label: "Context7",
    input: {
      ...base,
      name: "context7",
      transport: { kind: "http", url: "https://mcp.context7.com/mcp" },
      credential: { source: { from: "env", var: "CONTEXT7_API_KEY" }, target: { to: "header", name: "CONTEXT7_API_KEY" } },
    },
  },
  {
    id: "sentry",
    label: "Sentry",
    input: {
      ...base,
      name: "sentry",
      transport: { kind: "stdio", command: ["npx", "-y", "@sentry/mcp-server"] },
      credential: { source: { from: "env", var: "SENTRY_ACCESS_TOKEN" }, target: { to: "env", var: "SENTRY_ACCESS_TOKEN" } },
    },
  },
  {
    id: "playwright",
    label: "Playwright",
    input: { ...base, name: "playwright", transport: { kind: "stdio", command: ["npx", "-y", "@playwright/mcp@latest"] } },
  },
];

/** As sugestões dos plugins ligados e as conhecidas, pelo nome. */
export function connectionCatalog(plugins: readonly PluginInfo[] | undefined): CatalogEntry[] {
  const suggested = (plugins ?? []).filter((p) => p.enabled && p.status === "enabled").flatMap((plugin) =>
    (plugin.manifest?.contributes.connections ?? []).map(({ label, ...input }): CatalogEntry => ({ id: `${plugin.id}:${input.name}`, label, input: { ...base, ...input } })));
  return [...suggested, ...KNOWN].sort((a, b) => a.label.localeCompare(b.label));
}
