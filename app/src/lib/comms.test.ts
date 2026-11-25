import { expect, test } from "vitest";
import type { AgentMessage, NodeRef } from "@/api";
import { buildCommsTree, direction, pendingReason, sortMessages, stages, treeSize } from "./comms";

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
