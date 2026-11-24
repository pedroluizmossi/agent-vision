import { expect, test } from "vitest";
import type { TaskEvent } from "@/api";
import { liveLines } from "@/lib/live";

const ev = (seq: number, e: object) => ({ task_id: "t", seq, ts: "2026-11-24T00:00:00Z", ...e }) as TaskEvent;

test("mural mostra mensagens, ferramentas e erros curtos, nas últimas linhas", () => {
  const events = [
    ev(1, { type: "user_message", text: "corrija   o\nlogin" }),
    ev(2, { type: "tool_call", id: "a", name: "Bash", input: { command: "cargo test" } }),
    ev(3, { type: "tool_result", id: "a", output: "ok", is_error: false }),
    ev(4, { type: "tool_result", id: "b", output: "falhou", is_error: true }),
    ev(5, { type: "status", status: "running" }),
    ev(6, { type: "message", text: "Pronto." }),
  ];
  expect(liveLines(events).map((l) => [l.kind, l.text])).toEqual([
    ["user", "corrija o login"],
    ["tool", "Bash cargo test"],
    ["error", "falhou"],
    ["agent", "Pronto."],
  ]);
  expect(liveLines(events, 2).map((l) => l.seq)).toEqual([4, 6]);
});
