import type { ServiceInput } from "@/api";

/** O rascunho de serviço que um agent propôs pelo `service_propose` (ADR 0032), como o daemon o devolveu. */
export interface ServiceProposal {
  service: ServiceInput;
  /** O nome é o de um serviço já cadastrado: a proposta muda esse serviço. */
  existing: boolean;
  notes: string | null;
}

const TOOL = "service_propose";

/**
 * A chamada é o `service_propose` do MCP do daemon: `mcp__agent_vision__…` no Claude Code, `agent_vision.…` no Codex.
 * Nas sessões do terminal o servidor foi ligado pelo `av mcp` com o nome `agent-vision` (`cli_link.rs`).
 */
export function isServiceProposal(tool: string): boolean {
  return ["agent_vision", "agent-vision"].some((server) => tool === `mcp__${server}__${TOOL}` || tool === `${server}.${TOOL}`);
}

/**
 * O rascunho no resultado da ferramenta. Quem valida é o daemon (as regras do cadastro); aqui só se confere o
 * formato, e o que não for o JSON dele fica `null`. O diálogo de serviço confere de novo ao salvar.
 */
export function proposalOf(output: string | undefined): ServiceProposal | null {
  if (!output) return null;
  let value: unknown;
  try {
    value = JSON.parse(output);
  } catch {
    return null;
  }
  if (!value || typeof value !== "object") return null;
  const { service, existing, notes } = value as Record<string, unknown>;
  if (!service || typeof service !== "object") return null;
  const input = service as ServiceInput;
  if (typeof input.name !== "string" || typeof input.command !== "string" || typeof input.cwd !== "string") return null;
  return {
    service: { ...input, env: input.env && typeof input.env === "object" ? input.env : {} },
    existing: existing === true,
    notes: typeof notes === "string" && notes ? notes : null,
  };
}
