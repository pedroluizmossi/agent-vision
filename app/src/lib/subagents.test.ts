import { expect, test } from "vitest";
import type { UIMessage } from "@tanstack/ai";
import { conversationSubagents } from "./subagents";

const msg = (parts: UIMessage["parts"], parents?: Record<string, string>): UIMessage => ({
  id: "m1",
  role: "assistant",
  parts,
  ...(parents ? { metadata: { parents } } : {}),
});

test("extrai subagentes da CLI com estado, tipo e contagem de ferramentas filhas", () => {
  const messages: UIMessage[] = [
    msg(
      [
        { type: "tool-call", id: "a1", name: "Agent", arguments: "{}", input: { subagent_type: "web-fetch", description: "Ler specs do A2UI 1.0" }, state: "input-complete" },
        { type: "tool-call", id: "w1", name: "WebFetch", arguments: "{}", input: {}, state: "input-complete" },
        { type: "tool-call", id: "w2", name: "WebFetch", arguments: "{}", input: {}, state: "input-complete" },
        { type: "tool-result", toolCallId: "a1", content: "ok", state: "complete" },
        { type: "tool-call", id: "a2", name: "Agent", arguments: "{}", input: { subagent_type: "Explore", description: "Mapear rotas" }, state: "input-complete" },
        { type: "tool-result", toolCallId: "a2", content: "falhou", state: "error" },
        { type: "tool-call", id: "a3", name: "spawn_agent", arguments: "{}", input: { task_name: "/root/eco", agent_type: "explorer" }, state: "input-complete" },
        { type: "tool-call", id: "b1", name: "Bash", arguments: "{}", input: { command: "ls" }, state: "input-complete" },
      ],
      { w1: "a1", w2: "a1" },
    ),
  ];

  expect(conversationSubagents(messages, true)).toEqual([
    { id: "a1", messageId: "m1", title: "Ler specs do A2UI 1.0", names: [], agentType: "web-fetch", worker: false, tools: 2, status: "completed", sessions: [], opened: [], launched: false },
    { id: "a2", messageId: "m1", title: "Mapear rotas", names: [], agentType: "Explore", worker: false, tools: 0, status: "failed", sessions: [], opened: [], launched: false },
    { id: "a3", messageId: "m1", title: "eco", names: ["eco"], agentType: "explorer", worker: false, tools: 0, status: "running", sessions: [], opened: ["eco"], launched: false },
  ]);

  // Com a tarefa parada, um subagente sem resultado não fica como "running".
  expect(conversationSubagents(messages, false)[2]?.status).toBe("stopped");
});

const call = (id: string, name: string, input: unknown): UIMessage["parts"][number] => ({ type: "tool-call", id, name, arguments: "{}", input, state: "input-complete" });
const done = (toolCallId: string, content: string): UIMessage["parts"][number] => ({ type: "tool-result", toolCallId, content, state: "complete" });
const report = (from: string): UIMessage => ({
  id: "u1", role: "user", parts: [{ type: "text", content: "" }], metadata: { sent: [{ type: "agent_note", from, body: "PRONTO-1", report: true }] },
} as UIMessage);

test("no Codex, a resposta imediata do spawn_agent não é o fim: ele acaba com o relatório final", () => {
  const spawn = msg([call("c1", "spawn_agent", { task_name: "eco" }), done("c1", '{"task_name":"/root/eco"}')]);
  const status = (messages: UIMessage[], running: boolean) => conversationSubagents(messages, running).map((s) => s.status);
  expect(status([spawn], true)).toEqual(["running"]);
  expect(status([spawn, report("/root/outro")], true)).toEqual(["running"]);
  expect(status([spawn, report("/root/eco")], true)).toEqual(["completed"]);
  // O mesmo nome aberto de novo: o relatório de antes não vale para ele.
  expect(status([spawn, report("/root/eco"), spawn], true)).toEqual(["completed", "running"]);
  expect(status([spawn], false)).toEqual(["completed"]);
});

test("no Claude Code em segundo plano, vale a lista de subagentes vivos", () => {
  const launched = "Async agent launched successfully. (This tool result is internal metadata)\nagentId: a5659795f68925537 (internal ID)";
  const messages = [msg([call("a1", "Agent", { description: "Mapear rotas" }), done("a1", launched)])];
  const status = (running: boolean, alive?: string[]) => conversationSubagents(messages, running, alive && new Set(alive))[0]?.status;
  expect(status(true, ["a5659795f68925537"])).toBe("running");
  expect(status(true, ["bk2s3ezep"])).toBe("completed");
  expect(status(true)).toBe("running");
  expect(status(false, [])).toBe("completed");
});

test("no Oh My Pi, o task só avisa o começo, e o wait traz o relatório pelo nome que a CLI deu", () => {
  const spawn = [call("o1", "task", { tasks: [{ name: "um" }] }), done("o1", "Spawned agent `um-2` (job `um-2`).")];
  const wait = (text: string) => [call("w1", "wait", {}), done("w1", text)];
  const status = (parts: UIMessage["parts"]) => conversationSubagents([msg(parts)], true)[0]?.status;
  expect(status(spawn)).toBe("running");
  expect(status([...spawn, ...wait("## Still Running (1)")])).toBe("running");
  expect(status([...spawn, ...wait('<task-result id="um" status="completed">')])).toBe("running");
  expect(status([...spawn, ...wait('<task-result id="um-2" status="completed">')])).toBe("completed");
});
