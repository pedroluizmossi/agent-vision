import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type ContextGroup, type ContextTurn, type Task, type TaskEvent } from "@/api";
import { ConversationContextChart } from "@/components/ConversationContextChart";
import i18n from "@/lib/i18n";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

// O contexto da conversa no painel Detalhes e no anel de uso: o que é buscado, quando, e o que cada caso mostra.

let conversations = 0;
/** Uma conversa por teste: qual está com a seção aberta fica na memória do app. */
const conversation = (over: Partial<Task> = {}): Task => ({
  ...taskDefaults, id: `cccccccc-0000-0000-0000-${String(++conversations).padStart(12, "0")}`, agent: "claude_code", prompt: "troque o frete", cwd: "/projetos/loja",
  autonomy: "full", status: "completed", created_at: "2027-01-01T00:00:00Z", started_at: "2027-01-01T00:00:00Z", finished_at: "2027-01-01T00:10:00Z",
  exit_code: 0, session_id: "s1", cost_usd: 1, summary: "Pronto.", retry_of: null, turns: 4,
  tokens: { input: 1_000, output: 100, cached: 900 }, context: { used: 300_000, window: 1_000_000, limit: { tokens: 600_000, inherited: true } }, ...over,
});
const turn = (n: number, over: Partial<ContextTurn> = {}): ContextTurn => ({
  task_id: "", turn: n, session_id: "s1", project: { id: null, label: "loja", path: "/projetos/loja", reconstructed: false }, agent: "claude_code", model: "opus",
  preset_id: null, at: "2027-01-01T00:10:00Z", start: n * 10_000, peak: n * 10_000, end: n * 10_000, window: 1_000_000, limit: 600_000, measures: 1, compactions: [],
  rewritten: false, reconstructed: false, groups: null, growth: n > 1 ? 10_000 : null, break_reason: n > 1 ? null : "first", ...over,
});
const GROUPS: ContextGroup[] = [
  { kind: "messages", name: "Messages", tokens: 250_000 },
  { kind: "tools", name: "System tools", tokens: 20_000 },
  { kind: "skills", name: "Skills", tokens: 12_000, items: ["a", "b", "c", "d", "e", "f"].map((name, i) => ({ name: `skill-${name}`, tokens: 3_000 - i * 400 })) },
  { kind: "system_prompt", name: "System prompt", tokens: 9_000 },
  { kind: "mcp", name: "MCP tools", tokens: 5_000, items: [{ name: "buscar", tokens: 5_000 }] },
];
const TURNS = [turn(1), turn(2), turn(3), turn(4, { groups: GROUPS })];

const plain = (text: string | null | undefined) => (text ?? "").replace(/\s/g, " ");
let bus: (kind: string, data: unknown) => void;
const calls = () => vi.mocked(api.contextHistory).mock.calls.map(([query]) => query);
const answer = (turns: ContextTurn[]) => vi.spyOn(api, "contextHistory").mockImplementation(async ({ task }) =>
  ({ tasks: [], more_tasks: false, turns: turns.map((turn) => ({ ...turn, task_id: task! })) }));

beforeEach(async () => {
  await i18n.changeLanguage("pt-BR");
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const sockets: { url: string; onopen?: () => void; onmessage?: (message: { data: string }) => void }[] = [];
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    readyState = 1;
    constructor(public url: string) {
      sockets.push(this);
      queueMicrotask(() => this.onopen?.());
    }
    send() {}
    close() {}
  });
  bus = (kind, data) => act(() => sockets.forEach((socket) => socket.onmessage?.({ data: JSON.stringify({ kind, data }) })));
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "loja", path: "/projetos/loja", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue((["claude_code", "codex"] as const).map((kind) => ({
    kind, label: kind, binary: kind, path: `/bin/${kind}`, available: true, features: kind === "codex" ? [] : ["context_breakdown"],
  }) as unknown as AgentInfo));
  answer(TURNS);
});
afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function open(task: Task, commands: string[] = ["compact"]) {
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: "troque o frete" }, { type: "session_started", session_id: "s1", model: "opus", commands }, { type: "message", text: "Pronto." },
  ].map((event, i) => ({ ...event, task_id: task.id, seq: i + 1, ts: "2027-01-01T00:00:01Z" }) as TaskEvent));
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }));
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } })}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}
const usage = async () => within(await screen.findByRole("region", { name: "Contexto e custo" }));
const what = (panel: Awaited<ReturnType<typeof usage>>) => panel.getByRole("button", { name: "Composição do contexto" });
/** Abre a seção no painel. */
async function expand(task = conversation(), commands?: string[]) {
  await open(task, commands);
  const panel = await usage();
  fireEvent.click(what(panel));
  return panel;
}
const ring = async () => {
  fireEvent.click(await screen.findByRole("button", { name: /^Contexto: / }));
  return within(await screen.findByRole("dialog", { name: "Uso da conversa" }));
};

