import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AssistantAction, type PendingApproval, type Task } from "@/api";
import { toolWindows } from "@/lib/tool-windows";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

// O botão do Assistente na faixa diz o que aconteceu na conversa dele com ela fora da vista.

const chat = { ...taskDefaults, id: "chat-1", agent: "claude_code", prompt: "oi", cwd: "/dados/assistant", status: "completed", chat: true, turns: 1,
  created_at: "2026-12-31T10:00:00Z", finished_at: "2026-12-31T10:01:00Z", summary: "Pronto.",
  meta: { "assistant.role": "conversation", "assistant.level": "ask" } } as unknown as Task;
const running: Task = { ...chat, status: "running", turns: 2, finished_at: null };
const ended = (turn: number, more: Partial<Task> = {}): Task =>
  ({ ...chat, turns: turn, finished_at: `2026-12-31T1${turn}:00:00Z`, summary: "A subtarefa terminou.", ...more });

let socket: { onmessage?: (event: { data: string }) => void } | undefined;
let focused = true;
/** O que o daemon tem agora: a releitura devolve o mesmo que o WebSocket mandou. */
let now: Task = chat;
let approvals: PendingApproval[] = [];

beforeEach(() => {
  focused = true;
  now = chat;
  approvals = [];
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  localStorage.setItem("av.help.chat", JSON.stringify(chat.id));
  vi.spyOn(document, "hasFocus").mockImplementation(() => focused);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "task").mockImplementation(async () => now);
  vi.spyOn(api, "approvals").mockImplementation(async () => approvals);
  vi.spyOn(api, "plugins").mockResolvedValue([]);
  vi.spyOn(api, "problems").mockResolvedValue({ problems: [], checked_at: "2026-12-31T00:00:00Z" });
  vi.spyOn(api, "assistant").mockResolvedValue({ level: "full", actions_per_hour: 30 });
  vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    readyState = 1;
    constructor() {
      socket = this;
      queueMicrotask(() => this.onopen?.());
    }
    send() {}
    close() {}
  });
});

afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const seen = () => JSON.parse(localStorage.getItem("av.help.seen") ?? "null") as { end: string | null } | null;

/** Abre o app e espera a conversa ser conferida. `stripes`: com as faixas de ferramentas na tela. */
async function open(path = "/schedules", stripes = true) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={queryClient}><RouterProvider router={router} /></QueryClientProvider>);
  await waitFor(() => expect(seen()).toBeTruthy());
  if (stripes) await waitFor(() => expect(button()).toBeTruthy());
  // A conexão relê tudo ao abrir: a releitura atrasada não pode desfazer o que o teste manda.
  await waitFor(() => expect(queryClient.isFetching()).toBe(0));
  return router;
}

const button = () => document.querySelector<HTMLElement>('[data-stripe-button="help"]')!;
const dot = () => button().querySelector("[data-unseen]");
// O cache do Query avisa a tela no ciclo seguinte.
const emit = (kind: string, data: unknown) => act(async () => {
  socket?.onmessage?.({ data: JSON.stringify({ kind, data }) });
  await new Promise((resolve) => setTimeout(resolve, 5));
});
const update = (task: Task) => { now = task; return emit("task_updated", task); };
const windowFocus = (on: boolean) => act(async () => { focused = on; window.dispatchEvent(new Event(on ? "focus" : "blur")); });

async function togglePanel(visible: boolean) {
  fireEvent.click(button());
  if (visible) await within(await screen.findByRole("region", { name: "Assistente" })).findByRole("button", { name: "Nova conversa" });
  else await waitFor(() => expect(screen.queryByRole("region", { name: "Assistente" })).toBeNull());
}

