import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Project, type Task } from "@/api";
import { TASK_PAGE } from "@/lib/daemon";
import { createAppRouter } from "@/router";

const project: Project = { id: "p1", name: "app", path: "/home/dev/app", created_at: "2026-11-24T00:00:00Z" };

function makeTask(i: number): Task {
  return {
    id: `t${String(i).padStart(3, "0")}`,
    agent: "claude_code",
    prompt: `tarefa ${i}`,
    cwd: project.path,
    role: `função ${i}`,
    model: null,
    autonomy: "edit",
    status: "completed",
    created_at: new Date(Date.UTC(2026, 10, 24, 0, 0, 0) - i * 1000).toISOString(),
    started_at: null,
    finished_at: null,
    exit_code: 0,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
  };
}

let approve = false;
const agent = createAgent({ allow: (step) => !step.confirm || approve });

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  approve = false;
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0 });
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp(path = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

test("sem projetos, não lê sessões nem deixa delegar até o usuário adicionar um", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  const projects = vi.spyOn(api, "projects").mockResolvedValue([]);
  const add = vi.spyOn(api, "addProject").mockImplementation(async (path) => {
    if (path === "/nao/existe") throw new ApiError("diretório não existe: /nao/existe", 400);
    projects.mockResolvedValue([project]);
    return project;
  });
  const invoke = vi.fn();
  vi.stubGlobal("__TAURI__", { core: { invoke } });
  renderApp();

  await screen.findByRole("heading", { name: "Adicione seu primeiro projeto" });
  await screen.findByText("conectado");
  expect(screen.getByRole("button", { name: /Delegar tarefa/ })).toHaveProperty("disabled", true);
  expect(invoke).not.toHaveBeenCalled();

  await act(async () => {
    const opened = await agent.act({ steps: [{ ref: "Adicionar projeto", action: "press" }] });
    expect(opened.ok, opened.error?.message).toBe(true);
  });
  const dialog = within(await screen.findByRole("dialog", { name: "Adicionar projeto" }));
  expect(dialog.getByRole("button", { name: /Escolher pasta/ })).toBeTruthy();
  for (const path of ["/nao/existe", project.path]) {
    for (const step of [
      { ref: "Diretório do projeto", action: "setValue", args: [path] },
      { ref: "Salvar projeto", action: "press" },
    ] satisfies Parameters<typeof agent.act>[0]["steps"]) {
      await act(async () => {
        const result = await agent.act({ steps: [step] });
        expect(result.ok, result.error?.message).toBe(true);
      });
    }
    if (path === "/nao/existe") expect(await dialog.findByText(/diretório não existe/)).toBeTruthy();
  }
  expect(add).toHaveBeenLastCalledWith(project.path);
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Adicionar projeto" })).toBeNull());
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("list_sessions", { projects: [project.path] }),
  );
  expect(screen.getByRole("button", { name: /Delegar tarefa/ })).toHaveProperty("disabled", false);
});

test("o seletor de pasta nativo adiciona o projeto direto", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  const add = vi.spyOn(api, "addProject").mockResolvedValue(project);
  const invoke = vi.fn(async (command: string) =>
    command === "plugin:dialog|open" ? project.path : { sessions: [], unreadable: 0 },
  );
  vi.stubGlobal("__TAURI__", { core: { invoke } });
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Adicionar projeto" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Adicionar projeto" }));
  fireEvent.click(dialog.getByRole("button", { name: /Escolher pasta/ }));
  await waitFor(() => expect(add).toHaveBeenCalledWith(project.path));
  expect(invoke).toHaveBeenCalledWith("plugin:dialog|open", {
    options: { directory: true, multiple: false, title: "Escolher pasta do projeto" },
  });
});

test("carrega tarefas mais antigas a partir da última da página", async () => {
  const all = Array.from({ length: TASK_PAGE + 3 }, (_, i) => makeTask(i));
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  const tasks = vi.spyOn(api, "tasks").mockImplementation(async (limit = 200, before) => {
    const start = before ? all.findIndex((t) => t.id === before) + 1 : 0;
    return all.slice(start, start + limit);
  });
  renderApp();
  const list = await screen.findByRole("listbox", { name: "Tarefas — app" });
  expect(within(list).getAllByRole("option")).toHaveLength(TASK_PAGE);

  const more = await agent.act({ steps: [{ ref: "Carregar tarefas mais antigas", action: "press" }] });
  expect(more.ok, more.error?.message).toBe(true);
  await waitFor(() => expect(within(list).getAllByRole("option")).toHaveLength(all.length));
  expect(tasks).toHaveBeenLastCalledWith(TASK_PAGE, all[TASK_PAGE - 1]!.id);
  expect(screen.queryByRole("button", { name: "Carregar tarefas mais antigas" })).toBeNull();
});

test("excluir uma tarefa pede confirmação e só então apaga", async () => {
  const task = makeTask(1);
  const other = makeTask(2);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  const tasks = vi.spyOn(api, "tasks").mockResolvedValue([task, other]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  const remove = vi.spyOn(api, "deleteTask").mockImplementation(async () => {
    tasks.mockResolvedValue([other]);
  });
  renderApp(`/tasks/${task.id}`);
  await screen.findByRole("heading", { name: task.role! });

  await act(async () => {
    const opened = await agent.act({ steps: [{ ref: "Excluir", action: "press" }] });
    expect(opened.ok, opened.error?.message).toBe(true);
  });
  const dialog = within(await screen.findByRole("alertdialog", { name: "Excluir esta tarefa?" }));
  fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
  expect(remove).not.toHaveBeenCalled();

  fireEvent.click(screen.getByRole("button", { name: "Excluir" }));
  const again = within(await screen.findByRole("alertdialog", { name: "Excluir esta tarefa?" }));
  fireEvent.click(again.getByRole("button", { name: "Excluir tarefa" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith(task.id));
  const list = await screen.findByRole("listbox", { name: "Tarefas — app" });
  await waitFor(() => expect(within(list).queryByText(task.prompt)).toBeNull());
  expect(within(list).getByText(other.prompt)).toBeTruthy();
});
