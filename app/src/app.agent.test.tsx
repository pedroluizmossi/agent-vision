import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";

const task: Task = {
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "liste os arquivos",
  cwd: "/home/dev/projeto",
  role: "revisor",
  model: "haiku",
  autonomy: "read_only",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:00:05Z",
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.05,
  summary: "Há um arquivo.",
  retry_of: null,
  turns: 1,
};

const events: TaskEvent[] = [
  { type: "user_message", text: "liste os arquivos" },
  { type: "session_started", session_id: "s1", model: "haiku" },
  { type: "tool_call", id: "c1", name: "Bash", input: { command: "ls" } },
  { type: "tool_result", id: "c1", output: "a.txt", is_error: false },
  { type: "message", text: "Há um arquivo." },
  { type: "result", text: "Há um arquivo.", is_error: false, cost_usd: 0.05, duration_ms: 900 },
].map((e, i) => ({ ...e, task_id: task.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent);

const agents: AgentInfo[] = [
  { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
];

class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

let approve = false;
const agent = createAgent({ allow: (step) => !step.confirm || approve });

beforeEach(() => {
  approve = false;
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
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

const visible = () =>
  agent.snapshot().filter((entry) => !entry.offPage && entry.component !== "more");

test("lista o histórico local, filtra pelo agente e atualiza pelo app", async () => {
  const invoke = vi.fn().mockResolvedValue({
    sessions: [
      { agent: "claude_code", id: "claude-1", title: "Revisar a interface", cwd: "/projetos/app", updated_at_ms: 2, archived: false },
      { agent: "codex", id: "codex-1", title: "Ajustar os testes", cwd: "/projetos/app", updated_at_ms: 1, archived: true },
    ],
    unreadable: 0,
  });
  vi.stubGlobal("__TAURI__", { core: { invoke } });
  renderApp();
  await screen.findByRole("heading", { name: "revisor" });
  fireEvent.click(screen.getByRole("link", { name: "Sessões" }));
  const list = await screen.findByRole("list", { name: "Sessões encontradas" });
  expect(within(list).getAllByRole("listitem")).toHaveLength(2);
  expect(within(list).getByText("Arquivada")).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("list_sessions");

  const controls = visible();
  const filter = controls.find((entry) => entry.label === "Filtrar sessões");
  expect(filter).toBeDefined();
  expect(controls.some((entry) => entry.label === "Atualizar sessões")).toBe(true);
  fireEvent.click(screen.getByRole("radio", { name: "Codex" }));
  expect(within(list).getAllByRole("listitem")).toHaveLength(1);
  expect(within(list).getByText("Ajustar os testes")).toBeTruthy();

  const refreshed = await agent.act({ steps: [{ ref: "Atualizar sessões", action: "press" }] });
  expect(refreshed.ok, refreshed.error?.message).toBe(true);
  await waitFor(() => expect(invoke).toHaveBeenCalledTimes(2));
});

test("um agent encontra cada controle da tarefa e continua a conversa só com aprovação", async () => {
  renderApp();
  await screen.findByRole("heading", { name: "revisor" });
  await screen.findByText("conectado");

  const components = visible();
  for (const entry of components) {
    expect(entry.label, `${entry.component} ${entry.ref} sem nome`).toBeTruthy();
  }
  const labels = components.map((entry) => entry.label);
  for (const label of [
    "Filtrar tarefas",
    "Tarefas",
    "Delegar tarefa",
    "Reenviar como nova",
    "Detalhes técnicos",
    "Continuar a conversa",
    "Enviar ao agent",
  ]) {
    expect(labels, `${label} não aparece para o agent`).toContain(label);
  }

  const toggled = await agent.act({
    steps: [{ ref: "Detalhes técnicos", action: "toggle" }],
  });
  expect(toggled.ok, toggled.error?.message).toBe(true);
  await screen.findByText(/sessão s1/);

  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...task, status: "queued" });
  const send = {
    steps: [
      { ref: "Continuar a conversa", action: "setValue", args: ["e agora?"] },
      { ref: "Enviar ao agent", action: "press" },
    ],
  };
  expect((await agent.act(send)).ok).toBe(false);
  expect(sent).not.toHaveBeenCalled();

  approve = true;
  const result = await agent.act(send);
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(sent).toHaveBeenCalledWith(task.id, "e agora?"));
});

test("um agent delega uma tarefa pelo diálogo só com aprovação", async () => {
  renderApp();
  await screen.findByText("conectado");
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...task, id: "novo", status: "queued" });

  const opened = await agent.act({ steps: [{ ref: "Delegar tarefa", action: "press" }] });
  expect(opened.ok, opened.error?.message).toBe(true);
  await screen.findByRole("dialog", { name: "Delegar tarefa" });

  const dialogLabels = visible().map((entry) => entry.label);
  for (const label of ["Agent", "Função", "Modelo", "Diretório de trabalho", "Autonomia", "Instruções"]) {
    expect(dialogLabels, `${label} não aparece para o agent`).toContain(label);
  }

  const fill = await agent.act({
    steps: [
      { ref: "Agent", action: "setValue", args: ["codex"] },
      { ref: "Função", action: "setValue", args: ["testador"] },
      { ref: "Diretório de trabalho", action: "setValue", args: ["/tmp"] },
      { ref: "Autonomia", action: "setValue", args: ["read_only"] },
      { ref: "Instruções", action: "setValue", args: ["rode os testes"] },
    ],
  });
  expect(fill.ok, fill.error?.message).toBe(true);

  const press = { steps: [{ ref: "Delegar tarefa", action: "press", args: ["Delegar"] }] };
  expect((await agent.act(press)).ok).toBe(false);
  expect(submit).not.toHaveBeenCalled();

  approve = true;
  await act(async () => {
    const result = await agent.act(press);
    expect(result.ok, result.error?.message).toBe(true);
  });
  await waitFor(() =>
    expect(submit).toHaveBeenCalledWith({
      agent: "codex",
      prompt: "rode os testes",
      cwd: "/tmp",
      role: "testador",
      model: null,
      autonomy: "read_only",
    }),
  );
});
