import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import { QueryClient } from "@tanstack/react-query";
import type { AgentMessage, NodeRef } from "@/api";
import { contrast } from "@/test/contrast";
import {
  buildCommsTree,
  commsFlow,
  commsLanes,
  commsTeams,
  filterByAgents,
  continuesPrevious,
  direction,
  initials,
  messageLine,
  participantColor,
  participantNames,
  pendingReason,
  refreshComms,
  sortMessages,
  stages,
  treeSize,
} from "./comms";

const s = (id: string): NodeRef => ({ kind: "session", agent: "codex", id });
const msg = (over: Partial<AgentMessage>): AgentMessage => ({
  id: "m", from: null, from_name: null, to: null, to_name: null, body: null, content: "text", status: "sent",
  confidence: "exact", handback: false, sent_at: null, delivered_at: null, read_at: null, ...over,
});

test("monta a árvore aninhada, conta mensagens por nó e pendura órfãos na raiz", () => {
  const root = buildCommsTree({
    root: s("a"),
    nodes: [
      { node: s("a"), parent: null, label: null, depth: 0 },
      { node: s("b"), parent: s("a"), label: "b", depth: 1 },
      { node: s("c"), parent: s("b"), label: "c", depth: 2 },
      { node: s("d"), parent: s("sumido"), label: "d", depth: 3 },
    ],
    messages: [msg({ id: "1", from: s("a"), to: s("b") }), msg({ id: "2", from: s("b"), to: s("c") })],
    truncated: true,
  })!;
  expect(treeSize(root)).toBe(4);
  expect(root.children.map((c) => c.label)).toEqual(["b", "d"]);
  expect(root.children[0].children[0].label).toBe("c");
  expect([root.messages, root.children[0].messages, root.children[0].children[0].messages]).toEqual([1, 2, 1]);
});

test("direção, etapas, pendência e ordem das mensagens", () => {
  const m = msg({ from: s("a"), to: s("b"), status: "delivered", sent_at: "2026-01-01T00:00:00Z", delivered_at: "2026-01-01T00:01:00Z" });
  expect(direction(m, s("a"))).toBe("sent");
  expect(direction(m, s("b"))).toBe("received");
  expect(direction(m, s("c"))).toBe("other");
  expect(stages(m).map((x) => x.reached)).toEqual([true, true, false]);
  expect(pendingReason(m)).toBe("unread");
  expect(pendingReason({ ...m, status: "read", read_at: "2026-01-01T00:02:00Z" })).toBeNull();
  expect(pendingReason({ ...m, status: "failed" })).toBe("failed");
  expect(pendingReason({ ...m, status: "sent" })).toBe("undelivered");
  const later = msg({ id: "z", delivered_at: "2026-01-01T00:00:30Z" });
  expect(sortMessages([m, later]).map((x) => x.id)).toEqual(["m", "z"]);
});

describe("chat em grupo", () => {
  const at = (iso: string, over: Partial<AgentMessage> = {}): AgentMessage => ({
    id: iso, from: s("a"), from_name: null, to: s("b"), to_name: null, body: "oi", content: "text",
    status: "read", confidence: "exact", handback: false, sent_at: iso, delivered_at: null, read_at: null, ...over,
  });

  test("nomes curtos vêm do que as mensagens dizem", () => {
    const names = participantNames([at("2026-11-25T03:35:49Z", { from_name: "delta", to_name: "epsilon" })]);
    expect(names.get("session:codex:a")).toBe("delta");
    expect(names.get("session:codex:b")).toBe("epsilon");
  });

  test("cada participante tem sempre a mesma cor, e participantes diferentes cores diferentes", () => {
    expect(participantColor("session:codex:a")).toBe(participantColor("session:codex:a"));
    expect(participantColor("session:codex:a")).not.toBe(participantColor("session:codex:b"));
  });

  test("iniciais do avatar", () => {
    expect(initials("team-lead")).toBe("TL");
    expect(initials("delta")).toBe("DE");
    expect(initials("")).toBe("?");
  });

  test("mensagens seguidas do mesmo remetente para o mesmo destino ficam juntas", () => {
    const first = at("2026-11-25T03:35:49Z");
    expect(continuesPrevious(first, at("2026-11-25T03:36:30Z"))).toBe(true);
    expect(continuesPrevious(first, at("2026-11-25T03:45:00Z"))).toBe(false);
    expect(continuesPrevious(first, at("2026-11-25T03:36:00Z", { to: s("c") }))).toBe(false);
    expect(continuesPrevious(undefined, first)).toBe(false);
  });
});

