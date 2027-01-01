import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { toast } from "@ui-sdk/react/toast";
import { api, type AgentInfo, type AssistantAction, type PendingApproval, type Project, type SystemInfo, type Task, type TaskEvent } from "@/api";
import { PENDING_RECHECK_MS } from "@/lib/assistant";
import { attentionTaskKey, attentionTaskStamp } from "@/lib/home-tasks";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = new Date().toISOString();
const base: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "codex", prompt: "migrar o banco", cwd: "/dev/loja", autonomy: "full",
  status: "completed", created_at: ts, started_at: ts, finished_at: ts, exit_code: 0, session_id: "s1", cost_usd: null,
  summary: "Pergunta: Manter a coluna antiga?\nA) Manter por uma versão (recomendada)\nB) Remover agora\n\nClientes 1.x ainda leem.",
  asking: true, retry_of: null, turns: 1,
};
const chat: Task = { ...base, id: "22222222-2222-3333-4444-555555555555", chat: true, prompt: "conversa solta", summary: "Pergunta: Qual porta?" };
const child: Task = { ...base, id: "33333333-2222-3333-4444-555555555555", parent_id: "outro", root_id: "outro", prompt: "subtarefa" };
const agents: AgentInfo[] = [{ kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true }];

let tasks: Task[];
let chats: Task[];
let approvals: PendingApproval[];

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  tasks = [base];
  chats = [];
  approvals = [];
  sockets = [];
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (m: { data: string }) => void;
    constructor() { sockets.push(this); queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "approvals").mockImplementation(async () => approvals);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  vi.spyOn(api, "system").mockResolvedValue({ limits: { max_depth: 2, max_active: 3, max_tree_tasks: 10, max_running: null, live_sessions: 4, permission_timeout_secs: 1800 } } as SystemInfo);
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.chat ? chats : tasks));
  vi.spyOn(api, "task").mockImplementation(async (id) => [...tasks, ...chats].find((t) => t.id === id)!);
  vi.spyOn(api, "taskTree").mockResolvedValue([base]);
  vi.spyOn(api, "events").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.unstubAllGlobals();
});

/** O barramento do teste, para mandar um aviso do daemon. */
let sockets: { onmessage?: (m: { data: string }) => void }[] = [];
const bus = (message: unknown) => act(() => sockets.forEach((ws) => ws.onmessage?.({ data: JSON.stringify(message) })));

function renderAt(path = "/usage") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

const openInbox = async (label: string) => fireEvent.click(await screen.findByRole("button", { name: label }));
const row = async (title: string) => within((await screen.findByRole("button", { name: `Abrir ${title}` })).closest("li")!);

test("a pergunta aparece no Aguardando você, e o botão da opção manda a resposta", async () => {
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...base, status: "queued", asking: false, summary: null });
  renderAt();
  await openInbox("1 aguardando você");
  const item = await row("migrar o banco");
  expect(item.getByText("Manter a coluna antiga?")).toBeTruthy();
  expect(item.getByText("recomendada")).toBeTruthy();
  fireEvent.click(item.getByRole("button", { name: /Remover agora/ }));
  await waitFor(() => expect(send).toHaveBeenCalledWith(base.id, "B) Remover agora", {}));
  // Respondida, ela sai da caixa.
  await screen.findByText("Nada aguardando sua ação agora.");
});

test("a pergunta de um chat também entra, e aceita uma resposta escrita", async () => {
  tasks = [];
  chats = [chat, { ...chat, id: "44444444-2222-3333-4444-555555555555", asking: false, prompt: "chat sem pergunta" }];
  const send = vi.spyOn(api, "sendMessage").mockRejectedValue(new Error("a worktree já foi encerrada"));
  renderAt();
  await openInbox("1 aguardando você");
  const item = await row("conversa solta");
  const field = item.getByRole("textbox", { name: "Outra resposta" }) as HTMLInputElement;
  fireEvent.input(field, { target: { value: "use a 8080" } });
  fireEvent.click(item.getByRole("button", { name: "Enviar resposta" }));
  await waitFor(() => expect(send).toHaveBeenCalledWith(chat.id, "use a 8080", {}));
  // A recusa aparece ali, e o texto não se perde.
  expect((await item.findByRole("alert")).textContent).toBe("a worktree já foi encerrada");
  expect(field.value).toBe("use a 8080");
});

