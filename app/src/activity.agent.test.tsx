import { useBusReceipts, useDaemonSync } from "@/lib/daemon";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type Job, type Service, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

class FakeSocket {
  static last: FakeSocket | null = null;
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    FakeSocket.last = this;
    queueMicrotask(() => this.onopen?.());
  }
  send() {}
  close() {}
  emit(kind: string, data: unknown) {
    this.onmessage?.({ data: JSON.stringify({ kind, data }) });
  }
}

const now = () => new Date().toISOString();

const summary: Job = {
  id: "j1",
  kind: "benchmarks.refresh",
  target: "task:t1",
  subject: "migrar o banco",
  status: "running",
  started_at: now(),
  progress: { step: 1, total: 3 },
  cost_usd: 0.12,
  cancellable: true,
  cancel_requested: false,
};
const failed: Job = {
  id: "j0",
  kind: "benchmarks.refresh",
  target: "",
  status: "failed",
  started_at: "2026-11-29T10:00:00Z",
  finished_at: "2026-11-29T10:00:05Z",
  error: "a API recusou a chave",
  cancellable: false,
  cancel_requested: false,
};
const task = {
  ...taskDefaults,
  id: "t2",
  agent: "codex",
  prompt: "corrigir o login",
  cwd: "/projetos/loja",
  status: "running",
  created_at: now(),
} as Task;
const service = {
  id: "s1", project_id: "p1", name: "API", command: "pnpm dev", cwd: "", env: {},
  created_at: now(), updated_at: now(), status: "running", exit_code: null, pid: 42, port: null, started_at: now(),
} as Service;

beforeEach(() => {
  settings({});
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  vi.spyOn(api, "tasks").mockImplementation(async (_limit, _before, filter) => (filter?.status === "running" ? [task] : []));
  vi.spyOn(api, "taskCounts").mockResolvedValue({ ...taskCountsDefaults, running: 1 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "services").mockResolvedValue([service]);
  vi.spyOn(api, "terminals").mockResolvedValue([{ id: "x1", agent: null, cwd: "/projetos/loja", session_id: null, exit_code: null, task_id: null }]);
  vi.spyOn(api, "jobs").mockResolvedValue([summary, failed]);
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp(path = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [path] }))} />
    </QueryClientProvider>,
  );
}

const settings = (extra: object) =>
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", notifyChannel: "app", ...extra }));

test("sem as faixas, o botão do topo conta o que roda e a Atividade junta jobs, tarefas, serviços e terminais", async () => {
  settings({ toolWindowStripes: false });
  renderApp();
  // Um job, uma tarefa e um serviço.
  const button = await screen.findByRole("button", { name: /Atividade · 3 itens rodando/ });
  fireEvent.click(button);
  const popover = within(await screen.findByRole("dialog", { name: "Atividade" }));
  expect(popover.getByRole("link", { name: /Executando 1/ }).getAttribute("href")).toContain("status=running");
  expect(popover.getByText("Jobs globais · 1")).toBeTruthy();
  fireEvent.click(popover.getByRole("button", { name: "Ver atividade completa" }));
  const panel = within(await screen.findByRole("region", { name: "Atividade" }));

  const jobs = within(panel.getByRole("region", { name: /^Jobs/ }));
  const row = jobs.getByRole("listitem", { name: "Atualização de benchmarks" });
  expect(within(row).getByText("passo 1 de 3")).toBeTruthy();
  expect(within(row).getByText("US$ 0,12")).toBeTruthy();
  expect(within(row).getByRole("progressbar", { name: "Andamento de Atualização de benchmarks" }).getAttribute("aria-valuenow")).toBe("1");

  expect(within(await panel.findByRole("region", { name: /^Tarefas/ })).getByRole("link", { name: /corrigir o login/ })).toBeTruthy();
  expect(within(await panel.findByRole("region", { name: /^Serviços/ })).getByText("API")).toBeTruthy();
  expect(within(await panel.findByRole("region", { name: /^Terminais/ })).getByText("loja")).toBeTruthy();
  const recent = within(panel.getByRole("region", { name: /^Terminados há pouco/ }));
  expect(recent.getByText("a API recusou a chave")).toBeTruthy();
  expect(recent.queryByRole("button", { name: /Cancelar/ })).toBeNull();

  const cancel = vi.spyOn(api, "cancelJob").mockResolvedValue({ ...summary, cancel_requested: true });
  fireEvent.click(within(row).getByRole("button", { name: "Cancelar Atualização de benchmarks" }));
  await waitFor(() => expect(cancel).toHaveBeenCalledWith("j1"));
  expect(await within(row).findByText("Cancelando…")).toBeTruthy();
});