test("fechada, a seção não busca nem monta nada, mesmo com a conversa andando", async () => {
  const task = conversation({ status: "running", finished_at: null });
  await open(task);
  const panel = await usage();
  expect(panel.getByRole("meter").querySelector("[data-part]")).toBeNull();
  expect(what(panel).getAttribute("aria-expanded")).toBe("false");
  for (let seq = 4; seq < 30; seq += 1) bus("task_event", { task_id: task.id, seq, ts: "2027-01-01T00:00:02Z", type: "message", text: `passo ${seq}` });
  bus("task_updated", { ...task, status: "completed", finished_at: "2027-01-01T00:20:00Z" });
  await act(() => new Promise((resolve) => setTimeout(resolve, 1_000)));
  expect(calls()).toEqual([]);
  expect(panel.queryByText("Contexto por turno")).toBeNull();
  expect(panel.queryByRole("button", { name: "Compactar" })).toBeNull();
});

test("aberta, busca uma vez a conversa inteira com a composição do último turno, e não a cada evento", async () => {
  const task = conversation({ status: "running", finished_at: null });
  const panel = await expand(task);
  await panel.findByText(/^Estimativa do Claude Code no fim do turno 4/);
  // Sem `from`: nenhum turno fica de fora pelo período.
  expect(calls()).toEqual([{ task: task.id, parts: "last" }]);
  for (let seq = 4; seq < 30; seq += 1) bus("task_event", { task_id: task.id, seq, ts: "2027-01-01T00:00:02Z", type: "message", text: `passo ${seq}` });
  bus("task_updated", { ...task, context: { ...task.context!, used: 310_000 } });
  await act(() => new Promise((resolve) => setTimeout(resolve, 1_000)));
  expect(calls()).toHaveLength(1);
  answer([...TURNS, turn(5, { groups: GROUPS })]);
  vi.mocked(api.contextHistory).mockClear();
  bus("task_updated", { ...task, turns: 5, status: "completed", finished_at: "2027-01-01T00:20:00Z" });
  await panel.findByText(/no fim do turno 5/, undefined, { timeout: 3_000 });
  expect(calls()).toHaveLength(1);
});

test("aberta, mostra os tipos, os itens de quem tem, as ações e a barra dividida", async () => {
  const panel = await expand();
  const list = within(await panel.findByRole("list", { name: "Composição do contexto" }));
  expect(list.getAllByText(/%$/).map((value) => plain(value.textContent))).toEqual(["250 mil · 84%", "20 mil · 6,8%", "12 mil · 4,1%", "9 mil · 3%", "5 mil · 1,7%"]);
  // 46 mil dos 300 mil não são mensagens.
  const parts = panel.getByRole("meter").querySelectorAll<HTMLElement>("[data-part]");
  expect([...parts].map((part) => part.dataset.part)).toEqual(["messages", "rest"]);
  expect(Number.parseFloat(parts[0]!.style.width)).toBeCloseTo((254 / 300) * 100, 1);
  expect(list.queryByRole("button", { name: /^Mensagens/ })).toBeNull();
  fireEvent.click(list.getByRole("button", { name: /^Skills/ }));
  expect(list.getByText("skill-a")).toBeTruthy();
  expect(list.queryByText("skill-e")).toBeNull();
  expect(list.getByText("e mais 2 itens menores")).toBeTruthy();
  expect(panel.getByText("Compactar resume as mensagens. O resto continua igual e volta em todo chat novo.")).toBeTruthy();
  expect(panel.getByRole("slider", { name: "Contexto por turno" })).toBeTruthy();
  fireEvent.click(what(panel));
  expect(panel.getByRole("meter").querySelector("[data-part]")).toBeNull();
});

