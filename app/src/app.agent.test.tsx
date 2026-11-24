import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type AgentInfo, type ModelInfo, type Project, type Task, type TaskEvent } from "@/api";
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

const project: Project = {
  id: "p1",
  name: "projeto",
  path: "/home/dev/projeto",
  created_at: "2026-11-24T00:00:00Z",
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
  { kind: "omp", label: "Oh My Pi", binary: "omp", path: "/bin/omp", available: true },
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
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  approve = false;
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === task.id) return task;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 1, failed: 0, cancelled: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  const model = (id: string, name: string, extra: Partial<ModelInfo> = {}): ModelInfo =>
    ({ id, name, description: null, provider: null, default: false, ...extra });
  vi.spyOn(api, "models").mockImplementation(async (kind) => ({
    claude_code: [model("sonnet", "Sonnet 5.5", { default: true, description: "Rápido" })],
    codex: [model("gpt-6.2-sol", "GPT-6.2-Sol")],
    omp: [
      model("anthropic/claude-sonnet-5-5", "Claude Sonnet 5.5", { provider: "anthropic" }),
      model("openai-codex/gpt-6.2-sol", "GPT-6.2-Sol", { provider: "openai-codex" }),
    ],
  })[kind]);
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

test("lê sessões só dos projetos cadastrados e agrupa o resto por diretório", async () => {
  const outside: Task = { ...task, id: "fora", cwd: "/outra-pasta/app", role: "avulsa" };
  vi.spyOn(api, "tasks").mockResolvedValue([task, outside]);
  const added = vi.spyOn(api, "addProject").mockResolvedValue({ ...project, id: "p2", path: outside.cwd });
  const invoke = vi.fn(async (command: string, _args?: unknown) => {
    if (command === "list_sessions") return {
      sessions: [
        { agent: "claude_code", id: "shared", title: "Revisar a interface", cwd: `${task.cwd}/sub`, updated_at_ms: 2, archived: false },
        { agent: "codex", id: "shared", title: "Ajustar os testes", cwd: task.cwd, updated_at_ms: 1, archived: true },
        { agent: "codex", id: "other", title: "Sessão avulsa", cwd: null, updated_at_ms: 3, archived: false },
      ],
      unreadable: 0,
    };
    if (command === "read_session_conversation") return [
      { type: "user_message", text: "Veja o relatório de cobertura.", ts: null },
      { type: "tool_call", id: "run", name: "Bash", input: { command: "ls" }, ts: null },
      { type: "tool_result", id: "run", output: "coverage.txt", is_error: false, ts: null },
      { type: "message", text: "Relatório encontrado.", ts: null },
    ];
    throw new Error(`Comando inesperado: ${command}`);
  });
  vi.stubGlobal("__TAURI__", { core: { invoke } });
  renderApp();
  await screen.findByRole("heading", { name: "revisor" });
  const tasks = screen.getByRole("listbox", { name: "Tarefas — projeto" });
  const history = await screen.findByRole("listbox", { name: "Sessões — projeto" });
  expect(within(history).getAllByRole("option")).toHaveLength(2);
  expect(screen.queryByText("Sessão avulsa")).toBeNull();
  expect(invoke.mock.calls).toEqual([["list_sessions", { projects: [project.path] }]]);

  expect(screen.getByRole("button", { name: "Projeto app" }).getAttribute("aria-expanded")).toBe("false");
  const opened = await agent.act({ steps: [{ ref: "Projeto app", action: "toggle" }] });
  expect(opened.ok, opened.error?.message).toBe(true);
  expect(within(await screen.findByRole("listbox", { name: `Tarefas — ${outside.cwd}` })).getByText("avulsa")).toBeTruthy();
  expect(screen.queryByRole("listbox", { name: `Sessões — ${outside.cwd}` })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Opções de app" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Adicionar como projeto" }));
  await waitFor(() => expect(added).toHaveBeenCalledWith(outside.cwd));

  fireEvent.click(screen.getByRole("radio", { name: "Codex" }));
  expect(within(history).queryByText("Revisar a interface")).toBeNull();
  fireEvent.click(within(history).getByRole("option", { name: /Ajustar os testes/ }));
  await screen.findByRole("heading", { name: "Ajustar os testes" });
  expect(screen.getByText("Sessão arquivada")).toBeTruthy();
  expect(await screen.findByText("Relatório encontrado.")).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("read_session_conversation", { agent: "codex", id: "shared" });
  const tool = screen.getByRole("button", { name: /Bash/ });
  expect(tool.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(tool);
  expect(await screen.findByText("coverage.txt")).toBeTruthy();

  fireEvent.click(within(tasks).getByRole("option"));
  await screen.findByRole("heading", { name: "revisor" });
  const refreshed = await agent.act({ steps: [{ ref: "Atualizar sessões", action: "press" }] });
  expect(refreshed.ok, refreshed.error?.message).toBe(true);
  await waitFor(() => expect(invoke.mock.calls.filter(([c]) => c === "list_sessions").length).toBeGreaterThan(1));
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
    "Tarefas — projeto",
    "Delegar tarefa",
    "Reenviar como nova",
    "Excluir",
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
  await screen.findByRole("radio", { name: /Oh My Pi/ });

  const dialogLabels = visible().map((entry) => entry.label);
  for (const label of ["Agent", "Função", "Modelo", "Projeto", "Autonomia", "Instruções"]) {
    expect(dialogLabels, `${label} não aparece para o agent`).toContain(label);
  }

  await agent.act({ steps: [{ ref: "Agent", action: "setValue", args: ["omp"] }] });
  let model = screen.getByRole<HTMLInputElement>("combobox", { name: "Modelo" });
  act(() => model.focus());
  // As sugestões do Oh My Pi vêm agrupadas por provedor.
  const suggestions = await screen.findByRole("listbox", { name: "Modelo" });
  expect(within(suggestions).getAllByRole("group").map((g) => g.textContent)).toEqual([
    expect.stringContaining("anthropic"),
    expect.stringContaining("openai-codex"),
  ]);
  fireEvent.click(await screen.findByRole("option", { name: "GPT-6.2-Sol (openai-codex/gpt-6.2-sol)" }));
  expect(model.value).toBe("openai-codex/gpt-6.2-sol");
  expect(screen.getByText("GPT-6.2-Sol", { selector: "p" })).toBeTruthy();

  const fill = await agent.act({
    steps: [
      { ref: "Agent", action: "setValue", args: ["codex"] },
      { ref: "Função", action: "setValue", args: ["testador"] },
      { ref: "Autonomia", action: "setValue", args: ["read_only"] },
      { ref: "Instruções", action: "setValue", args: ["rode os testes"] },
    ],
  });
  expect(fill.ok, fill.error?.message).toBe(true);
  model = screen.getByRole<HTMLInputElement>("combobox", { name: "Modelo" });
  expect(model.value).toBe("");
  act(() => model.focus());
  fireEvent.click(await screen.findByRole("option", { name: "GPT-6.2-Sol (gpt-6.2-sol)" }));
  expect(model.value).toBe("gpt-6.2-sol");
  expect(screen.queryByRole("option", { name: "GPT-6.2-Sol (openai-codex/gpt-6.2-sol)" })).toBeNull();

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
      cwd: project.path,
      role: "testador",
      model: "gpt-6.2-sol",
      autonomy: "read_only",
      isolated: false,
    }),
  );
});

test("o que conta como sessão ativa segue a configuração", async () => {
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  const invoke = vi.fn(async (command: string) => {
    if (command === "list_sessions") return {
      sessions: [{ agent: "claude_code", id: "agora", title: "Em uso", cwd: task.cwd, updated_at_ms: Date.now(), archived: false }],
      unreadable: 0,
    };
    throw new Error(`Comando inesperado: ${command}`);
  });
  vi.stubGlobal("__TAURI__", { core: { invoke } });
  const activity = () => screen.getByRole("button", { name: "Projeto projeto" }).querySelector("[data-activity]");

  renderApp();
  await screen.findByRole("listbox", { name: "Sessões — projeto" });
  await waitFor(() => expect(activity()?.textContent).toContain("1 sessão ativa"));
  cleanup();

  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", sessionActivity: "terminal" }));
  renderApp();
  await screen.findByRole("listbox", { name: "Sessões — projeto" });
  expect(activity()).toBeNull();
});
