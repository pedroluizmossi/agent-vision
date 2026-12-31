import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { toast } from "@ui-sdk/react/toast";
import { Notifications } from "@/components/Notifications";
import { api, type AgentInfo, type Preference, type PreferenceSuggestion, type Project, type SystemInfo, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = new Date().toISOString();
const project: Project = { id: "p1", name: "loja", path: "/dev/loja", created_at: ts };
const question = {
  number: 1, text: "Qual porta?", options: ["8080", "9090"], state: "open" as const, created_at: ts, rule: "Use sempre a porta 9090.",
};
const base: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "codex", prompt: "ajuste o servidor", cwd: "/dev/loja", autonomy: "full",
  status: "running", created_at: ts, started_at: ts, finished_at: null, exit_code: null, session_id: "s1", cost_usd: null,
  summary: null, retry_of: null, turns: 1,
};
const asking: Task = { ...base, questions: [question] };
const agents: AgentInfo[] = [{ kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true }];

let task: Task;
let events: TaskEvent[];
let rules: Preference[];
let suggestions: PreferenceSuggestion[];
let made: number;

const rule = (id: string, text: string, owner: Preference["owner"] = { kind: "project", id: "p1" }): Preference =>
  ({ id, text, owner, source: "user", created_at: ts });

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  task = base;
  events = [];
  rules = [];
  suggestions = [];
  made = 0;
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "approvals").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  vi.spyOn(api, "system").mockResolvedValue({ limits: { max_depth: 2, max_active: 3, max_tree_tasks: 10, max_running: null, live_sessions: 4, permission_timeout_secs: 1800 } } as SystemInfo);
  vi.spyOn(api, "tasks").mockImplementation(async () => [task]);
  vi.spyOn(api, "task").mockImplementation(async () => task);
  vi.spyOn(api, "taskTree").mockImplementation(async () => [task]);
  vi.spyOn(api, "events").mockImplementation(async () => events);
  vi.spyOn(api, "preferences").mockImplementation(async () => [...rules]);
  vi.spyOn(api, "ruleSuggestions").mockImplementation(async () => [...suggestions]);
  vi.spyOn(api, "addPreference").mockImplementation(async (input) => {
    const saved: Preference = { ...rule(`nova${++made}`, input.text, input.owner), ...(input.said ? { said: input.said } : {}), ...(input.task_id ? { task_id: input.task_id } : {}) };
    rules.push(saved);
    return saved;
  });
  vi.spyOn(api, "removePreference").mockImplementation(async (id) => { rules = rules.filter((r) => r.id !== id); });
  vi.spyOn(api, "editPreference").mockImplementation(async (id, input) => {
    rules = rules.map((r) => (r.id === id ? { ...r, text: input.text } : r));
    return rules.find((r) => r.id === id)!;
  });
});

afterEach(() => {
  act(() => void toast.dismiss());
  localStorage.clear();
  vi.unstubAllGlobals();
});

function renderAt(path = `/tasks/${base.id}`) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
      <Notifications />
    </QueryClientProvider>,
  );
}

const numbered = (list: object[]) => list.map((e, i) => ({ task_id: base.id, seq: i + 1, ts, ...e }) as TaskEvent);

async function write(text: string) {
  const field = screen.getByRole("textbox", { name: "Continuar a conversa" });
  fireEvent.input(field, { target: { value: text } });
  const send = () => screen.getByRole("button", { name: /^(Enviar ao agent|Enviar para este turno|Pôr na fila)/ }) as HTMLButtonElement;
  await waitFor(() => expect(send().disabled).toBe(false));
  fireEvent.click(send());
}

const card = async () => within(await screen.findByRole("region", { name: "Pergunta #1 do agent" }));

async function chooseProject(box: ReturnType<typeof within>) {
  fireEvent.click(box.getByRole("combobox", { name: "Onde" }));
  fireEvent.click(await screen.findByRole("option", { name: "só no loja" }));
}

test("Valer sempre guarda a regra com o dono escolhido antes de a resposta seguir, e o Desfazer esquece", async () => {
  task = asking;
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue(base);
  renderAt();
  const box = await card();
  expect(box.getByText("“Use sempre a porta 9090.”")).toBeTruthy();
  fireEvent.click(box.getByRole("checkbox", { name: /Valer sempre/ }));
  await chooseProject(box);
  fireEvent.click(box.getByRole("button", { name: /9090/ }));

  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 1, { option: "B" }));
  expect(api.addPreference).toHaveBeenCalledWith({ text: "Use sempre a porta 9090.", owner: { kind: "project", id: "p1" }, said: "9090", task_id: base.id });
  expect(vi.mocked(api.addPreference).mock.invocationCallOrder[0]!).toBeLessThan(answer.mock.invocationCallOrder[0]!);
  expect(await screen.findByText("Guardado. Vale só no loja.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(api.removePreference).toHaveBeenCalledWith("nova1"));
});

