import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type ContinuousState, type DeliveryGroup } from "@/api";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-01-01T00:00:00Z" };

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const policy = { mode: "off" as const, preset_id: null, sources: ["local"], days: [], from_hour: 0, to_hour: 0, per_hour: 2, quiet_secs: 120 };
const continuousOff: ContinuousState = { policy, cap: 6, paused: false, clock: true, decisions: [], runs: [] };

function setup(data: { deliveries: DeliveryGroup[] }, continuous: ContinuousState = continuousOff) {
  vi.spyOn(api, "continuousWork").mockResolvedValue(continuous);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({ check_suites: [{ value: "cargo", label: "cargo test --locked" }] } as Awaited<ReturnType<typeof api.system>>);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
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

  // Outro comando: escolher só abre o campo; quem grava é o Salvar.
  fireEvent.click(screen.getByRole("combobox", { name: "Suíte que confere cada entrega" }));
  fireEvent.click(await screen.findByRole("option", { name: "Outro comando…" }));
  const command = await screen.findByRole("textbox", { name: "Comando da suíte" });
  expect(check).toHaveBeenCalledTimes(1);
  fireEvent.input(command, { target: { value: " pnpm test " } });
  fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(check).toHaveBeenLastCalledWith("p1", "custom", "pnpm test"));
});

test("o trabalho contínuo mostra o que iniciaria e por quê, e a política só é gravada no Salvar", async () => {
  const decision = (title: string, reason: ContinuousState["decisions"][number]["reason"]) => ({
    item: title, title, source: "local", origin: `local:${title}`, version: "v1", start: reason === "ready", reason,
  });
  const simulating: ContinuousState = {
    policy: { ...policy, mode: "simulate" }, cap: 6, paused: false, clock: false,
    decisions: [decision("Tela nova", "ready"), decision("Legado", "baseline"), { ...decision("Bug do board", "source"), source: "github" }],
    runs: [{ origin: "local:x", version: "v0", title: "Corrigir login", at: new Date().toISOString(), outcome: "started", task: "11111111-2222-3333-4444-555555555555" }],
  };
  setup({ deliveries: [] }, simulating);
  const save = vi.spyOn(api, "setContinuousWork").mockResolvedValue({ ...simulating, policy: { ...simulating.policy, mode: "active" } });
  const list = within(await screen.findByRole("list", { name: "Decisões do trabalho contínuo" }));
  expect(list.getAllByRole("listitem").map((item) => item.textContent)).toEqual([
    "Tela novainicia", "Legadojá existia antes da política", "Bug do boardfonte não autorizada",
  ]);
  expect(screen.getByText("Iniciaria 1 tarefa agora")).toBeTruthy();
  // O relógio desligado aparece: ativo ou em simulação, nada inicia sem ele.
  expect(screen.getByText(/relógio do daemon está desligado/)).toBeTruthy();
  expect(within(screen.getByRole("list", { name: "Iniciadas pelo trabalho contínuo" })).getByRole("link", { name: "Corrigir login" })).toBeTruthy();
  // A fonte que aparece no plano entra na lista, desmarcada.
  const github = screen.getByRole("checkbox", { name: "github" });
  expect(github.getAttribute("aria-checked")).toBe("false");

  const button = screen.getByRole("button", { name: "Salvar política" });
  expect(button).toHaveProperty("disabled", true);
  fireEvent.click(github);
  fireEvent.click(screen.getByRole("combobox", { name: "Modo" }));
  fireEvent.click(await screen.findByRole("option", { name: "Ativo" }));
  expect(save).not.toHaveBeenCalled();
  fireEvent.click(button);
  await waitFor(() => expect(save).toHaveBeenCalledWith("p1", { ...policy, mode: "active", sources: ["local", "github"] }));
});

test("no trabalho contínuo, o último dia marcado não sai: lista vazia seria todo dia", async () => {
  setup({ deliveries: [] }, { policy: { ...policy, days: [1] }, cap: 6, paused: false, clock: true, decisions: [], runs: [] });
  const days = within(await screen.findByRole("group", { name: "Dias" }));
  const marked = () => days.getAllByRole("checkbox").flatMap((box, day) => (box.getAttribute("aria-checked") === "true" ? [day] : []));
  expect(marked()).toEqual([1]);
  fireEvent.click(days.getAllByRole("checkbox")[1]!);
  expect(marked()).toEqual([1]);
  fireEvent.click(days.getAllByRole("checkbox")[3]!);
  fireEvent.click(days.getAllByRole("checkbox")[1]!);
  expect(marked()).toEqual([3]);
});
