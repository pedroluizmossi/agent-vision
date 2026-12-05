import { describe, expect, test } from "vitest";
import type { Task, TaskWorktree } from "@/api";
import { taskDefaults } from "@/test/fixtures";
import {
  CONVERSATION_META,
  coordinatorAutonomy,
  groupSubtasks,
  isProjectConversation,
  openConversations,
  subtaskGroup,
} from "./project-conversation";

const base: Task = { ...taskDefaults,
  id: "raiz",
  agent: "claude_code",
  prompt: "coordene",
  cwd: "/p",
  autonomy: "edit",
  status: "completed",
  created_at: "2026-12-01T00:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: null,
  session_id: "s",
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};

const child = (id: string, extra: Partial<Task>, minute = 1): Task =>
  ({ ...base, id, parent_id: "raiz", root_id: "raiz", created_at: `2026-12-01T00:0${minute}:00Z`, ...extra });

const worktree = (state: TaskWorktree["state"]): TaskWorktree =>
  ({ repo: "/p", name: "w", path: "/w", dir: "/w", branch: "av/w", base: "abc", commit: null, state });

describe("conversa do projeto", () => {
  test("reconhece a tarefa pela meta, só na raiz", () => {
    expect(isProjectConversation({ ...base, meta: { ...CONVERSATION_META } })).toBe(true);
    expect(isProjectConversation({ ...base, meta: { "av.conversation": "outra" } })).toBe(false);
    expect(isProjectConversation(base)).toBe(false);
    expect(isProjectConversation({ ...base, parent_id: "x", meta: { ...CONVERSATION_META } })).toBe(false);
  });

  test("abertas da mais recente para a mais antiga, sem as encerradas", () => {
    const meta = { ...CONVERSATION_META };
    const old = { ...base, id: "velha", meta, created_at: "2026-12-01T00:00:00Z" };
    const fresh = { ...base, id: "nova", meta, created_at: "2026-12-02T00:00:00Z" };
    const closed = { ...base, id: "fechada", meta, created_at: "2026-12-03T00:00:00Z", closed_at: "2026-12-03T01:00:00Z" };
    // Encerrar com o turno aberto só vale no fim: até lá a conversa continua.
    const closing = { ...base, id: "fechando", meta, status: "running" as const, created_at: "2026-12-04T00:00:00Z", closed_at: "2026-12-04T01:00:00Z" };
    const other = { ...base, id: "comum", created_at: "2026-12-05T00:00:00Z" };
    expect(openConversations([old, closed, other, fresh, closing]).map((t) => t.id)).toEqual(["fechando", "nova", "velha"]);
  });

  test("autonomia total do preset vira edição; sem preset, vale a padrão", () => {
    expect(coordinatorAutonomy({ autonomy: "full" }, "read_only")).toBe("edit");
    expect(coordinatorAutonomy({ autonomy: "ask" }, "edit")).toBe("ask");
    expect(coordinatorAutonomy(undefined, "full")).toBe("edit");
    expect(coordinatorAutonomy(undefined, "read_only")).toBe("read_only");
  });
});

describe("subtaskGroup", () => {
  test("sua vez: pergunta aberta, aprovação pendente, entrega retida e falha", () => {
    expect(subtaskGroup(child("a", { asking: true }))).toEqual({ group: "yours", reason: "question" });
    expect(subtaskGroup(child("b", { status: "running", waiting: "permission" }))).toEqual({ group: "yours", reason: "permission" });
    expect(subtaskGroup(child("c", { status: "blocked" }))).toEqual({ group: "yours", reason: "held" });
    expect(subtaskGroup(child("d", { status: "failed" }))).toEqual({ group: "yours", reason: "failed" });
  });

  test("em revisão é a worktree ativa esperando mesclar", () => {
    expect(subtaskGroup(child("a", { status: "review", worktree: worktree("active") })).group).toBe("review");
  });

  test("rodando inclui a fila e quem espera as próprias subtarefas", () => {
    expect(subtaskGroup(child("a", { status: "running" })).group).toBe("running");
    expect(subtaskGroup(child("b", { status: "queued", waiting: "slot" })).group).toBe("running");
    expect(subtaskGroup(child("c", { status: "waiting" })).group).toBe("running");
  });

  test("ociosa: concluiu sem ser encerrada", () => {
    expect(subtaskGroup(child("a", { status: "completed" })).group).toBe("idle");
  });

  test("encerrada: cancelada, encerrada pelo usuário ou com a worktree fechada, mesmo com pergunta", () => {
    expect(subtaskGroup(child("a", { status: "cancelled" })).group).toBe("closed");
    expect(subtaskGroup(child("b", { closed_at: "2026-12-01T02:00:00Z", asking: true })).group).toBe("closed");
    expect(subtaskGroup(child("c", { worktree: worktree("merged") })).group).toBe("closed");
    expect(subtaskGroup(child("d", { worktree: worktree("discarded"), status: "failed" })).group).toBe("closed");
    // O pedido de encerrar com o turno aberto ainda não encerra.
    expect(subtaskGroup(child("e", { status: "running", closed_at: "2026-12-01T02:00:00Z" })).group).toBe("running");
  });
});

describe("groupSubtasks", () => {
  test("agrupa filhas e netas na ordem dos grupos e da criação, sem a raiz nem outras árvores", () => {
    const neta = { ...child("neta", { status: "running" }, 5), parent_id: "b" };
    const tasks = [
      base,
      child("c", { status: "running" }, 3),
      child("b", { asking: true }, 2),
      neta,
      child("a", { status: "cancelled" }, 1),
      { ...child("fora", { status: "running" }), parent_id: "outra", root_id: "outra" },
    ];
    expect(groupSubtasks(tasks, "raiz").map(({ group, entries }) => [group, entries.map((e) => e.task.id)])).toEqual([
      ["yours", ["b"]],
      ["running", ["c", "neta"]],
      ["closed", ["a"]],
    ]);
    expect(groupSubtasks(tasks, "raiz")[0].entries[0].reason).toBe("question");
  });

  test("sem subtarefas, nenhum grupo", () => {
    expect(groupSubtasks([base], "raiz")).toEqual([]);
  });
});
