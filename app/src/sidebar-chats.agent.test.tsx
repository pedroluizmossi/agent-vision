import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Project, type Task } from "@/api";
import { resetSidebarState } from "@/lib/sidebar-state";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const app: Project = { id: "p1", name: "app", path: "/app", created_at: "2026-11-24T00:00:00Z" };
const at = "2026-12-01T00:00:00Z";
const make = (id: string, prompt: string, extra: Partial<Task> = {}): Task => ({ ...taskDefaults,
  id, agent: "claude_code", prompt, cwd: app.path, role: null, model: null, autonomy: "full", status: "completed", chat: true,
  created_at: at, started_at: at, finished_at: at, exit_code: 0, session_id: null, cost_usd: null, summary: null,
  retry_of: null, turns: 1, ...extra });
const chats = [make("c1", "conversa nova"), make("c2", "conversa fixada", { pinned: true, labels: ["loja"] }), make("c3", "conversa com falha", { status: "failed" })];
const delegated = [
  make("s1", "parte um", { parent_id: "c1", root_id: "c1", status: "review" }),
  make("s2", "de outro projeto", { parent_id: "zz", root_id: "zz" }),
];

beforeEach(() => {
  resetSidebarState();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  localStorage.setItem("av.sidebar", JSON.stringify({ open: { p1: true } }));
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) =>
    !filter?.chat ? [] : filter.roots === false ? delegated : chats);
  vi.spyOn(api, "task").mockImplementation(async (id) => [...chats, ...delegated].find((t) => t.id === id)!);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "labels").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([app]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessionStats").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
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

function open(path = "/live") {
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } })}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}
const list = () => screen.findByRole("list", { name: "Conversas — app" });
const titles = (el: HTMLElement) => within(el).getAllByRole("button").map((b) => b.title).filter((title) => /^(conversa|parte|de outro)/.test(title));

test("o chat fixado sobe, e o que o chat delegou fica dentro dele", async () => {
  const router = open();
  const chatList = await list();
  expect(titles(chatList)).toEqual(["conversa fixada", "conversa nova", "conversa com falha"]);
  expect(within(chatList).getByText("Fixada:")).toBeTruthy();
  fireEvent.click(await within(chatList).findByRole("button", { name: "Mostrar 1 subtarefa (Para revisar)" }));
  expect(titles(chatList)).toEqual(["conversa fixada", "conversa nova", "parte um", "conversa com falha"]);
  fireEvent.click(within(chatList).getByTitle("parte um"));
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks/s1"));
  await waitFor(() => expect(within(chatList).getByTitle("parte um").getAttribute("aria-current")).toBe("true"));
});

test("os filtros da lateral valem para os chats", async () => {
  const router = open();
  expect(titles(await list())).toHaveLength(3);
  await act(() => router.navigate({ to: ".", search: (s) => ({ ...s, filter: "failed" as const }) }));
  await waitFor(async () => expect(titles(await list())).toEqual(["conversa com falha"]));
  await act(() => router.navigate({ to: ".", search: (s) => ({ ...s, filter: "active" as const }) }));
  expect(await screen.findByText("Nenhuma conversa com esse filtro.")).toBeTruthy();
});

test("o selo do projeto e as contagens dos filtros incluem os chats, e só com a opção ligada", async () => {
  const busy = make("c4", "conversa rodando", { status: "running", finished_at: null });
  vi.spyOn(api, "dashboardTasks").mockResolvedValue([busy]);
  open();
  const trigger = await screen.findByRole("button", { name: /^Projeto app/ });
  await waitFor(() => expect(trigger.querySelector("[data-activity]")?.textContent).toContain("1 em andamento"));
  expect(api.taskCounts).toHaveBeenCalledWith({ roots: true, chat: "all", chat_kind: "panel" });
  expect(api.taskCounts).not.toHaveBeenCalledWith({ roots: true });
  cleanup();
  vi.mocked(api.taskCounts).mockClear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, countChats: false }));
  open();
  await list();
  expect(document.querySelector("[data-activity]")).toBeNull();
  expect(api.taskCounts).toHaveBeenCalledWith({ roots: true });
});
