import { setProjectScope } from "@/lib/workspaces";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { createAgent } from "@ui-sdk/react/agent";
import { api, type Task } from "@/api";
import { snippetParts } from "@/lib/search";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "corrigir o login quebrado",
  cwd: "/projetos/meu app",
  role: "implementador",
  model: null,
  autonomy: "full",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:01:00Z",
  exit_code: 0,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("trecho é dividido nas partes que casaram", () => {
  expect(snippetParts("o \u0002login\u0003 quebrou\nde \u0002novo")).toEqual([
    { text: "o ", match: false },
    { text: "login", match: true },
    { text: " quebrou de ", match: false },
    { text: "novo", match: true },
  ]);
});

test("busca pela paleta abre a tela de resultados e leva à tarefa", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const search = vi.spyOn(api, "search").mockResolvedValue([
    { task, hits: [{ seq: 4, kind: "message", snippet: "o \u0002login\u0003 voltou a funcionar" }] },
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

  fireEvent.click(await screen.findByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  fireEvent.change(palette.getByRole("combobox"), { target: { value: "login" } });
  fireEvent.click(await palette.findByRole("option", { name: /Buscar “login” em tarefas e conversas/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/search"));
  expect(router.state.location.search).toMatchObject({ q: "login" });

  const results = within(await screen.findByRole("list", { name: "Resultados da busca" }));
  expect((await results.findByText("login")).tagName).toBe("MARK");
  expect(results.getByText("agent")).toBeTruthy();
  // Dentro da tela: a paleta deixa no body a região de anúncios do ui-sdk (também `role="status"`), que
  // só existe se ela anunciou algo antes de fechar ("No results" enquanto a busca não chegou).
  expect(within(screen.getByRole("main")).getByRole("status").textContent).toBe("1 tarefa encontrada");
  expect(search).toHaveBeenCalledWith("login", 50, expect.anything(), undefined, undefined);

  fireEvent.change(screen.getByRole("searchbox", { name: "Buscar em tarefas e conversas" }), { target: { value: "senha nova" } });
  await waitFor(() => expect(router.state.location.search).toMatchObject({ q: "senha nova" }));
  await waitFor(() => expect(search).toHaveBeenCalledWith("senha nova", 50, expect.anything(), undefined, undefined));

  fireEvent.click(results.getByRole("link"));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${task.id}`));
});

test("a busca mostra o título de uma tarefa renomeada, e não a primeira linha do pedido", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "search").mockResolvedValue([{ task: { ...task, title: "Login da loja" }, hits: [] }]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/search?q=login"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  const results = within(await screen.findByRole("list", { name: "Resultados da busca" }));
  expect(await results.findByText("implementador: Login da loja")).toBeTruthy();
  expect(results.queryByText(/corrigir o login quebrado/)).toBeNull();
});

test("busca mostra as sessões locais das CLIs e leva à sessão", async () => {
  const project = { id: "p1", name: "meu app", path: "/projetos/meu-app", created_at: "2026-11-24T00:00:00Z" };
  const session = {
    task_id: null,
    id: "sessao-1",
    agent: "claude_code" as const,
    title: "migrar o banco",
    cwd: "/projetos/meu-app/api",
    updated_at_ms: Date.parse("2026-11-20T00:00:00Z"),
    archived: false,
  };
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [session], unreadable: 0 });
  vi.spyOn(api, "sessionConversation").mockResolvedValue([]);
  vi.spyOn(api, "search").mockResolvedValue([]);
  const searchSessions = vi.spyOn(api, "searchSessions").mockResolvedValue([
    { session, snippets: ["rodar a \u0002migração\u0003 do banco", "\u0002Migracao\u0003 concluída"] },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/search?q=migracao"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  const section = within(await screen.findByRole("region", { name: "Sessões locais" }));
  const results = within(await section.findByRole("list", { name: "Resultados nas sessões locais" }));
  expect((await results.findByText("migração")).tagName).toBe("MARK");
  expect(results.getByText("Migracao").tagName).toBe("MARK");
  expect(results.getByText("migrar o banco")).toBeTruthy();
  expect(results.getByText("meu app")).toBeTruthy();
  expect(section.getByRole("status").textContent).toBe("1 sessão encontrada");
  expect(searchSessions).toHaveBeenCalledWith("migracao", 30, expect.anything());
  try {
    act(() => setProjectScope("workspace:loja"));
    await waitFor(() => expect(searchSessions).toHaveBeenCalledWith("migracao", 30, expect.anything(), "workspace:loja"));
  } finally {
    act(() => setProjectScope("all"));
  }

  fireEvent.click(await section.findByRole("link"));
  await waitFor(() => expect(router.state.location.pathname).toBe("/sessions/claude_code/sessao-1"));
});

test("o que se digita enquanto a busca anterior entra na URL não se perde", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "search").mockResolvedValue([]);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/search"] }));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  const box = await screen.findByRole<HTMLInputElement>("searchbox", { name: "Buscar em tarefas e conversas" });
  fireEvent.change(box, { target: { value: "log" } });
  // A tecla seguinte cai entre a navegação pedida e a tela que a mostra.
  const unsubscribe = router.subscribe("onBeforeNavigate", () => {
    unsubscribe();
    fireEvent.change(box, { target: { value: "login" } });
  });
  await waitFor(() => expect(router.state.location.search).toMatchObject({ q: "log" }));
  await waitFor(() => expect(router.state.location.search).toMatchObject({ q: "login" }));
  expect(box.value).toBe("login");
  // Uma busca que vem de fora (a paleta) ainda troca o texto.
  await act(() => router.navigate({ to: "/search", search: { q: "senha" } }));
  await waitFor(() => expect(box.value).toBe("senha"));
});

test("o filtro Quem pediu vai na busca e na URL, e o achado que só citou o termo diz isso", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const sessions = vi.spyOn(api, "searchSessions").mockResolvedValue([]);
  const search = vi.spyOn(api, "search").mockResolvedValue([{ task, hits: [
    { seq: 2, kind: "user_message", snippet: "#7 \u0002login\u0003", origin: "automation", cited: true },
    { seq: 4, kind: "message", snippet: "o \u0002login\u0003 voltou" },
  ] }]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/search?q=login&origin=automation"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  const results = within(await screen.findByRole("list", { name: "Resultados da busca" }));
  expect((await results.findAllByText(/citou/)).map((tag) => tag.textContent)).toEqual(["Automação · citou"]);
  expect(search).toHaveBeenCalledWith("login", 50, expect.anything(), undefined, "automation");
  expect(sessions).not.toHaveBeenCalled();
  expect(screen.getByText("As sessões locais ficam fora deste filtro.")).toBeTruthy();
  const act = await createAgent().act({ steps: [{ ref: "Quem pediu", action: "setValue", args: ["Workflows"] }] });
  expect(act.ok, act.error?.message).toBe(true);
  await waitFor(() => expect(search).toHaveBeenLastCalledWith("login", 50, expect.anything(), undefined, "workflow"));
  expect(router.state.location.search).toMatchObject({ q: "login", origin: "workflow" });
});
