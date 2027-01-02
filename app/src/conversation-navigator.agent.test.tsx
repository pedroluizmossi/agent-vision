import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { createAgent } from "@ui-sdk/react/agent";
import { api, type AgentInfo, type Task, type TaskEvent } from "@/api";
import { indexRoom, overList } from "@/components/ConversationIndex";
import { createAppRouter } from "@/router";
import { keys } from "@/lib/daemon/cache";
import { forgetSeen } from "@/lib/last-seen";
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

const VIEW = 300;
const ROW = 200;
/**
 * O jsdom não mede nada: cada mensagem ganha 200 px, ou 200 por parte, numa área de 300. As medidas saem do que está montado.
 */
function layout() {
  const box = (top: number, height: number) => new DOMRect(0, top, 800, height);
  const heightOf = (row: Element) => ROW * Math.max(1, row.querySelectorAll("[data-part]").length);
  const rows = () => [...document.querySelectorAll("li[data-message]")];
  const isView = (el: Element) => el.getAttribute("role") !== "separator" && el.contains(rows()[0] ?? null) && el === scroller();
  const scroller = () => {
    let el = rows()[0]?.closest("ol")?.parentElement ?? null;
    while (el && !el.className.includes("overscroll-y-contain")) el = el.parentElement;
    return el;
  };
  const total = () => rows().reduce((sum, row) => sum + heightOf(row), 0);
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(function (this: Element) { return isView(this) ? total() : 0; });
  vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(function (this: Element) { return isView(this) ? VIEW : 0; });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    if (isView(this)) return box(0, VIEW);
    const row = this.closest("li[data-message]");
    if (!row) return box(0, 0);
    const all = rows();
    const top = all.slice(0, all.indexOf(row)).reduce((sum, other) => sum + heightOf(other), 0) - scroller()!.scrollTop;
    if (this === row) return box(top, heightOf(row));
    const parts = [...row.querySelectorAll("[data-part]")];
    if (this.hasAttribute("data-new-messages")) {
      const next = this.nextElementSibling;
      return box(top + ROW * Math.max(0, parts.indexOf(next!)), 0);
    }
    const slot = parts.findIndex((part) => part.contains(this));
    return box(top + ROW * Math.max(0, slot), ROW);
  });
  const scroll = (to: number) => act(async () => {
    const el = scroller()!;
    el.scrollTop = to;
    fireEvent.scroll(el);
    await new Promise((resolve) => setTimeout(resolve, 40));
  });
  return { scroll, end: () => scroll(total() - VIEW), top: () => scroller()!.scrollTop };
}

const settle = (ms = 250) => act(() => new Promise<void>((resolve) => { setTimeout(resolve, ms); }));
const away = (router: ReturnType<typeof open>["router"]) => act(() => router.navigate({ to: "/" }));
const back = async (router: ReturnType<typeof open>["router"]) => {
  await act(() => router.navigate({ to: "/chat/$taskId", params: { taskId: chat.id } }));
  await index();
};
const arrive = (client: QueryClient, ...more: object[]) => act(async () => {
  client.setQueryData<TaskEvent[]>(keys.events(chat.id), (old) => [
    ...old!, ...more.map((event, i) => ({ task_id: chat.id, seq: old!.at(-1)!.seq + i + 1, ts: at(20), ...event })),
  ] as unknown as TaskEvent[]);
  // O React Query avisa a tela na volta seguinte do laço de eventos.
  await new Promise((resolve) => setTimeout(resolve, 10));
});
const reply = (text: string) => ({ type: "message", text });
const turn = { type: "cli_turn" };
const line = () => screen.queryByRole("separator", { name: "Novo desde que você saiu" });
const NOTICE = /^(Novo desde que você saiu|\d+ respostas? novas?|Resposta continuou|Esperando você|Falhou)$/;
const notice = () => screen.queryByRole("button", { name: NOTICE });