test("a resposta com o painel fechado marca o botão, e abrir o painel tira a marca", async () => {
  await open();
  expect(button().getAttribute("aria-label")).toBe("Perguntar ao assistente");
  expect(dot()).toBeNull();
  await update(running);
  expect(dot()).toBeNull();
  await update(ended(2));
  expect(button().getAttribute("aria-label")).toBe("Assistente: resposta nova");
  expect(dot()!.className).toContain("bg-primary");
  // O turno seguinte começar não faz a resposta que ninguém leu sumir.
  await update({ ...running, turns: 3 });
  expect(button().getAttribute("aria-label")).toBe("Assistente: resposta nova");
  await togglePanel(true);
  await waitFor(() => expect(dot()).toBeNull());
  await togglePanel(false);
  expect(dot()).toBeNull();
  expect(button().getAttribute("aria-label")).toBe("Perguntar ao assistente");
});

test("a resposta com o painel aberto só marca se a janela está sem foco, e voltar a ela limpa", async () => {
  await open();
  await togglePanel(true);
  await update(running);
  await update(ended(2));
  expect(dot()).toBeNull();
  await togglePanel(false);
  expect(dot()).toBeNull();
  await togglePanel(true);
  await windowFocus(false);
  await update({ ...running, turns: 3 });
  await update(ended(3));
  expect(button().getAttribute("aria-label")).toBe("Assistente: resposta nova");
  await windowFocus(true);
  expect(dot()).toBeNull();
});

test("a conversa aberta na tela do chat também conta como vista", async () => {
  const router = await open();
  await update(running);
  await update(ended(2));
  expect(dot()).toBeTruthy();
  await act(() => router.navigate({ to: "/chat/$taskId", params: { taskId: chat.id } }));
  await waitFor(() => expect(dot()).toBeNull());
  await update({ ...running, turns: 3 });
  await update(ended(3));
  expect(dot()).toBeNull();
});

test("o turno que falhou diz que falhou, e o cancelado não marca", async () => {
  await open();
  await update(running);
  await update(ended(2, { status: "cancelled" }));
  expect(dot()).toBeNull();
  await update({ ...running, turns: 3 });
  await update(ended(3, { status: "failed" }));
  expect(button().getAttribute("aria-label")).toBe("Assistente: o turno falhou");
});

test("a pergunta usa a cor de espera e sai quando é respondida em outro lugar", async () => {
  await open();
  await update(running);
  await update(ended(2, { asking: true, summary: "Pergunta: mesclo agora?\n- A) Sim\n- B) Não" }));
  expect(button().getAttribute("aria-label")).toBe("Assistente: pergunta para você");
  expect(dot()!.className).toContain("bg-waiting");
  await update({ ...running, turns: 3 });
  expect(dot()).toBeNull();
});

test("o agent parado no meio do turno marca a cada vez que para", async () => {
  await open();
  await update({ ...running, waiting: "permission" });
  expect(button().getAttribute("aria-label")).toBe("Assistente: parado, à espera da sua resposta");
  expect(dot()!.className).toContain("bg-waiting");
  await togglePanel(true);
  await waitFor(() => expect(dot()).toBeNull());
  await togglePanel(false);
  expect(dot()).toBeNull();
  await update(running);
  await update({ ...running, waiting: "permission" });
  expect(dot()).toBeTruthy();
});

test("o pedido que espera a aprovação usa a cor de espera, antes da resposta do mesmo turno", async () => {
  await open();
  await update(running);
  const action = { id: "a1", task_id: chat.id, tool: "worktree_merge", summary: "Mesclar", arguments: {}, state: "pending", guarded: true, created_at: "2026-12-31T12:00:00Z" } as AssistantAction;
  approvals = [{ task: running, actions: [action] }];
  await emit("assistant_actions", { task_id: chat.id });
  await waitFor(() => expect(button().getAttribute("aria-label")).toBe("Assistente: pedido à espera da sua aprovação"));
  await update(ended(2));
  expect(dot()!.className).toContain("bg-waiting");
  approvals = [];
  await emit("assistant_actions", { task_id: chat.id });
  await waitFor(() => expect(button().getAttribute("aria-label")).toBe("Assistente: resposta nova"));
});

