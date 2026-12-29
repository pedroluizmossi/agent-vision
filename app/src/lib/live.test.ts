import { describe, expect, test } from "vitest";
import type { TaskEvent } from "@/api";
import { commandBlock } from "@/test/fixtures";
import { activityItems, byStart, lineKeys, liveLines, toolAction, toolDetail } from "@/lib/live";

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

test("o mural mostra o que o usuário escreveu, ou os comandos, sem o resultado deles", () => {
  const events = [
    ev(1, { type: "user_message", text: `veja\n\n${commandBlock("ls")}` }),
    ev(2, { type: "user_message", text: commandBlock("cargo test") }),
  ];
  expect(liveLines(events).map((l) => l.text)).toEqual(["veja", "cargo test"]);
});

describe("lineKeys", () => {
  test("usa o seq, ou horário, tipo e texto; repetidas ganham sufixo e a janela que desliza mantém as keys", () => {
    expect(lineKeys([{ seq: 4, kind: "agent", text: "a" }])).toEqual(["s4"]);
    const a = { at: "2026-11-28T10:00:00Z", kind: "agent", text: "olá" };
    const b = { at: "2026-11-28T10:00:01Z", kind: "tool", text: "ls" };
    const c = { at: "2026-11-28T10:00:02Z", kind: "agent", text: "pronto" };
    const before = lineKeys([a, b]);
    const after = lineKeys([b, c]);
    expect(after[0]).toBe(before[1]);
    expect(new Set([...before, ...after]).size).toBe(3);
    expect(lineKeys([b, b])).toEqual([before[1], `${before[1]}#1`]);
  });
});

describe("activityItems", () => {
  test("junta chamadas de ferramenta seguidas num bloco e separa a fala do agent", () => {
    const items = activityItems([
      { seq: 1, kind: "agent", text: "Vou ler os arquivos." },
      { seq: 2, kind: "tool", text: "Read /a.ts" },
      { seq: 3, kind: "tool", text: "Bash cd app && pnpm test" },
      { seq: 4, kind: "agent", text: "Pronto." },
      { seq: 5, kind: "tool", text: "TodoWrite" },
    ]);
    expect(items.map((item) => item.kind)).toEqual(["line", "tools", "line", "tools"]);
    const tools = items[1]!;
    if (tools.kind !== "tools") throw new Error("bloco esperado");
    expect(tools.tools.map(({ name, detail }) => [name, detail])).toEqual([["Read", "/a.ts"], ["Bash", "cd app && pnpm test"]]);
    expect(tools.key).toBe("tools:s2");
    const lone = items[3]!;
    expect(lone.kind === "tools" && lone.tools[0]!.detail).toBe("");
  });
});

describe("byStart", () => {
  const item = (id: string, started_at: string | null) => ({ id, started_at });

  test("ordena por início, sem início no fim e empate pelo id", () => {
    const list = [
      item("c", null),
      item("b", "2026-11-28T10:05:00Z"),
      item("a", "2026-11-28T10:05:00Z"),
      item("d", "2026-11-28T09:00:00Z"),
    ];
    expect([...list].sort(byStart).map((i) => i.id)).toEqual(["d", "a", "b", "c"]);
  });

  test("a ordem não depende da atividade recente", () => {
    const quiet = { ...item("x", "2026-11-28T09:00:00Z"), last_event_at: "2026-11-28T09:01:00Z" };
    const busy = { ...item("y", "2026-11-28T10:00:00Z"), last_event_at: "2026-11-28T11:00:00Z" };
    expect([busy, quiet].sort(byStart).map((i) => i.id)).toEqual(["x", "y"]);
  });
});

test("identifica ações de ferramentas sem mostrar o script no resumo", () => {
  expect(toolAction("exec await eval(load(''))('pnpm vitest run')")).toBe("test");
  expect(toolAction("mcp__Claude_Browser__navigate http://localhost")).toBe("browser");
  expect(toolAction("wait")).toBe("wait");
  expect(toolAction("run_command cargo test")).toBe("test");
  expect(toolAction("Bash pnpm typecheck")).toBe("types");
  expect(toolDetail("apply_patch *** Update File: app/src/Dashboard.tsx")).toBe("Dashboard.tsx");
  expect(toolDetail("exec const data = {}")).toBe("");
  expect(toolDetail("ferramentaX argumento")).toBe("ferramentaX");
});
