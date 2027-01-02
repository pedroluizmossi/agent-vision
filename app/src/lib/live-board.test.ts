import { expect, test } from "vitest";
import type { AgentMessage, CommsTree, Task } from "@/api";
import { DONE_KEY, foldDone, justFinished, liveAnswers, liveFlow, liveTalks, liveTeams } from "./live-board";

const NOW = Date.parse("2026-01-01T12:00:00Z");
const task = (id: string, over: Partial<Task> = {}): Task => ({
  id, status: "running", parent_id: null, root_id: null, created_at: "2026-01-01T11:00:00Z", started_at: "2026-01-01T11:00:00Z", finished_at: null, ...over,
}) as Task;

test("a equipe fica junta, com os netos embaixo de quem os chamou e sem o que é de um turno antigo", () => {
  const teams = liveTeams([
    task("avo"),
    task("pai", { parent_id: "avo", status: "completed", finished_at: "2026-01-01T11:30:00Z" }),
    task("neto", { parent_id: "pai" }),
    task("antigo", { parent_id: "avo", status: "completed", finished_at: "2026-01-01T10:00:00Z" }),
    task("travada", { status: "blocked" }),
    task("parada", { status: "completed", finished_at: "2026-01-01T11:50:00Z" }),
  ]);
  expect(teams.map((t) => [t.root.id, t.members.map((m) => [m.task.id, m.depth])])).toEqual([["avo", [["pai", 1], ["neto", 2]]]]);
});

test("precisa de você: a permissão de uma subtarefa entra, e a pergunta que ela fez a quem a delegou, não", () => {
  const list = [
    task("permissao", { parent_id: "x", waiting: "permission" }),
    task("ao-pai", { parent_id: "x", status: "completed", asking: true, summary: "Qual porta?", finished_at: "2026-01-01T11:59:00Z" }),
    task("ontem", { status: "completed", asking: true, summary: "Qual porta?", finished_at: "2025-12-30T11:00:00Z" }),
  ];
  expect(liveAnswers(list, NOW).map(({ task }) => task.id)).toEqual(["permissao"]);
});

test("terminou agora vale por uma hora, e só para o que não é subtarefa", () => {
  const done = (id: string, at: string, over: Partial<Task> = {}) => task(id, { status: "completed", finished_at: at, ...over });
  const list = [done("a", "2026-01-01T11:30:00Z"), done("b", "2026-01-01T11:50:00Z"), done("velha", "2026-01-01T10:30:00Z"), done("filha", "2026-01-01T11:55:00Z", { parent_id: "a" })];
  expect(justFinished(list, NOW, new Set()).map((t) => t.id)).toEqual(["b", "a"]);
});

test("o fluxo junta as equipes embaixo do usuário e os terminados de cada uma num cartão, até alguém abrir", () => {
  const done = [1, 2, 3, 4].map((n) => task(`f${n}`, { parent_id: "a", status: n === 4 ? "failed" : "completed", finished_at: "2026-01-01T11:30:00Z" }));
  const teams = liveTeams([task("a", { prompt: "a" }), task("ativo", { parent_id: "a", prompt: "x" }), ...done.map((d) => ({ ...d, prompt: "x" })), task("b", { prompt: "b" })]);
  const flow = (open: string[]) => liveFlow(teams, new Map(), { open: new Set(open), label: (ok, failed) => `${ok}/${failed}` }).cards.map((c) => [c.key, c.parent, c.note]);
  expect(flow([])).toEqual([
    ["user", null, undefined], ["task:a", "user", undefined], ["task:ativo", "task:a", undefined], [`${DONE_KEY}a`, "task:a", "3/1"], ["task:b", "user", undefined],
  ]);
  expect(flow(["a"])).toHaveLength(8);
});

test("o resumo dos terminados deixa à vista todos os que estão acima de quem ainda trabalha", () => {
  const done = (id: string, parent_id: string) => task(id, { parent_id, prompt: id, status: "completed", finished_at: "2026-01-01T11:30:00Z" });
  const teams = liveTeams([task("raiz", { prompt: "r" }), done("a", "raiz"), done("b", "a"), task("c", { parent_id: "b", prompt: "c" }), ...["w", "x", "y", "z"].map((id) => done(id, "raiz"))]);
  const fold = foldDone(teams[0].members, false);
  expect([fold.members.map((m) => m.task.id), fold.done.map((d) => d.id)]).toEqual([["a", "b", "c"], ["w", "x", "y", "z"]]);
  const { cards } = liveFlow(teams, new Map(), { open: new Set(), label: () => "" });
  expect(cards.find((card) => card.key === "task:b")?.parent).toBe("task:a");
});

test("a mensagem entre equipes liga os dois cartões uma vez só, com a direção, e não conta como do usuário", () => {
  const node = (id: string) => ({ kind: "task" as const, id });
  const message = (id: string, over: Partial<AgentMessage>): AgentMessage => ({
    id, from: null, from_name: null, to: null, to_name: null, body: "oi", content: "text", status: "read", confidence: "exact", handback: false,
    sent_at: `2026-01-01T11:0${id}:00Z`, delivered_at: null, read_at: null, ...over,
  });
  const tree = (id: string, messages: AgentMessage[]): CommsTree => ({ root: node(id), nodes: [{ node: node(id), parent: null, label: id, depth: 0 }], messages, truncated: false });
  const author = { kind: "assistant" as const, task: "chat", name: "Assistente", approved: true };
  // As duas árvores trazem a mesma mensagem.
  const sent = [2, 3].map((n) => message(`${n}`, { from: node("chat"), to: node("site"), tag: "instruction", author }));
  const trees = new Map([["chat", tree("chat", sent)], ["site", tree("site", [message("1", { to: node("site"), tag: "user" }), ...sent])]]);
  const folds = { open: new Set<string>(), label: () => "" };
  const teams = liveTeams([task("chat", { prompt: "c" }), task("site", { prompt: "s" })]);
  const flow = liveFlow(teams, trees, folds);
  expect(flow.talks.map((talk) => [talk.from, talk.to, talk.messages.length])).toEqual([["task:chat", "task:site", 2]]);
  const by = (key: string) => flow.cards.find((card) => card.key === key)!;
  expect([by("user").count, by("task:site").ask?.author?.name, by("task:site").rounds]).toEqual([1, "Assistente", 0]);

  // Só com os dois na tela; quem acabou de terminar ainda está nela.
  const alone = liveTeams([task("site", { prompt: "s" })]);
  expect(liveFlow(alone, trees, folds).talks).toEqual([]);
  expect(liveTalks([{ key: "task:site", parent: "user" }, { key: "task:chat", parent: null }], trees.values())).toHaveLength(1);
});
