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
  const filters = screen.getByRole("button", { name: "Filtros adicionais de tarefas" });
  fireEvent.click(filters);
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

  fireEvent.click(filters);
  expect(filters.textContent).toBe("2");
  // Combina com o filtro de estado da URL.
  fireEvent.click(screen.getByRole("radio", { name: /Falhas/ }));
  await waitFor(() => expect(screen.getAllByText("Nenhuma tarefa com esse filtro.")).toHaveLength(2));

  fireEvent.click(within(screen.getByRole("radiogroup", { name: "Filtrar tarefas" })).getByRole("radio", { name: /Todas/ }));
  await waitFor(() => expect(roles("Tarefas — meu app")).toEqual([expect.stringContaining("login")]));

  view.unmount();
  resetSidebarState();
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Filtros adicionais de tarefas" }));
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
  const conversation = within(chats).getByRole("button", { name: /^Conversa de interface/ });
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

test("os atalhos das seções abrem o chat e a delegação no projeto escolhido", async () => {
  renderApp();
  await screen.findByRole("heading", { name: "Visão geral" });
  fireEvent.click(await screen.findByRole("button", { name: "Novo chat em site" }));
  const chat = await screen.findByRole("region", { name: "Chat" });
  await waitFor(() => expect(within(chat).getByRole("combobox", { name: "Onde o chat roda" }).textContent).toContain("site"));
  fireEvent.click(screen.getByRole("button", { name: "Nova tarefa em meu app" }));
  const dialog = await screen.findByRole("dialog", { name: "Delegar tarefa" });
  expect(within(dialog).getByRole("combobox", { name: /Projeto/ }).textContent).toContain("meu app");
});

test("as opções da linha abrem o menu da tarefa sem selecioná-la", async () => {
  renderApp();
  const list = await screen.findByRole("listbox", { name: "Tarefas — meu app" });
  fireEvent.click(within(list).getByRole("button", { name: /Menu lateral de prompt de docs/ }));
  expect(await screen.findByRole("menuitem", { name: /Fixar no topo/ })).toBeTruthy();
  expect(within(list).queryByRole("option", { selected: true })).toBeNull();
});

test("a lateral aplica as preferências salvas sem esconder o estado das tarefas", async () => {
  localStorage.setItem("av.settings", JSON.stringify({
    language: "pt-BR", sidebarGit: false, sidebarDensity: "comfortable", sidebarTitleLines: "1",
    sidebarDates: "hidden", sidebarFilters: true,
  }));
  renderApp();
  const sidebar = await screen.findByRole("complementary", { name: "Projetos" });
  const list = await within(sidebar).findByRole("listbox", { name: "Tarefas — meu app" });
  expect(sidebar.dataset.sidebarDensity).toBe("comfortable");
  expect(sidebar.dataset.titleLines).toBe("1");
  expect(list.querySelector("time")).toBeNull();
  expect(list.querySelector('[data-status="failed"]')).toBeTruthy();
  expect(within(sidebar).getByRole("button", { name: "Só fixadas" })).toBeTruthy();
  expect(within(sidebar).queryByRole("button", { name: "Filtros adicionais de tarefas" })).toBeNull();
  expect(within(sidebar).queryByText(app.path)).toBeNull();
});

test("um link que não fala do filtro da lateral não o apaga", async () => {
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/?filter=active"] }));
  await router.navigate({ to: "/usage" });
  expect(router.state.location.search).toEqual({ filter: "active" });
  // Voltar a Todas continua limpando.
  await router.navigate({ to: ".", search: { filter: "all" } });
  await router.navigate({ to: "/bots" });
  expect((router.state.location.search as { filter?: string }).filter ?? "all").toBe("all");
});
