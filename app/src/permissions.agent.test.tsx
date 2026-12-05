import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type AgentInfo, type SystemInfo, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { AgentSection } from "@/components/delegate/AgentSection";
import i18n from "@/lib/i18n";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = new Date().toISOString();

const base: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "rode os testes",
  cwd: "/home/dev/projeto",
  autonomy: "ask",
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
  waiting: "permission",
};

const opened = [
  { type: "user_message", text: "rode os testes" },
  { type: "tool_call", id: "c1", name: "Bash", input: { command: "npm test", description: "Roda os testes" } },
  {
    type: "permission_request", request_id: "r1", tool: "Bash", input: { command: "npm test", description: "Roda os testes" },
    tool_use_id: "c1",
    suggestions: [
      { type: "add_rules", rules: [{ tool: "Bash", content: "rm -rf" }], behavior: "deny" },
      { type: "add_rules", rules: [{ tool: "Bash", content: "npm test:*" }], behavior: "allow" },
      { type: "set_mode", mode: "accept_edits" },
      { type: "add_directories", directories: ["/home/dev/docs"] },
    ],
  },
].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts }) as TaskEvent);

const agents: AgentInfo[] = [
  { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
];

/** WebSocket falso que guarda a última conexão, para o teste mandar mensagens do barramento. */
class FakeSocket {
  static last: FakeSocket | null = null;
  readyState = 1;
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    FakeSocket.last = this;
    queueMicrotask(() => this.onopen?.());
  }
  send() {}
  close() {}
}

const bus = (kind: string, data: unknown) =>
  act(() => FakeSocket.last?.onmessage?.({ data: JSON.stringify({ kind, data }) }));

const decision = (seq: number, data: Record<string, unknown>) =>
  bus("task_event", { task_id: base.id, seq, ts, type: "permission_decision", request_id: "r1", ...data });

const agent = createAgent({ allow: () => true });

const system = (limits: Partial<SystemInfo["limits"]>) =>
  ({ limits: { max_depth: 2, max_active: 3, max_tree_tasks: 10, max_cost: null, max_running: null, ...limits } }) as SystemInfo;

function setup(task: Task, events: TaskEvent[]) {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === task.id) return task;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "events").mockResolvedValue(events);
}

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, running: 1 });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  vi.spyOn(api, "system").mockResolvedValue(system({ live_sessions: 4, permission_timeout_secs: 1800 }));
  setup(base, opened);
});

afterEach(() => vi.unstubAllGlobals());

function renderAt(path: string) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [path] }))} />
    </QueryClientProvider>,
  );
}

const card = async () => within(await screen.findByRole("region", { name: "O agent quer usar Bash" }));

test("o pedido aberto vira um cartão com o comando, e Permitir responde a rota certa", async () => {
  const answer = vi.spyOn(api, "answerPermission").mockResolvedValue(undefined);
  renderAt(`/tasks/${base.id}`);
  const region = await card();
  expect(region.getByText("Roda os testes")).toBeTruthy();
  expect(region.getByText("Comando").closest("figure")?.textContent).toContain("npm test");
  // "Esperando você" no cabeçalho da tarefa.
  expect(screen.getAllByText("esperando você aprovar uma ferramenta").length).toBeGreaterThan(0);
  // A regra que nega não vira botão; as outras falam em "nesta sessão".
  expect(region.getByRole("button", { name: "Permitir sempre npm test … nesta sessão" })).toBeTruthy();
  expect(region.getByRole("button", { name: "Permitir e aceitar edições nesta sessão" })).toBeTruthy();
  expect(region.getByRole("button", { name: "Permitir e liberar a pasta /home/dev/docs nesta sessão" })).toBeTruthy();
  expect(region.queryByText(/rm -rf/)).toBeNull();

  // Pelo papel e nome exatos: o agent do ui-sdk acha o rótulo também no texto do cartão, que cita os botões.
  fireEvent.click(region.getByRole("button", { name: "Permitir uma vez" }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, "r1", { decision: "allow" }));
  expect(await region.findByText("Resposta enviada; esperando o agent receber.")).toBeTruthy();

  // A verdade é o evento: com ele o cartão vira a linha do histórico, e a chamada aparece embaixo.
  await decision(4, { allow: true, by: "user" });
  expect(await screen.findByText("Você permitiu Bash")).toBeTruthy();
  expect(screen.queryByRole("region", { name: "O agent quer usar Bash" })).toBeNull();
  expect(screen.getByRole("button", { name: /^Bash\s*npm test$/ })).toBeTruthy();
});

