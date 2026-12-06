// O `@bot` da conversa (issue #57): o `@` lista os bots numa seção à parte, a mensagem que começa com a menção vira
// pedido ao bot (subtarefa da conversa) e o cartão "Pedido ao <bot>" mostra o andamento.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Bot, type Project, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const base: Task = {
  ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555",
  agent: "claude_code",
  prompt: "liste os arquivos",
  cwd: "/home/dev/projeto",
  role: null,
  model: null,
  autonomy: "edit",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:00:05Z",
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.05,
  summary: "Há um arquivo.",
  retry_of: null,
  turns: 1,
};

const run: Task = {
  ...base,
  id: "99999999-2222-3333-4444-555555555555",
  prompt: "revise o diff",
  status: "running",
  parent_id: base.id,
  root_id: base.id,
  title: "Revisor: revise o diff",
  meta: { "bot.id": "b1", "bot.name": "Revisor", "bot.source": "manual" },
};

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };

const revisor = { id: "b1", name: "Revisor", description: "Revisa diffs.", avatar: null } as unknown as Bot;

const events: TaskEvent[] = [
  { type: "user_message", text: "liste os arquivos" },
  { type: "session_started", session_id: "s1", model: "haiku" },
  { type: "message", text: "Há um arquivo." },
  { type: "result", text: "Há um arquivo.", is_error: false, cost_usd: 0.05, duration_ms: 900 },
].map((e, i) => ({ ...e, task_id: base.id, seq: i + 1, ts: "2026-11-24T00:00:01Z" }) as TaskEvent);

const agent = createAgent({ allow: () => true });

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  localStorage.removeItem("av.workspace");
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "projectFileIndex").mockResolvedValue({ files: ["README.md"], truncated: false });
  vi.spyOn(api, "bots").mockResolvedValue([revisor]);
  vi.spyOn(api, "tasks").mockResolvedValue([base]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    if (id === base.id) return base;
    throw new ApiError("tarefa não encontrada", 404);
  });
});

afterEach(() => vi.unstubAllGlobals());

function renderTask() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${base.id}`] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

const field = () => screen.getByRole("textbox", { name: "Continuar a conversa" }) as HTMLTextAreaElement;

test("o @ lista os bots e a mensagem com a menção vira pedido ao bot, não ao agent", async () => {
  vi.spyOn(api, "taskTree").mockResolvedValue([base]);
  const runBot = vi.spyOn(api, "runBot").mockResolvedValue(run);
  const sent = vi.spyOn(api, "sendMessage").mockResolvedValue(base);
  renderTask();
  await screen.findByText("Há um arquivo.", { selector: "p" });

  {
    const result = await agent.act({ steps: [{ ref: "Continuar a conversa", action: "setValue", args: ["@"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await screen.findByRole("combobox", { name: "Buscar arquivos do projeto" });
  const option = await screen.findByRole("option", { name: /Revisor/ });
  // Numa seção à parte dos arquivos.
  expect(option.closest("[role=group]")?.textContent).toContain("Bots");
  expect((await screen.findByRole("option", { name: /README/ })).closest("[role=group]")?.textContent).toContain("Arquivos");
  fireEvent.click(option);
  await waitFor(() => expect(field().value).toBe("@Revisor "));

  const result = await agent.act({
    steps: [
      { ref: "Continuar a conversa", action: "setValue", args: ["@Revisor revise o diff"] },
      { ref: "Enviar ao agent", action: "press" },
    ],
  });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() => expect(runBot).toHaveBeenCalledWith("b1", { prompt: "revise o diff", source: "manual", parent_id: base.id, context: true }));
  expect(sent).not.toHaveBeenCalled();
  await waitFor(() => expect(field().value).toBe(""));
});

test("o cartão mostra o pedido ao bot com o andamento e o link da tarefa", async () => {
  vi.spyOn(api, "taskTree").mockResolvedValue([base, run]);
  renderTask();
  const cards = await screen.findByRole("list", { name: "Pedidos a bots nesta conversa" });
  expect(within(cards).getByText("Pedido ao Revisor")).toBeTruthy();
  expect(within(cards).getByText(/revise o diff/)).toBeTruthy();
  expect(within(cards).getByRole("link", { name: "Abrir tarefa" }).getAttribute("href")).toContain(run.id);
});

test("o cartão mostra o resumo, cancela o que roda e responde ao bot na mesma execução", async () => {
  const done: Task = { ...run, id: "88888888-2222-3333-4444-555555555555", status: "completed", summary: "Achei dois problemas no diff.", session_id: "s2", created_at: "2026-11-23T00:00:00Z" };
  vi.spyOn(api, "taskTree").mockResolvedValue([base, done, run]);
  const cancel = vi.spyOn(api, "cancel").mockResolvedValue(undefined as never);
  const runBot = vi.spyOn(api, "runBot").mockResolvedValue(done);
  renderTask();
  const cards = await screen.findByRole("list", { name: "Pedidos a bots nesta conversa" });
  const [first, second] = within(cards).getAllByRole("listitem");
  expect(within(first).getByText("Achei dois problemas no diff.")).toBeTruthy();

  fireEvent.click(within(second).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(cancel).toHaveBeenCalledWith(run.id));

  fireEvent.click(within(first).getByRole("button", { name: "Responder ao bot" }));
  await waitFor(() => expect(field().value).toBe("@Revisor "));
  expect(await screen.findByText("Continua o pedido anterior ao Revisor, na mesma sessão.")).toBeTruthy();
  fireEvent.click(screen.getByRole("checkbox", { name: "Levar o contexto da conversa" }));
  const result = await agent.act({
    steps: [
      { ref: "Continuar a conversa", action: "setValue", args: ["@Revisor corrija o primeiro"] },
      { ref: "Enviar ao agent", action: "press" },
    ],
  });
  expect(result.ok, result.error?.message).toBe(true);
  await waitFor(() =>
    expect(runBot).toHaveBeenCalledWith("b1", {
      prompt: "corrija o primeiro", source: "manual", parent_id: base.id, context: false, continue_id: done.id,
    }),
  );
});
