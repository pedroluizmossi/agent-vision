import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type AgentInfo, type SystemInfo, type Task, type TaskEvent } from "@/api";
import { panel } from "@/lib/bottom-panel";
import { createAppRouter } from "@/router";
import { StartupHelp } from "@/components/StartupHelp";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = new Date().toISOString();

const base: Task = { ...taskDefaults,
  id: "22222222-3333-4444-5555-666666666666",
  agent: "claude_code",
  prompt: "rode os testes",
  cwd: "/home/dev/projeto",
  autonomy: "full",
  status: "running",
  created_at: ts,
  started_at: ts,
  finished_at: null,
  exit_code: null,
  session_id: "s1",
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};

const working = [
  { type: "user_message", text: "rode os testes" },
  { type: "message", text: "Vou rodar." },
  { type: "tool_call", id: "c1", name: "Bash", input: { command: "cargo test" } },
].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts }) as TaskEvent);

const numbered = (events: object[]) => events.map((e, i) => ({ task_id: base.id, seq: i + 1, ts, ...e }) as TaskEvent);

const queue = [
  { id: "q1", text: "depois rode o clippy", created_at: ts },
  { id: "q2", text: "veja este log", attachments: [{ name: "log.txt", path: "/tmp/log.txt", mime: "text/plain" }], created_at: ts },
];

const agents: AgentInfo[] = [{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }];

function setup(task: Task, events: TaskEvent[], tree: Task[] = [task]) {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === task.id) return task;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskTree").mockResolvedValue(tree);
  vi.spyOn(api, "events").mockResolvedValue(events);
}

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  localStorage.removeItem("av.workspace");
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, running: 1 });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  vi.spyOn(api, "system").mockResolvedValue({ limits: { max_depth: 2, max_active: 3, max_tree_tasks: 10, max_running: null, live_sessions: 4, permission_timeout_secs: 1800 } } as SystemInfo);
});

afterEach(() => vi.unstubAllGlobals());

function renderTask(task: Task) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} />
    </QueryClientProvider>,
  );
}

const field = () => screen.getByRole("textbox", { name: "Continuar a conversa" }) as HTMLTextAreaElement;