test("as iniciais do avatar têm contraste em toda a roda de cores", () => {
  const ink = readFileSync("src/index.css", "utf8").match(/--av-on-chat:\s*(oklch\([^)]+\));/)![1]!;
  const colors = new Set(Array.from({ length: 3000 }, (_, i) => participantColor(`agent-${i}`)));
  expect(colors.size).toBeGreaterThanOrEqual(360);
  expect(contrast("oklch(1 0 0)", "oklch(0 0 0)")).toBeCloseTo(21, 3);
  for (const color of colors) expect(contrast(ink, color)).toBeGreaterThanOrEqual(4.5);
});

test("ordena pela data, com e sem fração de segundo", () => {
  const whole = msg({ id: "a", sent_at: "2026-12-01T10:00:00Z" });
  const fraction = msg({ id: "b", sent_at: "2026-12-01T10:00:00.700Z" });
  expect(sortMessages([fraction, whole]).map((x) => x.id)).toEqual(["a", "b"]);
});

test("as raias seguem a ordem em que cada agent aparece e marcam o silêncio longo", () => {
  const { lanes, rows } = commsLanes([
    msg({ id: "1", from: s("pai"), to: s("a"), sent_at: "2026-01-01T00:00:00Z" }),
    msg({ id: "2", from: s("a"), to: s("b"), sent_at: "2026-01-01T00:00:05Z" }),
    msg({ id: "3", from: s("b"), to: null, to_name: "fora", sent_at: "2026-01-01T00:02:05Z" }),
  ]);
  expect(lanes.map((l) => l.key)).toEqual(["session:codex:pai", "session:codex:a", "session:codex:b", "name:fora"]);
  expect(rows.map((r) => [r.from, r.to, r.gap])).toEqual([[0, 1, null], [1, 2, null], [2, 3, 120_000]]);
});

test("a linha da seta tira o Markdown e encurta os hashes", () => {
  expect(messageLine("\n**Ganhei por 2 x 0.**\n\n- Rodada 1")).toBe("Ganhei por 2 x 0.");
  expect(messageLine("R2 LACRE 79893d5370edc7faf888294d4caf89a30ed7628a3b10ac61755f40d7de9f2084")).toBe("R2 LACRE 79893d…");
  expect(messageLine("## Corrige a issue #12 em `src/*.ts` com *cuidado*")).toBe("Corrige a issue #12 em src/*.ts com cuidado");
  expect(messageLine("Programa em C# e C++")).toBe("Programa em C# e C++");
});

test("com avô, pais e filhos, as raias seguem a árvore e cada pai forma uma equipe", () => {
  const node = (id: string, parent: string | null, depth: number) => ({ node: s(id), parent: parent ? s(parent) : null, label: null, depth });
  const root = buildCommsTree({
    root: s("avo"), messages: [], truncated: false,
    nodes: [node("avo", null, 0), node("p1", "avo", 1), node("p2", "avo", 1), node("f1", "p1", 2), node("f2", "p1", 2), node("f3", "p2", 2)],
  });
  const { order, teams } = commsTeams(root);
  const k = (id: string) => `session:codex:${id}`;
  expect(teams).toEqual([{ lead: k("p1"), members: [k("f1"), k("f2")] }, { lead: k("p2"), members: [k("f3")] }]);
  const { lanes, rows } = commsLanes([
    msg({ id: "1", from: s("avo"), to: s("p2") }),
    msg({ id: "2", from: s("p2"), to: s("f3") }),
    msg({ id: "3", from: s("p1"), to: s("f1") }),
    msg({ id: "4", tag: "user", to: s("avo") }),
  ], order);
  expect(lanes.map((l) => l.key)).toEqual(["user", k("avo"), k("p1"), k("f1"), k("p2"), k("f3")]);
  expect(rows.map((r) => [r.from, r.to])).toEqual([[1, 4], [4, 5], [2, 3], [0, 1]]);
});

