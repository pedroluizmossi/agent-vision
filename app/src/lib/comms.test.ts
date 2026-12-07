import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import type { AgentMessage, NodeRef } from "@/api";
import { contrast } from "@/test/contrast";
import {
  buildCommsTree,
  continuesPrevious,
  direction,
  initials,
  participantColor,
  participantNames,
  pendingReason,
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
