import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type Task, type TaskEvent } from "@/api";
import { indexRoom, overList } from "@/components/ConversationIndex";
import { createAppRouter } from "@/router";
import { keys } from "@/lib/daemon/cache";
import { loadUserSettings } from "@/lib/user-settings";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const project = { id: "p1", name: "loja", path: "/projetos/loja", created_at: "2026-11-24T00:00:00Z" };
const at = (minute: number) => `2026-11-24T00:${String(minute).padStart(2, "0")}:00Z`;
const chat: Task = {
  ...taskDefaults, id: "c0ffee00-1111-2222-3333-555555555555", agent: "claude_code", prompt: "abre o PR", cwd: project.path,
  autonomy: "full", status: "completed", created_at: at(0), started_at: at(0), finished_at: at(9), exit_code: 0,
  session_id: "s1", cost_usd: 1, summary: "O CI passou.", retry_of: null, turns: 8, chat: true,
};
const child: Task = {
  ...chat, id: "c0ffee00-1111-2222-3333-666666666666", prompt: "Conduza o code review", parent_id: chat.id, root_id: chat.id,
  chat: false, status: "running", created_at: at(3),
};
// Oito pedidos: a conversa abre só com as últimas mensagens montadas.
const events = Array.from({ length: 8 }, (_, i) => [
  { type: "user_message", text: i === 0 ? "abre o PR" : `pedido ${i + 1}`, task_id: chat.id, seq: i * 3 + 1, ts: at(i) },
  { type: "message", text: i === 0 ? "Abri o PR da correção." : `resposta ${i + 1}`, task_id: chat.id, seq: i * 3 + 2, ts: at(i) },
  { type: "result", text: "", is_error: false, cost_usd: 0.1, duration_ms: 10, task_id: chat.id, seq: i * 3 + 3, ts: at(i) },
]).flat() as unknown as TaskEvent[];

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function open(settings: object = {}, agents: AgentInfo[] = []) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", ...settings }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  vi.spyOn(api, "events").mockImplementation(async (id) => (id === chat.id ? events : []));
  vi.spyOn(api, "taskTree").mockResolvedValue([chat, child]);
  vi.spyOn(api, "task").mockImplementation(async (id) => (id === child.id ? child : chat));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/chat/${chat.id}`] }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return { router, client };
}

const index = () => screen.findByRole("navigation", { name: "Nesta conversa" });
const openIndex = async () => {
  const nav = within(await index());
  fireEvent.click(nav.getByRole("button", { name: "Nesta conversa" }));
  return nav;
};

test("o índice leva a um pedido que a conversa ainda não tinha montado", async () => {
  open();
  const nav = await openIndex();
  expect(document.querySelector('[data-message="u-1"]')).toBeNull();
  fireEvent.click(nav.getByRole("button", { name: /abre o PR/ }));
  expect(document.querySelector('[data-message="u-1"]')).toBeTruthy();
});

test("a subtarefa abre ao lado e fecha sem sair da conversa", async () => {
  const { router } = open();
  const nav = await openIndex();
  fireEvent.click(await nav.findByRole("button", { name: /Conduza o code review/ }));
  const panel = await screen.findByRole("complementary", { name: "Subtarefa: Conduza o code review" });
  expect(router.state.location.pathname).toBe(`/chat/${chat.id}`);
  fireEvent.click(within(panel).getByRole("button", { name: "Fechar subtarefa" }));
  expect(screen.queryByRole("complementary", { name: /Subtarefa/ })).toBeNull();
});

test("a busca acha uma mensagem não montada, sem acento, e Esc fecha", async () => {
  open();
  await index();
  fireEvent.keyDown(document.body, { key: "f", code: "KeyF", ctrlKey: true });
  const bar = within(await screen.findByRole("search", { name: "Buscar na conversa" }));
  const input = bar.getByRole("textbox", { name: "Buscar na conversa" });
  fireEvent.change(input, { target: { value: "correcao" } });
  await waitFor(() => expect(bar.getByText("Mensagem 1 de 1")).toBeTruthy());
  expect(document.querySelector('[data-message="a-2"]')).toBeTruthy();
  fireEvent.change(input, { target: { value: "zzz" } });
  await waitFor(() => expect(bar.getByText("Nada encontrado")).toBeTruthy());
  fireEvent.keyDown(input, { key: "Escape" });
  expect(screen.queryByRole("search", { name: "Buscar na conversa" })).toBeNull();
});

test("desligado nas configurações, o índice some e a busca continua", async () => {
  open({ conversationIndex: "off" });
  fireEvent.click(await screen.findByRole("button", { name: "Buscar na conversa" }));
  expect(await screen.findByRole("search", { name: "Buscar na conversa" })).toBeTruthy();
  expect(screen.queryByRole("navigation", { name: "Nesta conversa" })).toBeNull();
});

test("o que chegou com a conversa fechada ganha a linha de novidade", async () => {
  const { router, client } = open();
  await index();
  expect(screen.queryByRole("separator", { name: "Novo desde que você saiu" })).toBeNull();
  await act(() => router.navigate({ to: "/" }));
  act(() => {
    client.setQueryData(keys.events(chat.id), [...events,
      { type: "cli_turn", task_id: chat.id, seq: 90, ts: at(20) },
      { type: "message", text: "O CI passou.", task_id: chat.id, seq: 91, ts: at(20) }] as unknown as TaskEvent[]);
  });
  await act(() => router.navigate({ to: "/chat/$taskId", params: { taskId: chat.id } }));
  expect(await screen.findByRole("separator", { name: "Novo desde que você saiu" })).toBeTruthy();
});

test("o trecho selecionado vai para o campo como citação", async () => {
  open();
  const answer = await screen.findByText("resposta 8");

  window.getSelection()!.selectAllChildren(answer);
  fireEvent(document, new Event("selectionchange"));
  fireEvent.click(await screen.findByRole("button", { name: "Citar" }));
  const field = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" });
  await waitFor(() => expect(field.value).toBe("> resposta 8\n\n"));
});

const select = async (text: string) => {
  const node = await screen.findByText(text);
  window.getSelection()!.selectAllChildren(node);
  fireEvent(document, new Event("selectionchange"));
  return node;
};

test("o botão direito no trecho selecionado abre as ações dele, e fora dele o menu da mensagem", async () => {
  const write = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: write } });
  open();
  const answer = await select("resposta 8");
  // O menu nativo não abre: o evento é cancelado.
  expect(fireEvent.contextMenu(answer)).toBe(false);
  const names = (await screen.findAllByRole("menuitem")).map((item) => item.textContent);
  expect(names).toEqual(["Copiar", "Citar na resposta", "Continuar em novo chat", "Delegar a outro agent"]);
  expect(screen.queryByRole("toolbar", { name: "Ações do texto selecionado" })).toBeNull();
  fireEvent.click(screen.getByRole("menuitem", { name: "Copiar" }));
  await waitFor(() => expect(write).toHaveBeenCalledWith("resposta 8"));
  await waitFor(() => expect(screen.queryByRole("menuitem")).toBeNull());

  fireEvent.contextMenu(screen.getByText("resposta 7"));
  expect(await screen.findByRole("menuitem", { name: "Copiar resposta" })).toBeTruthy();
});

test("o trecho começa um chat novo, com o texto no campo e sem enviar", async () => {
  const submit = vi.spyOn(api, "submit");
  open();
  fireEvent.contextMenu(await select("resposta 8"));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Continuar em novo chat" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Continuar em novo chat" }));
  expect(dialog.getByDisplayValue("resposta 8")).toBeTruthy();
  expect(submit).not.toHaveBeenCalled();
});

test("a barra leva o trecho para a pergunta paralela, só na CLI que a atende", async () => {
  open();
  await select("resposta 8");
  const bar = within(await screen.findByRole("toolbar", { name: "Ações do texto selecionado" }));
  expect(bar.queryByRole("button", { name: "Perguntar em paralelo" })).toBeNull();
  cleanup();
  open({}, [{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/usr/bin/claude", available: true, features: ["side_question"] }]);
  await select("resposta 8");
  fireEvent.click(await screen.findByRole("button", { name: "Perguntar em paralelo" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Perguntar em paralelo" }));
  const field = dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Pergunta" });
  expect(field.value).toBe("> resposta 8\n\n");
  // A pergunta é escrita depois da citação.
  expect(field.selectionStart).toBe(field.value.length);
});

test("com as opções desligadas, não há botão Citar nem linha de novidade, e a subtarefa abre na tela dela", async () => {
  const { router, client } = open({ quoteSelection: false, newMessagesLine: false, subtaskOpen: "full" });
  window.getSelection()!.selectAllChildren(await screen.findByText("resposta 8"));
  fireEvent(document, new Event("selectionchange"));
  expect(screen.queryByRole("button", { name: "Citar" })).toBeNull();
  await act(() => router.navigate({ to: "/" }));
  act(() => {
    client.setQueryData(keys.events(chat.id), [...events, { type: "cli_turn", task_id: chat.id, seq: 90, ts: at(20) }] as unknown as TaskEvent[]);
  });
  await act(() => router.navigate({ to: "/chat/$taskId", params: { taskId: chat.id } }));
  const nav = await openIndex();
  expect(screen.queryByRole("separator", { name: "Novo desde que você saiu" })).toBeNull();
  fireEvent.click(await nav.findByRole("button", { name: /Conduza o code review/ }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${child.id}`));
});

