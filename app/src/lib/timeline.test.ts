import { expect, test } from "vitest";
import type { TaskEvent } from "@/api";
import { buildTimeline, summarizeTimeline } from "./timeline";

const start = Date.parse("2026-11-24T10:00:00Z");
const at = (seconds: number) => new Date(start + seconds * 1000).toISOString();

// Linhas como o daemon grava a partir do JSONL do Claude Code (`stream-json`).
const jsonl = [
  `{"type":"status","status":"running","task_id":"t1","seq":1,"ts":"${at(0)}"}`,
  `{"type":"user_message","text":"corrija o teste\\nque falha","task_id":"t1","seq":2,"ts":"${at(0)}"}`,
  `{"type":"session_started","session_id":"s1","model":"sonnet","task_id":"t1","seq":3,"ts":"${at(1)}"}`,
  `{"type":"thinking","text":"Vou ler o teste.","task_id":"t1","seq":4,"ts":"${at(2)}"}`,
  `{"type":"tool_call","id":"toolu_1","name":"Read","input":{"file_path":"src/a.test.ts"},"task_id":"t1","seq":5,"ts":"${at(3)}"}`,
  `{"type":"tool_call","id":"toolu_2","name":"Bash","input":{"command":"pnpm test"},"task_id":"t1","seq":6,"ts":"${at(3)}"}`,
  `{"type":"tool_result","id":"toolu_1","output":"export {}","is_error":false,"task_id":"t1","seq":7,"ts":"${at(4)}"}`,
  `{"type":"tool_result","id":"toolu_2","output":"1 failed","is_error":true,"task_id":"t1","seq":8,"ts":"${at(15)}"}`,
  `{"type":"tool_call","id":"toolu_3","name":"Bash","input":{"command":"pnpm test -- a"},"task_id":"t1","seq":9,"ts":"${at(16)}"}`,
  `{"type":"tool_result","id":"toolu_3","output":"ok","is_error":false,"task_id":"t1","seq":10,"ts":"${at(21)}"}`,
  `{"type":"message","text":"Corrigi o teste.","task_id":"t1","seq":11,"ts":"${at(22)}"}`,
  `{"type":"result","text":"Corrigi o teste.","is_error":false,"cost_usd":0.12,"duration_ms":22000,"task_id":"t1","seq":12,"ts":"${at(22)}"}`,
  `{"type":"status","status":"completed","task_id":"t1","seq":13,"ts":"${at(23)}"}`,
];
const events = jsonl.map((line) => JSON.parse(line) as TaskEvent);

test("monta os passos com duração até o fim de cada um", () => {
  const { steps, total } = buildTimeline(events, { origin: start, running: false, now: start + 99_000 });
  expect(total).toBe(23_000);
  expect(steps.map((s) => [s.kind, s.name, s.start, s.duration])).toEqual([
    ["user", null, 0, 1000],
    ["thinking", null, 2000, 1000],
    ["tool", "Read", 3000, 1000],
    ["tool", "Bash", 3000, 12_000],
    ["tool", "Bash", 16_000, 5000],
    ["message", null, 22_000, 0],
    ["result", null, 22_000, 0],
  ]);
  expect(steps[0].summary).toBe("corrija o teste que falha");
  expect(steps[3]).toMatchObject({ summary: "pnpm test", isError: true, running: false });
  expect(steps[6]).toMatchObject({ costUsd: 0.12, durationMs: 22_000 });
});

test("resume as chamadas por ferramenta e aponta a mais lenta", () => {
  const { steps, total } = buildTimeline(events, { origin: start, running: false, now: 0 });
  const summary = summarizeTimeline(steps, { total });
  expect(summary.toolCalls).toBe(3);
  expect(summary.tools).toEqual([
    { name: "Bash", calls: 2, total: 17_000 },
    { name: "Read", calls: 1, total: 1000 },
  ]);
  expect(summary.slowest?.summary).toBe("pnpm test");
});

test("limita o resumo às cinco ferramentas mais chamadas", () => {
  const calls = ["A", "B", "C", "D", "E", "F", "A"].map(
    (name, i) =>
      ({ type: "tool_call", id: `c${i}`, name, input: {}, task_id: "t1", seq: i + 1, ts: at(i) }) as TaskEvent,
  );
  const { steps, total } = buildTimeline(calls, { origin: start, running: false, now: 0 });
  const summary = summarizeTimeline(steps, { total });
  expect(summary.tools.map((tool) => tool.name)).toEqual(["A", "B", "C", "D", "E"]);
});

test("em execução, a ferramenta sem resultado fica em andamento até agora", () => {
  const running = events.slice(0, 9);
  const { steps, total } = buildTimeline(running, { origin: start, running: true, now: start + 30_000 });
  expect(total).toBe(30_000);
  expect(steps.at(-1)).toMatchObject({ name: "Bash", start: 16_000, duration: 14_000, running: true });
  expect(steps.filter((s) => s.running)).toHaveLength(1);
});

test("encerrada, a ferramenta sem resultado termina no próximo evento", () => {
  const { steps } = buildTimeline(events.slice(0, 9), { origin: start, running: false, now: start + 30_000 });
  expect(steps.at(-1)).toMatchObject({ duration: 0, running: false });
});

test("chamadas sem id casam com resultados sem id na ordem", () => {
  const codex = [
    { type: "tool_call", id: null, name: "shell", input: { command: "ls" }, seq: 1, ts: at(0) },
    { type: "tool_result", id: null, output: "a", is_error: false, seq: 2, ts: at(2) },
    { type: "tool_call", id: null, name: "shell", input: { command: "cat a" }, seq: 3, ts: at(3) },
    { type: "message", text: "pronto", seq: 4, ts: at(7) },
    { type: "error", message: "limite de uso", seq: 5, ts: at(8) },
  ].map((e) => ({ ...e, task_id: "t2" }) as TaskEvent);
  const { steps } = buildTimeline(codex, { origin: null, running: false, now: 0 });
  expect(steps.map((s) => [s.kind, s.duration, s.isError])).toEqual([
    ["tool", 2000, false],
    ["tool", 4000, false],
    ["message", 1000, false],
    ["error", 0, true],
  ]);
});

test("tarefa antiga sem user_message começa pelo prompt", () => {
  const old = events.filter((e) => e.type !== "user_message");
  const { steps } = buildTimeline(old, { origin: start, running: false, now: 0, prompt: "corrija" });
  expect(steps[0]).toMatchObject({ kind: "user", summary: "corrija", start: 0, duration: 0 });
});