test("o fim de um job pelo WebSocket avisa, mesmo sem a tela que o pediu", async () => {
  settings({ toolWindowStripes: false });
  const success = vi.spyOn(toast, "success");
  renderApp();
  await screen.findByRole("button", { name: /Atividade · 3 itens rodando/ });
  await waitFor(() => expect(vi.mocked(api.jobs)).toHaveBeenCalled());

  FakeSocket.last!.emit("job_changed", { ...summary, status: "done", finished_at: now(), progress: { step: 3, total: 3 } });

  await waitFor(() => expect(success).toHaveBeenCalledWith("Atualização de benchmarks terminou", expect.objectContaining({
    description: "migrar o banco", data: expect.objectContaining({ open: { kind: "activity" } }),
  })));
  expect(await screen.findByRole("button", { name: /Atividade · 2 itens rodando/ })).toBeTruthy();

  // Com o aviso de jobs desligado, a falha só aparece na Atividade.
  settings({ notifyJobs: false, toolWindowStripes: false });
  const error = vi.spyOn(toast, "error");
  const other: Job = { ...summary, id: "j2", target: "task:t9" };
  FakeSocket.last!.emit("job_changed", other);
  FakeSocket.last!.emit("job_changed", { ...other, status: "failed", error: "o modelo caiu", finished_at: now() });
  await screen.findByRole("button", { name: /Atividade · 2 itens rodando/ });
  expect(error).not.toHaveBeenCalled();
});

test("as preferências põem os jobs no mural e na lateral e escondem o botão do topo", async () => {
  vi.spyOn(api, "activeSessions").mockResolvedValue([]);
  vi.spyOn(api, "activity").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  vi.spyOn(api, "serviceProfiles").mockResolvedValue([]);
  vi.spyOn(api, "resourceUsage").mockResolvedValue({ daemon: { rss_bytes: null, cpu_percent: null }, services: {}, sampled_at: "" });

  // Padrão: o mural tem a faixa dos jobs; a lateral, não.
  const first = renderApp("/live");
  const strip = within(await screen.findByRole("region", { name: /1 job em segundo plano/ }));
  expect(strip.getByRole("listitem", { name: "Atualização de benchmarks" })).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Rodando em segundo plano" })).toBeNull();
  first.unmount();

  settings({ liveJobs: false, sidebarJobs: true, showActivityButton: false, toolWindowStripes: false });
  renderApp("/live");
  const side = within(await screen.findByRole("region", { name: "Rodando em segundo plano" }));
  expect(side.getByRole("listitem", { name: "Atualização de benchmarks" })).toBeTruthy();
  expect(screen.queryByRole("region", { name: /job em segundo plano/ })).toBeNull();
  expect(screen.queryByRole("button", { name: /itens rodando/ })).toBeNull();
});

test("a documentação observa só o tipo e horário dos últimos seis eventos enquanto aberta", async () => {
  const client = new QueryClient();
  function Receipts() {
    const events = useBusReceipts();
    return <output>{JSON.stringify(events)}</output>;
  }
  function Monitor({ live }: { live: boolean }) {
    useDaemonSync();
    return live ? <Receipts /> : null;
  }
  const monitor = (live: boolean) => <QueryClientProvider client={client}><Monitor live={live} /></QueryClientProvider>;
  const ui = render(monitor(false));
  const emit = () => FakeSocket.last!.emit("job_changed", summary);
  emit();
  ui.rerender(monitor(true));
  expect(screen.getByRole("status").textContent).toBe("[]");
  for (let i = 0; i < 8; i++) emit();
  await waitFor(() => expect(JSON.parse(screen.getByRole("status").textContent!))
    .toEqual(Array(6).fill({ kind: "job_changed", at: expect.any(String) })));
  ui.rerender(monitor(false));
  await waitFor(() => expect(client.getQueryData(["docs-traffic"])).toBeUndefined());
  emit();
  expect(client.getQueryData(["docs-traffic"])).toBeUndefined();
});

test("com as faixas, a contagem fica no botão da janela e o resumo dentro dela, sem repetir no topo", async () => {
  renderApp();
  // Um job e uma tarefa; os serviços têm o próprio botão.
  const button = await screen.findByRole("button", { name: "Atividade: 2 itens rodando" });
  expect(button.closest("header")).toBeNull();
  expect(screen.queryByRole("button", { name: /Atividade · / })).toBeNull();
  fireEvent.click(button);
  const panel = within(await screen.findByRole("region", { name: "Atividade" }));
  expect(panel.getByRole("link", { name: "Executando 1" }).getAttribute("href")).toContain("status=running");
});

test("clicar num serviço da Atividade abre a janela Serviços nele", async () => {
  vi.mocked(api.services).mockResolvedValue([service, { ...service, id: "s2", name: "Web" }]);
  localStorage.setItem("av.layout.windows", JSON.stringify({ v: 1, windows: {}, visible: { left: "projects", right: "activity", bottom: null }, floating: [] }));
  renderApp();
  const panel = within(await screen.findByRole("region", { name: "Atividade" }));
  fireEvent.click(within(await panel.findByRole("region", { name: /^Serviços/ })).getByRole("button", { name: /Web/ }));
  expect(JSON.parse(localStorage.getItem("av.services.selected")!)).toBe("s2");
});
