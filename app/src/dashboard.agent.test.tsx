import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Project, type Task, type UsageRow } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, usageRowDefaults, taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

const projects: Project[] = [
  { id: "p1", name: "app", path: "/home/dev/app", created_at: "2026-11-24T00:00:00Z" },
  { id: "p2", name: "lib", path: "/home/dev/lib", created_at: "2026-11-24T00:00:00Z" },
];

const created: Task = { ...taskDefaults,
  id: "99999999-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "corrija o teste",
  cwd: "/home/dev/lib",
  role: null,
  model: null,
  autonomy: "read_only",
  status: "queued",
  created_at: "2026-11-24T00:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: null,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 0,
};

const usage: UsageRow[] = [
  { ...usageRowDefaults, day: "2026-11-24", agent: "claude_code", model: "opus", cwd: "/home/dev/app", tasks: 3, failed: 1, cost_usd: 3, duration_s: 300 },
  { ...usageRowDefaults, day: "2026-11-23", agent: "claude_code", model: null, cwd: "/home/dev/app", tasks: 1, failed: 0, cost_usd: 1, duration_s: 100 },
  { ...usageRowDefaults, day: "2026-11-23", agent: "codex", model: null, cwd: "/home/dev/lib", tasks: 2, failed: 0, cancelled: 1, cost_usd: 0.5, duration_s: 90 },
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

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem(
    "av.settings",
    JSON.stringify({ language: "pt-BR", agent: "codex", autonomy: "read_only" }),
  );
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "dashboardTasks").mockImplementation(() => api.tasks());
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(created);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "", binary: "claude", path: null, available: true },
    { kind: "codex", label: "", binary: "codex", path: null, available: true },
    { kind: "omp", label: "", binary: "omp", path: null, available: true },
  ]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue(usage);
});

afterEach(() => vi.unstubAllGlobals());

