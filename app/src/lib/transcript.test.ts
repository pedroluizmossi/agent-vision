import { describe, expect, test } from "vitest";
import type { Task, TaskEvent } from "@/api";
import { eventsToMessages, turnOf } from "./transcript";
import { taskDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "t1",
  agent: "claude_code",
  prompt: "liste os arquivos",
  cwd: "/tmp",
  role: "revisor",
  model: null,
  autonomy: "edit",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.1,
  summary: "ok",
  retry_of: null,
  turns: 1,
};

let seq = 0;
const ev = (kind: Record<string, unknown>): TaskEvent =>
  ({ task_id: "t1", seq: ++seq, ts: "2026-11-24T00:00:00Z", ...kind }) as TaskEvent;

describe("eventsToMessages", () => {
  test("agrupa turnos e liga cada ferramenta ao seu resultado pelo id", () => {
    seq = 0;
    const events = [
      ev({ type: "user_message", text: "liste os arquivos" }),
      ev({ type: "status", status: "running" }),
      ev({ type: "session_started", session_id: "s1", model: "haiku" }),
      ev({ type: "tool_call", id: "c1", name: "Bash", input: { command: "ls" } }),
      ev({ type: "tool_result", id: "c1", output: "a.txt", is_error: false }),
      ev({ type: "message", text: "Há um arquivo." }),
      ev({ type: "result", text: "Há um arquivo.", is_error: false, cost_usd: 0.1, duration_ms: 900 }),
      ev({ type: "user_message", text: "e agora?" }),
      ev({ type: "message", text: "Continua um." }),
    ];
    const messages = eventsToMessages(task, events);

    expect(messages.map((m) => m.role)).toEqual(["user", "assistant", "user", "assistant"]);
    expect(messages[1].parts.map((p) => p.type)).toEqual(["tool-call", "tool-result", "text"]);
    const result = messages[1].parts[1];
    expect(result.type === "tool-result" && result.toolCallId).toBe("c1");
    expect(turnOf(messages[1])?.outcome).toEqual({ isError: false, costUsd: 0.1, durationMs: 900 });
    expect(turnOf(messages[1])?.technical).toMatchObject([
      { kind: "session", sessionId: "s1", model: "haiku" },
    ]);
    expect(turnOf(messages[3])?.outcome).toBeUndefined();
  });

  test("sem id, liga o resultado à chamada pendente mais antiga", () => {
    seq = 0;
    const messages = eventsToMessages(task, [
      ev({ type: "user_message", text: "x" }),
      ev({ type: "tool_call", id: null, name: "file_change", input: [] }),
      ev({ type: "tool_call", id: null, name: "Bash", input: { command: "ls" } }),
      ev({ type: "tool_result", id: null, output: "erro", is_error: true }),
    ]);
    const [, bash, result] = messages[1].parts;
    expect(bash.type === "tool-call" && result.type === "tool-result").toBe(true);
    if (bash.type === "tool-call" && result.type === "tool-result") {
      expect(result.toolCallId).toBe(bash.id);
      expect(result.state).toBe("error");
    }
  });

  test("tarefas antigas sem user_message usam o prompt como primeira mensagem", () => {
    seq = 0;
    const messages = eventsToMessages(task, [ev({ type: "message", text: "feito" })]);
    expect(messages[0]).toMatchObject({
      role: "user",
      parts: [{ type: "text", content: "liste os arquivos" }],
    });
  });

  test("erros ficam no turno, não no texto", () => {
    seq = 0;
    const messages = eventsToMessages(task, [
      ev({ type: "user_message", text: "x" }),
      ev({ type: "error", message: "processo terminou com 1" }),
    ]);
    expect(messages[1].parts).toEqual([]);
    expect(turnOf(messages[1])?.errors).toEqual(["processo terminou com 1"]);
  });
});
