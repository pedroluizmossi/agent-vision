import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { createAgent } from "@ui-sdk/react/agent";
import { api, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const t = (id: string, prompt: string, extra: Partial<Task>): Task => ({ ...taskDefaults,
  id, agent: "codex", prompt, cwd: "/p", role: null, model: null, autonomy: "full", status: "completed",
  created_at: "2026-11-24T00:00:00Z", started_at: null, finished_at: null, exit_code: 0, session_id: null,
  cost_usd: null, summary: null, retry_of: null, turns: 1, ...extra,
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup(initial = "/tasks") {
  vi.spyOn(api, "tasks").mockResolvedValue([
    t("aaaaaaaa-1", "codex falhou", { status: "failed", cost_usd: 0.25, failure: "auth" }),
    t("bbbbbbbb-1", "codex ok", { status: "completed" }),
    t("cccccccc-1", "claude falhou", { agent: "claude_code", status: "failed" }),
  ]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, completed: 1, failed: 2 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [initial] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

test("filtra por agent e estado, mostra a contagem, guarda na URL, limpa e exporta o recorte", async () => {
  const blobs: Blob[] = [];
  const names: string[] = [];
  vi.stubGlobal("URL", Object.assign(URL, {
    createObjectURL: vi.fn((blob: Blob) => {
      blobs.push(blob);
      return "blob:tarefas";
    }),
    revokeObjectURL: vi.fn(),
  }));
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
    names.push(this.download);
  });
  const router = setup();
  const table = within(await screen.findByRole("table", { name: "Todas as tarefas" }));
  const visible = () => table.getAllByRole("link").map((l) => l.textContent);
  await waitFor(() => expect(visible()).toHaveLength(3));
  expect(screen.getByText("3 de 3 tarefas")).toBeTruthy();

  const agents = within(screen.getByRole("group", { name: "Filtrar por agent" }));
  fireEvent.click(agents.getByRole("button", { name: "Codex" }));
  await waitFor(() => expect(visible()).toHaveLength(2));
  const statuses = within(screen.getByRole("group", { name: "Filtrar por estado" }));
  fireEvent.click(statuses.getByRole("button", { name: "Falhou" }));
  await waitFor(() => expect(visible()).toEqual(["codex falhou"]));
  expect(screen.getByText("1 de 3 tarefas")).toBeTruthy();
  expect(within(screen.getByRole("table")).getByText("A CLI não está logada.")).toBeTruthy();
  expect(router.state.location.search).toMatchObject({ agent: "codex", status: "failed" });

  fireEvent.click(screen.getByRole("button", { name: "Exportar CSV" }));
  expect(names[0]).toMatch(/^agent-vision-tarefas-\d{4}-\d{2}-\d{2}\.csv$/);
  const csv = new TextDecoder("utf-8", { ignoreBOM: true }).decode(await blobs[0].arrayBuffer()).replace(/^﻿/, "");
  const lines = csv.trimEnd().split("\r\n");
  expect(lines[0]).toBe("Tarefa;ID;Criada;Estado;Agent;Tempo (s);Custo (US$)");
  expect(lines).toHaveLength(2);
  expect(lines[1]).toMatch(/^codex falhou;aaaaaaaa-1;.*;Falhou;Codex;;0,25$/);

  fireEvent.click(screen.getByRole("button", { name: "Limpar filtros" }));
  await waitFor(() => expect(visible()).toHaveLength(3));
  expect(router.state.location.search).not.toHaveProperty("agent");
  expect(router.state.location.search).not.toHaveProperty("status");
});

test("abre com os filtros do link e ignora valores inválidos", async () => {
  setup("/tasks?status=failed,bogus&agent=claude_code");
  const table = within(await screen.findByRole("table", { name: "Todas as tarefas" }));
  await waitFor(() => expect(table.getAllByRole("link").map((l) => l.textContent)).toEqual(["claude falhou"]));
  const statuses = within(screen.getByRole("group", { name: "Filtrar por estado" }));
  expect(statuses.getByRole("button", { name: "Falhou" }).getAttribute("aria-pressed")).toBe("true");
});

test("Quem pediu recorta a lista, e a tarefa sem origem fica em Não se sabe", async () => {
  const router = setup();
  vi.mocked(api.tasks).mockResolvedValue([t("aaaaaaaa-1", "meu", { origin: "user" }), t("bbbbbbbb-1", "do agendamento", { origin: "automation" }), t("cccccccc-1", "antiga", {})]);
  const table = within(await screen.findByRole("table", { name: "Todas as tarefas" }));
  const visible = () => table.getAllByRole("link").map((l) => l.textContent);
  await waitFor(() => expect(visible()).toHaveLength(3));
  for (const [label, origin, left] of [["Automações", "automation", "do agendamento"], ["Não se sabe", "unknown", "antiga"]] as const) {
    const act = await createAgent().act({ steps: [{ ref: "Quem pediu", action: "setValue", args: [label] }] });
    expect(act.ok, act.error?.message).toBe(true);
    await waitFor(() => expect(visible()).toEqual([left]));
    expect(router.state.location.search).toMatchObject({ origin });
  }
});
