// O resultado de um comando executado pela conversa (ADR 0068): no campo antes de ir, e na conversa depois.
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type SystemInfo, type Task, type TaskCommand, type TaskEvent, type TerminalInfo } from "@/api";
import { splitCommandResults } from "@/lib/command-results";
import { loadUserSettings } from "@/lib/user-settings";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = new Date().toISOString();
const task: Task = { ...taskDefaults,
  id: "22222222-3333-4444-5555-666666666666", agent: "claude_code", prompt: "publique", cwd: "/home/dev/projeto", autonomy: "full", status: "completed",
  created_at: ts, started_at: ts, finished_at: ts, exit_code: 0, session_id: "s1", cost_usd: null, summary: null, retry_of: null, turns: 1,
};

const told = [{ command: "gh workflow run beta.yml", cwd: "/home/dev/projeto", status: "failed", exit_code: 1, output: "sem \\u003cpermissão>", truncated: true }];
const block = `<command-results>\nO usuário executou comandos.\n${JSON.stringify(told, null, 2).replaceAll("\\\\u003c", "\\u003c")}\n</command-results>`;

const command: TaskCommand = {
  id: "c1", terminal_id: "t1", command: "cargo test\n", cwd: "/home/dev/projeto", state: "done", exit_code: 101, output: "test falhou ... FAILED", truncated: false, told: false, auto: false,
};

const events = (...items: object[]) => items.map((e, i) => ({ ...e, task_id: task.id, seq: i + 1, ts }) as TaskEvent);

function setup(log: TaskEvent[], commands: TaskCommand[], settings = {}, shown: Task = task) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, ...settings }));
  vi.spyOn(api, "tasks").mockResolvedValue([shown]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === task.id) return shown;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskTree").mockResolvedValue([shown]);
  vi.spyOn(api, "events").mockResolvedValue(log);
  const list = vi.spyOn(api, "taskCommands").mockResolvedValue(commands);
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} />
    </QueryClientProvider>,
  );
  return list;
}

beforeEach(() => {
  localStorage.removeItem("av.workspace");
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
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }]);
  vi.spyOn(api, "system").mockResolvedValue({ limits: { max_depth: 2, max_active: 3, max_tree_tasks: 10, max_running: null, live_sessions: 4, permission_timeout_secs: 1800 } } as SystemInfo);
});

afterEach(() => vi.unstubAllGlobals());

test("o campo mostra o que vai, deixa conferir e tirar, e manda sem texto nenhum", async () => {
  const running: TaskCommand = { ...command, id: "c2", command: "pnpm dev", state: "running", exit_code: null, output: "" };
  const list = setup(events({ type: "user_message", text: "publique" }, { type: "message", text: "Rode." }), [command, running, { ...running, id: "c3", command: "já contado", told: true }]);
  const due = within(await screen.findByRole("list", { name: "Comandos que vão com a próxima mensagem" }));
  expect(due.getAllByRole("listitem").map((item) => item.textContent)).toEqual(["cargo testfalhou com código 101", "pnpm devrodando"]);

  fireEvent.click(due.getByRole("button", { name: "Ver o resultado de cargo test" }));
  expect(await screen.findByText("test falhou ... FAILED")).toBeTruthy();
  expect(screen.getByText("Pasta: /home/dev/projeto")).toBeTruthy();

  const dismiss = vi.spyOn(api, "dismissTaskCommand").mockResolvedValue();
  list.mockResolvedValue([command]);
  fireEvent.click(due.getByRole("button", { name: "Não enviar o resultado de pnpm dev" }));
  await waitFor(() => expect(due.getAllByRole("listitem")).toHaveLength(1));
  expect(dismiss).toHaveBeenCalledWith(task.id, "c2");

  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(task);
  list.mockResolvedValue([]);
  fireEvent.click(screen.getByRole("button", { name: /^Enviar ao agent/ }));
  await waitFor(() => expect(send).toHaveBeenCalledOnce());
  expect(send.mock.calls[0]!.slice(0, 2)).toEqual([task.id, ""]);
  await waitFor(() => expect(screen.queryByRole("list", { name: "Comandos que vão com a próxima mensagem" })).toBeNull());
});