test("a linha de estado diz o que o turno faz, e Parar devolve a fila à caixa antes de parar", async () => {
  const task = { ...base, queue };
  setup(task, working);
  const unqueue = vi.spyOn(api, "unqueueMessage").mockImplementation(async (_id, item) => ({ ...task, queue: queue.filter((q) => q.id !== item) }));
  const cancel = vi.spyOn(api, "cancel").mockResolvedValue();
  renderTask(task);

  const status = await screen.findByText("Rodando Bash");
  expect(status.parentElement!.textContent).toContain("cargo test");
  // Rodando com o campo vazio, Parar toma o lugar de Enviar; digitar troca de volta para o envio do turno.
  expect(screen.queryByRole("button", { name: "Cancelar" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Enviar para este turno" })).toBeNull();
  fireEvent.input(field(), { target: { value: "oi" } });
  expect(screen.getByRole("button", { name: "Enviar para este turno" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Parar" })).toBeNull();
  // Com quebra de linha, o texto ganha a largura toda e os botões descem; de volta a uma linha, sobem.
  const wrapped = () => field().closest("[data-wrapped]");
  expect(wrapped()).toBeNull();
  fireEvent.input(field(), { target: { value: "oi\nvocê" } });
  expect(wrapped()).toBeTruthy();
  fireEvent.input(field(), { target: { value: "" } });
  expect(wrapped()).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Parar" }));

  await waitFor(() => expect(cancel).toHaveBeenCalledWith(task.id));
  // Só a mensagem sem anexo volta: o anexo não cabe no campo.
  expect(unqueue).toHaveBeenCalledTimes(1);
  expect(unqueue).toHaveBeenCalledWith(task.id, "q1");
  expect(field().value).toBe("depois rode o clippy");
});

test("com o agent trabalhando, o comando aparece uma vez só, com o tempo dele, e a resposta não tem hora nem Copiar", async () => {
  const started = new Date(Date.now() - 80_000).toISOString();
  setup(base, numbered([
    { type: "user_message", text: "rode os testes" },
    { type: "message", text: "Vou rodar." },
    { type: "tool_call", id: "c1", name: "Read", input: { file_path: "a.ts" } },
    { type: "tool_result", id: "c1", output: "ok", is_error: false },
    { type: "tool_call", id: "c2", name: "Bash", input: { command: "cargo test" }, ts: started },
  ]));
  renderTask(base);
  const status = (await screen.findByText("Rodando Bash")).closest("[role=status]")!;
  expect(status.textContent).toContain("cargo test");
  expect(screen.getByRole("timer").textContent).toMatch(/^1 min 2\d s$/);
  // O bloco fica só com o resumo.
  expect(screen.getByRole("button", { name: /^Leu 1 arquivo, rodou 1 comando/ }).textContent).not.toContain("cargo test");
  expect(screen.queryByRole("button", { name: "Copiar resposta" })).toBeNull();
});

test("com o agent só esperando um comando, a linha e o campo dizem que dá para perguntar", async () => {
  const task: Task = { ...base, waiting: "background" };
  setup(task, numbered([
    { type: "user_message", text: "espere o CI" },
    { type: "tool_call", id: "c1", name: "Bash", input: { command: "gh pr checks" }, script: "s1", ts: new Date(Date.now() - 80_000).toISOString() },
  ]));
  renderTask(task);
  const status = (await screen.findByText("Livre para conversar")).closest("[role=status]")!;
  expect(status.textContent).toContain("Rodando Bash");
  expect(status.textContent).toContain("gh pr checks");
  expect(screen.getByRole("timer").textContent).toMatch(/^1 min 2\d s$/);
  expect(field().placeholder).toBe("Pode perguntar: o agent responde agora");
  // O botão do campo é para conversar; Parar fica na linha, ao lado do que ele interrompe.
  expect(screen.getByRole("button", { name: "Enviar ao agent" })).toBeTruthy();
  const cancel = vi.spyOn(api, "cancel").mockResolvedValue();
  fireEvent.click(within(status.parentElement!).getByRole("button", { name: "Parar" }));
  await waitFor(() => expect(cancel).toHaveBeenCalledWith(task.id));
  // O agent já está solto do comando, e a conversa não diz o contrário da linha.
  expect(screen.queryByRole("button", { name: "Mandar para o segundo plano", hidden: true })).toBeNull();
  expect(screen.queryByText("Trabalhando…")).toBeNull();
});

test("na fila, o campo só promete resposta agora quando a mensagem sai agora", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, messageDuringTurn: "queue" }));
  const task: Task = { ...base, waiting: "background" };
  setup(task, working);
  renderTask(task);
  await screen.findByText("Livre para conversar");
  expect(field().placeholder).toBe("A mensagem espera na fila; Enviar agora a entrega já");
  cleanup();

  // O turno da CLI acabou e só o segundo plano o segura: a fila anda na hora.
  setup(task, numbered([{ type: "user_message", text: "suba o servidor" }, { type: "message", text: "Subi." }]));
  renderTask(task);
  expect((await screen.findByText("Livre para conversar")).closest("[role=status]")!.textContent).toContain("Um comando roda em segundo plano");
  expect(field().placeholder).toContain("o agent responde agora");
});

test("a resposta pronta mostra a hora em que acabou, com ou sem o resultado do turno", async () => {
  const at = (minute: number) => `2026-12-01T00:0${minute}:00.000Z`;
  const events = [
    { type: "user_message", text: "rode os testes", ts: at(0) },
    { type: "message", text: "Vou rodar.", ts: at(1) },
    { type: "message", text: "Passou.", ts: at(4) },
  ];
  const ended = { type: "result", text: "Passou.", is_error: false, cost_usd: null, duration_ms: null, ts: at(5) };
  for (const [log, end] of [[[...events, ended], at(5)], [events, at(4)]] as const) {
    const task: Task = { ...base, status: "completed", finished_at: ts };
    setup(task, numbered([...log]));
    renderTask(task);
    const copy = (await screen.findAllByRole("button", { name: "Copiar resposta" })).at(-1)!;
    const time = copy.parentElement!.querySelector("time")!;
    expect(time.dateTime).toBe(end);
    expect(time.title).toMatch(/^Começou às /);
    cleanup();
  }
});

test("duas chamadas juntas: a linha mostra o comando que segura o agent e o bloco, a outra", async () => {
  setup(base, numbered([
    { type: "user_message", text: "rode os testes" },
    { type: "tool_call", id: "c1", name: "Bash", input: { command: "pnpm test" } },
    { type: "tool_call", id: "c2", name: "Bash", input: { command: "cargo test" } },
  ]));
  renderTask(base);
  const status = (await screen.findByText("Rodando Bash")).closest("[role=status]")!;
  expect(status.textContent).toBe("Rodando Bashpnpm test");
  const block = screen.getByRole("button", { name: /^Rodou 2 comandos/ });
  expect(block.textContent).toContain("cargo test");
  expect(block.textContent).not.toContain("pnpm test");
  // O +1 diz qual é a outra, e leva até ela na conversa.
  fireEvent.click(screen.getByRole("button", { name: "Mais 1 ferramenta roda ao mesmo tempo" }));
  const other = await screen.findByRole("button", { name: /^Rodando Bash\s*cargo test/ });
  expect(document.querySelector('[data-call="c2"]')).toBeNull();
  fireEvent.click(other);
  await waitFor(() => expect(within(document.querySelector<HTMLElement>('[data-call="c2"]')!).getAllByRole("button")[0]!.getAttribute("aria-expanded")).toBe("true"));
});

test("clicar na linha abre a chamada na conversa, dentro do bloco fechado", async () => {
  setup(base, numbered([
    { type: "user_message", text: "rode os testes" },
    { type: "tool_call", id: "c1", name: "Read", input: { file_path: "a.ts" } },
    { type: "tool_result", id: "c1", output: "ok", is_error: false },
    { type: "tool_call", id: "c9", name: "Bash", input: { command: "cargo test" } },
  ]));
  renderTask(base);
  const line = await screen.findByRole("button", { name: /^Rodando Bash\s*cargo test/ });
  expect(document.querySelector('[data-call="c9"]')).toBeNull();
  fireEvent.click(line);
  await waitFor(() => expect(document.querySelector('[data-call="c9"]')?.querySelector("[aria-expanded]")?.getAttribute("aria-expanded")).toBe("true"));
});

test("a ferramenta de um plugin aparece pelo nome de ler, sem o JSON da entrada", async () => {
  setup(base, numbered([
    { type: "user_message", text: "desenhe" },
    { type: "tool_call", id: "c1", name: "mcp__agent_vision__excalidraw__add_elements", input: { board: "b1", elements: [{ x: 1 }] } },
  ]));
  renderTask(base);
  const line = await screen.findByText("Usando Excalidraw: add elements");
  expect(line.closest("[role=status]")!.textContent).toBe("Usando Excalidraw: add elements");
});

test("um comando demorado mostra a última linha da saída, e clicar abre o resto", async () => {
  const read = vi.spyOn(api, "backgroundCommand").mockResolvedValue({ command: "cargo test", output: "test a ... ok\ntest b ... ok\n\n", cut: false });
  setup(base, working);
  renderTask(base);
  await screen.findByText("Rodando Bash");
  expect(read).not.toHaveBeenCalled();
  const output = await screen.findByRole("button", { name: "Saída do comando" }, { timeout: 4500 });
  expect(output.textContent).toBe("test b ... ok");
  expect(read).toHaveBeenCalledWith(base.id, "c1");
  fireEvent.click(output);
  expect((await screen.findByRole("dialog")).textContent).toContain("test a ... ok");
}, 10_000);

test("com um plano, o que o agent faz agora fica na faixa dele", async () => {
  setup(base, numbered([
    { type: "user_message", text: "troque o tema" },
    { type: "tool_call", id: "p", name: "mcp__agent_vision__update_plan", input: { steps: ["Ler o tema", "Trocar as cores"] } },
    { type: "tool_result", id: "p", output: "ok", is_error: false },
    { type: "tool_call", id: "c2", name: "Bash", input: { command: "cargo test" } },
  ]));
  renderTask(base);
  const status = (await screen.findByText("Rodando Bash")).closest("[role=status]")!;
  const strip = status.closest("[data-plan]") as HTMLElement;
  expect(within(strip).getByRole("list", { name: "Plano do agent" })).toBeTruthy();
  // Recolher o plano não esconde o que roda.
  fireEvent.click(within(strip).getByRole("button", { name: /^Plano/ }));
  expect(within(strip).getByText("Rodando Bash")).toBeTruthy();
});

test("Esc no campo para o turno; Editar traz a mensagem da fila de volta para a caixa", async () => {
  const task = { ...base, queue: [queue[0]!] };
  setup(task, working);
  const unqueue = vi.spyOn(api, "unqueueMessage").mockResolvedValue({ ...task, queue: [] });
  const cancel = vi.spyOn(api, "cancel").mockResolvedValue();
  renderTask(task);

  const strip = await screen.findByRole("region", { name: "1 mensagem esperando para sair" });
  fireEvent.click(within(strip).getByRole("button", { name: "Editar (volta para a caixa)" }));
  await waitFor(() => expect(field().value).toBe("depois rode o clippy"));
  expect(unqueue).toHaveBeenCalledWith(task.id, "q1");

  field().focus();
  await act(async () => {
    fireEvent.keyDown(field(), { key: "Escape" });
  });
  await waitFor(() => expect(cancel).toHaveBeenCalledWith(task.id));
});

test("a fila manda uma mensagem agora e muda a ordem", async () => {
  const task = { ...base, queue };
  setup(task, working);
  const now = vi.spyOn(api, "sendQueuedNow").mockResolvedValue({ ...task, queue: [queue[1]!, queue[0]!] });
  const move = vi.spyOn(api, "moveQueued").mockResolvedValue({ ...task, queue: [queue[1]!, queue[0]!] });
  renderTask(task);

  const strip = await screen.findByRole("region", { name: "2 mensagens esperando para sair" });
  const [first, second] = within(strip).getAllByRole("listitem");
  // A primeira não sobe e a última não desce.
  expect((within(first!).getByRole("button", { name: "Subir na fila" }) as HTMLButtonElement).disabled).toBe(true);
  expect((within(second!).getByRole("button", { name: "Descer na fila" }) as HTMLButtonElement).disabled).toBe(true);

  fireEvent.click(within(second!).getByRole("button", { name: "Subir na fila" }));
  await waitFor(() => expect(move).toHaveBeenCalledWith(task.id, "q2", 0));
  await waitFor(() => expect(within(strip).getAllByRole("listitem")[0]!.textContent).toContain("veja este log"));

  // A mensagem com anexo também pode ir agora.
  fireEvent.click(within(within(strip).getAllByRole("listitem")[0]!).getByRole("button", { name: "Enviar agora" }));
  await waitFor(() => expect(now).toHaveBeenCalledWith(task.id, "q2"));
});

test("com o agent trabalhando, o esforço muda na próxima mensagem da fila e o modelo não", async () => {
  vi.spyOn(api, "agents").mockResolvedValue([{ ...agents[0]!, features: ["live_effort"] }]);
  vi.spyOn(api, "models").mockResolvedValue([
    { id: "opus", name: "Opus", default: true, efforts: ["low", "high"], default_effort: "high" } as unknown as Awaited<ReturnType<typeof api.models>>[number],
  ]);
  setup(base, working);
  const queued: Task = { ...base, queue: [{ id: "q1", text: "continue", effort: "low", created_at: ts }] };
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(queued);
  renderTask(base);

  fireEvent.click(await screen.findByRole("button", { name: /^Modelo e esforço/ }));
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "Baixo" }));
  expect(screen.queryByRole("menuitemradio", { name: /Opus/ })).toBeNull();
  const box = await screen.findByRole("textbox", { name: "Continuar a conversa" });
  fireEvent.input(box, { target: { value: "continue" } });
  fireEvent.submit(box.closest("form")!);
  await waitFor(() => expect(send).toHaveBeenCalledWith(base.id, "continue", { queue: true, enter_turn: true, effort: "low" }));

  const strip = await screen.findByRole("region", { name: "1 mensagem esperando para sair" });
  expect(strip.textContent).toContain("Esforço: Baixo");
  // A mensagem seguinte já parte do esforço que a fila pediu: não o repete.
  fireEvent.input(box, { target: { value: "e mais isto" } });
  fireEvent.submit(box.closest("form")!);
  await waitFor(() => expect(send).toHaveBeenLastCalledWith(base.id, "e mais isto", { queue: true, enter_turn: true }));
});

