import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type AgentKind, type ContextHistory, type ContextTask, type ContextTurn } from "@/api";
import { setProjectScope } from "@/lib/workspaces";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const project = { id: "p1", label: "loja", path: "/loja", reconstructed: false };
const task = (over: Partial<ContextTask>): ContextTask => ({
  task_id: "aaaaaaaa-0000-0000-0000-000000000000", title: "Arrumar o login", project, agent: "claude_code", model: "opus", window: 1_000_000,
  limit: null, turns: 4, growth: 60_000, largest_growth: 50_000, peak: 400_000, end: 90_000, compactions: 1, reconstructed: false,
  last_at: "2027-01-01T12:00:00Z", ...over,
});
const turn = (n: number, over: Partial<ContextTurn>): ContextTurn => ({
  task_id: task({}).task_id, turn: n, session_id: "s", project, agent: "claude_code", model: "opus", preset_id: null, at: "2027-01-01T12:00:00Z",
  start: 1, peak: 1, end: 1, window: 1_000_000, limit: null, measures: 1, compactions: [], rewritten: false, reconstructed: false, groups: null,
  growth: null, break_reason: null, ...over,
});
const TURNS = [
  turn(1, { start: null, peak: 300_000, end: 300_000, break_reason: "first", reconstructed: true }),
  turn(2, { start: 310_000, peak: 350_000, end: 350_000, growth: 50_000 }),
  turn(3, { start: 360_000, peak: 400_000, end: 80_000, break_reason: "compacted", compactions: [{ before: 400_000, after: 20_000 }] }),
  turn(4, { start: 82_000, peak: 90_000, end: 90_000, growth: 10_000, groups: [
    { kind: "messages", name: "Messages", tokens: 60_000 },
    { kind: "mcp", name: "MCP tools", tokens: 5_000, items: [{ name: "buscar", tokens: 5_000 }] },
    { kind: "mcp", name: "MCP server instructions", tokens: 1_000 },
  ] }),
];

/** O número curto traz um espaço que não quebra linha. */
const plain = (text: string | null) => (text ?? "").replace(/\s/g, " ");

