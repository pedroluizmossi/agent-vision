import { taskCountsDefaults } from "@/test/fixtures";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type DaemonHealth } from "@/api";
import { createAppRouter } from "@/router";
import { CLOSE_REQUESTED, type CloseRequest } from "@/lib/tauri";
import { APP_VERSION } from "@/lib/version";

let handler: ((event: { payload: CloseRequest }) => void) | null = null;
const invoke = vi.fn(async (_command: string): Promise<unknown> => undefined);

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  handler = null;
  invoke.mockReset();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  vi.stubGlobal("__TAURI__", {
    core: { invoke },
    event: {
      listen: async (event: string, fn: (event: { payload: CloseRequest }) => void) => {
        if (event === CLOSE_REQUESTED) handler = fn;
        return () => {};
      },
    },
  });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "health").mockResolvedValue({ ok: true, version: APP_VERSION, started_by: "cli" });
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
}

const counts = (running: number) => ({ ...taskCountsDefaults, running });

test("fecha direto quando não há nada a perder", async () => {
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(2));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  // Daemon de fora: as tarefas continuam rodando depois de fechar.
  handler!({ payload: { embedded: false } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
  expect(invoke).toHaveBeenCalledWith("close_ack");
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("com o daemon embutido e tarefas rodando, pergunta antes de fechar", async () => {
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(2));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: true } });
  const dialog = await screen.findByRole("alertdialog", { name: "Fechar o agent-vision?" });
  expect(within(dialog).getByText(/2 tarefas estão rodando/)).toBeTruthy();
  // Fechar também para os chats, até os da Ajuda.
  expect(api.taskCounts).toHaveBeenCalledWith({ chat: "all" });
  expect(invoke).not.toHaveBeenCalledWith("confirm_close");

  fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(invoke).not.toHaveBeenCalledWith("confirm_close");

  handler!({ payload: { embedded: true } });
  fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Fechar mesmo assim" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
});

test("com o daemon embutido, conta os serviços com processo", async () => {
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(0));
  const base = {
    project_id: "p1", command: "pnpm dev", cwd: "", env: {}, created_at: "", updated_at: "", exit_code: null, port: null, started_by: null,
  };
  vi.mocked(api.services).mockResolvedValue([
    { ...base, id: "s1", name: "API", status: "running", pid: 1, started_at: "2026-11-27T10:00:00Z" },
    { ...base, id: "s2", name: "Front", status: "stopping", pid: 2, started_at: "2026-11-27T10:00:00Z" },
    { ...base, id: "s3", name: "Worker", status: "exited", pid: null, started_at: "2026-11-27T10:00:00Z" },
    // `ready` (saúde respondendo) também tem processo.
    { ...base, id: "s4", name: "Pedidos", status: "ready", pid: 4, port: 8080, started_at: "2026-11-27T10:00:00Z" },
  ]);
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: true } });
  const dialog = await screen.findByRole("alertdialog", { name: "Fechar o agent-vision?" });
  expect(within(dialog).getByText(/3 serviços estão rodando/)).toBeTruthy();

  // Daemon de fora: os serviços seguem rodando nele.
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  handler!({ payload: { embedded: false } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
});

/** O daemon que o app abriu num processo próprio, com o que está acontecendo nele. */
function own(change: Partial<DaemonHealth> = {}) {
  // Com outra versão, o app trocaria o daemon sozinho e também chamaria o `shutdown`.
  vi.mocked(api.health).mockResolvedValue({
    ok: true, version: APP_VERSION, started_by: "app", tasks: { running: 0, queued: 0, processes: 0 }, services: 0, terminals: 0, automations: 0, ...change,
  });
  return vi.spyOn(api, "shutdown").mockResolvedValue({ ok: true });
}

async function closeWindow(settings: Record<string, unknown> = {}) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", ...settings }));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: false } });
}

const closed = () => waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
const busy = { tasks: { running: 2, queued: 1, processes: 3 }, services: 1, automations: 1 };
const KEEP = "Deixar os agents trabalhando?";