test("com a fila escolhida, ou num comando da CLI, a mensagem espera o fim do turno", async () => {
  setup(base, working);
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(base);
  renderTask(base);
  const box = await screen.findByRole("textbox", { name: "Continuar a conversa" });
  expect(field().placeholder).toBe("O agent está trabalhando; ele lê a mensagem depois da etapa atual");
  fireEvent.input(box, { target: { value: "/compact" } });
  await screen.findByRole("button", { name: "Pôr na fila para depois deste turno" });
  fireEvent.submit(box.closest("form")!);
  await waitFor(() => expect(send).toHaveBeenLastCalledWith(base.id, "/compact", { queue: true }));

  cleanup();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, messageDuringTurn: "queue" }));
  renderTask(base);
  const queued = await screen.findByRole("textbox", { name: "Continuar a conversa" });
  expect(field().placeholder).toBe("O agent está trabalhando; a mensagem espera na fila");
  fireEvent.input(queued, { target: { value: "depois disso" } });
  fireEvent.submit(queued.closest("form")!);
  await waitFor(() => expect(send).toHaveBeenLastCalledWith(base.id, "depois disso", { queue: true }));
});

test("um comando demorado pode ir para o segundo plano, na CLI que deixa", async () => {
  const move = vi.spyOn(api, "moveToBackground").mockResolvedValue(undefined);
  vi.spyOn(api, "agents").mockResolvedValue([{ ...agents[0]!, features: ["to_background"] }]);
  setup(base, working);
  renderTask(base);
  await screen.findByText("Rodando Bash");
  // Um comando curto acaba antes de o botão aparecer.
  expect(screen.queryByRole("button", { name: "Mandar para o segundo plano" })).toBeNull();
  fireEvent.click(await screen.findByRole("button", { name: "Mandar para o segundo plano" }, { timeout: 4500 }));
  await waitFor(() => expect(move).toHaveBeenCalledWith(base.id));
}, 10_000);

