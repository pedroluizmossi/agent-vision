import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Delivery, type Project, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const root: Task = { ...taskDefaults,
  id: "raiz-0000",
  agent: "claude_code",
  prompt: "divida o trabalho",
  cwd: "/home/dev/projeto",
  role: "chefe",
  model: null,
  autonomy: "full",
  status: "running",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: null,
  exit_code: null,
  session_id: "s1",
  cost_usd: 0.1,
  summary: null,
  retry_of: null,
  turns: 1,
};
const child: Task = {
  ...root, id: "filha-0000", role: "implementador", prompt: "crie o arquivo", agent: "codex",
  status: "completed", finished_at: "2026-11-24T00:01:05Z", cost_usd: 0.2,
  parent_id: root.id, root_id: root.id, created_at: "2026-11-24T00:00:01Z",
};
const grandchild: Task = {
  ...child, id: "neta-0000", role: "testador", prompt: "rode os testes", agent: "omp",
  status: "failed", cost_usd: 0.25, parent_id: child.id, created_at: "2026-11-24T00:00:02Z",
};
const sibling: Task = {
  ...child, id: "irma-0000", role: "revisor", prompt: "revise", status: "running", finished_at: null,
  cost_usd: null, created_at: "2026-11-24T00:00:03Z",
};
const all = [root, child, grandchild, sibling];

const project: Project = { id: "p1", name: "projeto", path: root.cwd, created_at: "2026-11-24T00:00:00Z" };

let socket: FakeSocket | null = null;

class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    socket = this;
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