test("o erro oferece tentar de novo, e a barra do total continua certa", async () => {
  vi.mocked(api.contextHistory).mockRejectedValue(new Error("fora do ar"));
  const panel = await expand();
  expect((await panel.findByRole("alert")).textContent).toBe("Não foi possível carregar a composição do contexto.");
  expect(panel.getByRole("meter").getAttribute("aria-valuenow")).toBe("50");
  answer(TURNS);
  fireEvent.click(panel.getByRole("button", { name: "Tentar de novo" }));
  expect(await panel.findByText(/^Estimativa do Claude Code/)).toBeTruthy();
});

test("o gasto fica à parte e diz que não é o tamanho da conversa", async () => {
  await open(conversation());
  const panel = await usage();
  expect(panel.getByRole("region", { name: "Total da conversa" }).textContent).toContain("Soma de todos os turnos. Não é o tamanho atual do contexto.");
  expect(panel.getByText("Tokens acumulados", { selector: "dt" })).toBeTruthy();
});

test("sem contexto nem gasto, a seção não quebra nem oferece o que não tem", async () => {
  await open(conversation({ context: undefined, tokens: undefined, cost_usd: null, turns: 0 }));
  const panel = await usage();
  expect(panel.getByText("A CLI ainda não informou o contexto.")).toBeTruthy();
  expect(panel.queryByRole("button", { name: "Composição do contexto" })).toBeNull();
  expect(panel.queryByText("Total da conversa")).toBeNull();
});

test.each([
  ["o turno antigo", [turn(1, { reconstructed: true })], {}, /^Este turno é de antes de o app guardar/],
  ["a CLI que não respondeu", [turn(1)], {}, /^O Claude Code não informou a composição do contexto neste turno/],
  ["nenhum turno acabado", [], {}, /^Aparece no fim do primeiro turno/],
  ["o Codex", [turn(1, { agent: "codex" })], { agent: "codex" as const }, /^O Codex informa só o tamanho do contexto/],
])("sem a composição, a frase diz o motivo: %s", async (_, turns, over, message) => {
  answer(turns);
  const panel = await expand(conversation(over));
  expect(await panel.findByText(message)).toBeTruthy();
  expect(panel.getByRole("button", { name: "Compactar" })).toBeTruthy();
  expect(panel.queryByText(/^Compactar resume/)).toBeNull();
  expect(panel.getByRole("meter").querySelector("[data-part]")).toBeNull();
});

test("o turno que acabou agora espera a composição: fica a do anterior, com o número dele", async () => {
  const now = new Date().toISOString();
  const task = conversation({ status: "running", finished_at: null });
  const panel = await expand(task);
  await panel.findByText(/no fim do turno 4/);
  answer([...TURNS.slice(0, 3), turn(4), turn(5, { at: now })]);
  bus("task_updated", { ...task, turns: 5, status: "completed", finished_at: now });
  await waitFor(() => expect(panel.getByRole("slider").getAttribute("aria-valuemax")).toBe("5"), { timeout: 3_000 });
  expect(panel.getByText(/no fim do turno 4/)).toBeTruthy();
  expect(panel.queryByText(/não informou/)).toBeNull();
});

