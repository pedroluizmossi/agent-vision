import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const agent = createAgent();

const older: Task = { ...taskDefaults,
  id: "aaaaaaaa-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "tarefa antiga",
  cwd: "/projetos/meu app",
  role: "antiga",
  model: null,
  autonomy: "edit",
  status: "completed",
  created_at: "2026-11-23T00:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: 0,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 1,
};
const newer: Task = { ...older, id: "bbbbbbbb-2222-3333-4444-555555555555", prompt: "tarefa nova", role: "nova", created_at: "2026-11-24T00:00:00Z" };

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("fixar sobe a tarefa na lateral e as anotações são salvas no daemon", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([newer, older]);
  vi.spyOn(api, "task").mockResolvedValue(older);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([older]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 2, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  const annotate = vi.spyOn(api, "annotateTask").mockImplementation(async (_id, body) => ({ ...older, pinned: false, notes: "", ...body }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${older.id}`] }))} /></QueryClientProvider>);

  const list = await screen.findByRole("listbox", { name: "Tarefas — meu app" });
  await waitFor(() => expect(within(list).getAllByRole("option").map((o) => o.textContent)[0]).toContain("nova"));

  fireEvent.click(await screen.findByRole("button", { name: "Fixar no topo da lateral" }));
  await waitFor(() => expect(annotate).toHaveBeenCalledWith(older.id, { pinned: true }));
  const unpin = await screen.findByRole("button", { name: "Desafixar" });
  expect(unpin.getAttribute("aria-pressed")).toBe("true");
  await waitFor(() => expect(within(list).getAllByRole("option")[0].textContent).toContain("Fixada:"));
  expect(within(list).getAllByRole("option")[0].textContent).toContain("antiga");

  fireEvent.click(screen.getByRole("button", { name: "Anotações" }));
  await act(async () => {
    const result = await agent.act({ steps: [{ ref: "Anotações", action: "setValue", args: ["falta revisar o CSS"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
  fireEvent.blur(screen.getByRole("textbox", { name: "Anotações" }));
  await waitFor(() => expect(annotate).toHaveBeenLastCalledWith(older.id, { notes: "falta revisar o CSS" }));
  expect(await screen.findByText("Salvo.")).toBeTruthy();
});
