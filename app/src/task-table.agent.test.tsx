import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const t = (id: string, prompt: string, extra: Partial<Task>): Task => ({ ...taskDefaults,
  id, agent: "codex", prompt, cwd: "/p", role: null, model: null, autonomy: "edit", status: "completed",
  created_at: "2026-11-24T00:00:00Z", started_at: null, finished_at: null, exit_code: 0, session_id: null,
  cost_usd: null, summary: null, retry_of: null, turns: 1, ...extra,
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("tabela de tarefas ordena por custo e esconde subtarefas", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([
    t("aaaaaaaa-1", "barata", { cost_usd: 0.1 }),
    t("bbbbbbbb-1", "cara", { cost_usd: 2 }),
    t("cccccccc-1", "filha", { cost_usd: 5, parent_id: "aaaaaaaa-1" }),
  ]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 3, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/tasks"] }))} /></QueryClientProvider>);
  const table = within(await screen.findByRole("table", { name: "Todas as tarefas" }));
  const names = () => table.getAllByRole("link").map((l) => l.textContent);
  await waitFor(() => expect(names()).toHaveLength(2));
  fireEvent.click(table.getByRole("button", { name: "Custo" }));
  expect(names()).toEqual(["cara", "barata"]);
  expect(table.getByRole("columnheader", { name: /Custo/ }).getAttribute("aria-sort")).toBe("descending");
  fireEvent.click(table.getByRole("button", { name: "Custo" }));
  expect(names()).toEqual(["barata", "cara"]);
  fireEvent.click(screen.getByRole("button", { name: "Incluir subtarefas" }));
  expect(names()).toContain("filha");
  expect(JSON.parse(localStorage.getItem("av.taskTable")!)).toEqual({ key: "cost", dir: "asc" });
});
