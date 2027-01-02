import { type QueryClient, queryOptions } from "@tanstack/react-query";
import type { UIMessage } from "@tanstack/ai";
import { api, type TaskCommand } from "@/api";
import { splitAppText } from "./app-text";
import { readReference } from "./context-data";
import { splitScreen } from "./screen-line";

/** O resultado de um comando como foi ao agent (`crates/daemon/src/terminal/report.rs`). */
export interface CommandResult {
  command: string;
  cwd: string;
  status: "running" | "terminal_closed" | "not_run" | "succeeded" | "failed" | "finished_unknown_exit_code";
  exit_code: number | null;
  output: string;
  truncated: boolean;
}

const OPEN = "<command-results>\n";
const CLOSE = "\n</command-results>";

/** O bloco no fim de `text`: onde ele começa, com a linha em branco antes dele, e o que traz. */
function lastBlock(text: string): { at: number; results: CommandResult[] } | null {
  const body = text.trimEnd();
  const at = body.lastIndexOf(OPEN);
  if (!body.endsWith(CLOSE) || at < 0 || (at > 0 && !body.slice(0, at).endsWith("\n\n"))) return null;
  const block = body.slice(at + OPEN.length, -CLOSE.length);
  try {
    // A primeira linha é a introdução que o agent lê.
    const results = JSON.parse(block.slice(block.indexOf("\n") + 1)) as CommandResult[];
    if (Array.isArray(results) && results.length > 0 && results.every((r) => typeof r?.command === "string" && typeof r.output === "string")) {
      return { at: Math.max(at - 2, 0), results };
    }
  } catch {
    // Não é o bloco do daemon.
  }
  return null;
}

/**
 * Separa o que o usuário escreveu do que o daemon juntou no fim. Um pedido reenviado depois de uma falha leva o bloco dele e o
 * dos comandos executados desde então. Um bloco que não dá para ler fica no texto.
 */
export function splitCommandResults(message: string): { text: string; results: CommandResult[] } {
  let text = message;
  const results: CommandResult[] = [];
  for (let block = lastBlock(text); block; block = lastBlock(text)) {
    text = text.slice(0, block.at);
    results.unshift(...block.results);
  }
  return { text, results };
}

/** O pedido numa linha de lista, num resumo ou numa prévia: o que o usuário escreveu ou, sem texto, os comandos e as referências. */
export function requestSummary(message: string): string {
  const { text: whole, results } = splitCommandResults(message);
  const { text, references } = splitAppText(splitScreen(whole).text);
  return text.trim() ? text : [...results.map((r) => r.command.trim()), ...references.map((r) => readReference(r).label || "Git")].join(", ");
}

/** Espera a próxima mensagem do usuário? O que vai sozinho e o que não vai aparecem só embaixo do comando. */
export const isDue = (command: TaskCommand) =>
  !command.sent && !command.held && !command.auto && (!command.told || command.state !== "running");

/** O nome do bloco de um comando: a mensagem dele e o texto. Dois blocos iguais na mesma resposta mostram o mesmo resultado. */
export function blockName(message: string, code: string): string {
  let hash = 5381;
  for (let i = 0; i < code.length; i++) hash = ((hash * 33) ^ code.charCodeAt(i)) >>> 0;
  return `${message}:${code.length}:${hash.toString(36)}`;
}

/** O resultado de `command` que o agent recebeu depois da mensagem `message`, ou `null`. Serve quando o daemon já não o guarda. */
export type ToldResults = (message: string, command: string) => CommandResult | null;

export function toldResults(messages: ReadonlyArray<UIMessage>): ToldResults {
  return (message, command) => {
    const from = messages.findIndex((m) => m.id === message);
    if (from < 0) return null;
    let last: CommandResult | null = null;
    for (const m of messages.slice(from + 1)) {
      const text = m.parts.map((part) => (part.type === "text" ? part.content : "")).join("");
      // Dali em diante, o resultado é do comando que o agent repetiu.
      if (m.role !== "user" && text.includes(command.trim())) break;
      if (m.role !== "user") continue;
      last = splitCommandResults(text).results.findLast((r) => r.command.trim() === command.trim() && r.status !== "running") ?? last;
    }
    return last;
  };
}

export const taskCommandsQuery = (task: string) => queryOptions({
  queryKey: ["task-commands", task],
  queryFn: () => api.taskCommands(task),
  // O barramento avisa cada mudança (`task_commands`). Isto cobre o tempo que passa sozinho (a duração e a contagem do envio) e
  // um aviso perdido. Um servidor já contado ao agent muda pouco.
  refetchInterval: ({ state }) => {
    const all = state.data ?? [];
    const running = all.filter((command) => command.state === "running");
    return all.some((command) => command.auto && !command.sent && command.state !== "running") ? 1_000 : running.length === 0 ? false : running.some((command) => !command.told) ? 1_000 : 5_000;
  },
});

/** Uma mensagem saiu ou deixou a fila: o que espera a próxima mudou no daemon. */
export const refreshTaskCommands = (qc: QueryClient, task: string) =>
  qc.invalidateQueries({ queryKey: taskCommandsQuery(task).queryKey });
