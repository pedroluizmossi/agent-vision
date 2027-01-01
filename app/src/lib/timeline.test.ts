import { expect, test } from "vitest";
import type { TaskEvent } from "@/api";
import { buildTimeline, summarizeTimeline, timelineAt } from "./timeline";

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

const log = (...list: [number, object][]) =>
  list.map(([seconds, event], i) => ({ ...event, task_id: "t3", seq: i + 1, ts: at(seconds) }) as TaskEvent);
const brief = (events: TaskEvent[], running = false, now = start) =>
  buildTimeline(events, { origin: null, running, now }).steps.map((s) => [s.kind, s.start, s.duration, s.running]);

test("com mais de um turno, conta do primeiro evento e não do início do último turno", () => {
  const turns = log(
    [0, { type: "user_message", text: "um" }],
    [5, { type: "status", status: "review" }],
    [60, { type: "user_message", text: "dois" }],
    [70, { type: "status", status: "review" }],
  );
  const { steps, total } = buildTimeline(turns, { origin: start + 60_000, running: false, now: 0 });
  expect(steps.map((s) => s.start)).toEqual([0, 60_000]);
  expect(total).toBe(70_000);
});

test("a troca de modelo entre turnos vira um passo, e o mesmo modelo não", () => {
  const session = (model: string | null) => ({ type: "session_started", session_id: "s", model });
  const { steps } = buildTimeline(
    log([0, session("claude-opus-5-5")], [1, session("claude-opus-5-5")], [2, session(null)], [3, session("claude-opus-5-6")],
      [4, { type: "result", text: null, is_error: false, cost_usd: null, duration_ms: null, model: "opus" }]),
    { origin: null, running: false, now: 0 },
  );
  expect(steps.map((s) => [s.kind, s.start, s.models])).toEqual([
    ["model", 3000, { from: "claude-opus-5-5", to: "claude-opus-5-6" }],
    ["result", 4000, undefined],
  ]);
});

test("a CLI que só diz o modelo no resultado também mostra a troca", () => {
  const result = (model: string) => ({ type: "result", text: null, is_error: false, cost_usd: null, duration_ms: null, model });
  const { steps } = buildTimeline(log([0, result("a")], [1, result("b")]), { origin: null, running: false, now: 0 });
  expect(steps.map((s) => s.kind)).toEqual(["result", "model", "result"]);
  expect(new Set(steps.map((s) => s.id)).size).toBe(3);
});

test("a pergunta dura até a resposta e, sem resposta, até o fim do turno", () => {
  const ask = (id: string) => ({
    type: "permission_request", request_id: id, tool: "AskUserQuestion", input: { questions: [{ question: "Qual cor?", options: [] }] },
  });
  const events = log(
    [0, ask("a")],
    [8, { type: "permission_decision", request_id: "a", allow: true, by: "user", answers: { "Qual cor?": "Azul" } }],
    [10, ask("b")],
    [15, { type: "status", status: "cancelled" }],
    [20, ask("c")],
  );
  expect(brief(events, true, start + 26_000)).toEqual([
    ["question", 0, 8000, false],
    ["question", 10_000, 5000, false],
    ["cancelled", 15_000, 0, false],
    ["question", 20_000, 6000, true],
  ]);
  expect(buildTimeline(events, { origin: null, running: false, now: 0 }).steps[0]!.summary).toBe("Qual cor? → Azul");
});

test("cada comando em segundo plano dura de quando aparece na lista até sair dela", () => {
  const list = (...ids: string[]) => ({ type: "background_tasks", tasks: ids.map((id) => ({ task_id: id, description: id })) });
  expect(brief(log([0, list("a")], [2, list("a", "b")], [5, list("b")], [9, { type: "status", status: "review" }]))).toEqual([
    ["background", 0, 5000, false],
    ["background", 2000, 7000, false],
  ]);
});

