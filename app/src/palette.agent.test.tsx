import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { KeymapSettings } from "@/components/KeymapSettings";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "corrigir o login quebrado",
  cwd: "/projetos/meu app",
  role: null,
  model: null,
  autonomy: "full",
  status: "running",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: null,
  exit_code: null,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

function setupDaemon() {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, running: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("paleta de comandos abre as páginas dos projetos e tarefas recentes", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const router = renderApp();
  await screen.findByRole("button", { name: "Paleta de comandos" });

  {
    const result = await agent.act({ steps: [{ ref: "Paleta de comandos", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  await palette.findByRole("option", { name: /corrigir o login/ });
  fireEvent.click(palette.getByRole("option", { name: /meu app/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/projects/p1"));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Paleta de comandos" })).toBeNull());

  fireEvent.click(screen.getByRole("button", { name: "Paleta de comandos" }));
  const again = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  fireEvent.click(await again.findByRole("option", { name: /corrigir o login/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${task.id}`));
});

test("os chats entram nas conversas recentes da paleta e abrem no Chat", async () => {
  setupDaemon();
  const chat: Task = { ...task, id: "c0ffee00-2222-3333-4444-555555555555", prompt: "onde fica o login?", chat: true };
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.chat ? [chat] : [task]));
  vi.spyOn(api, "task").mockImplementation(async (id) => (id === chat.id ? chat : task));
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const router = renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  fireEvent.click(await palette.findByRole("option", { name: /onde fica o login/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${chat.id}`));
});

test("atalhos de uma tecla navegam, mostram a ajuda e podem ser desligados", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const router = renderApp();
  await screen.findByRole("button", { name: "Paleta de comandos" });

  fireEvent.keyDown(document.body, { key: "g" });
  fireEvent.keyDown(document.body, { key: "b" });
  await waitFor(() => expect(router.state.location.pathname).toBe("/board"));

  fireEvent.keyDown(document.body, { key: "?" });
  const help = within(await screen.findByRole("dialog", { name: "Atalhos de teclado" }));
  expect(help.getByText("Ir para o quadro")).toBeTruthy();
  fireEvent.click(help.getByRole("button", { name: "Fechar" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Atalhos de teclado" })).toBeNull());
});

test("com os atalhos de uma tecla desligados, só a paleta responde", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", keyboardShortcuts: false }));
  const router = renderApp();
  await screen.findByRole("button", { name: "Paleta de comandos" });
  fireEvent.keyDown(document.body, { key: "g" });
  fireEvent.keyDown(document.body, { key: "b" });
  fireEvent.keyDown(document.body, { key: "?" });
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(router.state.location.pathname).toBe("/");
  expect(screen.queryByRole("dialog", { name: "Atalhos de teclado" })).toBeNull();
});

test("a paleta acha uma configuração pelas palavras de busca dela", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  for (const word of ["encurtar", "retenção"]) {
    fireEvent.change(palette.getByRole("combobox"), { target: { value: word } });
    expect(await palette.findByRole("option", { name: /Detalhe das ferramentas nas tarefas antigas/ }), word).toBeTruthy();
  }
});

test("um atalho mudado em Configurações → Atalhos passa a valer, e a mesma tecla de outra ação é avisada", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const router = renderApp();
  await screen.findByRole("button", { name: "Paleta de comandos" });

  fireEvent.keyDown(document.body, { key: "?" });
  const help = within(await screen.findByRole("dialog", { name: "Atalhos de teclado" }));
  fireEvent.click(help.getByRole("button", { name: "Personalizar" }));
  const settings = within(await screen.findByRole("dialog", { name: "Configurações" }));
  expect(settings.getByRole("tab", { name: "Atalhos" }).getAttribute("aria-selected")).toBe("true");

  // Duas teclas soltas formam uma sequência; `g h` já é da visão geral.
  const record = settings.getByRole("button", { name: "Mudar o atalho de Ir para o quadro" });
  fireEvent.click(record);
  fireEvent.keyDown(record, { key: "g" });
  fireEvent.keyDown(record, { key: "h" });
  expect(await settings.findAllByText("Mesma tecla de: Ir para a visão geral")).toHaveLength(1);

  // Com modificador, um acorde só.
  fireEvent.click(record);
  fireEvent.keyDown(record, { key: "B", ctrlKey: true, shiftKey: true });
  await waitFor(() => expect(settings.queryByText(/Mesma tecla de/)).toBeNull());
  expect(JSON.parse(localStorage.getItem("av.settings")!).keymap).toEqual({ "go.board": ["mod+shift+b"] });
  fireEvent.click(settings.getByRole("button", { name: "Fechar configurações" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Configurações" })).toBeNull());

  fireEvent.keyDown(document.body, { key: "g" });
  fireEvent.keyDown(document.body, { key: "b" });
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(router.state.location.pathname).toBe("/");
  fireEvent.keyDown(document.body, { key: "B", ctrlKey: true, shiftKey: true });
  await waitFor(() => expect(router.state.location.pathname).toBe("/board"));
});

test("com texto, a paleta lista as configurações e abre a seção certa, marcando o campo", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  expect(palette.queryByRole("option", { name: /Densidade/ })).toBeNull();
  fireEvent.change(palette.getByRole("combobox", { name: "Buscar comandos, projetos e tarefas" }), { target: { value: "densidade" } });
  fireEvent.click(await palette.findByRole("option", { name: /Densidade(?! do painel| da lateral)/ }));

  const settings = within(await screen.findByRole("dialog", { name: "Configurações" }));
  expect(settings.getByRole("tab", { name: "Layout e movimento" }).getAttribute("aria-selected")).toBe("true");
  await waitFor(() => expect(document.querySelector('[data-setting="density"]')?.hasAttribute("data-highlight")).toBe(true));
  expect(settings.getByRole("radiogroup", { name: "Densidade" })).toBeTruthy();
});

test("a paleta abre a documentação da tela inicial", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  fireEvent.change(palette.getByRole("combobox"), { target: { value: "documentação" } });
  fireEvent.click(await palette.findByRole("option", { name: /^Documentação/ }));
  const docs = within(await screen.findByRole("dialog", { name: "Documentação" }));
  expect(await docs.findByRole("heading", { name: "Visão geral" })).toBeTruthy();
});

test("a paleta encontra o guia pelos termos do cabeçalho mesmo fora da tela de origem", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  fireEvent.change(palette.getByRole("combobox"), { target: { value: "backend" } });
  fireEvent.click(await palette.findByRole("option", { name: /Arquitetura/ }));
  const docs = within(await screen.findByRole("dialog", { name: "Documentação" }));
  expect(await docs.findByRole("heading", { name: "Arquitetura" })).toBeTruthy();
});

test("o começo do id acha também um chat antigo, fora da lista de recentes", async () => {
  setupDaemon();
  const chats = Array.from({ length: 31 }, (_, i): Task => ({
    ...task, id: `c0ffee${String(i).padStart(2, "0")}-2222-3333-4444-555555555555`, prompt: `chat ${i}`, chat: true,
    created_at: `2026-11-${String(30 - Math.floor(i / 2)).padStart(2, "0")}T${i % 2 ? "01" : "02"}:00:00Z`,
  }));
  const oldest = chats[30]!;
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.chat ? chats : []));
  vi.spyOn(api, "task").mockResolvedValue(oldest);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const router = renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  await palette.findByRole("option", { name: /chat 0/ });
  fireEvent.change(palette.getByRole("combobox"), { target: { value: oldest.id.slice(0, 8) } });
  fireEvent.click(await palette.findByRole("option", { name: /Abrir/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${oldest.id}`));
});

test("a ajuda de atalhos lista também os que só valem na conversa, no arquivo e no terminal", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  renderApp();
  await screen.findByRole("button", { name: "Paleta de comandos" });
  fireEvent.keyDown(document.body, { key: "?" });
  const help = within(await screen.findByRole("dialog", { name: "Atalhos de teclado" }));
  expect(within(help.getByRole("region", { name: "Num terminal" })).getByText("Buscar no terminal")).toBeTruthy();
  expect(help.getByRole("region", { name: "Na conversa" })).toBeTruthy();
  expect(help.getByRole("region", { name: "Num arquivo aberto" })).toBeTruthy();
});

test("o filtro dos atalhos acha a tecla como ela aparece, Ctrl e não mod", async () => {
  render(<KeymapSettings value={{}} onChange={() => {}} />);
  const field = screen.getByRole("textbox");
  fireEvent.input(field, { target: { value: "ctrl+shift+f" } });
  expect(screen.getByText("Buscar no terminal")).toBeTruthy();
  fireEvent.input(field, { target: { value: "ctrl shift f" } });
  expect(screen.getByText("Buscar no terminal")).toBeTruthy();
});