test("o fluxo junta o pedido e a entrega de cada agent e separa a conversa entre irmãos", () => {
  const node = (id: string, parent: string | null, depth: number) => ({ node: s(id), parent: parent ? s(parent) : null, label: null, depth });
  const root = buildCommsTree({ root: s("pai"), messages: [], truncated: false, nodes: [node("pai", null, 0), node("b", "pai", 1), node("a", "pai", 1)] });
  const { cards, talks } = commsFlow(root, [
    msg({ id: "1", tag: "user", to: s("pai") }),
    msg({ id: "2", tag: "instruction", from: s("pai"), to: s("a") }),
    msg({ id: "3", tag: "instruction", from: s("pai"), to: s("b") }),
    msg({ id: "4", tag: "notice", from: s("a"), to: s("b") }),
    msg({ id: "5", tag: "notice", from: s("b"), to: s("a") }),
    msg({ id: "6", handback: true, from: s("a"), to: s("pai") }),
    msg({ id: "7", tag: "instruction", from: s("pai"), to: s("a") }),
  ]);
  const k = (id: string) => `session:codex:${id}`;
  expect(cards.map((c) => [c.key, c.depth, c.ask?.id, c.answer?.id])).toEqual([
    ["user", 0, undefined, undefined],
    [k("pai"), 1, "1", undefined],
    // Pedido novo: a entrega do anterior já não responde a ele.
    [k("a"), 2, "7", undefined],
    [k("b"), 2, "3", undefined],
  ]);
  expect(talks.map((talk) => [talk.from, talk.to, talk.messages.length])).toEqual([[k("a"), k("b"), 2]]);
});

test("o filtro mostra tudo de um agent, ou só o que os marcados trocaram", () => {
  const list = [
    msg({ id: "1", tag: "user", to: s("a") }),
    msg({ id: "2", from: s("a"), to: s("b") }),
    msg({ id: "3", from: s("b"), to: s("c") }),
  ];
  const ids = (...keys: string[]) => filterByAgents(list, new Set(keys)).map((m) => m.id);
  const k = (id: string) => `session:codex:${id}`;
  expect([ids(), ids(k("b")), ids(k("a"), k("b")), ids("user", k("a")), ids(k("a"), k("c"))]).toEqual([["1", "2", "3"], ["2", "3"], ["2"], ["1"], []]);
});

test("no fluxo, quem escreveu de outra árvore fica no topo, ligado pela conversa de lado, e não embaixo de quem recebeu", () => {
  const root = buildCommsTree({ root: s("site"), messages: [], truncated: false, nodes: [{ node: s("site"), parent: null, label: null, depth: 0 }] });
  const { cards, talks } = commsFlow(root, [
    msg({ id: "1", tag: "user", to: s("site") }),
    msg({ id: "2", tag: "instruction", from: s("chat"), from_name: "Assistente", to: s("site"), author: { kind: "assistant", task: "chat", name: "Assistente", approved: true } }),
  ]);
  const k = (id: string) => `session:codex:${id}`;
  expect(cards.map((c) => [c.key, c.parent, c.name, c.ask?.id, c.rounds])).toEqual([
    ["user", null, null, undefined, 0], [k("site"), "user", null, "2", 0], [k("chat"), null, "Assistente", undefined, 0],
  ]);
  expect(talks.map((talk) => [talk.from, talk.to])).toEqual([[k("chat"), k("site")]]);
});

test("uma mensagem só refaz as árvores em que está quem a recebeu ou quem a escreveu", async () => {
  const qc = new QueryClient();
  const tree = (id: string) => ({ root: { kind: "task", id }, nodes: [{ node: { kind: "task", id }, parent: null, label: null, depth: 0 }], messages: [], truncated: false });
  for (const id of ["a", "b", "c"]) qc.setQueryData(["comms", "tree", `task:${id}`], tree(id));
  await refreshComms(qc, ["a", "b"]);
  expect(["a", "b", "c"].map((id) => qc.getQueryState(["comms", "tree", `task:${id}`])!.isInvalidated)).toEqual([true, true, false]);
});
