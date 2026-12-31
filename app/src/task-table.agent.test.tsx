import { useState } from "react";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory, createRootRoute, createRouter } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { TaskTable } from "@/components/TaskTable";
import { UserSettingsContext } from "@/lib/settings-context";
import { setItemTitles } from "@/lib/task-name";
import { DEFAULT_SETTINGS } from "@/lib/user-settings";
import * as taskActions from "@/lib/task-actions";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const t = (id: string, prompt: string, extra: Partial<Task>): Task => ({ ...taskDefaults,
  id, agent: "codex", prompt, cwd: "/p", role: null, model: null, autonomy: "full", status: "completed",
  created_at: "2026-11-24T00:00:00Z", started_at: null, finished_at: null, exit_code: 0, session_id: null,
  cost_usd: null, summary: null, retry_of: null, turns: 1, ...extra,
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("tabela de tarefas ordena por custo e esconde subtarefas", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([
    t("aaaaaaaa-1", "barata", { cost_usd: 0.1 }),
    t("bbbbbbbb-1", "cara", { cost_usd: 2 }),
    t("cccccccc-1", "filha", { cost_usd: 5, parent_id: "aaaaaaaa-1" }),
  ]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 3 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/tasks"] }))} /></QueryClientProvider>);
  const table = within(await screen.findByRole("table", { name: "Todas as tarefas" }));
  const names = () => table.getAllByRole("link").map((l) => l.textContent);
  await waitFor(() => expect(names()).toHaveLength(2));
  fireEvent.click(table.getByRole("button", { name: "Custo" }));
  expect(names()).toEqual(["cara", "barata"]);
  expect(table.getByRole("columnheader", { name: /Custo/ }).getAttribute("aria-sort")).toBe("descending");
  fireEvent.click(table.getByRole("button", { name: "Custo" }));
  expect(names()).toEqual(["barata", "cara"]);
  fireEvent.click(screen.getByRole("button", { name: "Incluir subtarefas" }));
  expect(names()).toContain("filha");
  expect(JSON.parse(localStorage.getItem("av.taskTable")!)).toEqual({ key: "cost", dir: "asc" });
});

test("a tabela traz os chats, com a marca e o link deles, e recebe o novo pelo WebSocket", async () => {
  let all = [t("aaaaaaaa-1", "tarefa comum", {}), t("bbbbbbbb-1", "conversa", { chat: true })];
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) =>
    all.filter((task) => filter?.chat === "all" || !!task.chat === !!filter?.chat));
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  let socket!: { onmessage?: (m: { data: string }) => void };
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (m: { data: string }) => void;
    constructor() { socket = this; queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/tasks"] }))} /></QueryClientProvider>);
  const table = within(await screen.findByRole("table", { name: "Todas as tarefas" }));
  const chat = await table.findByRole("link", { name: /^Chat:\s*conversa$/ });
  expect(chat.getAttribute("href")).toContain("/chat/bbbbbbbb-1");
  expect(table.getByRole("link", { name: "tarefa comum" }).getAttribute("href")).toContain("/tasks/aaaaaaaa-1");

  const fresh = t("cccccccc-1", "conversa nova", { chat: true, status: "running" });
  all = [...all, fresh];
  act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data: fresh }) }));
  expect(await table.findByRole("link", { name: /^Chat:\s*conversa nova$/ })).toBeTruthy();
  // A que já está na lista é trocada no lugar.
  act(() => socket.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data: { ...all[1]!, title: "outro nome" } }) }));
  expect(await table.findByRole("link", { name: /^Chat:\s*outro nome$/ })).toBeTruthy();
});

async function openTable(tasks: () => Promise<Task[]>) {
  vi.spyOn(api, "tasks").mockImplementation(tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/tasks"] }))} /></QueryClientProvider>);
  await screen.findByRole("table", { name: "Todas as tarefas" });
}

test("com o daemon fora do ar, a tabela diz o motivo em vez de que não há tarefas", async () => {
  await openTable(async () => { throw new Error("sem conexão"); });
  expect((await screen.findAllByRole("alert")).some((alert) => alert.textContent === "sem conexão")).toBe(true);
  expect(screen.queryByText("Nenhuma tarefa ainda.")).toBeNull();
});

test("a tabela soma o custo e o tempo do recorte, e digitar na busca não redesenha as linhas que ficam", async () => {
  const at = { started_at: "2026-11-24T00:00:00Z", finished_at: "2026-11-24T00:01:00Z" };
  await openTable(async () => [t("aaaaaaaa-1", "pagar frete", { ...at, cost_usd: 1.5 }), t("bbbbbbbb-1", "pagar taxa", { ...at, cost_usd: 2 })]);
  const total = await screen.findByTitle("Custo e tempo somados das tarefas à vista");
  expect(total.textContent!.replace(/\s/g, " ")).toBe("US$ 3,50 · 2 min 0 s");
  const title = vi.spyOn(taskActions, "taskTitle");
  const search = screen.getByRole("searchbox", { name: /Buscar/ });
  fireEvent.change(search, { target: { value: "pagar" } });
  await waitFor(() => expect((search as HTMLInputElement).value).toBe("pagar"));
  expect(title).not.toHaveBeenCalled();
  fireEvent.change(search, { target: { value: "taxa" } });
  await waitFor(() => expect(total.textContent!.replace(/\s/g, " ")).toBe("US$ 2,00 · 1 min 0 s"));
});

test("mudar o nome pelo item vinculado troca os títulos já desenhados", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([t("aaaaaaaa-1", "pagar frete", { source: { provider: "github", id: "12", url: "https://github.com/a/b/issues/12", title: "Frete errado" } })]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  let change!: (on: boolean) => void;
  function Screen() {
    const [on, setOn] = useState(true);
    change = setOn;
    setItemTitles(on);
    return <UserSettingsContext.Provider value={{ ...DEFAULT_SETTINGS, taskItemTitle: on }}><TaskTable /></UserSettingsContext.Provider>;
  }
  const router = createRouter({ routeTree: createRootRoute({ component: Screen }), history: createMemoryHistory() });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={router as never} /></QueryClientProvider>);
  expect((await screen.findByRole("link", { name: /Frete errado/ })).textContent).not.toContain("pagar frete");
  act(() => change(false));
  expect(screen.getByRole("link", { name: "pagar frete" })).toBeTruthy();
  setItemTitles(true);
});
