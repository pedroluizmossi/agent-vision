import { act, render, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { useDaemonSync } from "@/lib/daemon";
import { keys } from "@/lib/daemon/cache";
import { subscribeMcpAppUpdates } from "@/lib/mcp-apps";

const URI = "ui://quadro/a";
const output = JSON.stringify({ meta: { id: "b1", title: "Plano" } });
const event = (task: string, seq: number, rest: object) => ({ task_id: task, seq, ts: "2026-12-01T00:00:00Z", ...rest });
const call = (task: string) => event(task, 1, { type: "tool_call", id: "c1", name: "mcp__agent_vision__quadro__get", input: {} });

let socket: { onmessage?: (message: { data: string }) => void } | undefined;
afterEach(() => vi.unstubAllGlobals());

function Sync() {
  useDaemonSync();
  return null;
}

test("o resultado de uma ferramenta chega ao cartão da própria tarefa e ao painel, e um erro não chega a ninguém", async () => {
  vi.stubGlobal("WebSocket", class {
    onmessage?: (message: { data: string }) => void;
    constructor() { socket = this; }
    close() {}
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  for (const task of ["t1", "t2"]) {
    client.setQueryData(keys.events(task), [call(task)]);
    client.setQueryData(["task-tools", task], { skipped: [], tools: [{ name: "quadro__get", source: "plugin:quadro", ui_uri: URI }] });
  }
  const [card, other, panel] = [vi.fn(), vi.fn(), vi.fn()];
  const stops = [
    subscribeMcpAppUpdates("plugin", "quadro", { panel: false, taskId: "t1", uri: URI, item: "b1", deliver: card }),
    subscribeMcpAppUpdates("plugin", "quadro", { panel: false, taskId: "t2", uri: URI, item: "b1", deliver: other }),
    subscribeMcpAppUpdates("plugin", "quadro", { panel: true, deliver: panel }),
  ];
  render(<QueryClientProvider client={client}><Sync /></QueryClientProvider>);
  await waitFor(() => expect(socket?.onmessage).toBeTruthy());
  const send = (data: object) => act(() => socket!.onmessage!({ data: JSON.stringify({ kind: "task_event", data }) }));

  send(event("t1", 2, { type: "tool_result", id: "c1", output, is_error: false }));
  expect(card).toHaveBeenCalledExactlyOnceWith({ content: [{ type: "text", text: output }] }, "t1");
  expect(panel).toHaveBeenCalledOnce();
  send(event("t2", 2, { type: "tool_result", id: "c1", output: "falhou", is_error: true }));
  // O mesmo evento de novo, como numa reconexão.
  send(event("t1", 2, { type: "tool_result", id: "c1", output, is_error: false }));
  expect(card).toHaveBeenCalledOnce();
  expect(panel).toHaveBeenCalledOnce();
  expect(other).not.toHaveBeenCalled();
  stops.forEach((stop) => stop());
});
