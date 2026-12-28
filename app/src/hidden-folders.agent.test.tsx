import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Project, type Task } from "@/api";
import { resetSidebarState } from "@/lib/sidebar-state";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const app: Project = { id: "p1", name: "app", path: "/dev/app", created_at: "2026-11-24T00:00:00Z" };
const site: Project = { id: "p2", name: "site", path: "/dev/site", created_at: "2026-11-24T00:00:00Z" };

function makeTask(id: string, cwd: string, created: number): Task {
  const at = new Date(created).toISOString();
  return { ...taskDefaults, id, agent: "codex", prompt: `prompt ${id}`, cwd, role: id, model: null, autonomy: "full",
    status: "completed", created_at: at, started_at: at, finished_at: at, exit_code: 0, session_id: null, cost_usd: null,
    summary: null, retry_of: null, turns: 1 };
}

const HOUR = 3_600_000;
const old = makeTask("antiga", app.path, Date.now() - HOUR);
const older = makeTask("mais-antiga", app.path, Date.now() - 2 * HOUR);
const loose = makeTask("solta", "/tmp/solta", Date.now() - HOUR);
let projects: Project[];
let tasks: Task[];

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  resetSidebarState();
  projects = [app, site];
  tasks = [old, loose];
  vi.spyOn(api, "projects").mockImplementation(async () => projects);
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) =>
    filter?.chat === true ? [] : tasks.filter((task) => !filter?.status || filter.status === task.status));
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({ items: [], executions: [], links: [] });
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "removeProject").mockImplementation(async (id) => { projects = projects.filter((p) => p.id !== id); });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
});

afterEach(() => {
  localStorage.clear();
  resetSidebarState();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp(path = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  const view = render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return { client, view };
}

const folder = (name: string) => screen.queryByRole("button", { name: `Projeto ${name}` });

async function choose(name: string, item: string) {
  fireEvent.contextMenu(await screen.findByRole("button", { name: `Projeto ${name}` }));
  fireEvent.click(await screen.findByRole("menuitem", { name: item }));
}

async function removeApp() {
  await choose("app", "Remover projeto");
  const dialog = await screen.findByRole("alertdialog", { name: "Remover app?" });
  expect(dialog.textContent).toContain("oculta a pasta da lateral");
  expect(dialog.textContent).toContain("continuam na busca e no quadro");
  fireEvent.click(within(dialog).getByRole("button", { name: "Remover projeto" }));
  await waitFor(() => expect(folder("app")).toBeNull());
}

test("ocultar uma pasta fora dos projetos vale ao reabrir o app e dá para reexibi-la", async () => {
  const { view } = renderApp();
  await choose("solta", "Ocultar da lateral");
  await waitFor(() => expect(folder("solta")).toBeNull());
  expect(folder("app")).toBeTruthy();

  view.unmount();
  resetSidebarState();
  renderApp();
  const button = await screen.findByRole("button", { name: "1 pasta oculta" });
  expect(folder("solta")).toBeNull();
  fireEvent.click(button);
  fireEvent.click(await screen.findByRole("button", { name: "Mostrar /tmp/solta na lateral" }));
  expect(await screen.findByRole("button", { name: "Projeto solta" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "1 pasta oculta" })).toBeNull();
});

test("remover um projeto oculta a pasta; só uma tarefa nova a traz de volta", async () => {
  const { client } = renderApp();
  await removeApp();
  expect(await screen.findByRole("button", { name: "1 pasta oculta" })).toBeTruthy();
  expect(folder("solta")).toBeTruthy();

  tasks = [old, older, loose];
  await act(() => client.invalidateQueries());
  expect(folder("app")).toBeNull();

  tasks = [makeTask("nova", app.path, Date.now() + 1000), old, older, loose];
  await act(() => client.invalidateQueries());
  expect(await screen.findByRole("button", { name: "Projeto app" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /pasta oculta/ })).toBeNull();
});

test("cadastrar a pasta de novo a mostra e desfaz a ocultação", async () => {
  const { client } = renderApp();
  await removeApp();
  await waitFor(() => expect(JSON.parse(localStorage.getItem("av.sidebar")!).hidden).toHaveLength(1));
  projects = [{ ...app, id: "p3" }, site];
  await act(() => client.invalidateQueries());
  expect(await screen.findByRole("button", { name: "Projeto app" })).toBeTruthy();
  expect(JSON.parse(localStorage.getItem("av.sidebar")!).hidden).toEqual([]);
});

test("a tarefa de uma pasta oculta continua na busca e no quadro", async () => {
  vi.mocked(api.taskCounts).mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "search").mockResolvedValue([{ task: loose, hits: [] }]);
  localStorage.setItem("av.sidebar", JSON.stringify({ hidden: [{ path: loose.cwd, at: Date.now(), tree: false }] }));
  resetSidebarState();
  const { view } = renderApp("/search?q=solta");
  const results = within(await screen.findByRole("list", { name: "Resultados da busca" }));
  expect(await results.findByRole("link", { name: /prompt solta/ })).toBeTruthy();
  await screen.findByRole("button", { name: "1 pasta oculta" });
  expect(folder("solta")).toBeNull();
  view.unmount();

  tasks = [loose];
  renderApp("/board?view=executions");
  expect(await screen.findByRole("link", { name: /solta/ })).toBeTruthy();
  await screen.findByRole("button", { name: "1 pasta oculta" });
  expect(folder("solta")).toBeNull();
});
