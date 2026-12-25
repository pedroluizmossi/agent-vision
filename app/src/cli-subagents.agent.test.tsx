import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type CliSubagent, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const now = new Date().toISOString();
const chat: Task = { ...taskDefaults,
  id: "c0ffee00-2222-3333-4444-555555555555", agent: "claude_code", prompt: "mapeie o projeto", cwd: "/p", role: null, model: null,
  autonomy: "read_only", status: "running", created_at: now, started_at: now, finished_at: null, exit_code: null, session_id: "s1",
  cost_usd: null, summary: null, retry_of: null, turns: 1, chat: true,
};
const sub = (over: Partial<CliSubagent>): CliSubagent => ({
  id: "a1", parent: null, call_id: "t1", name: null, title: "Mapear rotas", agent_type: "Explore", model: "haiku", state: "running",
  started_at: now, last_event_at: now, last: { kind: "tool", text: "Bash rg rotas", at: now }, ...over,
});
const two = [sub({}), sub({ id: "b2", call_id: "t2", title: "Contar testes", agent_type: "general-purpose", state: "completed", last: { kind: "agent", text: "São 40.", at: now } })];
const events = [
  { type: "user_message", text: chat.prompt },
  { type: "tool_call", id: "t1", name: "Agent", input: { description: "Mapear rotas", subagent_type: "Explore", prompt: "ache as rotas" } },
  { type: "tool_call", id: "t2", name: "Agent", input: { description: "Contar testes", subagent_type: "general-purpose", prompt: "conte" } },
  { type: "tool_call", id: "r1", name: "Read", input: { file_path: "rotas.rs" }, parent: "t1" },
  { type: "tool_result", id: "r1", output: "x", is_error: false, parent: "t1" },
  { type: "background_tasks", tasks: [{ task_id: "a1", kind: "local_agent", description: "Mapear rotas" }, { task_id: "b9", kind: "local_bash", description: "pnpm dev" }] },
].map((e, i) => ({ task_id: chat.id, seq: i + 1, ts: now, ...e })) as TaskEvent[];

