import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { toast } from "@ui-sdk/react/toast";
import { api, type AssistantAction, type Preset, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const chat: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", prompt: "cadastra a loja", cwd: "/dados/assistant",
  role: "Assistente", model: null, autonomy: "read_only", isolated: false, status: "completed", chat: true,
  created_at: "2026-12-14T00:00:00Z", started_at: "2026-12-14T00:00:00Z", finished_at: "2026-12-14T00:00:05Z",
  exit_code: 0, session_id: "s1", cost_usd: null, summary: "Pedi a sua aprovação.", retry_of: null, turns: 1,
  meta: { "assistant.role": "conversation" },
};

const action: AssistantAction = {
  id: "aaaaaaaa-0000-0000-0000-000000000001", task_id: chat.id, tool: "project_add",
  summary: "Cadastrar o projeto Loja em /home/dev/loja", arguments: { path: "/home/dev/loja", name: "Loja" },
  state: "pending", guarded: false, reason: "o nível do assistente é perguntar", created_at: "2026-12-14T00:00:04Z",
};

const preset = { id: "preset-assistente", name: "Assistente", agent: "claude_code", model: null, autonomy: "read_only" } as unknown as Preset;

class FakeSocket {
  onopen: (() => void) | null = null;
  constructor() { queueMicrotask(() => this.onopen?.()); }
  close() {}
}

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "tasks").mockResolvedValue([chat]);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "assistant").mockResolvedValue({ level: "full", actions_per_hour: 30 });
});

afterEach(() => vi.unstubAllGlobals());

function renderApp(route: string) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [route] }));
  render(<QueryClientProvider client={queryClient}><RouterProvider router={router} /></QueryClientProvider>);
}

