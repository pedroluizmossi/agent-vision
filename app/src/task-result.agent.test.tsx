import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type EventKind, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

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
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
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
  // O título é o pedido; a função fica no painel de detalhes, com a identidade da tarefa.
  const heading = screen.getByRole("heading", { level: 1, name: "revise o PR" });
  expect(screen.getAllByRole("heading", { level: 1 })).toEqual([heading]);
  expect(within(heading.closest("header")!).queryByText("Revisor")).toBeNull();
  expect(await within(document.getElementById("task-details")!).findByText("Revisor")).toBeTruthy();

  scroll.mockClear();
  fireEvent.click(screen.getByRole("button", { name: "Ver resultado" }));
  // A barra de abas do cabeçalho também rola até a aba ativa: o que importa é o resultado estar entre as chamadas.
  await waitFor(() => expect(scroll.mock.contexts).toContain(document.getElementById("task-result")));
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
  const details = within(await screen.findByRole("complementary", { name: "Detalhes da conversa" }));
  expect(await details.findByText("~US$ 1,25 (estimado pelos tokens)")).toBeTruthy();
  expect(details.getByText("Equivalente em API")).toBeTruthy();
  expect(details.getByText("~US$ 2,50 (plano por assinatura, não é gasto)")).toBeTruthy();
});

test("o detalhe da tarefa mostra tokens, turnos, cache e custo informado de cada modelo", async () => {
  renderTask([], {
    ...task,
    usage_by_model: [
      { model: "claude-opus-5-5", tokens: { input: 1200, output: 300, cached: 800, cache_write: 50 }, turns: 3, reported_usd: 0.42 },
      { model: "", tokens: { input: 10, output: 5 }, turns: 1, reported_usd: null },
    ],
  });
  // Com dois modelos, os totais ficam à vista e o detalhe por modelo abre por baixo.
  const toggle = await screen.findByRole("button", { name: "Por modelo (2)" });
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(toggle);
  const block = within(await screen.findByRole("list", { name: "Por modelo" }));
  expect(block.getByText("claude-opus-5-5")).toBeTruthy();
  expect(block.getByText(/3 turnos/)).toBeTruthy();
  expect(block.getByTitle("800 do cache")).toBeTruthy();
  expect(block.getByTitle("50 para o cache")).toBeTruthy();
  expect(block.getByTitle("Custo que a CLI informou para este modelo").textContent).toMatch(/0,42/);
  expect(block.getByTitle("100% do custo")).toBeTruthy();
  expect(block.getByText("Modelo não informado")).toBeTruthy();
  expect(block.getByText(/1 turno$/)).toBeTruthy();
});

test("com um modelo só, tokens, cache e turnos ficam num bloco, sem repetir em Por modelo", async () => {
  renderTask([], {
    ...task,
    tokens: { input: 2400, output: 600, cached: 800, cache_write: 50 },
    usage_by_model: [
      { model: "claude-opus-5-5", tokens: { input: 1200, output: 300, cached: 800, cache_write: 50 }, turns: 3, reported_usd: 0.42 },
    ],
  });
  const details = within(await screen.findByRole("complementary", { name: "Detalhes da conversa" }));
  expect(await details.findByText("Uso do cache")).toBeTruthy();
  expect(details.getByTitle("800 de 2.400 tokens de entrada vieram do cache").textContent).toBe("33%");
  const tokens = details.getByText("Tokens acumulados", { selector: "dt" }).parentElement!;
  expect(within(tokens).getByRole("img", { name: "Distribuição de tokens" })).toBeTruthy();
  expect(within(tokens).getByTitle("2.400 de entrada")).toBeTruthy();
  expect(within(tokens).getByTitle("800 do cache")).toBeTruthy();
  expect(within(tokens).getByText(/3 turnos/)).toBeTruthy();
  expect(within(tokens).getByText("claude-opus-5-5")).toBeTruthy();
  expect(details.queryByText(/Por modelo/)).toBeNull();
  const cache = within(details.getByTitle("800 do cache"));
  expect(cache.getByText("Leitura de cache")).toBeTruthy();
  expect(cache.getByText("800")).toBeTruthy();
});

test("abrir no terminal manda a tarefa ao daemon e, com o turno aberto lá, a tela avisa da fila", async () => {
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  const open = vi.spyOn(api, "openTerminal").mockResolvedValue({
    id: "t1", agent: "claude_code", cwd: task.cwd, session_id: "s1", exit_code: null, task_id: task.id,
  });
  renderTask([event(1, { type: "user_message", text: task.prompt })]);
  fireEvent.click(await screen.findByRole("button", { name: "Abrir no terminal" }));
  await waitFor(() => expect(open).toHaveBeenCalledWith(expect.objectContaining({ task_id: task.id, session_id: "s1" })));
});

