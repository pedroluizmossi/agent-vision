import { expect, test } from "vitest";
import { warmKey } from "@/lib/warm";

const task = { id: "t", agent: "claude_code" as const, status: "completed" as const, session_id: "s", finished_at: "2026-12-05T12:00:00Z" };

test("aquece a tarefa ociosa com sessão para todos os agents, uma vez por turno", () => {
  expect(warmKey(task)).toBe("t:2026-12-05T12:00:00Z");
  expect(warmKey({ ...task, agent: "agy" })).toBe("t:2026-12-05T12:00:00Z");
  expect(warmKey({ ...task, agent: "omp" })).toBe("t:2026-12-05T12:00:00Z");
  expect(warmKey({ ...task, agent: "codex" })).toBe("t:2026-12-05T12:00:00Z");
  // Outro turno acabou: a chave muda e o próximo digitar aquece de novo.
  expect(warmKey({ ...task, finished_at: "2026-12-05T12:05:00Z" })).not.toBe(warmKey(task));
});

test("não aquece tarefa rodando ou na fila, nem sem sessão", () => {
  expect(warmKey({ ...task, status: "running" })).toBeNull();
  expect(warmKey({ ...task, status: "queued" })).toBeNull();
  expect(warmKey({ ...task, session_id: null })).toBeNull();
});