test("a resposta escrita na caixa continua lá depois de fechar e abrir", async () => {
  tasks = [];
  chats = [chat];
  renderAt();
  await openInbox("1 aguardando você");
  const field = (await row("conversa solta")).getByRole("textbox", { name: "Outra resposta" }) as HTMLInputElement;
  fireEvent.input(field, { target: { value: "use a 8080, mas só em dev" } });
  await openInbox("1 aguardando você");
  await waitFor(() => expect(screen.queryByRole("textbox", { name: "Outra resposta" })).toBeNull());
  await openInbox("1 aguardando você");
  const back = (await row("conversa solta")).getByRole("textbox", { name: "Outra resposta" }) as HTMLInputElement;
  expect(back.value).toBe("use a 8080, mas só em dev");
});

test("a pergunta de uma subtarefa só leva à conversa, e dispensar tira da lista", async () => {
  tasks = [child];
  renderAt();
  await openInbox("1 aguardando você");
  const item = await row("subtarefa");
  expect(item.queryByRole("textbox")).toBeNull();
  expect(item.queryByRole("button", { name: /Remover agora/ })).toBeNull();
  fireEvent.click(item.getByRole("button", { name: "Dispensar subtarefa" }));
  await screen.findByText("Nada aguardando sua ação agora.");
  expect(localStorage.getItem("av.attention.dismissed")).toContain(child.id);
});

test("a pergunta do Claude Code no meio do turno se responde pelo mesmo cartão", async () => {
  tasks = [{ ...base, agent: "claude_code", status: "running", waiting: "permission", asking: false, summary: null, finished_at: null }];
  const input = { questions: [{ question: "Chá ou café?", options: [{ label: "Chá" }, { label: "Café" }], multiSelect: false }] };
  vi.spyOn(api, "recentEvents").mockResolvedValue([
    { type: "tool_call", id: "c1", name: "AskUserQuestion", input },
    { type: "permission_request", request_id: "r1", tool: "AskUserQuestion", input, tool_use_id: "c1" },
  ].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts }) as TaskEvent));
  const answer = vi.spyOn(api, "answerPermission").mockResolvedValue(undefined);
  renderAt();
  await openInbox("1 aguardando você");
  const item = await row("migrar o banco");
  fireEvent.click(await item.findByRole("radio", { name: "Café" }));
  fireEvent.click(item.getByRole("button", { name: "Enviar respostas" }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, "r1", { decision: "allow", answers: { "Chá ou café?": "Café" } }));
  // Este turno está parado esperando: não dá para dispensar.
  expect(item.queryByRole("button", { name: /Dispensar/ })).toBeNull();
});

test("na conversa, as opções ficam acima do campo", async () => {
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...base, status: "queued", asking: false });
  renderAt(`/tasks/${base.id}`);
  const options = await screen.findByRole("group", { name: "Manter a coluna antiga?" });
  fireEvent.click(within(options).getByRole("button", { name: /Manter por uma versão/ }));
  await waitFor(() => expect(send.mock.calls[0]!.slice(0, 2)).toEqual([base.id, "A) Manter por uma versão"]));
});

/** Escreve no campo da conversa e envia. */
async function write(text: string) {
  const field = screen.getByRole("textbox", { name: "Continuar a conversa" });
  fireEvent.input(field, { target: { value: text } });
  const send = () => screen.getByRole("button", { name: /^(Enviar ao agent|Enviar para este turno|Pôr na fila)/ }) as HTMLButtonElement;
  await waitFor(() => expect(send().disabled).toBe(false));
  fireEvent.click(send());
}

const registered = {
  number: 2, text: "Qual porta?", options: ["8080", "9090"], recommended: "B", reason: "está livre",
  context: "A API antiga usa 8080.", state: "open" as const, created_at: ts,
};
const working: Task = { ...base, status: "running", asking: false, summary: null, finished_at: null, questions: [{ ...registered, number: 1, state: "answered", answer: "A) sim" }, registered] };

test("a pergunta registrada com o agent trabalhando se responde pela rota dela", async () => {
  tasks = [working];
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue({ ...working, questions: [{ ...registered, state: "answered", answer: "B) 9090" }] });
  const send = vi.spyOn(api, "sendMessage");
  renderAt();
  await openInbox("1 aguardando você");
  const item = await row("migrar o banco");
  expect(item.getByText("Qual porta?")).toBeTruthy();
  expect(item.getByText(/A API antiga usa 8080/)).toBeTruthy();
  expect(item.getByText("Por que recomenda: está livre")).toBeTruthy();
  fireEvent.click(item.getByRole("button", { name: /9090/ }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 2, { option: "B" }));
  expect(send).not.toHaveBeenCalled();
  await screen.findByText("Nada aguardando sua ação agora.");
});

