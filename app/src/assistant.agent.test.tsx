import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AssistantAction, type Preset, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const chat: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", prompt: "cadastra a loja", cwd: "/dados/assistant",
  role: "Assistente", model: null, autonomy: "read_only", isolated: false, status: "completed", chat: true,
  created_at: "2026-12-14T00:00:00Z", started_at: "2026-12-14T00:00:00Z", finished_at: "2026-12-14T00:00:05Z",
  exit_code: 0, session_id: "s1", cost_usd: null, summary: "Pedi a sua aprovação.", retry_of: null, turns: 1,
  meta: { "assistant.role": "conversation" },
};

const action: AssistantAction = {
  id: "aaaaaaaa-0000-0000-0000-000000000001", task_id: chat.id, tool: "project_add",
  summary: "Cadastrar o projeto Loja em /home/dev/loja", arguments: { path: "/home/dev/loja", name: "Loja" },
  state: "pending", guarded: false, reason: "o nível do assistente é perguntar", created_at: "2026-12-14T00:00:04Z",
};

const preset = { id: "preset-assistente", name: "Assistente", agent: "claude_code", model: null, autonomy: "read_only" } as unknown as Preset;

class FakeSocket {
  onopen: (() => void) | null = null;
  constructor() { queueMicrotask(() => this.onopen?.()); }
  close() {}
}

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "tasks").mockResolvedValue([chat]);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "assistant").mockResolvedValue({ level: "full", actions_per_hour: 30 });
});

afterEach(() => vi.unstubAllGlobals());

function renderApp(route: string) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [route] }));
  render(<QueryClientProvider client={queryClient}><RouterProvider router={router} /></QueryClientProvider>);
}