test("o anel só busca ao abrir, resume os maiores tipos e divide a busca com o painel", async () => {
  await open(conversation());
  await usage();
  expect(calls()).toEqual([]);
  const popover = await ring();
  const rows = within(await popover.findByRole("list")).getAllByRole("listitem").map((row) => plain(row.textContent));
  expect(rows).toEqual(["Mensagens250 mil", "Ferramentas20 mil", "Skills12 mil", "Outros 2 tipos14 mil"]);
  expect(popover.getByText("Estimativa do Claude Code no fim do turno 4.")).toBeTruthy();
  fireEvent.click(popover.getByRole("button", { name: "Ver detalhes" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Uso da conversa" })).toBeNull());
  const panel = await usage();
  expect(what(panel).getAttribute("aria-expanded")).toBe("true");
  expect(calls()).toHaveLength(1);
});

test("Ver detalhes abre o painel fechado, na aba Detalhes, mesmo com a seção escondida e sem mudar essa escolha", async () => {
  localStorage.setItem("av.taskView", JSON.stringify("timeline"));
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", detailsOpen: false, detailLayout: { order: [], hidden: ["usage"], expanded: { usage: false } } }));
  await open(conversation());
  const popover = await ring();
  expect(screen.queryByRole("complementary", { name: "Detalhes da conversa" })).toBeNull();
  fireEvent.click(popover.getByRole("button", { name: "Ver detalhes" }));
  const panel = await usage();
  expect(await panel.findByText(/^Estimativa do Claude Code/)).toBeTruthy();
  fireEvent.click(what(panel));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Contexto e custo" })).toBeNull());
});

test("no Codex, o anel não busca nada: a CLI só informa o tamanho", async () => {
  await open(conversation({ agent: "codex", context: { used: 126_000, window: 258_000 } }));
  const popover = await ring();
  expect(await popover.findByText("O Codex informa só o tamanho do contexto, não a composição.")).toBeTruthy();
  expect(popover.getByText("Porcentagem da janela de contexto do modelo.")).toBeTruthy();
  expect(calls()).toEqual([]);
});

test("Compactar pergunta antes e manda o comando da CLI como uma mensagem", async () => {
  const task = conversation();
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(task);
  const panel = await expand(task);
  fireEvent.click(await panel.findByRole("button", { name: "Compactar" }));
  const dialog = within(await screen.findByRole("alertdialog", { name: "Compactar a conversa?" }));
  expect(dialog.getByText(/gasta do seu plano ou dos créditos da API\.$/)).toBeTruthy();
  expect(send).not.toHaveBeenCalled();
  fireEvent.click(dialog.getByRole("button", { name: "Compactar" }));
  await waitFor(() => expect(send).toHaveBeenCalledWith(task.id, "/compact", {}));
});

test("com o turno rodando, compactar pelo anel vai para a fila e diz que espera", async () => {
  const task = conversation({ status: "running", finished_at: null });
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(task);
  await open(task);
  const popover = await ring();
  fireEvent.click(await popover.findByRole("button", { name: "Compactar" }));
  const dialog = within(await screen.findByRole("alertdialog", { name: "Compactar a conversa?" }));
  expect(dialog.getByText(/O pedido espera na fila até o turno atual acabar\.$/)).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Compactar" }));
  await waitFor(() => expect(send).toHaveBeenCalledWith(task.id, "/compact", { queue: true }));
});

test.each([
  ["encerrada", { closed_at: "2027-01-01T00:20:00Z" }, "Conversa encerrada. Reabra para continuar."],
  ["sem sessão", { session_id: null }, "Esta tarefa não registrou sessão; reenvie como nova."],
  ["com o pedido já na fila", { status: "running" as const, queue: [{ id: "q", text: "/compact", created_at: "2027-01-01T00:00:00Z" }] as Task["queue"] }, "O pedido de compactar já está na fila."],
])("compactar fica desligado e diz por quê: %s", async (_, over, reason) => {
  const panel = await expand(conversation(over));
  const button = await panel.findByRole("button", { name: "Compactar" }) as HTMLButtonElement;
  expect([button.disabled, button.title]).toEqual([true, reason]);
});

test("a CLI sem o comando não oferece compactar, e Novo chat abre no projeto da conversa", async () => {
  await open(conversation(), ["plan"]);
  const panel = await usage();
  fireEvent.click(what(panel));
  const fresh = await panel.findByRole("button", { name: "Novo chat" });
  expect(panel.queryByRole("button", { name: "Compactar" })).toBeNull();
  expect(panel.queryByText(/^Compactar resume/)).toBeNull();
  fireEvent.click(fresh);
  expect(await screen.findByRole("heading", { name: "Em que vamos trabalhar?" })).toBeTruthy();
});

const chart = (turns: ContextTurn[]) => render(<ConversationContextChart turns={turns} dot="bg-primary" />).container;

test("com um ou dois turnos, só uma frase", () => {
  expect(chart([turn(1)]).textContent).toBe("Contexto por turnoSó um turno até agora. O gráfico aparece a partir do terceiro.");
  const two = chart([turn(1, { end: 42_000 }), turn(2, { end: 60_000, growth: 18_000 })]);
  expect(plain(two.textContent)).toBe("Contexto por turnoO turno 2 levou o contexto de 42 mil para 60 mil.");
  expect(two.querySelector("svg path[data-line]")).toBeNull();
  expect(chart([]).textContent).toBe("");
  // Dois que não se comparam não contam uma história falsa.
  expect(chart([turn(1), turn(2, { growth: null, break_reason: "session" })]).textContent).toContain("Só 2 turnos até agora.");
});

test("o gráfico interrompe a linha no turno sem medida, marca a compactação e lista os saltos", () => {
  const turns = [
    turn(1), turn(2), turn(3), turn(5, { growth: null, break_reason: "gap" }), turn(6, { growth: 60_000, end: 110_000, peak: 110_000 }),
    turn(7, { end: 30_000, growth: null, break_reason: "compacted", compactions: [{ before: 120_000, after: 20_000 }] }), turn(8, { end: 40_000 }),
  ];
  const view = chart(turns);
  const line = view.querySelector("[data-line]")!.getAttribute("d")!;
  expect(line.match(/M/g)).toHaveLength(3);
  expect(line).not.toMatch(/ 100(L|M|$)/);
  expect(view.querySelector("[data-drops]")!.getAttribute("d")!.match(/M/g)).toHaveLength(1);
  expect(view.querySelectorAll("[data-compaction]")).toHaveLength(1);
  expect(plain(view.textContent)).toContain("Turno 7: compactada de 120 mil para 20 mil.");
  expect(plain(within(screen.getByRole("list", { name: "Maior salto" })).getByRole("listitem").textContent)).toBe("Turno 6+60 mil");
});

test("o mouse lê o turno em qualquer altura, e o teclado chega a todos", () => {
  const turns = Array.from({ length: 40 }, (_, i) => turn(i + 1)).filter(({ turn }) => turn !== 17);
  const view = chart(turns);
  const slider = screen.getByRole("slider", { name: "Contexto por turno" });
  vi.spyOn(slider, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 400, 100));
  expect([slider.getAttribute("aria-valuemin"), slider.getAttribute("aria-valuemax"), slider.getAttribute("aria-valuenow")]).toEqual(["1", "40", "40"]);
  for (const y of [1, 99]) {
    fireEvent.pointerMove(slider, { clientX: 285, clientY: y });
    expect(screen.getByRole("tooltip").textContent).toContain("Turno 29");
  }
  fireEvent.pointerLeave(slider);
  expect(screen.queryByRole("tooltip")).toBeNull();
  const press = (key: string) => {
    fireEvent.keyDown(slider, { key });
    return Number(slider.getAttribute("aria-valuenow"));
  };
  expect(["ArrowLeft", "PageDown", "PageDown", "Home", "ArrowRight", "PageUp", "End"].map(press)).toEqual([39, 29, 19, 1, 2, 12, 40]);
  press("Home");
  press("PageUp");
  for (let i = 0; i < 6; i += 1) press("ArrowRight");
  expect(slider.getAttribute("aria-valuetext")).toBe("Turno 17. Sem medida neste turno.");
  expect(screen.getByRole("tooltip").textContent).toBe("Turno 17Sem medida neste turno.");
  expect(view.querySelector("[data-cursor]")!.childElementCount).toBe(0);
  fireEvent.blur(slider);
  expect(screen.queryByRole("tooltip")).toBeNull();
});

test("300 turnos cabem em poucos elementos", () => {
  const view = chart(Array.from({ length: 300 }, (_, i) => turn(i + 1, i % 25 === 24
    ? { growth: null, break_reason: "compacted", compactions: [{ before: 500_000, after: 50_000 }] } : {})));
  expect(view.querySelectorAll("*").length).toBeLessThan(80);
  expect(plain(view.textContent)).toContain("12 compactações. A última, no turno 300, foi de 500 mil para 50 mil.");
});
