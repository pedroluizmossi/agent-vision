import { QueryClient } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { SLOW_REFRESH_MS, invalidateSessions } from "@/lib/session-sync";

afterEach(() => vi.useRealTimers());

const invalidated = (spy: { mock: { calls: unknown[][] } }): string[] =>
  spy.mock.calls.map(([filters]) => JSON.stringify((filters as { queryKey: unknown[] }).queryKey));

test("o aviso relê a sessão e a raiz na hora e o uso agregado no máximo a cada 30 s", () => {
  vi.useFakeTimers();
  const qc = new QueryClient();
  const spy = vi.spyOn(qc, "invalidateQueries");

  invalidateSessions(qc, [{ agent: "claude_code", id: "filho", root: "pai" }]);
  const first = invalidated(spy);
  expect(first).toContain(JSON.stringify(["local-session-conversation", "claude_code", "filho"]));
  expect(first).toContain(JSON.stringify(["session-stat", "claude_code", "pai"]));
  expect(first).not.toContain(JSON.stringify(["local-session-conversation", "claude_code", "pai"]));
  expect(first).toContain(JSON.stringify(["usage"]));
  expect(first).toContain(JSON.stringify(["usage-history"]));

  // Avisos seguidos dentro da janela: a sessão relê, o uso espera o fim da janela, uma vez só.
  spy.mockClear();
  invalidateSessions(qc, [{ agent: "codex", id: "s1" }]);
  invalidateSessions(qc, [{ agent: "codex", id: "s1" }]);
  expect(invalidated(spy)).toContain(JSON.stringify(["local-session-conversation", "codex", "s1"]));
  expect(invalidated(spy)).not.toContain(JSON.stringify(["usage"]));
  vi.advanceTimersByTime(SLOW_REFRESH_MS);
  expect(invalidated(spy).filter((k) => k === JSON.stringify(["usage"]))).toHaveLength(1);
});
