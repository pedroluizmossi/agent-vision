import { toolSummary } from "./format";
import { daemonTool } from "./mcp-apps";

/** O nome que a CLI dá a uma ferramenta de um servidor MCP: `mcp__fonte__acao`, `fonte.acao` ou `fonte/acao`. */
const FOREIGN = /^(?:mcp__(.+?)__|([\w-]+)[./])([\w-]+)$/;

const words = (text: string) => text.replace(/[_-]+/g, " ").trim();
const capital = (text: string) => text.charAt(0).toLocaleUpperCase() + text.slice(1);

/**
 * O nome de uma ferramenta para ler: `mcp__agent_vision__excalidraw__add_elements` vira "Excalidraw: add elements". As da própria
 * CLI (`Bash`, `Read`) já se leem, e ficam como são.
 */
export function toolLabel(name: string, input?: unknown): string {
  const own = daemonTool(name, input);
  const daemon = own !== name;
  const at = own.indexOf("__");
  if (daemon) return at > 0 ? `${capital(words(own.slice(0, at)))}: ${words(own.slice(at + 2))}` : `agent-vision: ${words(own)}`;
  const foreign = FOREIGN.exec(name);
  return foreign ? `${capital(words(foreign[1] ?? foreign[2]!))}: ${words(foreign[3]!)}` : name;
}

/** O que a chamada faz, em texto. Vazio quando só haveria o JSON da entrada para mostrar. */
export function toolDetail(input: unknown): string {
  const text = toolSummary(input);
  return /^[[{"]/.test(text) && text === JSON.stringify(input) ? "" : text;
}