test("a sugestão manda o índice dela, e a negação leva a mensagem", async () => {
  const answer = vi.spyOn(api, "answerPermission").mockResolvedValue(undefined);
  renderAt(`/tasks/${base.id}`);
  const region = await card();
  fireEvent.click(region.getByRole("button", { name: "Permitir e liberar a pasta /home/dev/docs nesta sessão" }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, "r1", { decision: "allow", suggestion: 3 }));
});

test("negar com mensagem manda o motivo ao agent, e o histórico mostra quem negou e o motivo", async () => {
  const answer = vi.spyOn(api, "answerPermission").mockResolvedValue(undefined);
  renderAt(`/tasks/${base.id}`);
  const region = await card();
  fireEvent.click(region.getByRole("button", { name: "Negar com uma mensagem…" }));
  const result = await agent.act({
    steps: [
      { ref: "Mensagem para o agent", action: "setValue", args: ["use pnpm test"] },
      { ref: "Negar e enviar a mensagem", action: "press" },
    ],
  });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, "r1", { decision: "deny", message: "use pnpm test" }));

  await decision(4, { allow: false, by: "user", message: "use pnpm test" });
  expect(await screen.findByText("Você negou Bash")).toBeTruthy();
  expect(screen.getByText("use pnpm test")).toBeTruthy();
});

test("outra janela respondeu antes: o 409 vira um aviso calmo, sem erro", async () => {
  vi.spyOn(api, "answerPermission").mockRejectedValue(new ApiError("Este pedido de permissão já foi decidido ou não existe mais.", 409, "permission_not_open"));
  renderAt(`/tasks/${base.id}`);
  const region = await card();
  fireEvent.click(region.getByRole("button", { name: "Negar" }));
  expect(await region.findByText("Este pedido já foi respondido, talvez em outra janela.")).toBeTruthy();
  expect(region.queryByText(/Não deu para responder/)).toBeNull();
  expect((region.getByRole("button", { name: "Permitir uma vez" }) as HTMLButtonElement).disabled).toBe(true);
});

test.each([
  ["timeout", "Bash negado: o prazo para responder acabou"],
  ["cancelled", "Pedido de Bash cancelado pela CLI"],
  ["shutdown", "Pedido de Bash encerrado: a sessão do agent fechou"],
])("a decisão por %s vira a linha do histórico", async (by, text) => {
  setup({ ...base, waiting: null }, [...opened, { task_id: base.id, seq: 4, ts, type: "permission_decision", request_id: "r1", allow: false, by } as TaskEvent]);
  renderAt(`/tasks/${base.id}`);
  expect(await screen.findByText(text)).toBeTruthy();
  expect(screen.queryByRole("region", { name: "O agent quer usar Bash" })).toBeNull();
});

test("pedido sem decisão numa tarefa que já parou não oferece botões", async () => {
  setup({ ...base, status: "completed", waiting: null, finished_at: ts, summary: "ok" }, opened);
  renderAt(`/tasks/${base.id}`);
  expect(await screen.findByText("Pedido de Bash sem resposta registrada")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Permitir uma vez" })).toBeNull();
});

test("pedido sem decisão de um turno anterior não volta a ser respondível no turno seguinte", async () => {
  setup({ ...base, waiting: null }, [
    ...opened,
    { task_id: base.id, seq: 4, ts, type: "user_message", text: "e agora?" } as TaskEvent,
    { task_id: base.id, seq: 5, ts, type: "message", text: "Continuando." } as TaskEvent,
  ]);
  renderAt(`/tasks/${base.id}`);
  expect(await screen.findByText("Pedido de Bash sem resposta registrada")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Permitir uma vez" })).toBeNull();
});

test("o cartão manda uma resposta só: os botões travam enquanto ela está pendente", async () => {
  let resolve: () => void = () => {};
  const answer = vi.spyOn(api, "answerPermission").mockImplementation(() => new Promise<void>((r) => { resolve = r; }));
  renderAt(`/tasks/${base.id}`);
  const region = await card();
  fireEvent.click(region.getByRole("button", { name: "Permitir uma vez" }));
  fireEvent.click(region.getByRole("button", { name: "Negar" }));
  await waitFor(() => expect((region.getByRole("button", { name: "Negar" }) as HTMLButtonElement).disabled).toBe(true));
  expect(answer).toHaveBeenCalledTimes(1);
  expect(answer).toHaveBeenCalledWith(base.id, "r1", { decision: "allow" });
  await act(async () => resolve());
  expect(await region.findByText("Resposta enviada; esperando o agent receber.")).toBeTruthy();
  expect(region.queryByText(/talvez em outra janela/)).toBeNull();
});

test("o turno aberto pela CLI e o aviso do daemon aparecem na conversa", async () => {
  setup({ ...base, waiting: null }, [
    { type: "user_message", text: "suba o servidor" },
    { type: "notice", text: "Este turno rodou sem a sessão viva." },
    { type: "message", text: "Subi em segundo plano." },
    { type: "cli_turn", summary: "O servidor parou." },
    { type: "message", text: "O servidor caiu." },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts }) as TaskEvent));
  renderAt(`/tasks/${base.id}`);
  expect(await screen.findByText("Este turno rodou sem a sessão viva.", { exact: false })).toBeTruthy();
  const turn = screen.getByRole("button", { name: /O agent voltou a falar sozinho/ });
  fireEvent.click(turn);
  expect(await screen.findByText("O servidor parou.")).toBeTruthy();
});