test("a falha do provedor aparece na conversa com a tentativa, o motivo e a hora da próxima", async () => {
  const retry = { attempt: 2, max: 10, reason: "500 fora do ar", at: "2026-12-22T12:00:00Z", next_at: "2026-12-22T12:00:30Z" };
  const task: Task = { ...base, retry };
  setup(task, working);
  renderTask(task);
  const line = await screen.findByText(/O provedor do modelo falhou; tentativa 2 de 10 · a próxima às/);
  expect(line.parentElement!.textContent).toContain("500 fora do ar");
  expect(screen.queryByText("Rodando Bash")).toBeNull();
});

const neon = [
  { id: "gemini-4-neon", name: "Gemini Neon", description: null, provider: null, default: true, efforts: ["low", "medium", "high"], default_effort: null },
  { id: "claude-opus-5-5", name: "Claude Opus 5.5", description: null, provider: null, default: false, efforts: ["low", "medium", "high"], default_effort: null },
];
const agyAgent: AgentInfo = { kind: "agy", label: "Antigravity", binary: "agy", path: "/bin/agy", available: true, features: ["live_effort"] };

test("no Antigravity, o esforço muda com o agent trabalhando", async () => {
  const task: Task = { ...base, agent: "agy", model: null };
  setup(task, working);
  vi.spyOn(api, "agents").mockResolvedValue([agyAgent]);
  vi.spyOn(api, "models").mockResolvedValue(neon);
  renderTask(task);
  fireEvent.click(await screen.findByRole("button", { name: /^Modelo e esforço/ }));
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "Baixo" }));
  expect(await screen.findByRole("button", { name: /^Modelo e esforço \(.*Gemini Neon · Baixo/ })).toBeTruthy();
});

