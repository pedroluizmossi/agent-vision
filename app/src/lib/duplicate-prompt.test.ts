import { expect, test } from "vitest";
import type { Task } from "@/api";
import { findDuplicate, normalizePrompt, similarPrompts } from "@/lib/duplicate-prompt";
import { taskDefaults } from "@/test/fixtures";

const NOW = Date.parse("2026-11-24T12:00:00Z");
const inProject = (cwd: string) => cwd.startsWith("/home/dev/projeto");

function task(extra: Partial<Task> = {}): Task {
  return { ...taskDefaults,
    id: "t1",
    agent: "claude_code",
    prompt: "Corrigir o login",
    cwd: "/home/dev/projeto",
    role: null,
    model: null,
    autonomy: "full",
    status: "running",
    created_at: "2026-11-24T11:00:00Z",
    started_at: "2026-11-24T11:00:00Z",
    finished_at: null,
    exit_code: null,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
    ...extra,
  };
}

test("normaliza espaços, maiúsculas e acentos", () => {
  expect(normalizePrompt("  Corrigir   a  Paginação\n")).toBe("corrigir a paginacao");
});

test("parecido: igual depois de normalizar, ou um contém o outro com 30+ caracteres", () => {
  expect(similarPrompts("Corrigir o LOGIN", "corrigir  o login")).toBe(true);
  expect(similarPrompts("login", "Corrigir o login")).toBe(false);
  const long = "Corrigir a paginação da lista de tarefas";
  expect(similarPrompts(long, `${long} e escrever os testes`)).toBe(true);
  expect(similarPrompts("", "")).toBe(false);
});

test("acha tarefa rodando, na fila ou concluída há menos de 24 h no mesmo projeto", () => {
  expect(findDuplicate("corrigir o login", [task()], inProject, NOW)?.id).toBe("t1");
  expect(findDuplicate("corrigir o login", [task({ status: "queued" })], inProject, NOW)?.id).toBe("t1");
  expect(findDuplicate("corrigir o login", [task({ status: "completed", finished_at: "2026-11-24T08:00:00Z" })], inProject, NOW)?.id).toBe("t1");
});

test("ignora outro projeto, subtarefas, falhas e concluídas antigas", () => {
  const tasks = [
    task({ id: "a", cwd: "/home/dev/outro" }),
    task({ id: "b", parent_id: "pai" }),
    task({ id: "c", status: "failed" }),
    task({ id: "d", status: "completed", finished_at: "2026-11-22T08:00:00Z" }),
  ];
  expect(findDuplicate("corrigir o login", tasks, inProject, NOW)).toBeNull();
  expect(findDuplicate("   ", [task()], inProject, NOW)).toBeNull();
});

test("prefere a que está rodando", () => {
  const tasks = [
    task({ id: "feita", status: "completed", finished_at: "2026-11-24T11:30:00Z" }),
    task({ id: "fila", status: "queued" }),
    task({ id: "roda" }),
  ];
  expect(findDuplicate("Corrigir o login", tasks, inProject, NOW)?.id).toBe("roda");
});

test("acha a tarefa isolada pela pasta de origem, não pela worktree", () => {
  const isolated = task({ cwd: "/dados/worktrees/abc", origin_dir: "/home/dev/projeto" });
  expect(findDuplicate("corrigir o login", [isolated], inProject, NOW)?.id).toBe("t1");
});
