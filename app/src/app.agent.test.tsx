import { visibleControl } from "@/test/visible-controls";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type AgentInfo, type ModelInfo, type Preset, type Project, type Task, type TaskEvent } from "@/api";
import { runAction } from "@/lib/actions";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";
import { sessionDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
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

const reviewer: Preset = {
  id: "preset-revisor",
  name: "Revisor",
  description: "Revisa um diff em busca de bugs",
  agent: "codex",
  model: "gpt-6.2-sol",
  effort: "high",
  autonomy: "read_only",
  isolated: false,
  instructions: "Comece com APROVADO ou MUDANÇAS NECESSÁRIAS.",
  delegates_to: [],
  max_cost_usd: null, code_index: false,
  created_at: "2026-11-24T00:00:00Z",
  updated_at: "2026-11-24T00:00:00Z",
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
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true }));
  approve = false;
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === task.id) return task;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "presets").mockResolvedValue([reviewer]);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  const model = (id: string, name: string, extra: Partial<ModelInfo> = {}): ModelInfo =>
    ({ id, name, description: null, provider: null, default: false, efforts: [], default_effort: null, ...extra });
  // O do Oh My Pi chega depois de a lista abrir: o campo não pode remontar e fechar a lista no meio do uso.
  vi.spyOn(api, "models").mockImplementation(async (kind) => (kind === "omp" && (await new Promise((r) => setTimeout(r, 300))), {
    claude_code: [model("sonnet", "Sonnet 5.5", { default: true, description: "Rápido" })],
    codex: [model("gpt-6.2-sol", "GPT-6.2-Sol", { efforts: ["low", "high"], default_effort: "low" })],
    omp: [
      model("anthropic/claude-sonnet-5-5", "Claude Sonnet 5.5", { provider: "anthropic" }),
      model("openai-codex/gpt-6.2-sol", "GPT-6.2-Sol", { provider: "openai-codex" }),
    ],
    agy: [model("gemini-4-neon-high", "Gemini 4 Neon (High)")],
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
  agent.snapshot().filter(visibleControl);

test("lê sessões só dos projetos cadastrados e agrupa o resto por diretório", async () => {
  const outside: Task = { ...task, id: "fora", cwd: "/outra-pasta/app", role: "avulsa" };
  vi.spyOn(api, "tasks").mockResolvedValue([task, outside]);
  const added = vi.spyOn(api, "addProject").mockResolvedValue({ ...project, id: "p2", path: outside.cwd });
  // Sem Tauri: o navegador lê as sessões pelo daemon, como o desktop.
  const sessions = vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [
      { ...sessionDefaults, agent: "claude_code", id: "shared", title: "Revisar a interface", cwd: `${task.cwd}/sub`, updated_at_ms: 2, archived: false },
      { ...sessionDefaults, agent: "codex", id: "shared", title: "Ajustar os testes", cwd: task.cwd, updated_at_ms: 1, archived: true },
      { ...sessionDefaults, agent: "codex", id: "other", title: "Sessão avulsa", cwd: null, updated_at_ms: 3, archived: false },
    ],
    unreadable: 0,
  });
  const conversation = vi.spyOn(api, "sessionConversation").mockResolvedValue([
    { type: "user_message", text: "Veja o relatório de cobertura.", ts: null },
    { type: "tool_call", id: "run", name: "Bash", input: { command: "ls" }, ts: null },
    { type: "tool_result", id: "run", output: "coverage.txt", is_error: false, ts: null },
    { type: "message", text: "Relatório encontrado.", ts: null },
  ]);
  renderApp();
  await screen.findByRole("heading", { name: "liste os arquivos" });
  const tasks = screen.getByRole("listbox", { name: "Tarefas — projeto" });
  const history = await screen.findByRole("listbox", { name: "Sessões — projeto" });
  expect(within(history).getAllByRole("option")).toHaveLength(2);
  expect(screen.queryByText("Sessão avulsa")).toBeNull();
  expect(sessions).toHaveBeenCalledTimes(1);

  expect(screen.getByRole("button", { name: "Projeto app" }).getAttribute("aria-expanded")).toBe("false");
  const opened = await agent.act({ steps: [{ ref: "Projeto app", action: "toggle" }] });
  expect(opened.ok, opened.error?.message).toBe(true);
  expect(within(await screen.findByRole("listbox", { name: `Tarefas — ${outside.cwd}` })).getByText("avulsa")).toBeTruthy();
  expect(screen.queryByRole("listbox", { name: `Sessões — ${outside.cwd}` })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Opções de app" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Adicionar como projeto" }));
  await waitFor(() => expect(added).toHaveBeenCalledWith(outside.cwd));

  fireEvent.click(screen.getByRole("combobox", { name: "Filtrar sessões em todos os projetos" }));
  fireEvent.click(await screen.findByRole("option", { name: "Codex" }));
  expect(within(history).queryByText("Revisar a interface")).toBeNull();
  fireEvent.click(within(history).getByRole("option", { name: /Ajustar os testes/ }));
  await screen.findByRole("heading", { name: "Ajustar os testes" });
  expect(screen.getByText("Sessão arquivada")).toBeTruthy();
  expect(await screen.findByText("Relatório encontrado.")).toBeTruthy();
  expect(conversation).toHaveBeenCalledWith("codex", "shared");
  const tool = screen.getByRole("button", { name: /Bash/ });
  expect(tool.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(tool);
  expect(await screen.findByText("coverage.txt")).toBeTruthy();

  fireEvent.click(within(tasks).getByRole("option"));
  await screen.findByRole("heading", { name: "liste os arquivos" });
  const refreshed = await agent.act({ steps: [{ ref: "Atualizar sessões", action: "press" }] });
  expect(refreshed.ok, refreshed.error?.message).toBe(true);
  await waitFor(() => expect(sessions.mock.calls.length).toBeGreaterThan(1));
});

