import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, type Task, type TaskEvent } from "@/api";
import { keys } from "@/lib/daemon/cache";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";
import { scrolledUp } from "@/test/scroll";

const project = { id: "p1", name: "loja", path: "/projetos/loja", created_at: "2026-11-24T00:00:00Z" };
const chat: Task = {
  ...taskDefaults, id: "c0ffee00-1111-2222-3333-444444444444", agent: "claude_code", prompt: "onde fica o login?", cwd: project.path,
  role: null, model: null, autonomy: "full", status: "completed", created_at: "2026-11-24T00:00:00Z", started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:01:00Z", exit_code: 0, session_id: "s1", cost_usd: 1.5, summary: "Em src/login.ts.", retry_of: null, turns: 1, chat: true,
};
const events = [
  { type: "user_message", text: chat.prompt, task_id: chat.id, seq: 1, ts: chat.created_at },
  { type: "message", text: "Em [src/login.ts:3](src/login.ts:3).", task_id: chat.id, seq: 2, ts: chat.created_at },
] as TaskEvent[];

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function open(route: string, task: Task) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "taskFile").mockRejectedValue(new ApiError("sem arquivo", 404));
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id !== task.id) throw new ApiError("tarefa não encontrada", 404);
    return task;
  });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [route] }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return { router, client };
}

const conversation = async () => within(await screen.findByRole("region", { name: "Chat" }));

test("um link de tarefa para um chat fica no Chat, com o cabeçalho e o Mais da tarefa", async () => {
  const { router } = open(`/tasks/${chat.id}`, chat);
  const view = await conversation();
  expect(router.state.location.pathname).toBe(`/chat/${chat.id}`);
  for (const name of ["Fixar no topo da lateral", "Abrir no terminal", "Arquivos"]) {
    expect(view.getByRole("button", { name }), name).toBeTruthy();
  }
  // A resposta de um chat não vira o cartão que fecha uma tarefa.
  expect(view.queryByRole("button", { name: "Ver resultado" })).toBeNull();
  fireEvent.click(view.getByRole("button", { name: "Mais" }));
  for (const name of ["Encerrar", "Copiar ID", "Virar tarefa", "Reenviar como nova", "Continuar em tarefa nova", "Exportar", "Excluir"]) {
    expect(await screen.findByRole("menuitem", { name }), name).toBeTruthy();
  }
});

test.each([
  ["a subtarefa de um chat", { parent_id: "pai", root_id: "pai" }],
  ["o chat da Ajuda", { chat_kind: "help" as const }],
])("%s aberta pelo endereço do Chat passa para o de tarefa", async (_, over) => {
  const { router } = open(`/chat/${chat.id}`, { ...chat, ...over });
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${chat.id}`));
  expect(await screen.findByRole("textbox", { name: "Continuar a conversa" })).toBeTruthy();
});

test("o arquivo citado abre ao lado do chat, sem sair dele", async () => {
  const { router } = open(`/chat/${chat.id}`, chat);
  const view = await conversation();
  fireEvent.click(await view.findByRole("button", { name: "src/login.ts:3" }));
  expect(await view.findByRole("tab", { name: /login\.ts/ })).toBeTruthy();
  expect(router.state.location.pathname).toBe(`/chat/${chat.id}`);
  expect(view.getByRole("textbox", { name: "Continuar a conversa" })).toBeTruthy();
});

test("o chat interrompido continua de onde parou, e o encerrado só reabre", async () => {
  const { client } = open(`/chat/${chat.id}`, { ...chat, status: "failed", interrupted: true });
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(chat);
  const view = await conversation();
  fireEvent.click(view.getByRole("button", { name: "Continuar de onde parou" }));
  await waitFor(() => expect(send).toHaveBeenCalled());
  act(() => { client.setQueryData(keys.task(chat.id), { ...chat, closed_at: "2026-11-24T01:00:00Z" }); });
  expect(await view.findByText("Conversa encerrada. Reabra para continuar.")).toBeTruthy();
  expect(view.queryByRole("textbox", { name: "Continuar a conversa" })).toBeNull();
  expect(view.getByRole("button", { name: "Reabrir" })).toBeTruthy();
});

test("enviar uma mensagem leva ao fim quem tinha rolado a conversa para cima", async () => {
  open(`/chat/${chat.id}`, chat);
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(chat);
  const view = await conversation();
  const area = scrolledUp(await view.findByRole("button", { name: "src/login.ts:3" }));
  const field = view.getByRole("textbox", { name: "Continuar a conversa" });
  fireEvent.input(field, { target: { value: "e o logout?" } });
  fireEvent.submit(field.closest("form")!);
  await waitFor(() => expect(send).toHaveBeenCalled());
  await waitFor(() => expect(area.scrollTop).toBeGreaterThanOrEqual(799));
});

test("o chat que vira tarefa passa para o endereço da tarefa, na mesma tela", async () => {
  const { router, client } = open(`/chat/${chat.id}`, chat);
  await conversation();
  act(() => { client.setQueryData(keys.task(chat.id), { ...chat, chat: false }); });
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${chat.id}`));
  expect(await screen.findByRole("textbox", { name: "Continuar a conversa" })).toBeTruthy();
});