test("na conversa, a registrada tem o cartão dela acima do campo, também com o agent rodando", async () => {
  tasks = [working];
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue(working);
  renderAt(`/tasks/${base.id}`);
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(working);
  const card = within(await screen.findByRole("region", { name: "Pergunta #2 do agent" }));
  // Um campo só: a resposta escrita é a mensagem da conversa.
  expect(card.queryByRole("textbox")).toBeNull();
  expect(screen.getByText("Respondendo à pergunta #2")).toBeTruthy();
  await write("use a 7000");
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 2, { text: "use a 7000", enter_turn: true }));
  expect(send).not.toHaveBeenCalled();
  expect(screen.queryByRole("region", { name: "Pergunta #1 do agent" })).toBeNull();
});

test("comando da CLI e mensagem comum não respondem a pergunta, e dá para voltar a responder", async () => {
  tasks = [working];
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue(working);
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(working);
  renderAt(`/tasks/${base.id}`);
  await screen.findByText("Respondendo à pergunta #2");
  await write("/compact");
  await waitFor(() => expect(send).toHaveBeenCalledWith(base.id, "/compact", { queue: true }));

  fireEvent.click(await screen.findByRole("button", { name: "Mandar como mensagem comum, sem responder à pergunta" }));
  await write("outro assunto");
  await waitFor(() => expect(send).toHaveBeenCalledWith(base.id, "outro assunto", { queue: true, enter_turn: true }));
  expect(answer).not.toHaveBeenCalled();

  fireEvent.click(screen.getByRole("button", { name: "Responder pelo campo da conversa" }));
  await write("a 7000");
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 2, { text: "a 7000", enter_turn: true }));
});

test("com duas perguntas, o campo responde à mais antiga ou à escolhida", async () => {
  tasks = [{ ...working, questions: [registered, { ...registered, number: 3, text: "Qual banco?" }] }];
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue(tasks[0]!);
  renderAt(`/tasks/${base.id}`);
  await screen.findByText("Respondendo à pergunta #2");
  const other = within(screen.getByRole("region", { name: "Pergunta #3 do agent" }));
  fireEvent.click(other.getByRole("button", { name: "Responder pelo campo da conversa" }));
  await screen.findByText("Respondendo à pergunta #3");
  await write("sqlite");
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 3, { text: "sqlite", enter_turn: true }));
});

test("a pergunta livre repetida no resumo tem um só cartão e uma só resposta", async () => {
  const question = { number: 3, text: "Qual é a data exata da sua festa de aniversário?", options: [], state: "open" as const, created_at: ts };
  tasks = [{ ...base, questions: [question], summary: "Pergunta: qual é a data exata da sua festa? Preciso dela para escrever o convite." }];
  const answer = vi.spyOn(api, "answerQuestion").mockResolvedValue({ ...base, asking: false });
  renderAt(`/tasks/${base.id}`);
  const card = within(await screen.findByRole("region", { name: "Pergunta #3 do agent" }));
  expect(screen.queryByRole("region", { name: "Terminou o turno com uma pergunta" })).toBeNull();
  expect(card.queryByRole("textbox")).toBeNull();
  await write("7 de maio");
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 3, { text: "7 de maio" }));
  expect(answer).toHaveBeenCalledTimes(1);
});

const assistantChat: Task = { ...chat, id: "55555555-2222-3333-4444-555555555555", prompt: "cadastra a loja", asking: false, summary: null, meta: { "assistant.role": "conversation" } };
const request: AssistantAction = {
  id: "a1", task_id: assistantChat.id, tool: "project_add", summary: "Cadastrar o projeto Loja", arguments: {},
  state: "pending", guarded: false, created_at: ts,
};