test("o quadro mostra que a execução espera você", async () => {
  renderAt("/board?view=executions");
  expect((await screen.findAllByText("esperando você aprovar uma ferramenta")).length).toBeGreaterThan(0);
});

test("Perguntar fica entre Pode editar e Total, habilitado na tarefa do Claude Code", async () => {
  const idle: Task = { ...base, autonomy: "edit", status: "completed", waiting: null, finished_at: ts, summary: "ok" };
  setup(idle, opened.slice(0, 1));
  renderAt(`/tasks/${base.id}`);
  fireEvent.click(await screen.findByRole("combobox", { name: "Permissões da mensagem" }));
  const options = within((await screen.findByRole("option", { name: "Somente leitura" })).closest("[role=listbox]") as HTMLElement).getAllByRole("option");
  expect(options.map((o) => o.textContent)).toEqual([
    "Somente leitura",
    "Pode editar",
    expect.stringMatching(/^Perguntar/),
    expect.stringMatching(/^Autonomia total/),
  ]);
  expect(options[2].getAttribute("aria-disabled")).not.toBe("true");
});

test("na tarefa do Codex, Perguntar aparece desabilitado e diz por quê", async () => {
  const codex: Task = { ...base, agent: "codex", autonomy: "edit", status: "completed", waiting: null, finished_at: ts, summary: "ok" };
  setup(codex, opened.slice(0, 1));
  renderAt(`/tasks/${base.id}`);
  fireEvent.click(await screen.findByRole("combobox", { name: "Permissões da mensagem" }));
  const ask = await screen.findByRole("option", { name: "Perguntar. Só o Claude Code pergunta antes de usar ferramentas." });
  expect(ask.getAttribute("aria-disabled")).toBe("true");
});

test("com a sessão viva desligada no daemon, Perguntar diz que precisa dela", async () => {
  vi.spyOn(api, "system").mockResolvedValue(system({ live_sessions: 0 }));
  const idle: Task = { ...base, autonomy: "edit", status: "completed", waiting: null, finished_at: ts, summary: "ok" };
  setup(idle, opened.slice(0, 1));
  renderAt(`/tasks/${base.id}`);
  fireEvent.click(await screen.findByRole("combobox", { name: "Permissões da mensagem" }));
  const ask = await screen.findByRole("option", { name: /^Perguntar\. Precisa da sessão viva/ });
  expect(ask.getAttribute("aria-disabled")).toBe("true");
});

test("no Delegar, Perguntar fica desabilitado com o motivo escrito, e escolhido onde não vale vira aviso", async () => {
  await i18n.changeLanguage("pt-BR");
  const props = {
    agent: "claude_code" as const, onAgentChange: () => {}, catalogEnabled: false, model: null, effort: null,
    onModelChange: () => {}, onEffortChange: () => {}, onAutonomyChange: vi.fn(), account: null, onAccountChange: () => {},
  };
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const wrap = (node: React.ReactNode) => <QueryClientProvider client={queryClient}>{node}</QueryClientProvider>;
  const view = render(wrap(<AgentSection {...props} autonomy="edit" askBlocked="scheduled" />));
  const ask = await screen.findByRole("radio", { name: "Perguntar" });
  expect(ask.hasAttribute("data-disabled")).toBe(true);
  expect(screen.getByText("Perguntar indisponível: Uma tarefa agendada ou repetida roda sem ninguém para aprovar.")).toBeTruthy();

  view.rerender(wrap(<AgentSection {...props} autonomy="ask" askBlocked={null} />));
  expect(screen.getByRole("radio", { name: "Perguntar" }).hasAttribute("data-disabled")).toBe(false);
  expect(screen.getByText(/Pergunta antes de cada comando ou edição/)).toBeTruthy();

  view.rerender(wrap(<AgentSection {...props} agent="codex" autonomy="ask" askBlocked="agent" />));
  expect(screen.getByText("Só o Claude Code pergunta antes de usar ferramentas.")).toBeTruthy();
});
