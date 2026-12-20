import { expect, test } from "vitest";
import { createTranscript } from "./transcript";

const ts = "2026-12-01T00:00:00Z";

test("chamada de subagente, saída cortada e motivo da parada chegam à mensagem", () => {
  const [, message] = createTranscript().update([
    { seq: 1, ts, type: "user_message", text: "oi" },
    { seq: 2, ts, type: "tool_call", id: "a", name: "Agent", input: {} },
    { seq: 3, ts, type: "tool_call", id: "b", name: "Read", input: {}, parent: "a" },
    { seq: 4, ts, type: "tool_result", id: "b", output: "x", is_error: false, parent: "a", full_chars: 20_000 },
    { seq: 5, ts, type: "result", text: null, is_error: true, cost_usd: null, duration_ms: null, stop: "max_turns" },
  ] as never);
  expect(message!.metadata).toMatchObject({ parents: { b: "a" }, fullChars: { b: 20_000 }, turn: { outcome: { stop: "max_turns" } } });
});
