import { setProjectScope } from "@/lib/workspaces";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type UsageRow } from "@/api";
import { createAppRouter } from "@/router";
import { usageRowDefaults, taskCountsDefaults } from "@/test/fixtures";
import { sessionDefaults } from "@/test/fixtures";

const agent = createAgent();

function today(offset = 0) {
  const d = new Date();
  d.setDate(d.getDate() - offset);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

const rows: UsageRow[] = [
  { ...usageRowDefaults, day: today(), agent: "claude_code", model: "opus", cwd: "/projetos/meu app", tasks: 3, failed: 1, cost_usd: 4.5, duration_s: 3600, tokens_in: 12000, tokens_out: 800 },
  { ...usageRowDefaults, day: today(1), agent: "codex", model: null, cwd: "/tmp/avulso", tasks: 1, failed: 0, cost_usd: 0.5, duration_s: 1800 },
];

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("tela de uso mostra totais, gráfico e tabela e troca o agrupamento", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  // Uma linha do período anterior (de 30 a 59 dias atrás) para a comparação.
  const usage = vi.spyOn(api, "usage").mockResolvedValue([
    ...rows,
    { ...usageRowDefaults, day: today(40), agent: "codex", model: null, cwd: "/tmp/avulso", tasks: 2, failed: 0, cost_usd: 2.5, duration_s: 60 },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.setItem("av.usage", JSON.stringify({ metric: "cost" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("link", { name: "Uso" }));
  await screen.findByRole("heading", { name: "Uso e custo" });
  const totals = within((await screen.findByText("Custo total")).closest("dl")!);
  await waitFor(() => expect(totals.getByText("US$ 5,00")).toBeTruthy());
  expect(totals.getByText("25%")).toBeTruthy();
  expect(totals.getByText("12.000 entrada · 800 saída")).toBeTruthy();
  // US$ 5,00 contra US$ 2,50 nos 30 dias anteriores; 4 tarefas contra 2.
  expect(totals.getAllByText("↑ 100% vs. 30 dias anteriores")).toHaveLength(2);
  const calendar = screen.getByRole("img", { name: /^Calendário de atividade; dia mais cheio / });
  const cells = calendar.querySelectorAll("[data-level]");
  expect(cells.length).toBe(365);
  expect(calendar.querySelector('[data-level="4"]')).toBeTruthy();
  // Um ano numa consulta só: período, período anterior e calendário.
  expect(usage).toHaveBeenCalledWith(365);

  const table = within(screen.getByRole("table"));
  expect(table.getByText("meu app")).toBeTruthy();
  expect(table.getByText("Fora de projetos")).toBeTruthy();
  expect(screen.getAllByRole("listitem", { name: /US\$/ })).toHaveLength(30);

  {
    const result = await agent.act({ steps: [{ ref: "Agrupar por", action: "setValue", args: ["Agent"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(within(screen.getByRole("table")).getByText("Codex")).toBeTruthy());
  {
    const result = await agent.act({ steps: [{ ref: "Período", action: "setValue", args: ["7 dias"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(screen.getAllByRole("listitem", { name: /US\$/ })).toHaveLength(7));
  // Uma consulta do ano para a tela (a de hoje é do gasto do cabeçalho).
  expect(usage.mock.calls.filter(([days]) => days === 365)).toHaveLength(1);
  expect(JSON.parse(localStorage.getItem("av.usage")!)).toMatchObject({ period: 7, group: "agent" });
  try {
    act(() => setProjectScope("none"));
    await waitFor(() => expect(totals.getByText("US$ 0,50")).toBeTruthy());
    expect(screen.queryByRole("complementary", { name: "Orçamento e limites" })).toBeNull();
    expect(screen.getByText(/Dados do espaço de trabalho escolhido no topo/)).toBeTruthy();
  } finally {
    act(() => setProjectScope("all"));
  }
});

test("limpar histórico exige confirmação e usa a origem e o intervalo selecionados", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.setItem("av.usage", JSON.stringify({ source: "sessions", period: 7 }));
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  const purge = vi.spyOn(api, "purgeUsageHistory").mockResolvedValue({ observations: 3, attempts: 0 });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/usage"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  const trigger = await screen.findByRole("button", { name: "Limpar histórico de uso" });
  fireEvent.click(trigger);
  let dialog = within(await screen.findByRole("alertdialog"));
  expect(dialog.getByText(/sessões locais dos últimos 7 dias/)).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
  expect(purge).not.toHaveBeenCalled();
  fireEvent.click(trigger);
  dialog = within(await screen.findByRole("alertdialog"));
  fireEvent.click(dialog.getByRole("button", { name: "Apagar registros de uso" }));
  await screen.findByText("Histórico de uso limpo no período selecionado.");
  expect(purge).toHaveBeenCalledOnce();
  const [scope] = purge.mock.calls[0]!;
  expect(scope.source).toBe("sessions");
  expect(scope.from).toBe(new Date(`${today(6)}T00:00`).toISOString());
  expect(Date.parse(scope.to)).toBeGreaterThan(Date.parse(scope.from));
});

test("com teto diário, a tela de uso mostra quanto já foi gasto nas últimas 24 h", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({
    version: "0.1.0", addr: "127.0.0.1:7317", pid: 1, executable: null, started_at: "2026-11-24T00:00:00Z",
    db_path: "/x.db", worktrees: "/w", mcp_url: null,
    limits: { max_depth: 2, max_active: 4, max_tree_tasks: 50, max_cost: null, max_running: null, max_daily_cost: 5 },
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

test("com teto diário e o gasto que não deu para ler, a tela de uso diz indisponível em vez de zero", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({
    version: "0.1.0", addr: "127.0.0.1:7317", pid: 1, executable: null, started_at: "2026-11-24T00:00:00Z",
    db_path: "/x.db", worktrees: "/w", mcp_url: null,
    limits: { max_depth: 2, max_active: 4, max_tree_tasks: 50, max_cost: null, max_running: null, max_daily_cost: 5 },
  });
  vi.spyOn(api, "health").mockResolvedValue({ ok: true, version: "0.1.0", spent_last_day: null, spent_last_day_error: "no such table" });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/usage"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  expect(await screen.findByText(/gasto indisponível · teto US\$\s5,00/)).toBeTruthy();
});

test("baixar CSV da tela de uso respeita o agrupamento e o separador escolhido", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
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
    "﻿day,agent,model,project,cwd,tasks,failed,cost_usd,duration_s,tokens_in,tokens_out,source,provider",
    `${today()},claude_code,opus,meu app,/projetos/meu app,3,1,4.5,3600,12000,800,task,`,
    `${today(1)},codex,,,/tmp/avulso,1,0,0.5,1800,0,0,task,`,
    "",
  ]);
  expect(JSON.parse(localStorage.getItem("av.usage")!)).toMatchObject({ csvSeparator: "comma" });
});

test("a tela de uso lista as ferramentas mais usadas por agent", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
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
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([
    { ...usageRowDefaults, day: today(), agent: "codex", model: "gpt-6.2-sol", cwd: "/tmp/x", tasks: 2, failed: 0, cost_usd: 0, duration_s: 60, api_equivalent_usd: 3.2 },
    { ...usageRowDefaults, day: today(), agent: "claude_code", model: "claude-novo", cwd: "/tmp/x", tasks: 1, failed: 0, cost_usd: 0, duration_s: 60, tokens_in: 2_000_000, unpriced_tokens: 2_000_000, source: "session" },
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

  // O custo total já soma o equivalente em API (padrão); o card separado só aparece em "só o gasto real".
  const totals = within((await screen.findByText("Custo total")).closest("dl")!);
  expect(await totals.findByText("~US$ 3,20")).toBeTruthy();
  expect(totals.getByText("inclui ~US$ 3,20 de equivalente em API")).toBeTruthy();
  expect(totals.queryByText("Equivalente em API (assinaturas)")).toBeNull();
  // Tokens de modelo sem preço ficam fora da conta, com aviso.
  expect(screen.getByRole("status").textContent).toMatch(/^2\smi tokens sem preço conhecido .*: claude-novo\.$/);
  const limits = within(await screen.findByRole("region", { name: "Limites do plano" }));
  const codex = within(await limits.findByRole("listitem", { name: "Codex" }));
  expect(codex.getByText("plano plus")).toBeTruthy();
  expect(codex.getByRole("meter", { name: "Semanal" }).getAttribute("aria-valuenow")).toBe("62");
});

function mockBase() {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
}

function renderUsage() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/usage"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

test("a legenda esconde uma série do gráfico e a tabela ordena e leva às tarefas do grupo", async () => {
  mockBase();
  localStorage.setItem("av.usage", JSON.stringify({ metric: "cost" }));
  vi.spyOn(api, "usage").mockResolvedValue(rows);
  const router = renderUsage();
  const legend = within(await screen.findByRole("list", { name: "Legenda" }));
  const avulso = legend.getByRole("button", { name: "Fora de projetos" });
  expect(avulso.getAttribute("aria-pressed")).toBe("true");
  // Ontem só teve a tarefa fora de projetos (US$ 0,50); escondida, o dia fica zerado.
  const yesterday = new Intl.DateTimeFormat("pt-BR", { day: "numeric", month: "short" }).format(new Date(`${today(1)}T12:00:00`));
  expect(screen.getByRole("listitem", { name: new RegExp(`^${yesterday}: US\\$\\s0,50$`) })).toBeTruthy();
  fireEvent.click(avulso);
  expect(avulso.getAttribute("aria-pressed")).toBe("false");
  expect(screen.getByRole("listitem", { name: new RegExp(`^${yesterday}: US\\$\\s0,00$`) })).toBeTruthy();

  const table = screen.getByRole("table");
  const names = () => within(table).getAllByRole("row").slice(1).map((r) => r.querySelector("td")!.textContent);
  expect(names()).toEqual(["meu app", "Fora de projetos"]);
  fireEvent.click(within(table).getByRole("button", { name: "Custo" }));
  expect(within(table).getByRole("columnheader", { name: "Custo" }).getAttribute("aria-sort")).toBe("descending");
  fireEvent.click(within(table).getByRole("button", { name: "Custo" }));
  expect(names()).toEqual(["Fora de projetos", "meu app"]);

  fireEvent.click(within(table).getByRole("link", { name: "1" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/tasks"));
  expect(router.state.location.search).toMatchObject({ project: "p1", status: "failed", period: "month" });
});

test("nas sessões a tela de uso esconde a taxa de falha e marca o custo estimado", async () => {
  mockBase();
  vi.spyOn(api, "usage").mockResolvedValue([
    { ...usageRowDefaults, day: today(), agent: "codex", model: "gpt-5", cwd: "/projetos/meu app", tasks: 2, failed: 0, cost_usd: 1.5, duration_s: 600, estimated_usd: 1.5, source: "session" },
  ]);
  const costliest = vi.spyOn(api, "costliestTasks").mockResolvedValue([]);
  const stat = {
    agent: "claude_code" as const, models: ["opus"], tokens: { input: 0, output: 0 }, cost_usd: null, cost_estimated: false,
    plan: "max", messages: 1, tool_calls: 0, tool_errors: 0, first_at: new Date().toISOString(), last_at: new Date().toISOString(),
  };
  vi.spyOn(api, "sessionStats").mockResolvedValue([
    { ...stat, id: "s1", api_equivalent_usd: 12 },
    { ...stat, id: "s2", api_equivalent_usd: 3 },
    // Sem uso no período: fica de fora.
    { ...stat, id: "s3", api_equivalent_usd: 99, last_at: "2020-01-01T00:00:00Z" },
  ]);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [{ ...sessionDefaults, id: "s1", agent: "claude_code", title: "migrar o banco", cwd: "/projetos/meu app", updated_at_ms: Date.now(), archived: false }],
    unreadable: 0,
  });
  const tools = vi.spyOn(api, "toolUsage").mockResolvedValue([{ agent: "claude_code", tool: "Bash", calls: 40, tasks: 3 }]);
  localStorage.setItem("av.usage", JSON.stringify({ source: "sessions" }));
  renderUsage();
  const totals = within((await screen.findByText("Custo total")).closest("dl")!);
  await waitFor(() => expect(totals.getByText("~US$ 1,50")).toBeTruthy());
  expect(totals.getByText("US$ 1,50 estimado pelo preço do modelo")).toBeTruthy();
  expect(totals.queryByText("Taxa de falha")).toBeNull();
  expect(within(screen.getByRole("table")).queryByRole("columnheader", { name: "Falhas" })).toBeNull();
  // Sessões não viram tarefas: sem link para a tabela de tarefas.
  expect(within(screen.getByRole("table")).queryByRole("link")).toBeNull();
  expect(costliest).not.toHaveBeenCalled();
  // As sessões mais caras do período, com link para a sessão e o título da lista de sessões.
  const top = within(await screen.findByRole("region", { name: "Sessões mais caras" }));
  const links = await top.findAllByRole("link");
  expect(links.map((l) => l.textContent)).toEqual(["migrar o banco", "Sessão sem título"]);
  expect(links[0].getAttribute("href")).toContain("/sessions/claude_code/s1");
  expect(top.getByText("~US$ 12,00")).toBeTruthy();
  // As ferramentas também seguem a origem: nas sessões, a contagem é de sessões.
  const claude = within(await screen.findByRole("region", { name: "Ferramentas do Claude Code" }));
  expect(claude.getByText("40 chamadas em 3 sessões")).toBeTruthy();
  expect(tools).toHaveBeenCalledWith(30, "sessions");
});

test("a tela de uso mostra a atividade por hora e as tarefas mais caras", async () => {
  mockBase();
  vi.spyOn(api, "usage").mockResolvedValue(rows);
  const hours = vi.spyOn(api, "hourActivity").mockResolvedValue([
    { weekday: 1, hour: 9, count: 4 },
    { weekday: 3, hour: 22, count: 1 },
  ]);
  vi.spyOn(api, "costliestTasks").mockResolvedValue([
    { id: "t1", agent: "claude_code", prompt: "refatorar o login\ncom detalhes", cwd: "/projetos/meu app", status: "completed", created_at: new Date().toISOString(), cost_usd: 3.25 },
    { id: "t2", agent: "codex", prompt: "corrigir testes", cwd: "/projetos/meu app", status: "completed", created_at: new Date().toISOString(), cost_usd: 0, api_equivalent_usd: 2 },
  ] as never);
  renderUsage();
  const heatmap = await screen.findByRole("img", { name: /^Horário mais cheio: seg\.? às 9h \(4 tarefas\)$/ });
  expect(heatmap.querySelectorAll("[data-level]")).toHaveLength(7 * 24);
  expect(hours).toHaveBeenCalledWith(30, "tasks");
  const top = within(screen.getByRole("region", { name: "Tarefas mais caras" }));
  expect(top.getByRole("link", { name: "refatorar o login" }).getAttribute("href")).toContain("/tasks/t1");
  expect(top.getByText("US$ 3,25")).toBeTruthy();
  expect(top.getByText("~US$ 2,00")).toBeTruthy();
});

test("no Diário a tela de uso não lista tarefas e sessões mais caras", async () => {
  mockBase();
  vi.spyOn(api, "usage").mockResolvedValue([
    { ...usageRowDefaults, day: today(), agent: null, model: "beam-free", cwd: "/projetos/meu app", tasks: 3, failed: 0, cost_usd: 0.02, duration_s: 0, source: "journal" },
  ] as never);
  const costliest = vi.spyOn(api, "costliestTasks").mockResolvedValue([
    { id: "t1", agent: "claude_code", prompt: "refatorar o login", cwd: "/projetos/meu app", status: "completed", created_at: new Date().toISOString(), cost_usd: 3.25 },
  ] as never);
  localStorage.setItem("av.usage", JSON.stringify({ source: "journal" }));
  renderUsage();
  await screen.findByRole("table");
  expect(screen.queryByRole("link", { name: "refatorar o login" })).toBeNull();
  expect(screen.queryByText(/usage\.top/)).toBeNull();
  expect(costliest).not.toHaveBeenCalled();
});

test("projeção do uso segue período, orçamento e custo mostrado das configurações", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue(rows);
  const q = (p50: number) => ({ p10: p50 - 3, p50, p90: p50 + 3 });
  const daily = Array.from({ length: 10 }, (_, i) => ({ day: today(-i), value: q(2), cumulative: q(6 + 2 * i) }));
  daily[9].cumulative = q(27);
  const forecast = vi.spyOn(api, "usageForecast").mockResolvedValue({
    metric: "spent", method: "holt_winters", period_start: today(), period_end: today(-10), today: today(), history_days: 40,
    realized: 4.5, total: q(27), history: [{ day: today(1), value: 0.5 }, { day: today(), value: 4.5 }],
    daily, model_mae: 1.2, baseline_mae: 1.5, over_budget: 0.8, unpriced_tokens: 0,
  });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", costDisplay: "spent", forecastPeriod: "next30", forecastBudgetUsd: 20 }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("link", { name: "Uso" }));
  // Fica na coluna de orçamento e limites, não entre os totais e o gráfico.
  const aside = within(await screen.findByRole("complementary", { name: "Orçamento e limites" }));
  const panel = within(await aside.findByRole("region", { name: "Projeção · próximos 30 dias" }));
  await waitFor(() => expect(panel.getByText("US$ 27,00")).toBeTruthy());
  expect(forecast).toHaveBeenCalledWith({ source: "tasks", metric: "spent", period: "next30", budget: 20 });
  expect(panel.getByText("faixa provável US$ 24,00 – US$ 30,00")).toBeTruthy();
  expect(panel.getByText("Deve passar do orçamento de US$ 20,00")).toBeTruthy();
  expect(panel.getByText(/a mediana passa dele em /)).toBeTruthy();
  // O Intl separa a moeda com espaço não separável.
  expect(panel.getByRole("img", { name: /^Realizado US\$\s4,50; projeção US\$\s27,00 \(faixa provável US\$\s24,00 – US\$\s30,00\)$/ })).toBeTruthy();
  // Faltam 10 dias: o acumulado aparece, baixo.
  expect(panel.getByRole("img", { name: "Acumulado no período: realizado e projetado" })).toBeTruthy();

  // Os detalhes do método ficam no popover.
  fireEvent.click(panel.getByRole("button", { name: "Como a projeção é feita" }));
  const details = within(await screen.findByRole("dialog", { name: "Como a projeção é feita" }));
  expect(details.getByText("Holt-Winters (ciclo semanal) · 40 dias de histórico")).toBeTruthy();

  // Sem histórico suficiente, só o aviso.
  forecast.mockResolvedValue({
    metric: "spent", method: "insufficient", period_start: today(), period_end: today(-2), today: today(), history_days: 3,
    realized: 4.5, total: null, history: [], daily: [], model_mae: null, baseline_mae: null, over_budget: null, unpriced_tokens: 0,
  });
  await client.invalidateQueries({ queryKey: ["usage"] });
  await waitFor(() => expect(panel.getByText("Ainda falta histórico: a projeção precisa de 7 dias desde o primeiro uso (por enquanto, 3).")).toBeTruthy());
});

test("sem orçamento, a projeção oferece definir um nas configurações", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue(rows);
  const q = (p50: number) => ({ p10: p50 - 1, p50, p90: p50 + 1 });
  vi.spyOn(api, "usageForecast").mockResolvedValue({
    metric: "equivalent", method: "weekly_mean", period_start: today(), period_end: today(-2), today: today(), history_days: 12,
    realized: 4.5, total: q(9), history: [{ day: today(), value: 4.5 }],
    daily: [{ day: today(), value: q(5), cumulative: q(5) }, { day: today(-1), value: q(4), cumulative: q(9) }],
    model_mae: null, baseline_mae: 1, over_budget: null, unpriced_tokens: 1_300_000,
  });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("link", { name: "Uso" }));
  const panel = within(await screen.findByRole("region", { name: /^Projeção · / }));
  // Com o equivalente em API, todo valor leva "~", inclusive o realizado.
  await waitFor(() => expect(panel.getByText("~US$ 9,00")).toBeTruthy());
  expect(panel.getByText("Realizado ~US$ 4,50 · hoje ~US$ 4,50")).toBeTruthy();
  expect(panel.getByText(/tokens sem preço: a projeção fica subestimada\./)).toBeTruthy();
  // Faltam 2 dias: sem gráfico acumulado.
  expect(panel.queryByRole("img", { name: "Acumulado no período: realizado e projetado" })).toBeNull();
  fireEvent.click(panel.getByRole("button", { name: "Definir orçamento" }));
  expect(await screen.findByRole("dialog", { name: "Configurações" })).toBeTruthy();
});

test("o histórico mostra entregas, cobertura e lista as tentativas ao abrir o bloco", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.setItem("av.usage", JSON.stringify({ source: "tasks", period: 7 }));
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "usageHistorySummary").mockResolvedValue({
    work: [],
    coverage: [{
      source: "task", measured: 10, unpriced: 2, unpriced_tokens: 4500, undated: 0, partial: 0,
      first_observed_at: "2026-11-20T10:00:00Z", last_observed_at: "2026-11-28T18:00:00Z",
    }],
    deliveries: {
      completed_executions: 4, spent_usd: 3.5, api_equivalent_usd: 12, unpriced_observations: 1, attempts_without_usage: 2,
      failed_spent_usd: 0.5, cancelled_spent_usd: 0.25, retry_spent_usd: null, accepted_work_items: 0,
      accepted_spent_usd: null, accepted_api_equivalent_usd: null, accepted_unpriced_observations: 0, accepted_without_usage: 0,
    },
  });
  const attempts = vi.spyOn(api, "usageAttempts").mockResolvedValue({
    more_attempts: false,
    attempts: [{
      task_id: "abcdef12-0000-0000-0000-000000000000", retry_of: "11111111-0000-0000-0000-000000000000", parent_id: null,
      logical_id: "11111111-0000-0000-0000-000000000000", project: { id: null, label: "meu app", path: "/projetos/meu app", reconstructed: false },
      agent: "codex", preset_id: null, preset_label: "Revisor", result: "failed",
      started_at: "2026-11-28T10:00:00Z", finished_at: "2026-11-28T10:02:00Z", partial: false,
    }],
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/usage"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);

  const completed = await screen.findByText("Execuções concluídas");
  expect(completed.nextElementSibling?.textContent).toBe("4");
  expect(screen.getByText("Gasto de tentativas canceladas").nextElementSibling?.textContent).toMatch(/0,25/);
  expect(screen.getByText("Equivalente em API das execuções concluídas").nextElementSibling?.textContent).toMatch(/12/);
  expect(screen.getByText("2 tentativas terminaram sem uso medido.")).toBeTruthy();
  expect(screen.getByText(/2 medições de tarefas estão sem preço \(4\.500 tokens\)/)).toBeTruthy();
  expect(screen.getByText(/^Medições de tarefas: de /)).toBeTruthy();

  expect(attempts).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Tentativas"));
  const row = within((await screen.findByText("abcdef12")).closest("tr")!);
  expect(row.getByText("reenvio")).toBeTruthy();
  expect(row.getByText("meu app")).toBeTruthy();
  expect(row.getByText("Revisor")).toBeTruthy();
  expect(row.getByText("Falhou")).toBeTruthy();
  const [scope, offset] = attempts.mock.calls[0]!;
  expect(scope.source).toBe("tasks");
  expect(offset).toBe(0);
});
