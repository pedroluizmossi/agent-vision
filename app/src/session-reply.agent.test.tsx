import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, type ActiveSession, type AgentInfo, type LocalSession, type Task, type TaskEvent, type TerminalInfo } from "@/api";
import { resetDrafts } from "@/lib/drafts";
import type { ConversationEvent } from "@/lib/sessions";
import { workbenchTabs } from "@/lib/workbench-tabs";
import { createAppRouter } from "@/router";
import { activeSessionDefaults, sessionDefaults, taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const cwd = "/projetos/loja";
const chat: Task = {
  ...taskDefaults, id: "c0ffee00-1111-2222-3333-444444444444", agent: "claude_code", prompt: "agora rode os testes", cwd,
  role: null, model: null, autonomy: "full", status: "completed", created_at: "2026-11-24T12:00:00Z", started_at: "2026-11-24T12:00:00Z",
  finished_at: "2026-11-24T12:01:00Z", exit_code: 0, session_id: "s1", cost_usd: null, summary: "Passaram.", retry_of: null, turns: 1, chat: true,
  meta: { "handoff.agent": "claude_code", "handoff.session": "s1" },
};
const agents: AgentInfo[] = [
  { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
];
const said = (type: "user_message" | "message", text: string, ts: string) => ({ type, text, ts }) as ConversationEvent;

afterEach(() => {
  localStorage.clear();
  resetDrafts();
  workbenchTabs.reset();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function open({ session = {}, active = [], terminals = [], route = "/sessions/claude_code/s1" }: {
  session?: Partial<LocalSession>; active?: ActiveSession[]; terminals?: TerminalInfo[]; route?: string;
} = {}) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", autonomy: "full" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "loja", path: cwd, created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  vi.spyOn(api, "task").mockResolvedValue(chat);
  vi.spyOn(api, "taskTree").mockResolvedValue([chat]);
  vi.spyOn(api, "events").mockResolvedValue([
    { type: "user_message", text: chat.prompt, task_id: chat.id, seq: 1, ts: chat.created_at },
    { type: "message", text: "Passaram.", task_id: chat.id, seq: 2, ts: chat.created_at },
  ] as TaskEvent[]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectChanges").mockResolvedValue(null);
  vi.spyOn(api, "projectFile").mockRejectedValue(new ApiError("sem arquivo", 404));
  vi.spyOn(api, "activeSessions").mockResolvedValue(active);
  vi.spyOn(api, "terminals").mockResolvedValue(terminals);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [{ ...sessionDefaults, agent: "claude_code", id: "s1", title: "Ajustar o login", cwd, updated_at_ms: Date.now() - 3_600_000, archived: false, ...session }],
    unreadable: 0,
  });
  vi.spyOn(api, "sessionConversation").mockResolvedValue([
    said("user_message", "onde fica o login?", "2026-11-24T10:00:00Z"),
    said("message", "Em [src/login.ts:3](src/login.ts:3).", "2026-11-24T10:00:05Z"),
    said("user_message", "agora rode os testes", "2026-11-24T12:00:01Z"),
  ]);
  const start = vi.spyOn(api, "continueSession").mockResolvedValue(chat);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [route] }));
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><RouterProvider router={router} /></QueryClientProvider>);
  return { router, start };
}

const reply = async () => within(await screen.findByRole("form", { name: "Responder à sessão" }));
const sendButton = (form: Awaited<ReturnType<typeof reply>>) => form.getByRole<HTMLButtonElement>("button", { name: "Enviar e continuar como chat" });

test("responder na tela da sessão a continua como chat e abre a conversa, sem diálogo", async () => {
  const { router, start } = open();
  const form = await reply();
  fireEvent.input(form.getByRole("textbox", { name: "Mensagem" }), { target: { value: " agora rode os testes " } });
  await waitFor(() => expect(sendButton(form).disabled).toBe(false));
  fireEvent.click(sendButton(form));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${chat.id}`));
  expect(start).toHaveBeenCalledExactlyOnceWith("claude_code", "s1", { prompt: "agora rode os testes", autonomy: "full", chat: true });
  expect(screen.queryByRole("dialog")).toBeNull();
  // A aba da sessão virou a do chat, em vez de ficar ao lado dela.
  expect(workbenchTabs.get().tabs.map((tab) => tab.key)).toEqual([`/chat/${chat.id}`]);
});

test("dois envios seguidos abrem uma conversa só", async () => {
  const { router, start } = open();
  const view = await screen.findByRole("form", { name: "Responder à sessão" });
  fireEvent.input(within(view).getByRole("textbox", { name: "Mensagem" }), { target: { value: "siga" } });
  await waitFor(async () => expect(sendButton(await reply()).disabled).toBe(false));
  act(() => {
    fireEvent.submit(view);
    fireEvent.submit(view);
  });
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${chat.id}`));
  expect(start).toHaveBeenCalledOnce();
});

