import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = new Date().toISOString();
const site: Task = { ...taskDefaults,
  id: "22222222-3333-4444-5555-666666666666", agent: "claude_code", prompt: "monte o site", cwd: "/p", role: null, model: null, autonomy: "full", status: "running",
  created_at: ts, started_at: ts, finished_at: null, exit_code: null, session_id: "s1", cost_usd: null, summary: null, retry_of: null, turns: 1,
};
const chat: Task = { ...site, id: "33333333-3333-4444-5555-666666666666", prompt: "coordene", chat: true, status: "completed" };
const author = { kind: "assistant" as const, task: chat.id, name: "Assistente", approved: true };
const events = (last: object = {}) => [{ type: "user_message", text: "monte o site" }, { type: "message", text: "Montado." }, { type: "user_message", text: "mescle o site", author, ...last }]
  .map((e, i) => ({ task_id: site.id, seq: i + 1, ts, ...e }) as TaskEvent);

function open(task: Task, list: TaskEvent[], origin = true) {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === task.id) return task;
    if (id === chat.id && origin) return chat;
    throw new ApiError("tarefa não encontrada", 404);
  });
  vi.spyOn(api, "taskTree").mockResolvedValue([task]);
  vi.spyOn(api, "events").mockResolvedValue(list);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} />
    </QueryClientProvider>,
  );
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("a mensagem do assistente aparece como dele, aprovada pelo usuário e com o link da conversa de origem", async () => {
  open(site, events());
  const message = await screen.findByRole("group", { name: /Assistente/ });
  expect(within(message).getByText("mescle o site")).toBeTruthy();
  expect(message.textContent).toContain("Assistente, aprovado por você");
  expect((await within(message).findByRole("link", { name: "Assistente" })).getAttribute("href")).toContain(chat.id);

  // Apagada a conversa de origem, fica o nome; e a mensagem de antes desta versão continua do usuário.
  cleanup();
  open(site, events({ author: undefined }), false);
  await screen.findByText("mescle o site");
  expect(screen.queryByRole("group", { name: /Assistente/ })).toBeNull();
  cleanup();
  open(site, events(), false);
  expect(within(await screen.findByRole("group", { name: /Assistente/ })).queryByRole("link")).toBeNull();
});

test("Repetir a última mensagem repete a mensagem com o número dela, para continuar de quem era", async () => {
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue(site);
  const list = [...events(), { task_id: site.id, seq: 4, ts, type: "result", text: "caiu", is_error: true } as unknown as TaskEvent];
  open({ ...site, status: "failed", finished_at: ts }, list);
  await screen.findByRole("group", { name: /Assistente/ });
  fireEvent.click(await screen.findByRole("button", { name: "Repetir a última mensagem" }));
  await waitFor(() => expect(send).toHaveBeenCalledWith(site.id, "mescle o site", { resend: 3 }));
});

test("na fila, a do assistente diz de quem é, e Parar não a leva para o campo", async () => {
  const queue = [{ id: "q1", text: "do assistente", created_at: ts, author }, { id: "q2", text: "minha", created_at: ts }];
  const unqueue = vi.spyOn(api, "unqueueMessage").mockResolvedValue({ ...site, queue: [queue[0]!] });
  vi.spyOn(api, "cancel").mockResolvedValue();
  open({ ...site, queue }, events());
  expect(await screen.findByText("Assistente, aprovado por você", { selector: "li span" })).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: /^Parar/ }));
  await waitFor(() => expect(unqueue).toHaveBeenCalledTimes(1));
  expect(unqueue).toHaveBeenCalledWith(site.id, "q2");
});

test("voltar a uma mensagem do assistente e reenviá-la sem edição mantém o autor; editada, ela é do usuário", async () => {
  const send = vi.spyOn(api, "sendMessage").mockResolvedValue({ ...site, status: "completed", finished_at: ts });
  const list = [...events(), { task_id: site.id, seq: 4, ts, type: "rewound", to: 3 } as unknown as TaskEvent];
  open({ ...site, status: "completed", finished_at: ts }, list);
  await screen.findByText("Montado.");
  const field = document.querySelector("form textarea") as HTMLTextAreaElement;
  fireEvent.input(field, { target: { value: "mescle o site" } });
  fireEvent.submit(field.closest("form")!);
  await waitFor(() => expect(send).toHaveBeenLastCalledWith(site.id, "mescle o site", { resend: 3 }));
  fireEvent.input(field, { target: { value: "mescle o site amanhã" } });
  fireEvent.submit(field.closest("form")!);
  await waitFor(() => expect(send).toHaveBeenLastCalledWith(site.id, "mescle o site amanhã", {}));
});
