import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type ContinuousState, type ProjectHealth, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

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

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const policy = { mode: "off" as const, preset_id: null, sources: ["local"], days: [], from_hour: 0, to_hour: 0, per_hour: 2, quiet_secs: 120 };
const continuousOff: ContinuousState = { policy, cap: 6, paused: false, clock: true, decisions: [], runs: [] };

function setup(health: ProjectHealth, continuous: ContinuousState = continuousOff) {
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
  const healthSpy = vi.spyOn(api, "projectHealth").mockResolvedValue(health);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);
  return healthSpy;
}

const flat = (text: string | null | undefined) => text?.replace(/\s/g, " ");

test("a saúde do projeto mostra números, comparação, agents, falhas e custo por dia", async () => {
  const healthSpy = setup({
    current: { tasks: 4, success: 0.5, cost: 3.5, avg_cost: 2, median_duration: 45 },
    previous: { tasks: 2, success: 1, cost: 1, avg_cost: 0, median_duration: 60 },
    groups: [
      { agent: "claude_code", model: "opus", tasks: 3, success: 2 / 3, cost: 3, median_duration: 60 },
      { agent: "codex", model: null, tasks: 1, success: 0, cost: 0.5, median_duration: 10 },
    ],
    days: Array.from({ length: 7 }, (_, i) => ({ day: day(6 - i), cost: 0.5 })),
    failures: [
      task(2, "failed", 30, { failure: "network", prompt: "subir o deploy" }),
      task(3, "failed", 10, { agent: "codex", model: null, prompt: "rodar a migração" }),
    ],
    deliveries: [
      { agent: "claude_code", model: "opus", delivered: 5, accepted: 4, first_try: 3, returned: 2, checks: 4, checks_first: 1, reviews: 2, reviews_approved: 1, accepted_cost: 6 },
    ],
  });
  const section = within((await screen.findByRole("heading", { name: "Saúde do projeto" })).closest("section")!);
  fireEvent.click(section.getByRole("radio", { name: "7 dias" }));
  await waitFor(() => expect(healthSpy).toHaveBeenCalledWith("p1", 7, "equivalent"));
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

  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  fireEvent.click(section.getByRole("button", { name: "Copiar em Markdown" }));
  await waitFor(() => expect(writeText).toHaveBeenCalled());
  const md = writeText.mock.calls[0][0] as string;
  expect(md).toMatch(/^## .+: últimos 7 dias\n\n- Tarefas: /);
  expect(md).toContain("| Agent e modelo |");
  expect(md).toContain("### Entregas planejadas");
  expect(md).toMatch(/\| .*opus \| 5 \| 4 \| 3\/4 \| 2 \| 1\/4 \| 1\/2 \| /);
});

test("sem tarefas no período, a saúde avisa e não compara", async () => {
  localStorage.setItem("av.projectHealth.period", "90");
  const none = { tasks: 0, success: null, cost: 0, avg_cost: null, median_duration: null };
  setup({ current: none, previous: none, groups: [], days: [], failures: [], deliveries: [] });
  const section = within((await screen.findByRole("heading", { name: "Saúde do projeto" })).closest("section")!);
  expect(section.getByRole("radio", { name: "90 dias" }).getAttribute("aria-checked")).toBe("true");
  expect(await section.findByText("Nenhuma tarefa neste período.")).toBeTruthy();
  expect(section.getByText("Nenhuma falha neste período.")).toBeTruthy();
  expect(section.getByText("Nenhuma tarefa planejada foi entregue neste período.")).toBeTruthy();
  expect(section.queryByRole("img", { name: /em relação/ })).toBeNull();
});


test("as entregas planejadas mostram o desfecho por agent e a suíte do projeto é escolhida ali", async () => {
  const none = { tasks: 0, success: null, cost: 0, avg_cost: null, median_duration: null };
  setup({
    current: none, previous: none, groups: [], days: [], failures: [],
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
  const none = { tasks: 0, success: null, cost: 0, avg_cost: null, median_duration: null };
  const decision = (title: string, reason: ContinuousState["decisions"][number]["reason"]) => ({
    item: title, title, source: "local", origin: `local:${title}`, version: "v1", start: reason === "ready", reason,
  });
  const simulating: ContinuousState = {
    policy: { ...policy, mode: "simulate" }, cap: 6, paused: false, clock: false,
    decisions: [decision("Tela nova", "ready"), decision("Legado", "baseline"), { ...decision("Bug do board", "source"), source: "github" }],
    runs: [{ origin: "local:x", version: "v0", title: "Corrigir login", at: new Date().toISOString(), outcome: "started", task: "11111111-2222-3333-4444-555555555555" }],
  };
  setup({ current: none, previous: none, groups: [], days: [], failures: [], deliveries: [] }, simulating);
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
