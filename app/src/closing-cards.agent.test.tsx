import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type SystemInfo, type Task, type TaskEvent, type TaskSuggestion } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

// O que o agent deixa para o usuário no fim do trabalho: tarefas sugeridas, próximos passos e a volta do limite do plano.
const ts = new Date().toISOString();
const task: Task = {
  ...taskDefaults, id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", prompt: "rode os testes", cwd: "/home/dev/projeto",
  autonomy: "full", status: "completed", created_at: ts, started_at: ts, finished_at: ts, exit_code: 0, session_id: "s1", cost_usd: null,
  summary: "Pronto.", retry_of: null, turns: 2,
};
const suggestion: TaskSuggestion = {
  number: 1, title: "Trocar o parser antigo", reason: "Ele falha com aspas.", prompt: "Troque o parser em src/parser.rs.", state: "open", created_at: ts,
};
const log = [
  { type: "user_message", text: "rode os testes" },
  { type: "turn_notes", notes: [
    { kind: "branch_changed", from: "master", to: "feat/x" },
    { kind: "mcp_down", servers: [{ name: "obsidian" }, { name: "jira", error: "recusou" }] },
  ] },
  { type: "message", text: "Pronto." },
].map((e, i) => ({ ...e, task_id: task.id, seq: i + 1, ts }) as TaskEvent);

