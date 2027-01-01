import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Project, type Task, type TaskFilter } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();
const project: Project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
const now = new Date().toISOString();

function makeTask(id: string, role: string, extra: Partial<Task> = {}): Task {
  return { ...taskDefaults,
    id,
    agent: "codex",
    prompt: `prompt de ${role}`,
    cwd: project.path,
    role,
    model: null,
    autonomy: "full",
    status: "completed",
    created_at: now,
    started_at: now,
    finished_at: now,
    exit_code: 0,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
    ...extra,
  };
}

const login = makeTask("aaaaaaaa-1111-3333-4444-555555555555", "login", { labels: ["bug", "sprint-12"] });
const docs = makeTask("bbbbbbbb-1111-3333-4444-555555555555", "docs");
let tasks: Task[] = [];

// O daemon de mentira filtra por etiqueta como o de verdade.
const matches = (task: Task, filter: TaskFilter) =>
  (!filter.status || task.status === filter.status) &&
  (!filter.label || !!task.labels?.includes(filter.label));

beforeEach(() => {
  tasks = [login, docs];
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.spyOn(api, "tasks").mockImplementation((_limit, _before, filter = {}) =>
    Promise.resolve(tasks.filter((task) => matches(task, filter))),
  );
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 2 });
  vi.spyOn(api, "labels").mockResolvedValue([
    { label: "bug", count: 1 },
    { label: "sprint-12", count: 1 },
  ]);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp(path: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [path] }))} />
    </QueryClientProvider>,
  );
}

test("adicionar e remover etiquetas na tela da tarefa salva no daemon", async () => {
  vi.spyOn(api, "task").mockResolvedValue(docs);
  vi.spyOn(api, "taskTree").mockResolvedValue([docs]);
  const annotate = vi
    .spyOn(api, "annotateTask")
    .mockImplementation(async (_id, body) => ({ ...docs, ...body }));
  renderApp(`/tasks/${docs.id}`);

  const section = await screen.findByRole("region", { name: "Etiquetas" });
  expect(within(section).getByText("Nenhuma etiqueta ainda.")).toBeTruthy();

  const input = within(section).getByRole("combobox", { name: "Adicionar etiqueta" });
  {
    const result = await agent.act({ steps: [{ ref: "Adicionar etiqueta", action: "setValue", args: ["Sprint 13"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(annotate).toHaveBeenCalledWith(docs.id, { labels: ["sprint-13"] }));
  expect(await within(section).findByText("sprint-13")).toBeTruthy();

  // Caractere fora do permitido não chega ao daemon.
  fireEvent.input(input, { target: { value: "a/b" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(await within(section).findByText(/Use só letras, números/)).toBeTruthy();
  expect(annotate).toHaveBeenCalledTimes(1);

  fireEvent.click(within(section).getByRole("button", { name: "Remover etiqueta sprint-13" }));
  await waitFor(() => expect(annotate).toHaveBeenLastCalledWith(docs.id, { labels: [] }));
  expect(await within(section).findByText("Nenhuma etiqueta ainda.")).toBeTruthy();
});

test("enquanto a etiqueta salva, o campo continua com o foco para a próxima", async () => {
  vi.spyOn(api, "task").mockResolvedValue(docs);
  vi.spyOn(api, "taskTree").mockResolvedValue([docs]);
  let finish = (_task: Task) => {};
  const annotate = vi.spyOn(api, "annotateTask").mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
  renderApp(`/tasks/${docs.id}`);
  const section = await screen.findByRole("region", { name: "Etiquetas" });
  const input = within(section).getByRole<HTMLInputElement>("combobox", { name: "Adicionar etiqueta" });
  input.focus();
  fireEvent.input(input, { target: { value: "urgente" } });
  fireEvent.keyDown(input, { key: "Enter" });
  await waitFor(() => expect(annotate).toHaveBeenCalledTimes(1));
  // Um campo desativado perde o foco no navegador; só leitura, não.
  await waitFor(() => expect(input.readOnly).toBe(true));
  expect(input.disabled).toBe(false);
  fireEvent.keyDown(input, { key: "Enter" });
  expect(annotate).toHaveBeenCalledTimes(1);
  finish({ ...docs, labels: ["urgente"] });
  await waitFor(() => expect(input.value).toBe(""));
  expect(input.readOnly).toBe(false);
  expect(document.activeElement).toBe(input);
});

test("clicar na etiqueta de uma execução filtra a lista e o filtro volta a mostrar tudo", async () => {
  renderApp("/board?view=executions");
  await screen.findByRole("heading", { name: "Quadro" });
  const done = () => within(screen.getByRole("rowgroup", { name: "Concluída" }));
  await waitFor(() => expect(done().getAllByRole("link")).toHaveLength(2));

  // A lateral também mostra as etiquetas.
  const sidebar = await screen.findByRole("listbox", { name: "Tarefas — meu app" });
  await waitFor(() => expect(within(sidebar).getAllByText("bug").length).toBeGreaterThan(0));

  fireEvent.click(done().getByRole("button", { name: "Filtrar pela etiqueta bug" }));
  await waitFor(() => expect(done().getAllByRole("link")).toHaveLength(1));
  expect(done().getByRole("link", { name: "login" })).toBeTruthy();
  expect(vi.mocked(api.tasks).mock.calls.at(-1)?.[2]).toMatchObject({ label: "bug" });
  expect(vi.mocked(api.taskCounts).mock.calls.some(([filter]) => filter?.label === "bug")).toBe(true);

  {
    const result = await agent.act({ steps: [{ ref: "Etiqueta", action: "setValue", args: ["all"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(done().getAllByRole("link")).toHaveLength(2));
});