test("sem projeto, o novo chat abre com o assistente e avisa o que o nível total libera", async () => {
  const open = vi.spyOn(api, "openAssistant").mockResolvedValue({ preset, cwd: "/dados/assistant", settings: { level: "full", actions_per_hour: 30 } });
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  renderApp("/chat");
  const form = within(await screen.findByRole("form", { name: "Novo chat" }));
  // Sem nenhum projeto cadastrado, a pasta já é o assistente, e não há autonomia a escolher.
  expect(await form.findByText(/delega tarefas sem perguntar/)).toBeTruthy();
  expect(form.getByRole("combobox", { name: "Onde o chat roda" }).textContent).toContain("Assistente (sem projeto)");

  fireEvent.input(form.getByRole("textbox", { name: "Mensagem" }), { target: { value: "cadastra a loja" } });
  fireEvent.click(form.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(open).toHaveBeenCalledWith({ agent: "claude_code", model: null });
  // A conversa nasce como um chat na pasta do assistente, com o preset e a marca que só o token mestre grava.
  expect(submit.mock.calls[0][0]).toMatchObject({
    agent: "claude_code", prompt: "cadastra a loja", cwd: "/dados/assistant", autonomy: "read_only", chat: true,
    preset_id: "preset-assistente",
  });
  // Sem escolher um nível ali, a conversa segue o das Configurações.
  expect(submit.mock.calls[0][0].meta).toEqual({ "assistant.role": "conversation" });
});

/** Uma opção de um menu da linha embaixo do campo. */
async function choose(menu: string, option: string) {
  fireEvent.click(await screen.findByRole("combobox", { name: menu }));
  fireEvent.click(await screen.findByRole("option", { name: option }));
}

test("com o assistente escolhido, o chat novo é dele: saúde, sugestões e conversas", async () => {
  const project = { id: "p1", name: "Loja", path: "/home/dev/loja", created_at: "2026-12-14T00:00:00Z" };
  const ofProject: Task = { ...chat, id: "22222222-2222-3333-4444-555555555555", prompt: "corrige o frete", cwd: project.path, meta: {} };
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "tasks").mockResolvedValue([ofProject, chat]);
  vi.spyOn(api, "system").mockResolvedValue({ version: "0.45.0" } as never);
  vi.spyOn(api, "health").mockResolvedValue({ ok: true, version: "0.45.0", uptime_secs: 60, db_bytes: 1, subscribers: 1, bus_lagged: 0, unknown_lines: 0, tasks: { running: 0, queued: 0, processes: 0 } } as never);
  vi.spyOn(api, "problems").mockResolvedValue({ checked_at: "2026-12-31T00:00:00Z",
    problems: [{ kind: "cli_login", id: "cli_login.codex", severity: "warning", text: "", remedies: [], agent: "codex", name: "Codex" } as never] });
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  renderApp("/chat");
  const recent = async () => within(await screen.findByRole("region", { name: "Conversas recentes" })).getAllByRole("link").map((link) => link.textContent);
  expect(await screen.findByRole("heading", { name: "Em que vamos trabalhar?" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Planejar com agents" })).toBeTruthy();
  await waitFor(async () => expect(await recent()).toHaveLength(2));

  await choose("Onde o chat roda", "Assistente (sem projeto)");
  expect(await screen.findByRole("heading", { name: "Peça ao Assistente" })).toBeTruthy();
  // Planejar com agents e revisar mudanças locais pedem um projeto: não aparecem.
  expect(screen.queryByRole("button", { name: "Planejar com agents" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Revise mudanças locais" })).toBeNull();
  const titles = await recent();
  expect(titles).toHaveLength(1);
  expect(titles[0]).toContain("cadastra a loja");

  // A sugestão e o aviso só preenchem o campo: quem envia é o usuário.
  const field = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Mensagem" });
  expect(field.placeholder).toBe("Pergunte ou peça algo…");
  fireEvent.click(screen.getByRole("button", { name: "O que espera por mim" }));
  expect(field.value).toBe("O que está rodando e o que espera por mim?");
  const health = within(await screen.findByRole("region", { name: "O que pede atenção" }));
  fireEvent.click(health.getByRole("button", { name: "Perguntar ao assistente" }));
  expect(field.value).toMatch(/^Apareceu este aviso: “Codex está sem login”/);
  expect(submit).not.toHaveBeenCalled();

  await choose("Onde o chat roda", "Loja");
  expect(await screen.findByRole("heading", { name: "Em que vamos trabalhar?" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Revise mudanças locais" })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "O que pede atenção" })).toBeNull();
});

test("o nível escolhido no chat novo vale só para a conversa que nasce dali", async () => {
  vi.spyOn(api, "openAssistant").mockResolvedValue({ preset, cwd: "/dados/assistant", settings: { level: "full", actions_per_hour: 30 } });
  const setDefault = vi.spyOn(api, "setAssistantLevel");
  const submit = vi.spyOn(api, "submit").mockResolvedValue(chat);
  renderApp("/chat");
  expect((await screen.findByRole("combobox", { name: "Nível do assistente nesta conversa" })).textContent).toContain("Total");
  await choose("Nível do assistente nesta conversa", "Perguntar");
  expect(await screen.findByText("O assistente pede a sua aprovação antes de cada mudança.")).toBeTruthy();
  fireEvent.input(screen.getByRole("textbox", { name: "Mensagem" }), { target: { value: "cadastra a loja" } });
  fireEvent.click(screen.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalled());
  expect(submit.mock.calls[0][0].meta).toEqual({ "assistant.role": "conversation", "assistant.level": "ask" });
  expect(setDefault).not.toHaveBeenCalled();
});

test("na conversa do assistente quem manda é o nível: não há permissão da mensagem para escolher", async () => {
  vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(chat);
  renderApp(`/chat/${chat.id}`);
  const field = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" });
  expect(await screen.findByRole("combobox", { name: "Nível do assistente nesta conversa" })).toBeTruthy();
  // Nem como texto: a autonomia da tarefa é a do último turno, e o nível pode ter mudado depois dele.
  expect(within(field.closest("form")!).queryByText(/Somente leitura/)).toBeNull();
  // O atalho que troca a permissão também não vale aqui: iria na mensagem uma escolha que o daemon ignora.
  await waitFor(() => expect(field.disabled).toBe(false));
  field.focus();
  fireEvent.keyDown(field, { key: "m", code: "KeyM", altKey: true });
  fireEvent.input(field, { target: { value: "e agora?" } });
  fireEvent.click(screen.getByRole("button", { name: "Enviar ao agent" }));
  await waitFor(() => expect(send).toHaveBeenCalled());
  expect(JSON.stringify(send.mock.calls[0])).not.toContain("autonomy");
  cleanup();

  // Numa conversa de projeto ela continua lá.
  vi.spyOn(api, "task").mockResolvedValue({ ...chat, meta: {} });
  vi.spyOn(api, "tasks").mockResolvedValue([{ ...chat, meta: {} }]);
  renderApp(`/chat/${chat.id}`);
  expect(await screen.findByRole("combobox", { name: "Permissões da mensagem" })).toBeTruthy();
});

test("o pedido pendente aparece na conversa e aprovar manda a resposta ao daemon", async () => {
  const done: AssistantAction = { ...action, state: "done", decided_by: "user", decided_at: "2026-12-14T00:01:00Z", result: "{}" };
  const earlier: AssistantAction = { ...action, id: "aaaaaaaa-0000-0000-0000-000000000002", state: "done", decided_by: "level",
    summary: "Delegar em App (Codex, edit): Corrija o login", reason: undefined };
  // A caixa do cabeçalho lê a mesma lista: ela só muda quando o pedido é respondido.
  let current = action;
  const list = vi.spyOn(api, "assistantActions").mockImplementation(async () => [earlier, current]);
  const decide = vi.spyOn(api, "decideAssistantAction").mockImplementation(async () => (current = done));
  renderApp(`/chat/${chat.id}`);

  const requests = within(await screen.findByRole("region", { name: "Mudanças do assistente" }));
  const pending = within(await requests.findByRole("list", { name: "Pedidos esperando você" }));
  expect(pending.getByText("Cadastrar o projeto Loja em /home/dev/loja")).toBeTruthy();
  expect(pending.getByText("Por que pergunta: o nível do assistente é perguntar")).toBeTruthy();
  expect(requests.getByText("1 pedido esperando você")).toBeTruthy();
  // Sem plano na conversa, não há atalho para a central.
  expect(requests.queryByRole("link", { name: "Central de orquestração" })).toBeNull();
  // O nível e o que já foi feito ficam na linha embaixo do campo, e não junto dos pedidos.
  expect(requests.queryByRole("combobox", { name: "Nível do assistente nesta conversa" })).toBeNull();
  expect(requests.queryByRole("button", { name: /Histórico/ })).toBeNull();
  expect(screen.getByRole("combobox", { name: "Nível do assistente nesta conversa" }).textContent).toContain("Padrão (Total)");
  const field = screen.getByRole("textbox", { name: "Continuar a conversa" });
  expect(screen.getByRole("region", { name: "Mudanças do assistente" }).compareDocumentPosition(field) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(screen.getByRole("button", { name: "1 mudança" })).toBeTruthy();

  fireEvent.click(pending.getByRole("button", { name: "Aprovar: Cadastrar o projeto Loja em /home/dev/loja" }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(chat.id, action.id, true));
  // Respondido, a área de cima some e ele fica na lista da linha de baixo, ao lado do que executou sem perguntar.
  await waitFor(() => expect(screen.queryByRole("region", { name: "Mudanças do assistente" })).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "2 mudanças" }));
  const history = within(await screen.findByRole("list", { name: "Mudanças já respondidas" }));
  expect(history.getByText("aprovado")).toBeTruthy();
  expect(history.getByText("feito")).toBeTruthy();
  expect(list).toHaveBeenCalledWith(chat.id);
});

test("sem nada esperando, a área some e o nível se troca embaixo do campo", async () => {
  vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  let current = chat;
  vi.spyOn(api, "task").mockImplementation(async () => current);
  vi.spyOn(api, "tasks").mockImplementation(async () => [current]);
  let save = () => {};
  const level = vi.spyOn(api, "setAssistantConversationLevel").mockImplementation(() => new Promise((resolve) => {
    save = () => resolve((current = { ...chat, meta: { ...chat.meta, "assistant.level": "ask" } }));
  }));
  renderApp(`/chat/${chat.id}`);
  const select = await screen.findByRole<HTMLButtonElement>("combobox", { name: "Nível do assistente nesta conversa" });
  await waitFor(() => expect(select.textContent).toContain("Padrão (Total)"));
  const field = screen.getByRole("textbox", { name: "Continuar a conversa" });
  expect(field.compareDocumentPosition(select) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Mudanças do assistente" })).toBeNull();
  // Sem mudança respondida não há o que listar.
  expect(screen.queryByRole("button", { name: /mudança/ })).toBeNull();

  fireEvent.click(select);
  for (const name of ["Padrão (Total)", "Total", "Perguntar"]) expect(await screen.findByRole("option", { name })).toBeTruthy();
  fireEvent.click(screen.getByRole("option", { name: "Perguntar" }));
  await waitFor(() => expect(level).toHaveBeenCalledWith(chat.id, "ask"));
  await waitFor(() => expect(select.disabled).toBe(true));
  save();
  await waitFor(() => expect(select.disabled).toBe(false));
  await waitFor(() => expect(select.textContent).toContain("Perguntar"));

  const failed = vi.spyOn(toast, "error");
  level.mockRejectedValue(new Error("sem rede"));
  await choose("Nível do assistente nesta conversa", "Total");
  await waitFor(() => expect(failed).toHaveBeenCalledWith("Não deu para mudar o nível", { description: "sem rede" }));
  expect(select.textContent).toContain("Perguntar");
});

test("a lista de mudanças abre pelo teclado, mostra a que falhou, e o Escape fecha sem parar o turno", async () => {
  const running: Task = { ...chat, status: "running", finished_at: null };
  vi.spyOn(api, "task").mockResolvedValue(running);
  vi.spyOn(api, "tasks").mockResolvedValue([running]);
  const cancel = vi.spyOn(api, "cancel");
  vi.spyOn(api, "assistantActions").mockResolvedValue([
    { ...action, state: "done", decided_by: "level", summary: "Delegar em App: Corrija o login" },
    { ...action, id: "aaaaaaaa-0000-0000-0000-000000000002", state: "failed", summary: "Mandar mensagem à conversa do site", result: "a tarefa não existe" },
  ]);
  renderApp(`/chat/${chat.id}`);
  const trigger = await screen.findByRole("button", { name: "2 mudanças" });
  // O Enter num botão chega como um clique sem ponteiro (`detail` 0).
  trigger.focus();
  fireEvent.click(trigger, { detail: 0 });
  const list = await screen.findByRole("list", { name: "Mudanças já respondidas" });
  expect(within(list).getAllByRole("listitem").map((li) => li.textContent)).toEqual([
    "falhouMandar mensagem à conversa do site", "feitoDelegar em App: Corrija o login"]);
  // Com o foco na lista, as setas a rolam.
  await waitFor(() => expect(document.activeElement).toBe(list));
  fireEvent.keyDown(list, { key: "Escape", code: "Escape" });
  await waitFor(() => expect(screen.queryByRole("list", { name: "Mudanças já respondidas" })).toBeNull());
  expect(document.activeElement).toBe(trigger);
  expect(cancel).not.toHaveBeenCalled();
});

test("uma conversa comum não mostra os pedidos do assistente", async () => {
  vi.spyOn(api, "task").mockResolvedValue({ ...chat, meta: {} });
  vi.spyOn(api, "tasks").mockResolvedValue([{ ...chat, meta: {} }]);
  const list = vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  renderApp(`/chat/${chat.id}`);
  await screen.findByRole("textbox", { name: "Continuar a conversa" });
  expect(screen.queryByRole("region", { name: "Mudanças do assistente" })).toBeNull();
  expect(list).not.toHaveBeenCalled();
});

test("a execução de um bot mostra só o que ela pediu, com o motivo do bot e sem nível", async () => {
  const run: Task = { ...chat, chat: false, cwd: "/home/dev/loja", autonomy: "full", title: "Cuida do CI: loja#12",
    meta: { "bot.id": "b1", "bot.name": "Cuida do CI", "bot.source": "checks_failed" } };
  vi.spyOn(api, "task").mockResolvedValue(run);
  vi.spyOn(api, "tasks").mockResolvedValue([run]);
  let asked: AssistantAction[] = [];
  vi.spyOn(api, "assistantActions").mockImplementation(async () => asked);
  const decide = vi.spyOn(api, "decideAssistantAction").mockResolvedValue({ ...action, state: "done", decided_by: "user" });
  renderApp(`/chat/${run.id}`);
  await screen.findByRole("textbox", { name: "Continuar a conversa" });
  await waitFor(() => expect(api.assistantActions).toHaveBeenCalledWith(run.id));
  // Sem pedido, a conversa do bot é uma conversa comum.
  expect(screen.queryByRole("region", { name: "Pedidos do bot" })).toBeNull();
  cleanup();

  asked = [{ ...action, task_id: run.id, tool: "worktree_merge", guarded: true, summary: "Mesclar o trabalho de loja#12", reason: "Os testes passaram." }];
  renderApp(`/chat/${run.id}`);
  const requests = within(await screen.findByRole("region", { name: "Pedidos do bot" }));
  expect(requests.getByText("Motivo: Os testes passaram.")).toBeTruthy();
  expect(requests.queryByText(/em qualquer nível/)).toBeNull();
  expect(requests.queryByRole("combobox", { name: "Nível do assistente nesta conversa" })).toBeNull();
  fireEvent.click(requests.getByRole("button", { name: "Aprovar: Mesclar o trabalho de loja#12" }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(run.id, action.id, true));
});

test("o que não tem volta aparece marcado como pedido que sempre precisa do clique", async () => {
  const remove: AssistantAction = { ...action, id: "aaaaaaaa-0000-0000-0000-000000000003", tool: "project_remove", guarded: true,
    summary: "Remover do cadastro o projeto Loja (/home/dev/loja)", reason: "leva junto os serviços e as configurações do projeto" };
  vi.spyOn(api, "assistantActions").mockResolvedValue([remove]);
  const decide = vi.spyOn(api, "decideAssistantAction").mockResolvedValue({ ...remove, state: "denied", decided_by: "user" });
  renderApp(`/chat/${chat.id}`);
  const pending = within(await screen.findByRole("list", { name: "Pedidos esperando você" }));
  const warning = pending.getByText("Sempre pede o seu clique, em qualquer nível");
  expect(warning.classList.contains("text-cancelled")).toBe(true);
  const approve = pending.getByRole("button", { name: `Aprovar: ${remove.summary}` });
  expect(approve.classList.contains("bg-primary")).toBe(true);
  expect(approve.classList.contains("text-primary-fg")).toBe(true);
  expect(pending.getByText("Por que pergunta: leva junto os serviços e as configurações do projeto")).toBeTruthy();
  fireEvent.click(pending.getByRole("button", { name: "Recusar: Remover do cadastro o projeto Loja (/home/dev/loja)" }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(chat.id, remove.id, false));
});

test("@assistente numa conversa comum chama o assistente, e os pedidos dele aparecem ali", async () => {
  const plain: Task = { ...chat, meta: {}, cwd: "/home/dev/loja" };
  vi.spyOn(api, "task").mockResolvedValue(plain);
  vi.spyOn(api, "tasks").mockResolvedValue([plain]);
  const helper: Task = { ...chat, id: "99999999-2222-3333-4444-555555555555", parent_id: plain.id, meta: { "assistant.role": "scoped" } };
  const ask = vi.spyOn(api, "askAssistant").mockResolvedValue(helper);
  const cited = { type: "reference", kind: "item", label: "#7 Login", text: "Estado: open" };
  localStorage.setItem("av.workspace", JSON.stringify({ v: 1, items: { [plain.id]: { parts: [{ kind: "part", part: cited }], touched: 1 } } }));
  const send = vi.spyOn(api, "sendMessage");
  renderApp(`/chat/${plain.id}`);
  const field = await screen.findByRole("textbox", { name: "Continuar a conversa" });
  fireEvent.input(field, { target: { value: "@assistente delegue a correção do login" } });
  expect(await screen.findByText(/age só no projeto desta conversa/)).toBeTruthy();
  fireEvent.submit(field.closest("form")!);
  await waitFor(() => expect(ask).toHaveBeenCalledWith(plain.id, "delegue a correção do login", [cited]));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Ver prévia de #7 Login" })).toBeNull());
  expect(send).not.toHaveBeenCalled();
});

test("a conversa que chamou o assistente mostra os pedidos dele e responde na conversa do pedido", async () => {
  const asked: Task = { ...chat, meta: { "assistant.asked": "1" }, cwd: "/home/dev/loja" };
  vi.spyOn(api, "task").mockResolvedValue(asked);
  vi.spyOn(api, "tasks").mockResolvedValue([asked]);
  const helperId = "99999999-2222-3333-4444-555555555555";
  const outside: AssistantAction = { ...action, task_id: helperId, tool: "task_delegate",
    summary: "Delegar em Site (Codex, edit): Mude o site", reason: "fica fora do projeto da conversa que chamou o assistente" };
  vi.spyOn(api, "assistantActions").mockResolvedValue([outside, { ...outside, id: "aaaaaaaa-0000-0000-0000-000000000002", state: "failed", summary: "Delegar em Outro" }]);
  const decide = vi.spyOn(api, "decideAssistantAction").mockResolvedValue({ ...outside, state: "done", decided_by: "user" });
  renderApp(`/chat/${asked.id}`);
  const requests = within(await screen.findByRole("region", { name: "Mudanças do assistente" }));
  expect(await requests.findByText("Por que pergunta: fica fora do projeto da conversa que chamou o assistente")).toBeTruthy();
  // O nível é da conversa do assistente: aqui não há o seletor, e o histórico continua junto dos pedidos.
  expect(screen.queryByRole("combobox", { name: "Nível do assistente nesta conversa" })).toBeNull();
  expect(screen.queryByRole("button", { name: "1 mudança" })).toBeNull();
  fireEvent.click(requests.getByRole("button", { name: "Histórico (1 mudança)" }));
  expect((await requests.findByRole("list", { name: "Mudanças já respondidas" })).textContent).toBe("falhouDelegar em Outro");
  fireEvent.click(requests.getByRole("button", { name: "Aprovar: Delegar em Site (Codex, edit): Mude o site" }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(helperId, outside.id, true));
});

test("a prévia do plano mostra critérios e dependências antes de decidir", async () => {
  const proposal = { ...action, tool: "task_delegate", summary: "Criar e coordenar Login", arguments: {
    agent_label: "Tech lead", autonomy: "full", isolated: true, max_active: 4,
    supervision: { retries: 1, corrections: 2, timeout: 45, fallback: { name: "Revisor" } },
    new_plan: true, prompt: "Implemente o login", referenced: [], plan: [
      { id: "a", kind: "feature", title: "Login", criteria: ["Sessão válida"], dependencies: [] },
      { id: "b", kind: "task", title: "API", parent_id: "a", criteria: ["Aceita credenciais"], dependencies: [] },
      { id: "c", kind: "task", title: "Tela", parent_id: "a", criteria: ["Mostra erros"], dependencies: ["b"], review_required: true },
    ],
  } };
  vi.spyOn(api, "assistantActions").mockResolvedValue([proposal]);
  const decide = vi.spyOn(api, "decideAssistantAction").mockResolvedValue({ ...proposal, state: "denied" });
  renderApp(`/chat/${chat.id}`);
  const preview = within(await screen.findByRole("region", { name: "Prévia do plano" }));
  const requests = within(screen.getByRole("region", { name: "Mudanças do assistente" }));
  expect(requests.getByRole("link", { name: "Central de orquestração" })).toBeTruthy();
  expect(preview.getByText(/Repetições por item 1.*Correções 2.*Revisor/)).toBeTruthy();
  expect(preview.getByText(/Custos sem medição são desconhecidos/)).toBeTruthy();
  expect(preview.getByText("Depende de API")).toBeTruthy();
  expect(preview.getByText("Mostra erros")).toBeTruthy();
  expect(preview.getByText("Exige revisão humana")).toBeTruthy();
  expect(preview.getByText(/Worktree isolada/)).toBeTruthy();
  expect(decide).not.toHaveBeenCalled();
  const approve = screen.getByRole("button", { name: "Aprovar: Criar e coordenar Login" });
  const deny = screen.getByRole("button", { name: "Recusar: Criar e coordenar Login" });
  // Com o SVG como único elemento filho, o ui-sdk reserva largura só para o ícone.
  expect(approve.querySelector(":scope > span")?.textContent).toBe("Aprovar");
  expect(deny.querySelector(":scope > span")?.textContent).toBe("Recusar");
  fireEvent.click(deny);
  await waitFor(() => expect(decide).toHaveBeenCalledWith(chat.id, proposal.id, false));
});

test("editar um item da proposta manda só ele, marca o que mudou e aprova a versão da tela", async () => {
  const base = { project_id: "p", kind: "task" as const, description: "", status: "open" as const, execution_id: null, note: null,
    evidence: [], accepted_at: null, revision: 1, review_required: false, integration_required: false };
  const plan = [
    { ...base, id: "a", kind: "feature", title: "Login", parent_id: null, criteria: ["Sessão válida"], dependencies: [] },
    { ...base, id: "b", title: "API", parent_id: "a", criteria: ["Aceita credenciais"], dependencies: [] },
    { ...base, id: "c", title: "Tela", parent_id: "a", criteria: ["Mostra erros"], dependencies: ["b"] },
  ];
  const args = { agent_label: "Tech lead", autonomy: "full", isolated: true, max_active: 4, new_plan: true, prompt: "Implemente", referenced: [], plan };
  let current: AssistantAction = { ...action, tool: "task_delegate", summary: "Criar e coordenar Login", arguments: args };
  vi.spyOn(api, "assistantActions").mockImplementation(async () => [current]);
  const edit = vi.spyOn(api, "editPlanProposal").mockImplementation(async (_task, _action, id, { version, ...fields }) => {
    const { title, description, criteria, dependencies, review_required, integration_required, parent_id } = plan[2];
    const restored = fields.title === title;
    current = { ...current, arguments: { ...args, version: version + 1,
      plan: plan.map((item) => (item.id === id ? { ...item, ...fields } : item)),
      edited: restored ? {} : { c: { title, description, criteria, dependencies, review_required, integration_required, parent_id } } } };
    return current;
  });
  const decide = vi.spyOn(api, "decideAssistantAction").mockResolvedValue({ ...current, state: "done" });
  renderApp(`/chat/${chat.id}`);
  const preview = within(await screen.findByRole("region", { name: "Prévia do plano" }));
  expect(preview.getAllByRole("button", { name: /^Editar: / })).toHaveLength(3);
  // Salvar o item não pode enviar o que está escrito no campo da conversa, que é o formulário em volta do cartão.
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(chat);
  const field = screen.getByRole("textbox", { name: "Continuar a conversa" });
  fireEvent.input(field, { target: { value: "rascunho" } });
  fireEvent.click(preview.getByRole("button", { name: "Editar: Tela" }));
  const box = await screen.findByRole("dialog");
  expect(box.parentElement!.closest("form")).toBeNull();
  const dialog = within(box);
  fireEvent.input(dialog.getByRole("textbox", { name: "Título" }), { target: { value: "Tela com captcha" } });
  fireEvent.input(dialog.getByRole("textbox", { name: "Critérios de aceite" }), { target: { value: "Mostra erros\nBloqueia robôs\n" } });
  fireEvent.click(dialog.getByRole("button", { name: "Salvar item de trabalho" }));
  await waitFor(() => expect(edit).toHaveBeenCalledWith(chat.id, action.id, "c", {
    version: 0, title: "Tela com captcha", description: "", criteria: ["Mostra erros", "Bloqueia robôs"], dependencies: ["b"],
    review_required: false, integration_required: false,
  }));
  expect(await preview.findByText("Editado")).toBeTruthy();
  expect(send).not.toHaveBeenCalled();
  expect(preview.getByText("Bloqueia robôs")).toBeTruthy();
  fireEvent.click(preview.getByRole("button", { name: "O que o agent tinha proposto" }));
  expect(await preview.findByText("Tela")).toBeTruthy();
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Aprovar: Criar e coordenar Login" }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(chat.id, action.id, true, 1));
  // Restaurar manda os campos originais, com a versão atual.
  fireEvent.click(await preview.findByRole("button", { name: "Restaurar o original: Tela com captcha" }));
  await waitFor(() => expect(edit).toHaveBeenLastCalledWith(chat.id, action.id, "c", expect.objectContaining({ version: 1, title: "Tela" })));
  await waitFor(() => expect(preview.queryByText("Editado")).toBeNull());
});

test("aceita itens da proposta e pede no chat a revisão só dos demais", async () => {
  const base = { project_id: "p", kind: "task" as const, description: "", status: "open" as const, execution_id: null, note: null,
    evidence: [], accepted_at: null, revision: 1, review_required: false, integration_required: false };
  const plan = [
    { ...base, id: "a", kind: "feature", title: "Login", parent_id: null, criteria: ["Sessão válida"], dependencies: [] },
    { ...base, id: "b", title: "API", parent_id: "a", criteria: ["Aceita credenciais"], dependencies: [] },
    { ...base, id: "c", title: "Tela", parent_id: "a", criteria: ["Mostra erros"], dependencies: ["b"] },
    { ...base, id: "d", title: "Captcha", parent_id: "a", criteria: ["Bloqueia robôs"], dependencies: [] },
  ];
  // A proposta como fica depois de uma revisão: "Tela" mudou, "Captcha" é novo e "Banco" saiu.
  let current: AssistantAction = { ...action, tool: "task_delegate", summary: "Criar e coordenar Login", arguments: {
    agent_label: "Tech lead", autonomy: "full", isolated: true, max_active: 4, new_plan: true, prompt: "Implemente", referenced: [], plan,
    version: 1, accepted: ["a"], revised: { c: { ...plan[2], title: "Tela antiga" }, d: null }, removed: ["Banco"],
  } };
  vi.spyOn(api, "assistantActions").mockImplementation(async () => [current]);
  const accept = vi.spyOn(api, "acceptPlanItem").mockImplementation(async (_task, _action, item, _version, on) => {
    const args = current.arguments as { accepted: string[] };
    current = { ...current, arguments: { ...args, accepted: on ? [...args.accepted, item] : args.accepted.filter((id) => id !== item) } };
    return current;
  });
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(chat);
  const decide = vi.spyOn(api, "decideAssistantAction");
  renderApp(`/chat/${chat.id}`);
  const preview = within(await screen.findByRole("region", { name: "Prévia do plano" }));
  expect(preview.getByText("Revisado")).toBeTruthy();
  expect(preview.getByText("Novo")).toBeTruthy();
  expect(preview.getByText("Retirados na revisão: Banco")).toBeTruthy();
  fireEvent.click(preview.getByRole("button", { name: "Antes da última revisão" }));
  expect(await preview.findByText("Tela antiga")).toBeTruthy();
  // Só o texto que o usuário editou volta ao original.
  expect(preview.queryByRole("button", { name: /Restaurar/ })).toBeNull();

  expect(screen.getByText("1 de 4 itens aceitos")).toBeTruthy();
  fireEvent.click(preview.getByRole("button", { name: "Aceitar: API" }));
  await waitFor(() => expect(accept).toHaveBeenCalledWith(chat.id, action.id, "b", 1, true));
  await waitFor(() => expect(preview.getByRole("button", { name: "Aceitar: API" }).getAttribute("aria-pressed")).toBe("true"));
  expect(await screen.findByText("2 de 4 itens aceitos")).toBeTruthy();
  // Com parte aceita, aprovar avisa que leva todos.
  expect(screen.getByRole("button", { name: "Aprovar todos: Criar e coordenar Login" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Pedir ajustes nos demais" }));
  const field = screen.getByRole("textbox", { name: "Continuar a conversa" }) as HTMLTextAreaElement;
  await waitFor(() => expect(field.value).toContain("revise só os itens que não aceitei: “Tela”, “Captcha”. O que mudar:"));
  // O botão só escreve: quem envia é o usuário, e nada foi decidido.
  expect(send).not.toHaveBeenCalled();
  expect(decide).not.toHaveBeenCalled();

  fireEvent.click(preview.getByRole("button", { name: "Aceitar: Tela" }));
  await screen.findByText("3 de 4 itens aceitos");
  fireEvent.click(preview.getByRole("button", { name: "Aceitar: Captcha" }));
  expect(await screen.findByRole("button", { name: "Aprovar: Criar e coordenar Login" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Pedir ajustes nos demais" })).toBeNull();
});

test("o painel da coordenadora mostra evidências e envia a versão exibida ao pausar", async () => {
  const result = JSON.stringify({ id: chat.id, work_id: "feature" });
  vi.spyOn(api, "assistantActions").mockResolvedValue([{ ...action, tool: "task_delegate", state: "done", result }]);
  const state: import("@/api").PlanState = {
    version: "v1", policy: { paused: false, check: null }, next: "work", verified: false, proof: null,
    required: false, history: [], spent: 1, unknown: false, items: [],
    lead: { id: "feature", project_id: "p", title: "Validar entrega", kind: "feature", criteria: ["Funciona"],
      evidence: ["Teste de integração"], status: "in_progress", description: "", dependencies: [], revision: 1,
      integration_required: false, review_required: false, execution_id: chat.id, note: null, accepted_at: null, parent_id: null },
    tasks: [{ id: chat.id, status: "running", agent: "codex", turns: 2, cost: 1, review: null, parent: null, role: "Líder", previous: null, branch: null, commit: null }],
  };
  state.next = "decision";
  state.decisions = ["decision"];
  state.tasks[0].tool = { name: "Bash", at: new Date(Date.now() - 12000).toISOString() };
  state.tasks[0].asking = true;
  state.tasks[0].question = "Pergunta: posso seguir com a integração?";
  state.items = [
    { ...state.lead, id: "a", kind: "task", execution_id: "a1", title: "Domínio", status: "in_review", evidence: [] },
    { ...state.lead, id: "b", kind: "task", execution_id: "b1", title: "Interface", status: "in_review", blocked: "pending_merge", evidence: [] },
    { ...state.lead, id: "c", kind: "task", execution_id: null, title: "Integração", status: "open", dependencies: ["a"], evidence: [] },
  ];
  // A pergunta é a que a tarefa escreveu, não a nota do item.
  state.lead = { ...state.lead, note: "nota antiga do item" };
  state.stages = { b: "reviewing" };
  state.steps = [{ at: chat.created_at, action: "retry", item: "a", agent: "a1" }];
  vi.spyOn(api, "planState").mockImplementation(async () => ({ ...state }));
  const command = vi.spyOn(api, "planCommand").mockImplementation(async () => {
    state.version = "v2";
    state.next = "paused";
    state.decisions = [];
    state.policy = { ...state.policy, paused: true };
    return { ...state };
  });
  renderApp(`/chat/${chat.id}`);
  // As decisões vêm antes das tarefas, cada uma com o que ela destrava e a ação.
  const needs = await screen.findByRole("region", { name: "Precisa de você" });
  const list = within(needs).getAllByRole("listitem");
  expect(list).toHaveLength(2);
  expect(list[0].textContent).toContain("A coordenadora fez uma pergunta");
  expect(list[0].textContent).toContain("Pergunta: posso seguir com a integração?");
  expect(within(list[0]).getByRole("link", { name: "Responder" })).toBeTruthy();
  expect(list[0].textContent).not.toContain("nota antiga do item");
  // Dá para responder dali mesmo: a resposta abre um turno na tarefa que perguntou.
  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue(chat);
  fireEvent.input(within(list[0]).getByRole("textbox", { name: "Resposta à pergunta" }), { target: { value: "pode seguir" } });
  fireEvent.click(within(list[0]).getByRole("button", { name: "Enviar resposta" }));
  await waitFor(() => expect(sent).toHaveBeenCalledWith(chat.id, "pode seguir", {}));
  expect(list[1].textContent).toContain("“Domínio” foi entregue e espera a sua revisão");
  expect(list[1].textContent).toContain("O aceite libera: Integração.");
  // A entrega que ainda falta integrar não é decisão do usuário.
  expect(needs.textContent).not.toContain("Interface");
  expect(needs.compareDocumentPosition(screen.getByText("Revisão técnica")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(screen.getByText("Recuperada após falha · Domínio")).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: /Validar entrega/ }));
  expect(await screen.findByText(/Bash · em execução há/)).toBeTruthy();
  expect(await screen.findByText("Teste de integração")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Pausar plano" }));
  await waitFor(() => expect(command).toHaveBeenCalledWith(chat.id, { version: "v1", action: "pause", value: undefined }));
  expect(await screen.findByRole("button", { name: "Retomar plano" })).toBeTruthy();
});

test("a central mostra progresso, redistribuição, filtros e criação de plano", async () => {
  const item = { id: "feature", project_id: "p", title: "Login", kind: "feature", criteria: [], evidence: [],
    status: "in_progress", description: "", dependencies: [], revision: 1,
    integration_required: false, review_required: false, execution_id: chat.id, note: null, accepted_at: null, parent_id: null } as const;
  const lead = { ...item, criteria: [], evidence: [], dependencies: [] };
  const child = { ...lead, id: "api", kind: "task" as const, execution_id: "agent", parent_id: lead.id, title: "API OAuth" };
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({ items: [lead, child], executions: [], links: [] });
  const row = { id: chat.id, agent: "codex" as const, status: "running" as const, turns: 1, parent: null, role: null, review: null, cost: 1, previous: null, branch: null, commit: null };
  vi.spyOn(api, "planState").mockResolvedValue({
    version: "v1", policy: { paused: false, check: null }, next: "blocked", verified: false, proof: null,
    required: false, history: [], spent: 1, unknown: false, items: [child], lead,
    tasks: [row, { ...row, id: "agent", parent: chat.id }],
    steps: [{ at: chat.created_at, action: "fallback", item: child.id, agent: "agent" }],
  });
  renderApp("/orchestration");
  expect(await screen.findByText(/API OAuth.*redistribuída para Codex/)).toBeTruthy();
  expect(screen.getAllByRole("progressbar", { name: "Tarefas aceitas" })[0].getAttribute("aria-valuenow")).toBe("0");
  fireEvent.click(screen.getByRole("button", { name: /Encerrados/ }));
  await screen.findByText("Nenhum plano encerrado neste escopo");
  fireEvent.click(screen.getByRole("button", { name: /Pedem atenção/ }));
  await screen.findByText(/Confira o bloqueio na execução da coordenadora/);
  fireEvent.click(screen.getByText("Novo plano"));
  await screen.findByRole("heading", { name: "O que a equipe deve entregar?" });
});

test("o conjunto pronto mostra o resumo da entrega e a linha do tempo só com o que foi registrado", async () => {
  const base = { id: "feature", project_id: "p", title: "Login", kind: "feature", criteria: [], evidence: [],
    status: "in_review", description: "", dependencies: [], revision: 1,
    integration_required: false, review_required: false, execution_id: chat.id, note: null, accepted_at: null, parent_id: null } as const;
  const lead = { ...base, criteria: [], evidence: [], dependencies: [] };
  const api1 = { ...lead, id: "api", kind: "task" as const, execution_id: "agent", parent_id: lead.id, title: "API OAuth", status: "accepted" as const,
    criteria: ["Autentica", "Renova o token"], evidence: ["teste a", ""] };
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({ items: [lead, api1], executions: [], links: [] });
  vi.spyOn(api, "taskReview").mockResolvedValue({ files: [{}, {}, {}] } as never);
  const row = { id: chat.id, agent: "claude_code" as const, status: "review" as const, turns: 4, parent: null, role: null, review: null, cost: 1, previous: null, branch: null, commit: null };
  const at = (minute: number) => new Date(Date.UTC(2026, 11, 18, 14, minute)).toISOString();
  vi.spyOn(api, "planState").mockResolvedValue({
    version: "v1", policy: { paused: false, check: "cargo" }, next: "accept", decisions: ["accept"], verified: true,
    proof: { ok: true, command: "cargo test --locked" }, required: true, spent: 3.5, unknown: false, items: [api1], lead,
    tasks: [row, { ...row, id: "agent", agent: "codex", parent: chat.id }, { ...row, id: "rev", parent: chat.id, review: "agent" }],
    history: [{ at: at(5), detail: { action: "verify", ok: true, command: "cargo test --locked" } }],
    steps: [{ at: at(0), action: "initial", item: "api", agent: "agent" }, { at: at(2), action: "correction", item: "api", agent: "agent" }],
    outcomes: [
      { at: at(1), item: "api", event: "review_changes", agent: "codex", execution: "agent" },
      { at: at(3), item: "api", event: "review_approved", agent: "codex", execution: "agent" },
      { at: at(4), item: "api", event: "accepted", agent: "codex", execution: "agent" },
    ],
  });
  renderApp("/orchestration");
  const summary = within(await screen.findByRole("region", { name: "Resumo da entrega" }));
  const cell = (label: string) => summary.getByText(label).parentElement?.querySelector("dd")?.textContent;
  expect(cell("Tarefas aceitas")).toBe("1/1");
  // Duas execuções de trabalho (a revisora não conta), de duas CLIs.
  expect(cell("Execuções")).toBe("2 · Claude Code, Codex");
  expect(cell("Correções pedidas")).toBe("1");
  expect(cell("Revisões aprovadas")).toBe("1/2");
  expect(cell("Suíte integrada")).toBe("Teste aprovado");
  await waitFor(() => expect(cell("Arquivos alterados")).toBe("3"));
  expect(summary.getByText("Critérios com evidência 1/2")).toBeTruthy();
  expect(within(screen.getByRole("region", { name: "Precisa de você" })).getByRole("link", { name: "Conferir e aceitar" })).toBeTruthy();
  // O indicador da barra conta a mesma decisão, em qualquer tela.
  expect(screen.getByRole("status", { name: "1 decisão pendente nos planos" })).toBeTruthy();

  const timeline = within(await screen.findByRole("list", { name: "Linha do tempo" }))
    .getAllByRole("listitem")
    .map((li) => li.querySelector("p")?.textContent);
  expect(timeline).toEqual([
    "Teste integrado · cargo test --locked · Teste aprovado",
    "Você aceitou “API OAuth”",
    "A revisão aprovou “API OAuth”",
    "Correção de “API OAuth” solicitada a Codex",
    "A revisão pediu mudanças em “API OAuth”",
    "Tarefa “API OAuth” delegada a Codex",
  ]);
});

test("o turno encerrado só com texto fica na central e o pedido de proposta é editável", async () => {
  const draft = { ...chat, prompt: "Ajustar tarefas", meta: { ...chat.meta, "assistant.coordinate": "1" } };
  vi.spyOn(api, "tasks").mockResolvedValue([draft]);
  vi.spyOn(api, "task").mockResolvedValue(draft);
  vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  vi.spyOn(api, "plannedWorkOverview").mockResolvedValue({ items: [], executions: [], links: [] });
  renderApp("/orchestration");
  const text = "O turno terminou sem proposta para aprovar";
  await screen.findByText(text);
  fireEvent.click(screen.getByText("Abrir conversa"));
  const button = await screen.findByRole("button", { name: "Preparar pedido de proposta" });
  expect(screen.getByText(text)).toBeTruthy();
  fireEvent.click(button);
  fireEvent.click(button);
  const field = await screen.findByDisplayValue(/Ainda não aprovo a execução/);
  expect((field as HTMLTextAreaElement).value.match(/task_delegate/g)).toHaveLength(1);
});

test("a aprovação do pull request mostra o título e a descrição que vão sair", async () => {
  const opening = { ...action, tool: "pull_publish", summary: "Abrir o pull request \"fix: anota\" da tarefa Anote",
    arguments: { id: "t1", title: "Anote", pull_number: null, pull_title: "fix: anota", pull_body: "## Resultado\n\n<!-- cru --> Feito." } };
  const updating = { ...action, id: "aaaaaaaa-0000-0000-0000-000000000002", tool: "pull_publish", summary: "Atualizar o pull request #7 da tarefa Anote",
    arguments: { id: "t1", title: "Anote", pull_number: 7, pull_title: null, pull_body: null } };
  vi.spyOn(api, "assistantActions").mockResolvedValue([opening, updating]);
  renderApp(`/chat/${chat.id}`);
  const [first, second] = within(await screen.findByRole("list", { name: "Pedidos esperando você" })).getAllByRole("listitem");
  expect(within(first).getByText("fix: anota")).toBeTruthy();
  expect(within(first).getByRole("region", { name: "Descrição (Markdown)" }).textContent).toBe("## Resultado\n\n<!-- cru --> Feito.");
  expect(within(second).getByText("O título e a descrição ficam como estão.")).toBeTruthy();
});

test("o pedido que vai a um agent aparece inteiro, e o agendamento diz a primeira vez", async () => {
  const schedule = { ...action, tool: "schedule_save", guarded: true, summary: "Criar o agendamento PRs (seg às 09:00): tarefa em App: Revise os PRs.",
    arguments: { name: "PRs", prompt: "Revise os PRs.\nListe os parados.", next_run: "2027-01-04T12:00:00Z" } };
  const short = { ...action, id: "aaaaaaaa-0000-0000-0000-000000000002", tool: "task_message", summary: "Mandar mensagem à tarefa X: siga",
    arguments: { id: "t1", text: "siga" } };
  vi.spyOn(api, "assistantActions").mockResolvedValue([schedule, short]);
  renderApp(`/chat/${chat.id}`);
  const [first, second] = within(await screen.findByRole("list", { name: "Pedidos esperando você" })).getAllByRole("listitem");
  expect(within(first).getByRole("region", { name: "Pedido inteiro" }).textContent).toBe("Revise os PRs.\nListe os parados.");
  expect(within(first).getByText(/^Primeira vez: /).textContent).toContain("4 de jan. de 2027");
  expect(within(first).getByText("Sempre pede o seu clique, em qualquer nível")).toBeTruthy();
  // O que já coube no resumo não se repete.
  expect(within(second).queryByRole("region")).toBeNull();
});

test("nada que vai a um agent ou roda na máquina fica escondido pelo corte do resumo", async () => {
  const long = "x".repeat(140);
  const asks = [
    { tool: "question_answer", arguments: { id: "t1", question: "Qual?", answer: long }, shown: long },
    { tool: "workflow_run", arguments: { workflow: "revisao", inputs: { alvo: "a branch x", pedido: long } }, shown: `alvo: a branch x\n\npedido: ${long}` },
    { tool: "service_create", arguments: { name: "API", command: long, prepare: "pnpm i" }, shown: `pnpm i\n\n${long}` },
    { tool: "task_delegate", arguments: { prompt: `${long}\nfim`, plan: [] }, shown: `${long}\nfim` },
    { tool: "workflow_run", arguments: { workflow: "revisao", inputs: { alvo: "a branch x" } }, shown: null },
    // Entradas curtas, mas tantas que o resumo inteiro foi cortado no fim.
    { tool: "workflow_run", arguments: { workflow: "revisao", inputs: { alvo: "main", modo: "rápido" } }, clipped: true, shown: "alvo: main\n\nmodo: rápido" },
    { tool: "task_message", arguments: { id: "t1", text: "Pode seguir" }, clipped: true, shown: "Pode seguir" },
    // O resumo não traz as entradas de um workflow agendado nem as instruções de um agent novo.
    { tool: "schedule_save", arguments: { name: "Faxina", prompt: "", input: { target: { type: "workflow", inputs: { alvo: "main" } } } }, shown: "alvo: main" },
    { tool: "preset_create", arguments: { name: "Tradutor", instructions: "Traduza." }, shown: "Traduza." },
  ].map((ask, i) => ({ ...ask, action: { ...action, id: `aaaaaaaa-0000-0000-0000-00000000010${i}`, tool: ask.tool, arguments: ask.arguments, summary: `Pedido ${i}${ask.clipped ? "…" : ""}` } as AssistantAction }));
  vi.spyOn(api, "assistantActions").mockResolvedValue(asks.map((ask) => ask.action));
  renderApp(`/chat/${chat.id}`);
  const cards = within(await screen.findByRole("list", { name: "Pedidos esperando você" })).getAllByRole("listitem");
  asks.forEach(({ shown }, i) => expect(within(cards[i]).queryByRole("region", { name: "Pedido inteiro" })?.textContent ?? null).toBe(shown));
});

test("o título do pedido não repete o texto que aparece inteiro logo abaixo", async () => {
  const long = "Corrija o login e rode os testes. " + "x".repeat(90);
  const asks = [
    // O nome da tarefa pode começar como a mensagem.
    { tool: "task_message", arguments: { id: "t1", text: long }, summary: `Mandar mensagem à tarefa Corrija o login e rode os testes. Já!: ${long.slice(0, 100)}…`, title: "Mandar mensagem à tarefa Corrija o login e rode os testes. Já!" },
    { tool: "task_delegate", arguments: { prompt: `${long}\nfim`, plan: [] }, summary: `Delegar em Loja (Codex, full, isolada): ${long.slice(0, 100)}…`, title: "Delegar em Loja (Codex, full, isolada)" },
    { tool: "task_message", arguments: { id: "t1", text: "Pode seguir" }, summary: "Mandar mensagem à tarefa Login: Pode seguir", title: "Mandar mensagem à tarefa Login: Pode seguir" },
    { tool: "schedule_save", arguments: { prompt: "", input: { target: { inputs: { App: "main" } } } }, summary: "Criar o agendamento Faxina (todo dia às 03:00): workflow limpar em App: main (full)", title: "Criar o agendamento Faxina (todo dia às 03:00): workflow limpar em App: main (full)" },
  ].map((ask, i) => ({ ...ask, action: { ...action, id: `aaaaaaaa-0000-0000-0000-00000000020${i}`, tool: ask.tool, arguments: ask.arguments, summary: ask.summary } as AssistantAction }));
  vi.spyOn(api, "assistantActions").mockResolvedValue(asks.map((ask) => ask.action));
  renderApp(`/chat/${chat.id}`);
  const cards = within(await screen.findByRole("list", { name: "Pedidos esperando você" })).getAllByRole("listitem");
  asks.forEach(({ title, summary }, i) => {
    expect(within(cards[i]).getByText(title)).toBeTruthy();
    // Quem usa leitor de tela ouve o pedido inteiro no botão.
    expect(within(cards[i]).getByRole("button", { name: `Aprovar: ${summary}` })).toBeTruthy();
  });
});

test("o fim de um pedido aprovado é uma linha que abre, e não o texto cru do daemon num balão do usuário", async () => {
  const text = '[agent-vision] O usuário aprovou: Cadastrar o projeto Loja em /home/dev/loja.\n\nResultado:\n{"id":"abc"}';
  vi.spyOn(api, "events").mockResolvedValue([
    { task_id: chat.id, seq: 1, ts: "2026-12-14T00:00:01Z", type: "user_message", text: "cadastra a loja" },
    { task_id: chat.id, seq: 2, ts: "2026-12-14T00:01:00Z", type: "user_message", text, origin: "system", parts: [{ type: "notice", kind: "approved", subject: "Cadastrar o projeto Loja em /home/dev/loja" }] },
  ] as never);
  renderApp(`/chat/${chat.id}`);
  const row = await screen.findByRole("button", { name: /Aprovado · Cadastrar o projeto Loja/ });
  expect(screen.queryByText(/Resultado:/)).toBeNull();
  fireEvent.click(row);
  expect(await screen.findByText("Cadastrar o projeto Loja em /home/dev/loja", { selector: "p" })).toBeTruthy();
  expect(screen.queryByText(/"id"/)).toBeNull();
  expect(screen.queryByText(/\[agent-vision\]/)).toBeNull();
});
