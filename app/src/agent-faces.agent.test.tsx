// Os rostos de quem trabalha (`components/TaskFace.tsx`): no cabeçalho da tarefa, acima de cada resposta, na linha de
// entrega (o rosto de quem entregou) e no mural ao vivo; somem com a preferência desligada.
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Bot, type Preset, type Project, type Task, type TaskEvent } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const project: Project = { id: "p1", name: "projeto", path: "/home/dev/projeto", created_at: "2026-11-24T00:00:00Z" };

const revisor = { id: "pr1", name: "Revisor", agent: "claude_code", avatar: { kind: "art", id: "owl" } } as unknown as Preset;
const relatorio = { id: "b1", name: "Relatório", description: "", avatar: { kind: "art", id: "bee" } } as unknown as Bot;

const parent: Task = { ...taskDefaults,
  id: "pai-00000000",
  agent: "claude_code",
  prompt: "revise o checkout",
  cwd: project.path,
  autonomy: "edit",
  status: "completed",
  created_at: "2026-11-24T00:00:00Z",
  started_at: "2026-11-24T00:00:00Z",
  finished_at: "2026-11-24T00:02:00Z",
  exit_code: 0,
  session_id: "s1",
  cost_usd: 0.1,
  summary: "Tudo certo.",
  retry_of: null,
  turns: 2,
  preset_id: revisor.id,
  role: "Revisor",
};

const fromBot: Task = {
  ...parent, id: "bot-00000000", prompt: "resuma", preset_id: null, role: null, agent: "codex",
  parent_id: parent.id, root_id: parent.id, created_at: "2026-11-24T00:00:30Z",
  meta: { "bot.id": relatorio.id, "bot.name": relatorio.name, "bot.source": "manual" },
};

const base = { task_id: parent.id, ts: "2026-11-24T00:00:00Z" };
const events = [
  { ...base, seq: 1, type: "user_message", text: "revise o checkout" },
  { ...base, seq: 2, type: "message", text: "Pedi um resumo." },
  { ...base, seq: 3, type: "delivery", items: [{ delivery: "d1", child: fromBot.id, status: "completed", summary: "Resumo pronto." }] },
  { ...base, seq: 4, type: "message", text: "Tudo certo." },
] as TaskEvent[];

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "tasks").mockResolvedValue([parent]);
  vi.spyOn(api, "task").mockImplementation(async (id) => {
    const found = [parent, fromBot].find((t) => t.id === id);
    if (!found) throw new ApiError("tarefa não encontrada", 404);
    return found;
  });
  vi.spyOn(api, "taskTree").mockResolvedValue([parent, fromBot]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "events").mockResolvedValue(events);
  vi.spyOn(api, "presets").mockResolvedValue([revisor]);
  vi.spyOn(api, "bots").mockResolvedValue([relatorio]);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "deliveries").mockResolvedValue([]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderAt(path: string) {
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [path] }))} />
    </QueryClientProvider>,
  );
}

test("a tarefa mostra o rosto do preset no cabeçalho e acima de cada resposta, e o de quem entregou na linha de entrega", async () => {
  renderAt(`/tasks/${parent.id}`);
  const conversation = await screen.findByRole("list", { name: "Conversa com o agent" });
  await waitFor(() => expect(conversation.querySelectorAll('[data-face="preset"]').length).toBeGreaterThan(0));
  // Uma linha "Revisor" acima de cada resposta.
  expect(within(conversation).getAllByText("Revisor").length).toBeGreaterThanOrEqual(2);
  // A entrega veio do bot: o rosto dele no lugar do ícone da caixa de entrada.
  const row = screen.getByRole("button", { name: /O agent-vision entregou o resultado de uma subtarefa/ });
  await waitFor(() => expect(row.querySelector('[data-face="bot"]')).not.toBeNull());
  fireEvent.click(row);
  expect(await screen.findByText("Resumo pronto.")).toBeTruthy();
  // E no cabeçalho da tarefa.
  expect(document.querySelectorAll("[data-face=\"preset\"]").length).toBeGreaterThan(within(conversation).getAllByText("Revisor").length - 1);
});

test("com os rostos desligados, nada de rosto: fica o nome da CLI e o selo do bot", async () => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", agentFaces: false }));
  renderAt(`/tasks/${parent.id}`);
  const conversation = await screen.findByRole("list", { name: "Conversa com o agent" });
  await within(conversation).findByText("Tudo certo.");
  expect(document.querySelector("[data-face]")).toBeNull();
  expect(within(conversation).queryByText("Revisor")).toBeNull();
});
