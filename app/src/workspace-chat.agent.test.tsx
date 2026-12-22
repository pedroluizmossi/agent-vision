import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Project, type Task, type Workspace } from "@/api";
import { resetSidebarState } from "@/lib/sidebar-state";
import { setProjectScope, workspaceMembers } from "@/lib/workspaces";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const front: Project = { id: "front", name: "front", path: "/dev/front", created_at: "2026-12-14T00:00:00Z" };
const back: Project = { id: "back", name: "back", path: "/dev/back", created_at: "2026-12-14T00:00:00Z" };
const space: Workspace = {
  id: "loja", name: "Loja", projects: [front.id, back.id], primary_for: [back.id], revision: 1,
  instructions: "", connections: [], skills: [], shared_folders: false, paused: false, defaults: {},
};

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([front, back]);
  vi.spyOn(api, "workspaces").mockResolvedValue([space]);
});

afterEach(() => {
  localStorage.clear();
  resetSidebarState();
  setProjectScope("all");
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("o projeto que herda do espaço vem primeiro, depois por nome", () => {
  expect(workspaceMembers(space, [front, back]).map((p) => p.id)).toEqual(["back", "front"]);
  expect(workspaceMembers({ ...space, primary_for: [] }, [back, front]).map((p) => p.id)).toEqual(["back", "front"]);
  expect(workspaceMembers({ ...space, projects: ["front"] }, [front, back]).map((p) => p.id)).toEqual(["front"]);
});

test("o + do espaço abre a conversa no espaço, na pasta do projeto principal", async () => {
  setProjectScope("workspace:loja");
  const created: Task = {
    ...taskDefaults, id: "c1", agent: "claude_code", prompt: "onde?", cwd: back.path, chat: true, role: null, model: null,
    autonomy: "read_only", status: "running", created_at: "2026-12-18T00:00:00Z", started_at: null, finished_at: null,
    exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
  };
  const open = vi.spyOn(api, "openWorkspaceChat").mockResolvedValue(created);
  vi.spyOn(api, "task").mockResolvedValue(created);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  await screen.findByLabelText("Nova conversa no espaço");
  const agent = createAgent();
  const pressed = await agent.act({ steps: [{ ref: "Nova conversa no espaço", action: "press" }] });
  expect(pressed.ok, pressed.error?.message).toBe(true);
  await screen.findByRole("heading", { name: "Conversa no espaço Loja" });
  expect(router.state.location.search).toMatchObject({ workspace: "loja" });
  expect(screen.getByText(/fora da revisão/)).toBeTruthy();

  fireEvent.input(screen.getByRole("textbox", { name: "Mensagem" }), { target: { value: "onde o front chama a rota?" } });
  const send = screen.getByRole("button", { name: "Enviar" });
  await waitFor(() => expect(send).toHaveProperty("disabled", false));
  fireEvent.click(send);
  await waitFor(() => expect(open).toHaveBeenCalled());
  expect(open.mock.calls[0]).toEqual(["loja", expect.objectContaining({ cwd: back.path, prompt: "onde o front chama a rota?", attachments: [] })]);
  await waitFor(() => expect(router.state.location.pathname).toBe("/chat/c1"));
});

test("sem espaço escolhido, a lateral não mostra o +", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  await screen.findByRole("heading", { name: "Projetos" });
  expect(screen.queryByLabelText("Nova conversa no espaço")).toBeNull();
});

test("espaço removido não abre o formulário de outra conversa", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/chat?workspace=removido"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  await screen.findByText("Este espaço não existe mais.");
  expect(screen.queryByRole("textbox", { name: "Mensagem" })).toBeNull();
});
