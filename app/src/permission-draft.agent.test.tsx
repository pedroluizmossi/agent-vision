// O que se escreve no cartão de um pedido aberto (pergunta ou permissão) continua lá depois de ir a outra conversa.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type AgentInfo, type SystemInfo, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = new Date().toISOString();
const base: Task = {
  ...taskDefaults, id: "33333333-2222-3333-4444-555555555555", agent: "claude_code", prompt: "monte o relatório",
  cwd: "/home/dev/projeto", autonomy: "full", status: "running", created_at: ts, started_at: ts, finished_at: null,
  session_id: "s1", turns: 1, waiting: "permission", exit_code: null, cost_usd: null, summary: null, retry_of: null,
};
const other: Task = { ...base, id: "44444444-2222-3333-4444-555555555555", prompt: "outra conversa", waiting: null, status: "completed", finished_at: ts };

const questions = {
  questions: [
    { question: "Chá ou café?", options: [{ label: "Chá" }, { label: "Café" }], multiSelect: false },
    { question: "Quais seções?", options: [{ label: "Intro" }, { label: "Fim" }], multiSelect: true },
  ],
};
const events = (request: object) => [
  { type: "user_message", text: "monte o relatório" },
  { type: "permission_request", request_id: "r1", ...request },
].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts }) as TaskEvent);

const agents: AgentInfo[] = [{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }];

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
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
  vi.spyOn(api, "system").mockResolvedValue({ limits: { max_depth: 2, max_active: 3, max_tree_tasks: 10, max_running: null } } as SystemInfo);
});
afterEach(() => vi.unstubAllGlobals());

function open(list: TaskEvent[]) {
  vi.spyOn(api, "tasks").mockResolvedValue([base, other]);
  vi.spyOn(api, "task").mockImplementation(async (id) => (id === base.id ? base : other));
  vi.spyOn(api, "taskTree").mockImplementation(async (id) => [id === base.id ? base : other]);
  vi.spyOn(api, "events").mockImplementation(async (id) => (id === base.id ? list : []));
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${base.id}`] }));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return async (task: Task) => act(() => router.navigate({ to: "/tasks/$taskId", params: { taskId: task.id } }));
}

test("as respostas marcadas e escritas continuam no cartão depois de ir a outra conversa", async () => {
  const answer = vi.spyOn(api, "answerPermission").mockResolvedValue(undefined);
  const go = open(events({ tool: "AskUserQuestion", input: questions }));
  const card = await screen.findByRole("region", { name: /pergunta/i });
  fireEvent.click(within(card).getByRole("radio", { name: "Café" }));
  fireEvent.input(within(card).getAllByRole("textbox")[1]!, { target: { value: "só o anexo" } });

  await go(other);
  await waitFor(() => expect(screen.queryByRole("region", { name: /pergunta/i })).toBeNull());
  await go(base);

  const back = await screen.findByRole("region", { name: /pergunta/i });
  expect((within(back).getByRole("radio", { name: "Café" }) as HTMLInputElement).getAttribute("aria-checked")).toBe("true");
  expect((within(back).getAllByRole("textbox")[1] as HTMLInputElement).value).toBe("só o anexo");
  fireEvent.click(within(back).getByRole("button", { name: /^Enviar/ }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, "r1", { decision: "allow", answers: { "Chá ou café?": "Café", "Quais seções?": "só o anexo" } }));
});

test("o motivo da negação continua escrito depois de ir a outra conversa", async () => {
  const answer = vi.spyOn(api, "answerPermission").mockResolvedValue(undefined);
  const go = open(events({ tool: "Bash", input: { command: "rm -rf build" } }));
  fireEvent.click(await screen.findByRole("button", { name: /Negar com uma mensagem/ }));
  fireEvent.input(screen.getByRole("textbox", { name: "Mensagem para o agent" }), { target: { value: "apague só o cache" } });

  await go(other);
  await waitFor(() => expect(screen.queryByRole("button", { name: /^Negar/ })).toBeNull());
  await go(base);

  const reason = await screen.findByRole("textbox", { name: "Mensagem para o agent" });
  expect((reason as HTMLTextAreaElement).value).toBe("apague só o cache");
  fireEvent.click(screen.getByRole("button", { name: "Negar e enviar a mensagem" }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith(base.id, "r1", { decision: "deny", message: "apague só o cache" }));
});

test("o campo do motivo que voltou não some ao ser apagado para escrever outro", async () => {
  const go = open(events({ tool: "Bash", input: { command: "rm -rf build" } }));
  fireEvent.click(await screen.findByRole("button", { name: /Negar com uma mensagem/ }));
  fireEvent.input(screen.getByRole("textbox", { name: "Mensagem para o agent" }), { target: { value: "apague só o cache" } });
  await go(other);
  await waitFor(() => expect(screen.queryByRole("button", { name: /^Negar/ })).toBeNull());
  await go(base);
  fireEvent.input(await screen.findByRole("textbox", { name: "Mensagem para o agent" }), { target: { value: "" } });
  expect(screen.getByRole("textbox", { name: "Mensagem para o agent" })).toBeTruthy();
});
