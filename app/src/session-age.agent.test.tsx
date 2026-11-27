import { render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api } from "@/api";
import { createAppRouter } from "@/router";
import { sessionDefaults } from "@/test/fixtures";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("a lateral esconde as sessões mais antigas que o limite escolhido", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [
      { ...sessionDefaults, agent: "codex", id: "nova", title: "Sessão nova", cwd: "/projetos/meu app", updated_at_ms: Date.now() - 86_400_000, archived: false },
      { ...sessionDefaults, agent: "codex", id: "velha", title: "Sessão velha", cwd: "/projetos/meu app", updated_at_ms: Date.now() - 60 * 86_400_000, archived: false },
    ],
    unreadable: 0,
  });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", sessionMaxAge: "30" }));
  localStorage.setItem("av.sidebar", JSON.stringify({ open: { "p1": true } }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
  await waitFor(() => expect(screen.getAllByText("Sessão nova").length).toBeGreaterThan(0));
  expect(screen.queryByText("Sessão velha")).toBeNull();
  expect(screen.getByText("1 sessão com mais de 30 dias escondida")).toBeTruthy();
});
