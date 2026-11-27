import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task, type UsageRow } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, usageRowDefaults } from "@/test/fixtures";

const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-01-01T00:00:00Z" };

const ago = (days: number, hour = 12) => {
  const d = new Date();
  d.setDate(d.getDate() - days);
  d.setHours(hour, 0, 0, 0);
  return d;
};
const day = (days: number) => {
  const d = ago(days);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

let n = 0;
function task(days: number, status: Task["status"], seconds: number, extra: Partial<Task> = {}): Task {
  const start = ago(days, 10);
  n++;
  return { ...taskDefaults,
    id: `${String(n).padStart(8, "0")}-2222-3333-4444-555555555555`, agent: "claude_code", prompt: `tarefa ${n}`,
    cwd: "/projetos/meu app", role: null, model: "opus", autonomy: "edit", status, created_at: start.toISOString(),
    started_at: start.toISOString(), finished_at: new Date(start.getTime() + seconds * 1000).toISOString(),
    exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 1, ...extra,
  };
}

const usageRow = (days: number, cost: number, extra: Partial<UsageRow> = {}): UsageRow => ({ ...usageRowDefaults,
  day: day(days), agent: "claude_code", model: "opus", cwd: "/projetos/meu app", tasks: 1, failed: 0, cost_usd: cost, duration_s: 60, ...extra,
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setup(tasks: Task[], usage: UsageRow[]) {
  vi.spyOn(api, "tasks").mockResolvedValue(tasks);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "projectCommits").mockResolvedValue(null);
  const usageSpy = vi.spyOn(api, "usage").mockResolvedValue(usage);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);
  return usageSpy;
}

const flat = (text: string | null | undefined) => text?.replace(/\s/g, " ");

test("a saúde do projeto mostra números, comparação, agents, falhas e custo por dia", async () => {
  const usageSpy = setup(
    [
      task(0, "completed", 60, { cost_usd: 1 }),
      task(1, "completed", 120, { cost_usd: 3 }),
      task(2, "failed", 30, { failure: "network", prompt: "subir o deploy" }),
      task(3, "failed", 10, { agent: "codex", model: null, prompt: "rodar a migração" }),
      // Período anterior (7 dias): todas concluídas.
      task(9, "completed", 60),
      task(10, "completed", 60),
      task(1, "failed", 5, { cwd: "/outro", prompt: "de outro projeto" }),
    ],
    [
      usageRow(0, 2, { tasks: 2 }),
      usageRow(2, 1, { tasks: 1, failed: 1 }),
      usageRow(3, 0.5, { agent: "codex", model: null, failed: 1 }),
      usageRow(9, 1, { tasks: 2 }),
      usageRow(1, 50, { cwd: "/outro" }),
    ],
  );
  const section = within((await screen.findByRole("heading", { name: "Saúde do projeto" })).closest("section")!);
  fireEvent.click(section.getByRole("radio", { name: "7 dias" }));
  await waitFor(() => expect(usageSpy).toHaveBeenCalledWith(14));
  expect(localStorage.getItem("av.projectHealth.period")).toBe("7");

  const numbers = within(section.getByLabelText("Números do período"));
  const value = (label: string) => numbers.getByText(label, { selector: "dt" }).nextElementSibling!;
  await waitFor(() => expect(value("Tarefas").textContent).toMatch(/^4/));
  expect(within(value("Tarefas") as HTMLElement).getByRole("img", { name: "Subiu 100% em relação aos 7 dias anteriores" })).toBeTruthy();
  expect(value("Taxa de sucesso").textContent).toMatch(/^50%/);
  expect(within(value("Taxa de sucesso") as HTMLElement).getByRole("img", { name: "Caiu 50 p.p. em relação aos 7 dias anteriores" })
    .className).toContain("text-failed");
  expect(flat(value("Custo total").textContent)).toMatch(/^US\$ 3,50/);
  expect(within(value("Custo total") as HTMLElement).getByRole("img", { name: "Subiu 250% em relação aos 7 dias anteriores" })
    .className).toContain("text-failed");
  expect(flat(value("Custo médio por tarefa concluída").textContent)).toBe("US$ 2,00");
  expect(value("Duração mediana").textContent).toMatch(/^45/);
  expect(within(value("Duração mediana") as HTMLElement).getByRole("img", { name: "Caiu 25% em relação aos 7 dias anteriores" })
    .className).toContain("text-completed");

  expect(flat(section.getByRole("img", { name: /^Custo por dia nos últimos 7 dias/ }).getAttribute("aria-label")))
    .toBe("Custo por dia nos últimos 7 dias, US$ 3,50 no total");

  const table = within(section.getByRole("table", { name: "Por agent e modelo" }));
  const firstCell = () => table.getAllByRole("row")[1].textContent;
  expect(firstCell()).toContain("opus");
  fireEvent.click(table.getByRole("button", { name: "Custo" }));
  expect(table.getByRole("columnheader", { name: "Custo" }).getAttribute("aria-sort")).toBe("ascending");
  expect(firstCell()).toContain("Codex");
  fireEvent.click(table.getByRole("button", { name: "Sucesso" }));
  expect(table.getByRole("columnheader", { name: "Sucesso" }).getAttribute("aria-sort")).toBe("descending");
  expect(firstCell()).toContain("opus");

  const failures = within(section.getByRole("region", { name: "Falhas recentes" }));
  const deploy = failures.getByRole("link", { name: "subir o deploy" });
  expect(deploy.getAttribute("href")).toContain("/tasks/");
  expect(failures.getByText("Problema de rede.")).toBeTruthy();
  expect(failures.getByRole("link", { name: "rodar a migração" })).toBeTruthy();
  expect(failures.queryByText("de outro projeto")).toBeNull();

  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  fireEvent.click(section.getByRole("button", { name: "Copiar em Markdown" }));
  await waitFor(() => expect(writeText).toHaveBeenCalled());
  const md = writeText.mock.calls[0][0] as string;
  expect(md).toMatch(/^## .+: últimos 7 dias\n\n- Tarefas: /);
  expect(md).toContain("| Agent e modelo |");
});

test("sem tarefas no período, a saúde avisa e não compara", async () => {
  localStorage.setItem("av.projectHealth.period", "90");
  setup([], []);
  const section = within((await screen.findByRole("heading", { name: "Saúde do projeto" })).closest("section")!);
  expect(section.getByRole("radio", { name: "90 dias" }).getAttribute("aria-checked")).toBe("true");
  expect(await section.findByText("Nenhuma tarefa neste período.")).toBeTruthy();
  expect(section.getByText("Nenhuma falha neste período.")).toBeTruthy();
  expect(section.queryByRole("img", { name: /em relação/ })).toBeNull();
});
