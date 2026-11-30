import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type EstimateQuery, type TaskEstimate } from "@/api";
import { createAppRouter } from "@/router";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const estimate = (patch: Partial<TaskEstimate>): TaskEstimate => ({
  basis: "agent", samples: 18, cost_p50: 0.4, cost_p90: 1.2, consumed_p50: null, consumed_p90: null, duration_p50_s: 180, duration_p90_s: 600, success_rate: 0.94,
  ...patch,
});

test("o Delegar mostra o custo e a duração típicos e atualiza ao trocar de agent", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" }]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
  ]);
  // Codex tem poucas tarefas parecidas: a linha some.
  const estimateSpy = vi.spyOn(api, "estimate").mockImplementation(async (query: EstimateQuery) =>
    query.agent === "codex" ? estimate({ samples: 2 }) : estimate({}),
  );
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true, openFiles: false }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);

  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));

  const line = await dialog.findByText(/Normalmente custa/);
  expect(line.textContent).toMatch(/^Normalmente custa US\$\s0,40 \(até US\$\s1,20\) e leva 3\s?min.* — 18 tarefas parecidas, 94% concluídas$/);
  expect(estimateSpy).toHaveBeenLastCalledWith({ agent: "claude_code", model: null, preset_id: null, project: "p1" });
  // 600 s no p90: com tempo máximo de 15 min não avisa; com o padrão "sem limite" também não.
  expect(dialog.queryByText(/O tempo máximo pode cortar/)).toBeNull();

  fireEvent.click(dialog.getByRole("radio", { name: /Codex/ }));
  await waitFor(() => expect(estimateSpy).toHaveBeenLastCalledWith({ agent: "codex", model: null, preset_id: null, project: "p1" }));
  await waitFor(() => expect(dialog.queryByText(/Normalmente custa/)).toBeNull());
});
