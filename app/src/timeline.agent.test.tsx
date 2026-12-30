import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type EventKind, type Project, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const start = Date.parse("2026-11-24T10:00:00Z");
const at = (base: number, seconds: number) => new Date(base + seconds * 1000).toISOString();

const task: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "corrija o teste",
  cwd: "/home/dev/projeto",
  role: "corretor",
  model: null,
  autonomy: "full",
  status: "completed",
  created_at: at(start, 0),
  started_at: at(start, 0),
  finished_at: at(start, 23),
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.12,
  summary: "Corrigi o teste.",
  retry_of: null,
  turns: 1,
};

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: at(start, 0) };

function eventsFrom(base: number, finished: boolean): TaskEvent[] {
  const list: (EventKind & { ts: string })[] = [
    { type: "user_message", text: "corrija o teste", ts: at(base, 0) },
    { type: "session_started", session_id: "s1", model: "sonnet", ts: at(base, 1) },
    { type: "tool_call", id: "toolu_1", name: "Read", input: { file_path: "src/a.test.ts" }, ts: at(base, 2) },
    { type: "tool_result", id: "toolu_1", output: "export {}", is_error: false, ts: at(base, 3) },
    { type: "tool_call", id: "toolu_2", name: "Bash", input: { command: "pnpm test" }, ts: at(base, 4) },
    { type: "tool_result", id: "toolu_2", output: "1 failed", is_error: true, ts: at(base, 16) },
    { type: "tool_call", id: "toolu_3", name: "Bash", input: { command: "pnpm test -- a" }, ts: at(base, 17) },
  ];
  if (finished) {
    list.push(
      { type: "tool_result", id: "toolu_3", output: "ok", is_error: false, ts: at(base, 21) },
      { type: "message", text: "Corrigi o teste.", ts: at(base, 22) },
      { type: "result", text: "Corrigi o teste.", is_error: false, cost_usd: 0.12, duration_ms: 22000, ts: at(base, 23) },
    );
  }
  return list.map((e, i) => ({ ...e, task_id: task.id, seq: i + 1 }) as TaskEvent);
}

class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

const agent = createAgent();

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "events").mockResolvedValue(eventsFrom(start, true));
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
});

afterEach(() => vi.unstubAllGlobals());

function renderApp() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

async function openTimeline() {
  await screen.findByRole("heading", { name: "corrija o teste" });
  const view = screen.getByRole("radiogroup", { name: "Visualização da tarefa" });
  await act(async () => {
    fireEvent.click(within(view).getByRole("radio", { name: "Linha do tempo" }));
  });
  return screen.findByRole("treegrid", { name: "Linha do tempo da tarefa" });
}

