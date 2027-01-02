import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type UsageAttempt, type UsageRow } from "@/api";
import { setProjectScope } from "@/lib/workspaces";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, usageRowDefaults } from "@/test/fixtures";

const summarized = vi.hoisted(() => ({ calls: 0 }));
vi.mock("@/lib/usage", async (original) => {
  const usage = await original<typeof import("@/lib/usage")>();
  return { ...usage, summarizeUsage: (...args: Parameters<typeof usage.summarizeUsage>) => { summarized.calls++; return usage.summarizeUsage(...args); } };
});

const d = new Date();
const today = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
const row = (agent: "claude_code" | "codex", cost: number): UsageRow =>
  ({ ...usageRowDefaults, day: today, agent, model: null, cwd: "/app", tasks: 1, failed: 0, cost_usd: cost, duration_s: 60 });

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.setItem("av.usage", JSON.stringify({ metric: "cost", group: "agent" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "app", path: "/app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
});

afterEach(() => {
  act(() => setProjectScope("all"));
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function open() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/usage"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return client;
}

test("enquanto o uso não chega, a tela diz que carrega em vez de mostrar custo zero", async () => {
  let answer = (_: UsageRow[]) => {};
  const year = new Promise<UsageRow[]>((resolve) => { answer = resolve; });
  vi.spyOn(api, "usage").mockImplementation((days) => (days === 365 ? year : Promise.resolve([])));
  open();
  await screen.findByRole("heading", { name: "Uso e custo" });
  expect(screen.getByText("Carregando o uso…")).toBeTruthy();
  expect(screen.queryByText("Custo total")).toBeNull();
  expect(screen.queryByText("Nada rodou neste período.")).toBeNull();
  await act(async () => answer([row("codex", 5)]));
  expect((await screen.findByText("Custo total")).nextElementSibling?.textContent).toMatch(/5,00/);
  expect(screen.queryByText("Carregando o uso…")).toBeNull();
});

test("um grupo escondido pela legenda continua escondido quando o ranking muda", async () => {
  let rows = [row("claude_code", 10), row("codex", 5)];
  vi.spyOn(api, "usage").mockImplementation(async (days) => (days === 365 ? rows : []));
  const client = open();
  const legend = within(await screen.findByRole("list", { name: "Legenda" }));
  const pressed = (name: string) => legend.getByRole("button", { name }).getAttribute("aria-pressed");
  fireEvent.click(legend.getByRole("button", { name: "Claude Code" }));
  expect(pressed("Claude Code")).toBe("false");
  // O Codex passa à frente com uso novo.
  rows = [row("claude_code", 10), row("codex", 50)];
  await act(() => client.invalidateQueries());
  await waitFor(() => expect(legend.getAllByRole("button")[0]!.textContent).toBe("Codex"));
  expect(pressed("Claude Code")).toBe("false");
  expect(pressed("Codex")).toBe("true");
});

test("falhar ao carregar mais tentativas não esconde as que já vieram", async () => {
  vi.spyOn(api, "usage").mockResolvedValue([]);
  const attempt = { task_id: "abcdef12-0000-0000-0000-000000000000", retry_of: null, parent_id: null, logical_id: "x",
    project: { id: null, label: "meu app", path: "/app", reconstructed: false }, agent: "codex", preset_id: null, preset_label: null,
    result: "completed", started_at: null, finished_at: null, partial: false } as UsageAttempt;
  vi.spyOn(api, "usageAttempts").mockImplementation(async (_scope, offset) => {
    if (offset) throw new Error("fora do ar");
    return { attempts: [attempt], more_attempts: true };
  });
  open();
  fireEvent.click(await screen.findByText("Tentativas"));
  await screen.findByText("abcdef12");
  fireEvent.click(screen.getByRole("button", { name: "Carregar mais" }));
  expect(await screen.findByText("Não foi possível carregar as tentativas.")).toBeTruthy();
  expect(screen.getByText("abcdef12")).toBeTruthy();
});

test("com um projeto no recorte, passar pela legenda não refaz as contas do ano", async () => {
  act(() => setProjectScope("project:p1"));
  vi.spyOn(api, "usage").mockImplementation(async (days) => (days === 365 ? [row("claude_code", 10), row("codex", 5)] : []));
  open();
  const legend = within(await screen.findByRole("list", { name: "Legenda" }));
  const calls = summarized.calls;
  for (const button of legend.getAllByRole("button")) fireEvent.mouseEnter(button);
  expect(summarized.calls).toBe(calls);
});

test("em Sessões, a tabela ordenada por falhas volta à ordem da fatia", async () => {
  const of = (agent: "claude_code" | "codex", cost: number, failed: number) => ({ ...row(agent, cost), failed });
  vi.spyOn(api, "usage").mockImplementation(async (days) => (days === 365 ? [of("claude_code", 1, 3), of("codex", 9, 0)] : []));
  open();
  const table = within(await screen.findByRole("table", { name: /Agent/i }));
  const first = () => table.getAllByRole("row")[1]!.textContent;
  fireEvent.click(table.getByRole("button", { name: "Falhas" }));
  expect(first()).toMatch(/^Claude Code/);
  fireEvent.click(screen.getByRole("radio", { name: "Sessões" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Falhas" })).toBeNull());
  const after = within(screen.getByRole("table", { name: /Agent/i }));
  expect(after.getAllByRole("row")[1]!.textContent).toMatch(/^Codex/);
  expect(after.getAllByRole("columnheader").filter((th) => th.getAttribute("aria-sort") === "descending")).toHaveLength(1);
});

test("a tarefa que usou dois modelos no dia aparece uma vez nos totais e no dia do gráfico", async () => {
  localStorage.setItem("av.usage", JSON.stringify({ metric: "tasks", group: "model" }));
  const of = (model: string): UsageRow =>
    ({ ...row("claude_code", 1), model, failed: 1, subjects: { counted: ["a"], failed: ["a"], cancelled: [] } });
  vi.spyOn(api, "usage").mockImplementation(async (days) => (days === 365 ? [of("opus"), of("haiku")] : []));
  open();
  const totals = within(await screen.findByLabelText("Totais do período"));
  expect(totals.getByText("Tarefas").nextElementSibling?.textContent).toBe("1");
  const days = within(screen.getByRole("list", { name: "Dias" })).getAllByRole("listitem");
  expect(days.at(-1)!.getAttribute("aria-label")).toMatch(/: 1\b/);
});

test("o app pede os ids das linhas de uso, que evitam contar a mesma tarefa duas vezes", async () => {
  const fetched = vi.fn(async (_url: string) => new Response("[]", { headers: { "Content-Type": "application/json" } }));
  vi.stubGlobal("fetch", fetched);
  await api.usage(7);
  await api.usage(7, "sessions");
  for (const [url] of fetched.mock.calls) expect(new URLSearchParams(String(url).split("?")[1]).get("subjects")).toBe("true");
  expect(fetched).toHaveBeenCalledTimes(2);
});