test("sem nada rodando nem programado, o daemon do app encerra junto", async () => {
  const shutdown = own();
  await closeWindow();
  await closed();
  expect(shutdown).toHaveBeenCalledOnce();
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

test("com algo rodando no daemon do app, pergunta, e deixar rodando não o encerra", async () => {
  const shutdown = own(busy);
  await closeWindow();
  const dialog = await screen.findByRole("alertdialog", { name: KEEP });
  for (const text of ["3 tarefas rodando ou na fila", "1 serviço rodando", "1 agendamento, bot ou workflow ligado"]) {
    expect(within(dialog).getByText(text)).toBeTruthy();
  }
  expect(invoke).not.toHaveBeenCalledWith("confirm_close");
  fireEvent.click(within(dialog).getByRole("button", { name: "Fechar e deixar rodando" }));
  await closed();
  expect(shutdown).not.toHaveBeenCalled();
  expect(JSON.parse(localStorage.getItem("av.settings")!).closeDaemon).not.toBe("keep");
});

test("parar tudo encerra o daemon antes de fechar, e a falha aparece sem fechar", async () => {
  const shutdown = own(busy);
  shutdown.mockRejectedValueOnce(new Error("sem resposta"));
  await closeWindow();
  const dialog = await screen.findByRole("alertdialog", { name: KEEP });
  const stop = within(dialog).getByRole("button", { name: "Parar tudo e fechar" });
  fireEvent.click(stop);
  expect((await within(dialog).findByRole("alert")).textContent).toContain("sem resposta");
  expect(invoke).not.toHaveBeenCalledWith("confirm_close");
  fireEvent.click(stop);
  await closed();
  expect(shutdown).toHaveBeenCalledTimes(2);
});

test("não perguntar de novo grava a resposta antes de a janela sumir", async () => {
  own(busy);
  await closeWindow();
  const dialog = await screen.findByRole("alertdialog", { name: KEEP });
  invoke.mockImplementation(async (command: string) => {
    if (command === "confirm_close") expect(JSON.parse(localStorage.getItem("av.settings")!).closeDaemon).toBe("keep");
  });
  fireEvent.click(within(dialog).getByRole("checkbox", { name: "Não perguntar de novo" }));
  fireEvent.click(within(dialog).getByRole("button", { name: "Fechar e deixar rodando" }));
  await closed();
  expect(JSON.parse(localStorage.getItem("av.settings")!).closeDaemon).toBe("keep");
});

test.each([["keep", busy, 0], ["keep", {}, 0], ["stop", busy, 1]] as const)("com a preferência em %s, fecha sem perguntar", async (closeDaemon, load, stops) => {
  const shutdown = own(load);
  await closeWindow({ closeDaemon });
  await closed();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(shutdown).toHaveBeenCalledTimes(stops);
});

test("um terminal aberto mantém o daemon do app, sem pergunta", async () => {
  const shutdown = own({ terminals: 1 });
  await closeWindow();
  await closed();
  expect(shutdown).not.toHaveBeenCalled();
});

test("um daemon que não responde não segura a janela", async () => {
  const shutdown = own(busy);
  vi.mocked(api.health).mockReturnValue(new Promise(() => {}));
  await closeWindow();
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"), { timeout: 4000 });
  expect(shutdown).not.toHaveBeenCalled();
});

const withTray = (shown: boolean) => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", closeToTray: true }));
  invoke.mockImplementation(async (command) => (command === "tray_set" || command === "tray_hide" ? shown : undefined));
};

test("com a preferência ligada, fechar esconde na bandeja, mesmo com tarefas rodando", async () => {
  withTray(true);
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(2));
  renderApp();
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("tray_set", { enabled: true, show: "Abrir o agent-vision", quit: "Sair" }));
  handler!({ payload: { embedded: true, quit: false } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("tray_hide"));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(invoke).not.toHaveBeenCalledWith("confirm_close");
});

test("sem bandeja no sistema, fechar segue como sempre", async () => {
  withTray(false);
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(0));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: true, quit: false } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
});

test("o Sair da bandeja mostra a janela e pergunta quando há tarefas rodando", async () => {
  withTray(true);
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(1));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: true, quit: true } });
  expect(await screen.findByRole("alertdialog")).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("show_window");
  expect(invoke).not.toHaveBeenCalledWith("tray_hide");
});

async function fromTray(quit: boolean, settings: Record<string, unknown> = {}) {
  withTray(true);
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", closeToTray: true, ...settings }));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: false, quit } });
}

test("com o daemon do app trabalhando, a bandeja vem antes da pergunta", async () => {
  const shutdown = own(busy);
  await fromTray(false);
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("tray_hide"));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(invoke).not.toHaveBeenCalledWith("confirm_close");
  expect(shutdown).not.toHaveBeenCalled();
});

test("o Sair da bandeja faz a pergunta do daemon do app com a janela à vista", async () => {
  own(busy);
  await fromTray(true);
  const dialog = await screen.findByRole("alertdialog", { name: KEEP });
  expect(invoke).toHaveBeenCalledWith("show_window");
  fireEvent.click(within(dialog).getByRole("button", { name: "Fechar e deixar rodando" }));
  await closed();
});

test.each([["keep", 0], ["stop", 1]] as const)("com a preferência em %s, o Sair da bandeja fecha sem mostrar a janela", async (closeDaemon, stops) => {
  const shutdown = own(busy);
  await fromTray(true, { closeDaemon });
  await closed();
  expect(invoke).not.toHaveBeenCalledWith("show_window");
  expect(shutdown).toHaveBeenCalledTimes(stops);
});

test("com a preferência desligada, não há ícone nem bandeja", async () => {
  vi.spyOn(api, "taskCounts").mockResolvedValue(counts(0));
  renderApp();
  await waitFor(() => expect(handler).not.toBeNull());
  handler!({ payload: { embedded: true, quit: false } });
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_close"));
  expect(invoke.mock.calls.some(([command]) => command.startsWith("tray"))).toBe(false);
});