test("a conversa antiga do Antigravity, com o esforço no id do modelo, troca de modelo e de esforço", async () => {
  const task: Task = { ...base, agent: "agy", status: "completed", finished_at: ts, model: "gemini-4-neon-high" };
  setup(task, working);
  vi.spyOn(api, "agents").mockResolvedValue([agyAgent]);
  vi.spyOn(api, "models").mockResolvedValue(neon);
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(task);
  renderTask(task);
  fireEvent.click(await screen.findByRole("button", { name: /^Modelo e esforço/ }));
  // A variante aparece como a família, já marcada, com o esforço dela.
  expect((await screen.findByRole("menuitemradio", { name: "Gemini Neon" })).getAttribute("aria-checked")).toBe("true");
  expect(await screen.findByRole("button", { name: "Modelo e esforço: Gemini Neon · Alto", hidden: true })).toBeTruthy();
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Claude Opus 5.5" }));
  // O menu aberto deixa o resto da tela inerte.
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(await screen.findByRole("button", { name: "Modelo e esforço (alterados): Claude Opus 5.5 · Alto" })).toBeTruthy();
  fireEvent.input(screen.getByRole("textbox", { name: "Continuar a conversa" }), { target: { value: "siga" } });
  await waitFor(() => expect(screen.getByRole("button", { name: "Enviar ao agent" })).toHaveProperty("disabled", false));
  fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent" }));
  await waitFor(() => expect(send).toHaveBeenCalled());
  expect(JSON.stringify(send.mock.calls[0])).toContain('"model":"claude-opus-5-5","effort":"high"');
});

test("a mensagem que este turno não recebe no meio diz que sai no fim dele", async () => {
  const task: Task = { ...base, agent: "agy", queue: [{ ...queue[0]!, at_turn_end: true }, queue[1]!] };
  setup(task, working);
  renderTask(task);
  const strip = await screen.findByRole("region", { name: "2 mensagens esperando para sair" });
  const [first, second] = within(strip).getAllByRole("listitem");
  expect(first!.textContent).toContain("Sai no fim deste turno");
  expect(within(first!).getByRole("status").title).toContain("Antigravity");
  expect(second!.textContent).not.toContain("Sai no fim deste turno");
});