test("a linha do tempo mostra os passos, a duração de cada um e o resumo por ferramenta", async () => {
  renderApp();
  const grid = await openTimeline();

  expect(screen.getByRole("heading", { name: "Linha do tempo" })).toBeTruthy();
  // Os detalhes técnicos são da conversa; na linha do tempo o filtro é outro.
  expect(screen.queryByRole("switch", { name: "Detalhes técnicos" })).toBeNull();
  expect(localStorage.getItem("av.taskView")).toBe('"timeline"');

  expect(screen.getByText(/^23\s*s trabalhando$/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Ferramentas mais usadas · 3 chamadas" }));
  expect(screen.getByText(/^Ferramenta mais lenta/).textContent).toMatch(/Bash · 12\s*s.*pnpm test/);
  const tools = screen.getByRole("list", { name: "Ferramentas mais usadas" });
  expect(within(tools).getByText("Bash").parentElement!.textContent).toMatch(/2 chamadas · 16\s*s/);
  expect(within(tools).getByText("Read").parentElement!.textContent).toMatch(/1 chamada · 1\s*s/);

  const [turn, ...rows] = within(grid).getAllByRole("row").slice(1);
  expect(turn!.getAttribute("aria-expanded")).toBe("true");
  expect(turn!.textContent).toMatch(/corrija o teste.*23\s*s.*5 passos.*1 erro.*0,12/);
  expect(rows.map((row) => within(row).getByRole("rowheader").textContent)).toEqual([
    expect.stringContaining("Read"),
    expect.stringContaining("Bash"),
    expect.stringContaining("Bash"),
    expect.stringContaining("Resposta"),
    expect.stringContaining("Resultado"),
  ]);
  const failing = rows[1]!;
  expect(within(failing).getByText("pnpm test")).toBeTruthy();
  expect(failing.title).toMatch(/^Começou às /);
  const bar = within(failing).getByRole("gridcell", { name: /dura 12\s*s/ }).firstElementChild as HTMLElement;
  expect(bar.className).toContain("bg-failed");
  // É o passo mais longo do turno: enche a coluna.
  expect(bar.style.width).toBe("100%");

  await act(async () => {
    fireEvent.click(screen.getByRole("switch", { name: "Só ferramentas" }));
  });
  expect(within(grid).getAllByRole("row").slice(2)).toHaveLength(3);
  expect(within(grid).queryByText("Resposta")).toBeNull();
});

test("só o último turno começa aberto, e cada um abre e fecha com o clique ou o teclado", async () => {
  const second = [
    { type: "user_message", text: "agora publique", ts: at(start, 600) },
    { type: "tool_call", id: "p1", name: "Bash", input: { command: "cd /tmp/x && git push" }, ts: at(start, 601) },
    { type: "tool_result", id: "p1", output: "", is_error: false, ts: at(start, 601.2) },
    { type: "tool_call", id: "p2", name: "Read", input: { file_path: "b.ts" }, ts: at(start, 602) },
    { type: "tool_result", id: "p2", output: "", is_error: false, ts: at(start, 602.1) },
  ].map((e, i) => ({ ...e, task_id: task.id, seq: 20 + i }) as TaskEvent);
  vi.spyOn(api, "events").mockResolvedValue([...eventsFrom(start, true), ...second]);
  renderApp();
  const grid = await openTimeline();
  const row = (label: string) => within(grid).getByText(label).closest<HTMLElement>("[role='row']")!;

  expect(row("corrija o teste").getAttribute("aria-expanded")).toBe("false");
  expect(within(grid).queryByText("pnpm test")).toBeNull();
  // A pasta do começo do comando sai do resumo.
  expect(row("git push")).toBeTruthy();

  await act(async () => { fireEvent.click(row("corrija o teste")); });
  expect(row("corrija o teste").getAttribute("aria-expanded")).toBe("true");
  expect(row("pnpm test")).toBeTruthy();
  await act(async () => { fireEvent.keyDown(row("corrija o teste"), { key: "Enter" }); });
  expect(within(grid).queryByText("pnpm test")).toBeNull();

  await act(async () => { fireEvent.click(screen.getByRole("switch", { name: "Agrupar rápidos" })); });
  expect(within(grid).queryByText("git push")).toBeNull();
  await act(async () => { fireEvent.click(row("2 rápidos")); });
  expect(row("git push").getAttribute("aria-level")).toBe("3");
  expect(localStorage.getItem("av.timelineGroup")).toBe("true");
});

test("um agent alterna para a linha do tempo pelos controles nomeados", async () => {
  renderApp();
  await screen.findByRole("heading", { name: "corrija o teste" });
  const labels = agent.snapshot().map((entry) => entry.label);
  expect(labels).toContain("Visualização da tarefa");

  const result = await agent.act({ steps: [{ ref: "Visualização da tarefa", action: "setValue", args: ["timeline"] }] });
  expect(result.ok, result.error?.message).toBe(true);
  await screen.findByRole("treegrid", { name: "Linha do tempo da tarefa" });
  expect(agent.snapshot().map((entry) => entry.label)).toContain("Só ferramentas");
});

test("em execução, o passo atual aparece em andamento e a duração cresce", async () => {
  const base = Date.now() - 20_000;
  const running: Task = { ...task, status: "running", started_at: at(base, 0), finished_at: null, cost_usd: null, summary: null };
  vi.spyOn(api, "task").mockResolvedValue(running);
  vi.spyOn(api, "tasks").mockResolvedValue([running]);
  vi.spyOn(api, "taskTree").mockResolvedValue([running]);
  vi.spyOn(api, "events").mockResolvedValue(eventsFrom(base, false));
  localStorage.setItem("av.taskView", '"timeline"');
  renderApp();
  const grid = await screen.findByRole("treegrid", { name: "Linha do tempo da tarefa" });

  const current = within(grid).getAllByRole("row").at(-1)!;
  expect(current.getAttribute("data-running")).toBe("true");
  const progress = within(current).getByTitle(/^em andamento · /);
  expect(progress.textContent).toMatch(/^em andamento · [\d,]+\s*s$/);
  const first = progress.textContent;
  await waitFor(() => expect(progress.textContent).not.toBe(first), { timeout: 3000 });
  expect(within(grid).getAllByTitle(/^em andamento/)).toHaveLength(1);
});

test("a chamada que espera o comando ao lado aparece na fila, e não em andamento", async () => {
  const base = Date.now() - 20_000;
  const running: Task = { ...task, status: "running", started_at: at(base, 0), finished_at: null, cost_usd: null, summary: null };
  const plan = { type: "tool_call", id: "toolu_4", name: "mcp__agent_vision__update_plan", input: { advance: true }, ts: at(base, 18), task_id: task.id, seq: 20 } as TaskEvent;
  vi.spyOn(api, "task").mockResolvedValue(running);
  vi.spyOn(api, "tasks").mockResolvedValue([running]);
  vi.spyOn(api, "taskTree").mockResolvedValue([running]);
  vi.spyOn(api, "events").mockResolvedValue([...eventsFrom(base, false), plan]);
  localStorage.setItem("av.taskView", '"timeline"');
  renderApp();
  const grid = await screen.findByRole("treegrid", { name: "Linha do tempo da tarefa" });

  const waiting = within(grid).getAllByRole("row").at(-1)!;
  expect(within(waiting).getByText("na fila").title).toMatch(/^Espera a chamada anterior acabar · /);
  expect(within(grid).getAllByTitle(/^em andamento/)).toHaveLength(1);
});

test("a troca de modelo entre turnos aparece com os dois nomes, no turno em que ela aconteceu", async () => {
  const second = [
    { type: "user_message", text: "continue", ts: at(start, 60) },
    { type: "session_started", session_id: "s1", model: "claude-opus-5-6", ts: at(start, 61) },
  ].map((e, i) => ({ ...e, task_id: task.id, seq: 20 + i }) as TaskEvent);
  const first = eventsFrom(start, true).map((e) => (e.type === "session_started" ? { ...e, model: "claude-opus-5-5" } : e));
  vi.spyOn(api, "events").mockResolvedValue([...first, ...second]);
  const later = { ...task, started_at: at(start, 60), turns: 2 };
  vi.spyOn(api, "task").mockResolvedValue(later);
  vi.spyOn(api, "tasks").mockResolvedValue([later]);
  renderApp();
  const grid = await openTimeline();

  const row = within(grid).getByText("Opus 5.5 → Opus 5.6").closest<HTMLElement>("[role='row']")!;
  expect(within(row).getByText("Modelo")).toBeTruthy();
  // O turno anterior começa fechado, e o novo conta desde o pedido dele.
  expect(within(grid).queryByText("src/a.test.ts")).toBeNull();
});

test("mostra quem cancelou, a nova tentativa, a compactação e a mudança de opções", async () => {
  const extra = [
    { type: "retry", attempt: 1, max: 10, reason: "overloaded", ts: at(start, 60) },
    { type: "compacted", before: 29709, after: 4364, ts: at(start, 61) },
    { type: "settings_changed", changes: [{ setting: "effort", from: null, to: "high" }, { setting: "autonomy", from: "full", to: "read_only" }], ts: at(start, 62) },
    { type: "status", status: "cancelled", cancelled_by: "user", ts: at(start, 63) },
  ].map((e, i) => ({ ...e, task_id: task.id, seq: 20 + i }) as TaskEvent);
  vi.spyOn(api, "events").mockResolvedValue([...eventsFrom(start, true), ...extra]);
  renderApp();
  const grid = await openTimeline();
  const row = (label: string) => within(grid).getByText(label).closest<HTMLElement>("[role='row']")!.textContent;

  expect(row("Nova tentativa")).toContain("1/10 · overloaded");
  expect(row("Contexto compactado")).toContain("29.709 → 4.364 tokens");
  expect(row("Opções")).toContain("Esforço: padrão → high · Autonomia: Total → Somente leitura");
  expect(row("Cancelada")).toContain("por você");
});
