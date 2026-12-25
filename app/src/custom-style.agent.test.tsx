// Estilo próprio (ADR 0067): a prévia do assistente aparece na hora e só o usuário a mantém; o pedido nasce de apontar
// na tela; e o que pede autorização aparece sempre com o visual original.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { readFileSync } from "node:fs";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Appearance, type AssistantAction, type Preset, type Task } from "@/api";
import { runAction } from "@/lib/actions";
import { CHAT_PIECES } from "@/lib/chat-layout";
import { createAppRouter } from "@/router";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const ts = "2026-12-20T00:00:00Z";
const task: Task = { ...taskDefaults,
  id: "11111111-2222-3333-4444-555555555555", agent: "claude_code", prompt: "liste os arquivos", cwd: "/dev/app", role: null,
  model: null, autonomy: "full", status: "completed", created_at: ts, started_at: ts, finished_at: ts, exit_code: 0,
  session_id: "s1", cost_usd: null, summary: "feito", retry_of: null, turns: 1,
};
const saved: Appearance = { css: "a { color: red }", problem: null, file: "/dados/ui/custom.css", can_undo: false, draft: null };
const draft = { id: "d1", css: "a { color: blue }", summary: "Enviar roxo e redondo", task_id: "t9" };
const style = () => document.getElementById("av-custom-style")?.textContent ?? null;

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "task").mockResolvedValue(task);
  for (const name of ["events", "dashboardTasks", "projects", "workspaces", "presets", "terminals", "usage", "bots", "agents", "plugins"] as const)
    vi.spyOn(api, name).mockResolvedValue([] as never);
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
});
afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.unstubAllGlobals();
});

async function open(current: Appearance, shown: Task = task) {
  vi.spyOn(api, "appearance").mockResolvedValue(current);
  vi.mocked(api.task).mockResolvedValue(shown);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}>
    <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} />
  </QueryClientProvider>);
  await screen.findByRole("textbox", { name: "Continuar a conversa" });
}

test("a prévia vale na hora, e desfazer volta ao que estava gravado", async () => {
  await open({ ...saved, draft });
  await waitFor(() => expect(style()).toBe(draft.css));
  const answer = vi.spyOn(api, "answerAppearance").mockResolvedValue(saved);
  const bar = within(screen.getByRole("status", { name: "Prévia do estilo" }));
  expect(bar.getByText("Enviar roxo e redondo")).toBeTruthy();
  fireEvent.click(bar.getByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(style()).toBe(saved.css));
  expect(answer).toHaveBeenCalledWith("d1", false);
  expect(screen.queryByRole("status", { name: "Prévia do estilo" })).toBeNull();
});

test("o atalho desliga o estilo gravado e lembra a escolha", async () => {
  await open(saved);
  await waitFor(() => expect(style()).toBe(saved.css));
  act(() => void runAction("view.toggleCustomStyle"));
  await waitFor(() => expect(style()).toBeNull());
  expect(JSON.parse(localStorage.getItem("av.settings")!).customStyle).toBe(false);
  act(() => void runAction("view.toggleCustomStyle"));
  await waitFor(() => expect(style()).toBe(saved.css));
});

test("apontar um botão não o aperta e manda o pedido ao assistente com o seletor dele", async () => {
  await open(saved);
  vi.spyOn(api, "openAssistant").mockResolvedValue({ preset: { id: "pa", autonomy: "full" } as Preset, cwd: "/dados/assistant", settings: { level: "ask", actions_per_hour: 30 } });
  const submit = vi.spyOn(api, "submit").mockResolvedValue({ ...task, id: "t9" });
  act(() => void runAction("view.restyle"));
  await screen.findByText("Clique no que você quer mudar");
  const files = screen.getByRole("button", { name: "Arquivos" });
  fireEvent.click(files);
  expect(files.getAttribute("aria-expanded")).toBe("false");
  const dialog = within(await screen.findByRole("dialog", { name: "Mudar: Arquivos (tarefa)" }));
  fireEvent.input(dialog.getByRole("textbox"), { target: { value: "deixa verde" } });
  fireEvent.click(dialog.getByRole("button", { name: "Pedir" }));
  await waitFor(() => expect(submit).toHaveBeenCalled());
  const spec = submit.mock.calls[0][0];
  expect(spec.meta).toEqual({ "assistant.role": "conversation" });
  expect(spec.prompt).toMatch(/^deixa verde\n\n.*\[data-piece="files"\]/);
});

test("Esc sai do modo de apontar", async () => {
  await open(saved);
  act(() => void runAction("view.restyle"));
  await screen.findByText("Clique no que você quer mudar");
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  await waitFor(() => expect(screen.queryByText("Clique no que você quer mudar")).toBeNull());
});

test("com um pedido do assistente à espera do clique, o app volta ao visual original", async () => {
  const actions = vi.spyOn(api, "assistantActions").mockResolvedValue([
    { id: "a1", task_id: task.id, tool: "task_delete", arguments: {}, summary: "Apagar a tarefa", state: "pending", guarded: true, created_at: ts } as unknown as AssistantAction,
  ]);
  await open(saved, { ...task, chat: true, meta: { "assistant.role": "conversation" } });
  await screen.findByText("Apagar a tarefa");
  expect(style()).toBeNull();
  actions.mockResolvedValue([]);
  cleanup();
  await open(saved, { ...task, chat: true, meta: { "assistant.role": "conversation" } });
  await waitFor(() => expect(style()).toBe(saved.css));
});

test("o guia que o assistente lê cita todas as peças e áreas", () => {
  const source = readFileSync("../crates/core/src/appearance.rs", "utf8");
  const guide = source.slice(source.indexOf("pub const GUIDE"), source.indexOf('"#;'));
  const ids = /Ids: ([^.]*)\./.exec(guide)![1].split(", ");
  expect(ids.sort()).toEqual([...CHAT_PIECES].sort());
  for (const area of ["header", "messages", "user-message", "agent-message", "composer", "message-box"]) expect(guide).toContain(area);
});
