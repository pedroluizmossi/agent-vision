import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AgentLimits, type Project, type Task, type UsageRow } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, usageRowDefaults, taskCountsDefaults } from "@/test/fixtures";


const projects: Project[] = [
  { id: "p1", name: "app", path: "/home/dev/app", created_at: "2026-11-24T00:00:00Z" },
  { id: "p2", name: "lib", path: "/home/dev/lib", created_at: "2026-11-24T00:00:00Z" },
];

const created: Task = { ...taskDefaults,
  id: "99999999-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "corrija o teste",
  cwd: "/home/dev/lib",
  role: null,
  model: null,
  autonomy: "read_only",
  status: "queued",
  created_at: "2026-11-24T00:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: null,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 0,
};

const usage: UsageRow[] = [
  { ...usageRowDefaults, day: "2026-11-24", agent: "claude_code", model: "opus", cwd: "/home/dev/app", tasks: 3, failed: 1, cost_usd: 3, duration_s: 300 },
  { ...usageRowDefaults, day: "2026-11-23", agent: "claude_code", model: null, cwd: "/home/dev/app", tasks: 1, failed: 0, cost_usd: 1, duration_s: 100 },
  { ...usageRowDefaults, day: "2026-11-23", agent: "codex", model: null, cwd: "/home/dev/lib", tasks: 2, failed: 0, cost_usd: 0.5, duration_s: 90 },
];

class FakeSocket {
  static last: FakeSocket | null = null;
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    FakeSocket.last = this;
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem(
    "av.settings",
    JSON.stringify({ language: "pt-BR", agent: "codex", autonomy: "read_only" }),
  );
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(created);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "", binary: "claude", path: null, available: true },
    { kind: "codex", label: "", binary: "codex", path: null, available: true },
    { kind: "omp", label: "", binary: "omp", path: null, available: true },
  ]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue(usage);
});

const inHours = (h: number) => new Date(Date.now() + h * 3_600_000).toISOString();

const limits: AgentLimits[] = [
  {
    agent: "claude_code",
    updated_at: new Date().toISOString(),
    limits: [
      { window: "five_hour", used_percent: 85, resets_at: inHours(2), status: "warning" },
      { window: "weekly", used_percent: 30, resets_at: inHours(72), status: "allowed" },
    ],
  },
  {
    agent: "codex",
    updated_at: new Date().toISOString(),
    // O reset já passou: a janela recomeçou.
    limits: [{ window: "five_hour", used_percent: 100, resets_at: inHours(-1), status: "rejected" }],
  },
];

afterEach(() => vi.unstubAllGlobals());

function renderApp(path = "/") {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}


test("limites do plano mostram o uso de cada janela e o horário do reset", async () => {
  vi.spyOn(api, "limits").mockResolvedValue(limits);
  renderApp("/usage");
  const panel = within(await screen.findByRole("region", { name: "Limites do plano" }));
  const claude = within(await panel.findByRole("listitem", { name: "Claude Code" }));
  const five = claude.getByRole("meter", { name: "5 horas" });
  expect(five.getAttribute("aria-valuenow")).toBe("85");
  expect(claude.getByRole("meter", { name: "Semanal" }).getAttribute("aria-valuenow")).toBe("30");
  expect(claude.getAllByText(/^Renova (hoje|em \d+\/\d+) às \d{2}:\d{2}\.$/)).toHaveLength(2);
  const codex = within(panel.getByRole("listitem", { name: "Codex" }));
  // Todas as janelas renovadas desde a última leitura: uma linha só, sem barra zerada.
  expect(codex.queryByRole("meter")).toBeNull();
  expect(codex.getByText("Sem uso registrado desde a renovação (5 horas).")).toBeTruthy();

  // O daemon avisa um limite novo pelo WebSocket: só a linha daquele agent muda.
  act(() => {
    FakeSocket.last?.onmessage?.({
      data: JSON.stringify({
        kind: "limits_updated",
        data: { agent: "codex", updated_at: new Date().toISOString(), limits: [{ window: "weekly", used_percent: null, resets_at: inHours(5), status: "rejected" }] },
      }),
    });
  });
  const updated = within(await panel.findByRole("listitem", { name: "Codex" }));
  expect(await updated.findByText("Limite atingido")).toBeTruthy();
  expect(updated.getByText(/^Limite atingido\. Renova (hoje|em)/)).toBeTruthy();
  expect(panel.getByRole("listitem", { name: "Claude Code" })).toBeTruthy();
});