test("um agent encontra cada controle da tarefa e continua a conversa só com aprovação", async () => {
  renderApp();
  await screen.findByRole("heading", { name: "liste os arquivos" });
  await screen.findByText("conectado");

  const components = visible();
  for (const entry of components) {
    expect(entry.label, `${entry.component} ${entry.ref} sem nome`).toBeTruthy();
  }
  const labels = components.map((entry) => entry.label);
  for (const label of [
    "Filtrar tarefas",
    "Tarefas — projeto",
    "Novo trabalho",
    "Mais",
    "Detalhe da conversa",
    "Continuar a conversa",
    "Enviar ao agent",
  ]) {
    expect(labels, `${label} não aparece para o agent`).toContain(label);
  }

  // O menu do detalhe é um popover: o clique abre e a opção vem pelo papel.
  fireEvent.click(screen.getByRole("button", { name: "Detalhe da conversa" }));
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "Detalhado" }));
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
  await waitFor(() => expect(sent).toHaveBeenCalledWith(task.id, "e agora?", {}));
});

test("um agent delega uma tarefa pelo diálogo só com aprovação", async () => {
  renderApp();
  await screen.findByText("conectado");
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...task, id: "novo", status: "queued" });

  fireEvent.click(await screen.findByRole("button", { name: "Novo trabalho" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const delegate = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  await delegate.findByRole("radio", { name: /Oh My Pi/ });

  const dialogLabels = visible().map((entry) => entry.label);
  for (const label of ["Agent", "Preset ou função", "Modelo", "Esforço", "Projeto", "Autonomia", "Instruções"]) {
    expect(dialogLabels, `${label} não aparece para o agent`).toContain(label);
  }

  await agent.act({ steps: [{ ref: "Agent", action: "setValue", args: ["omp"] }] });
  let model = screen.getByRole<HTMLInputElement>("combobox", { name: "Modelo" });
  fireEvent.click(screen.getByRole("button", { name: "Mostrar modelos" }));
  // As sugestões do Oh My Pi vêm agrupadas por provedor.
  const suggestions = await screen.findByRole("listbox", { name: "Modelo" });
  // O catálogo chega depois da lista abrir.
  await waitFor(() =>
    expect(within(suggestions).getAllByRole("group").map((g) => g.textContent)).toEqual([
      expect.stringContaining("anthropic"),
      expect.stringContaining("openai-codex"),
    ]),
  );
  fireEvent.click(await screen.findByRole("option", { name: "GPT-6.2-Sol (openai-codex/gpt-6.2-sol)" }));
  // O campo mostra o nome amigável; o id fica logo abaixo.
  expect(model.value).toBe("GPT-6.2-Sol");
  expect(screen.getByText("openai-codex/gpt-6.2-sol", { selector: "p" })).toBeTruthy();

  const fill = await agent.act({
    steps: [
      { ref: "Agent", action: "setValue", args: ["codex"] },
      { ref: "Preset ou função", action: "setValue", args: ["testador"] },
      { ref: "Autonomia", action: "setValue", args: ["read_only"] },
      { ref: "Instruções", action: "setValue", args: ["rode os testes"] },
    ],
  });
  expect(fill.ok, fill.error?.message).toBe(true);
  model = screen.getByRole<HTMLInputElement>("combobox", { name: "Modelo" });
  expect(model.value).toBe("");
  fireEvent.click(screen.getByRole("button", { name: "Mostrar modelos" }));
  fireEvent.click(await screen.findByRole("option", { name: "GPT-6.2-Sol (gpt-6.2-sol)" }));
  expect(model.value).toBe("GPT-6.2-Sol");
  const effort = await agent.act({ steps: [{ ref: "Esforço", action: "setValue", args: ["high"] }] });
  expect(effort.ok, effort.error?.message).toBe(true);
  expect(screen.queryByRole("option", { name: "GPT-6.2-Sol (openai-codex/gpt-6.2-sol)" })).toBeNull();

  const press = { steps: [{ ref: "Delegar tarefa", action: "press", args: ["Delegar"] }] };
  expect((await agent.act(press)).ok).toBe(false);
  expect(submit).not.toHaveBeenCalled();

  approve = true;
  {
    const result = await agent.act(press);
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() =>
    expect(submit).toHaveBeenCalledWith({
      agent: "codex",
      prompt: "rode os testes",
      cwd: project.path,
      role: "testador",
      preset_id: null,
      model: "gpt-6.2-sol",
      effort: "high",
      autonomy: "read_only",
      isolated: false,
      source: null,
    }),
  );
});

test("escolher um preset preenche a delegação e vai com a tarefa", async () => {
  renderApp();
  await screen.findByText("Há um arquivo.");
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...task, id: "novo", status: "queued", role: "Revisor" });
  approve = true;
  {
    fireEvent.click(await screen.findByRole("button", { name: "Novo trabalho" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  }
  const delegate = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  await delegate.findByRole("radio", { name: /Codex/ });

  // O nome do preset, em qualquer caixa, traz a configuração dele para o formulário.
  {
    const fill = await agent.act({
      steps: [
        { ref: "Preset ou função", action: "setValue", args: ["revisor"] },
        { ref: "Instruções", action: "setValue", args: ["revise o diff"] },
      ],
    });
    expect(fill.ok, fill.error?.message).toBe(true);
  }
  expect(screen.getByText(/Preset Revisor: as instruções e os limites dele vão com a tarefa/)).toBeTruthy();
  expect(delegate.getByRole("radio", { name: /Codex/ }).getAttribute("aria-checked")).toBe("true");
  // O nome amigável aparece quando o catálogo do agent do preset carrega.
  await waitFor(() =>
    expect(screen.getByRole<HTMLInputElement>("combobox", { name: "Modelo" }).value).toBe("GPT-6.2-Sol"),
  );

  {
    const result = await agent.act({ steps: [{ ref: "Delegar tarefa", action: "press", args: ["Delegar"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() =>
    expect(submit).toHaveBeenCalledWith(expect.objectContaining({
      agent: "codex",
      role: null,
      preset_id: "preset-revisor",
      model: "gpt-6.2-sol",
      effort: "high",
      autonomy: "read_only",
    })),
  );
});

test("presets são criados e editados na tela Agents", async () => {
  const created = vi.spyOn(api, "createPreset").mockImplementation(async (input) => ({
    ...input, id: "novo", created_at: "2026-11-24T00:00:00Z", updated_at: "2026-11-24T00:00:00Z",
  }));
  const updated = vi.spyOn(api, "updatePreset").mockImplementation(async (id, input) => ({ ...reviewer, ...input, id }));
  vi.spyOn(api, "bots").mockResolvedValue([]);
  vi.spyOn(api, "botSummaries").mockResolvedValue([]);
  renderApp();
  // A ação "Agents" (paleta, atalhos) leva à tela da área de bots.
  await screen.findByRole("navigation", { name: "Navegação principal" });
  runAction("tasks.presets");
  await screen.findByRole("heading", { level: 1, name: "Agents" });
  const dialog = document.body;

  // Abre no primeiro preset, já com os valores dele.
  const name = await within(dialog).findByRole<HTMLInputElement>("textbox", { name: "Nome" });
  await waitFor(() => expect(name.value).toBe("Revisor"));
  // Modelo e esforço usam o catálogo da CLI, como no diálogo de delegar.
  await waitFor(() =>
    expect(within(dialog).getByRole<HTMLInputElement>("combobox", { name: "Modelo" }).value).toBe("GPT-6.2-Sol"),
  );
  fireEvent.click(within(dialog).getByRole("button", { name: "Mostrar modelos" }));
  expect(await screen.findByRole("option", { name: "GPT-6.2-Sol (gpt-6.2-sol)" })).toBeTruthy();
  fireEvent.keyDown(within(dialog).getByRole("combobox", { name: "Modelo" }), { key: "Escape" });
  fireEvent.input(within(dialog).getByRole("textbox", { name: "Teto de custo (US$)" }), { target: { value: "2,5" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Salvar preset" }));
  await waitFor(() =>
    expect(updated).toHaveBeenCalledWith(
      "preset-revisor",
      expect.objectContaining({ name: "Revisor", model: "gpt-6.2-sol", effort: "high", max_cost_usd: 2.5 }),
    ),
  );

  // Um preset novo pode delegar para os que já existem.
  fireEvent.click(within(dialog).getByRole("button", { name: "Novo preset" }));
  await waitFor(() => expect(within(dialog).getByRole<HTMLInputElement>("textbox", { name: "Nome" }).value).toBe(""));
  fireEvent.input(within(dialog).getByRole("textbox", { name: "Nome" }), { target: { value: "Chefe" } });
  fireEvent.input(within(dialog).getByRole("textbox", { name: "Instruções" }), { target: { value: "Divida o trabalho." } });
  fireEvent.click(within(dialog).getByRole("checkbox", { name: "Revisor" }));
  fireEvent.click(within(dialog).getByRole("button", { name: "Criar preset" }));
  await waitFor(() =>
    expect(created).toHaveBeenCalledWith(expect.objectContaining({
      name: "Chefe",
      instructions: "Divida o trabalho.",
      delegates_to: ["preset-revisor"],
      max_cost_usd: null,
    })),
  );
});

test("a tarefa mostra a árvore que delegou e o custo somado", async () => {
  const child: Task = {
    ...task, id: "filha", role: "implementador", prompt: "crie o arquivo", agent: "codex",
    status: "running", finished_at: null, cost_usd: 0.2, parent_id: task.id, root_id: task.id,
  };
  const grandchild: Task = { ...child, id: "neta", role: "testador", cost_usd: 0.25, parent_id: child.id };
  vi.spyOn(api, "tasks").mockResolvedValue([task, child]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task, child, grandchild]);
  renderApp();

  // A árvore mostra filhos e netos; o custo soma a árvore inteira abaixo da tarefa.
  const tree = await screen.findByRole("tree", { name: "Árvore de delegação" });
  await waitFor(() => expect(within(tree).getAllByRole("link")).toHaveLength(2));
  const links = within(tree).getAllByRole("link");
  expect(links[0].textContent).toContain("implementador");
  expect(links[0].textContent).toContain("crie o arquivo");
  expect(links[0].getAttribute("href")).toContain("/tasks/filha");
  expect(links[1].getAttribute("href")).toContain("/tasks/neta");
  expect(screen.getByText("Custo com subtarefas").nextElementSibling?.textContent).toContain("0,50");
  // Na barra lateral a subtarefa vem marcada.
  expect(await screen.findByText("subtarefa")).toBeTruthy();
});

test("o que conta como sessão ativa segue a configuração", async () => {
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [{ ...sessionDefaults, agent: "claude_code", id: "agora", title: "Em uso", cwd: task.cwd, updated_at_ms: Date.now(), archived: false }],
    unreadable: 0,
  });
  const activity = () => screen.getByRole("button", { name: "Projeto projeto" }).querySelector("[data-activity]");

  renderApp();
  await screen.findByRole("listbox", { name: "Sessões — projeto" });
  await waitFor(() => expect(activity()?.textContent).toContain("1 sessão ativa"));
  cleanup();

  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, sessionActivity: "terminal" }));
  renderApp();
  await screen.findByRole("listbox", { name: "Sessões — projeto" });
  expect(activity()).toBeNull();
});

test("citar pelo menu mantém o rascunho e não envia a resposta", async () => {
  const sent = vi.spyOn(api, "sendMessage");
  renderApp();
  const box = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" });
  const edit = await agent.act({ steps: [{ ref: "Continuar a conversa", action: "setValue", args: ["Rascunho"] }] });
  expect(edit.ok, edit.error?.message).toBe(true);
  expect(box.value).toBe("Rascunho");
  fireEvent.contextMenu(await screen.findByText("Há um arquivo."));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Citar na resposta" }));
  expect(box.value).toBe("Rascunho\n\n> Há um arquivo.\n\n");
  expect(sent).not.toHaveBeenCalled();
});

test("abrir outra conversa com uma mensagem deixa o texto no formulário", async () => {
  renderApp();
  fireEvent.contextMenu(await screen.findByText("Há um arquivo."));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Continuar em novo chat" }));
  const dialog = await screen.findByRole("dialog", { name: "Continuar em novo chat" });
  expect(within(dialog).getByDisplayValue("Há um arquivo.")).toBeTruthy();
});
