import { expect, test } from "vitest";
import type { ClaudeAccount } from "@/api";
import { cacheWarm, modelSwitchRereads, taskCacheTtl } from "@/lib/prompt-cache";

const now = Date.parse("2026-12-05T12:00:00Z");
const ago = (minutes: number) => new Date(now - minutes * 60_000).toISOString();

const account = (name: string, primary: boolean, ttl: "5m" | "1h"): ClaudeAccount => ({
  name, path: `/home/u/.${name}`, login: "claude auth login", primary, detected: true, has_sessions: true, statusline: "none", cache_ttl_effective: ttl, cache_ttl_default: ttl,
});

test("o prazo é o da conta da tarefa ou, sem conta, o da principal", () => {
  const accounts = [account("claude", true, "1h"), account("claude-api", false, "5m")];
  expect(taskCacheTtl({ account: "claude-api" }, accounts)).toBe("5m");
  expect(taskCacheTtl({ account: null }, accounts)).toBe("1h");
  expect(taskCacheTtl({ account: "sumiu" }, accounts)).toBe("1h");
  expect(taskCacheTtl({ account: null }, undefined)).toBeNull();
});

test("o cache está quente com a tarefa rodando ou dentro do prazo desde o fim do último turno", () => {
  expect(cacheWarm({ status: "running", finished_at: null }, "5m", now)).toBe(true);
  expect(cacheWarm({ status: "completed", finished_at: ago(4) }, "5m", now)).toBe(true);
  expect(cacheWarm({ status: "completed", finished_at: ago(6) }, "5m", now)).toBe(false);
  expect(cacheWarm({ status: "completed", finished_at: ago(59) }, "1h", now)).toBe(true);
  expect(cacheWarm({ status: "completed", finished_at: ago(61) }, "1h", now)).toBe(false);
  // Sem o prazo conhecido, vale 1 hora; sem fim de turno, não há o que estar quente.
  expect(cacheWarm({ status: "completed", finished_at: ago(30) }, null, now)).toBe(true);
  expect(cacheWarm({ status: "queued", finished_at: null }, "1h", now)).toBe(false);
});

test("só avisa na troca para outro modelo de uma conversa do Claude Code com o cache quente", () => {
  const task = { agent: "claude_code" as const, session_id: "s", model: "sonnet", model_used: "claude-sonnet-5-5", status: "completed" as const, finished_at: ago(2) };
  expect(modelSwitchRereads(task, "opus", "5m", now)).toBe(true);
  expect(modelSwitchRereads(task, "", "5m", now)).toBe(true);
  // O mesmo modelo (o escolhido ou o que respondeu) não relê.
  expect(modelSwitchRereads(task, "sonnet", "5m", now)).toBe(false);
  expect(modelSwitchRereads(task, "claude-sonnet-5-5", "5m", now)).toBe(false);
  expect(modelSwitchRereads({ ...task, finished_at: ago(10) }, "opus", "5m", now)).toBe(false);
  expect(modelSwitchRereads({ ...task, agent: "codex" }, "opus", "5m", now)).toBe(false);
  // Sem conversa ainda (primeira mensagem), não há cache a perder.
  expect(modelSwitchRereads({ ...task, session_id: null }, "opus", "5m", now)).toBe(false);
});