test("sem a caixa marcada, responder não guarda nada; sem projeto, só há em tudo", async () => {
  task = { ...asking, cwd: "/tmp/solta" };
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue(base);
  renderAt();
  const box = await card();
  fireEvent.click(box.getByRole("combobox", { name: "Onde" }));
  await screen.findByRole("option", { name: "em tudo" });
  expect(screen.queryByRole("option", { name: /só no/ })).toBeNull();
  fireEvent.click(screen.getByRole("option", { name: "em tudo" }));
  fireEvent.click(box.getByRole("button", { name: /8080/ }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 1, { option: "A" }));
  expect(api.addPreference).not.toHaveBeenCalled();
});

test("a falha ao guardar a regra avisa e a resposta segue", async () => {
  task = asking;
  vi.mocked(api.addPreference).mockRejectedValue(new Error("essa preferência já está na lista"));
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue(base);
  renderAt();
  const box = await card();
  fireEvent.click(box.getByRole("checkbox", { name: /Valer sempre/ }));
  fireEvent.click(box.getByRole("button", { name: /9090/ }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 1, { option: "B" }));
  expect(await screen.findByText("Não foi possível guardar a regra. A resposta segue assim mesmo.")).toBeTruthy();
  expect(screen.getByText("essa preferência já está na lista")).toBeTruthy();
});

test("a resposta escrita no campo da conversa leva a caixa marcada no cartão", async () => {
  task = asking;
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue(base);
  renderAt();
  const box = await card();
  fireEvent.click(box.getByRole("checkbox", { name: /Valer sempre/ }));
  await write("a 7000");
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 1, { text: "a 7000", enter_turn: true }));
  expect(api.addPreference).toHaveBeenCalledWith({ text: "Use sempre a porta 9090.", owner: { kind: "everywhere" }, said: "a 7000", task_id: base.id });
});

test("na caixa Aguardando você, a mesma caixa vai com a resposta", async () => {
  task = { ...asking, status: "completed", finished_at: ts };
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue(base);
  renderAt("/usage");
  fireEvent.click(await screen.findByRole("button", { name: "1 aguardando você" }));
  fireEvent.click(await screen.findByRole("checkbox", { name: /Valer sempre/ }));
  fireEvent.click(screen.getByRole("button", { name: /9090/ }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 1, { option: "B" }));
  expect(api.addPreference).toHaveBeenCalledTimes(1);
});

test("Lembrar disto abre o texto da mensagem, guarda e desfaz", async () => {
  events = numbered([
    { type: "user_message", text: "escreva as datas por extenso no recibo" },
    { type: "message", text: "Combinado." },
  ]);
  renderAt();
  const button = await screen.findByRole("button", { name: "Lembrar disto" });
  fireEvent.click(button);
  const field = screen.getByRole("textbox", { name: "O que lembrar" }) as HTMLTextAreaElement;
  expect(field.value).toBe("escreva as datas por extenso no recibo");
  expect(field.maxLength).toBe(300);
  fireEvent.change(field, { target: { value: "Escreva as datas por extenso." } });
  fireEvent.keyDown(field, { key: "Enter" });
  await waitFor(() => expect(api.addPreference).toHaveBeenCalledWith({
    text: "Escreva as datas por extenso.", owner: { kind: "project", id: "p1" }, said: "escreva as datas por extenso no recibo", task_id: base.id,
  }));
  const note = within(await screen.findByRole("region", { name: "Guardado no loja" }));
  expect(note.getByText("Escreva as datas por extenso.")).toBeTruthy();
  fireEvent.click(note.getByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(api.removePreference).toHaveBeenCalledWith("nova1"));
  expect(await screen.findByRole("button", { name: "Lembrar disto" })).toBeTruthy();
});

