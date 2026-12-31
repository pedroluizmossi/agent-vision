import { act, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import type { ReactElement } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Project, type Task } from "@/api";
import { upsertTask } from "@/lib/daemon";
import { resetSidebarState } from "@/lib/sidebar-state";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

// Cada linha da barra desenha um `SidebarRow`: o pedido de cada uma diz quais foram refeitas.
const drawn = vi.hoisted(() => [] as unknown[]);
vi.mock("@/components/SidebarRow", async (original) => {
  const { SidebarRow } = await original<typeof import("@/components/SidebarRow")>();
  return { SidebarRow: (props: Parameters<typeof SidebarRow>[0]) => { drawn.push((props.mark as ReactElement<{ task?: Task }>).props.task?.prompt); return <SidebarRow {...props} />; } };
});

const groupsDrawn = vi.hoisted(() => [] as string[]);
vi.mock("@/components/ProjectIcon", () => ({ ProjectIcon: ({ name }: { name: string }) => { groupsDrawn.push(name); return null; } }));

const app: Project = { id: "p1", name: "app", path: "/app", created_at: "2026-11-24T00:00:00Z" };
const at = "2026-12-01T00:00:00Z";
const make = (id: string, prompt: string, extra: Partial<Task> = {}): Task => ({ ...taskDefaults,
  id, agent: "claude_code", prompt, cwd: app.path, role: null, model: null, autonomy: "full", status: "completed",
  created_at: at, started_at: at, finished_at: at, exit_code: 0, session_id: null, cost_usd: null, summary: null,
  retry_of: null, turns: 1, ...extra });
const chats = ["um", "dois", "três"].map((name, i) => make(`c${i + 1}`, `conversa ${name}`, { chat: true }));
const task = make("t1", "uma tarefa");

beforeEach(() => {
  resetSidebarState();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  localStorage.setItem("av.sidebar", JSON.stringify({ open: { p1: true } }));
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.chat ? chats : [task]));
  vi.spyOn(api, "task").mockImplementation(async (id) => [...chats, task].find((t) => t.id === id)!);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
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

test("trocar de conversa só redesenha a linha que deixou de ser a atual e a que passou a ser", async () => {
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/chat/c1"] }));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } })}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  const list = await screen.findByRole("list", { name: "Conversas — app" });
  const current = () => within(list).getAllByRole("button").filter((b) => b.getAttribute("aria-current") === "true").map((b) => b.title);
  await waitFor(() => expect(current()).toEqual(["conversa um"]));
  await screen.findByRole("option", { name: /uma tarefa/ });

  drawn.length = 0;
  await act(() => router.navigate({ to: "/chat/$taskId", params: { taskId: "c2" } }));
  await waitFor(() => expect(current()).toEqual(["conversa dois"]));
  expect([...new Set(drawn)].sort()).toEqual(["conversa dois", "conversa um"]);
});

test("uma tarefa que muda só redesenha o projeto dela", async () => {
  const site: Project = { ...app, id: "p2", name: "site", path: "/site" };
  const other = make("t2", "outra tarefa", { cwd: site.path, status: "running", finished_at: null });
  vi.spyOn(api, "projects").mockResolvedValue([app, site]);
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.chat ? [] : [task, other]));
  localStorage.setItem("av.sidebar", JSON.stringify({ open: { p1: true, p2: true } }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/settings-nada"] }))} />
    </QueryClientProvider>,
  );
  await screen.findByRole("option", { name: /outra tarefa/ });
  await screen.findByRole("option", { name: /uma tarefa/ });
  groupsDrawn.length = 0;
  act(() => upsertTask(client, { ...other, turns: 2 }));
  await waitFor(() => expect(groupsDrawn).toContain("site"));
  expect(groupsDrawn).not.toContain("app");
});