test("o pedido pendente do assistente conta, abre a conversa dele e some quando é respondido", async () => {
  tasks = [];
  const plain = { ...chat, id: "66666666-2222-3333-4444-555555555555", asking: false, summary: null, prompt: "chat comum" };
  chats = [plain, assistantChat];
  approvals = [{ task: assistantChat, actions: [request, { ...request, id: "a2", summary: "Delegar o login" }] }];
  // Uma leitura serve todas as conversas: nenhuma é consultada à parte.
  const list = vi.spyOn(api, "assistantActions").mockResolvedValue([]);
  const router = renderAt();
  await openInbox("1 aguardando você");
  const open = await screen.findByRole("button", { name: "Abrir a aprovação em cadastra a loja" });
  expect(within(open).getByText("2 aprovações")).toBeTruthy();
  const requests = within(screen.getByRole("list", { name: "Pedidos de cadastra a loja" }));
  expect(requests.getByText("Cadastrar o projeto Loja")).toBeTruthy();
  expect(requests.getByText("Delegar o login")).toBeTruthy();
  // Espera uma decisão: não há o que dispensar.
  expect(screen.queryByRole("button", { name: /^Dispensar/ })).toBeNull();
  expect(list).not.toHaveBeenCalled();

  fireEvent.click(open);
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${assistantChat.id}`));
  await screen.findByRole("button", { name: "1 aguardando você" });

  // Respondidos em outra janela: o aviso do daemon relê a lista.
  approvals = [];
  bus({ kind: "assistant_actions", data: { task_id: assistantChat.id } });
  await screen.findByRole("button", { name: "Aguardando você" });
});

test("o pedido do assistente que vence sai da caixa sem aviso do daemon", async () => {
  tasks = [];
  chats = [assistantChat];
  approvals = [{ task: assistantChat, actions: [request] }];
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    renderAt();
    await screen.findByRole("button", { name: "1 aguardando você" });
    // O daemon só marca o vencimento quando a lista é lida.
    approvals = [];
    await act(() => vi.advanceTimersByTimeAsync(PENDING_RECHECK_MS + 1_000));
    await screen.findByRole("button", { name: "Aguardando você" });
  } finally {
    vi.useRealTimers();
  }
});

const loja = { id: "p-loja", name: "Loja", path: "/dev/loja" } as Project;
const botRun: Task = { ...base, id: "99999999-2222-3333-4444-555555555555", status: "review", asking: false, summary: "Achei a causa.",
  title: "Cuida do CI: loja#12", meta: { "bot.id": "b1", "bot.name": "Cuida do CI", "bot.source": "checks_failed" } };
const fix = "Na branch corrige-login do loja#12, ajuste o fuso do teste de expiração.\n\nRode a suíte de login antes de publicar.";
const botRequest: AssistantAction = {
  id: "b-a1", task_id: botRun.id, tool: "task_delegate", summary: "Delegar em Loja: Na branch corrige-login do loja#12",
  // Como o daemon manda: sem plano, a lista vem vazia.
  arguments: { project: "p-loja", prompt: fix, plan: [], new_plan: false, refs: [], work_id: null, autonomy: "full" },
  reason: "O teste de expiração falha depois das 21h.", state: "pending", guarded: false, created_at: ts, expires_at: ts,
};

test("o pedido de um bot se lê inteiro e se responde na caixa, sem abrir a conversa", async () => {
  tasks = [botRun];
  vi.mocked(api.projects).mockResolvedValue([loja]);
  approvals = [{ task: botRun, actions: [botRequest] }];
  const decide = vi.spyOn(api, "decideAssistantAction").mockImplementation(async () => {
    approvals = [];
    return { ...botRequest, state: "failed", decided_by: "user", result: "a pasta do projeto não existe mais" };
  });
  const failed = vi.spyOn(toast, "error");
  const router = renderAt();
  // A entrega da execução espera revisão, mas a linha dela é uma só: a do pedido.
  await openInbox("1 aguardando você");
  const row = within((await screen.findByRole("button", { name: "Abrir a aprovação em Cuida do CI: loja#12" })).closest("li")!);
  expect(row.getByText("Aprovação")).toBeTruthy();
  expect(row.getByText("Loja")).toBeTruthy();
  expect(row.getByText("Motivo: O teste de expiração falha depois das 21h.")).toBeTruthy();
  expect(row.getByRole("region", { name: "Pedido inteiro" }).textContent).toBe(fix);
  expect(screen.queryByRole("region", { name: /Para revisar/ })).toBeNull();

  fireEvent.click(row.getByRole("button", { name: `Aprovar: ${botRequest.summary}` }));
  await waitFor(() => expect(decide).toHaveBeenCalledWith(botRun.id, botRequest.id, true));
  // Respondido, some, e a entrega volta a esperar a revisão. O que falhou é dito na hora: nenhum agent vai contar.
  await waitFor(() => expect(screen.queryByRole("list", { name: "Pedidos de Cuida do CI: loja#12" })).toBeNull());
  expect(await screen.findByRole("region", { name: /Para revisar/ })).toBeTruthy();
  expect(failed).toHaveBeenCalledWith("A mudança que você aprovou falhou", { description: "a pasta do projeto não existe mais" });
  expect(router.state.location.pathname).toBe("/usage");
});

test("o trabalho do próprio bot só se aprova depois que ele para, e a conversa cheia de pedidos não toma a caixa", async () => {
  const running: Task = { ...botRun, status: "running", finished_at: null };
  tasks = [running];
  const publish: AssistantAction = { ...botRequest, id: "b-a2", tool: "pull_publish", guarded: true, summary: "Abrir um pull request com o trabalho de loja#12",
    arguments: { id: botRun.id, pull_title: "Corrige o fuso", pull_body: "O teste usava a hora local." } };
  approvals = [{ task: running, actions: [publish, ...["um", "dois", "três"].map((name) => ({ ...botRequest, id: name, summary: `Delegar ${name}` }))] }];
  renderAt();
  await openInbox("1 aguardando você");
  const list = within(await screen.findByRole("list", { name: "Pedidos de Cuida do CI: loja#12" }));
  const approve = (summary: string) => list.getByRole<HTMLButtonElement>("button", { name: `Aprovar: ${summary}` });
  expect(approve(publish.summary).disabled).toBe(true);
  expect(list.getByText("O bot ainda está trabalhando nisso. Dá para aprovar quando ele parar.")).toBeTruthy();
  // Recusar vale a qualquer hora, e o que não é da execução também se aprova.
  expect(list.getByRole<HTMLButtonElement>("button", { name: `Recusar: ${publish.summary}` }).disabled).toBe(false);
  expect(approve("Delegar um").disabled).toBe(false);
  // O nível é do assistente: o cartão do bot não o cita.
  expect(list.queryByText(/em qualquer nível/)).toBeNull();
  expect(list.queryByText("Delegar três")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Mostrar mais 1" }));
  expect(list.getByText("Delegar três")).toBeTruthy();

  tasks = [botRun];
  bus({ kind: "task_updated", data: botRun });
  await waitFor(() => expect(approve(publish.summary).disabled).toBe(false));
});

test("o pedido de uma execução encerrada ou apagada em outra janela sai da caixa na hora", async () => {
  tasks = [];
  const open = async () => {
    approvals = [{ task: botRun, actions: [botRequest] }];
    renderAt();
    await screen.findByRole("button", { name: "1 aguardando você" });
  };
  const leaves = async (message: unknown) => {
    approvals = [];
    bus(message);
    await screen.findByRole("button", { name: "Aguardando você" });
  };
  // A execução do bot só está na lista de pedidos: esta janela não a abriu.
  await open();
  await leaves({ kind: "task_updated", data: { ...botRun, status: "completed", closed_at: ts } });
  cleanup();
  await open();
  // Uma mudança que não encerra nada não relê a lista.
  const reads = vi.mocked(api.approvals).mock.calls.length;
  bus({ kind: "task_updated", data: { ...botRun, cost_usd: 1 } });
  expect(vi.mocked(api.approvals).mock.calls.length).toBe(reads);
  await leaves({ kind: "task_deleted", data: botRun.id });
});

test("o pedido de mesclar mostra as mudanças antes, e o trabalho não aparece de novo para revisar", async () => {
  const fixed: Task = { ...botRun, id: "aaaaaaaa-2222-3333-4444-555555555555", title: "Corrige o frete", meta: {}, parent_id: botRun.id, root_id: botRun.id,
    worktree: { repo: "/dev/loja", name: "av-1", path: "/tmp/wt", dir: "/tmp/wt", branch: "av/1", base: "abc", commit: null, state: "active" } };
  tasks = [botRun, fixed];
  const merge: AssistantAction = { ...botRequest, id: "b-a3", tool: "worktree_merge", guarded: true, summary: "Mesclar no projeto o trabalho da tarefa Corrige o frete.",
    arguments: { id: fixed.id, title: "Corrige o frete" }, reason: "Os 2 testes passam." };
  approvals = [{ task: botRun, actions: [merge] }];
  vi.spyOn(api, "taskReview").mockResolvedValue({ files: [], omitted: 0, additions: 1, deletions: 1, target_branch: "main" });
  renderAt();
  await openInbox("1 aguardando você");
  const list = within(await screen.findByRole("list", { name: "Pedidos de Cuida do CI: loja#12" }));
  expect(screen.queryByRole("region", { name: /Para revisar/ })).toBeNull();
  fireEvent.click(await list.findByRole("button", { name: "Revisar mudanças de Corrige o frete" }));
  expect(await screen.findByRole("dialog", { name: "Mudanças desta tarefa" })).toBeTruthy();
  expect(api.taskReview).toHaveBeenCalledWith(fixed.id);

  // Mesclada por ali mesmo: o daemon fecha o pedido, e a caixa o relê.
  approvals = [];
  const merged: Task = { ...fixed, status: "completed", worktree: { ...fixed.worktree!, state: "merged" } };
  tasks = [{ ...botRun, status: "completed" }, merged];
  bus({ kind: "task_updated", data: tasks[0] });
  bus({ kind: "task_updated", data: merged });
  await waitFor(() => expect(document.querySelector("[aria-label='1 aguardando você']")).toBeNull());
  expect(document.querySelector("[aria-label='Aguardando você']")).toBeTruthy();
});

test("o pedido novo avisa uma vez, com o nome de quem pediu: o assistente ou o bot", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, notifyChannel: "app" }));
  tasks = [botRun];
  chats = [assistantChat];
  const notice = vi.spyOn(toast, "info");
  renderAt();
  await screen.findByRole("button", { name: /Aguardando você|1 aguardando você/ });
  await waitFor(() => expect(api.approvals).toHaveBeenCalled());

  approvals = [{ task: assistantChat, actions: [request] }];
  bus({ kind: "assistant_actions", data: { task_id: assistantChat.id } });
  await screen.findByRole("button", { name: "2 aguardando você" });
  approvals = [{ task: botRun, actions: [botRequest] }, ...approvals];
  bus({ kind: "assistant_actions", data: { task_id: botRun.id } });
  bus({ kind: "assistant_actions", data: { task_id: botRun.id } });
  await waitFor(() => expect(notice).toHaveBeenCalledWith(expect.stringMatching(/^Cuida do CI pede aprovação/), expect.objectContaining({ description: botRequest.summary })));
  await act(() => new Promise((done) => setTimeout(done, 50)));
  expect(notice.mock.calls.map(([title]) => title)).toEqual([expect.stringMatching(/^Assistente pede aprovação/), expect.stringMatching(/^Cuida do CI pede aprovação/)]);
});

test("uma dispensa gravada não esconde a tarefa que espera permissão", async () => {
  const stopped: Task = { ...base, status: "running", waiting: "permission", asking: false, summary: null, finished_at: null };
  tasks = [stopped];
  localStorage.setItem("av.attention.dismissed", JSON.stringify({ [attentionTaskKey(stopped.id)]: attentionTaskStamp(stopped) }));
  renderAt();
  await screen.findByRole("button", { name: "1 aguardando você" });
});

test("a falha de um chat e a revisão do que ele delegou também esperam você", async () => {
  tasks = [];
  const failed = { ...chat, asking: false, summary: null, status: "failed" as const, prompt: "chat que falhou" };
  const review = { ...chat, id: "88888888-2222-3333-4444-555555555555", asking: false, summary: null, status: "review" as const,
    prompt: "parte delegada", parent_id: failed.id, root_id: failed.id };
  vi.mocked(api.tasks).mockImplementation(async (_limit, _before, filter) =>
    !filter?.chat ? [] : filter.roots === false ? [review] : [failed]);
  chats = [failed, review];
  const router = renderAt();
  await openInbox("2 aguardando você");
  expect(await screen.findByRole("button", { name: "Abrir parte delegada" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Abrir chat que falhou" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${failed.id}`));
});

