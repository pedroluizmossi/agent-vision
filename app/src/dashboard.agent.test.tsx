import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type Project, type Task, type UsageRow } from "@/api";
import { createAppRouter } from "@/router";
import { taskDefaults, usageRowDefaults } from "@/test/fixtures";

const agent = createAgent();

const projects: Project[] = [
  { id: "p1", name: "app", path: "/home/dev/app", created_at: "2026-11-24T00:00:00Z" },
  { id: "p2", name: "lib", path: "/home/dev/lib", created_at: "2026-11-24T00:00:00Z" },
];

const created: Task = { ...taskDefaults,
  id: "99999999-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: "corrija o teste",
  cwd: "/home/dev/lib",
  role: null,
  model: null,
  autonomy: "read_only",
  status: "queued",
  created_at: "2026-11-24T00:00:00Z",
  started_at: null,
  finished_at: null,
  exit_code: null,
  session_id: null,
  cost_usd: null,
  summary: null,
  retry_of: null,
  turns: 0,
};

const usage: UsageRow[] = [
  { ...usageRowDefaults, day: "2026-11-24", agent: "claude_code", model: "opus", cwd: "/home/dev/app", tasks: 3, failed: 1, cost_usd: 3, duration_s: 300 },
  { ...usageRowDefaults, day: "2026-11-23", agent: "claude_code", model: null, cwd: "/home/dev/app", tasks: 1, failed: 0, cost_usd: 1, duration_s: 100 },
  { ...usageRowDefaults, day: "2026-11-23", agent: "codex", model: null, cwd: "/home/dev/lib", tasks: 2, failed: 0, cost_usd: 0.5, duration_s: 90 },
];

class FakeSocket {
  onopen: (() => void) | null = null;
  onmessage: ((m: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
    queueMicrotask(() => this.onopen?.());
  }
  close() {}
}

beforeEach(() => {
  localStorage.clear();
  localStorage.setItem(
    "av.settings",
    JSON.stringify({ language: "pt-BR", agent: "codex", autonomy: "read_only" }),
  );
  vi.restoreAllMocks();
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(created);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "", binary: "claude", path: null, available: true },
    { kind: "codex", label: "", binary: "codex", path: null, available: true },
    { kind: "omp", label: "", binary: "omp", path: null, available: true },
  ]);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "terminals").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "usage").mockResolvedValue(usage);
});

afterEach(() => vi.unstubAllGlobals());

function renderApp() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/"] }));
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

