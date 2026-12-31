import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type PluginInfo, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, usageRowDefaults, taskCountsDefaults } from "@/test/fixtures";
import { sessionDefaults } from "@/test/fixtures";

const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
const base: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "codex", prompt: "migrar o banco", cwd: "/projetos/meu app", role: null,
  model: null, autonomy: "full", status: "running", created_at: "2026-11-24T00:00:00Z", started_at: null, finished_at: null,
  exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
};
const finished: Task = { ...base, id: "bbbbbbbb-2222-3333-4444-555555555555", prompt: "corrigir o login", status: "completed" };
const elsewhere: Task = { ...base, id: "cccccccc-2222-3333-4444-555555555555", prompt: "outra pasta", cwd: "/outro" };

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("a visão do projeto junta git, tarefas, custo e sessões, e abre pela lateral", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([base, finished, elsewhere]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, queued: 1, running: 1, waiting: 1, blocked: 1, completed: 1, failed: 2, review: 3 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue({
    root: project.path, branch: "main", head: { id: "a", short_id: "a", summary: "último commit", author: "x", time: "" }, upstream: null,
    ahead: 1, behind: 0, staged: 1, unstaged: 1, untracked: 0, conflicted: 0,
  });
  vi.spyOn(api, "usage").mockResolvedValue([
    { ...usageRowDefaults, day: "2026-11-24", agent: "codex", model: null, cwd: "/projetos/meu app/sub", tasks: 2, failed: 0, cost_usd: 1.25, duration_s: 10 },
    { ...usageRowDefaults, day: "2026-11-24", agent: "codex", model: null, cwd: "/outro", tasks: 1, failed: 0, cost_usd: 9, duration_s: 10 },
  ]);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [{ ...sessionDefaults, agent: "claude_code", id: "s1", title: "Ajustar o CSS", cwd: "/projetos/meu app", updated_at_ms: Date.now(), archived: false }],
    unreadable: 0,
  });
  vi.spyOn(api, "projectCommits").mockResolvedValue([
    { id: "c2", short_id: "c2c2c2c", summary: "av: migrar o banco", author: "agent-vision", time: new Date().toISOString(), task: finished },
    { id: "c1", short_id: "c1c1c1c", summary: "primeiro commit", author: "ana", time: "2026-11-01T00:00:00Z", task: null },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("button", { name: "Opções de meu app" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Visão do projeto" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/projects/p1"));
  await screen.findByRole("heading", { name: "meu app" });
  const value = (label: string) => screen.getByText(label, { selector: "dt" }).nextElementSibling?.textContent;
  await waitFor(() => expect(value("Ativas")).toBe("4"));
  expect(value("Aguardando revisão")).toBe("3");
  await waitFor(() => expect(value("Custo (30 dias)")?.replace(/ /g, " ")).toBe("US$ 1,25"));
  // O git aparece uma vez só, no topo.
  const main = within(screen.getByRole("heading", { name: "meu app" }).closest("section")!);
  expect((await main.findByText("±2")).closest("[data-git]")!.getAttribute("title")).toContain("último commit");
  expect(main.queryByRole("heading", { name: "Git" })).toBeNull();
  const active = within(screen.getByRole("region", { name: "Tarefas ativas" }));
  expect(active.getByText("migrar o banco")).toBeTruthy();
  expect(active.queryByText("outra pasta")).toBeNull();
  expect(within(screen.getByRole("region", { name: "Terminadas há pouco" })).getByText("corrigir o login")).toBeTruthy();
  expect(await screen.findByRole("link", { name: "Ajustar o CSS" })).toBeTruthy();
  const commits = within((await screen.findByRole("heading", { name: "Commits recentes" })).closest("section")!);
  expect(commits.getByText("primeiro commit")).toBeTruthy();
  expect(commits.getByRole("link", { name: "corrigir o login" }).getAttribute("title")).toBe("Mesclado da tarefa corrigir o login");
});

test("a visão do projeto exporta as tarefas dele em CSV com ponto e vírgula", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  const csv = vi.spyOn(api, "exportTasksCsv").mockResolvedValue("id;status\r\n");
  const created = vi.fn(() => "blob:x");
  vi.stubGlobal("URL", Object.assign(URL, { createObjectURL: created, revokeObjectURL: vi.fn() }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);
  fireEvent.click(await screen.findByRole("button", { name: "Exportar tarefas (CSV)" }));
  await waitFor(() => expect(csv).toHaveBeenCalledWith({ project: "p1", chat: "all", chat_kind: "panel" }, ";"));
  await waitFor(() => expect(created).toHaveBeenCalled());
  // O texto que veio do daemon já perdeu o BOM; o arquivo precisa dele para o Excel ler os acentos.
  const saved = created.mock.calls[0] as unknown as [Blob];
  expect([...new Uint8Array(await saved[0].arrayBuffer())].slice(0, 3)).toEqual([0xef, 0xbb, 0xbf]);
});

test("Arquivos abre o plugin que mostra os do projeto e, sem ele, os plugins da Loja", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  vi.spyOn(api, "pluginAction").mockImplementation(async (id) => ({ text: `Conteúdo ${id}`, fields: {} }));
  const plugin = (id: string, scopes: string[]) => ({
    id, dir: `/dados/plugins/${id}`, status: "enabled", enabled: true, has_settings: false, changes: [], runtime: "not_started",
    approved: { scopes }, actions: [{ id: "tela", label: id, location: "screen", window: true, side: "left" }],
  }) as unknown as PluginInfo;
  // O primeiro só lê nomes: não é a árvore de arquivos.
  const plugins = vi.spyOn(api, "plugins").mockResolvedValue([plugin("grafo", ["files:read"]), plugin("arvore", ["files:read", "files:write"])]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const open = () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const router = createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }));
    const { unmount } = render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
    return { router, unmount };
  };
  const first = open();
  fireEvent.click(await screen.findByTitle("Abrir os arquivos do projeto"));
  expect(await screen.findByText("Conteúdo arvore")).toBeTruthy();
  expect(first.router.state.location.pathname).toBe("/projects/p1");
  first.unmount();

  plugins.mockResolvedValue([]);
  const { router } = open();
  fireEvent.click(await screen.findByTitle("Instalar um explorador de arquivos pela Loja"));
  await waitFor(() => expect(router.state.location).toMatchObject({ pathname: "/store", search: { type: "plugin" } }));
});

test("sem as contagens, a visão do projeto não mostra zero nem diz que não há tarefas", async () => {
  const pending = new Promise<never>(() => {});
  vi.spyOn(api, "tasks").mockReturnValue(pending);
  vi.spyOn(api, "taskCounts").mockReturnValue(pending);
  vi.spyOn(api, "usage").mockReturnValue(pending);
  vi.spyOn(api, "sessions").mockReturnValue(pending);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);
  await screen.findByRole("heading", { name: "meu app" });
  const value = (label: string) => screen.getByText(label, { selector: "dt" }).nextElementSibling?.textContent;
  for (const label of ["Ativas", "Aguardando revisão", "Falhas", "Custo (30 dias)"]) expect(value(label)).toBe("—");
  expect(within(screen.getByRole("region", { name: "Tarefas ativas" })).getByText("Carregando…")).toBeTruthy();
  expect(screen.queryByText("Nenhuma sessão local das CLIs nesta pasta.")).toBeNull();
});