test("os anexos vão com a resposta, e o texto volta a aparecer se o envio falhar", async () => {
  const { router, start } = open();
  vi.spyOn(api, "uploadPendingAttachment").mockResolvedValue({ name: "a1.txt", mime: "text/plain", path: "/anexos/a1.txt" });
  start.mockRejectedValueOnce(new Error("a CLI não abriu"));
  const form = await reply();
  const field = form.getByRole<HTMLTextAreaElement>("textbox", { name: "Mensagem" });
  fireEvent.input(field, { target: { value: "veja o erro" } });
  fireEvent.paste(field, { clipboardData: { files: [new File(["falhou"], "erro.txt", { type: "text/plain" })] } });
  await waitFor(() => expect(sendButton(form).disabled).toBe(false));
  fireEvent.click(sendButton(form));
  expect(await form.findByText("a CLI não abriu")).toBeTruthy();
  expect(field.value).toBe("veja o erro");
  expect(router.state.location.pathname).toBe("/sessions/claude_code/s1");
  expect(start).toHaveBeenLastCalledWith("claude_code", "s1", { prompt: "veja o erro", autonomy: "full", chat: true, attachments: ["a1.txt"] });
});

test("outro agent recebe o histórico, escolhido na linha do campo", async () => {
  const { start } = open();
  const form = await reply();
  await waitFor(() => expect(form.getByRole("combobox", { name: "Continuar com" }).textContent).toContain("Claude Code"));
  fireEvent.click(form.getByRole("combobox", { name: "Continuar com" }));
  fireEvent.click(await screen.findByRole("option", { name: /^Codex/ }));
  fireEvent.input(form.getByRole("textbox", { name: "Mensagem" }), { target: { value: "siga" } });
  await waitFor(() => expect(sendButton(form).disabled).toBe(false));
  fireEvent.click(sendButton(form));
  await waitFor(() => expect(start).toHaveBeenCalledWith("claude_code", "s1", { prompt: "siga", autonomy: "full", chat: true, to: "codex" }));
});

const alive = (phase: ActiveSession["phase"]): ActiveSession =>
  ({ ...activeSessionDefaults, agent: "claude_code", id: "s1", cwd, title: null, last_event_at: new Date().toISOString(), phase });

test.each([
  ["num terminal do app", { terminals: [{ id: "t1", agent: "claude_code", cwd, session_id: "s1", exit_code: null, task_id: null } as TerminalInfo] }, /aberta num terminal do app/],
  ["trabalhando", { active: [alive("running")] }, /trabalhando em outro lugar/],
  ["mexida há pouco", { active: [alive("waiting")] }, /teve atividade há pouco/],
])("avisa antes de responder uma sessão %s", async (_, options, notice) => {
  open(options);
  expect(await (await reply()).findByText(notice)).toBeTruthy();
});

test("a sessão encerrada não avisa nada", async () => {
  open({ active: [alive("ended")] });
  const form = await reply();
  await waitFor(() => expect(api.activeSessions).toHaveBeenCalled());
  expect(form.queryByRole("status")).toBeNull();
});

test("a sessão que já é de uma conversa do app leva a ela, em vez de abrir outra", async () => {
  const { router } = open({ session: { task_id: chat.id } });
  fireEvent.click(await screen.findByRole("link", { name: "Abrir a conversa" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/chat/${chat.id}`));
  expect(screen.queryByRole("form", { name: "Responder à sessão" })).toBeNull();
});

test("a sessão de um subagente, fora da lista, é só leitura", async () => {
  vi.spyOn(api, "sessionInfo").mockResolvedValue({ ...sessionDefaults, agent: "claude_code", id: "filho", title: "Ajudante", cwd, updated_at_ms: 0, archived: false, parent: "s1" });
  open({ route: "/sessions/claude_code/filho" });
  expect(await screen.findByRole("heading", { name: "Ajudante" })).toBeTruthy();
  expect(await screen.findByText("onde fica o login?")).toBeTruthy();
  expect(screen.queryByRole("form", { name: "Responder à sessão" })).toBeNull();
});

test("o arquivo citado na sessão abre ao lado dela", async () => {
  const { router } = open();
  fireEvent.click(await screen.findByRole("button", { name: "src/login.ts:3" }));
  expect(await screen.findByRole("tab", { name: /login\.ts/ })).toBeTruthy();
  expect(router.state.location.pathname).toBe("/sessions/claude_code/s1");
});

test("o chat que veio de uma sessão mostra a conversa anterior a pedido, sem repetir a dele", async () => {
  open({ route: `/chat/${chat.id}` });
  fireEvent.click(await screen.findByRole("button", { name: "Mostrar a conversa anterior" }));
  const earlier = within(await screen.findByRole("region", { name: "Conversa anterior" }));
  expect(earlier.getByText("onde fica o login?")).toBeTruthy();
  expect(earlier.queryByText("agora rode os testes")).toBeNull();
  // Abrir um arquivo divide a coluna, sem recolher o que foi aberto.
  vi.spyOn(api, "taskFile").mockRejectedValue(new ApiError("sem arquivo", 404));
  fireEvent.click(earlier.getByRole("button", { name: "src/login.ts:3" }));
  expect(await screen.findByRole("tab", { name: /login\.ts/ })).toBeTruthy();
  expect(screen.getByRole("region", { name: "Conversa anterior" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Esconder a conversa anterior" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Conversa anterior" })).toBeNull());
});
