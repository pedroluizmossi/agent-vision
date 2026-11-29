import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { afterEach, expect, test, vi } from "vitest";
import { api, type JournalEntry, type SummaryEstimate, type Task } from "@/api";
import { createAppRouter } from "@/router";
import { finishedJob, taskDefaults } from "@/test/fixtures";

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const task: Task = { ...taskDefaults,
  id: "aaaaaaaa-1111-2222-3333-444444444444", agent: "claude_code", prompt: "rodar a migração", cwd: "/projetos/meu app",
  role: null, model: null, autonomy: "edit", created_at: "2026-11-24T10:00:00Z", started_at: "2026-11-24T10:00:00Z",
  finished_at: "2026-11-24T10:05:00Z", exit_code: 0, session_id: "s1", cost_usd: 0.3, retry_of: null,
  status: "completed", summary: "pronto", turns: 1,
};

const estimate: SummaryEstimate = {
  provider: { kind: "openai", name: "opencode.ai", model: "beam-free", external: true },
  items: 12, chars: 3000, chunks: 1, calls: 1, input_tokens: 1900, output_tokens: 4000, cost_usd: 0.0123,
  update: false, since: null, blocked: null,
};

const entry: JournalEntry = {
  id: "e1", level: "summary", target: { kind: "task", task_id: task.id }, project: "/projetos/meu app",
  text: "Pedido:\n- Migrar o banco", until: 9, version: 1, model: "beam-free", provider: "opencode.ai", external: true,
  cost_usd: 0.01, cost_estimated: false, tokens_in: 1800, tokens_out: 200, created_at: "2026-11-24T10:06:00Z",
  data: {
    requested: [{ text: "Migrar o banco", sources: [1] }],
    done: [{ text: "Criei a migração 042", sources: [5, 7] }],
    decisions: [], pending: [{ text: "Rodar em homologação", sources: [] }], files: [], tests: [], risks: [],
  },
};

function setup() {
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 1, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: [`/tasks/${task.id}`] }))} /></QueryClientProvider>);
}

test("o resumo da tarefa só roda depois da estimativa, avisa que sai da máquina e exporta rascunho de PR", async () => {
  let stored: JournalEntry[] = [];
  const journal = vi.spyOn(api, "journal").mockImplementation(async () => stored);
  const estimateCall = vi.spyOn(api, "estimateSummary").mockResolvedValue(estimate);
  const create = vi.spyOn(api, "createSummary").mockImplementation(async () => {
    stored = [entry];
    return finishedJob("journal.summary", { entry_id: entry.id }, `task:${task.id}`);
  });
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  setup();

  fireEvent.click(await screen.findByText("Resumo"));
  expect(await screen.findByText(/Ainda sem resumo/)).toBeTruthy();
  expect(journal).toHaveBeenCalledWith({ task: task.id, level: "summary", limit: 50 });
  expect(create).not.toHaveBeenCalled();

  fireEvent.click(screen.getByRole("button", { name: "Resumir" }));
  const dialog = await screen.findByRole("alertdialog", { name: "Resumir?" });
  expect(await within(dialog).findByText("A evidência vai para opencode.ai, fora desta máquina.")).toBeTruthy();
  expect(within(dialog).getByText(/beam-free/)).toBeTruthy();
  expect(estimateCall).toHaveBeenCalledWith({ kind: "task", task_id: task.id }, false);
  fireEvent.click(within(dialog).getByRole("button", { name: "Resumir" }));

  await waitFor(() => expect(create).toHaveBeenCalledWith({ kind: "task", task_id: task.id }, false, "pt-BR"));
  const summary = await screen.findByRole("region", { name: "Feito" });
  expect(within(summary).getByText("Criei a migração 042")).toBeTruthy();
  expect(within(summary).getByLabelText("Fontes: 5, 7")).toBeTruthy();
  expect(screen.getByText(/enviado para fora da máquina/)).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Exportar" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Copiar como rascunho de descrição de PR" }));
  await waitFor(() => expect(writeText).toHaveBeenCalled());
  const draft = writeText.mock.calls[0]![0] as string;
  expect(draft.startsWith("# rodar a migração")).toBe(true);
  expect(draft).toContain("## Pendências\n\n- Rodar em homologação");

  // Com resumo, o botão vira Atualizar (lê só o que veio depois).
  fireEvent.click(screen.getByRole("button", { name: "Atualizar" }));
  await screen.findByRole("alertdialog", { name: "Atualizar o resumo?" });
  expect(estimateCall).toHaveBeenLastCalledWith({ kind: "task", task_id: task.id }, true);
});

