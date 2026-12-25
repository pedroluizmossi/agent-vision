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
    { id: "a1", title: "Ler specs do A2UI 1.0", names: [], agentType: "web-fetch", worker: false, tools: 2, status: "completed" },
    { id: "a2", title: "Mapear rotas", names: [], agentType: "Explore", worker: false, tools: 0, status: "failed" },
    { id: "a3", title: "eco", names: ["eco"], agentType: "explorer", worker: false, tools: 0, status: "running" },
  ]);

  // Com a tarefa parada, um subagente sem resultado não fica como "running".
  expect(conversationSubagents(messages, false)[2]?.status).toBe("stopped");
});