test("com subtarefas ativas, o campo não oferece Parar e o cabeçalho cancela tudo", async () => {
  const child: Task = { ...base, id: "33333333-3333-4444-5555-666666666666", parent_id: base.id, root_id: base.id, prompt: "filha" };
  setup(base, working, [base, child]);
  renderTask(base);
  expect(await screen.findByRole("button", { name: "Cancelar tudo" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Parar" })).toBeNull();
});

test("o pedido de permissão aberto fica no lugar do campo; na conversa, só a linha; Esc nega", async () => {
  const task = { ...base, autonomy: "full" as const, waiting: "permission" as const };
  setup(task, [
    ...working,
    { type: "permission_request", request_id: "r1", tool: "Bash", input: { command: "cargo test" }, tool_use_id: "c1", suggestions: [], task_id: base.id, seq: 4, ts } as TaskEvent,
  ]);
  const answer = vi.spyOn(api, "answerPermission").mockResolvedValue(undefined);
  renderTask(task);

  const card = await screen.findByRole("region", { name: "O agent quer usar Bash" });
  expect(screen.queryByRole("textbox", { name: "Continuar a conversa" })).toBeNull();
  expect(screen.getByText("Esperando você responder aqui embaixo: Bash")).toBeTruthy();
  expect(screen.getByText("Esperando a sua resposta")).toBeTruthy();
  // O foco vai para o cartão, porque o campo sumiu.
  await waitFor(() => expect(document.activeElement).toBe(within(card).getByRole("button", { name: "Permitir uma vez" })));

  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  await waitFor(() => expect(answer).toHaveBeenCalledWith(task.id, "r1", { decision: "deny" }));
  // Com a resposta pendente, outro Esc não manda uma segunda.
  fireEvent.keyDown(card, { key: "Escape" });
  expect(answer).toHaveBeenCalledTimes(1);
});

test("um pedido sem decisão de um turno anterior não toma o lugar do campo", async () => {
  const stale = [
    ...working,
    { type: "permission_request", request_id: "r0", tool: "Bash", input: { command: "cargo test" }, tool_use_id: "c1", suggestions: [], task_id: base.id, seq: 4, ts },
    { type: "result", text: "", is_error: true, cost_usd: null, duration_ms: 10 },
    { type: "user_message", text: "tente de novo" },
    { type: "message", text: "Rodando de novo." },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts }) as TaskEvent);
  setup(base, stale);
  renderTask(base);
  expect(await screen.findByText("Rodando de novo.")).toBeTruthy();
  expect(screen.getByRole("textbox", { name: "Continuar a conversa" })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "O agent quer usar Bash" })).toBeNull();
});

test("o plano do agent fica acima do campo, com o passo de agora na linha fechada", async () => {
  const planned = [
    ...working,
    { type: "tool_call", id: "p1", name: "TaskCreate", input: { subject: "Rodar os testes" } },
    { type: "tool_result", id: "p1", output: "Task #1 created successfully: Rodar os testes", is_error: false },
    { type: "tool_call", id: "p2", name: "TaskCreate", input: { subject: "Corrigir o que falhar" } },
    { type: "tool_result", id: "p2", output: "Task #2 created successfully: Corrigir o que falhar", is_error: false },
    { type: "tool_call", id: "p3", name: "TaskUpdate", input: { taskId: "1", status: "in_progress" } },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts }) as TaskEvent);
  setup(base, planned);
  renderTask(base);
  const trigger = await screen.findByRole("button", { name: /Plano · 0 de 2 feitos/ });
  const list = screen.getByRole("list", { name: "Plano do agent" });
  expect(within(list).getByText("Fazendo agora:")).toBeTruthy();
  expect(within(list).getByText("Corrigir o que falhar")).toBeTruthy();
  // Aberto, o passo de agora aparece só na lista, e parado: quem gira é a conversa.
  expect(trigger.textContent).not.toContain("Rodar os testes");
  expect(within(list).getByText("Rodar os testes")).toBeTruthy();
  expect(list.querySelector(".animate-spin")).toBeNull();
  fireEvent.click(trigger);
  await waitFor(() => expect(trigger.textContent).toContain("Rodar os testes"));
});