let queryClient: QueryClient;
function renderApp() {
  queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/"] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

async function delegateOptions() {
  const box = within(await screen.findByRole("region", { name: "Em que vamos trabalhar?" }));
  fireEvent.click(box.getByRole("radio", { name: "Delegar" }));
  fireEvent.click(box.getByRole("button", { name: "Mais opções" }));
  return box;
}

test("delegar rápido envia com o agent padrão, no último projeto usado, e abre a tarefa", async () => {
  localStorage.setItem("av.lastProject", JSON.stringify("p2"));
  const submit = vi.spyOn(api, "submit").mockResolvedValue(created);
  const router = renderApp();
  const quick = await delegateOptions();
  await waitFor(() => expect(quick.getByRole("combobox", { name: "Projeto" }).textContent).toContain("lib"));
  const form = within(quick.getByRole("textbox", { name: "Pedido rápido" }).closest("form")!);
  expect(form.getByText("Codex")).toBeTruthy();
  expect(form.getByText("Somente leitura")).toBeTruthy();

  const send = quick.getByRole("button", { name: "Enviar" }) as HTMLButtonElement;
  expect(send.disabled).toBe(true);
  {
    const result = await agent.act({
      steps: [{ ref: "Pedido rápido", action: "setValue", args: ["corrija o teste"] }],
    });
    expect(result.ok, result.error?.message).toBe(true);
  }
  expect(send.disabled).toBe(false);
  fireEvent.keyDown(quick.getByRole("textbox", { name: "Pedido rápido" }), { key: "Enter", ctrlKey: true });

  await waitFor(() =>
    expect(submit).toHaveBeenCalledWith({
      agent: "codex",
      prompt: "corrija o teste",
      cwd: "/home/dev/lib",
      autonomy: "read_only",
    }),
  );
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${created.id}`));
  expect(localStorage.getItem("av.lastProject")).toBe(JSON.stringify("p2"));
});

test("delegar rápido troca de projeto pelo seletor e mostra o erro do daemon", async () => {
  const submit = vi.spyOn(api, "submit").mockRejectedValue(new ApiError("falhou no daemon", 500));
  renderApp();
  const quick = await delegateOptions();
  await waitFor(() => expect(quick.getByRole("combobox", { name: "Projeto" }).textContent).toContain("app"));
  {
    const result = await agent.act({
      steps: [
        { ref: "Projeto", action: "setValue", args: ["p2"] },
        { ref: "Pedido rápido", action: "setValue", args: ["revise"] },
      ],
    });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(quick.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ cwd: "/home/dev/lib", prompt: "revise" })));
  expect(await quick.findByText("falhou no daemon")).toBeTruthy();
});

test("mais opções abre o diálogo completo de delegar", async () => {
  renderApp();
  const quick = await delegateOptions();
  await waitFor(() => expect((quick.getByRole("button", { name: "Delegar tarefa" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(quick.getByRole("button", { name: "Delegar tarefa" }));
  expect(await screen.findByRole("dialog", { name: "Delegar tarefa" })).toBeTruthy();
});

test("mais opções leva o pedido e o projeto do delegar rápido para o diálogo e limpa o campo", async () => {
  renderApp();
  const quick = await delegateOptions();
  await waitFor(() => expect(quick.getByRole("combobox", { name: "Projeto" }).textContent).toContain("app"));
  {
    const result = await agent.act({
      steps: [
        { ref: "Projeto", action: "setValue", args: ["p2"] },
        { ref: "Pedido rápido", action: "setValue", args: ["corrija o teste"] },
      ],
    });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(quick.getByRole("button", { name: "Delegar tarefa" }));

  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  expect(dialog.getByDisplayValue("corrija o teste")).toBeTruthy();
  await waitFor(() => expect(dialog.getByRole("combobox", { name: "Projeto" }).textContent).toContain("lib"));
  expect((quick.getByRole("textbox", { name: "Pedido rápido" }) as HTMLTextAreaElement).value).toBe("");
});

test("com o agent padrão ausente, o delegar rápido não envia e aponta para mais opções", async () => {
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "codex", label: "", binary: "codex", path: null, available: false }]);
  const submit = vi.spyOn(api, "submit");
  renderApp();
  const quick = await delegateOptions();
  await quick.findByText("Codex não está instalado. Escolha outro agent em Mais opções.");
  await act(async () => {
    await agent.act({ steps: [{ ref: "Pedido rápido", action: "setValue", args: ["algo"] }] });
  });
  expect((quick.getByRole("button", { name: "Enviar" }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.keyDown(quick.getByRole("textbox", { name: "Pedido rápido" }), { key: "Enter", ctrlKey: true });
  expect(submit).not.toHaveBeenCalled();
  expect((quick.getByRole("button", { name: "Delegar tarefa" }) as HTMLButtonElement).disabled).toBe(false);
});

test("desempenho dos agents mostra a taxa sem falha (canceladas fora), custo e tempo médios por agent e por modelo", async () => {
  renderApp();
  const perf = within(await screen.findByRole("region", { name: "Desempenho dos agents" }));
  expect(perf.getByText("Últimos 30 dias.")).toBeTruthy();
  const byAgent = within(await perf.findByRole("list", { name: "Por agent" }));
  const claude = within(byAgent.getByRole("listitem", { name: "Claude Code" }));
  expect(claude.getByText("4 tarefas")).toBeTruthy();
  expect(claude.getByText("Sem falha")).toBeTruthy();
  expect(claude.getByText("75%")).toBeTruthy();
  expect(claude.queryByText(/fora da taxa/)).toBeNull();
  expect(claude.getByText("US$ 1,00")).toBeTruthy();
  expect(claude.getByText("1 min 40 s")).toBeTruthy();
  const codex = within(byAgent.getByRole("listitem", { name: "Codex" }));
  // 2 tarefas, 1 cancelada: a taxa vale sobre a outra, que não falhou.
  expect(codex.getByText("100%")).toBeTruthy();
  expect(codex.getByText("1 cancelada, fora da taxa")).toBeTruthy();

  expect(perf.queryByRole("list", { name: "Modelos mais usados" })).toBeNull();
  fireEvent.click(perf.getByRole("radio", { name: "Modelos" }));
  const byModel = within(perf.getByRole("list", { name: "Modelos mais usados" }));
  expect(byModel.getAllByRole("listitem").map((item) => item.getAttribute("aria-label"))).toEqual([
    "opus",
    "Modelo não informado",
    "Modelo não informado",
  ]);
  expect(api.usage).toHaveBeenCalledWith(30, "tasks", undefined);
});

test("os blocos novos aparecem no personalizar e podem ser escondidos", async () => {
  renderApp();
  await screen.findByRole("region", { name: "Em que vamos trabalhar?" });
  fireEvent.click(screen.getByRole("button", { name: "Personalizar" }));
  const editor = within(await screen.findByRole("group", { name: "Layout da visão geral" }));
  expect(editor.getByText("Em que vamos trabalhar?")).toBeTruthy();
  fireEvent.click(editor.getByRole("button", { name: "Mostrar Desempenho dos agents" }));
  fireEvent.click(screen.getByRole("button", { name: "Concluir" }));
  await screen.findByRole("region", { name: "Em que vamos trabalhar?" });
  expect(screen.queryByRole("region", { name: "Desempenho dos agents" })).toBeNull();
  expect(JSON.parse(localStorage.getItem("av.layout.home")!).hidden).toEqual(["agentStats"]);
});

test("precisa de atenção mostra falhas e revisões pendentes com o motivo e a ação de cada uma", async () => {
  const failed: Task = { ...created,
    id: "11111111-0000-0000-0000-000000000001",
    prompt: "migre o banco",
    cwd: "/home/dev/app",
    status: "failed",
    created_at: "2026-11-24T08:00:00Z",
    finished_at: "2026-11-24T08:10:00Z",
  };
  const review: Task = { ...created,
    id: "22222222-0000-0000-0000-000000000002",
    prompt: "ajuste o layout",
    cwd: "/home/dev/lib",
    status: "review",
    isolated: true,
    session_id: "s1",
    created_at: "2026-11-24T09:00:00Z",
    finished_at: "2026-11-24T09:30:00Z",
    worktree: { repo: "/home/dev/lib", name: "av-2222", path: "/tmp/wt", dir: "/tmp/wt", branch: "av/2222", base: "abc", commit: null, state: "active" },
  };
  // Concluída e já mesclada: não precisa de nada.
  const merged: Task = { ...review, id: "33333333-0000-0000-0000-000000000003", prompt: "já mesclada", status: "completed", worktree: { ...review.worktree!, state: "merged" } };
  vi.spyOn(api, "tasks").mockResolvedValue([merged, review, failed]);
  const reviewSpy = vi.spyOn(api, "taskReview").mockResolvedValue({ files: [], omitted: 0, additions: 7, deletions: 2, target_branch: "main" });
  const retry = vi.spyOn(api, "retry").mockResolvedValue(created);
  renderApp();

  const attention = within(await screen.findByRole("region", { name: "Agora" }));
  const rows = await attention.findAllByRole("listitem");
  expect(rows).toHaveLength(2);
  // A falha vem antes da revisão, mesmo sendo mais antiga.
  expect(within(rows[0]).getByText("Falhou")).toBeTruthy();
  expect(within(rows[0]).getByRole("link", { name: "Abrir migre o banco" })).toBeTruthy();
  expect(within(rows[1]).getByText("Aguardando revisão")).toBeTruthy();
  expect(attention.queryByText("já mesclada")).toBeNull();
  // O tema reserva largura de ícone para botões com aria-label e svg:only-child.
  for (const row of rows) {
    const button = within(row).getByRole("button", { name: /^(Revisar|Reenviar)/ });
    expect(button.querySelector("svg:only-child")).toBeNull();
    expect(button.textContent).toMatch(/Revisar|Reenviar/);
  }
  expect(await attention.findByText("+7")).toBeTruthy();
  expect(attention.getByText("−2")).toBeTruthy();

  fireEvent.click(within(rows[0]).getByRole("button", { name: "Reenviar migre o banco" }));
  await waitFor(() => expect(retry).toHaveBeenCalledWith(failed.id));

  fireEvent.click(within(rows[1]).getByRole("button", { name: "Revisar mudanças de ajuste o layout" }));
  expect(await screen.findByRole("dialog", { name: "Mudanças desta tarefa" })).toBeTruthy();
  await waitFor(() => expect(reviewSpy).toHaveBeenCalledWith(review.id));
});

test("o pedido de um bot vem primeiro em Sua atenção, e a entrega dele não aparece duas vezes", async () => {
  const run: Task = { ...created, id: "11111111-2222-3333-4444-555555555555", status: "review", cwd: "/home/dev/app", title: "Cuida do CI: app#12",
    summary: "Achei a causa.", finished_at: "2026-11-24T00:10:00Z", meta: { "bot.id": "b1", "bot.name": "Cuida do CI" },
    worktree: { path: "/wt", branch: "av/11111111", state: "active" } as Task["worktree"] };
  const failed: Task = { ...created, id: "22222222-2222-3333-4444-555555555555", status: "failed", title: "Migrar o banco", finished_at: "2026-11-24T00:20:00Z" };
  vi.spyOn(api, "dashboardTasks").mockResolvedValue([failed, run]);
  vi.spyOn(api, "approvals").mockResolvedValue([{ task: run, actions: [{ id: "a1", task_id: run.id, tool: "task_delegate", summary: "Delegar em app: Corrija o login",
    arguments: {}, state: "pending", guarded: false, created_at: "2026-11-24T00:09:00Z" }] }]);
  renderApp();
  const now = within(await screen.findByRole("region", { name: "Agora" }));
  const row = within((await now.findByText("Delegar em app: Corrija o login")).closest("li")!);
  expect(row.getByText("Espera a sua aprovação")).toBeTruthy();
  expect(row.getByRole("link", { name: "Ver pedido" }).getAttribute("href")).toContain(run.id);
  // Uma linha por tarefa, com o pedido antes da falha, e nada a dispensar nele.
  expect(now.getAllByRole("link", { name: /^Abrir/ }).map((link) => link.textContent)).toEqual(["Cuida do CI: app#12", "Migrar o banco"]);
  expect(row.queryByRole("button", { name: /Dispensar/ })).toBeNull();
  fireEvent.click(now.getByRole("button", { name: "Dispensar tudo" }));
  await waitFor(() => expect(now.queryByText("Migrar o banco")).toBeNull());
  expect(now.getByText("Delegar em app: Corrija o login")).toBeTruthy();
});

test("a entrada conserva o texto ao trocar de modo e esconde as opções extras", async () => {
  renderApp();
  const box = within(await screen.findByRole("region", { name: "Em que vamos trabalhar?" }));
  fireEvent.input(box.getByRole("textbox"), { target: { value: "Confira este teste" } });
  fireEvent.click(box.getByRole("radio", { name: "Delegar" }));
  expect(box.getAllByRole("textbox")).toHaveLength(1);
  expect((box.getByRole("textbox") as HTMLTextAreaElement).value).toBe("Confira este teste");
  expect(box.getByRole("combobox", { name: "Projeto" })).toBeTruthy();
  expect(box.queryByRole("switch", { name: "Autonomia total nesta tarefa" })).toBeNull();
  expect(within(screen.getByRole("region", { name: "Agora" })).getByText("Nada pendente")).toBeTruthy();
});

test("concluídas mostra as cinco últimas pelo fim e abre o histórico filtrado", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue(Array.from({ length: 6 }, (_, i) => ({
    ...created, id: String(i), prompt: `Tarefa ${i}`, status: "completed", summary: "**resultado**",
    finished_at: `2026-11-2${i}T10:00:00Z`,
  })));
  renderApp();
  const recent = within(await screen.findByRole("region", { name: "Concluídas recentemente" }));
  await recent.findByText("Tarefa 5");
  expect(recent.getAllByRole("listitem")).toHaveLength(5);
  expect(recent.queryByText("Tarefa 0")).toBeNull();
  expect(recent.queryByText("**resultado**")).toBeNull();
  expect(recent.getByRole("link", { name: "Ver todas" }).getAttribute("href")).toContain("/tasks?status=");
});

test("separa permissões e perguntas da atividade ao vivo e preserva o título escolhido", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([
    { ...created, id: "permissao", status: "running", waiting: "permission", prompt: "instalar dependências" },
    { ...created, id: "pergunta", status: "completed", asking: true, title: "Escolher banco", summary: "**Qual** banco?" },
    { ...created, id: "ativa", status: "running", prompt: "**Rodar testes**\nInstruções adicionais" },
  ]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([
    { type: "message", text: "Verificando resultado", task_id: "ativa", seq: 1, ts: created.created_at },
  ]);
  renderApp();
  const attention = within(await screen.findByRole("region", { name: "Sua atenção" }));
  expect(attention.getAllByRole("listitem")).toHaveLength(2);
  expect(attention.getByText("Ver pedido").closest("a")?.href).toContain("/tasks/permissao");
  expect(attention.getByText("Responder").closest("a")?.href).toContain("/tasks/pergunta");
  expect(attention.getByText("Escolher banco")).toBeTruthy();
  expect(attention.getByText("Qual banco?")).toBeTruthy();
  const active = within(screen.getByRole("region", { name: "Em andamento" }));
  expect(active.getAllByRole("listitem")).toHaveLength(1);
  expect(active.getByText("Rodar testes")).toBeTruthy();
  expect(await active.findByText("Verificando resultado")).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Concluídas recentemente" })).toBeNull();
  expect(screen.queryByRole("region", { name: "Agents" })).toBeNull();
});

test("a permissão antiga aparece mesmo fora da primeira página do histórico", async () => {
  vi.mocked(api.tasks).mockResolvedValue(Array.from({ length: 50 }, (_, i) => ({
    ...created, id: String(i), status: "completed",
  })));
  vi.mocked(api.dashboardTasks).mockResolvedValue([
    { ...created, id: "antiga", status: "running", waiting: "permission", title: "Autorizar migração" },
  ]);
  renderApp();
  const attention = within(await screen.findByRole("region", { name: "Sua atenção" }));
  expect(attention.getByText("Autorizar migração")).toBeTruthy();
  expect(attention.getByText("Ver pedido").closest("a")?.href).toContain("/tasks/antiga");
});

test("dispensar tudo mantém a tarefa que espera permissão, na Home e no cabeçalho", async () => {
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.chat ? [] : [
    { ...created, id: "falhou", status: "failed", title: "Build quebrado", finished_at: "2026-11-24T10:00:00Z" },
    { ...created, id: "parada", status: "running", waiting: "permission", title: "Autorizar migração" },
  ]));
  renderApp();
  const attention = within(await screen.findByRole("region", { name: "Sua atenção" }));
  await screen.findByRole("button", { name: "2 aguardando você" });
  expect(attention.queryByRole("button", { name: "Dispensar Autorizar migração" })).toBeNull();

  fireEvent.click(attention.getByRole("button", { name: "Dispensar tudo" }));
  expect(attention.queryByText("Build quebrado")).toBeNull();
  expect(attention.getByText("Autorizar migração")).toBeTruthy();
  expect(attention.getByRole("button", { name: "Mostrar 1 dispensado" })).toBeTruthy();
  // Só sobrou o que não se dispensa.
  expect(attention.queryByRole("button", { name: "Dispensar tudo" })).toBeNull();
  await screen.findByRole("button", { name: "1 aguardando você" });
});

test("permite dispensar itens de atenção individualmente ou todos e restaurar", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([
    { ...created, id: "falhou", status: "failed", title: "Build quebrado", finished_at: "2026-11-24T10:00:00Z" },
    { ...created, id: "pergunta", status: "completed", asking: true, title: "Escolher porta", finished_at: "2026-11-24T11:00:00Z" },
  ]);
  renderApp();
  const attention = within(await screen.findByRole("region", { name: "Sua atenção" }));
  expect(attention.getAllByRole("listitem")).toHaveLength(2);

  fireEvent.click(attention.getByRole("button", { name: "Dispensar Build quebrado" }));
  expect(attention.getAllByRole("listitem")).toHaveLength(1);
  expect(attention.queryByText("Build quebrado")).toBeNull();
  expect(attention.getByRole("button", { name: "Mostrar 1 dispensado" })).toBeTruthy();

  fireEvent.click(attention.getByRole("button", { name: "Dispensar tudo" }));
  expect(screen.queryByRole("region", { name: "Sua atenção" })).toBeNull();
  const restore = screen.getByRole("button", { name: "Mostrar 2 dispensados" });
  fireEvent.click(restore);

  const restored = within(await screen.findByRole("region", { name: "Sua atenção" }));
  expect(restored.getAllByRole("listitem")).toHaveLength(2);
});

// Cada linha lê o diff da própria tarefa: com todas desenhadas, a abertura fazia um pedido por tarefa à espera.
test("Sua atenção mostra 20 de início, conta todas e traz o resto por um botão", async () => {
  const failed = Array.from({ length: 45 }, (_, i): Task => ({
    ...created, id: `falha-${i}`, title: `Tarefa ${i}`, status: "failed", finished_at: "2026-11-24T00:00:00Z",
  }));
  vi.spyOn(api, "dashboardTasks").mockResolvedValue(failed);
  renderApp();
  const attention = within(await screen.findByRole("region", { name: "Sua atenção" }));
  const rows = () => attention.getAllByRole("link", { name: /Tarefa \d+/ }).length;
  expect(rows()).toBe(20);
  expect(attention.getByText("45")).toBeTruthy();
  fireEvent.click(attention.getByRole("button", { name: "Mostrar mais 20" }));
  expect(rows()).toBe(40);
  fireEvent.click(attention.getByRole("button", { name: "Mostrar mais 5" }));
  expect(rows()).toBe(45);
  expect(attention.queryByRole("button", { name: /Mostrar mais/ })).toBeNull();
});

test("o desempenho dos agents continua quando uma releitura do uso falha", async () => {
  renderApp();
  const perf = within(await screen.findByRole("region", { name: "Desempenho dos agents" }));
  await perf.findByRole("list", { name: "Por agent" });
  vi.mocked(api.usage).mockRejectedValue(new Error("daemon reiniciando"));
  await act(async () => { await queryClient.invalidateQueries({ queryKey: ["usage"] }); });
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
  expect(perf.queryByRole("alert")).toBeNull();
  expect(perf.getByRole("list", { name: "Por agent" })).toBeTruthy();
});
