// O daemon do app num processo próprio (ADR 0112): a abertura, a volta depois de uma queda e a troca de versão.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { daemonProcess } from "@/lib/daemon";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";
import { APP_VERSION } from "@/lib/version";

const OLD = "0.0.1";
const OFFLINE = /Sem conexão com o daemon/;
const PREPARING = /copiando o banco antes de abrir/;
const running = { ...taskDefaults, id: "t1", agent: "claude_code", prompt: "p", cwd: "/p", status: "running" } as Task;

/** O daemon de mentira: as conexões abrem só com ele no ar, e `version` é a que ele responde. */
const daemon = { up: true, version: APP_VERSION, startedBy: "app" as "app" | "cli" };
let sockets: { onclose?: (event: { code: number }) => void }[];
let start: () => Promise<boolean>;
/** Responde quando o app sabe que daemon usa. */
let embedded: () => Promise<boolean>;
/** O daemon está copiando o banco. */
let preparing: boolean;
const invoke = vi.fn(async (command: string) => {
  if (command === "daemon_embedded") return embedded();
  if (command === "daemon_preparing") return preparing;
  if (command === "update_support") return { version: APP_VERSION, package: "appimage", asks_password: false };
  if (command === "daemon_start") return start();
  return undefined;
});
const starts = () => invoke.mock.calls.filter(([command]) => command === "daemon_start").length;

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", updateCheck: false }));
  daemonProcess.reset();
  Object.assign(daemon, { up: true, version: APP_VERSION, startedBy: "app" });
  sockets = [];
  start = async () => {
    Object.assign(daemon, { up: true, version: APP_VERSION });
    return false;
  };
  embedded = async () => false;
  preparing = false;
  invoke.mockClear();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onclose?: (event: { code: number }) => void;
    constructor() {
      sockets.push(this);
      queueMicrotask(() => (daemon.up ? this.onopen?.() : this.onclose?.({ code: 1006 })));
    }
    send() {}
    close() {}
  });
  vi.stubGlobal("__TAURI__", { core: { invoke }, event: { listen: async () => () => {} } });
  vi.spyOn(api, "health").mockImplementation(async () => {
    if (!daemon.up) throw new Error("fora do ar");
    return { ok: true, version: daemon.version, started_by: daemon.startedBy };
  });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp() {
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
}

const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
/** A conexão que estava aberta cai: `1001` é a despedida de quem parou a pedido, `1006` é uma queda. */
async function drop(code: number) {
  daemon.up = false;
  await act(async () => sockets.at(-1)!.onclose?.({ code }));
}
async function online() {
  renderApp();
  await screen.findByText("conectado");
  await waitFor(() => expect(api.health).toHaveBeenCalled());
  await pass(100);
}

test("enquanto o daemon abre junto com o app, a janela não diz que ele está fora do ar", async () => {
  daemon.up = false;
  let opened = () => {};
  embedded = () => new Promise((resolve) => (opened = () => resolve(false)));
  renderApp();
  await screen.findByText("conectando…");
  await pass(60_000);
  expect(screen.queryByText(OFFLINE) ?? screen.queryByText(PREPARING)).toBeNull();
  // Uma conexão recusada atrasaria a que vai dar certo.
  expect(sockets).toHaveLength(0);
  preparing = true;
  await pass(400);
  await screen.findByText(PREPARING);
  await act(async () => opened());
  daemon.up = true;
  await pass(400);
  await screen.findByText("conectado");
});

test("o daemon que o app não conseguiu abrir aparece fora do ar", async () => {
  daemon.up = false;
  renderApp();
  await pass(1000);
  expect(screen.queryByText(OFFLINE)).toBeNull();
  await pass(2000);
  await screen.findByText(OFFLINE);
});

test("o daemon do app que cai é aberto de novo, e a janela reconecta na hora", async () => {
  await online();
  await drop(1006);
  await screen.findByText(OFFLINE);
  expect(starts()).toBe(0);
  await pass(4100);
  expect(starts()).toBe(1);
  expect(screen.getByText("conectado")).toBeTruthy();
  expect(screen.queryByText(OFFLINE)).toBeNull();
});

test("o que cai sempre não é aberto para sempre", async () => {
  await online();
  start = async () => false;
  await drop(1006);
  await pass(60_000);
  expect(starts()).toBe(3);
  expect(screen.getByRole("button", { name: "Abrir o daemon" })).toBeTruthy();
});

test.each([["parou a pedido", 1001, "app"], ["é de fora", 1006, "cli"]] as const)("o daemon que %s só abre com um clique", async (_, code, startedBy) => {
  daemon.startedBy = startedBy;
  await online();
  await drop(code);
  await pass(20_000);
  expect(starts()).toBe(0);
  start = () => Promise.reject("a porta está ocupada");
  fireEvent.click(screen.getByRole("button", { name: "Abrir o daemon" }));
  await screen.findByText(/Não deu certo: a porta está ocupada/);
});

test("depois de atualizar o app, o daemon dele troca sozinho quando não há nada rodando", async () => {
  daemon.version = OLD;
  const shutdown = vi.spyOn(api, "shutdown").mockImplementation(async () => {
    await drop(1001);
    return { ok: true };
  });
  let ready = () => {};
  start = () => new Promise((resolve) => {
    ready = () => {
      Object.assign(daemon, { up: true, version: APP_VERSION });
      resolve(false);
    };
  });
  renderApp();
  await screen.findByText(`Trocando o daemon pela versão ${APP_VERSION}…`);
  await waitFor(() => expect(starts()).toBe(1));
  // É na troca que o daemon novo copia o banco.
  preparing = true;
  await pass(400);
  await screen.findByText(PREPARING);
  preparing = false;
  await pass(400);
  await screen.findByText(`Trocando o daemon pela versão ${APP_VERSION}…`);
  await act(async () => ready());
  await screen.findByText("conectado");
  expect(shutdown).toHaveBeenCalledOnce();
  await pass(10_000);
  expect(screen.queryByText(/o daemon ainda na/)).toBeNull();
  expect([shutdown.mock.calls.length, starts()]).toEqual([1, 1]);
});

test("com algo rodando, a troca espera, e trocar agora pede confirmação", async () => {
  daemon.version = OLD;
  vi.mocked(api.tasks).mockImplementation(async (_limit, _before, filter) => (filter?.status === "running" ? [running] : []));
  const shutdown = vi.spyOn(api, "shutdown").mockImplementation(async () => {
    daemon.up = false;
    return { ok: true };
  });
  renderApp();
  await screen.findByText(`O app está na ${APP_VERSION} e o daemon ainda na ${OLD}. Ele troca sozinho quando não houver tarefa, serviço nem terminal rodando.`);
  await pass(20_000);
  expect(shutdown).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Trocar agora" }));
  const dialog = await screen.findByRole("alertdialog", { name: "Trocar o daemon agora?" });
  expect(within(dialog).getByText("1 tarefa em andamento será interrompida.")).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: "Parar e trocar" }));
  await waitFor(() => expect(shutdown).toHaveBeenCalledOnce());
  await waitFor(() => expect(starts()).toBe(1));
});

test("a troca que não adianta não é repetida sozinha", async () => {
  daemon.version = OLD;
  const shutdown = vi.spyOn(api, "shutdown").mockRejectedValue(new Error("recusado"));
  renderApp();
  await screen.findByText(/Não deu certo: recusado/);
  await pass(30_000);
  expect(shutdown).toHaveBeenCalledOnce();
});
