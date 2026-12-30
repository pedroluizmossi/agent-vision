import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type SystemInfo, type Task, type TaskEvent } from "@/api";
import { keys } from "@/lib/daemon";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = "2026-12-01T00:00:00Z";

const base: Task = { ...taskDefaults,
  id: "33333333-3333-4444-5555-666666666666",
  agent: "claude_code",
  prompt: "troque o tema",
  cwd: "/home/dev/projeto",
  autonomy: "full",
  status: "completed",
  created_at: ts,
  started_at: ts,
  finished_at: ts,
  exit_code: 0,
  session_id: "s1",
  cost_usd: null,
  summary: "Feito.",
  retry_of: null,
  turns: 1,
};

const log = (events: object[]) => events.map((e, i) => ({ task_id: base.id, seq: i + 1, ts, ...e }) as TaskEvent);
const planned = [
  { type: "user_message", text: "troque o tema" },
  { type: "tool_call", id: "p", name: "mcp__agent_vision__update_plan", input: { steps: ["Ler o tema", "Trocar as cores"] } },
  { type: "tool_result", id: "p", output: "ok", is_error: false },
];
const done = [{ type: "message", text: "Feito." }, { type: "result", text: "Feito.", is_error: false }];

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  localStorage.removeItem("av.workspace");
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }]);
  vi.spyOn(api, "system").mockResolvedValue({ limits: { max_depth: 2, max_active: 3, max_tree_tasks: 10, max_running: null, live_sessions: 4, permission_timeout_secs: 1800 } } as SystemInfo);
});

afterEach(() => vi.unstubAllGlobals());

function open(task: Task, events: object[]) {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === task.id) return task;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "events").mockResolvedValue(log(events));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const view = render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} />
    </QueryClientProvider>,
  );
  return { client, view };
}

const field = () => screen.findByRole("textbox", { name: "Continuar a conversa" });

test("o turno que acaba bem recolhe o plano, sem passo em andamento", async () => {
  const { client } = open({ ...base, status: "running" }, planned);
  const strip = await screen.findByRole("button", { name: /Plano · 0 de 2 feitos/ });
  expect(strip.getAttribute("aria-expanded")).toBe("true");
  // Com o agent trabalhando, não há o que dispensar.
  expect(screen.queryByRole("button", { name: "Dispensar plano" })).toBeNull();

  client.setQueryData(keys.task(base.id), base);
  client.setQueryData(keys.events(base.id), log([...planned, ...done]));
  const ended = await screen.findByRole("button", { name: "Plano encerrado · 0 de 2 marcados" });
  await waitFor(() => expect(ended.getAttribute("aria-expanded")).toBe("false"));
  fireEvent.click(ended);
  const steps = within(await screen.findByRole("list", { name: "Plano do agent" }));
  expect(steps.getAllByText("Não marcado:")).toHaveLength(2);
  expect(steps.queryByText("Fazendo agora:")).toBeNull();
});

test("outro turno concluído sem mexer no plano tira a faixa", async () => {
  open(base, [...planned, ...done, { type: "user_message", text: "abre o PR" }, ...done]);
  await field();
  await screen.findByText("abre o PR");
  expect(screen.queryByRole("button", { name: /^Plano/ })).toBeNull();
});

test("Dispensar plano grava na tarefa, devolve o foco ao campo e continua valendo ao recarregar", async () => {
  const annotate = vi.spyOn(api, "annotateTask").mockImplementation(async (_id, body) => ({ ...base, ...body }));
  const send = vi.spyOn(api, "sendMessage");
  const { view } = open(base, [...planned, ...done]);
  const dismiss = await screen.findByRole("button", { name: "Dispensar plano" });
  // Um botão comum, alcançável por Tab.
  expect(dismiss.tagName).toBe("BUTTON");
  expect(dismiss.tabIndex).toBe(0);
  dismiss.focus();
  fireEvent.click(dismiss);
  await waitFor(() => expect(annotate).toHaveBeenCalledWith(base.id, { dismissed_plan: "a-2" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: /^Plano/ })).toBeNull());
  expect(document.activeElement).toBe(await field());
  expect(send).not.toHaveBeenCalled();

  view.unmount();
  open({ ...base, dismissed_plan: "a-2" }, [...planned, ...done]);
  await field();
  await screen.findAllByText("Feito.");
  expect(screen.queryByRole("button", { name: /^Plano/ })).toBeNull();
});

test("se o daemon recusar, o plano continua na tela", async () => {
  const failed = vi.spyOn(toast, "error");
  vi.spyOn(api, "annotateTask").mockRejectedValue(new ApiError("sem espaço", 500));
  open(base, [...planned, ...done]);
  const dismiss = await screen.findByRole("button", { name: "Dispensar plano" });
  dismiss.focus();
  fireEvent.click(dismiss);
  await waitFor(() => expect(failed).toHaveBeenCalledWith("Não deu para salvar no daemon", { description: "sem espaço" }));
  expect(screen.getByRole("button", { name: /^Plano encerrado/ })).toBeTruthy();
  expect(document.activeElement).toBe(dismiss);
});

test("um plano longo recolhe o que já foi feito, e a escolha de fechar vale para a próxima vez", async () => {
  const steps = Array.from({ length: 12 }, (_, i) => `Passo ${i + 1}`);
  const long = [
    planned[0]!,
    { type: "tool_call", id: "p", name: "mcp__agent_vision__update_plan", input: { steps, current: 9 } },
    { type: "tool_result", id: "p", output: "ok", is_error: false },
  ];
  const { view } = open({ ...base, status: "running" }, long);
  const list = within(await screen.findByRole("list", { name: "Plano do agent" }));
  expect(list.queryByText("Passo 1")).toBeNull();
  expect(list.getByText("Passo 9")).toBeTruthy();
  fireEvent.click(list.getByRole("button", { name: "8 passos feitos" }));
  expect(list.getByText("Passo 1")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: /Plano · 8 de 12 feitos/ }));
  await waitFor(() => expect(screen.queryByRole("list", { name: "Plano do agent" })).toBeNull());
  view.unmount();
  open({ ...base, status: "running" }, long);
  expect((await screen.findByRole("button", { name: /Plano · 8 de 12 feitos/ })).getAttribute("aria-expanded")).toBe("false");
});
