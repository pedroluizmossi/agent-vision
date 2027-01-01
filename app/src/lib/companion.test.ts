import type { UIMessage } from "@tanstack/ai";
import { expect, test } from "vitest";
import { companionMood, companionTrail, drawMascot, groupTrail, mascotOf } from "@/lib/companion";
import type { TurnStatus } from "@/lib/turn-status";

const tool = (name: string): TurnStatus => ({ kind: "tool", id: "c", message: "m", name, detail: "" });

test("o gesto segue o que o agent faz de verdade", () => {
  const running = (line: TurnStatus | null) => companionMood("running", line, false);
  expect(["Bash", "Edit", "Read", "Grep", "WebSearch", "Skill"].map((name) => running(tool(name))))
    .toEqual(["command", "writing", "reading", "reading", "reading", "working"]);
  expect(running({ kind: "permission" })).toBe("asking");
  expect(running({ kind: "background" })).toBe("background");
  expect(running({ kind: "thinking" })).toBe("thinking");
  expect(running(null)).toBe("working");
});

test("parado, ele descansa, a não ser que espere você ou tenha falhado", () => {
  expect(companionMood("completed", null, false)).toBe("resting");
  expect(companionMood("queued", null, false)).toBe("resting");
  expect(companionMood("cancelled", null, false)).toBe("resting");
  expect(companionMood("completed", null, true)).toBe("asking");
  expect(companionMood("failed", null, false)).toBe("failed");
});

test("Um por CLI usa o mascote escolhido de cada uma, e a coruja em quem não tem; escolhido um só, ele vale para todas", () => {
  const agents = ["claude_code", "codex", "omp", "agy"] as const;
  expect(agents.map((agent) => mascotOf("owl", agent, { codex: "pkg:fox-mascot/fox" }))).toEqual(["owl", "owl", "owl", "owl"]);
  expect(agents.map((agent) => mascotOf("cli", agent, { codex: "pkg:fox-mascot/fox", agy: "pkg:bee-mascot/bee" }))).toEqual(["owl", "pkg:fox-mascot/fox", "owl", "pkg:bee-mascot/bee"]);
});

test("o sorteio dá sempre o mesmo mascote à mesma conversa, e todos da lista aparecem", () => {
  const pool = ["owl", "pkg:cat-mascot/cat", "pkg:fox-mascot/fox"] as const;
  expect(drawMascot(pool, "conversa-1")).toBe(drawMascot(pool, "conversa-1"));
  const count = new Map<string, number>();
  for (let i = 0; i < 300; i++) { const mascot = drawMascot(pool, `conversa-${i}`); count.set(mascot, (count.get(mascot) ?? 0) + 1); }
  for (const mascot of pool) expect(count.get(mascot), mascot).toBeGreaterThan(60);
  // Só o horário do turno muda, no fim do texto: ainda assim ele troca.
  expect(new Set([0, 1, 2, 3, 4, 5, 6, 7].map((n) => drawMascot(pool, `t1 2026-12-01T00:0${n}:00.000Z`))).size).toBe(3);
  expect(drawMascot([], "x")).toBe("owl");
});

const at = (minute: number) => `2026-12-01T00:0${minute}:00.000Z`;
const user = { id: "u", role: "user", parts: [{ type: "text", content: "oi" }] } as UIMessage;
const answer = (id: string, minute: number, calls: [string, string, boolean?][], parents = {}) => ({
  id, role: "assistant",
  parts: calls.flatMap(([call, name, failed]) => [
    { type: "tool-call", id: call, name, input: {}, state: "input-complete" },
    { type: "tool-result", toolCallId: call, content: "", state: failed ? "error" : "complete" },
  ]),
  metadata: { parents, turn: { errors: [], technical: [], startedAt: at(minute), lastAt: at(minute), number: 1 } },
}) as unknown as UIMessage;

test("os blocos são as ferramentas deste turno, com o erro marcado e sem as dos subagentes", () => {
  const messages = [
    user, answer("a1", 1, [["velha", "Bash"]]),
    user, answer("a2", 3, [["c1", "Read"], ["c2", "Bash", true], ["filha", "Bash"]], { filha: "c1" }),
    // A mensagem que entrou no meio do turno não recomeça a fila.
    user, answer("a3", 4, [["c3", "Edit"]]),
  ];
  expect(companionTrail(messages, at(2))).toEqual([
    { id: "c1", kind: "read", failed: false }, { id: "c2", kind: "command", failed: true }, { id: "c3", kind: "edit", failed: false },
  ]);
  expect(companionTrail(messages, null).map((block) => block.id)).toEqual(["c3"]);
  expect(companionTrail([], at(2))).toEqual([]);
});

test("blocos seguidos iguais viram um, a falha fica à parte e o que passa do limite conta por ferramenta", () => {
  const trail = (kinds: string) => [...kinds].map((k, i) => ({
    id: `b${i}`, kind: k.toLowerCase() === "c" ? "command" as const : "read" as const, failed: k !== k.toLowerCase() }));
  // Maiúscula é falha: ela parte a sequência em duas, e duas falhas seguidas são um bloco só.
  expect(groupTrail(trail("ccCCcr"), 8)).toEqual({ hidden: 0, groups: [
    { id: "b0", kind: "command", failed: false, count: 2 }, { id: "b2", kind: "command", failed: true, count: 2 },
    { id: "b4", kind: "command", failed: false, count: 1 }, { id: "b5", kind: "read", failed: false, count: 1 },
  ] });
  // Dez iguais cabem num bloco: nada fica de fora.
  expect(groupTrail(trail("cccccccccc"), 2)).toMatchObject({ hidden: 0, groups: [{ count: 10 }] });
  // Os três grupos mais antigos somam cinco ferramentas.
  expect(groupTrail(trail("cccrCrrc"), 2)).toMatchObject({ hidden: 5, groups: [{ kind: "read", count: 2 }, { kind: "command", count: 1 }] });
  expect(groupTrail([], 8)).toEqual({ hidden: 0, groups: [] });
});