let seen: (on: boolean) => void;
const calls = () => vi.mocked(api.contextHistory).mock.calls.map(([query]) => query);
const answer = (tasks: ContextTask[], turns: ContextTurn[] = TURNS, more = false) =>
  vi.spyOn(api, "contextHistory").mockImplementation(async ({ task }): Promise<ContextHistory> => ({ tasks, more_tasks: more, turns: task ? turns : [] }));

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.setItem("av.usage", JSON.stringify({ source: "tasks", period: 30 }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "loja", path: "/loja", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue(["claude_code", "codex"].map((kind) => ({
    kind: kind as AgentKind, path: "/bin/x", features: kind === "codex" ? [] : ["context_breakdown"],
  }) as unknown as AgentInfo));
  const watching = new Map<Element, (on: boolean) => void>();
  seen = (on) => watching.get(document.querySelector("[aria-labelledby=usage-context]")!)?.(on);
  vi.stubGlobal("IntersectionObserver", class {
    constructor(private notify: IntersectionObserverCallback) {}
    observe(element: Element) {
      watching.set(element, (isIntersecting) => this.notify([{ isIntersecting } as IntersectionObserverEntry], this as unknown as IntersectionObserver));
    }
    unobserve() {}
    disconnect() {}
  });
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

async function show() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/usage"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  await screen.findByRole("heading", { name: "Contexto" });
}
async function list() {
  await show();
  act(() => seen(true));
  return within(await screen.findByRole("list", { name: "Contexto" }));
}
async function openTask(tasks = [task({})], turns = TURNS) {
  answer(tasks, turns);
  const rows = await list();
  fireEvent.click(rows.getByRole("button", { name: /^Ver os turnos de/ }));
  return screen.findByRole("slider", { name: /^Contexto por turno de/ });
}

test("a lista só é pedida quando o bloco vai aparecer, e a série, quando se escolhe uma tarefa", async () => {
  answer([task({})]);
  await show();
  expect(calls()).toEqual([]);
  act(() => seen(true));
  const rows = within(await screen.findByRole("list", { name: "Contexto" }));
  expect(calls()).toHaveLength(1);
  act(() => seen(false));
  act(() => seen(true));
  expect(calls()).toHaveLength(1);
  fireEvent.click(rows.getByRole("button", { name: "Ver os turnos de Arrumar o login" }));
  await screen.findByRole("slider");
  expect(calls()).toHaveLength(2);
  expect(calls()[1]!.task).toBe(task({}).task_id);
});

test("sem crescimento comparável aparece um traço, e a tarefa apagada não tem link", async () => {
  answer([task({ growth: null, largest_growth: null, reconstructed: true }), task({ task_id: "bbbbbbbb-1", title: null })], [], true);
  const rows = (await list()).getAllByRole("listitem");
  expect(plain(within(rows[0]!).getByText("Crescimento").nextElementSibling!.textContent)).toMatch(/^—/);
  expect(plain(within(rows[0]!).getByText("Pico").nextElementSibling!.textContent)).toMatch(/^≥ 400 mil40% da janela de 1 mi/);
  expect(within(rows[0]!).getByRole("link", { name: "Arrumar o login" }).getAttribute("href")).toContain(task({}).task_id);
  expect(rows[1]!.textContent).toContain("Tarefa apagada (bbbbbbbb)");
  expect(within(rows[1]!).queryByRole("link")).toBeNull();
  expect(screen.getByText("Há mais tarefas no período: estas são as 2 que mais cresceram.")).toBeTruthy();
});

test("o bloco segue o projeto da lateral e some com a origem Sessões", async () => {
  act(() => setProjectScope("project:p1"));
  answer([task({})]);
  await list();
  expect(calls()[0]!.project).toBe("p1");
  act(() => setProjectScope("workspace:w1"));
  await waitFor(() => expect(calls().at(-1)!.project).toBe("workspace:w1"));
  fireEvent.click(screen.getByRole("radio", { name: "Sessões" }));
  await waitFor(() => expect(screen.queryByRole("heading", { name: "Contexto" })).toBeNull());
});

test("com Quem pediu, o bloco continua e pede só os turnos daquela origem", async () => {
  localStorage.setItem("av.usage", JSON.stringify({ source: "tasks", period: 30, origin: "automation" }));
  await openTask();
  expect(calls().length).toBeGreaterThan(1);
  for (const call of calls()) expect(call.origin).toBe("automation");
});

test("vazio e erro têm a própria mensagem", async () => {
  answer([]);
  await show();
  act(() => seen(true));
  expect(await screen.findByText("Nenhuma medida de contexto no período.")).toBeTruthy();
  vi.mocked(api.contextHistory).mockRejectedValue(new Error("fora do ar"));
  fireEvent.click(screen.getByRole("radio", { name: "7 dias" }));
  expect((await screen.findByText("Não foi possível carregar o contexto.")).getAttribute("role")).toBe("alert");
});

test("a linha não atravessa a compactação, que vem marcada", async () => {
  const chart = await openTask();
  // Quatro turnos: só o 2 e o 4 se ligam ao anterior.
  expect(chart.querySelector("[data-line]")!.getAttribute("d")!.match(/M/g)).toHaveLength(2);
  expect(chart.querySelectorAll("[data-compaction]")).toHaveLength(1);
  expect(chart.querySelectorAll("[data-peak=minimum]")).toHaveLength(1);
});

test("as setas escolhem o turno, e ele diz o motivo da quebra e a compactação", async () => {
  const chart = await openTask();
  expect(plain(chart.getAttribute("aria-valuetext"))).toMatch(/^Turno 4\. .*Crescimento: \+10 mil/);
  fireEvent.keyDown(chart, { key: "ArrowLeft" });
  expect(screen.getByRole("heading", { name: "Turno 3" })).toBeTruthy();
  expect(plain(chart.getAttribute("aria-valuetext"))).toContain("não se compara: a conversa foi compactada");
  expect(plain(chart.getAttribute("aria-valuetext"))).toContain("de 400 mil para 20 mil");
  fireEvent.keyDown(chart, { key: "Home" });
  expect(screen.getByText("Turno refeito pelo log: o início não ficou gravado, e o pico é só um mínimo.")).toBeTruthy();
  expect(screen.getByText("pelo menos 300.000")).toBeTruthy();
});

test("a composição soma por tipo e abre os itens", async () => {
  await openTask();
  const parts = within(screen.getByRole("heading", { name: "Composição do contexto no fim do turno 4" }).parentElement!);
  expect(parts.getByText(/Estimativa do Claude Code: 66 mil no total, que pode não bater/)).toBeTruthy();
  const mcp = parts.getByRole("button", { name: /^MCP/ });
  expect(plain(mcp.textContent)).toContain("6 mil");
  expect(parts.queryByText("buscar")).toBeNull();
  fireEvent.click(mcp);
  expect(parts.getByText("buscar")).toBeTruthy();
  expect(parts.getByText("MCP server instructions")).toBeTruthy();
  expect(parts.queryByRole("button", { name: /^Mensagens/ })).toBeNull();
});

test("sem composição, o motivo depende da CLI e do turno", async () => {
  const chart = await openTask();
  fireEvent.keyDown(chart, { key: "ArrowLeft" });
  expect(screen.getByText("O Claude Code não respondeu com a composição neste turno.")).toBeTruthy();
  fireEvent.keyDown(chart, { key: "Home" });
  expect(screen.getByText("Este turno é de antes de a composição ser gravada.")).toBeTruthy();
});

test("o Codex não informa a composição, nem nos turnos antigos", async () => {
  await openTask([task({ agent: "codex" })], [turn(1, { reconstructed: true, break_reason: "first" })]);
  expect(screen.getByText("O Codex não informa a composição do contexto.")).toBeTruthy();
});

test("a tabela traz todos os turnos em texto", async () => {
  await openTask();
  fireEvent.click(screen.getByRole("button", { name: "Ver os turnos em tabela" }));
  const rows = within(await screen.findByRole("region", { name: "Turnos de Arrumar o login" })).getAllByRole("row");
  expect(rows).toHaveLength(5);
  expect(rows[3]!.textContent).toContain("não se compara: a conversa foi compactada");
  expect(rows[1]!.textContent).toContain("pelo menos 300.000");
});