test("só um sinal de trabalho por vez: a ferramenta que roda ou, entre uma e outra, o Trabalhando…", async () => {
  const call = (id: string, done: boolean) => [
    { type: "tool_call", id, name: "Read", input: { file_path: `/p/${id}.ts` } },
    ...(done ? [{ type: "tool_result", id, output: "ok", is_error: false }] : []),
  ];
  const log = (...items: object[]) => items.map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts }) as TaskEvent);
  const spinning = () => document.querySelectorAll("[data-scope=conversation] .animate-spin").length;
  for (const pending of [true, false]) {
    setup(base, log({ type: "user_message", text: "leia" }, ...call("a", true), ...call("b", !pending)));
    renderTask(base);
    await screen.findByRole("button", { name: /^Leu 2 arquivos|^Usou/ });
    // Rodando, quem gira é a linha acima do campo; o bloco fica parado.
    expect(screen.getByRole("button", { name: /^Leu 2 arquivos|^Usou/ }).querySelector(".animate-spin")).toBeNull();
    expect(spinning()).toBe(1);
    expect(screen.queryAllByText("Trabalhando…")).toHaveLength(pending ? 0 : 1);
    if (!pending) expect(screen.getByText("Trabalhando…").closest("[role=status]")).toBeTruthy();
    cleanup();
  }
});

test("a / no campo vazio abre os comandos da CLI e Alt+M troca o modo da próxima mensagem", async () => {
  const idle: Task = { ...base, status: "completed" };
  const events = [
    { type: "user_message", text: "oi" },
    { type: "session_started", session_id: "s1", model: "opus", commands: ["compact", "code-review", "context"] },
    { type: "message", text: "Olá." },
    { type: "result", text: "Olá.", is_error: false, cost_usd: 0.01, duration_ms: 1000 },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts }) as TaskEvent);
  setup(idle, events);
  renderTask(idle);

  await waitFor(() => expect(field().disabled).toBe(false));
  fireEvent.input(field(), { target: { value: "/" } });
  const search = await screen.findByRole("combobox", { name: "Buscar comando" });
  fireEvent.input(search, { target: { value: "rev" } });
  fireEvent.click(await screen.findByRole("option", { name: "/code-review" }));
  await waitFor(() => expect(field().value).toBe("/code-review "));

  const mode = () => screen.getByRole("combobox", { name: "Permissões da mensagem" });
  expect(mode().textContent).toContain("Total");
  field().focus();
  await act(async () => {
    fireEvent.keyDown(field(), { key: "m", code: "KeyM", altKey: true });
  });
  await waitFor(() => expect(mode().textContent).toContain("Somente leitura"));
});

test("o primeiro pedido mostra a espera mesmo antes de a sessão viva passar a rodando", async () => {
  const task = { ...base, status: "queued" as const, session_id: null, started_at: null };
  setup(task, [{ ...working[0]!, ts: new Date(Date.now() - 23_000).toISOString() }]);
  renderTask(task);
  expect(await screen.findByText(/Aguardando o início do Claude Code há/)).toBeTruthy();
});

test("a primeira mensagem cancelada antes de a CLI abrir a sessão não trava o campo", async () => {
  const task = { ...base, status: "cancelled" as const, session_id: null, finished_at: ts };
  setup(task, [working[0]!]);
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...task, status: "queued", turns: 2 });
  renderTask(task);
  const input = await screen.findByPlaceholderText<HTMLTextAreaElement>("Digite @ para citar");
  expect(input.disabled).toBe(false);
  fireEvent.input(input, { target: { value: "agora vai" } });
  fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent" }));
  await waitFor(() => expect(send).toHaveBeenCalled());
  expect(send.mock.calls[0]!.slice(0, 2)).toEqual([task.id, "agora vai"]);
});

test("a duração fica no primeiro turno e não inclui a fila nem o trabalho após o início", async () => {
  const start = Date.now() - 90_000;
  setup(base, [
    { ...working[0]!, ts: new Date(start).toISOString() },
    { task_id: base.id, seq: 2, ts: new Date(start + 23_000).toISOString(), type: "session_started", session_id: "s1", model: null },
    { ...working[1]!, seq: 3 },
  ]);
  renderTask(base);
  expect(await screen.findByText("O Claude Code levou 23 s para iniciar")).toBeTruthy();
});

test("o aviso aparece só depois de 20 s e para de contar quando o agent começa", () => {
  vi.useFakeTimers();
  try {
    const start = Date.now();
    const help = (end: number | null) => <StartupHelp agent="claude_code" startup={{ start, end }} />;
    const view = render(help(null));
    act(() => vi.advanceTimersByTime(20_000));
    expect(view.container.textContent).toBe("");
    act(() => vi.advanceTimersByTime(1000));
    expect(view.container.textContent).toContain("21 s");
    view.rerender(help(start + 22_000));
    act(() => vi.advanceTimersByTime(60_000));
    expect(view.container.textContent).toContain("22 s");
    view.rerender(help(start + 20_000));
    expect(view.container.textContent).toBe("");
    view.unmount();
  } finally {
    vi.useRealTimers();
  }
});

