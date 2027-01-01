import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type DeliveryGroup } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-01-01T00:00:00Z" };

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup(data: { deliveries: DeliveryGroup[] }) {
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({ check_suites: [{ value: "cargo", label: "cargo test --locked" }] } as Awaited<ReturnType<typeof api.system>>);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "projectDeliveries").mockResolvedValue(data.deliveries);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);
}

test("as entregas planejadas mostram o desfecho por agent e a suíte do projeto é escolhida ali", async () => {
  setup({
    deliveries: [
      { agent: "claude_code", model: "opus", delivered: 5, accepted: 4, first_try: 3, returned: 2, checks: 4, checks_first: 1, reviews: 2, reviews_approved: 1, accepted_cost: 6 },
      { agent: "codex", model: null, delivered: 1, accepted: 0, first_try: 0, returned: 0, checks: 0, checks_first: 0, reviews: 0, reviews_approved: 0, accepted_cost: null },
    ],
  });
  const check = vi.spyOn(api, "setProjectCheck").mockResolvedValue({ ...project, check: "cargo" });
  const table = within(await screen.findByRole("table", { name: "Entregas planejadas" }));
  const cells = (row: HTMLElement) => within(row).getAllByRole("cell").slice(1).map((cell) => cell.textContent);
  const [, claude, codex] = table.getAllByRole("row");
  // Entregues, aceitas, de primeira sobre aceitas, devolvidas e suíte na primeira rodada sobre as que rodaram.
  expect(cells(claude)?.slice(0, 6)).toEqual(["5", "4", "3/4", "2", "1/4", "1/2"]);
  // Custo por entrega aceita: 6 dólares em 4 aceitas.
  expect(cells(claude)?.[6]).toMatch(/1[,.]50/);
  // Sem aceite nem suíte, a proporção não inventa um zero.
  expect(cells(codex)).toEqual(["1", "0", "—", "0", "—", "—", "—"]);

  fireEvent.click(screen.getByRole("combobox", { name: "Suíte que confere cada entrega" }));
  fireEvent.click(await screen.findByRole("option", { name: "cargo test --locked" }));
  await waitFor(() => expect(check).toHaveBeenCalledWith("p1", "cargo", undefined));
  // Escolher fecha a lista: dentro de um <label>, o clique na opção a reabria.
  await waitFor(() => expect(screen.queryByRole("option")).toBeNull());

  // Outro comando: escolher só abre o campo; quem grava é o Salvar.
  fireEvent.click(screen.getByRole("combobox", { name: "Suíte que confere cada entrega" }));
  fireEvent.click(await screen.findByRole("option", { name: "Outro comando…" }));
  const command = await screen.findByRole("textbox", { name: "Comando da suíte" });
  await waitFor(() => expect(screen.queryByRole("option")).toBeNull());
  expect(check).toHaveBeenCalledTimes(1);
  fireEvent.input(command, { target: { value: " pnpm test " } });
  fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(check).toHaveBeenLastCalledWith("p1", "custom", "pnpm test"));
});
