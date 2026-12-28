import { queryOptions } from "@tanstack/react-query";
import { api, type TaskCommand } from "@/api";

/** O resultado de um comando como foi ao agent (`crates/daemon/src/terminal/report.rs`). */
export interface CommandResult {
  command: string;
  cwd: string;
  status: "running" | "terminal_closed" | "not_run" | "succeeded" | "failed" | "finished_unknown_exit_code";
  exit_code: number | null;
  output: string;
  truncated: boolean;
}

const BLOCK = /(?:^|\n\n)<command-results>\n[^\n]*\n([\s\S]*)\n<\/command-results>\s*$/;

/** Separa o que o usuário escreveu do bloco que o daemon juntou no fim. Um bloco que não dá para ler fica no texto. */
export function splitCommandResults(message: string): { text: string; results: CommandResult[] } {
  const found = BLOCK.exec(message);
  if (!found) return { text: message, results: [] };
  try {
    const results = JSON.parse(found[1]!) as CommandResult[];
    if (Array.isArray(results) && results.length > 0 && results.every((r) => typeof r?.command === "string" && typeof r.output === "string")) {
      return { text: message.slice(0, found.index), results };
    }
  } catch {
    // Não é o bloco do daemon.
  }
  return { text: message, results: [] };
}

/** O pedido numa linha de lista, num resumo ou numa prévia: o que o usuário escreveu ou, sem texto, os comandos. */
export function requestSummary(message: string): string {
  const { text, results } = splitCommandResults(message);
  return text.trim() ? text : results.map((r) => r.command.trim()).join(", ");
}

/** Vai na próxima mensagem? O que já foi, ainda rodando, espera o fim. */
export const isDue = (command: TaskCommand) => !command.told || command.state !== "running";

export const taskCommandsQuery = (task: string) => queryOptions({
  queryKey: ["task-commands", task],
  queryFn: () => api.taskCommands(task),
  // Só há o que acompanhar com um comando rodando; um servidor já contado ao agent muda pouco.
  refetchInterval: ({ state }) => {
    const running = (state.data ?? []).filter((command) => command.state === "running");
    return running.length === 0 ? false : running.some((command) => !command.told) ? 1_000 : 5_000;
  },
});