test("a ferramenta interrompida num turno anterior não aparece em andamento", () => {
  const events = log(
    [0, { type: "tool_call", id: "x", name: "Bash", input: {} }],
    [3, { type: "status", status: "cancelled" }],
    [10, { type: "user_message", text: "segue" }],
  );
  expect(brief(events, true, start + 20_000)[0]).toEqual(["tool", 0, 3000, false]);
});

test("entrega, turno da CLI, volta, terminal, aviso e falha viram passos; ruído fica de fora", () => {
  const { steps } = buildTimeline(log(
    [0, { type: "user_message", text: "faça" }],
    [1, { type: "delivery", items: [{ delivery: "d", child: "c", status: "completed", summary: "Pronto" }] }],
    [2, { type: "cli_turn", summary: "build acabou" }],
    [3, { type: "rewound", to: 1, files: ["a.ts", "b.ts"] }],
    [4, { type: "terminal", open: true }],
    [5, { type: "terminal", open: false }],
    [6, { type: "notice", text: "comando encerrado" }],
    [7, { type: "stderr", line: "x" }],
    [7, { type: "raw", line: "x" }],
    [7, { type: "plan", items: [] }],
    [8, { type: "status", status: "failed" }],
  ), { origin: null, running: false, now: 0 });
  expect(steps.map((s) => [s.kind, s.summary, s.count])).toEqual([
    ["user", "faça", undefined],
    ["delivery", "Pronto", 1],
    ["cliTurn", "build acabou", undefined],
    ["rewound", "faça", 2],
    ["terminalOpen", "", undefined],
    ["terminalClosed", "", undefined],
    ["notice", "comando encerrado", undefined],
    ["failed", "", undefined],
  ]);
  expect(steps.at(-1)!.isError).toBe(true);
});

test("os eventos do daemon viram passos, com quem cancelou e o que mudou", () => {
  const log = [
    { type: "user_message", text: "oi", ts: at(0) },
    { type: "retry", attempt: 2, max: 10, reason: "overloaded (529)", ts: at(5) },
    { type: "message", text: "pronto", ts: at(9) },
    { type: "compacted", trigger: "auto", before: 900, after: 100, duration_ms: 4000, ts: at(20) },
    { type: "context", used: 100, window: 1000, ts: at(21) },
    { type: "status", status: "cancelled", cancelled_by: "parent", ts: at(22) },
    { type: "settings_changed", changes: [{ setting: "model", from: null, to: "opus" }], ts: at(30) },
    { type: "settings_changed", changes: [{ setting: "model", from: "opus", to: null }, { setting: "effort", from: null, to: "high" }], ts: at(31) },
    { type: "interrupted", ts: at(40) },
    { type: "worktree_closed", state: "merged", commit: "0123456789abcdef", ts: at(50) },
    { type: "worktree_closed", state: "discarded", ts: at(51) },
    { type: "worktree_closed", state: "merged", pull: { number: 12, url: "https://x/12" }, ts: at(52) },
  ].map((e, i) => ({ ...e, task_id: "t1", seq: i + 1 }) as TaskEvent);
  const { steps } = buildTimeline(log, { origin: start, running: false, now: start });
  expect(steps.map((s) => [s.kind, s.start, s.duration])).toEqual([
    ["user", 0, 5000],
    ["retry", 5000, 4000],
    ["message", 9000, 11_000],
    ["compacted", 16_000, 4000],
    ["cancelled", 22_000, 0],
    ["settings", 31_000, 0],
    ["interrupted", 40_000, 0],
    ["merged", 50_000, 0],
    ["discarded", 51_000, 0],
    ["merged", 52_000, 0],
  ]);
  expect(steps.at(-1)).toMatchObject({ summary: "", mergedPull: 12 });
  const [, retry, , compacted, cancelled, settings, , merged] = steps;
  expect(retry).toMatchObject({ attempt: { number: 2, max: 10 }, summary: "overloaded (529)" });
  expect(compacted!.tokens).toEqual({ before: 900, after: 100 });
  expect(cancelled!.cancelledBy).toBe("parent");
  expect(settings!.changes).toEqual([{ setting: "effort", from: null, to: "high" }]);
  expect(merged!.summary).toBe("01234567");
});

