import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type AgentInfo, type SystemInfo, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = new Date().toISOString();

const base: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "rode os testes",
  cwd: "/home/dev/projeto",
  autonomy: "full",
  status: "running",
  created_at: ts,
  started_at: ts,
  finished_at: null,
  exit_code: null,
  session_id: "s1",
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
  waiting: "permission",
};

const questions = {
  questions: [
    { question: "Chá ou café?", header: "Bebida", options: [{ label: "Chá", description: "quente" }, { label: "Café", description: "forte" }], multiSelect: false },
    { question: "Quais seções?", options: [{ label: "Intro" }, { label: "Fim" }], multiSelect: true },
  ],
};

const opened = [
  { type: "user_message", text: "monte o relatório" },
  { type: "tool_call", id: "c1", name: "AskUserQuestion", input: questions },
  { type: "permission_request", request_id: "r1", tool: "AskUserQuestion", input: questions, tool_use_id: "c1" },
].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts }) as TaskEvent);

const agents: AgentInfo[] = [
  { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
];

/** WebSocket falso que guarda a última conexão, para o teste mandar mensagens do barramento. */
class FakeSocket {
  static last: FakeSocket | null = null;
  readyState = 1;
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    FakeSocket.last = this;
    queueMicrotask(() => this.onopen?.());
  }
  send() {}
  close() {}
}

const bus = (kind: string, data: unknown) =>
  act(() => FakeSocket.last?.onmessage?.({ data: JSON.stringify({ kind, data }) }));

const decision = (seq: number, data: Record<string, unknown>) =>
  bus("task_event", { task_id: base.id, seq, ts, type: "permission_decision", request_id: "r1", ...data });


const system = (limits: Partial<SystemInfo["limits"]>) =>
  ({ limits: { max_depth: 2, max_active: 3, max_tree_tasks: 10, max_running: null, ...limits } }) as SystemInfo;

function setup(task: Task, events: TaskEvent[]) {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === task.id) return task;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "events").mockResolvedValue(events);
}

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, running: 1 });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  vi.spyOn(api, "system").mockResolvedValue(system({ live_sessions: 4, permission_timeout_secs: 1800 }));
  setup(base, opened);
});

afterEach(() => vi.unstubAllGlobals());

function renderAt(path: string) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [path] }))} />
    </QueryClientProvider>,
  );
}

const card = async () => within(await screen.findByRole("region", { name: "O agent tem 2 perguntas" }));

test("as perguntas viram um cartão com as opções, e Enviar manda uma resposta por pergunta", async () => {
  const answer = vi.spyOn(api, "answerPermission").mockResolvedValue(undefined);
  renderAt(`/tasks/${base.id}`);
  const region = await card();
  expect(screen.getAllByText("Esperando você responder às perguntas do agent").length).toBeGreaterThan(0);
  expect(region.getByText("Bebida")).toBeTruthy();
  expect(region.getByText("forte")).toBeTruthy();
  const send = region.getByRole("button", { name: "Enviar respostas" }) as HTMLButtonElement;
  expect(send.disabled).toBe(true);
  expect(region.getByText("Responda todas as perguntas para enviar.")).toBeTruthy();

  fireEvent.click(region.getByRole("radio", { name: "Café" }));
  fireEvent.click(region.getByRole("checkbox", { name: /Fim/ }));
  fireEvent.click(region.getByRole("checkbox", { name: /Intro/ }));
  const others = region.getAllByLabelText("Outra resposta");
  fireEvent.input(others[1]!, { target: { value: "um apêndice" } });
  await waitFor(() => expect(send.disabled).toBe(false));
  fireEvent.click(send);
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, "r1", {
    decision: "allow",
    answers: { "Chá ou café?": "Café", "Quais seções?": "Intro, Fim, um apêndice" },
  }));

  // A decisão no log vira o histórico com as respostas.
  await decision(4, { allow: true, by: "user", answers: { "Chá ou café?": "Café", "Quais seções?": "Intro, Fim, um apêndice" } });
  expect(await screen.findByText("Você respondeu")).toBeTruthy();
  const given = within(screen.getByLabelText("Suas respostas"));
  expect(given.getByText("Chá ou café?")).toBeTruthy();
  expect(given.getByText("Intro, Fim, um apêndice")).toBeTruthy();
  expect(screen.queryByRole("region", { name: "O agent tem 2 perguntas" })).toBeNull();
});

test("escrever numa escolha só troca a opção pelo texto, e Pular nega sem resposta", async () => {
  const answer = vi.spyOn(api, "answerPermission").mockResolvedValue(undefined);
  renderAt(`/tasks/${base.id}`);
  const region = await card();
  fireEvent.click(region.getByRole("radio", { name: "Chá" }));
  fireEvent.input(region.getAllByLabelText("Outra resposta")[0]!, { target: { value: "água" } });
  await waitFor(() => expect((region.getByRole("radio", { name: "Chá" }) as HTMLElement).getAttribute("aria-checked")).toBe("false"));
  fireEvent.click(region.getByRole("button", { name: "Pular" }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, "r1", { decision: "deny" }));
  await decision(4, { allow: false, by: "user" });
  expect(await screen.findByText("Você pulou as perguntas")).toBeTruthy();
});

test("o cartão no lugar do campo recebe o foco que caiu no body, e Esc pula as perguntas", async () => {
  const answer = vi.spyOn(api, "answerPermission").mockResolvedValue(undefined);
  renderAt(`/tasks/${base.id}`);
  const region = await screen.findByRole("region", { name: "O agent tem 2 perguntas" });
  await waitFor(() => expect(document.activeElement).toBe(region));
  fireEvent.keyDown(region, { key: "Escape" });
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, "r1", { decision: "deny" }));
});

test("o cartão de perguntas não tira o foco de quem digita em outro campo", async () => {
  const other = document.createElement("textarea");
  document.body.append(other);
  other.focus();
  try {
    renderAt(`/tasks/${base.id}`);
    await card();
    await act(async () => {});
    expect(document.activeElement).toBe(other);
  } finally {
    other.remove();
  }
});
