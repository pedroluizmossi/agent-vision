import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, type Task, type TaskEvent, type Watch } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const task: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "instala o beta quando a tarefa do site terminar",
  cwd: "/projetos/meu app",
  model: null,
  autonomy: "full",
  status: "completed",
  created_at: "2026-12-28T10:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: null,
  session_id: null,
  cost_usd: null,
  summary: "Fico esperando.",
  retry_of: null,
  turns: 1,
};
const watch = (over: Partial<Watch> = {}): Watch => ({
  id: "w1", waiter: task.id, target: "bbbbbbbb-2222-3333-4444-555555555555", title: "gera o pacote do site", service: false, workflow: false, pull: null, state: "waiting", outcome: null,
  deadline: "2026-12-29T10:00:00Z", reason: null, created_at: "2026-12-28T10:00:00Z", updated_at: "2026-12-28T10:00:00Z", ...over,
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function open(shown: Task, watches: Watch[], events: TaskEvent[] = []) {
  const list = vi.spyOn(api, "watches").mockResolvedValue(watches);
  vi.spyOn(api, "tasks").mockResolvedValue([shown]);
  vi.spyOn(api, "task").mockResolvedValue(shown);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "taskTree").mockResolvedValue([shown]);
  vi.spyOn(api, "deliveries").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  let socket: { onmessage?: (event: { data: string }) => void } | undefined;
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() {
      socket = this;
      queueMicrotask(() => this.onopen?.());
    }
    send() {}
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${shown.id}`] }))} /></QueryClientProvider>);
  return { list, bus: (message: unknown) => act(async () => socket?.onmessage?.({ data: JSON.stringify(message) })) };
}

test("a espera por um serviço aparece com o nome dele, sem link para uma tarefa", async () => {
  open(task, [watch({ service: true, title: "digital-arq (api)", outcome: "exited", state: "ready" })]);
  const panel = await screen.findByRole("region", { name: "Esperando um aviso" });
  expect(within(panel).getByText("digital-arq (api)").closest("a")).toBeNull();
  expect(within(panel).getByText(/^caiu/)).toBeTruthy();
});

test("a espera pelos checks de um pull request leva a ele", async () => {
  const pull = "https://github.com/acme/app/pull/7";
  open(task, [watch({ pull, title: "acme/app#7 Corrige" })]);
  const panel = await screen.findByRole("region", { name: "Esperando um aviso" });
  expect(within(panel).getByRole("link", { name: "acme/app#7 Corrige" }).getAttribute("href")).toBe(pull);
});

test("a espera pelo fim de uma execução de workflow leva a ela, e o aviso também", async () => {
  const run = "cccccccc-2222-3333-4444-555555555555";
  const item = { watch: "w0", target: run, title: "Publicar", outcome: "finished" as const, service: false, workflow: true, status: null, summary: "- testes: terminou bem" };
  open(task, [watch({ target: run, workflow: true, title: "Publicar" })], [
    { task_id: task.id, seq: 1, ts: "2026-12-28T10:00:00Z", type: "watched", items: [item] },
  ]);
  const panel = await screen.findByRole("region", { name: "Esperando um aviso" });
  const href = within(panel).getByRole("link", { name: "Publicar" }).getAttribute("href");
  expect(href).toContain("/workflows");
  expect(href).toContain(run);
  fireEvent.click(await screen.findByRole("button", { name: "Publicar · terminou" }));
  expect((await screen.findAllByRole("link", { name: "Publicar" })).map((link) => link.getAttribute("href"))).toEqual([href, href]);
});

test("a conversa concluída mostra o que ainda espera, e o usuário pode parar de esperar", async () => {
  const cancel = vi.spyOn(api, "cancelWatch").mockResolvedValue([]);
  open(task, [watch()]);
  const panel = await screen.findByRole("region", { name: "Esperando outra conversa" });
  expect(within(panel).getByRole("link", { name: "gera o pacote do site" }).getAttribute("href")).toContain("bbbbbbbb-2222-3333-4444-555555555555");
  expect(within(panel).getByText(/^até /)).toBeTruthy();
  expect(within(panel).getByText(/O aviso abre um turno/)).toBeTruthy();
  fireEvent.click(within(panel).getByRole("button", { name: "Parar de esperar gera o pacote do site" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Esperando outra conversa" })).toBeNull());
  expect(cancel).toHaveBeenCalledWith(task.id, "w1");
});

test("o aviso pronto, o retido e o cancelamento que não deu dizem por quê", async () => {
  vi.spyOn(api, "cancelWatch").mockRejectedValue(new ApiError("esta espera não está mais aberta", 409, "conflict"));
  open(task, [
    watch({ state: "ready", outcome: "failed" }),
    watch({ id: "w2", title: "apagada antes", state: "held", outcome: "deleted", reason: "a worktree desta tarefa já foi encerrada" }),
    watch({ id: "w3", title: "já saiu", state: "sending", outcome: "finished" }),
  ]);
  const panel = await screen.findByRole("region", { name: "Esperando outra conversa" });
  expect(within(panel).getByText("falhou · o aviso sai quando esta conversa estiver livre")).toBeTruthy();
  expect(within(panel).getByText("Não deu para entregar o aviso: a worktree desta tarefa já foi encerrada")).toBeTruthy();
  expect(within(panel).queryByRole("link", { name: "apagada antes" })).toBeNull();
  expect(within(panel).queryByText("já saiu")).toBeNull();
  fireEvent.click(within(panel).getByRole("button", { name: "Parar de esperar apagada antes" }));
  expect((await within(panel).findByRole("alert")).textContent).toContain("esta espera não está mais aberta");
});

test("o barramento traz a espera nova, e a subtarefa nem pergunta", async () => {
  const { list, bus } = open(task, []);
  await waitFor(() => expect(list).toHaveBeenCalled());
  expect(screen.queryByRole("region", { name: "Esperando outra conversa" })).toBeNull();
  list.mockResolvedValue([watch()]);
  await bus({ kind: "task_watches", data: { task_id: task.id } });
  expect(await screen.findByRole("region", { name: "Esperando outra conversa" })).toBeTruthy();
});

test("a subtarefa não espera nada de fora", async () => {
  const { list } = open({ ...task, parent_id: "cccccccc-2222-3333-4444-555555555555", root_id: "cccccccc-2222-3333-4444-555555555555" }, [watch()]);
  await screen.findAllByText("instala o beta quando a tarefa do site terminar");
  expect(list).not.toHaveBeenCalled();
});

test("o turno do aviso aparece na conversa como uma linha, e não como mensagem do usuário", async () => {
  const at = "2026-12-28T10:00:00Z";
  const event = (seq: number, kind: object) => ({ task_id: task.id, seq, ts: at, ...kind }) as TaskEvent;
  open({ ...task, turns: 2 }, [], [
    event(1, { type: "user_message", text: task.prompt }),
    event(2, { type: "message", text: "Fico esperando." }),
    event(3, { type: "result", text: "Fico esperando.", is_error: false }),
    event(4, { type: "watched", items: [{ watch: "w1", target: "bbbbbbbb-2222-3333-4444-555555555555", title: "gera o pacote do site", outcome: "finished", status: "completed", summary: "Pacote pronto." }] }),
    event(5, { type: "message", text: "Instalei o beta." }),
  ]);
  const row = await screen.findByRole("button", { name: "gera o pacote do site · terminou" });
  fireEvent.click(row);
  expect(await screen.findByText("Pacote pronto.")).toBeTruthy();
  expect(screen.getByText("Instalei o beta.")).toBeTruthy();
});
