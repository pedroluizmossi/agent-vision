import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type EventKind, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "revise o PR",
  cwd: "/projetos/meu app",
  role: "Revisor",
  model: null,
  autonomy: "read_only",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:01:00Z",
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.5,
  summary: "O PR está correto e eu aprovaria.",
  retry_of: null,
  turns: 1,
};

const event = (seq: number, kind: EventKind): TaskEvent =>
  ({ ...kind, task_id: task.id, seq, ts: "2026-11-24T00:00:30Z" }) as TaskEvent;

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderTask(events: TaskEvent[], data: Task = task) {
  vi.spyOn(api, "tasks").mockResolvedValue([data]);
  vi.spyOn(api, "task").mockResolvedValue(data);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "taskTree").mockResolvedValue([data]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 1, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${data.id}`] }))} /></QueryClientProvider>);
}

test("o resultado é a última resposta do agent em destaque, sem repetir o texto", async () => {
  const scroll = vi.fn();
  Element.prototype.scrollIntoView = scroll;
  renderTask([
    event(1, { type: "user_message", text: task.prompt }),
    event(2, { type: "message", text: "Vou ler o diff." }),
    event(3, { type: "message", text: task.summary! }),
    event(4, { type: "result", text: task.summary, is_error: false, cost_usd: 0.5, duration_ms: 60_000 }),
  ]);

  const result = await screen.findByRole("region", { name: "Resultado" });
  expect(within(result).getByText(task.summary!)).toBeTruthy();
  expect(screen.getAllByText(task.summary!)).toHaveLength(1);
  expect(within(result).getByRole("button", { name: "Copiar resultado" })).toBeTruthy();
  // O título é o pedido; a função aparece ao lado, como detalhe.
  const heading = screen.getByRole("heading", { level: 1, name: "revise o PR" });
  expect(screen.getAllByRole("heading", { level: 1 })).toEqual([heading]);
  expect(within(heading.closest("header")!).getByText("Revisor")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Ver resultado" }));
  await waitFor(() => expect(scroll).toHaveBeenCalled());
  expect(scroll.mock.contexts[0]).toBe(document.getElementById("task-result"));
});

test("um motivo de falha diferente da última resposta vira um cartão próprio no fim", async () => {
  renderTask(
    [
      event(1, { type: "user_message", text: task.prompt }),
      event(2, { type: "message", text: "Comecei a revisão." }),
    ],
    { ...task, status: "failed", summary: "Tempo máximo atingido." },
  );

  const reason = await screen.findByRole("region", { name: "Motivo" });
  expect(within(reason).getByText("Tempo máximo atingido.")).toBeTruthy();
  expect(screen.getByText("Comecei a revisão.")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Ver motivo" })).toBeTruthy();
});

test("os detalhes marcam o custo estimado do Codex e o equivalente em API da assinatura", async () => {
  renderTask([], { ...task, agent: "codex", cost_usd: 1.25, cost_estimated: true, api_equivalent_usd: 2.5 });
  const details = within(await screen.findByRole("complementary", { name: "Detalhes" }));
  expect(await details.findByText("~US$ 1,25 (estimado pelos tokens)")).toBeTruthy();
  expect(details.getByText("Equivalente em API")).toBeTruthy();
  expect(details.getByText("~US$ 2,50 (plano por assinatura, não é gasto)")).toBeTruthy();
});
