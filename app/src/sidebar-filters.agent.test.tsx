import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Project, type Task, type TaskCounts } from "@/api";
import { resetSidebarState } from "@/lib/sidebar-state";
import { createAppRouter } from "@/router";
import { sessionDefaults, taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();
const app: Project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
const site: Project = { id: "p2", name: "site", path: "/projetos/site", created_at: "2026-11-24T00:00:00Z" };
const now = new Date().toISOString();

function makeTask(id: string, role: string, cwd: string, extra: Partial<Task> = {}): Task {
  return { ...taskDefaults,
    id,
    agent: "codex",
    prompt: `prompt de ${role}`,
    cwd,
    role,
    model: null,
    autonomy: "edit",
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

const login = makeTask("aaaaaaaa-1111-3333-4444-555555555555", "login", app.path, { pinned: true, labels: ["bug"] });
const docs = makeTask("bbbbbbbb-1111-3333-4444-555555555555", "docs", app.path, { labels: ["docs"] });
const deploy = makeTask("cccccccc-1111-3333-4444-555555555555", "deploy", app.path, { pinned: true, status: "failed" });
const header = makeTask("dddddddd-1111-3333-4444-555555555555", "header", site.path, { labels: ["bug"] });
let counts: TaskCounts;

beforeEach(() => {
  resetSidebarState();
  counts = { ...taskCountsDefaults, completed: 3, failed: 1 };
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  localStorage.setItem("av.sidebar", JSON.stringify({ open: { p1: true, p2: true } }));
  vi.spyOn(api, "tasks").mockResolvedValue([login, docs, deploy, header]);
  vi.spyOn(api, "taskCounts").mockImplementation(() => Promise.resolve(counts));
  vi.spyOn(api, "labels").mockResolvedValue([
    { label: "bug", count: 2 },
    { label: "docs", count: 1 },
  ]);
  vi.spyOn(api, "projects").mockResolvedValue([app, site]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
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

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  const view = render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return { client, view };
}

const roles = (name: string) =>
  within(screen.getByRole("listbox", { name })).getAllByRole("option").map((option) => option.getAttribute("aria-label") ?? option.textContent);

test("só fixadas e etiqueta combinam, mantêm os projetos e sobrevivem a recarregar", async () => {
  const { view } = renderApp();
  await screen.findByRole("listbox", { name: "Tarefas — meu app" });
  await waitFor(() => expect(roles("Tarefas — meu app")).toHaveLength(3));
  await screen.findByRole("combobox", { name: "Filtro de etiquetas" });

  fireEvent.click(screen.getByRole("button", { name: "Só fixadas" }));
  expect(screen.getByRole("button", { name: "Só fixadas" }).getAttribute("aria-pressed")).toBe("true");
  await waitFor(() => expect(roles("Tarefas — meu app")).toEqual(["login", "deploy"].map((r) => expect.stringContaining(r))));
  // O projeto sem fixadas continua na lateral, com o aviso do filtro.
  expect(await screen.findByText("Nenhuma tarefa com esse filtro.")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Projeto site" })).toBeTruthy();

  {
    const result = await agent.act({ steps: [{ ref: "Filtro de etiquetas", action: "setValue", args: ["bug"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(roles("Tarefas — meu app")).toEqual([expect.stringContaining("login")]));
  expect(JSON.parse(localStorage.getItem("av.sidebar")!)).toMatchObject({ pinnedOnly: true, label: "bug" });

  // Combina com o filtro de estado da URL.
  fireEvent.click(screen.getByRole("radio", { name: /Falhas/ }));
  await waitFor(() => expect(screen.getAllByText("Nenhuma tarefa com esse filtro.")).toHaveLength(2));

  fireEvent.click(within(screen.getByRole("radiogroup", { name: "Filtrar tarefas" })).getByRole("radio", { name: /Todas/ }));
  await waitFor(() => expect(roles("Tarefas — meu app")).toEqual([expect.stringContaining("login")]));

  view.unmount();
  resetSidebarState();
  renderApp();
  await screen.findByRole("button", { name: "Só fixadas" });
  expect(screen.getByRole("button", { name: "Só fixadas" }).getAttribute("aria-pressed")).toBe("true");
  await waitFor(() => expect(roles("Tarefas — meu app")).toEqual([expect.stringContaining("login")]));
  expect(screen.getByText("Nenhuma tarefa com esse filtro.")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Só fixadas" }));
  {
    const result = await agent.act({ steps: [{ ref: "Filtro de etiquetas", action: "setValue", args: ["Todas"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(roles("Tarefas — meu app")).toHaveLength(3));
  expect(roles("Tarefas — site")).toHaveLength(1);
  expect(JSON.parse(localStorage.getItem("av.sidebar")!)).toMatchObject({ pinnedOnly: false, label: null });
});

test("a barra mostra o estado e os metadados das tarefas, conversas e sessões do mesmo projeto", async () => {
  const chat = makeTask("eeeeeeee-1111-3333-4444-555555555555", "chat", app.path, {
    chat: true, chat_kind: "panel", title: "Conversa de interface", agent: "claude_code",
  });
  vi.mocked(api.tasks).mockImplementation(async (_limit, _before, filter) =>
    filter?.chat ? [chat] : [{ ...login, turns: 3 }, docs, deploy, header],
  );
  vi.mocked(api.sessions).mockResolvedValue({
    sessions: [{
      ...sessionDefaults, agent: "codex", id: "sessao-local", title: "Sessão local de interface",
      cwd: app.path, updated_at_ms: Date.now(), archived: false,
    }],
    unreadable: 0,
  });
  renderApp();

  const tasks = await screen.findByRole("listbox", { name: "Tarefas — meu app" });
  const task = await within(tasks).findByRole("option", { name: /prompt de login/ });
  expect(task.querySelector('[data-status="completed"]')).toBeTruthy();
  expect(within(task).getByText("3 turnos")).toBeTruthy();

  const chats = await screen.findByRole("list", { name: "Conversas — meu app" });
  const conversation = within(chats).getByRole("button", { name: /Conversa de interface/ });
  expect(conversation.querySelector('[data-status="completed"]')).toBeTruthy();
  expect(within(conversation).getByText("Claude")).toBeTruthy();

  const sessions = await screen.findByRole("listbox", { name: "Sessões — meu app" });
  const session = within(sessions).getByRole("option", { name: /Sessão local de interface/ });
  expect(within(session).getByText("Codex")).toBeTruthy();
  expect(session.querySelector("time")).toBeTruthy();
});

test("o título da janela conta as tarefas rodando e as falhas novas fora de foco", async () => {
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  counts = { ...counts, running: 2 };
  const { client } = renderApp();
  // A falha que já existia ao abrir conta como vista.
  await waitFor(() => expect(document.title).toBe("(2 ▶) agent-vision"));

  counts = { ...counts, running: 0, failed: 2 };
  await act(() => client.invalidateQueries());
  await waitFor(() => expect(document.title).toBe("(1 ✕) agent-vision"));

  vi.mocked(document.hasFocus).mockReturnValue(true);
  act(() => void window.dispatchEvent(new Event("focus")));
  await waitFor(() => expect(document.title).toBe("agent-vision"));
});
