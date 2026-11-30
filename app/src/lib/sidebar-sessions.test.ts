import { expect, test } from "vitest";
import type { ActiveSession, SessionStats } from "@/api";
import { backgroundCount, countPhases, livePhase, liveSessions, modelLabel, recentSessions, sessionCard, sessionSubagents, sortSessions } from "@/lib/sidebar-sessions";
import { activeSessionDefaults } from "@/test/fixtures";

const s = (id: string, daysAgo: number) => ({ id, agent: "codex" as const, title: id, cwd: "/p", task_id: null, updated_at_ms: 100 * 86_400_000 - daysAgo * 86_400_000, archived: false });

test("esconde sessões antigas mas mantém a aberta", () => {
  const now = 100 * 86_400_000;
  const list = [s("nova", 1), s("velha", 40), s("aberta", 60)];
  expect(recentSessions(list, 0, now).hidden).toBe(0);
  const r = recentSessions(list, 30, now, { agent: "codex", id: "aberta" });
  expect(r.visible.map((x) => x.id)).toEqual(["nova", "aberta"]);
  expect(r.hidden).toBe(1);
});

const active = (id: string, extra: Partial<ActiveSession> = {}): ActiveSession => ({
  ...activeSessionDefaults, agent: "codex", id, cwd: "/p", title: id, last_event_at: "2026-11-29T10:00:00Z", ...extra,
});
const stats: SessionStats = {
  agent: "codex", id: "r", models: ["gpt-6", "gpt-5"], tokens: { input: 10, output: 5 }, cost_usd: null, cost_estimated: false,
  api_equivalent_usd: null, plan: null, messages: 7, tool_calls: 3, tool_errors: 1, first_at: null, last_at: null,
};

test("só o estado do hook vale: sem phase ou encerrada, a sessão não é viva", () => {
  expect(livePhase(undefined)).toBeNull();
  expect(livePhase(active("a"))).toBeNull();
  expect(livePhase(active("a", { phase: "ended" }))).toBeNull();
  expect(livePhase(active("a", { phase: "running" }))).toBe("running");
  expect(livePhase(active("a", { phase: "waiting" }))).toBe("waiting");
});

test("rodando, depois aguardando, depois as demais por data; entre as vivas vale o início", () => {
  const list = [s("velha", 9), s("nova", 0), s("w", 40), s("r1", 30), s("r2", 20), s("e", 1)];
  const live = liveSessions([
    active("w", { phase: "waiting" }), active("e", { phase: "ended" }),
    active("r1", { phase: "running", started_at: "2026-11-29T09:00:00Z" }),
    active("r2", { phase: "running", started_at: "2026-11-29T08:00:00Z" }),
  ]);
  expect(sortSessions(list, live).map((x) => x.id)).toEqual(["r1", "r2", "w", "nova", "e", "velha"]);
  expect(countPhases(list, live)).toEqual({ running: 2, background: 0, waiting: 1 });
  expect(recentSessions(list, 7, 100 * 86_400_000, undefined, live).visible.map((x) => x.id)).toEqual(["nova", "w", "r1", "r2", "e"]);
});

test("cada modo mostra a sua parte do cartão", () => {
  const running = active("r", {
    phase: "running", recent: [{ kind: "tool", text: "Bash: pnpm test", at: null }],
    children: [{ id: "c", title: null, last_event_at: "2026-11-29T10:00:00Z", model: null, started_at: null, recent: [] }],
  });
  expect(sessionCard("full", running, stats)).toEqual({ phase: "running", model: "gpt-6", messages: 7, action: "Bash: pnpm test", stats });
  expect(sessionCard("full", { ...running, phase: "waiting" }, stats)).toMatchObject({ phase: "waiting", action: null });
  expect(sessionCard("full", { ...running, phase: null }, undefined)).toEqual({ phase: null, model: null, messages: null, action: null, stats: null });
  expect(sessionCard("state", running, stats)).toEqual({ phase: "running", model: null, messages: null, action: null, stats: null });
  expect(sessionCard("compact", running, stats)).toEqual({ phase: null, model: null, messages: null, action: null, stats: null });
});

test("os subagents aparecem só no modo tudo e com a sessão rodando, na ordem do início", () => {
  const child = (id: string, started_at: string) => ({ id, title: null, last_event_at: "2026-11-29T10:00:00Z", model: null, started_at, recent: [] });
  const running = active("r", { phase: "running", children: [child("novo", "2026-11-29T09:00:00Z"), child("antigo", "2026-11-29T08:00:00Z")] });
  expect(sessionSubagents("full", running).map((c) => c.id)).toEqual(["antigo", "novo"]);
  expect(sessionSubagents("state", running)).toEqual([]);
  expect(sessionSubagents("compact", running)).toEqual([]);
  expect(sessionSubagents("full", { ...running, phase: "waiting" })).toEqual([]);
  expect(sessionSubagents("full", undefined)).toEqual([]);
});

test("o rótulo do modelo vem do catálogo, do id do Claude ou do próprio id", () => {
  expect(modelLabel("gpt-6.2-sol", [{ id: "gpt-6.2-sol", name: "GPT-6.2-Sol" }])).toBe("GPT-6.2-Sol");
  expect(modelLabel("claude-opus-5-5")).toBe("Opus 5.5");
  expect(modelLabel("claude-haiku-4-5-20251001")).toBe("Haiku 4.5");
  expect(modelLabel("claude-sonnet-5")).toBe("Sonnet 5");
  expect(modelLabel("claude-sonnet-4-20250514")).toBe("Sonnet 4");
  expect(modelLabel("anthropic/claude-fable-5-2")).toBe("Fable 5.2");
  expect(modelLabel("zai/glm-5.3")).toBe("glm-5.3");
});

test("em segundo plano fica entre rodando e aguardando, conta à parte e mostra os subagents", () => {
  const child = { id: "c", title: null, last_event_at: "2026-11-29T10:00:00Z", model: null, started_at: null, recent: [] };
  const bg = active("b", { phase: "background", background_subagents: 2, children: [child], recent: [{ kind: "tool", text: "Agent", at: null }] });
  const list = [s("nova", 0), s("w", 2), s("b", 40), s("r", 50)];
  const live = liveSessions([bg, active("w", { phase: "waiting" }), active("r", { phase: "running" })]);
  expect(livePhase(bg)).toBe("background");
  expect(sortSessions(list, live).map((x) => x.id)).toEqual(["r", "b", "w", "nova"]);
  expect(countPhases(list, live)).toEqual({ running: 1, background: 1, waiting: 1 });
  expect(recentSessions(list, 7, 100 * 86_400_000, undefined, live).visible.map((x) => x.id)).toContain("b");
  expect(sessionSubagents("full", bg).map((c) => c.id)).toEqual(["c"]);
  expect(sessionSubagents("state", bg)).toEqual([]);
  expect(sessionCard("full", bg, undefined)).toMatchObject({ phase: "background", action: null });
  expect(sessionCard("state", bg, undefined).phase).toBe("background");
  expect(sessionCard("compact", bg, undefined).phase).toBeNull();
  expect(backgroundCount(bg)).toBe(2);
  expect(backgroundCount(active("b", { phase: "background" }))).toBe(1);
});
