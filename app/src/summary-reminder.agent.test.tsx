import { render, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

afterEach(() => {
  vi.useRealTimers();
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("no horário escolhido o app avisa uma vez com o resumo do dia", async () => {
  // Só o relógio de parede é falso: os timers do app continuam reais.
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 10, 24, 18, 30));
  const today = {
    id: "t1", agent: "codex", prompt: "corrigir o login", cwd: "/p", role: null, model: null, autonomy: "full",
    status: "completed", created_at: new Date().toISOString(), started_at: null, finished_at: null, exit_code: 0,
    session_id: null, cost_usd: 0.5, summary: null, retry_of: null,
  } as unknown as Task;
  vi.spyOn(api, "tasks").mockResolvedValue([today]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.summarySent", "2026-11-23");
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", notifyChannel: "app", notifySound: false, summaryTime: "18:00" }));
  const info = vi.spyOn(toast, "info").mockReturnValue("t" as never);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory())} /></QueryClientProvider>);
  await waitFor(() => expect(info).toHaveBeenCalledWith("Hoje no agent-vision", expect.objectContaining({
    description: expect.stringContaining("1 tarefa"), data: expect.objectContaining({ open: { kind: "home" } }),
  })));
  expect(localStorage.getItem("av.summarySent")).toBe("2026-11-24");
});