const agent = createAgent();

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue(all);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    const found = all.find((task) => task.id === id);
    if (found) return found;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, running: 2, completed: 1, failed: 1 });
  vi.spyOn(api, "taskTree").mockResolvedValue(all);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function renderAt(id: string) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${id}`] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

test("uma subtarefa mostra a árvore inteira, com o pai, os irmãos e os netos", async () => {
  renderAt(child.id);

  expect(await screen.findByText("Árvore de delegação (4 tarefas)")).toBeTruthy();
  const tree = await screen.findByRole("tree", { name: "Árvore de delegação" });
  await waitFor(() => expect(within(tree).getAllByRole("treeitem")).toHaveLength(4));

  // Raiz → filhas → neta, com níveis.
  const items = within(tree).getAllByRole("treeitem");
  expect(items.map((item) => item.getAttribute("aria-level"))).toEqual(["1", "2", "3", "2"]);

  // A tarefa atual fica marcada e não é link; as outras levam à tarefa.
  const current = items[1];
  expect(current.getAttribute("aria-current")).toBe("page");
  expect(current.textContent).toContain("esta tarefa");
  const links = within(tree).getAllByRole("link");
  expect(links.map((link) => link.getAttribute("href"))).toEqual([
    expect.stringContaining(`/tasks/${root.id}`),
    expect.stringContaining(`/tasks/${grandchild.id}`),
    expect.stringContaining(`/tasks/${sibling.id}`),
  ]);

  // Custo do nó e do ramo: a filha custa 0,20 e o ramo dela soma 0,45.
  const text = (item: HTMLElement) => item.textContent!.replace(/\s/g, " ");
  expect(text(current)).toContain("ramo US$ 0,45");
  expect(text(items[0])).toContain("ramo US$ 0,55");

  // O resumo conta os estados do ramo inteiro.
  expect(screen.getByText("2 rodando")).toBeTruthy();
  expect(screen.getByText("1 concluída")).toBeTruthy();
  expect(screen.getByText("1 falha")).toBeTruthy();
});

test("ramos com filhos recolhem e expandem pelo teclado", async () => {
  renderAt(child.id);
  const tree = await screen.findByRole("tree", { name: "Árvore de delegação" });
  await waitFor(() => expect(within(tree).getAllByRole("treeitem")).toHaveLength(4));

  const branch = within(tree).getAllByRole("treeitem")[1];
  expect(branch.getAttribute("aria-expanded")).toBe("true");
  branch.focus();
  fireEvent.keyDown(branch, { key: "ArrowLeft" });
  await waitFor(() => expect(branch.getAttribute("aria-expanded")).toBe("false"));
  expect(within(tree).queryByText("rode os testes")).toBeNull();
  fireEvent.keyDown(branch, { key: "ArrowRight" });
  await waitFor(() => expect(within(tree).getByText("rode os testes")).toBeTruthy());
});

test("uma tarefa sem pai nem filhos não mostra a árvore", async () => {
  const alone: Task = { ...root, id: "sozinha-0000", role: "solo" };
  vi.spyOn(api, "task").mockResolvedValue(alone);
  vi.spyOn(api, "tasks").mockResolvedValue([alone]);
  vi.spyOn(api, "taskTree").mockResolvedValue([alone]);
  renderAt(alone.id);
  await screen.findAllByText("solo");
  expect(screen.queryByRole("tree", { name: "Árvore de delegação" })).toBeNull();
});

test("o agent lê a árvore e recolhe um ramo", async () => {
  renderAt(root.id);
  const tree = await screen.findByRole("tree", { name: "Árvore de delegação" });
  await waitFor(() => expect(within(tree).getAllByRole("treeitem")).toHaveLength(4));
  const entry = agent.snapshot().find((item) => item.label === "Árvore de delegação");
  expect(entry?.expanded).toEqual([root.id, child.id]);
  expect(entry?.items?.map((item) => item.value)).toContain(grandchild.id);

  const result = await act(() =>
    agent.act({ steps: [{ ref: "Árvore de delegação", action: "collapse", args: [child.id] }] }),
  );
  expect(result.ok).toBe(true);
  await waitFor(() => expect(within(tree).queryByText("rode os testes")).toBeNull());
});

test("aguardando: respostas no fluxo, entregas recolhidas, rodapé, 3/N e Cancelar tudo com confirmação", async () => {
  const waiting = { ...root, status: "waiting" as const, summary: "Deleguei.", finished_at: "2026-11-24T00:02:00Z" };
  const done = { ...sibling, status: "completed" as const };
  const list = [waiting, { ...child, status: "running" as const }, grandchild, done];
  vi.spyOn(api, "tasks").mockResolvedValue(list);
  vi.spyOn(api, "task").mockImplementation(async (id) => list.find((x) => x.id === id)!);
  vi.spyOn(api, "taskTree").mockResolvedValue(list);
  const base = { task_id: waiting.id, ts: "2026-11-24T00:00:00Z" };
  vi.spyOn(api, "events").mockResolvedValue([
    { ...base, seq: 1, type: "user_message", text: "faça tudo" },
    { ...base, seq: 2, type: "message", text: "Primeira parte." },
    { ...base, seq: 3, type: "delivery", items: [{ delivery: "d1", child: done.id, status: "completed", summary: "tudo verde" }],
      notes: [{ note: "n1", child: done.id, text: "divide por zero", urgent: true, severity: "high" }, { note: "n2", child: done.id, text: "mudei a API", urgent: false, sibling: true }] },
    { ...base, seq: 4, type: "message", text: "Deleguei." },
  ]);
  const cancel = vi.spyOn(api, "cancel").mockResolvedValue();
  const delivery = (id: string, state: Delivery["state"]): Delivery =>
    ({ id, parent: waiting.id, child: child.id, child_turn: 1, state, reason: null, reason_code: null, sent_turn: null, cancelled_by_user: false, created_at: "", updated_at: "" });
  const deliveries = vi.spyOn(api, "deliveries").mockResolvedValue([delivery("d2", "pending"), delivery("d1", "delivered")]);
  renderAt(waiting.id);

  const conversation = await screen.findByRole("list", { name: "Conversa com o agent" });
  expect(within(conversation).getByText("Primeira parte.")).toBeTruthy();
  expect(within(conversation).getAllByText("Deleguei.")).toHaveLength(1);
  expect(within(conversation).queryByRole("heading", { name: /Resposta · turno/ })).toBeNull();
  expect(screen.queryByRole("region", { name: "Resultado" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Ver resultado" })).toBeNull();
  const row = screen.getByRole("button", { name: /O agent-vision entregou o resultado de uma subtarefa/ });
  expect(row.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(row);
  expect(await screen.findByText("tudo verde")).toBeTruthy();
  expect(screen.getByText("Achado grave")).toBeTruthy();
  expect(screen.getByText("divide por zero")).toBeTruthy();
  expect(row.textContent).toContain("Subtarefas mandaram 2 avisos enquanto trabalhavam");
  expect(screen.getByText("Aviso de outra subtarefa")).toBeTruthy();
  expect(await screen.findByText("Aguardando 1 · a próxima chega sozinha")).toBeTruthy();
  // A subtarefa muda: as entregas de quem a espera releem, e a conta passa a ser a delas.
  const reads = deliveries.mock.calls.length;
  deliveries.mockResolvedValue([delivery("d2", "ready"), delivery("d3", "pending"), delivery("d4", "held"), delivery("d1", "delivered")]);
  act(() => socket!.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data: { ...child, status: "running" } }) }));
  expect(await screen.findByText("Aguardando 3 · a próxima chega sozinha")).toBeTruthy();
  expect(deliveries.mock.calls.length).toBe(reads + 1);
  expect((await screen.findAllByText("· 1/2")).length).toBeGreaterThan(0);

  fireEvent.click(screen.getByRole("button", { name: "Cancelar tudo" }));
  const dialog = await screen.findByRole("alertdialog");
  expect(cancel).not.toHaveBeenCalled();
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar tudo" }));
  await waitFor(() => expect(cancel).toHaveBeenCalledWith(waiting.id));
});

test("entrega retida mostra o motivo e tenta de novo", async () => {
  const blocked = { ...root, status: "blocked" as const };
  vi.spyOn(api, "tasks").mockResolvedValue([blocked]);
  vi.spyOn(api, "task").mockResolvedValue(blocked);
  vi.spyOn(api, "taskTree").mockResolvedValue([blocked]);
  const held = { id: "d1", parent: blocked.id, child: child.id, child_turn: 1, state: "held" as const, reason: "a worktree sumiu", reason_code: null, sent_turn: null, cancelled_by_user: false, created_at: "", updated_at: "" };
  vi.spyOn(api, "deliveries").mockResolvedValue([held]);
  const retry = vi.spyOn(api, "retryDeliveries").mockResolvedValue([]);
  renderAt(blocked.id);
  expect(await screen.findByText("a worktree sumiu")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Tentar de novo" }));
  await waitFor(() => expect(retry).toHaveBeenCalledWith(blocked.id));
});

test("entrega retida traduz o motivo pelo código; outro código mostra o texto do daemon", async () => {
  const blocked = { ...root, status: "blocked" as const };
  vi.spyOn(api, "tasks").mockResolvedValue([blocked]);
  vi.spyOn(api, "task").mockResolvedValue(blocked);
  vi.spyOn(api, "taskTree").mockResolvedValue([blocked]);
  const held = (id: string, reason: string | null, reason_code: Delivery["reason_code"]): Delivery =>
    ({ id, parent: blocked.id, child: child.id, child_turn: 1, state: "held", reason, reason_code, sent_turn: null, cancelled_by_user: false, created_at: "", updated_at: "" });
  vi.spyOn(api, "deliveries").mockResolvedValue([
    held("d1", "texto cru do daemon", "worktree_closed"),
    held("d2", "outro texto cru", "worktree_closed"),
    held("d3", "disco cheio", "other"),
  ]);
  renderAt(blocked.id);
  expect(await screen.findByText("A worktree da tarefa que delegou não está mais aberta. · disco cheio")).toBeTruthy();
});