test("a borda do painel da subtarefa ajusta só a largura dele", async () => {
  open();
  const nav = await openIndex();
  fireEvent.click(await nav.findByRole("button", { name: /Conduza o code review/ }));
  const panel = await screen.findByRole("complementary", { name: /^Subtarefa/ });
  expect(panel.style.width).toBe("576px");
  fireEvent.keyDown(within(panel).getByRole("button", { name: "Redimensionar subtarefa" }), { key: "ArrowLeft" });
  await waitFor(() => expect(panel.style.width).toBe("584px"));
  expect(loadUserSettings()).toMatchObject({ subtaskWidth: 584, detailWidth: 352 });
});

test("sem escolha salva, o índice fica só nos traços; quem escolheu Automático continua nele", () => {
  expect(loadUserSettings().conversationIndex).toBe("compact");
  localStorage.setItem("av.settings", JSON.stringify({ conversationIndex: "auto" }));
  expect(loadUserSettings().conversationIndex).toBe("auto");
});

test("a lista só aparece onde cabe ao lado da coluna", () => {
  expect(indexRoom(2104, 896)).toMatchObject({ kind: "list", width: 304 });
  expect(indexRoom(1480, 896)).toMatchObject({ kind: "list" });
  expect(indexRoom(1200, 896)).toEqual({ kind: "ticks" });
  expect(indexRoom(400, 400)).toEqual({ kind: "none" });
});

test("aberta por cima, a lista só esconde o fundo quando cobre o texto", () => {
  expect(overList(1700, 896)).toEqual({ width: 340, covers: false });
  expect(overList(1440, 896)).toEqual({ width: 292, covers: false });
  expect(overList(1200, 896)).toEqual({ width: 340, covers: true });
});

test("o mouse abre a lista depois de um instante e Esc a fecha", async () => {
  open();
  const nav = await index();
  fireEvent.pointerEnter(nav, { pointerType: "mouse" });
  expect(within(nav).queryByRole("button", { name: /abre o PR/ })).toBeNull();
  const row = await within(nav).findByRole("button", { name: /abre o PR/ });
  expect(row.getAttribute("title")).toBeNull();
  fireEvent.keyDown(row, { key: "Escape" });
  await waitFor(() => expect(within(nav).queryByRole("button", { name: /abre o PR/ })).toBeNull());
});
