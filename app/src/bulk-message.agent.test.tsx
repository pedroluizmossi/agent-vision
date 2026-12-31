import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { BulkMessage } from "@/components/board/executions/BulkMessage";
import { applyLanguage } from "@/lib/i18n";
import { taskDefaults } from "@/test/fixtures";
import { Toolbar } from "@ui-sdk/react/toolbar";

afterEach(() => vi.restoreAllMocks());

test("Ctrl+Enter repetido manda a mensagem em lote uma vez só", async () => {
  applyLanguage("pt-BR");
  const task: Task = { ...taskDefaults,
    id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "claude_code", prompt: "um", cwd: "/p", role: null, model: null, autonomy: "full",
    status: "completed", created_at: "2026-11-24T00:00:00Z", started_at: null, finished_at: null, exit_code: 0, session_id: "s1",
    cost_usd: null, summary: null, retry_of: null, turns: 1,
  };
  let finish = () => {};
  const send = vi.spyOn(api, "sendMessage").mockImplementation(() => new Promise((resolve) => { finish = () => resolve(task); }));
  const done = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Toolbar aria-label="Lote"><BulkMessage tasks={[task]} disabled={false} onDone={done} /></Toolbar>
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button"));
  const field = await screen.findByRole("textbox", { name: "Mensagem para as tarefas selecionadas" });
  fireEvent.input(field, { target: { value: "rode os testes" } });
  for (let i = 0; i < 2; i += 1) fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
  await waitFor(() => expect(send).toHaveBeenCalled());
  finish();
  await waitFor(() => expect(done).toHaveBeenCalledWith([task.id]));
  expect(send).toHaveBeenCalledTimes(1);
});

test("com falha no envio em lote, o texto fica para tentar de novo", async () => {
  applyLanguage("pt-BR");
  const task: Task = { ...taskDefaults,
    id: "aaaaaaaa-2222-3333-4444-555555555555", agent: "claude_code", prompt: "um", cwd: "/p", role: null, model: null, autonomy: "full",
    status: "completed", created_at: "2026-11-24T00:00:00Z", started_at: null, finished_at: null, exit_code: 0, session_id: "s1",
    cost_usd: null, summary: null, retry_of: null, turns: 1,
  };
  vi.spyOn(api, "sendMessage").mockRejectedValue(new Error("fora do ar"));
  const done = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Toolbar aria-label="Lote falho"><BulkMessage tasks={[task]} disabled={false} onDone={done} /></Toolbar>
    </QueryClientProvider>,
  );
  fireEvent.click(within(screen.getByRole("toolbar", { name: "Lote falho" })).getByRole("button"));
  const field = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Mensagem para as tarefas selecionadas" });
  fireEvent.input(field, { target: { value: "rode os testes" } });
  fireEvent.keyDown(field, { key: "Enter", ctrlKey: true });
  await waitFor(() => expect(done).toHaveBeenCalledWith([]));
  expect(field.isConnected && field.value).toBe("rode os testes");
});
