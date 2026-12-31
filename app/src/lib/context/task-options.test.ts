import { describe, expect, test } from "vitest";
import type { Project, Task } from "@/api";
import { taskDefaults } from "@/test/fixtures";
import { taskOptions } from "./task-options";

const makeProject = (id: string, path: string): Project => ({
  id,
  name: id,
  path,
  created_at: "2026-11-24T00:00:00Z",
});

const baseTask: Task = {
  ...taskDefaults,
  id: "task-0000",
  agent: "claude_code",
  prompt: "Investigar fila de mensagens",
  cwd: "/repo/app",
  autonomy: "read_only",
  status: "completed",
  created_at: "2026-11-24T12:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: 0,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};

const makeTask = (id: string, extra: Partial<Task> = {}): Task => ({
  ...baseTask,
  id,
  ...extra,
});

const projects: readonly Project[] = [
  makeProject("root", "/repo"),
  makeProject("app", "/repo/app"),
  makeProject("other", "/outro"),
];

describe("taskOptions", () => {
  test("mantém apenas o projeto mais específico, excluindo tarefa atual e subtarefas", () => {
    const tasks = [
      makeTask("t-app", { cwd: "/repo/app/src", prompt: "Ajustar seletor", created_at: "2026-11-24T12:05:00Z" }),
      makeTask("t-current", { cwd: "/repo/app", prompt: "Tarefa aberta", created_at: "2026-11-24T12:06:00Z" }),
      makeTask("t-sub", { cwd: "/repo/app", parent_id: "t-app", root_id: "t-app", prompt: "Subtarefa" }),
      makeTask("t-root", { cwd: "/repo/crates", prompt: "Tarefa da raiz", created_at: "2026-11-24T12:04:00Z" }),
      makeTask("t-other", { cwd: "/outro/src", prompt: "Outro projeto" }),
      makeTask("t-outside", { cwd: "/tmp/avulso", prompt: "Fora dos projetos" }),
      makeTask("c-app", { cwd: "/repo/app", chat: true, prompt: "Dúvida sobre cache", created_at: "2026-11-24T12:03:00Z" }),
    ];

    expect(taskOptions(tasks, projects, "app", "t-current", "")).toEqual([
      { id: "t-app", label: "Ajustar seletor", chat: false },
      { id: "c-app", label: "Dúvida sobre cache", chat: true },
    ]);

    // Tarefas dentro de `/repo/app` pertencem ao subprojeto mais específico, não à raiz `/repo`.
    expect(taskOptions(tasks, projects, "root", undefined, "")).toEqual([
      { id: "t-root", label: "Tarefa da raiz", chat: false },
    ]);

    expect(taskOptions(tasks, projects, "", undefined, "")).toEqual([]);
  });

  test("acha sem acento e com as palavras fora de ordem", () => {
    const tasks = [makeTask("t-1", { prompt: "Investigar a migração\nno banco novo" }), makeTask("t-2", { prompt: "banco" })];
    expect(taskOptions(tasks, projects, "app", undefined, "banco migracao").map((o) => o.id)).toEqual(["t-1"]);
  });

  test("prefere o título da tarefa e usa a primeira linha do prompt como fallback", () => {
    const tasks = [
      makeTask("t-named", {
        title: "  Corrigir login  ",
        prompt: "Primeira linha do pedido\nSegunda linha",
        created_at: "2026-11-24T12:04:00Z",
      }),
      makeTask("t-blank-title", {
        title: "   ",
        prompt: "\n\n  Primeira linha útil  \r\nSegunda linha",
        created_at: "2026-11-24T12:03:00Z",
      }),
      makeTask("t-prompt", {
        prompt: "Refatorar parser\nTratar casos de borda",
        created_at: "2026-11-24T12:02:00Z",
      }),
      makeTask("abcdef12-9999", {
        prompt: "   ",
        created_at: "2026-11-24T12:01:00Z",
      }),
    ];

    expect(taskOptions(tasks, projects, "app", undefined, "")).toEqual([
      { id: "t-named", label: "Corrigir login", chat: false },
      { id: "t-blank-title", label: "Primeira linha útil", chat: false },
      { id: "t-prompt", label: "Refatorar parser", chat: false },
      { id: "abcdef12-9999", label: "abcdef12", chat: false },
    ]);
  });

  test("busca por texto (título ou prompt) ou prefixo do id sem diferenciar caixa", () => {
    const tasks = [
      makeTask("d680d2e3-1111", {
        title: "Revisão do Auth",
        prompt: "Checar token expirado no middleware",
        created_at: "2026-11-24T12:03:00Z",
      }),
      makeTask("9988aabb-2222", {
        prompt: "Ajustar layout do cabeçalho\nAlinhar ícone",
        created_at: "2026-11-24T12:02:00Z",
      }),
      makeTask("cc445566-d680", {
        chat: true,
        prompt: "Explicar fila de tarefas",
        created_at: "2026-11-24T12:01:00Z",
      }),
    ];

    // Texto no título
    expect(taskOptions(tasks, projects, "app", undefined, "  AUTH ").map((o) => o.id)).toEqual(["d680d2e3-1111"]);
    // Texto no prompt (mesmo quando há título ou na segunda linha)
    expect(taskOptions(tasks, projects, "app", undefined, "middleware").map((o) => o.id)).toEqual(["d680d2e3-1111"]);
    expect(taskOptions(tasks, projects, "app", undefined, "alinhar").map((o) => o.id)).toEqual(["9988aabb-2222"]);
    // Prefixo de id (não casa trecho no meio do id)
    expect(taskOptions(tasks, projects, "app", undefined, "D680D2").map((o) => o.id)).toEqual(["d680d2e3-1111"]);
    expect(taskOptions(tasks, projects, "app", undefined, "1111")).toEqual([]);
  });

  test("ordena recentes primeiro e limita no máximo 8 de cada tipo (chat e tarefa) sem mutar a entrada", () => {
    const tasks: Task[] = [];
    // 10 tarefas mais novas que os 10 chats, inseridas fora de ordem.
    for (let i = 1; i <= 10; i++) {
      tasks.push(
        makeTask(`chat-${String(i).padStart(2, "0")}`, {
          chat: true,
          prompt: `Conversa ${i}`,
          created_at: `2026-11-24T10:${String(i).padStart(2, "0")}:00Z`,
        }),
      );
      tasks.push(
        makeTask(`task-${String(i).padStart(2, "0")}`, {
          chat: false,
          prompt: `Tarefa ${i}`,
          created_at: `2026-11-24T11:${String(i).padStart(2, "0")}:00Z`,
        }),
      );
    }
    const snapshot = tasks.map((t) => t.id);

    const options = taskOptions(tasks, projects, "app", undefined, "");
    const onlyTasks = options.filter((o) => !o.chat);
    const onlyChats = options.filter((o) => o.chat);

    const suffixes = ["10", "09", "08", "07", "06", "05", "04", "03"];
    expect(onlyTasks.map(o => o.id)).toEqual(suffixes.map(id => "task-" + id));
    expect(onlyChats.map(o => o.id)).toEqual(suffixes.map(id => "chat-" + id));
    // Ordem global também é recentes primeiro (todas as 8 tarefas de 11:xx antes dos 8 chats de 10:xx).
    expect(options.map((o) => o.id)).toEqual([...onlyTasks.map((o) => o.id), ...onlyChats.map((o) => o.id)]);
    // A busca filtra antes do limite de 8, então um item antigo que casa ainda aparece.
    expect(taskOptions(tasks, projects, "app", undefined, "Conversa 1").map((o) => o.id)).toEqual(["chat-10", "chat-01"]);
    // Não muta o array de entrada.
    expect(tasks.map((t) => t.id)).toEqual(snapshot);
  });

  test("suporta caminhos do Windows via projectOf e deduplica ids repetidos mantendo o mais recente", () => {
    const winProjects: readonly Project[] = [
      makeProject("eu", String.raw`C:\Users\eu`),
      makeProject("win-app", String.raw`C:\Users\eu\Projetos\app`),
    ];
    const tasks = [
      makeTask("dup-1", {
        cwd: String.raw`c:\users\EU\projetos\APP\src`,
        title: "Versão antiga",
        created_at: "2026-11-24T12:00:00Z",
      }),
      makeTask("dup-1", {
        cwd: "C:/Users/eu/Projetos/app",
        title: "Versão nova",
        created_at: "2026-11-24T12:05:00Z",
      }),
      makeTask("win-parent", {
        cwd: String.raw`C:\Users\eu\Projetos\apple`,
        title: "No projeto pai",
        created_at: "2026-11-24T12:06:00Z",
      }),
    ];

    expect(taskOptions(tasks, winProjects, "win-app", undefined, "")).toEqual([
      { id: "dup-1", label: "Versão nova", chat: false },
    ]);
  });
});
