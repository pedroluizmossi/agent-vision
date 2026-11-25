import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type UsageRow } from "@/api";
import { createAppRouter } from "@/router";

const agent = createAgent();

function today(offset = 0) {
  const d = new Date();
  d.setDate(d.getDate() - offset);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

const rows: UsageRow[] = [
  { day: today(), agent: "claude_code", model: "opus", cwd: "/projetos/meu app", tasks: 3, failed: 1, cost_usd: 4.5, duration_s: 3600, tokens_in: 12000, tokens_out: 800 },
  { day: today(1), agent: "codex", model: null, cwd: "/tmp/avulso", tasks: 1, failed: 0, cost_usd: 0.5, duration_s: 1800 },
];

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("tela de uso mostra totais, gráfico e tabela e troca o agrupamento", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  const usage = vi.spyOn(api, "usage").mockResolvedValue(rows);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("link", { name: "Uso" }));
  await screen.findByRole("heading", { name: "Uso e custo" });
  const totals = within((await screen.findByText("Custo total")).closest("dl")!);
  await waitFor(() => expect(totals.getByText("US$ 5,00")).toBeTruthy());
  expect(totals.getByText("25%")).toBeTruthy();
  expect(totals.getByText("12.000 / 800")).toBeTruthy();
  const calendar = screen.getByRole("img", { name: /^Calendário de atividade; dia mais cheio / });
  const cells = calendar.querySelectorAll("[data-level]");
  expect(cells.length).toBeGreaterThanOrEqual(7);
  expect(calendar.querySelector('[data-level="4"]')).toBeTruthy();
  expect(usage).toHaveBeenCalledWith(30);

  const table = within(screen.getByRole("table"));
  expect(table.getByText("meu app")).toBeTruthy();
  expect(table.getByText("Fora de projetos")).toBeTruthy();
  expect(screen.getAllByRole("listitem", { name: /US\$/ })).toHaveLength(30);

  await act(async () => {
    const result = await agent.act({ steps: [{ ref: "Agrupar por", action: "setValue", args: ["Agent"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
  await waitFor(() => expect(within(screen.getByRole("table")).getByText("Codex")).toBeTruthy());
  await act(async () => {
    const result = await agent.act({ steps: [{ ref: "Período", action: "setValue", args: ["7 dias"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
  await waitFor(() => expect(usage).toHaveBeenCalledWith(7));
  expect(JSON.parse(localStorage.getItem("av.usage")!)).toMatchObject({ period: 7, group: "agent" });
});

test("com teto diário, a tela de uso mostra quanto já foi gasto nas últimas 24 h", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({
    version: "0.1.0", addr: "127.0.0.1:7317", pid: 1, executable: null, started_at: "2026-11-24T00:00:00Z",
    db_path: "/x.db", worktrees: "/w", mcp_url: null,
    limits: { max_depth: 2, max_active: 4, max_cost: null, max_running: null, max_daily_cost: 5 },
    spent_last_day: 6.5,
  } as never);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/usage"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  const meter = await screen.findByRole("meter", { name: "Teto de gasto diário (últimas 24 h)" });
  expect(meter.getAttribute("aria-valuenow")).toBe("5");
  expect(screen.getByText(/6,50 de US\$\s5,00/)).toBeTruthy();
});

test("baixar CSV da tela de uso respeita o agrupamento e o separador escolhido", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue(rows);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  const blobs: Blob[] = [];
  const names: string[] = [];
  vi.stubGlobal("URL", Object.assign(URL, {
    createObjectURL: vi.fn((blob: Blob) => {
      blobs.push(blob);
      return "blob:uso";
    }),
    revokeObjectURL: vi.fn(),
  }));
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
    names.push(this.download);
  });
  const read = async (blob: Blob) => new TextDecoder("utf-8", { ignoreBOM: true }).decode(await blob.arrayBuffer());
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/usage"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  await waitFor(() => expect(within(screen.getByRole("table")).getByText("meu app")).toBeTruthy());

  fireEvent.click(screen.getByRole("button", { name: "Baixar CSV" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Por dia" }));
  await waitFor(() => expect(blobs).toHaveLength(1));
  expect(names[0]).toBe(`agent-vision-uso-${today()}.csv`);
  expect(await read(blobs[0])).toBe(
    "﻿Dia;Projeto;Tarefas;Falhas;Custo (US$);Horas\r\n" +
      `${today(1)};Fora de projetos;1;0;0,5;0,5\r\n` +
      `${today()};meu app;3;1;4,5;1\r\n`,
  );

  fireEvent.click(screen.getByRole("button", { name: "Baixar CSV" }));
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "Vírgula (,) e ponto decimal" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Detalhado" }));
  await waitFor(() => expect(blobs).toHaveLength(2));
  expect((await read(blobs[1])).split("\r\n")).toEqual([
    "﻿day,agent,model,project,cwd,tasks,failed,cost_usd,duration_s,tokens_in,tokens_out",
    `${today()},claude_code,opus,meu app,/projetos/meu app,3,1,4.5,3600,12000,800`,
    `${today(1)},codex,,,/tmp/avulso,1,0,0.5,1800,0,0`,
    "",
  ]);
  expect(JSON.parse(localStorage.getItem("av.usage")!)).toMatchObject({ csvSeparator: "comma" });
});

test("a tela de uso lista as ferramentas mais usadas por agent", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  const tools = vi.spyOn(api, "toolUsage").mockResolvedValue([
    { agent: "claude_code", tool: "Bash", calls: 12, tasks: 4 },
    { agent: "claude_code", tool: "Read", calls: 3, tasks: 2 },
    { agent: "codex", tool: "shell", calls: 1, tasks: 1 },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/usage"] }))} /></QueryClientProvider>);
  const claude = within(await screen.findByRole("region", { name: "Ferramentas do Claude Code" }));
  expect(claude.getByText("Bash")).toBeTruthy();
  expect(claude.getByText("12 chamadas em 4 tarefas")).toBeTruthy();
  expect(within(screen.getByRole("region", { name: "Ferramentas do Codex" })).getByText("1 chamada em 1 tarefas")).toBeTruthy();
  expect(tools).toHaveBeenCalledWith(30);
});

test("a tela de uso mostra os limites do plano e o equivalente em API das assinaturas", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([
    { day: today(), agent: "codex", model: "gpt-6.2-sol", cwd: "/tmp/x", tasks: 2, failed: 0, cost_usd: 0, duration_s: 60, api_equivalent_usd: 3.2 },
  ]);
  vi.spyOn(api, "limits").mockResolvedValue([
    {
      agent: "codex",
      plan: "plus",
      updated_at: new Date().toISOString(),
      limits: [{ window: "weekly", used_percent: 62, resets_at: new Date(Date.now() + 86_400_000).toISOString(), status: "allowed" }],
    },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/usage"] }))} /></QueryClientProvider>);

  const totals = within((await screen.findByText("Custo total")).closest("dl")!);
  expect(await totals.findByText("~US$ 3,20")).toBeTruthy();
  expect(totals.getByText("Equivalente em API (assinaturas)")).toBeTruthy();
  const limits = within(await screen.findByRole("region", { name: "Limites do plano" }));
  const codex = within(await limits.findByRole("listitem", { name: "Codex" }));
  expect(codex.getByText("plano plus")).toBeTruthy();
  expect(codex.getByRole("meter", { name: "Semanal" }).getAttribute("aria-valuenow")).toBe("62");
});