test("o que vai sozinho diz isso no campo e some quando vai, sem mensagem nenhuma", async () => {
  const running: TaskCommand = { ...command, state: "running", exit_code: null, output: "", auto: true };
  const list = setup(events({ type: "user_message", text: "publique" }, { type: "message", text: "Rode." }), [running]);
  const send = vi.spyOn(api, "sendMessage");
  const waiting = within(await screen.findByRole("list", { name: "Comandos que vão ao agent assim que terminarem" }));
  expect(waiting.getByRole("listitem").textContent).toBe("cargo testrodando, vai ao agent no fim");
  list.mockResolvedValue([{ ...command, auto: true }]);
  await waitFor(() => expect(waiting.getByRole("listitem").textContent).toBe("cargo testfalhou com código 101, indo ao agent"), { timeout: 3_000 });
  list.mockResolvedValue([]);
  await waitFor(() => expect(screen.queryByRole("list", { name: /^Comandos que vão ao agent/ })).toBeNull(), { timeout: 3_000 });
  expect(send).not.toHaveBeenCalled();
  cleanup();
  // A conversa não pôde receber: o resultado volta a esperar a mensagem.
  setup(events({ type: "user_message", text: "publique" }), [command, running]);
  const mixed = within(await screen.findByRole("list", { name: "Comandos que esperam para ir ao agent" }));
  expect(mixed.getAllByRole("listitem")[0]!.textContent).toBe("cargo testfalhou com código 101");
});

test("a conversa mostra o que o agent recebeu, separado do que o usuário escreveu", async () => {
  setup(events({ type: "user_message", text: `e agora?\n\n${block}` }, { type: "message", text: "Falta permissão." }), []);
  const sent = within(await screen.findByRole("list", { name: "Comandos enviados ao agent" }));
  expect(sent.getByText("falhou com código 1")).toBeTruthy();
  fireEvent.click(sent.getByRole("button", { name: /falhou com código 1/ }));
  expect(sent.getByText("sem <permissão>")).toBeTruthy();
  expect(sent.getByText("O meio da saída foi cortado.")).toBeTruthy();
  expect(screen.getByText("e agora?")).toBeTruthy();
  expect(screen.queryByText(/command-results/)).toBeNull();
  // O ↑ traz só o que ele escreveu.
  const field = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" });
  fireEvent.keyDown(field, { key: "ArrowUp" });
  await waitFor(() => expect(field.value).toBe("e agora?"));
});

test("o clique em executar pede o resultado para esta conversa, a menos que a opção esteja desligada", async () => {
  const terminal: TerminalInfo = { id: "t1", agent: null, cwd: task.cwd, session_id: null, exit_code: null, task_id: null };
  const log = events({ type: "user_message", text: "publique" }, { type: "message", text: "```bash\nls\n```" });
  const asked = { task_id: task.id, max_chars: 16_000, auto: true, enter_turn: true };
  for (const [settings, report] of [
    [{}, asked], [{ commandResults: "4000", messageDuringTurn: "queue" }, { ...asked, max_chars: 4_000, enter_turn: false }],
    [{ commandResultsWhen: "message" }, { ...asked, auto: false }], [{ commandResults: "off" }, undefined],
  ] as const) {
    const run = vi.spyOn(api, "runInTerminal").mockClear().mockResolvedValue(terminal);
    vi.spyOn(api, "terminals").mockResolvedValue([]);
    setup(log, [], settings);
    fireEvent.click(await screen.findByRole("button", { name: "Executar no terminal" }));
    await waitFor(() => expect(run).toHaveBeenCalledOnce());
    expect(run.mock.calls[0]![0].report).toEqual(report);
    cleanup();
  }
});

