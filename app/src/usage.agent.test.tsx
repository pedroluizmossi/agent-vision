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
  { day: today(), agent: "claude_code", model: "opus", cwd: "/projetos/meu app", tasks: 3, failed: 1, cost_usd: 4.5, duration_s: 3600 },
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