const PLAN = "mcp__agent_vision__update_plan";
const toolCall = (id: string, name: string, extra: object = {}) => ({ type: "tool_call", id, name, input: {}, ...extra });
const toolDone = (id: string) => ({ type: "tool_result", id, output: "ok", is_error: false });

test("a chamada instantânea que esperou a anterior conta só o tempo dela", () => {
  const events = log([0, toolCall("sh", "Bash")], [1, toolCall("p", PLAN)], [130, toolDone("sh")], [131, toolDone("p")]);
  expect(brief(events)).toEqual([["tool", 0, 130_000, false], ["tool", 130_000, 1000, false]]);
  // Outra ferramenta pode ter demorado sozinha, e o subagente não espera a chamada da conversa.
  expect(brief(log([0, toolCall("a", "Bash")], [1, toolCall("b", "Bash")], [130, toolDone("a")], [131, toolDone("b")]))[1]).toEqual(["tool", 1000, 130_000, false]);
  expect(brief(log([0, toolCall("a", "Bash")], [1, toolCall("b", "Read", { parent: "x" })], [130, toolDone("a")], [131, toolDone("b")]))[1]).toEqual(["tool", 1000, 130_000, false]);
  // Rodou ao lado de um comando que continuou: não esperou nada.
  expect(brief(log([0, toolCall("a", "Bash")], [1, toolCall("b", "Read")], [2, toolDone("b")], [130, toolDone("a")]))[1]).toEqual(["tool", 1000, 1000, false]);
});

test("enquanto a anterior roda, a chamada instantânea está na fila e fica fora do tempo por ferramenta", () => {
  const events = log([0, toolCall("sh", "Bash")], [1, toolCall("p", PLAN)]);
  const { steps, total } = buildTimeline(events, { origin: null, running: true, now: start + 60_000 });
  expect(steps.map((s) => !!s.queued)).toEqual([false, true]);
  const { tools, slowest } = summarizeTimeline(steps, { total });
  expect(tools.find((tool) => tool.name === PLAN)).toMatchObject({ calls: 1, total: 0 });
  expect(slowest?.name).toBe("Bash");
  // Acabou a anterior, ela roda.
  const after = buildTimeline([...events, ...log([0, {}], [0, {}], [70, toolDone("sh")]).slice(2)], { origin: null, running: true, now: start + 71_000 });
  expect(after.steps[1]).toMatchObject({ start: 70_000, duration: 1000, running: true });
  expect(after.steps[1]!.queued).toBeUndefined();
});

test("o relógio só troca os passos em andamento, com o mesmo resultado de montar tudo de novo", () => {
  const running = events.slice(0, 9);
  const base = buildTimeline(running, { origin: start, running: true, now: 0 });
  const later = timelineAt(base, start + 30_000);
  expect(later).toEqual(buildTimeline(running, { origin: start, running: true, now: start + 30_000 }));
  expect(later.steps[0]).toBe(base.steps[0]);
  expect(later.steps.at(-1)).not.toBe(base.steps.at(-1));
  // Um relógio atrasado em relação ao daemon não encolhe nada.
  expect(timelineAt(base, start)).toBe(base);
});

test("a pasta do começo do comando sai do resumo, e o comando fica", () => {
  const { steps } = buildTimeline(log([0, { ...toolCall("a", "Bash"), input: { command: "cd /home/dev/projeto && pnpm test" } }], [1, { ...toolCall("b", "Bash"), input: { command: "cd /tmp" } }],
    [2, { ...toolCall("c", "Bash"), input: { command: `cd "/home/dev/meu projeto" && pnpm build` } }]), { origin: null, running: false, now: 0 });
  expect(steps.map((s) => s.summary)).toEqual(["pnpm test", "cd /tmp", "pnpm build"]);
});
