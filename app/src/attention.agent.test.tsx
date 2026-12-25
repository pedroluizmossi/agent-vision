import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type SystemInfo, type Task, type TaskEvent } from "@/api";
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

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  tasks = [base];
  chats = [];
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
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

function renderAt(path = "/usage") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [path] }))} />
    </QueryClientProvider>,
  );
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
  const send = () => screen.getByRole("button", { name: /^(Enviar ao agent|Pôr na fila)/ }) as HTMLButtonElement;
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
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 2, { text: "use a 7000" }));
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
  await waitFor(() => expect(send).toHaveBeenCalledWith(base.id, "outro assunto", { queue: true }));
  expect(answer).not.toHaveBeenCalled();

  fireEvent.click(screen.getByRole("button", { name: "Responder pelo campo da conversa" }));
  await write("a 7000");
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 2, { text: "a 7000" }));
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
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, 3, { text: "sqlite" }));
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
