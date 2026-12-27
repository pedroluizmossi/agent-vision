import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, usageRowDefaults, taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

const today = new Date();
const at = (hour: number, minute = 0, second = 0) =>
  new Date(today.getFullYear(), today.getMonth(), today.getDate(), hour, minute, second).toISOString();
const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1, 12).toISOString();

function makeTask(id: string, extra: Partial<Task> = {}): Task {
  return { ...taskDefaults,
    id,
    agent: "codex",
    prompt: `prompt de ${id.slice(0, 4)}`,
    cwd: "/projetos/meu app",
    role: null,
    model: null,
    autonomy: "full",
    status: "completed",
    created_at: at(0, 0, 1),
    started_at: at(0, 0, 1),
    finished_at: at(0, 2, 6),
    exit_code: 0,
    session_id: null,
    cost_usd: null,
    summary: null,
    retry_of: null,
    turns: 1,
    ...extra,
  };
}

const done = makeTask("abcdef12-2222-3333-4444-555555555555", {
  prompt: "corrigir o login quebrado",
  summary: "login corrigido e testado",
  cost_usd: 1,
});
const running = makeTask("12345678-aaaa-bbbb-cccc-dddddddddddd", {
  status: "running",
  started_at: new Date().toISOString(),
  finished_at: null,
  exit_code: null,
  cost_usd: 0.23,
});
const old = makeTask("99999999-aaaa-bbbb-cccc-dddddddddddd", { created_at: yesterday, cost_usd: 5 });
const remote = makeTask("0123abcd-0000-1111-2222-333344445555", { prompt: "tarefa antiga fora da lista" });

let tasks: Task[];

function renderApp(path = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

beforeEach(() => {
  tasks = [done, running, old];
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockImplementation((_limit, _before, filter = {}) =>
    Promise.resolve(tasks.filter((task) => !filter.status || task.status === filter.status)),
  );
  vi.spyOn(api, "task").mockImplementation((id) => {
    const found = [...tasks, remote].find((task) => task.id === id);
    return found ? Promise.resolve(found) : Promise.reject(new Error("não encontrada"));
  });
  vi.spyOn(api, "taskTree").mockImplementation((id) => Promise.resolve(tasks.filter((task) => task.id === id)));
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, running: 1, completed: 2 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("execuções paradas do quadro mostram quanto a tarefa rodou", async () => {
  renderApp("/board?view=executions");
  await waitFor(() => expect(screen.getAllByText(/^Rodou por 2\s?min 5\s?s$/)).toHaveLength(2));
  // Só as paradas ganham a duração; a que roda segue com o tempo correndo, sem "Rodou por".
  expect(screen.getAllByText(/^Rodou por /)).toHaveLength(2);
  expect(screen.getAllByTitle(/^Rodou por 2\s?min 5\s?s$/)).toHaveLength(2);
});

test("copiar o prompt e o resultado da tarefa avisa por toast", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  const success = vi.spyOn(toast, "success");
  const error = vi.spyOn(toast, "error");
  renderApp(`/tasks/${done.id}`);

  fireEvent.click(await screen.findByRole("button", { name: "Mais" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Copiar prompt" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("corrigir o login quebrado"));
  await waitFor(() => expect(success).toHaveBeenCalledWith("Copiado para a área de transferência"));

  {
    const result = await agent.act({ steps: [{ ref: "Copiar resultado", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(writeText).toHaveBeenLastCalledWith("login corrigido e testado"));

  writeText.mockRejectedValueOnce(new Error("sem permissão"));
  fireEvent.click(screen.getByRole("button", { name: "Copiar resultado" }));
  await waitFor(() => expect(error).toHaveBeenCalledWith("Não deu para copiar", { description: "sem permissão" }));
});

test("tarefa com falha copia o motivo", async () => {
  const failed = makeTask("fa11ed00-0000-1111-2222-333344445555", { status: "failed", summary: "os testes quebraram" });
  tasks = [failed];
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  renderApp(`/tasks/${failed.id}`);
  fireEvent.click(await screen.findByRole("button", { name: "Copiar motivo" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("os testes quebraram"));
});

async function openPalette(query: string) {
  await screen.findByRole("button", { name: "Paleta de comandos" });
  {
    const result = await agent.act({ steps: [{ ref: "Paleta de comandos", action: "press" }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  // O setValue do agent na paleta escolhe um comando; digitar a busca é um change no campo.
  fireEvent.change(palette.getByRole("combobox", { name: "Buscar comandos, projetos e tarefas" }), { target: { value: query } });
  return palette;
}

test("paleta abre uma tarefa carregada pelo prefixo do id", async () => {
  const router = renderApp();
  const palette = await openPalette("abcdef12");
  fireEvent.click(await palette.findByRole("option", { name: "Abrir tarefa abcdef12" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${done.id}`));
});

test("paleta busca no daemon um id completo que não está carregado", async () => {
  const router = renderApp();
  const palette = await openPalette(remote.id.replaceAll("-", ""));
  fireEvent.click(await palette.findByRole("option", { name: /^Abrir tarefa / }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${remote.id}`));
  expect(api.task).toHaveBeenCalledWith(remote.id);
});

test("paleta avisa quando nenhuma tarefa tem o id", async () => {
  const error = vi.spyOn(toast, "error");
  const router = renderApp();
  const palette = await openPalette("deadbeef-00");
  fireEvent.click(await palette.findByRole("option", { name: "Abrir tarefa deadbeef-00" }));
  await waitFor(() => expect(error).toHaveBeenCalledWith("Nenhuma tarefa com o id deadbeef-00"));
  expect(router.state.location.pathname).toBe("/");
});

test("texto que não parece id não oferece abrir tarefa", async () => {
  renderApp();
  const palette = await openPalette("login");
  await palette.findByRole("option", { name: /Buscar “login”/ });
  expect(palette.queryByRole("option", { name: /^Abrir tarefa/ })).toBeNull();
});

/** Uso das tarefas (`GET /stats/usage`) com uma linha de ontem e uma de hoje, pelo dia local do consumo. */
function mockUsage() {
  const key = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  const row = (day: string, tasks: number, cost_usd: number) => ({
    ...usageRowDefaults, day, agent: "codex" as const, model: null, cwd: "/projetos/meu app", tasks, failed: 0, cost_usd, duration_s: 0,
  });
  return vi.spyOn(api, "usage").mockImplementation(async (_days, source = "tasks") =>
    source === "tasks" ? [row(key(new Date(yesterday)), 1, 5), row(key(today), 2, 1.23)] : []);
}

test("a Atividade mostra o gasto de hoje pelo uso agregado, sem o consumo de ontem", async () => {
  mockUsage();
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Atividade: 1 item rodando" }));
  expect(await screen.findByText(/^US\$\s?1,23 hoje$/)).toBeTruthy();
});

test("gasto de hoje some com a opção desligada", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", showCostToday: false }));
  mockUsage();
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Atividade: 1 item rodando" }));
  await screen.findByRole("region", { name: "Atividade" });
  expect(screen.queryByText(/hoje$/)).toBeNull();
});
