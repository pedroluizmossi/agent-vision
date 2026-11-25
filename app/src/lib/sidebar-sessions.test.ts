import { expect, test } from "vitest";
import { recentSessions } from "@/lib/sidebar-sessions";

const s = (id: string, daysAgo: number) => ({ id, agent: "codex" as const, title: id, cwd: "/p", task_id: null, updated_at_ms: 100 * 86_400_000 - daysAgo * 86_400_000, archived: false });

test("esconde sessões antigas mas mantém a aberta", () => {
  const now = 100 * 86_400_000;
  const list = [s("nova", 1), s("velha", 40), s("aberta", 60)];
  expect(recentSessions(list, 0, now).hidden).toBe(0);
  const r = recentSessions(list, 30, now, { agent: "codex", id: "aberta" });
  expect(r.visible.map((x) => x.id)).toEqual(["nova", "aberta"]);
  expect(r.hidden).toBe(1);
});