test("recarregar o app mantém a marca e acha o que acabou com ele fechado", async () => {
  await open();
  await update(running);
  await update(ended(2));
  cleanup();
  await open();
  await waitFor(() => expect(button().getAttribute("aria-label")).toBe("Assistente: resposta nova"));
  await togglePanel(true);
  await waitFor(() => expect(dot()).toBeNull());
  await togglePanel(false);
  cleanup();
  await open();
  await act(async () => {});
  expect(dot()).toBeNull();
  cleanup();
  now = ended(3);
  await open();
  await waitFor(() => expect(button().getAttribute("aria-label")).toBe("Assistente: resposta nova"));
});

test("na primeira abertura, o que já estava na conversa não é novidade", async () => {
  now = ended(2, { asking: true, summary: "Pergunta: mesclo agora?\n- A) Sim\n- B) Não" });
  await open();
  expect(seen()!.end).toBe(now.finished_at);
  expect(dot()).toBeNull();
});

const setting = (patch: object) =>
  localStorage.setItem("av.settings", JSON.stringify({ ...JSON.parse(localStorage.getItem("av.settings")!), ...patch }));
const inHeader = () => within(document.querySelector<HTMLElement>(".app-header")!).queryByRole("button", { name: /^Assistente: / });

test("sem as faixas, o cabeçalho mostra o botão só enquanto há algo não visto, e o clique abre o painel", async () => {
  setting({ toolWindowStripes: false });
  await open("/schedules", false);
  expect(inHeader()).toBeNull();
  await update(running);
  expect(inHeader()).toBeNull();
  await update(ended(2));
  expect(inHeader()!.getAttribute("aria-label")).toBe("Assistente: resposta nova");
  expect(inHeader()!.title).toBe("Assistente: resposta nova");
  expect(inHeader()!.querySelector("[data-unseen]")!.className).toContain("bg-primary");
  await update({ ...running, turns: 3, waiting: "permission" });
  expect(inHeader()!.getAttribute("aria-label")).toBe("Assistente: parado, à espera da sua resposta");
  expect(inHeader()!.querySelector("[data-unseen]")!.className).toContain("bg-waiting");
  fireEvent.click(inHeader()!);
  const panel = await screen.findByRole("region", { name: "Assistente" });
  await waitFor(() => expect(inHeader()).toBeNull());
  // O botão sumiu com o foco nele: quem usa o teclado segue dentro do painel.
  await waitFor(() => expect(panel.contains(document.activeElement)).toBe(true));
  act(() => toolWindows.hide("help"));
});

test("com as faixas, ou com a janela Assistente desligada, o cabeçalho não tem o botão", async () => {
  await open();
  await update(running);
  await update(ended(2));
  expect(dot()).toBeTruthy();
  expect(inHeader()).toBeNull();
  cleanup();
  setting({ toolWindowStripes: false, helpBot: false });
  await open("/schedules", false);
  expect(inHeader()).toBeNull();
  expect(document.title).toBe("agent-vision");
});

test("o título da janela ganha o sinal junto das contagens, e a opção o desliga", async () => {
  vi.mocked(api.taskCounts).mockResolvedValue({ ...taskCountsDefaults, running: 2 });
  await open();
  await waitFor(() => expect(document.title).toBe("(2 ▶) agent-vision"));
  await update(running);
  await update(ended(2));
  await waitFor(() => expect(document.title).toBe("(2 ▶ · ✦) agent-vision"));
  await togglePanel(true);
  await waitFor(() => expect(document.title).toBe("(2 ▶) agent-vision"));
  await togglePanel(false);
  cleanup();
  setting({ titleCounts: false });
  now = ended(3);
  await open();
  await waitFor(() => expect(dot()).toBeTruthy());
  expect(document.title).toBe("agent-vision");
});