test("o envio que falha volta ao campo sem apagar o que foi digitado enquanto isso", async () => {
  const task: Task = { ...base, status: "completed" };
  setup(task, working);
  let fail = (_: Error) => {};
  vi.spyOn(api, "sendMessage").mockImplementation(() => new Promise((_, reject) => { fail = reject; }));
  renderTask(task);
  fireEvent.input(await screen.findByRole("textbox", { name: "Continuar a conversa" }), { target: { value: "primeira" } });
  fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent" }));
  await waitFor(() => expect(field().value).toBe(""));
  fireEvent.input(field(), { target: { value: "segunda, longa" } });
  await act(async () => fail(new Error("sem conexão")));
  await waitFor(() => expect(field().value).toBe("primeira\n\nsegunda, longa"));
});

test("no painel de baixo, Esc no campo também para o turno, sem tirar o foco dele", async () => {
  setup({ ...base, chat: true }, working);
  const cancel = vi.spyOn(api, "cancel").mockResolvedValue();
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/"] }))} />
    </QueryClientProvider>,
  );
  act(() => panel.openChat(base.id));
  await screen.findByRole("textbox", { name: "Continuar a conversa" });
  await waitFor(() => expect(field().closest("[data-conversation-stop]")).toBeTruthy());
  act(() => field().focus());
  fireEvent.keyDown(field(), { key: "Escape" });
  await waitFor(() => expect(cancel).toHaveBeenCalledWith(base.id));
  expect(document.activeElement).toBe(field());
});

test("o companheiro só aparece ligado, segue o turno e comemora só o fim que o usuário viu", async () => {
  const stage = () => document.querySelector("[data-companion]");
  setup(base, working);
  renderTask(base);
  await screen.findByText("Rodando Bash");
  expect(stage()).toBeNull();
  cleanup();

  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, companion: "cat" }));
  const sockets: { url: string; onmessage?: (event: { data: string }) => void }[] = [];
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor(readonly url: string) { sockets.push(this); queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  renderTask(base);
  // A linha de estado continua dizendo tudo a quem usa leitor de tela; o desenho fica de fora.
  expect((await screen.findByText("Rodando Bash")).closest("[role=status]")!.textContent).toContain("cargo test");
  expect(stage()!.getAttribute("data-companion")).toBe("command");
  expect(stage()!.querySelectorAll("[data-block=command]")).toHaveLength(1);
  expect([...stage()!.querySelectorAll("svg")].every((svg) => svg.closest("[aria-hidden]"))).toBe(true);

  const done: Task = { ...base, status: "completed", finished_at: ts };
  vi.spyOn(api, "task").mockResolvedValue(done);
  vi.spyOn(api, "tasks").mockResolvedValue([done]);
  act(() => sockets.filter((ws) => /\/ws(?:\?|$)/.test(ws.url)).forEach((ws) => ws.onmessage?.({ data: JSON.stringify({ kind: "task", data: done }) })));
  await waitFor(() => expect(stage()!.getAttribute("data-companion")).toBe("done"));
  await waitFor(() => expect(stage()!.getAttribute("data-companion")).toBe("resting"), { timeout: 4000 });
  cleanup();

  // Abrir uma conversa que já tinha acabado não comemora.
  setup(done, working);
  renderTask(done);
  await waitFor(() => expect(stage()?.getAttribute("data-companion")).toBe("resting"));
});

test("as ferramentas seguidas iguais dividem um bloco com o número, e a que falhou fica de fora", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, companion: "cat" }));
  const calls = ["ok", "ok", "ok", "erro", "ok"].flatMap((result, i) => [
    { type: "tool_call", id: `c${i}`, name: "Bash", input: { command: "ls" } },
    { type: "tool_result", id: `c${i}`, output: result, is_error: result === "erro" },
  ]);
  setup(base, numbered([{ type: "user_message", text: "rode os testes" }, ...calls]));
  renderTask(base);
  await waitFor(() => expect([...document.querySelectorAll("[data-block]")].map((block) => [block.getAttribute("data-block"), block.textContent])).toEqual([
    ["command", "3"], ["failed", ""], ["command", ""],
  ]));
});

test("o companheiro segue o visual do Mundo", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, companion: "cat", liveSkin: "pixel" }));
  setup(base, working);
  renderTask(base);
  await screen.findByText("Rodando Bash");
  const mascot = document.querySelector("[data-companion] .av-sheet")!;
  expect([mascot.getAttribute("data-mascot"), mascot.getAttribute("data-mood")]).toEqual(["cat", "command"]);
  expect(document.querySelector("[data-companion] svg.av-companion")).toBeNull();
});
