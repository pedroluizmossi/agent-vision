// Servidores MCP conhecidos para começar uma conexão: o diálogo preenche o formulário e o usuário completa a
// credencial. Só sugestão; o daemon valida tudo ao salvar.
import type { ConnectionInput } from "@/api";

export interface CatalogEntry {
  id: string;
  /** Nome do produto, igual nos dois idiomas. */
  label: string;
  input: ConnectionInput;
}

const base = { description: "", everywhere: false, terminal: true, enabled: true } as const;

export const CONNECTION_CATALOG: readonly CatalogEntry[] = [
  {
    id: "github",
    label: "GitHub",
    input: {
      ...base,
      name: "github",
      transport: { kind: "http", url: "https://api.githubcopilot.com/mcp" },
      credential: { source: { from: "command", command: ["gh", "auth", "token"] }, target: { to: "bearer" } },
    },
  },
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
    id: "azure-devops",
    label: "Azure DevOps",
    input: {
      ...base,
      name: "azure-devops",
      transport: { kind: "stdio", command: ["npx", "-y", "@azure-devops/mcp", "MINHA-ORGANIZACAO"] },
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
