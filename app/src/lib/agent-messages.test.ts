import { expect, test } from "vitest";
import { agentToolCall } from "./agent-messages";

test("ferramentas de comunicação de cada CLI", () => {
  expect(agentToolCall("send_message", { target: "eco", message: "gAAAAABrBkNC9q0puJV0eOtQxVNiQ5lbM" }))
    .toEqual({ kind: "send", to: "eco", body: "", encrypted: true });
  expect(agentToolCall("vibe_send", { session: "sdl-estrutural", message: "Faça o commit." }))
    .toEqual({ kind: "send", to: "sdl-estrutural", body: "Faça o commit.", encrypted: false });
  expect(agentToolCall("write", { path: "agent://SemanticPipeline", content: "Pode fazer." }))
    .toEqual({ kind: "send", to: "SemanticPipeline", body: "Pode fazer.", encrypted: false });
  expect(agentToolCall("write", { path: "/tmp/a.txt", content: "x" })).toBeNull();
  expect(agentToolCall("spawn_agent", { task_name: "eco", message: "gAAAAABrBkM-_tSmYUGM44PhxsEr8WKF" }))
    .toMatchObject({ kind: "spawn", names: ["eco"], encrypted: true, prompt: null });
  expect(agentToolCall("vibe_spawn", { cli: "good", name: "tests-compilador", prompt: "Ligue os testes." }))
    .toMatchObject({ kind: "spawn", names: ["tests-compilador"], worker: true, agentType: "good" });
  expect(agentToolCall("task", { tasks: [{ agent: "fable", name: "LlmQueue", task: "Fila F4" }, { agent: "fable", name: "SemanticUi", task: "UI" }] }))
    .toMatchObject({ kind: "spawn", names: ["LlmQueue", "SemanticUi"] });
  expect(agentToolCall("bash", { command: "ls" })).toBeNull();
});