test("tarefa rodando no terminal mostra o aviso e o atalho para voltar a ele", async () => {
  vi.spyOn(api, "terminals").mockResolvedValue([
    { id: "t1", agent: "claude_code", cwd: task.cwd, session_id: "s1", exit_code: null, task_id: task.id },
  ]);
  renderTask([event(1, { type: "user_message", text: task.prompt })], { ...task, status: "running", finished_at: null });
  expect(await screen.findByText(/Aberta no terminal\. As mensagens enviadas aqui esperam na fila/)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Abrir no terminal" })).toBeTruthy();
});

test("a conversa separa o que veio do terminal do que veio do app", async () => {
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  renderTask([
    event(1, { type: "user_message", text: "pedido do app" }),
    event(2, { type: "message", text: "resposta no app" }),
    event(3, { type: "terminal", open: true }),
    event(4, { type: "user_message", text: "pedido do terminal" }),
    event(5, { type: "message", text: "resposta no terminal" }),
    event(6, { type: "terminal", open: false }),
    event(7, { type: "user_message", text: "de novo no app" }),
    // Abriu e fechou sem usar: não deixa divisor.
    event(8, { type: "terminal", open: true }),
    event(9, { type: "terminal", open: false }),
    event(10, { type: "message", text: "última do app" }),
  ], { ...task, summary: null });
  const list = within(await screen.findByRole("list", { name: "Conversa com o agent" }));
  await list.findByText("última do app");
  expect(list.getAllByRole("separator").map((s) => s.getAttribute("aria-label")))
    .toEqual(["Continuado no terminal", "De volta à conversa do app"]);
  const row = (text: string) => list.getByText(text).closest("li")!;
  expect(within(row("pedido do terminal")).getByRole("separator")).toBeTruthy();
  expect(row("resposta no terminal").className).toContain("border-s-2");
  expect(row("de novo no app").className).not.toContain("border-s-2");
  expect(row("última do app").className).not.toContain("border-s-2");
});

const worktree = {
  repo: "/projetos/meu app", name: "av-1", path: "/wt/av-1", dir: "/wt/av-1", branch: "av/1", base: "abc", commit: null, state: "active" as const,
};
const diffOf = (path: string, additions: number, deletions: number) =>
  ({ path, old_path: null, change: "modified" as const, additions, deletions, binary: false, truncated: false, patch: "" });

test("sem edição registrada na conversa, Alterações usa o diff da worktree", async () => {
  vi.spyOn(api, "taskReview").mockResolvedValue({
    files: [diffOf("src/a.ts", 5, 2), diffOf("src/b.ts", 3, 1)], omitted: 0, additions: 8, deletions: 3, target_branch: "master",
  });
  renderTask([
    event(1, { type: "user_message", text: task.prompt }),
    event(2, { type: "message", text: "Editei por um script." }),
  ], { ...task, worktree });

  const section = within(await screen.findByRole("region", { name: "Alterações" }));
  expect(await section.findByText("Mudou 2 arquivos")).toBeTruthy();
  expect(section.getByText("+8")).toBeTruthy();
  expect(section.getByText("−3")).toBeTruthy();
  fireEvent.click(section.getByRole("button", { name: /^Alterações/ }));
  const list = within(await section.findByRole("list", { name: "Arquivos mudados na worktree" }));
  expect(list.getAllByRole("listitem")).toHaveLength(2);
  expect(list.getByText("src/a.ts")).toBeTruthy();
});

test("sem saber de onde a tarefa parte, Alterações explica o motivo no lugar do diff", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({ error: "do daemon", code: "start_unknown" }), { status: 409 })));
  renderTask([event(1, { type: "user_message", text: task.prompt })], { ...task, worktree });

  const section = within(await screen.findByRole("region", { name: "Alterações" }));
  fireEvent.click(section.getByRole("button", { name: /^Alterações/ }));
  expect((await section.findByRole("alert")).textContent).toContain("não deu para saber de qual ela parte agora");
});

test("se o diff da worktree falha, Alterações não afirma que nada mudou", async () => {
  vi.spyOn(api, "taskReview").mockRejectedValue(new Error("sem repositório"));
  renderTask([event(1, { type: "user_message", text: task.prompt })], { ...task, worktree });

  const section = within(await screen.findByRole("region", { name: "Alterações" }));
  expect(await section.findByTitle("Não foi possível carregar os arquivos alterados.")).toBeTruthy();
  fireEvent.click(section.getByRole("button", { name: /^Alterações/ }));
  expect(await section.findByRole("alert")).toBeTruthy();
  expect(section.queryByText("A conversa ainda não mudou nenhum arquivo.")).toBeNull();
});
