import type { ServiceInput } from "@/api";

/** O rascunho de serviço que um agent propôs pelo `service_propose` (ADR 0032), como o daemon o devolveu. */
export interface ServiceProposal {
  service: ServiceInput;
  /** O nome é o de um serviço já cadastrado: a proposta muda esse serviço. */
  existing: boolean;
  /** O agent já cadastrou (`service_add`); senão, é um rascunho que espera o usuário salvar. */
  created: boolean;
  /** O projeto que recebe o serviço, quando não é o da conversa (ADR 0082). */
  project: { id: string; name: string } | null;
  /** Os nomes das variáveis do cadastro que o rascunho não muda. O daemon não manda os valores ao agent: o diálogo os lê do serviço. */
  envKept: string[];
  notes: string | null;
}

const TOOLS = ["service_propose", "service_add"];

/**
 * A chamada é o `service_propose` ou o `service_add` do MCP do daemon: `mcp__agent_vision__…` no Claude Code, `agent_vision.…` no Codex e no
 * Antigravity (`agent_vision/…` nas conversas gravadas pela sessão viva do Codex até a 0.24) e `av_call`, com o nome nos
 * argumentos, no Oh My Pi. Nas sessões do terminal o servidor foi ligado pelo `av mcp` com o nome `agent-vision`
 * (`cli_link.rs`).
 */
export function isServiceProposal(tool: string, input?: unknown): boolean {
  if (tool === "av_call") return !!input && typeof input === "object" && TOOLS.includes((input as Record<string, unknown>).name as string);
  return ["agent_vision", "agent-vision"].some((server) => TOOLS.some((name) =>
    tool === `mcp__${server}__${name}` || tool === `${server}.${name}` || tool === `${server}/${name}`));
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
  const { service, existing, created, env_kept, project, notes } = value as Record<string, unknown>;
  if (!service || typeof service !== "object") return null;
  const input = service as ServiceInput;
  if (typeof input.name !== "string" || typeof input.command !== "string" || typeof input.cwd !== "string") return null;
  const other = project as { id?: unknown; name?: unknown } | null | undefined;
  // Sem o projeto certo, o cartão salvaria no da conversa.
  if (other && (typeof other.id !== "string" || typeof other.name !== "string")) return null;
  return {
    service: { ...input, env: input.env && typeof input.env === "object" ? input.env : {} },
    existing: existing === true,
    created: created === true,
    project: other ? { id: other.id as string, name: other.name as string } : null,
    envKept: Array.isArray(env_kept) ? env_kept.filter((name) => typeof name === "string") : [],
    notes: typeof notes === "string" && notes ? notes : null,
  };
}
