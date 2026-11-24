import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { createAppRouter } from "@/router";

const agent = createAgent();

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("instruções do projeto são salvas no daemon pela visão do projeto", async () => {
  const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z", instructions: "Use pnpm." };
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  const update = vi.spyOn(api, "updateProject").mockImplementation(async (_id, body) => ({ ...project, ...body }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);

  const field = await screen.findByRole<HTMLTextAreaElement>("textbox", { name: "Instruções do projeto" });
  expect(field.value).toBe("Use pnpm.");
  const save = screen.getByRole("button", { name: "Salvar instruções" });
  expect(save).toHaveProperty("disabled", true);
  await act(async () => {
    const result = await agent.act({ steps: [{ ref: "Instruções do projeto", action: "setValue", args: ["Use pnpm. Rode os testes."] }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
  fireEvent.click(save);
  await waitFor(() => expect(update).toHaveBeenCalledWith("p1", { instructions: "Use pnpm. Rode os testes." }));
  expect(await screen.findByText("Instruções salvas.")).toBeTruthy();
});