function setup(route: string, list: CliSubagent[] = two) {
  vi.spyOn(api, "tasks").mockResolvedValue([chat]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, running: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/c", available: true, features: ["stop_background", "background_output"] },
  ]);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "taskTree").mockResolvedValue([chat]);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "activeSessions").mockResolvedValue([]);
  vi.spyOn(api, "activity").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  vi.spyOn(api, "taskSubagents").mockResolvedValue(list);
  const conversation = vi.spyOn(api, "taskSubagentConversation").mockImplementation(async (_, id) => [
    { ts: now, type: "user_message", text: `pedido de ${id}` },
    { ts: now, type: "message", text: `resposta de ${id}` },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
    send() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [route] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return { router, conversation, client };
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("na conversa, cada linha abre o subagente certo, e os passos dele saem do chat", async () => {
  const { router, conversation } = setup(`/chat/${chat.id}`);
  const transcript = await screen.findByRole("list", { name: "Conversa com o agent" });
  const row = await within(transcript).findByRole("button", { name: "Ver o que Contar testes fez" });
  expect(row.textContent).toContain("São 40.");
  expect(within(transcript).getByRole("button", { name: "Ver o que Mapear rotas fez" }).textContent).toContain("Bash rg rotas");
  expect(within(transcript).queryByRole("button", { name: /Read/ })).toBeNull();

  fireEvent.click(row);
  const panel = await screen.findByRole("complementary", { name: "Subagente: Contar testes" });
  expect(await within(panel).findByText("resposta de b2")).toBeTruthy();
  expect(conversation).toHaveBeenCalledWith(chat.id, "b2");
  expect(router.state.location.search).toMatchObject({ subagent: "b2" });

  fireEvent.click(within(panel).getByRole("button", { name: "Fechar o subagente" }));
  await waitFor(() => expect(screen.queryByRole("complementary", { name: /Subagente:/ })).toBeNull());
  await waitFor(() => expect(document.activeElement?.getAttribute("aria-label")).toBe("Ver o que Contar testes fez"));
});

test("aberto pela lista do painel, o foco volta para a linha; na tela inteira, a conversa coberta sai do Tab", async () => {
  setup(`/chat/${chat.id}`);
  const details = await screen.findByRole("complementary", { name: "Detalhes da conversa" });
  const list = await within(details).findByRole("list", { name: "Subagentes abertos pela CLI" });
  const row = await within(list).findByRole("button", { name: "Ver o que Contar testes fez" });
  row.focus();
  fireEvent.click(row);
  const panel = await screen.findByRole("complementary", { name: "Subagente: Contar testes" });
  await waitFor(() => expect(panel.contains(document.activeElement)).toBe(true));
  fireEvent.click(within(panel).getByRole("button", { name: "Ocupar a tela inteira" }));
  const covered = panel.previousElementSibling!;
  expect(covered.hasAttribute("inert")).toBe(true);
  fireEvent.click(within(panel).getByRole("button", { name: "Fechar o subagente" }));
  await waitFor(() => expect(document.activeElement?.getAttribute("aria-label")).toBe("Ver o que Contar testes fez"));
  expect(covered.hasAttribute("inert")).toBe(false);
});

test("o painel aberto continua aberto no fim do turno, com a lista antiga no cache ou uma leitura vazia", async () => {
  const { client, router } = setup(`/chat/${chat.id}`);
  // Do turno anterior, sem o subagente deste.
  client.setQueryData(["cli-subagents", chat.id], [two[1]], { updatedAt: Date.now() - 60_000 });
  fireEvent.click((await screen.findAllByRole("button", { name: "Ver o que Mapear rotas fez" }))[0]!);
  await screen.findByRole("complementary", { name: "Subagente: Mapear rotas" });
  const read = vi.spyOn(api, "taskSubagents").mockResolvedValue([sub({ state: "completed" }), two[1]!]);
  act(() => { client.setQueryData(["task", chat.id], { ...chat, status: "completed", finished_at: now }); });
  await waitFor(() => expect(read).toHaveBeenCalled());
  expect(screen.getByRole("complementary", { name: "Subagente: Mapear rotas" })).toBeTruthy();
  read.mockResolvedValue([]);
  await act(async () => { await client.refetchQueries({ queryKey: ["cli-subagents", chat.id] }); });
  expect(router.state.location.search).toMatchObject({ subagent: "a1" });
});

test("um subagente de outra tarefa na URL é descartado", async () => {
  const { router } = setup(`/chat/${chat.id}?subagent=de-outra`);
  await screen.findAllByRole("button", { name: "Ver o que Contar testes fez" });
  await waitFor(() => expect(router.state.location.search).not.toHaveProperty("subagent", "de-outra"));
});

test("a conversa aberta acompanha o que o subagente grava", async () => {
  const { client, conversation } = setup(`/chat/${chat.id}?subagent=a1`);
  const panel = await screen.findByRole("complementary", { name: "Subagente: Mapear rotas" });
  expect(await within(panel).findByText("resposta de a1")).toBeTruthy();
  conversation.mockResolvedValue([{ ts: now, type: "message", text: "achei 12 rotas" }]);
  const later = new Date(Date.now() + 5_000).toISOString();
  act(() => { client.setQueryData(["cli-subagents", chat.id], [sub({ last_event_at: later, state: "completed" }), two[1]]); });
  expect(await within(panel).findByText("achei 12 rotas")).toBeTruthy();
});

test("no painel, os subagentes ficam na seção deles e o segundo plano só com comandos", async () => {
  setup(`/chat/${chat.id}`);
  const stop = vi.spyOn(api, "stopBackground").mockResolvedValue();
  const details = await screen.findByRole("complementary", { name: "Detalhes da conversa" });
  const list = await within(details).findByRole("list", { name: "Subagentes abertos pela CLI" });
  await within(list).findByRole("button", { name: "Ver o que Contar testes fez" });
  const background = within(details).getByRole("list", { name: "Comandos em segundo plano" });
  expect(within(background).getAllByRole("listitem").map((li) => li.textContent)).toEqual([expect.stringContaining("pnpm dev")]);
  // Parar um subagente em segundo plano, que ficava na outra lista, continua possível.
  fireEvent.click(await within(list).findByRole("button", { name: "Parar Mapear rotas" }));
  await waitFor(() => expect(stop).toHaveBeenCalledWith(chat.id, "a1"));
  expect(within(list).queryByRole("button", { name: "Parar Contar testes" })).toBeNull();
});

test("no Ao vivo, o subagente entra na faixa do cartão e abre a conversa dele", async () => {
  const { router } = setup("/live");
  const strip = await screen.findByRole("list", { name: "2 subagents" });
  const item = within(strip).getByRole("listitem", { name: "Mapear rotas" });
  expect(item.textContent).toContain("Bash rg rotas");
  fireEvent.click(within(item).getByRole("link", { name: "Mapear rotas" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${chat.id}`));
  expect(router.state.location.search).toMatchObject({ subagent: "a1" });
  expect(await screen.findByRole("complementary", { name: "Subagente: Mapear rotas" })).toBeTruthy();
});