test("o texto longo é cortado em 300 caracteres, Esc fecha e a falha ao guardar fica à vista", async () => {
  events = numbered([{ type: "user_message", text: "a".repeat(400) }]);
  vi.mocked(api.addPreference).mockRejectedValue(new Error("a lista está cheia"));
  renderAt();
  fireEvent.click(await screen.findByRole("button", { name: "Lembrar disto" }));
  const field = screen.getByRole("textbox", { name: "O que lembrar" }) as HTMLTextAreaElement;
  expect(field.value).toHaveLength(300);
  fireEvent.keyDown(field, { key: "Escape" });
  expect(screen.queryByRole("textbox", { name: "O que lembrar" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Lembrar disto" }));
  fireEvent.click(screen.getByRole("button", { name: "Guardar" }));
  const form = screen.getByRole("textbox", { name: "O que lembrar" }).closest("form")!;
  expect((await within(form).findByRole("alert")).textContent).toBe("a lista está cheia");
  expect(screen.getByRole("textbox", { name: "O que lembrar" })).toBeTruthy();
  expect(vi.mocked(api.addPreference).mock.calls[0]![0].said).toHaveLength(200);
});

test("Lembrar disto não aparece no que o app escreveu nem no que veio de outro agent", async () => {
  events = numbered([
    { type: "user_message", text: 'Resposta à pergunta #1 ("Qual porta?"): B) 9090' },
    { type: "message", text: "Certo." },
    { type: "user_message", text: "A) Sim" },
    { type: "message", text: "Certo." },
    { type: "user_message", text: "[agent-vision] O usuário aprovou: criar o serviço." },
    { type: "message", text: "Certo." },
    { type: "user_message", text: "rode os testes", from: "99999999-2222-3333-4444-555555555555" },
  ]);
  renderAt();
  await screen.findByText("rode os testes");
  expect(screen.queryByRole("button", { name: "Lembrar disto" })).toBeNull();
});

test.each<[string, Partial<Task>]>([
  ["subtarefa", { parent_id: "99999999-2222-3333-4444-555555555555", root_id: "99999999-2222-3333-4444-555555555555" }],
  ["bot", { meta: { "bot.id": "b1" } }],
  ["agendamento", { meta: { "schedule.id": "s1" } }],
  ["workflow", { meta: { "workflow-run.id": "w1" } }],
  ["tarefa sugerida", { meta: { "suggested.task": "99999999-2222-3333-4444-555555555555" } }],
])("no primeiro pedido de %s não há Lembrar disto, e na mensagem do usuário há", async (_, origin) => {
  task = { ...base, ...origin };
  events = numbered([
    { type: "user_message", text: "ajuste o servidor" }, { type: "message", text: "Certo." }, { type: "user_message", text: "use a porta 9090" },
  ]);
  renderAt();
  await screen.findByText("ajuste o servidor", { selector: ".av-user-bubble" });
  await waitFor(() => expect(screen.getAllByRole("button", { name: "Lembrar disto" })).toHaveLength(1));
  const mine = screen.getByText("use a porta 9090", { selector: ".av-user-bubble" }).closest<HTMLElement>(".group")!;
  expect(within(mine).getByRole("button", { name: "Lembrar disto" })).toBeTruthy();
});

const remembered = {
  rules: [
    { id: "r1", text: "PR de tela leva imagens.", owner: { kind: "everywhere" as const } },
    { id: "r2", text: "Teste com o banco de exemplo.", owner: { kind: "project" as const, id: "p1" } },
  ],
  tasks: [{ id: "77777777-2222-3333-4444-555555555555", title: "Filtro de pedidos", outcome: "PR #12 mesclado", good: true }],
  decisions: [{ task_id: "88888888-2222-3333-4444-555555555555", about: "#45", question: "Manter a coluna?", answer: "Sim, por uma versão", at: ts }],
};

test("a linha Lembrou de começa fechada, abre por dono e esquece com Desfazer", async () => {
  task = { ...base, remembered };
  rules = [rule("r1", "PR de tela leva imagens.", { kind: "everywhere" }), rule("r2", "Teste com o banco de exemplo.")];
  events = numbered([{ type: "user_message", text: "oi" }, { type: "message", text: "Olá." }]);
  renderAt();
  const line = await screen.findByRole("button", { name: /Lembrou de 2 regras suas e 1 conversa/ });
  expect(screen.queryByText("PR de tela leva imagens.")).toBeNull();
  fireEvent.click(line);
  const everywhere = within(await screen.findByRole("list", { name: "Valem em tudo" }));
  expect(within(screen.getByRole("list", { name: "Só do loja" })).getByText("Teste com o banco de exemplo.")).toBeTruthy();
  const conversations = within(screen.getByRole("list", { name: "Últimas conversas, e como terminaram" }));
  expect(conversations.getByRole("link", { name: "Filtro de pedidos" }).getAttribute("href")).toContain("77777777");
  expect(conversations.getByText("PR #12 mesclado")).toBeTruthy();
  const decided = within(screen.getByRole("list", { name: "Já decidido em #45" }));
  expect(decided.getByRole("link", { name: "Manter a coluna?" })).toBeTruthy();
  expect(decided.getByText("Sim, por uma versão")).toBeTruthy();

  fireEvent.click(everywhere.getByRole("button", { name: "Esquecer: PR de tela leva imagens." }));
  await waitFor(() => expect(api.removePreference).toHaveBeenCalledWith("r1"));
  fireEvent.click(await everywhere.findByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(api.addPreference).toHaveBeenCalledWith({ text: "PR de tela leva imagens.", owner: { kind: "everywhere" }, said: undefined, task_id: undefined }));
  // O ✕ volta, agora para a regra refeita.
  fireEvent.click(await everywhere.findByRole("button", { name: "Esquecer: PR de tela leva imagens." }));
  await waitFor(() => expect(api.removePreference).toHaveBeenCalledTimes(2));
  expect(api.removePreference).toHaveBeenLastCalledWith("nova1");
});

test("sem nada lembrado não há linha", async () => {
  task = { ...base, remembered: { rules: [], tasks: [], decisions: [] } };
  events = numbered([{ type: "user_message", text: "oi" }]);
  renderAt();
  await screen.findByText("oi", { selector: ".av-user-bubble" });
  expect(screen.queryByText(/Lembrou de/)).toBeNull();
});

const suggest = (state: string) => numbered([
  { type: "user_message", text: "rode os testes" },
  { type: "tool_call", id: "c1", name: "mcp__agent_vision__rule_suggest", input: { text: "O relatório de vendas sai em PDF.", said: "pode ser em PDF mesmo" } },
  { type: "tool_result", id: "c1", output: JSON.stringify({ id: "s1", state }), is_error: false },
]);

const suggestion: PreferenceSuggestion = {
  id: "s1", text: "O relatório de vendas sai em PDF.", owner: { kind: "project", id: "p1" }, said: "pode ser em PDF mesmo", task_id: base.id, created_at: ts,
};

test("a sugestão vira uma linha com Guardar e Não, no lugar da chamada", async () => {
  events = suggest("suggested");
  suggestions = [suggestion];
  vi.spyOn(api, "acceptRule").mockImplementation(async (id) => {
    const made = rule(id, suggestion.text);
    rules.push(made);
    suggestions = [];
    return made;
  });
  renderAt();
  const note = within(await screen.findByRole("region", { name: "Regra sugerida" }));
  expect(await note.findByText("Você disse “pode ser em PDF mesmo”.")).toBeTruthy();
  expect(screen.queryByText(/rule_suggest/i)).toBeNull();
  fireEvent.click(await note.findByRole("button", { name: "Guardar no loja" }));
  await waitFor(() => expect(api.acceptRule).toHaveBeenCalledWith("s1", { text: undefined, owner: undefined }));
  expect(await screen.findByRole("region", { name: "Guardado no loja" })).toBeTruthy();
});

test("Não descarta a sugestão, e a linha fica apagada sem botões", async () => {
  events = suggest("suggested");
  suggestions = [suggestion];
  vi.spyOn(api, "dismissRule").mockImplementation(async () => { suggestions = []; });
  renderAt();
  fireEvent.click(await screen.findByRole("button", { name: "Não" }));
  await waitFor(() => expect(api.dismissRule).toHaveBeenCalledWith("s1"));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Não" })).toBeNull());
  const note = within(screen.getByRole("region", { name: "Regra sugerida" }));
  expect(note.getByText("O relatório de vendas sai em PDF.")).toBeTruthy();
  expect(note.queryByRole("button")).toBeNull();
});

test("a regra já guardada tem Editar e Desfazer", async () => {
  events = suggest("saved");
  rules = [rule("s1", "O relatório de vendas sai em PDF.")];
  renderAt();
  const note = await screen.findByRole("region", { name: "Guardado no loja" });
  fireEvent.click(within(note).getByRole("button", { name: "Editar" }));
  const field = screen.getByRole("textbox", { name: "O que lembrar" });
  fireEvent.change(field, { target: { value: "Todo relatório sai em PDF." } });
  fireEvent.keyDown(field, { key: "Enter" });
  await waitFor(() => expect(api.editPreference).toHaveBeenCalledWith("s1", { text: "Todo relatório sai em PDF.", owner: undefined }));
  const after = await screen.findByRole("region", { name: "Guardado no loja" });
  fireEvent.click(within(after).getByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(api.removePreference).toHaveBeenCalledWith("s1"));
  const gone = within(await screen.findByRole("region", { name: "Regra sugerida" }));
  expect(gone.getByText("O relatório de vendas sai em PDF.")).toBeTruthy();
  expect(gone.queryByRole("button")).toBeNull();
});
