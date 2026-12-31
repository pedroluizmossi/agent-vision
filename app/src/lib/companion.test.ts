import type { UIMessage } from "@tanstack/ai";
import { expect, test } from "vitest";
import { companionMood, companionTrail, groupTrail, mascotOf } from "@/lib/companion";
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

test("Um por CLI dá um mascote diferente a cada uma; escolhido um, ele vale para todas", () => {
  const agents = ["claude_code", "codex", "omp", "agy"] as const;
  expect(new Set(agents.map((agent) => mascotOf("cli", agent, {}))).size).toBe(agents.length);
  expect(agents.map((agent) => mascotOf("owl", agent, { codex: "fox" }))).toEqual(["owl", "owl", "owl", "owl"]);
  // O time do usuário troca só quem ele escolheu.
  expect(agents.map((agent) => mascotOf("cli", agent, { codex: "fox", agy: "bee" }))).toEqual(["cat", "fox", "owl", "bee"]);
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
