import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type ActiveSession, type CliSubagent, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { resetDrafts } from "@/lib/drafts";
import { activeSessionDefaults, taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const id = (n: number) => `${n}aaaaaaa-2222-3333-4444-555555555555`;
const task = (n: number, prompt: string, extra: Partial<Task> = {}): Task => ({ ...taskDefaults,
  id: id(n), agent: "codex", prompt, cwd: "/p", role: null, model: null, autonomy: "full", status: "running", created_at: `2026-11-24T00:00:0${n}Z`,
  started_at: new Date().toISOString(), finished_at: null, exit_code: null, session_id: "s", cost_usd: null, summary: null, retry_of: null, turns: 1, ...extra,
});
const cart = task(1, "Arrumar o carrinho");
const help = task(2, "Revisar o frete", { parent_id: cart.id, root_id: cart.id });
const page = task(3, "Página de pagamento");
const ended = task(4, "Trocar o logo", { status: "completed", finished_at: new Date().toISOString() });

let sockets: { url: string; emit: (frame: unknown) => void }[] = [];

function setup(tasks: Task[], sessions: ActiveSession[] = []) {
  vi.spyOn(api, "tasks").mockResolvedValue(tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "activeSessions").mockResolvedValue(sessions);
  vi.spyOn(api, "activity").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  vi.spyOn(api, "events").mockImplementation(async (task) => [{ task_id: task, seq: 1, ts: "2026-11-24T00:00:00Z", type: "message", text: `Oi, daqui é a ${task[0]}` } as TaskEvent]);
  vi.spyOn(api, "taskTree").mockResolvedValue([]);
  if (!vi.isMockFunction(api.taskSubagents)) vi.spyOn(api, "taskSubagents").mockResolvedValue([]);
  vi.spyOn(api, "commsTree").mockImplementation(async (root) => ({ root, nodes: [], messages: [], truncated: false }));
  sockets = [];
  class TestSocket {
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    readyState = 1;
    send = vi.fn();
    close = vi.fn();
    constructor(readonly url: string) {
      sockets.push(this);
      queueMicrotask(() => this.onopen?.());
    }
    emit(frame: unknown) { this.onmessage?.({ data: JSON.stringify(frame) }); }
  }
  vi.stubGlobal("WebSocket", TestSocket);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/live"] }));
  return render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.setItem("av.live.layout", JSON.stringify("canvas"));
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({ width: 1200, height: 800, top: 0, left: 0, right: 1200, bottom: 800, x: 0, y: 0, toJSON: () => ({}) });
});
afterEach(() => {
  // Ao sair da tela, o que esperava para ser guardado é gravado: só depois disso dá para limpar.
  cleanup();
  localStorage.clear();
  resetDrafts();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

// O jsdom não mede os cartões, e o React Flow os deixa escondidos: por isso `hidden`.
const button = (name: string | RegExp) => screen.findByRole("button", { name, hidden: true });
const chat = (name: string) => screen.findByRole("region", { name: `Conversa: ${name}`, hidden: true });
const chats = () => screen.queryAllByRole("region", { name: /^Conversa: /, hidden: true }).map((el) => el.getAttribute("aria-label")!.slice(10));
const saved = () => JSON.parse(localStorage.getItem("av.live.chats") ?? "{}") as Record<string, { open: boolean; w?: number; h?: number }>;

test("o botão do cartão abre e fecha a conversa ali mesmo, e clicar no cartão continua abrindo ao lado", async () => {
  setup([cart, page]);
  const open = await button("Abrir o chat de Arrumar o carrinho no cartão");
  fireEvent.click(open);
  const mini = within(await chat("Arrumar o carrinho"));
  expect(await mini.findByText("Oi, daqui é a 1")).toBeTruthy();
  expect(await mini.findByRole("textbox", { hidden: true })).toBeTruthy();
  expect(screen.queryByRole("complementary", { name: /^Conversa: / })).toBeNull();
  // O mesmo botão fecha: o foco não se perde.
  expect(open.getAttribute("aria-label")).toBe("Fechar o chat de Arrumar o carrinho");
  fireEvent.click(open);
  expect(chats()).toEqual([]);

  fireEvent.click(await button(/^Página de pagamento/));
  expect(await screen.findByRole("complementary", { name: "Conversa: Página de pagamento" })).toBeTruthy();
  expect(chats()).toEqual([]);
});

test("abrir todos abre as conversas em andamento; a que terminou abre sozinha, e fechar todos fecha tudo", async () => {
  setup([cart, help, page, ended]);
  fireEvent.click(await button("Abrir todos"));
  await waitFor(() => expect(chats().sort()).toEqual(["Arrumar o carrinho", "Página de pagamento", "Revisar o frete"]));
  fireEvent.click(await button("Abrir o chat de Trocar o logo no cartão"));
  await waitFor(() => expect(chats()).toContain("Trocar o logo"));
  fireEvent.click(await button("Fechar todos"));
  expect(chats()).toEqual([]);
  expect((await button("Fechar todos") as HTMLButtonElement).disabled).toBe(true);
});

test("você, a sessão do terminal, o subagente e o resumo dos terminados não têm chat", async () => {
  const now = new Date().toISOString();
  vi.spyOn(api, "taskSubagents").mockResolvedValue([{ id: "sub1", title: "Procurar cores", name: null, agent_type: null, state: "running", last_event_at: now, last: null } as unknown as CliSubagent]);
  const old = [5, 6, 7, 8].map((n) => task(n, `Parte ${n}`, { parent_id: cart.id, root_id: cart.id, status: "completed", finished_at: now }));
  setup([cart, ...old], [{ ...activeSessionDefaults, agent: "codex", id: "s1", cwd: "/p", title: "No terminal", last_event_at: now }]);
  for (const name of [/^você/, /^No terminal/, /^Procurar cores/, /^4 concluídos/]) expect(await button(name)).toBeTruthy();
  expect(screen.getAllByRole("button", { name: /^Abrir o chat de /, hidden: true }).map((el) => el.getAttribute("aria-label"))).toEqual(["Abrir o chat de Arrumar o carrinho no cartão"]);
});

test("o tamanho e o estado voltam na próxima abertura, com o teclado, o mínimo e o duplo clique", async () => {
  const first = setup([cart, page]);
  fireEvent.click(await button("Abrir o chat de Arrumar o carrinho no cartão"));
  const grip = await button("Redimensionar o chat de Arrumar o carrinho");
  fireEvent.keyDown(grip, { key: "ArrowRight" });
  fireEvent.keyDown(grip, { key: "ArrowDown" });
  await waitFor(() => expect(saved()[cart.id]).toMatchObject({ open: true, w: 392, h: 552 }));
  for (let i = 0; i < 5; i += 1) fireEvent.keyDown(grip, { key: "ArrowLeft" });
  await waitFor(() => expect(saved()[cart.id]).toMatchObject({ w: 320, h: 552 }));
  first.unmount();

  setup([cart, page]);
  const card = (await chat("Arrumar o carrinho")).parentElement!;
  expect([card.style.width, card.style.height]).toEqual(["320px", "552px"]);
  expect(chats()).toEqual(["Arrumar o carrinho"]);
  fireEvent.doubleClick(await button("Redimensionar o chat de Arrumar o carrinho"));
  expect([card.style.width, card.style.height]).toEqual(["360px", "520px"]);
});

test("aberta também ao lado, só o painel tem o campo, e o rascunho passa de um para o outro", async () => {
  setup([cart, page]);
  fireEvent.click(await button("Abrir o chat de Arrumar o carrinho no cartão"));
  const mini = within(await chat("Arrumar o carrinho"));
  fireEvent.input(await mini.findByRole("textbox", { hidden: true }), { target: { value: "e o cupom?" } });

  fireEvent.click(await button(/^Arrumar o carrinho/));
  const side = within(await screen.findByRole("complementary", { name: "Conversa: Arrumar o carrinho" }));
  expect((await side.findByRole("textbox") as HTMLTextAreaElement).value).toBe("e o cupom?");
  expect(mini.queryByRole("textbox", { hidden: true })).toBeNull();
  expect(mini.getByText("O campo de mensagem está na conversa ao lado.")).toBeTruthy();
  expect(mini.getByText("Oi, daqui é a 1")).toBeTruthy();

  fireEvent.input(side.getByRole("textbox"), { target: { value: "e o cupom de 10%?" } });
  fireEvent.click(side.getByRole("button", { name: "Fechar" }));
  expect((await mini.findByRole("textbox", { hidden: true }) as HTMLTextAreaElement).value).toBe("e o cupom de 10%?");
});

test("todos os chats abertos recebem o texto ao mesmo tempo, sem clique", async () => {
  localStorage.setItem("av.live.chats", JSON.stringify({ [cart.id]: { open: true, at: 1 }, [help.id]: { open: true, at: 1 }, [page.id]: { open: true, at: 1 } }));
  setup([cart, help, page]);
  for (const [name, n] of [["Arrumar o carrinho", 1], ["Revisar o frete", 2], ["Página de pagamento", 3]] as const) await within(await chat(name)).findByText(`Oi, daqui é a ${n}`);
  const socket = sockets.find((ws) => /\/ws(?:\?|$)/.test(ws.url))!;
  act(() => { for (const n of [1, 2, 3]) socket.emit({ kind: "task_partial", data: { task_id: id(n), seq: 2, text: `escrevendo ${n}`, thinking: false } }); });
  for (const [name, n] of [["Arrumar o carrinho", 1], ["Revisar o frete", 2], ["Página de pagamento", 3]] as const) {
    const mini = await chat(name);
    await waitFor(() => expect(mini.textContent).toContain(`escrevendo ${n}`));
    // Sem o efeito palavra por palavra: com muitos chats abertos, ele sozinho ocupa o navegador.
    expect(mini.querySelector("[data-sd-animate]")).toBeNull();
    for (const other of [1, 2, 3].filter((one) => one !== n)) expect(mini.textContent).not.toContain(`escrevendo ${other}`);
  }
});

test("no cartão, a conversa não repete o que o cabeçalho dele já diz, e guarda o que só existe ali", async () => {
  setup([cart, help, { ...page, cost_usd: 0.14 }, { ...task(5, "Na fila"), status: "queued", waiting: "slot" }]);
  vi.mocked(api.taskTree).mockResolvedValue([cart, help]);
  fireEvent.click(await button("Abrir todos"));
  // Com subtarefa rodando, o campo não para tudo: é este botão.
  const lead = within(await chat("Arrumar o carrinho"));
  expect(await lead.findByRole("button", { name: "Cancelar tudo", hidden: true })).toBeTruthy();
  const paid = within(await chat("Página de pagamento"));
  expect(await paid.findByText("US$ 0,14")).toBeTruthy();
  expect(await within(await chat("Na fila")).findByText(/vaga/)).toBeTruthy();
  for (const mini of [lead, paid]) {
    expect(mini.queryByText("Abrir a conversa")).toBeNull();
    expect(mini.queryByText("tarefa")).toBeNull();
  }
  // Nada a dizer: nem a barra.
  const plain = await chat("Revisar o frete");
  await within(plain).findByText("Oi, daqui é a 2");
  expect(plain.querySelector("header")).toBeNull();

  // O painel ao lado continua com o cabeçalho dele.
  fireEvent.click(await button(/^Página de pagamento/));
  expect(await within(await screen.findByRole("complementary", { name: "Conversa: Página de pagamento" })).findByText("Abrir a conversa")).toBeTruthy();
});

test("o arquivo solto no meio da conversa vai para o campo daquele cartão", async () => {
  vi.stubGlobal("DragEvent", class extends MouseEvent {
    dataTransfer: unknown;
    constructor(type: string, init: MouseEventInit & { dataTransfer?: unknown }) { super(type, init); this.dataTransfer = init.dataTransfer; }
  });
  const upload = vi.spyOn(api, "uploadAttachment").mockResolvedValue({ name: "nota.txt", path: "/a/nota.txt", mime: "text/plain", size: 4 } as never);
  setup([cart, page]);
  for (const name of ["Arrumar o carrinho", "Página de pagamento"]) fireEvent.click(await button(`Abrir o chat de ${name} no cartão`));
  const mini = await chat("Página de pagamento");
  const files = [new File(["nota"], "nota.txt", { type: "text/plain" })];
  const dataTransfer = { files, types: ["Files"] };
  const spot = await within(mini).findByText("Oi, daqui é a 3");
  await within(mini).findByRole("textbox", { hidden: true });
  expect(fireEvent.dragOver(spot, { dataTransfer })).toBe(false);
  fireEvent.drop(spot, { dataTransfer });
  expect(await within(mini).findByText(/nota/)).toBeTruthy();
  expect(upload).toHaveBeenCalledTimes(1);
  expect(within(await chat("Arrumar o carrinho")).queryByText(/nota/)).toBeNull();
});

test("quem terminou numa pergunta tem cartão no Canvas, para ser respondido ali", async () => {
  const asked = { number: 1, text: "Qual cor?", options: ["Verde", "Laranja"], state: "open", created_at: new Date().toISOString() };
  setup([cart, { ...ended, questions: [asked] } as unknown as Task]);
  fireEvent.click(await button("Abrir o chat de Trocar o logo no cartão"));
  const mini = within(await chat("Trocar o logo"));
  expect(await mini.findByRole("button", { name: /Laranja/, hidden: true })).toBeTruthy();
});

const finish = (one: Task) => act(() => sockets.find((ws) => /\/ws(?:\?|$)/.test(ws.url))!
  .emit({ kind: "task_updated", data: { ...one, status: "completed", finished_at: new Date().toISOString() } }));

test("o chat aberto continua na tela quando o turno acaba, também na vista que não mostra os terminados", async () => {
  localStorage.setItem("av.live.view", JSON.stringify({ view: { finished: false } }));
  setup([cart, page]);
  fireEvent.click(await button("Abrir o chat de Arrumar o carrinho no cartão"));
  await chat("Arrumar o carrinho");
  finish(cart);
  finish(page);
  await waitFor(() => expect(screen.queryByRole("button", { name: "Abrir o chat de Página de pagamento no cartão", hidden: true })).toBeNull());
  expect(chats()).toEqual(["Arrumar o carrinho"]);
  // Fechado, o cartão sai como os outros.
  fireEvent.click(await button("Fechar o chat de Arrumar o carrinho"));
  await waitFor(() => expect(screen.queryByRole("button", { name: /^Arrumar o carrinho/, hidden: true })).toBeNull());
});

test("o cartão de quem terminou não muda de lugar no documento, o que zeraria a rolagem do chat", async () => {
  setup([cart, page]);
  fireEvent.click(await button("Abrir o chat de Arrumar o carrinho no cartão"));
  const mini = await chat("Arrumar o carrinho");
  const order = () => [...document.querySelectorAll<HTMLElement>(".react-flow__node")].map((node) => node.dataset.id!).filter((id) => id.startsWith("task:"));
  const before = order();
  expect(before).toHaveLength(2);
  const moved: Node[] = [];
  const watch = new MutationObserver((list) => { for (const { removedNodes } of list) moved.push(...removedNodes); });
  watch.observe(mini.closest(".react-flow__nodes")!, { childList: true });
  finish(cart);
  await waitFor(() => expect(document.querySelector(".react-flow__node[data-id='label:finished']")).toBeTruthy());
  watch.disconnect();
  expect([order(), moved.some((node) => node.contains(mini))]).toEqual([before, false]);
});

test("o cartão em uso fica parado na tela quando o layout o muda de lugar", async () => {
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1200);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(800);
  setup([cart, page, ended]);
  fireEvent.click(await button("Abrir o chat de Trocar o logo no cartão"));
  const mini = await chat("Trocar o logo");
  const field = await waitFor(() => {
    const found = mini.querySelector<HTMLTextAreaElement>(".av-message-box textarea");
    expect(found).toBeTruthy();
    return found!;
  });
  act(() => field.focus());
  const place = () => {
    const at = (el: HTMLElement) => (el.style.transform.match(/-?[\d.]+(?=px)/g) ?? []).map(Number) as [number, number];
    const view = document.querySelector<HTMLElement>(".react-flow__viewport")!;
    const zoom = Number(view.style.transform.match(/scale\(([\d.]+)\)/)![1]);
    const card = at(field.closest<HTMLElement>(".react-flow__node")!);
    return { card, screen: at(view).map((offset, i) => Math.round(offset + card[i]! * zoom)) };
  };
  // Ao abrir, a vista ainda anda um pouco até o cartão caber.
  await act(() => new Promise((done) => setTimeout(done, 500)));
  const before = place();
  const socket = sockets.find((ws) => /\/ws(?:\?|$)/.test(ws.url))!;
  // Uma mensagem enviada tira a conversa de "Terminou agora".
  act(() => socket.emit({ kind: "task_updated", data: { ...ended, status: "running", finished_at: null } }));
  await waitFor(() => expect(place().card).not.toEqual(before.card));
  await waitFor(() => expect(place().screen).toEqual(before.screen));
  expect(document.activeElement).toBe(field);
});