/** WebSocket falso que guarda a última conexão, para o teste publicar a tarefa como o daemon. */
class FakeSocket {
  static last: FakeSocket | null = null;
  onopen?: () => void;
  onmessage?: (m: { data: string }) => void;
  constructor() {
    FakeSocket.last = this;
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}
const publish = (data: Task) => act(async () => FakeSocket.last?.onmessage?.({ data: JSON.stringify({ kind: "task_updated", data }) }));

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }]);
  vi.spyOn(api, "system").mockResolvedValue({ limits: { max_depth: 2, max_active: 3, max_tree_tasks: 10, max_running: null } } as SystemInfo);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function open(shown: Task) {
  vi.spyOn(api, "tasks").mockResolvedValue([shown]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === shown.id) return shown;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskTree").mockResolvedValue([shown]);
  vi.spyOn(api, "events").mockResolvedValue(log);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${shown.id}`] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

test("a conversa mostra o que o agent foi avisado", async () => {
  open(task);
  expect(await screen.findByText("a branch da pasta mudou de master para feat/x")).toBeTruthy();
  expect(screen.getByText("servidores MCP não abriram: obsidian e jira")).toBeTruthy();
});

test("a tarefa sugerida só anda com um clique, e o cartão sai depois dele", async () => {
  const said = vi.spyOn(toast, "success");
  const resolve = vi.spyOn(api, "resolveSuggestion").mockResolvedValue({ ...task, suggestions: [{ ...suggestion, state: "saved" }] });
  open({ ...task, suggestions: [suggestion, { ...suggestion, number: 2, title: "Já dispensada", state: "dismissed" }] });
  const card = await screen.findByRole("region", { name: "Tarefa sugerida: Trocar o parser antigo" });
  expect(card.textContent).toContain("Ele falha com aspas.");
  expect(screen.queryByText("Já dispensada")).toBeNull();
  expect(within(card).getAllByRole("button").map((button) => button.getAttribute("aria-label") ?? button.textContent?.trim()))
    .toEqual(["Dispensar sugestão", "Pedido completo", "Abrir tarefa", "Fazer aqui", "Guardar no backlog"]);
  expect(resolve).not.toHaveBeenCalled();
  fireEvent.click(within(card).getByRole("button", { name: "Guardar no backlog" }));
  await waitFor(() => expect(resolve).toHaveBeenCalledWith(task.id, 1, "save"));
  await waitFor(() => expect(screen.queryByRole("region", { name: /Tarefa sugerida/ })).toBeNull());
  await waitFor(() => expect(said).toHaveBeenCalledWith("Guardada no backlog: Trocar o parser antigo"));
});

test("abrir a tarefa sugerida avisa e leva até ela", async () => {
  const said = vi.spyOn(toast, "success");
  const opened = "99999999-2222-3333-4444-555555555555";
  vi.spyOn(api, "resolveSuggestion").mockResolvedValue({ ...task, suggestions: [{ ...suggestion, state: "started", task: opened }] });
  open({ ...task, suggestions: [suggestion] });
  fireEvent.click(await screen.findByRole("button", { name: "Abrir tarefa" }));
  // O cartão já saiu da tela quando a resposta chega, e o aviso aparece mesmo assim.
  await waitFor(() => expect(said).toHaveBeenCalledWith("Tarefa aberta: Trocar o parser antigo",
    { action: expect.objectContaining({ label: "Ir para a tarefa" }) }));
});

test("o erro ao resolver aparece mesmo com o cartão trocado no meio, e a sugestão continua aberta", async () => {
  const said = vi.spyOn(toast, "error");
  let refuse = (_: Error) => {};
  vi.spyOn(api, "resolveSuggestion").mockReturnValue(new Promise((_, reject) => { refuse = reject; }));
  const shown = { ...task, suggestions: [suggestion] };
  open(shown);
  fireEvent.click(await screen.findByRole("button", { name: "Guardar no backlog" }));
  // Como o daemon faz antes de responder com o erro: resolvida e, em seguida, aberta de novo.
  await publish({ ...task, suggestions: [{ ...suggestion, state: "saved" }] });
  await waitFor(() => expect(screen.queryByRole("region", { name: /Tarefa sugerida/ })).toBeNull());
  await publish(shown);
  await act(async () => refuse(new ApiError("esta pasta não é de um projeto cadastrado", 400)));
  await waitFor(() => expect(said).toHaveBeenCalledWith("Não deu para resolver a sugestão: Trocar o parser antigo",
    { description: "esta pasta não é de um projeto cadastrado" }));
  expect(await screen.findByRole("button", { name: "Guardar no backlog" })).toBeTruthy();
});

test("com a worktree mesclada a sugestão continua à mão, menos fazer aqui", async () => {
  const worktree = { path: "/wt", dir: "/wt", repo: "/home/dev/projeto", branch: "av/1", base: "abc", state: "merged" } as Task["worktree"];
  open({ ...task, worktree, suggestions: [suggestion] });
  const card = await screen.findByRole("region", { name: /Tarefa sugerida/ });
  expect(within(card).getByRole("button", { name: "Abrir tarefa" })).toBeTruthy();
  expect(within(card).queryByRole("button", { name: "Fazer aqui" })).toBeNull();
});

test("um próximo passo vai para o campo sem ser enviado", async () => {
  const sent = vi.spyOn(api, "sendMessage");
  open({ ...task, wrap_up: { summary: "Os testes passam.", next_steps: ["Abra o PR", "Atualize a documentação"], turn: 2 } });
  const card = await screen.findByRole("region", { name: "Resumo do trabalho" });
  expect(card.textContent).toContain("Os testes passam.");
  fireEvent.click(within(card).getByRole("button", { name: "Abra o PR" }));
  const field = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" });
  await waitFor(() => expect(field.value).toBe("Abra o PR"));
  fireEvent.click(within(card).getByRole("button", { name: "Abra o PR" }));
  expect(field.value).toBe("Abra o PR");
  expect(sent).not.toHaveBeenCalled();
});

test("o fecho de um turno anterior não aparece", async () => {
  open({ ...task, wrap_up: { summary: "Os testes passam.", next_steps: [], turn: 1 } });
  await screen.findByText("a branch da pasta mudou de master para feat/x");
  expect(screen.queryByRole("region", { name: "Resumo do trabalho" })).toBeNull();
});

test("a volta do limite diz a hora e dá para cancelar", async () => {
  const at = new Date();
  at.setHours(23, 59, 0, 0);
  const stopped: Task = { ...task, status: "failed", failure: "rate_limit", limit_resume: { at: at.toISOString(), attempt: 1, max: 3 } };
  const cancel = vi.spyOn(api, "cancelLimitResume").mockResolvedValue({ ...stopped, limit_resume: undefined });
  open(stopped);
  const hint = await screen.findByRole("status", { name: "Por que a tarefa falhou" });
  expect(hint.textContent).toMatch(/continua sozinha às 23:59, na mesma/);
  fireEvent.click(within(hint).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(cancel).toHaveBeenCalledWith(task.id));
  await waitFor(() => expect(hint.textContent).toContain("Reenvie mais tarde"));
});

test("sem a volta marcada, dá para pedi-la só nesta conversa", async () => {
  const stopped: Task = { ...task, status: "failed", failure: "rate_limit", session_id: "s1" };
  const ask = vi.spyOn(api, "askLimitResume").mockRejectedValueOnce(new Error("a CLI não disse a hora"))
    .mockResolvedValue({ ...stopped, limit_resume: { at: new Date().toISOString(), attempt: 1, max: 3, asked: true } });
  open(stopped);
  const hint = await screen.findByRole("status", { name: "Por que a tarefa falhou" });
  fireEvent.click(within(hint).getByRole("button", { name: "Continuar quando renovar" }));
  expect((await within(hint).findByRole("alert")).textContent).toBe("a CLI não disse a hora");
  fireEvent.click(within(hint).getByRole("button", { name: "Continuar quando renovar" }));
  await waitFor(() => expect(hint.textContent).toContain("continua sozinha às"));
  expect(ask).toHaveBeenLastCalledWith(task.id);
  expect(within(hint).queryByRole("button", { name: "Continuar quando renovar" })).toBeNull();
});