test("quem volta e está no fim vê o aviso por poucos segundos; a linha e a marca no índice ficam", async () => {
  const { router, client } = open();
  await index();
  const view = layout();
  await view.end();
  await settle();
  await away(router);
  await arrive(client, turn, reply("um"), turn, reply("dois"), turn, reply("três"));
  await back(router);
  await view.end();
  await settle();
  expect(notice()).toBeTruthy();
  // A resposta cresce e a conversa a acompanha: não é a pessoa que chegou ao fim.
  await arrive(client, reply("quatro"));
  await view.end();
  expect(notice()).toBeTruthy();
  await waitFor(() => expect(notice()).toBeNull(), { timeout: 7000 });
  await arrive(client, reply("cinco"));
  await view.end();
  await settle();
  expect(notice()).toBeNull();
  expect(line()).toBeTruthy();
  const nav = await openIndex();
  expect(nav.getByText("Novo desde que você saiu")).toBeTruthy();
}, 15_000);

test("chegar ao fim, rolar para baixo ou clicar dispensa o aviso, e ele não volta na mesma visita", async () => {
  const { router, client } = open();
  await index();
  const view = layout();
  const labels: string[] = [];
  const visit = async () => {
    await view.end();
    await settle();
    await away(router);
    await arrive(client, turn, reply("a"), turn, reply("b"), turn, reply("c"), turn, reply("d"));
    await back(router);
    await view.end();
    await settle();
    expect(notice()).toBeTruthy();
    return view.top();
  };
  let end = await visit();
  labels.push(notice()!.textContent!.trim(), notice()!.dataset.news!);
  await view.scroll(end - 150);
  expect(notice()).toBeTruthy();
  await view.scroll(end);
  expect(notice()).toBeNull();
  await view.scroll(end - 150);
  expect(notice()).toBeNull();

  end = await visit();
  await view.scroll(end - 200);
  await view.scroll(end - 100);
  expect(notice()).toBeNull();

  await visit();
  fireEvent.click(notice()!);
  await settle(100);
  expect(line()!.getBoundingClientRect().top).toBeLessThan(VIEW);
  await view.end();
  expect(notice()).toBeNull();
  expect(line()).toBeTruthy();
  expect(labels).toEqual(["4 respostas novas", "above"]);
}, 15_000);

test("a mesma resposta avisa a cada volta, com a linha entre as partes, no primeiro trecho novo", async () => {
  const { router, client } = open();
  await index();
  const view = layout();
  await arrive(client, turn, reply("começo"));
  await view.end();
  await settle();
  for (const text of ["primeira volta", "segunda volta"]) {
    await away(router);
    await arrive(client, reply(text), reply(`${text}, mais`), reply(`${text}, fim`));
    await back(router);
    await view.end();
    await settle();
    expect(notice()?.textContent?.trim()).toBe("Resposta continuou");
    expect(line()!.nextElementSibling!.textContent).toBe(text);
  }
});

test("a novidade abaixo da tela mostra a seta para baixo e continua nova até passar pela tela", async () => {
  const { router, client } = open();
  await index();
  const view = layout();
  await view.end();
  await settle();
  // Lê mais acima enquanto a resposta chega: ela não passou pela tela.
  await view.scroll(100);
  await arrive(client, turn, reply("nova"), reply("nova, fim"));
  await settle();
  for (let visit = 0; visit < 2; visit++) {
    await away(router);
    await back(router);
    await view.scroll(100);
    await settle();
    expect(notice()?.textContent?.trim()).toBe("1 resposta nova");
    expect(notice()!.dataset.news).toBe("below");
  }
  await view.scroll(200);
  expect(notice()).toBeTruthy();
  await view.end();
  expect(notice()).toBeNull();
  await settle();
  await away(router);
  await back(router);
  await settle();
  expect(line()).toBeNull();
});

test("a falha do trecho novo vem antes no aviso", async () => {
  const { router, client } = open();
  await index();
  const view = layout();
  await view.end();
  await settle();
  await view.scroll(0);
  await away(router);
  await arrive(client, turn, reply("a"), reply("b"), { type: "result", text: "", is_error: true, cost_usd: 0, duration_ms: 1 });
  await back(router);
  await view.scroll(0);
  await settle();
  expect(notice()?.textContent?.trim()).toBe("Falhou");
  fireEvent.click(notice()!);
  await settle(100);
  expect(view.top()).toBeGreaterThan(0);
  expect(notice()).toBeNull();
});

