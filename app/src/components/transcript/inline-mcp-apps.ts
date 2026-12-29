import { useMemo } from "react";
import { useTaskTools } from "@/lib/connections";
import { inlineMcpAppOf, type InlineMcpApp, toolSource } from "@/lib/mcp-apps";
import { useUserSettings } from "@/lib/settings-context";
import type { TranscriptMessage } from "@/lib/transcript";

interface Call {
  id: string;
  name: string;
  input: unknown;
  content: unknown;
}
export type InlineApps = ReadonlyMap<string, { app: InlineMcpApp; latest: boolean }>;

const NONE: InlineApps = new Map();
// Só a última mensagem muda de identidade enquanto o agent escreve: as outras não são relidas a cada pedaço de texto.
const known = new WeakMap<TranscriptMessage, Call[]>();

/** As chamadas concluídas de uma mensagem que são de um plugin ou de uma conexão. */
function callsOf(message: TranscriptMessage): Call[] {
  const before = known.get(message);
  if (before) return before;
  const calls: Call[] = [];
  if (message.role === "assistant") {
    const done = new Map<string, unknown>();
    for (const p of message.parts) if (p.type === "tool-result" && p.state === "complete") done.set(p.toolCallId, p.content);
    for (const p of message.parts) {
      if (p.type === "tool-call" && done.has(p.id) && toolSource(p.name, p.input)) {
        calls.push({ id: p.id, name: p.name, input: p.input, content: done.get(p.id) });
      }
    }
  }
  known.set(message, calls);
  return calls;
}

/**
 * As interfaces (`ui://`) da conversa. O mapa só muda quando as chamadas mudam: ele vai por contexto a todas as mensagens, e um
 * novo a cada pedaço de texto redesenharia a conversa inteira. O catálogo da tarefa, que abre as fontes dela, só é pedido se
 * houver uma chamada dessas.
 */
export function useInlineMcpApps(messages: readonly TranscriptMessage[], taskId: string | undefined): InlineApps {
  const { mcpApps } = useUserSettings();
  const calls = mcpApps ? messages.flatMap(callsOf) : [];
  const tools = useTaskTools(taskId ?? "", !!taskId && calls.length > 0).data?.tools;
  const ids = calls.map((call) => call.id).join("\n");
  return useMemo(() => {
    if (!calls.length) return NONE;
    const found = calls.flatMap((call) => {
      const app = inlineMcpAppOf(call.name, call.input, call.content, tools);
      return app ? [{ id: call.id, app }] : [];
    });
    const last = new Map(found.map(({ id, app }) => [app.dedupeKey, id]));
    return new Map(found.map(({ id, app }) => [id, { app, latest: last.get(app.dedupeKey) === id }]));
    // Uma chamada concluída não muda mais: os ids dizem se há outra.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ids, tools]);
}