test("sem projeto, o novo chat abre com o assistente e avisa o que o nível total libera", async () => {
  const open = vi.spyOn(api, "openAssistant").mockResolvedValue({ preset, cwd: "/dados/assistant", settings: { level: "full", actions_per_hour: 30 } });
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  renderApp("/chat");
  const form = within(await screen.findByRole("form", { name: "Novo chat" }));
  // Sem nenhum projeto cadastrado, a pasta já é o assistente, e não há autonomia a escolher.
  expect(await form.findByText(/delega tarefas sem perguntar/)).toBeTruthy();
  expect(form.getByRole("combobox", { name: "Onde o chat roda" }).textContent).toContain("Assistente (sem projeto)");

  fireEvent.input(form.getByRole("textbox", { name: "Mensagem" }), { target: { value: "cadastra a loja" } });
  fireEvent.click(form.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(open).toHaveBeenCalledWith({ agent: "claude_code", model: null });
  // A conversa nasce como um chat na pasta do assistente, com o preset e a marca que só o token mestre grava.
  expect(submit.mock.calls[0][0]).toMatchObject({
    agent: "claude_code", prompt: "cadastra a loja", cwd: "/dados/assistant", autonomy: "read_only", chat: true,
    preset_id: "preset-assistente", meta: { "assistant.role": "conversation" },
  });
});

test("o pedido pendente aparece na conversa e aprovar manda a resposta ao daemon", async () => {
  const done: AssistantAction = { ...action, state: "done", decided_by: "user", decided_at: "2026-12-14T00:01:00Z", result: "{}" };
  const earlier: AssistantAction = { ...action, id: "aaaaaaaa-0000-0000-0000-000000000002", state: "done", decided_by: "level",
    summary: "Delegar em App (Codex, edit): Corrija o login", reason: undefined };
  const list = vi.spyOn(api, "assistantActions").mockResolvedValueOnce([earlier, action]).mockResolvedValue([earlier, done]);
  const decide = vi.spyOn(api, "decideAssistantAction").mockResolvedValue(done);
  renderApp(`/chat/${chat.id}`);

  const requests = within(await screen.findByRole("region", { name: "Mudanças do assistente" }));
  const pending = within(await requests.findByRole("list", { name: "Pedidos esperando você" }));
  expect(pending.getByText("Cadastrar o projeto Loja em /home/dev/loja")).toBeTruthy();
  expect(pending.getByText("Por que pergunta: o nível do assistente é perguntar")).toBeTruthy();
  expect(requests.getByText("1 pedido esperando você")).toBeTruthy();
  // O nível desta conversa segue o padrão do daemon até o usuário escolher outro.
  expect(requests.getByRole("combobox", { name: "Nível do assistente nesta conversa" }).textContent).toContain("Padrão (Total)");

  fireEvent.click(pending.getByRole("button", { name: "Aprovar: Cadastrar o projeto Loja em /home/dev/loja" }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(chat.id, action.id, true));
  // Respondido, sai dos pendentes e fica no histórico, ao lado do que executou sem perguntar.
  await waitFor(() => expect(requests.queryByRole("list", { name: "Pedidos esperando você" })).toBeNull());
  fireEvent.click(requests.getByRole("button", { name: /Histórico \(2 mudanças\)/ }));
  const history = within(await requests.findByRole("list", { name: "Mudanças já respondidas" }));
  expect(history.getByText("aprovado")).toBeTruthy();
  expect(history.getByText("feito")).toBeTruthy();
  expect(list).toHaveBeenCalledWith(chat.id);
});

test("uma conversa comum não mostra os pedidos do assistente", async () => {
  vi.spyOn(api, "task").mockResolvedValue({ ...chat, meta: {} });
  vi.spyOn(api, "tasks").mockResolvedValue([{ ...chat, meta: {} }]);
  const list = vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  renderApp(`/chat/${chat.id}`);
  await screen.findByRole("textbox", { name: "Continuar a conversa" });
  expect(screen.queryByRole("region", { name: "Mudanças do assistente" })).toBeNull();
  expect(list).not.toHaveBeenCalled();
});

test("o que não tem volta aparece marcado como pedido que sempre precisa do clique", async () => {
  const remove: AssistantAction = { ...action, id: "aaaaaaaa-0000-0000-0000-000000000003", tool: "project_remove", guarded: true,
    summary: "Remover do cadastro o projeto Loja (/home/dev/loja)", reason: "leva junto os serviços e as configurações do projeto" };
  vi.spyOn(api, "assistantActions").mockResolvedValue([remove]);
  const decide = vi.spyOn(api, "decideAssistantAction").mockResolvedValue({ ...remove, state: "denied", decided_by: "user" });
  renderApp(`/chat/${chat.id}`);
  const pending = within(await screen.findByRole("list", { name: "Pedidos esperando você" }));
  expect(pending.getByText("Sempre pede o seu clique, em qualquer nível")).toBeTruthy();
  expect(pending.getByText("Por que pergunta: leva junto os serviços e as configurações do projeto")).toBeTruthy();
  fireEvent.click(pending.getByRole("button", { name: "Recusar: Remover do cadastro o projeto Loja (/home/dev/loja)" }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(chat.id, remove.id, false));
});

test("@assistente numa conversa comum chama o assistente, e os pedidos dele aparecem ali", async () => {
  const plain: Task = { ...chat, meta: {}, cwd: "/home/dev/loja" };
  vi.spyOn(api, "task").mockResolvedValue(plain);
  vi.spyOn(api, "tasks").mockResolvedValue([plain]);
  const helper: Task = { ...chat, id: "99999999-2222-3333-4444-555555555555", parent_id: plain.id, meta: { "assistant.role": "scoped" } };
  const ask = vi.spyOn(api, "askAssistant").mockResolvedValue(helper);
  const send = vi.spyOn(api, "sendMessage");
  renderApp(`/chat/${plain.id}`);
  const field = await screen.findByRole("textbox", { name: "Continuar a conversa" });
  fireEvent.input(field, { target: { value: "@assistente delegue a correção do login" } });
  expect(await screen.findByText(/age só no projeto desta conversa/)).toBeTruthy();
  fireEvent.submit(field.closest("form")!);
  await waitFor(() => expect(ask).toHaveBeenCalledWith(plain.id, "delegue a correção do login"));
  expect(send).not.toHaveBeenCalled();
});

test("a conversa que chamou o assistente mostra os pedidos dele e responde na conversa do pedido", async () => {
  const asked: Task = { ...chat, meta: { "assistant.asked": "1" }, cwd: "/home/dev/loja" };
  vi.spyOn(api, "task").mockResolvedValue(asked);
  vi.spyOn(api, "tasks").mockResolvedValue([asked]);
  const helperId = "99999999-2222-3333-4444-555555555555";
  const outside: AssistantAction = { ...action, task_id: helperId, tool: "task_delegate",
    summary: "Delegar em Site (Codex, edit): Mude o site", reason: "fica fora do projeto da conversa que chamou o assistente" };
  vi.spyOn(api, "assistantActions").mockResolvedValue([outside]);
  const decide = vi.spyOn(api, "decideAssistantAction").mockResolvedValue({ ...outside, state: "done", decided_by: "user" });
  renderApp(`/chat/${asked.id}`);
  const requests = within(await screen.findByRole("region", { name: "Mudanças do assistente" }));
  expect(await requests.findByText("Por que pergunta: fica fora do projeto da conversa que chamou o assistente")).toBeTruthy();
  // O nível é da conversa do assistente: aqui não há o seletor.
  expect(requests.queryByRole("combobox", { name: "Nível do assistente nesta conversa" })).toBeNull();
  fireEvent.click(requests.getByRole("button", { name: "Aprovar: Delegar em Site (Codex, edit): Mude o site" }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(helperId, outside.id, true));
});
