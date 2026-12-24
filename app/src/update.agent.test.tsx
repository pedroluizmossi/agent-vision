// A atualização do agent-vision: o aviso, o download pelo shell e a espera pelas tarefas (ADR 0062).
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Task, type UpdateStatus } from "@/api";
import { isNewer, updater, type UpdateSupport } from "@/lib/update";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const status: UpdateStatus = {
  enabled: true, current: "0.27.0", latest: "0.28.0", available: true, notes_url: "https://github.com/x/releases/tag/v0.28.0", checked_at: null, error: null,
};
const deb: UpdateSupport = { version: "0.27.0", package: "deb", asks_password: true };
const running = { ...taskDefaults, id: "t1", agent: "claude_code", prompt: "p", cwd: "/p", status: "running" } as Task;

let answers: Record<string, () => unknown>;
let progress: ((event: { payload: unknown }) => void) | null;
const invoke = vi.fn(async (command: string) => answers[command]?.());

function desktop(support: UpdateSupport, embedded = true) {
  answers = {
    update_support: () => support, daemon_embedded: () => embedded, update_download: () => "0.28.0", update_install: () => undefined,
  };
  vi.stubGlobal("__TAURI__", {
    core: { invoke },
    event: { listen: async (event: string, fn: typeof progress) => {
      if (event === "av://update-progress") progress = fn;
      return () => {};
    } },
  });
}

let tasks: Task[];

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  invoke.mockClear();
  updater.reset();
  progress = null;
  tasks = [];
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => filter?.status === "queued" ? [] : tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "update").mockResolvedValue(status);
});

afterEach(() => {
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

const press = async (name: string) => fireEvent.click(await screen.findByRole("button", { name }));

test("compara as versões por número", () => {
  expect(isNewer("0.28.0", "0.27.9")).toBe(true);
  expect(isNewer("0.10.0", "0.9.0")).toBe(true);
  expect(isNewer("0.27.0", "0.27.0") || isNewer("0.26.0", "0.27.0") || isNewer("lixo", "0.1.0") || isNewer("1.0.0", null)).toBe(false);
});

test("baixa, avisa o que para e instala só no clique", async () => {
  desktop(deb);
  tasks = [running];
  let finish: (version: string) => void = () => {};
  answers.update_download = () => new Promise((resolve) => { finish = resolve; });
  renderApp();
  await press("agent-vision 0.28.0 disponível");
  await screen.findByText("Você usa a 0.27.0.");
  await press("Baixar");
  await waitFor(() => expect(progress).not.toBeNull());
  act(() => progress!({ payload: { downloaded: 50_000_000, total: 200_000_000 } }));
  await screen.findByText(/50 MB de 200 MB/);
  act(() => finish("0.28.0"));
  await screen.findByText("1 tarefa em andamento será interrompida.");
  await screen.findByText("O sistema vai pedir a senha de administrador.");
  expect(invoke).not.toHaveBeenCalledWith("update_install");
  await press("Reiniciar e atualizar");
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("update_install"));
});

test("espera as tarefas terminarem, e a falha do daemon não conta como livre", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    desktop({ ...deb, package: "appimage", asks_password: false });
    tasks = [running];
    renderApp();
    await press("agent-vision 0.28.0 disponível");
    await press("Baixar");
    await press("Quando as tarefas terminarem");
    await screen.findByText(/A instalação começa sozinha/);
    vi.spyOn(api, "tasks").mockRejectedValue(new Error("fora do ar"));
    await act(() => vi.advanceTimersByTimeAsync(6000));
    expect(invoke).not.toHaveBeenCalledWith("update_install");
    vi.spyOn(api, "tasks").mockResolvedValue([]);
    await act(() => vi.advanceTimersByTimeAsync(6000));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("update_install"));
  } finally {
    vi.useRealTimers();
  }
});

test("a instalação que falha diz por que e deixa tentar de novo", async () => {
  desktop(deb);
  answers.update_install = () => Promise.reject("senha cancelada");
  renderApp();
  await press("agent-vision 0.28.0 disponível");
  await press("Baixar");
  await press("Reiniciar e atualizar");
  expect((await screen.findByRole("alert")).textContent).toContain("senha cancelada");
  await screen.findByRole("button", { name: "Reiniciar e atualizar" });
});

test("sem pacote o app abre a página da release, e o daemon separado se atualiza pela CLI", async () => {
  desktop({ ...deb, package: null }, false);
  renderApp();
  await press("agent-vision 0.28.0 disponível");
  await screen.findByText(/não foi instalado por um pacote/);
  await screen.findByText("av update --restart");
  expect(screen.queryByRole("button", { name: "Baixar" })).toBeNull();
  await press("Abrir a página da release");
  expect(invoke).toHaveBeenCalledWith("open_url", { url: status.notes_url });
});

test("pular a versão esconde o aviso, e a procura desligada não pergunta nada", async () => {
  desktop(deb);
  renderApp();
  await press("agent-vision 0.28.0 disponível");
  await press("Pular esta versão");
  await waitFor(() => expect(screen.queryByRole("button", { name: "agent-vision 0.28.0 disponível" })).toBeNull());
  expect(localStorage.getItem("av.update.skipped")).toBe("0.28.0");
});

test("com a procura desligada, ninguém consulta", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", updateCheck: false }));
  desktop(deb);
  renderApp();
  await screen.findByRole("navigation", { name: /./ }).catch(() => null);
  await new Promise((resolve) => setTimeout(resolve, 300));
  expect(api.update).not.toHaveBeenCalled();
});