test("delegar rápido envia com o agent padrão, no último projeto usado, e abre a tarefa", async () => {
  localStorage.setItem("av.lastProject", JSON.stringify("p2"));
  const submit = vi.spyOn(api, "submit").mockResolvedValue(created);
  const router = renderApp();
  const quick = within(await screen.findByRole("region", { name: "Delegar rápido" }));
  await waitFor(() => expect(quick.getByRole("combobox", { name: "Projeto" }).textContent).toContain("lib"));
  expect(quick.getByText("Codex")).toBeTruthy();
  expect(quick.getByText("Somente leitura")).toBeTruthy();

  const send = quick.getByRole("button", { name: "Enviar" }) as HTMLButtonElement;
  expect(send.disabled).toBe(true);
  await act(async () => {
    const result = await agent.act({
      steps: [{ ref: "Pedido rápido", action: "setValue", args: ["corrija o teste"] }],
    });
    expect(result.ok, result.error?.message).toBe(true);
  });
  expect(send.disabled).toBe(false);
  fireEvent.keyDown(quick.getByRole("textbox", { name: "Pedido rápido" }), { key: "Enter", ctrlKey: true });

  await waitFor(() =>
    expect(submit).toHaveBeenCalledWith({
      agent: "codex",
      prompt: "corrija o teste",
      cwd: "/home/dev/lib",
      autonomy: "read_only",
    }),
  );
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${created.id}`));
  expect(localStorage.getItem("av.lastProject")).toBe(JSON.stringify("p2"));
});

test("delegar rápido troca de projeto pelo seletor e mostra o erro do daemon", async () => {
  const submit = vi.spyOn(api, "submit").mockRejectedValue(new ApiError("falhou no daemon", 500));
  renderApp();
  const quick = within(await screen.findByRole("region", { name: "Delegar rápido" }));
  await waitFor(() => expect(quick.getByRole("combobox", { name: "Projeto" }).textContent).toContain("app"));
  await act(async () => {
    const result = await agent.act({
      steps: [
        { ref: "Projeto", action: "setValue", args: ["p2"] },
        { ref: "Pedido rápido", action: "setValue", args: ["revise"] },
      ],
    });
    expect(result.ok, result.error?.message).toBe(true);
  });
  fireEvent.click(quick.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ cwd: "/home/dev/lib", prompt: "revise" })));
  expect(await quick.findByText("falhou no daemon")).toBeTruthy();
});

test("delegar rápido com o toggle Total envia com autonomia total e avisa", async () => {
  const submit = vi.spyOn(api, "submit").mockResolvedValue(created);
  renderApp();
  const quick = within(await screen.findByRole("region", { name: "Delegar rápido" }));
  await waitFor(() => expect(quick.getByRole("combobox", { name: "Projeto" }).textContent).toContain("app"));
  const toggle = quick.getByRole("switch", { name: "Autonomia total nesta tarefa" });
  expect(toggle.getAttribute("aria-checked")).toBe("false");
  fireEvent.click(toggle);
  expect(toggle.getAttribute("aria-checked")).toBe("true");
  expect(quick.getByText("Sem sandbox nem aprovações. Use com cuidado.")).toBeTruthy();
  await act(async () => {
    const result = await agent.act({ steps: [{ ref: "Pedido rápido", action: "setValue", args: ["limpe tudo"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  });
  fireEvent.click(quick.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(submit).toHaveBeenCalledWith(expect.objectContaining({ prompt: "limpe tudo", autonomy: "full" })));
});

test("mais opções abre o diálogo completo de delegar", async () => {
  renderApp();
  const quick = within(await screen.findByRole("region", { name: "Delegar rápido" }));
  await waitFor(() => expect((quick.getByRole("button", { name: "Mais opções" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(quick.getByRole("button", { name: "Mais opções" }));
  expect(await screen.findByRole("dialog", { name: "Delegar tarefa" })).toBeTruthy();
});

test("com o agent padrão ausente, o delegar rápido não envia e aponta para mais opções", async () => {
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "codex", label: "", binary: "codex", path: null, available: false }]);
  const submit = vi.spyOn(api, "submit");
  renderApp();
  const quick = within(await screen.findByRole("region", { name: "Delegar rápido" }));
  await quick.findByText("Codex não está instalado. Escolha outro agent em Mais opções.");
  await act(async () => {
    await agent.act({ steps: [{ ref: "Pedido rápido", action: "setValue", args: ["algo"] }] });
  });
  expect((quick.getByRole("button", { name: "Enviar" }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.keyDown(quick.getByRole("textbox", { name: "Pedido rápido" }), { key: "Enter", ctrlKey: true });
  expect(submit).not.toHaveBeenCalled();
  expect((quick.getByRole("button", { name: "Mais opções" }) as HTMLButtonElement).disabled).toBe(false);
});

test("desempenho dos agents mostra sucesso, custo e tempo médios por agent e por modelo", async () => {
  renderApp();
  const perf = within(await screen.findByRole("region", { name: "Desempenho dos agents" }));
  expect(perf.getByText("Últimos 30 dias.")).toBeTruthy();
  const byAgent = within(await perf.findByRole("list", { name: "Por agent" }));
  const claude = within(byAgent.getByRole("listitem", { name: "Claude Code" }));
  expect(claude.getByText("4 tarefas")).toBeTruthy();
  expect(claude.getByText("75%")).toBeTruthy();
  expect(claude.getByText("US$ 1,00")).toBeTruthy();
  expect(claude.getByText("1 min 40 s")).toBeTruthy();
  const codex = within(byAgent.getByRole("listitem", { name: "Codex" }));
  expect(codex.getByText("100%")).toBeTruthy();

  const byModel = within(perf.getByRole("list", { name: "Modelos mais usados" }));
  expect(byModel.getAllByRole("listitem").map((item) => item.getAttribute("aria-label"))).toEqual([
    "opus",
    "Modelo padrão da CLI",
    "Modelo padrão da CLI",
  ]);
  expect(api.usage).toHaveBeenCalledWith(30);
});

test("os blocos novos aparecem no personalizar e podem ser escondidos", async () => {
  renderApp();
  await screen.findByRole("region", { name: "Delegar rápido" });
  fireEvent.click(screen.getByRole("button", { name: "Personalizar" }));
  const editor = within(await screen.findByRole("group", { name: "Layout da visão geral" }));
  expect(editor.getByText("Delegar rápido")).toBeTruthy();
  fireEvent.click(editor.getByRole("button", { name: "Mostrar Desempenho dos agents" }));
  fireEvent.click(screen.getByRole("button", { name: "Concluir" }));
  await screen.findByRole("region", { name: "Delegar rápido" });
  expect(screen.queryByRole("region", { name: "Desempenho dos agents" })).toBeNull();
  expect(JSON.parse(localStorage.getItem("av.layout.home")!).hidden).toEqual(["agentStats"]);
});