test("cada conta do Claude Code tem os próprios limites", async () => {
  const at = new Date().toISOString();
  vi.spyOn(api, "limits").mockResolvedValue([
    { agent: "claude_code", account: "claude", updated_at: at, limits: [{ window: "five_hour", used_percent: 55, resets_at: inHours(2), status: "allowed" }] },
    { agent: "claude_code", account: "claude-work", updated_at: at, limits: [{ window: "five_hour", used_percent: 10, resets_at: inHours(2), status: "allowed" }] },
  ]);
  renderApp("/usage");
  const panel = within(await screen.findByRole("region", { name: "Limites do plano" }));
  const main = within(await panel.findByRole("listitem", { name: "Claude Code · claude" }));
  expect(main.getByRole("meter", { name: "5 horas" }).getAttribute("aria-valuenow")).toBe("55");
  const work = within(panel.getByRole("listitem", { name: "Claude Code · claude-work" }));
  expect(work.getByRole("meter", { name: "5 horas" }).getAttribute("aria-valuenow")).toBe("10");

  // O aviso de uma conta não troca a outra.
  act(() => {
    FakeSocket.last?.onmessage?.({
      data: JSON.stringify({
        kind: "limits_updated",
        data: { agent: "claude_code", account: "claude-work", updated_at: at, limits: [{ window: "five_hour", used_percent: 40, resets_at: inHours(2), status: "allowed" }] },
      }),
    });
  });
  await waitFor(() =>
    expect(within(panel.getByRole("listitem", { name: "Claude Code · claude-work" })).getByRole("meter", { name: "5 horas" }).getAttribute("aria-valuenow")).toBe("40"));
  expect(within(panel.getByRole("listitem", { name: "Claude Code · claude" })).getByRole("meter", { name: "5 horas" }).getAttribute("aria-valuenow")).toBe("55");
});

test("sem limites informados, o bloco explica de onde eles vêm", async () => {
  vi.spyOn(api, "limits").mockResolvedValue([]);
  renderApp("/usage");
  const panel = within(await screen.findByRole("region", { name: "Limites do plano" }));
  expect(await panel.findByText(/Nenhum limite informado ainda/)).toBeTruthy();
});

async function delegateOptions() {
  const box = within(await screen.findByRole("region", { name: "Em que vamos trabalhar?" }));
  fireEvent.click(box.getByRole("radio", { name: "Delegar" }));
  fireEvent.click(box.getByRole("button", { name: "Mais opções" }));
  return box;
}

async function openDelegate() {
  const quick = await delegateOptions();
  await waitFor(() => expect((quick.getByRole("button", { name: "Delegar tarefa" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(quick.getByRole("button", { name: "Delegar tarefa" }));
  return within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
}

test("o delegar avisa quando o agent escolhido está perto do limite do plano", async () => {
  vi.spyOn(api, "limits").mockResolvedValue([
    { agent: "codex", updated_at: new Date().toISOString(), limits: [{ window: "five_hour", used_percent: 92, resets_at: inHours(1), status: "allowed" }] },
  ]);
  renderApp();
  const dialog = await openDelegate();
  expect(await dialog.findByText(/^Codex já usou 92% do limite de 5 horas\. Renova (hoje|em)/)).toBeTruthy();
});

test("com o aviso desligado, o delegar só avisa do limite atingido", async () => {
  localStorage.setItem(
    "av.settings",
    JSON.stringify({ language: "pt-BR", agent: "codex", autonomy: "read_only", limitWarnPercent: "0" }),
  );
  vi.spyOn(api, "limits").mockResolvedValue([
    {
      agent: "codex",
      updated_at: new Date().toISOString(),
      limits: [
        { window: "five_hour", used_percent: 92, resets_at: inHours(1), status: "allowed" },
        { window: "weekly", used_percent: 100, resets_at: inHours(30), status: "rejected" },
      ],
    },
  ]);
  renderApp();
  const dialog = await openDelegate();
  expect(await dialog.findByText(/^Codex atingiu o limite semanal\. Renova (hoje|em)/)).toBeTruthy();
  expect(dialog.queryByText(/já usou/)).toBeNull();
});

test("a Início mostra só as janelas em alerta", async () => {
  vi.spyOn(api, "limits").mockResolvedValue(limits);
  renderApp();
  const panel = within(await screen.findByRole("region", { name: "Limites do plano" }));
  expect(panel.getAllByRole("meter")).toHaveLength(1);
  expect(panel.getByRole("meter", { name: "5 horas" }).getAttribute("aria-valuenow")).toBe("85");
});

test("janela semanal de um modelo do Claude Code aparece traduzida", async () => {
  vi.spyOn(api, "limits").mockResolvedValue([
    {
      agent: "claude_code",
      updated_at: new Date().toISOString(),
      limits: [{ window: "seven_day_overage_included", used_percent: 14, resets_at: inHours(120), status: "allowed" }],
    },
  ]);
  renderApp("/usage");
  const panel = within(await screen.findByRole("region", { name: "Limites do plano" }));
  expect((await panel.findByRole("meter", { name: "Semanal (Fable)" })).getAttribute("aria-valuenow")).toBe("14");
});

test("janelas com grupo do Antigravity traduzem o sufixo na tela Uso", async () => {
  vi.spyOn(api, "limits").mockResolvedValue([
    {
      agent: "agy",
      updated_at: new Date().toISOString(),
      limits: [
        { window: "Gemini Models · five_hour", used_percent: 3, resets_at: inHours(4), status: "allowed" },
        { window: "Gemini Models · weekly", used_percent: 15, resets_at: inHours(120), status: "allowed" },
      ],
    },
  ]);
  renderApp("/usage");
  const panel = within(await screen.findByRole("region", { name: "Limites do plano" }));
  const agy = within(await panel.findByRole("listitem", { name: "Antigravity" }));
  expect(agy.getByRole("meter", { name: "Gemini Models · 5 horas" }).getAttribute("aria-valuenow")).toBe("3");
  expect(agy.getByRole("meter", { name: "Gemini Models · Semanal" }).getAttribute("aria-valuenow")).toBe("15");
});
