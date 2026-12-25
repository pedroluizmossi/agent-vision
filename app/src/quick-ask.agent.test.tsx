import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";
import { runChoice } from "@/test/run-choice";

const agent = createAgent();

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("pergunta rápida cria tarefa só leitura e mostra a resposta na visão do projeto", async () => {
  const answered: Task = { ...taskDefaults,
    id: "abcdef12-2222-3333-4444-555555555555", agent: "codex", prompt: "onde o login é validado?", cwd: "/projetos/meu app",
    role: "pergunta", model: null, autonomy: "read_only", status: "completed", created_at: "2026-11-24T00:00:00Z", started_at: null,
    finished_at: null, exit_code: 0, session_id: null, cost_usd: null, summary: "Em `src/auth.ts`, na função **validar**.", retry_of: null, turns: 1,
  };
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(answered);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([
    { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z", defaults: { agent: "codex" } },
  ]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  const choice = vi.spyOn(api, "runChoice").mockResolvedValue(runChoice({ agent: "codex", agent_from: "project" }));
  const submit = vi.spyOn(api, "submit").mockResolvedValue(answered);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);

  await screen.findByText(/O Codex responde só lendo/);
  expect(choice).toHaveBeenCalledWith(expect.objectContaining({ cwd: "/projetos/meu app" }));
  {
    const result = await agent.act({ steps: [{ ref: "Pergunta rápida sobre o projeto", action: "setValue", args: ["onde o login é validado?"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(screen.getByRole("button", { name: "Perguntar" }));
  await waitFor(() =>
    expect(submit).toHaveBeenCalledWith({ agent: "codex", prompt: "onde o login é validado?", cwd: "/projetos/meu app", autonomy: "read_only", role: "pergunta" }),
  );
  const answer = within(await screen.findByLabelText("Resposta"));
  expect(await answer.findByText("validar")).toBeTruthy();
  expect(answer.getByRole("link", { name: "Abrir a tarefa" })).toBeTruthy();
});