test("estimativa bloqueada (projeto que recusa provedor externo) não deixa rodar", async () => {
  vi.spyOn(api, "journal").mockResolvedValue([]);
  vi.spyOn(api, "estimateSummary").mockResolvedValue({ ...estimate, blocked: "O projeto meu app recusa provedor externo no diário; use um modelo local ou uma CLI." });
  const create = vi.spyOn(api, "createSummary");
  setup();

  fireEvent.click(await screen.findByText("Resumo"));
  fireEvent.click(await screen.findByRole("button", { name: "Resumir" }));
  const dialog = await screen.findByRole("alertdialog", { name: "Resumir?" });
  expect(await within(dialog).findByText(/recusa provedor externo/)).toBeTruthy();
  // O aviso de saída da máquina some: nada vai sair.
  expect(within(dialog).queryByText(/fora desta máquina/)).toBeNull();
  expect((within(dialog).getByRole("button", { name: "Resumir" }) as HTMLButtonElement).disabled).toBe(true);
  expect(create).not.toHaveBeenCalled();
});

test("o panorama do projeto mostra quantas origens não têm resumo, roda depois da confirmação e o projeto pode recusar provedor externo", async () => {
  const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "templates").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "usage").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  const update = vi.spyOn(api, "updateProject").mockImplementation(async (_id, body) => ({ ...project, ...body }));
  let stored: JournalEntry[] = [];
  vi.spyOn(api, "journal").mockImplementation(async () => stored);
  const estimateOverview = vi.spyOn(api, "estimateOverview").mockResolvedValue({
    provider: { kind: "cli", name: "cli:claude_code", model: null, external: false },
    sources: [
      { target: { kind: "task", task_id: "t1" }, title: "migrar o banco", at: "2026-11-24T00:00:00Z", summarized: true },
      { target: { kind: "task", task_id: "t2" }, title: "corrigir login", at: "2026-11-24T01:00:00Z", summarized: false },
    ],
    missing: 1, summaries: null, input_tokens: 1500, output_tokens: 4000, cost_usd: null, blocked: null,
  });
  const create = vi.spyOn(api, "createOverview").mockImplementation(async () => {
    stored = [{ ...entry, id: "o1", level: "overview", target: { kind: "project", project_id: "p1", from: "", to: "" }, text: "## Feito\n\n- Migração do banco", provider: "cli:claude_code", model: null, external: false,
      data: { format: "standup", summarized: [], from_evidence: [{ kind: "task", task_id: "t2" }],
        failed: [{ target: { kind: "task", task_id: "t2" }, title: "corrigir login", error: "a resposta parou no limite de 8000 tokens" }] } }];
    return finishedJob("journal.overview", { entry_id: "o1" }, "project:p1");
  });
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/projects/p1"] }))} /></QueryClientProvider>);

  const section = within((await screen.findByRole("heading", { name: "Panorama" })).closest("section")!);
  fireEvent.click(section.getByRole("button", { name: "Gerar panorama" }));
  const dialog = await screen.findByRole("alertdialog", { name: "Gerar o panorama?" });
  expect(await within(dialog).findByText("2 tarefas e sessões no período; 1 sem resumo.")).toBeTruthy();
  expect(within(dialog).getByText("1 item sem resumo entra pela evidência encurtada.")).toBeTruthy();
  expect(estimateOverview).toHaveBeenCalledWith(expect.objectContaining({ project_id: "p1", format: "standup", missing: "evidence" }));
  fireEvent.click(within(dialog).getByRole("button", { name: "Resumir" }));
  await waitFor(() => expect(create).toHaveBeenCalledWith(expect.objectContaining({ project_id: "p1", language: "pt-BR" })));
  expect(await section.findByText("Migração do banco")).toBeTruthy();
  // A origem cujo resumo falhou entrou pela evidência, com o motivo.
  const note = within(section.getByRole("note"));
  expect(note.getByText("1 origem não pôde ser resumida e entrou pela evidência encurtada:")).toBeTruthy();
  expect(note.getByText(/a resposta parou no limite de 8000 tokens/)).toBeTruthy();

  fireEvent.click(section.getByRole("switch", { name: /recusa provedor externo/ }));
  await waitFor(() => expect(update).toHaveBeenCalledWith("p1", { local_summaries: true }));
});

test("o mural carrega as falas gravadas no diário ao abrir", async () => {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue({ queued: 0, running: 0, completed: 0, failed: 0, cancelled: 0, review: 0 });
  vi.spyOn(api, "projects").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "activeSessions").mockResolvedValue([]);
  vi.spyOn(api, "activity").mockResolvedValue([]);
  vi.spyOn(api, "recentEvents").mockResolvedValue([]);
  vi.spyOn(api, "sessions").mockResolvedValue({ sessions: [], unreadable: 0 });
  vi.spyOn(api, "resourceUsage").mockResolvedValue({ daemon: { rss_bytes: null, cpu_percent: null }, services: {}, sampled_at: "" });
  const journal = vi.spyOn(api, "journal").mockResolvedValue([
    { ...entry, id: "f1", level: "speech", target: { kind: "session", agent: "codex", session_id: "s9" }, text: "O agente informou: a migração passou.", data: null, version: 0 },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", liveNarrationMode: "text" }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={createAppRouter(createMemoryHistory({ initialEntries: ["/live"] }))} /></QueryClientProvider>);

  expect(await screen.findByText("O agente informou: a migração passou.")).toBeTruthy();
  expect(journal).toHaveBeenCalledWith({ level: "speech", limit: 40 });
});