test("a pergunta em aberto vem antes no aviso, e a opção desligada tira o aviso e a linha", async () => {
  for (const newMessagesLine of [true, false]) {
    const { router, client } = open({ newMessagesLine });
    await index();
    const view = layout();
    await view.end();
    await settle();
    await away(router);
    await arrive(client, turn, reply("a"), reply("b"));
    act(() => { client.setQueryData(keys.task(chat.id), { ...chat, asking: true }); });
    await back(router);
    await view.scroll(0);
    await settle();
    if (newMessagesLine) expect(notice()?.textContent?.trim()).toBe("Esperando você");
    else expect([notice(), line()]).toEqual([null, null]);
    cleanup();
    forgetSeen();
    vi.restoreAllMocks();
  }
});

test("mandar mensagem tira o aviso e a linha, também com o agent trabalhando", async () => {
  for (const status of ["completed", "running"] as const) {
    const { router, client } = open();
    const send = vi.spyOn(api, "sendMessage").mockReturnValue(new Promise(() => {}));
    vi.spyOn(api, "task").mockResolvedValue({ ...chat, status });
    await index();
    const view = layout();
    await view.end();
    await settle();
    await view.scroll(0);
    await away(router);
    await arrive(client, turn, reply("a"), reply("b"));
    await back(router);
    await view.scroll(0);
    await settle();
    expect(notice()).toBeTruthy();
    const field = screen.getByRole("textbox", { name: "Continuar a conversa" });
    fireEvent.input(field, { target: { value: "segue" } });
    fireEvent.submit(field.closest("form")!);
    await waitFor(() => expect(send).toHaveBeenCalled());
    await waitFor(() => expect(line()).toBeNull());
    expect(notice()).toBeNull();
    cleanup();
    forgetSeen();
    vi.restoreAllMocks();
  }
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
  fireEvent.keyDown(within(panel).getByRole("separator", { name: "Redimensionar subtarefa" }), { key: "ArrowLeft" });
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

test("a lista tem fundo quando fica por cima do texto", async () => {
  // Como no navegador: só a coluna tem largura; o pai da lista de mensagens é um `display: contents`.
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(736);
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockImplementation(function (this: HTMLElement) {
    return this.hasAttribute("data-conversation-column") ? 736 : 0;
  });
  open();
  await openIndex();
  expect(document.querySelector("[data-index-veil]")).toBeTruthy();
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

test("com mais de um autor, o índice filtra por quem pediu", async () => {
  const { client } = open();
  vi.mocked(api.events).mockResolvedValue(events.map((event) => (event.type === "user_message" ? { ...event, origin: event.seq === 4 ? "automation" : "user" } : event)));
  const nav = await openIndex();
  expect(nav.getByRole("button", { name: /pedido 3/ })).toBeTruthy();
  const result = await createAgent().act({ steps: [{ ref: "Quem pediu", action: "setValue", args: ["Automações"] }] });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(nav.queryByRole("button", { name: /pedido 3/ })).toBeNull());
  expect(nav.getByRole("button", { name: /pedido 2/ })).toBeTruthy();

  // A busca conta só o que a lista mostra, e diz por quê.
  fireEvent.keyDown(document.body, { key: "f", code: "KeyF", ctrlKey: true });
  const bar = within(await screen.findByRole("search", { name: "Buscar na conversa" }));
  fireEvent.change(bar.getByRole("textbox", { name: "Buscar na conversa" }), { target: { value: "resposta" } });
  await waitFor(() => expect(bar.getByText("Mensagem 1 de 1")).toBeTruthy());
  expect(bar.getByTitle("Quem pediu: Automações")).toBeTruthy();

  // O pedido da automação saiu da conversa: o filtro fica, com a lista vazia.
  act(() => client.setQueryData(keys.events(chat.id), (old: TaskEvent[]) => [...old, { type: "rewound", to: 4, files: [], task_id: chat.id, seq: 99, ts: at(9) } as unknown as TaskEvent]));
  expect(await nav.findByText("Nada de quem você escolheu nesta conversa")).toBeTruthy();
  expect(nav.getByRole("combobox", { name: "Quem pediu" }).textContent).toContain("Automações");
});
