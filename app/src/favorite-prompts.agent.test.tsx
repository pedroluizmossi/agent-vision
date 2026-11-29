import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";

const agent = createAgent();

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("prompts favoritos ficam no daemon e voltam pelo menu do Delegar", async () => {
  const scheduled: Task = { ...taskDefaults,
    id: "abcdef12-2222-3333-4444-555555555555", agent: "claude_code", prompt: "rodar os testes noturnos", cwd: "/projetos/meu app",
    role: null, model: null, autonomy: "edit", status: "queued", created_at: new Date().toISOString(), started_at: null,
    finished_at: null, exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1,
    criteria: ["os testes passam", "sem warnings"],
  };
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(scheduled);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([scheduled]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 1, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "submit").mockResolvedValue(scheduled);
  vi.spyOn(api, "favoritePrompts").mockResolvedValue(["revise o PR aberto"]);
  const save = vi.spyOn(api, "setFavoritePrompts").mockImplementation(async (list) => list);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  {
    const result = await agent.act({ steps: [{ ref: "Instruções", action: "setValue", args: ["rodar os testes noturnos"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("button", { name: "Guardar o prompt nos favoritos" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith(["rodar os testes noturnos", "revise o PR aberto"]));
  const star = await dialog.findByRole("button", { name: "Tirar o prompt dos favoritos" });
  expect(star.getAttribute("aria-pressed")).toBe("true");

  fireEvent.click(dialog.getByRole("button", { name: /Favoritos/ }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "revise o PR aberto" }));
  await waitFor(() => expect(dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" }).value).toBe("revise o PR aberto"));
});