test("a fila diz que o resultado vai junto", async () => {
  setup(events({ type: "user_message", text: "publique" }), [], {}, { ...task, status: "running", queue: [{ id: "q1", text: `veja\n\n${block}`, created_at: ts }] });
  const strip = within(await screen.findByRole("region", { name: "1 mensagem esperando para sair" }));
  expect(strip.getByText("veja")).toBeTruthy();
  expect(strip.getByText("com o resultado de 1 comando")).toBeTruthy();
});

test("responder à pergunta por uma opção leva os comandos e tira o quadro do campo", async () => {
  const question = {
    number: 1, text: "Publico agora?", options: ["sim", "não"], recommended: "A", reason: "o pacote está pronto",
    state: "open" as const, created_at: ts,
  };
  const asking: Task = { ...task, asking: true, questions: [question] };
  const list = setup(events({ type: "user_message", text: "publique" }, { type: "message", text: "Posso?" }), [command], {}, asking);
  await screen.findByRole("list", { name: "Comandos que vão com a próxima mensagem" });
  const answer = vi.spyOn(api, "answerQuestion").mockImplementation(async () => {
    list.mockResolvedValue([]);
    return { ...asking, status: "queued", asking: false, questions: [{ ...question, state: "answered", answer: "A) sim" }] } as Task;
  });
  fireEvent.click((await screen.findAllByRole("button", { name: /sim/ }))[0]!);
  await waitFor(() => expect(answer).toHaveBeenCalledWith(task.id, 1, { option: "A" }));
  await waitFor(() => expect(screen.queryByRole("list", { name: "Comandos que vão com a próxima mensagem" })).toBeNull());
});

test("Editar e Parar trazem da fila só o que o usuário escreveu, e os comandos voltam à lista", async () => {
  const name = "Comandos que vão com a próxima mensagem";
  for (const button of ["Editar (volta para a caixa)", "Parar"]) {
    const queue = [{ id: "q1", text: `veja\n\n${block}`, created_at: ts }, ...(button === "Parar" ? [{ id: "q2", text: block, created_at: ts }] : [])];
    const running: Task = { ...task, status: "running", finished_at: null, queue };
    const list = setup(events({ type: "user_message", text: "publique" }), [], {}, running);
    vi.spyOn(api, "cancel").mockResolvedValue();
    vi.spyOn(api, "unqueueMessage").mockImplementation(async () => {
      list.mockResolvedValue([command]);
      return { ...running, queue: [] };
    });
    fireEvent.click(await screen.findByRole("button", { name: button }));
    const field = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Continuar a conversa" });
    await waitFor(() => expect(field.value).toBe("veja"));
    expect(await screen.findByRole("list", { name })).toBeTruthy();
    cleanup();
    localStorage.clear();
  }
});

test("o pedido reenviado com outro comando mostra os dois resultados, sem o JSON", async () => {
  const other = block.replace("gh workflow run beta.yml", "cargo test");
  setup(events({ type: "user_message", text: `e agora?\n\n${block}\n\n${other}` }, { type: "message", text: "Falta permissão." }), []);
  const sent = within(await screen.findByRole("list", { name: "Comandos enviados ao agent" }));
  expect(sent.getAllByRole("listitem")).toHaveLength(2);
  expect(screen.getByText("e agora?")).toBeTruthy();
  expect(screen.queryByText(/command-results/)).toBeNull();
});

test("só o bloco do daemon, no fim da mensagem, sai do texto", () => {
  expect(splitCommandResults(block)).toMatchObject({ text: "", results: [{ exit_code: 1 }] });
  for (const text of ["oi", `${block}\n\nmais texto`, "a\n\n<command-results>\nx\n[quebrado\n</command-results>", "a\n\n<command-results>\nx\n[]\n</command-results>"]) {
    expect(splitCommandResults(text)).toEqual({ text, results: [] });
  }
  localStorage.setItem("av.settings", JSON.stringify({ commandResults: "tudo" }));
  expect(loadUserSettings().commandResults).toBe("16000");
});
