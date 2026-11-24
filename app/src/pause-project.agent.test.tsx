import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Project } from "@/api";
import { createAppRouter } from "@/router";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("pausar e retomar o projeto pela visão do projeto", async () => {
  let project: Project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockImplementation(async () => [project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  const pause = vi.spyOn(api, "pauseProject").mockImplementation(async (_id, paused) => (project = { ...project, paused }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);

  fireEvent.click(await screen.findByRole("button", { name: "Pausar" }));
  await waitFor(() => expect(pause).toHaveBeenCalledWith("p1", true));
  expect(await screen.findByText("Pausado: as tarefas novas esperam na fila até você retomar.")).toBeTruthy();
  const resume = await screen.findByRole("button", { name: "Retomar" });
  expect(resume.getAttribute("aria-pressed")).toBe("true");
  fireEvent.click(resume);
  await waitFor(() => expect(pause).toHaveBeenLastCalledWith("p1", false));
  await waitFor(() => expect(screen.queryByText(/Pausado:/)).toBeNull());
});