const reviewed = (n: number, title: string, extra: Partial<Task> = {}): Task => ({
  ...base, id: `${String(n).padStart(8, "0")}-0000-0000-0000-000000000000`, title, status: "review", asking: false, summary: null,
  worktree: { repo: "/dev/loja", name: `w${n}`, path: `/w/${n}`, dir: `/w/${n}`, branch: `av/${n}`, base: "abc", commit: null, state: "active" },
  finished_at: new Date(Date.now() - n * 60_000).toISOString(), ...extra,
});

test("as revisões do mesmo lote ficam num grupo, com o estado do merge, e saem juntas", async () => {
  tasks = [...Array.from({ length: 6 }, (_, i) => reviewed(i + 1, `Melhoria no parque: parte ${i + 1}`)), reviewed(9, "tarefa avulsa")];
  const check = { paths: ["a"], files: 1, additions: 12, deletions: 3, target_branch: "main", conflicts: [], local_changes: [] };
  const checks = vi.spyOn(api, "worktreeChecks").mockResolvedValue([
    { task_id: tasks[0]!.id, repo: "/dev/loja", check, error: null },
    { task_id: tasks[1]!.id, repo: "/dev/loja", check: { ...check, conflicts: ["a"] }, error: null },
  ]);
  renderAt();
  await screen.findByRole("button", { name: "7 aguardando você" });
  // A conferência lê cada worktree: fechada, a caixa não a pede.
  expect(checks).not.toHaveBeenCalled();
  await openInbox("7 aguardando você");
  const batch = await screen.findByRole("button", { name: /6 tarefas/, expanded: false });
  await within(batch).findByText("1 não pode ser mesclada");
  expect(within(batch).getByText("6 tarefas")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Abrir tarefa avulsa" })).toBeTruthy();

  fireEvent.click(batch);
  const ready = await row("Melhoria no parque: parte 1");
  // O grupo já diz o começo do título.
  expect(ready.getByText("parte 1")).toBeTruthy();
  expect(ready.getByText("+12")).toBeTruthy();
  expect((await row("Melhoria no parque: parte 2")).getByText("Conflito com main")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Dispensar as 6 de Melhoria no parque" }));
  await screen.findByRole("button", { name: "1 aguardando você" });
  fireEvent.click(screen.getByRole("button", { name: "Mostrar 6 dispensados" }));
  await screen.findByRole("button", { name: "7 aguardando você" });
});

test("a falha mostra o motivo e reenvia dali, e a que já foi reenviada não aparece", async () => {
  const failed: Task = { ...base, status: "failed", asking: false, summary: "cota esgotada\nmais detalhes" };
  tasks = [failed, { ...failed, id: "99999999-2222-3333-4444-555555555555", prompt: "falha antiga" },
    { ...failed, id: "aaaaaaaa-2222-3333-4444-555555555555", status: "completed", retry_of: "99999999-2222-3333-4444-555555555555" }];
  const retry = vi.spyOn(api, "retry").mockResolvedValue({ ...failed, id: "bbbbbbbb-2222-3333-4444-555555555555", status: "queued", summary: null, retry_of: failed.id });
  renderAt();
  await openInbox("1 aguardando você");
  const item = await row("migrar o banco");
  expect(item.getByText("cota esgotada")).toBeTruthy();
  fireEvent.click(item.getByRole("button", { name: "Reenviar migrar o banco" }));
  await waitFor(() => expect(retry).toHaveBeenCalledWith(failed.id));
  await screen.findByText("Nada aguardando sua ação agora.");
});

test("cada falha traz o conserto da causa dela: login no terminal, ou o pedido de volta para mudar", async () => {
  const loggedOut: Task = { ...base, status: "failed", asking: false, summary: "401", failure: "auth" };
  const late: Task = { ...loggedOut, id: "44444444-2222-3333-4444-555555555555", prompt: "gerar o relatório", failure: "timeout" };
  tasks = [loggedOut, late];
  // O Delegar só abre com um projeto.
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "loja", path: "/dev/loja", created_at: ts }]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  const run = vi.spyOn(api, "runInTerminal").mockRejectedValue(new Error("sem terminal no teste"));
  const retry = vi.spyOn(api, "retry");
  renderAt();
  await openInbox("2 aguardando você");
  const item = await row("migrar o banco");
  expect(item.getByRole("button", { name: "Reenviar migrar o banco" })).toBeTruthy();
  fireEvent.click(item.getByRole("button", { name: "Fazer login: migrar o banco" }));
  await waitFor(() => expect(run).toHaveBeenCalledWith(expect.objectContaining({ cwd: "/dev/loja", command: "codex login" })));
  // Reenviar igual bateria no mesmo prazo: o pedido abre para editar.
  const other = await row("gerar o relatório");
  expect(other.queryByRole("button", { name: /^Reenviar/ })).toBeNull();
  fireEvent.click(other.getByRole("button", { name: "Editar e reenviar: gerar o relatório" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  await waitFor(() => expect(dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" }).value).toBe("gerar o relatório"));
  expect(retry).not.toHaveBeenCalled();
});

test("o login de uma conversa fora dos projetos abre o terminal numa pasta que o daemon conhece", async () => {
  tasks = [];
  chats = [{ ...assistantChat, status: "failed", asking: false, summary: "401", failure: "auth", cwd: "/dados/assistant" }];
  const projects = vi.spyOn(api, "projects").mockResolvedValue([loja]);
  const run = vi.spyOn(api, "runInTerminal").mockRejectedValue(new Error("sem terminal no teste"));
  // Sem projeto nenhum, vai a pasta da conversa: o daemon aceita a do assistente.
  for (const [known, cwd] of [[[loja], loja.path], [[], "/dados/assistant"]] as const) {
    projects.mockResolvedValue([...known]);
    renderAt();
    await openInbox("1 aguardando você");
    fireEvent.click(await screen.findByRole("button", { name: /^Fazer login: / }));
    await waitFor(() => expect(run).toHaveBeenLastCalledWith(expect.objectContaining({ cwd, command: "codex login" })));
    cleanup();
  }
});

test("dispensar tudo vale para as revisões e nunca leva uma pergunta junto", async () => {
  tasks = [base, reviewed(1, "uma"), reviewed(2, "outra")];
  vi.spyOn(api, "worktreeChecks").mockResolvedValue([]);
  renderAt();
  await openInbox("3 aguardando você");
  fireEvent.click(await screen.findByRole("button", { name: "Dispensar tudo em Para revisar" }));
  await screen.findByRole("button", { name: "1 aguardando você" });
  expect(screen.getByRole("button", { name: "Abrir migrar o banco" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /^Dispensar tudo/ })).toBeNull();
});

test("a resposta escrita para uma pergunta não aparece na pergunta de um turno seguinte", async () => {
  tasks = [];
  chats = [chat];
  renderAt();
  await openInbox("1 aguardando você");
  fireEvent.input((await row("conversa solta")).getByRole("textbox", { name: "Outra resposta" }), { target: { value: "use a 8080" } });
  await openInbox("1 aguardando você");
  await waitFor(() => expect(screen.queryByRole("textbox", { name: "Outra resposta" })).toBeNull());
  // Respondida pelo campo da conversa, e o turno seguinte termina com outra pergunta.
  chats = [{ ...chat, turns: chat.turns + 1, summary: "Pergunta: Qual banco?" }];
  bus({ kind: "task_updated", data: chats[0] });
  await openInbox("1 aguardando você");
  const item = await row("conversa solta");
  await item.findByText("Qual banco?");
  expect((item.getByRole("textbox", { name: "Outra resposta" }) as HTMLInputElement).value).toBe("");
});

/** O daemon fecha a pergunta ignorada e devolve a tarefa. */
const ignores = () => vi.spyOn(api, "ignoreQuestion").mockImplementation(async (id, number) => {
  const now = tasks.find((t) => t.id === id)!;
  const questions = now.questions!.map((q) => (q.number === number ? { ...q, state: "ignored" as const, ignored_at: new Date().toISOString() } : q));
  tasks = [{ ...now, questions, asking: now.asking && questions.some((q) => q.state === "open") }];
  return tasks[0]!;
});

test("ignorar a registrada, no Aguardando você, a tira da caixa sem responder", async () => {
  tasks = [working];
  const ignore = ignores();
  const answer = vi.spyOn(api, "answerQuestion");
  renderAt();
  await openInbox("1 aguardando você");
  fireEvent.click((await row("migrar o banco")).getByRole("button", { name: "Ignorar a pergunta #2" }));
  await waitFor(() => expect(ignore).toHaveBeenCalledWith(base.id, 2));
  await screen.findByText("Nada aguardando sua ação agora.");
  expect(answer).not.toHaveBeenCalled();
});

test.each(["running", "completed"] as const)("na conversa (%s), ignorar tira só aquele cartão, e ele não volta quando a tarefa muda", async (status) => {
  tasks = [{ ...working, status, asking: status === "completed", questions: [registered, { ...registered, number: 3, text: "Qual banco?" }] }];
  const ignore = ignores();
  renderAt(`/tasks/${base.id}`);
  const card = within(await screen.findByRole("region", { name: "Pergunta #2 do agent" }));
  const button = card.getByRole("button", { name: "Ignorar a pergunta #2" });
  // Um botão comum, na ordem do teclado.
  expect(button.tagName).toBe("BUTTON");
  button.focus();
  expect(document.activeElement).toBe(button);
  fireEvent.click(button);
  await waitFor(() => expect(screen.queryByRole("region", { name: "Pergunta #2 do agent" })).toBeNull());
  expect(ignore).toHaveBeenCalledTimes(1);
  expect(screen.getByText("Respondendo à pergunta #3")).toBeTruthy();
  bus({ kind: "task_updated", data: { ...tasks[0], cost_usd: 1 } });
  expect(screen.queryByRole("region", { name: "Pergunta #2 do agent" })).toBeNull();
  expect(screen.getByRole("region", { name: "Pergunta #3 do agent" })).toBeTruthy();
});

test("a recusa ao ignorar aparece no cartão, e a pergunta do fim do turno não tem o botão", async () => {
  tasks = [{ ...base, questions: [registered] }];
  vi.spyOn(api, "ignoreQuestion").mockRejectedValue(new Error("a pergunta #2 não está mais aberta"));
  renderAt();
  await openInbox("1 aguardando você");
  const item = await row("migrar o banco");
  expect(item.getByText("Manter a coluna antiga?")).toBeTruthy();
  const buttons = item.getAllByRole("button", { name: /^Ignorar/ });
  expect(buttons).toHaveLength(1);
  fireEvent.click(buttons[0]!);
  expect((await item.findByRole("alert")).textContent).toBe("a pergunta #2 não está mais aberta");
});
