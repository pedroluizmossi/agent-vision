import { expect, test } from "vitest";
import type { TaskEvent } from "@/api";
import { commandsPart } from "@/test/fixtures";
import { buildTimeline, type TimelineStep } from "./timeline";
import { buildTurns, groupQuick, longestStep, stripOf, turnsAt } from "./timeline-turns";

const start = Date.parse("2026-11-24T10:00:00Z");
const log = (...list: [number, object][]) =>
  list.map(([seconds, event], i) => ({ ...event, task_id: "t", seq: i + 1, ts: new Date(start + seconds * 1000).toISOString() }) as TaskEvent);
const user = (text: string) => ({ type: "user_message", text });
const status = (value: string) => ({ type: "status", status: value });
const call = (id: string, name = "Bash") => ({ type: "tool_call", id, name, input: {} });
const done = (id: string, is_error = false) => ({ type: "tool_result", id, output: "", is_error });
const result = (cost_usd = 0.5) => ({ type: "result", text: "ok", is_error: false, cost_usd, duration_ms: null });

const turnsOf = (events: TaskEvent[], running = false, now = 0, prompt?: string) => {
  const timeline = buildTimeline(events, { origin: null, running, now: start + now * 1000, prompt });
  return { timeline, turns: buildTurns(events, timeline, { running, prompt }) };
};
const brief = (...args: Parameters<typeof turnsOf>) => turnsOf(...args).turns.map((t) => [t.kind, t.text, t.start / 1000, t.duration / 1000, t.steps.map((s) => s.kind)]);

test("cada pedido é um turno, sem o tempo parado entre eles", () => {
  const events = log(
    [0, status("running")], [0, user("um\n dois")], [2, call("a")], [12, done("a", true)], [15, result(0.2)], [16, status("completed")],
    [500, user("três")], [500, status("running")], [503, { type: "message", text: "oi" }], [504, result(0.3)], [504, status("completed")],
    // Mesclar depois do fim fica no turno, sem esticá-lo.
    [900, { type: "worktree_closed", state: "merged", commit: "abc" }],
  );
  expect(brief(events)).toEqual([
    ["user", "um dois", 0, 15, ["tool", "result"]],
    ["user", "três", 500, 4, ["message", "result", "merged"]],
  ]);
  expect(turnsOf(events).turns.map((t) => [t.costUsd, t.errors])).toEqual([[0.2, 1], [0.3, 0]]);
});

test("o agent que volta sozinho abre um turno, pelo aviso da CLI ou pela entrega de uma subtarefa", () => {
  const events = log(
    [0, user("um")], [5, result()], [100, { type: "background_tasks", tasks: [] }], [100, { type: "cli_turn", summary: "CI acabou" }],
    [103, { type: "message", text: "passou" }], [104, result()], [104, status("waiting")],
    [300, { type: "delivery", items: [{ delivery: "d", child: "c", status: "completed", summary: "Pronto" }] }], [300, status("running")],
    [301, call("a")], [309, done("a")], [310, result()],
  );
  expect(brief(events).map((t) => t.slice(0, 4))).toEqual([["user", "um", 0, 5], ["agent", "CI acabou", 100, 4], ["agent", "", 300, 10]]);
});

test("a tarefa antiga sem o pedido no log usa a instrução dela", () => {
  expect(brief(log([1, { type: "message", text: "oi" }], [2, result()]), false, 0, "corrija").map((t) => t.slice(0, 2))).toEqual([["user", "corrija"]]);
});

test("só o turno em andamento cresce, e os outros continuam os mesmos objetos", () => {
  const events = log([0, user("um")], [5, result()], [6, status("completed")], [60, user("dois")], [60, status("running")], [62, call("a")]);
  const { turns } = turnsOf(events, true, 70);
  expect(turns.map((t) => [t.running, t.duration])).toEqual([[false, 5000], [true, 10_000]]);
  const later = turnsAt(turns, 90_000);
  expect(later[0]).toBe(turns[0]);
  expect(later[1]).toMatchObject({ duration: 30_000 });
  expect(later[1]!.steps[0]).toMatchObject({ duration: 28_000 });
  // Já respondeu e só espera um comando em segundo plano: não está trabalhando.
  expect(turnsOf(log([0, user("um")], [5, result()]), true, 70).turns[0]).toMatchObject({ running: false, duration: 5000 });
});

test("a faixa junta o que é seguido, mostra o rápido e deixa o erro por cima", () => {
  const events = log([0, user("um")], [10, call("a")], [20, done("a")], [20, call("b")], [40, done("b")], [60, call("c")], [60, done("c", true)], [100, result()]);
  const strip = stripOf(turnsOf(events).turns[0]!);
  expect(strip.map((part) => part.kind)).toEqual(["tool", "error"]);
  expect(strip[0]).toMatchObject({ from: 0.1, to: 0.4 });
  expect(strip[1]!.to - strip[1]!.from).toBeCloseTo(1 / 480);
});

test("a barra compara com o passo mais longo do turno, com um segundo de piso", () => {
  expect(longestStep(turnsOf(log([0, user("um")], [1, call("a")], [21, done("a")], [90, result()])).turns[0]!)).toBe(20_000);
  expect(longestStep(turnsOf(log([0, user("um")], [1, call("a")], [1, done("a")], [90, result()])).turns[0]!)).toBe(1000);
});

test("agrupa as chamadas rápidas seguidas, menos a que falhou, a que roda e a que está só", () => {
  const step = (seq: number, extra: Partial<TimelineStep> = {}) => ({ id: `s-${seq}`, seq, kind: "tool", duration: 100, running: false, isError: false, ...extra }) as TimelineStep;
  const nodes = groupQuick([step(1), step(2), step(3, { isError: true }), step(4), step(5, { duration: 5000 }), step(6), step(7), step(8, { running: true })]);
  expect(nodes.map((node) => ("steps" in node ? node.steps.map((s) => s.seq) : node.seq))).toEqual([[1, 2], 3, 4, 5, [6, 7], 8]);
  expect(nodes[0]).toMatchObject({ id: "g-1", duration: 200 });
});

test("o passo, o turno e a volta mostram o pedido sem o resultado dos comandos", () => {
  const events = log(
    [0, { ...user("veja"), parts: [commandsPart("ls")] }], [1, result()], [5, { ...user(""), parts: [commandsPart("cargo test")] }], [6, result()],
    [9, { type: "rewound", to: 1, files: [] }],
  );
  const { timeline, turns } = turnsOf(events);
  expect(turns.map((t) => t.text)).toEqual(["veja", "cargo test"]);
  expect(timeline.steps.filter((s) => s.kind === "user" || s.kind === "rewound").map((s) => s.summary)).toEqual(["veja", "cargo test", "veja"]);
});
