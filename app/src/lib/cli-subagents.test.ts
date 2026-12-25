import { describe, expect, test } from "vitest";
import type { CliSubagent } from "@/api";
import { subagentDuration, subagentRows, subagentsOf, subagentStatus } from "./cli-subagents";
import { conversationSubagents } from "./subagents";
import { transcriptMessages } from "./transcript";

const ts = "2026-12-25T10:00:00Z";
const sub = (over: Partial<CliSubagent>): CliSubagent => ({
  id: "x", parent: null, call_id: null, name: null, title: null, agent_type: null, model: null, state: "running",
  started_at: ts, last_event_at: "2026-12-25T10:00:30Z", last: null, ...over,
});
const calls = (events: object[], running = true, alive?: Set<string>) =>
  conversationSubagents(transcriptMessages(events.map((e, seq) => ({ seq, ts, ...e })) as never), running, alive);

describe("cada chamada acha os subagentes dela", () => {
  test("Claude Code: dois ao mesmo tempo, um pela chamada e outro pelo id da resposta em segundo plano", () => {
    const [a, b] = calls([
      { type: "tool_call", id: "t1", name: "Agent", input: { description: "Contar", prompt: "p" } },
      { type: "tool_call", id: "t2", name: "Agent", input: { description: "Contar", prompt: "p" } },
      { type: "tool_result", id: "t2", output: "Async agent launched successfully.\nagentId: b2 (internal)", is_error: false },
    ]);
    const list = [sub({ id: "b2" }), sub({ id: "a1", call_id: "t1" })];
    expect(subagentsOf(a!, list).map((s) => s.id)).toEqual(["a1"]);
    expect(subagentsOf(b!, list).map((s) => s.id)).toEqual(["b2"]);
  });

  test("Codex e Antigravity: pela sessão que a chamada abriu, sem cair no nome", () => {
    const [codex, agy] = calls([
      { type: "tool_call", id: "c1", name: "spawn_agent", input: { task_name: "/root/eco", threads: ["f1"] } },
      { type: "tool_call", id: "step-2", name: "invoke_subagent", input: { Role: "Contar", TypeName: "research", Prompt: "p", conversationIds: ["g1"] } },
    ]);
    const list = [sub({ id: "f0", name: "eco" }), sub({ id: "f1", name: "eco" }), sub({ id: "g1" })];
    expect(subagentsOf(codex!, list).map((s) => s.id)).toEqual(["f1"]);
    expect(subagentsOf(agy!, list).map((s) => s.id)).toEqual(["g1"]);
    expect([agy!.title, agy!.agentType]).toEqual(["Contar", "research"]);
  });

  test("Antigravity: o mesmo id de chamada, depois de voltar a conversa, não traz o subagente antigo", () => {
    const [call] = calls([{ type: "tool_call", id: "step-2", name: "invoke_subagent", input: { Role: "Novo", conversationIds: ["g2"] } }]);
    expect(subagentsOf(call!, [sub({ id: "g1", call_id: "step-2" }), sub({ id: "g2", call_id: "step-2" })]).map((s) => s.id)).toEqual(["g2"]);
  });

  test("Oh My Pi: uma chamada abre vários, pelo nome", () => {
    const [call] = calls([{ type: "tool_call", id: "o1", name: "task", input: { tasks: [{ name: "um", agent: "scout" }, { name: "dois", agent: "scout" }] } }]);
    const list = [sub({ id: "1", name: "um" }), sub({ id: "2", name: "dois" }), sub({ id: "3", name: "neto", parent: "1" })];
    const rows = subagentRows([call!], list);
    expect(rows.map((r) => [r.title, r.call?.id])).toEqual([["um", "o1"], ["dois", "o1"], ["neto", undefined]]);
  });
});

describe("o estado é o do histórico", () => {
  const status = (state: CliSubagent["state"], name: string, input: object, output?: string) => {
    const [call] = calls([
      { type: "tool_call", id: "t1", name, input },
      ...(output == null ? [] : [{ type: "tool_result", id: "t1", output, is_error: false }]),
    ]);
    return subagentStatus(sub({ state }), call);
  };
  const omp = "Spawned 2 background agents using scout.\n- `um` (job `um`)\n- `dois` (job `dois`)";

  test("a resposta que só avisa o começo não o encerra", () => {
    expect(status("running", "task", { tasks: [{ name: "um" }, { name: "dois" }] }, omp)).toBe("running");
    expect(status("running", "Agent", { description: "x" }, "Async agent launched successfully.\nagentId: x")).toBe("running");
  });
  test("interrompido depois de lançado é interrompido", () => {
    expect(status("stopped", "Agent", { description: "x" }, "Async agent launched successfully.\nagentId: x")).toBe("stopped");
    expect(status("stopped", "spawn_agent", { task_name: "eco" }, "{}")).toBe("stopped");
  });
  test("o que já tinha acabado e foi retomado trabalha de novo", () => {
    expect(status("running", "Agent", { description: "x" }, "a resposta de antes")).toBe("running");
  });
  test("parado sem o fim gravado, vale a resposta que o agent esperou", () => {
    expect(status("stopped", "Agent", { description: "x" }, "ok")).toBe("completed");
    expect(status("stopped", "Agent", { description: "x" })).toBe("stopped");
  });
});

test("no Oh My Pi, o nome repetido abre o segundo, com o nome que a resposta deu", () => {
  const [first, second] = calls([
    { type: "tool_call", id: "o1", name: "task", input: { tasks: [{ name: "um" }] } },
    { type: "tool_result", id: "o1", output: "Spawned agent `um` (job `um`).", is_error: false },
    { type: "tool_call", id: "o2", name: "task", input: { tasks: [{ name: "um" }] } },
    { type: "tool_result", id: "o2", output: "Spawned agent `um-2` (job `um-2`).", is_error: false },
  ]);
  const list = [sub({ id: "1", name: "um" }), sub({ id: "2", name: "um-2" })];
  expect([first!, second!].map((call) => subagentsOf(call, list).map((s) => s.id))).toEqual([["1"], ["2"]]);
});

test("sem histórico, a linha é a da chamada; o tempo anda só enquanto ele trabalha", () => {
  const [call] = calls([{ type: "tool_call", id: "t1", name: "Agent", input: { description: "Mapear", subagent_type: "Explore" } }]);
  const [row] = subagentRows([call!], []);
  expect([row!.title, row!.agentType, row!.subagent]).toEqual(["Mapear", "Explore", undefined]);
  const now = Date.parse("2026-12-25T10:01:00Z");
  expect(subagentDuration(sub({}), "running", now)).toBe(60_000);
  expect(subagentDuration(sub({}), "completed", now)).toBe(30_000);
});
