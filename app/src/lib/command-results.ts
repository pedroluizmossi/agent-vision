import { type QueryClient, queryOptions } from "@tanstack/react-query";
import type { UIMessage } from "@tanstack/ai";
import { api, type TaskCommand } from "@/api";
import type { CommandResult } from "@/bindings/core";
import { readMessage } from "./message";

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
      last = readMessage(m).parts.flatMap((part) => (part.type === "commands" ? part.results : [])).findLast((r) => r.command.trim() === command.trim() && r.status !== "running") ?? last;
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
