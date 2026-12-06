import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { ApiError, api, type SessionStats, type UsageRow } from "@/api";
import { createAppRouter } from "@/router";
import { activeSessionDefaults, finishedJob, usageRowDefaults, taskCountsDefaults } from "@/test/fixtures";
import { sessionDefaults } from "@/test/fixtures";

const agent = createAgent();
const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };

function today() {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

const stats: SessionStats = {
  agent: "codex", id: "s1", models: ["gpt-5.5", "gpt-5.5-mini"],
  tokens: { input: 12000, output: 800, cached: 3000, cache_write: 0 },
  cost_usd: 0.42, cost_estimated: true, api_equivalent_usd: 1.5, plan: "plus",
  messages: 14, tool_calls: 9, tool_errors: 2,
  first_at: "2026-11-24T10:00:00Z", last_at: "2026-11-24T10:05:00Z",
};

function setup({ projects = [project] }: { projects?: (typeof project)[] } = {}) {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "agents").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "sessions").mockResolvedValue({
    sessions: [
      { ...sessionDefaults, agent: "codex", id: "s1", title: "Corrigir o login", cwd: "/projetos/meu app", updated_at_ms: Date.now() - 60_000, archived: false },
      { ...sessionDefaults, agent: "claude_code", id: "s2", title: "Sem custo", cwd: "/projetos/meu app", updated_at_ms: Date.now() - 120_000, archived: false },
    ],
    unreadable: 0,
  });
  vi.spyOn(api, "sessionConversation").mockResolvedValue([]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
}

function renderAt(path = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("a tela de uso troca a origem entre tarefas, sessões e tudo e atualiza as sessões", async () => {
  setup();
  const taskRows: UsageRow[] = [
    { ...usageRowDefaults, day: today(), agent: "claude_code", model: "opus", cwd: "/projetos/meu app", tasks: 3, failed: 1, cost_usd: 4.5, duration_s: 3600 },
  ];
  const sessionRows: UsageRow[] = [
    { ...usageRowDefaults, day: today(), agent: "codex", model: "gpt-5.5", cwd: "/projetos/meu app", tasks: 2, failed: 0, cost_usd: 1.25, duration_s: 600, api_equivalent_usd: 7, source: "session" },
  ];
  const usage = vi.spyOn(api, "usage").mockImplementation(async (_days, source = "tasks") =>
    source === "sessions" ? sessionRows : source === "all" ? [...taskRows, ...sessionRows] : taskRows);
  const scan = vi.spyOn(api, "scanSessions").mockResolvedValue(finishedJob("sessions.scan", { files: 4, updated: 1 }));
  renderAt("/usage");

  const totals = within((await screen.findByText("Custo total")).closest("dl")!);
  await waitFor(() => expect(totals.getByText("US$ 4,50")).toBeTruthy());
  expect(usage).toHaveBeenCalledWith(365);
  // A lateral tem o próprio "Atualizar sessões"; o da tela de uso fica no cabeçalho dela.
  const view = within(screen.getByRole("heading", { name: "Uso e custo" }).closest("section")!);
  expect(view.queryByRole("button", { name: "Atualizar sessões" })).toBeNull();

  {
    const result = await agent.act({ steps: [{ ref: "Origem", action: "setValue", args: ["Sessões"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  // O custo soma o equivalente em API (padrão de Configurações → Custo mostrado).
  await waitFor(() => expect(totals.getByText("~US$ 8,25")).toBeTruthy());
  expect(usage).toHaveBeenCalledWith(365, "sessions");
  expect(totals.getByText("Sessões")).toBeTruthy();
  expect(totals.getByText("inclui ~US$ 7,00 de equivalente em API")).toBeTruthy();
  expect(JSON.parse(localStorage.getItem("av.usage")!)).toMatchObject({ source: "sessions" });

  const calls = usage.mock.calls.length;
  fireEvent.click(view.getByRole("button", { name: "Atualizar sessões" }));
  await waitFor(() => expect(scan).toHaveBeenCalled());
  await waitFor(() => expect(usage.mock.calls.length).toBeGreaterThan(calls));

  {
    const result = await agent.act({ steps: [{ ref: "Origem", action: "setValue", args: ["Tudo"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(totals.getByText("~US$ 12,75")).toBeTruthy());
  expect(usage).toHaveBeenCalledWith(365, "all");
  expect(totals.getByText("Tarefas, sessões e diário")).toBeTruthy();
});

test("a tela de uso mostra o gasto do diário, com o provedor no lugar do agent", async () => {
  setup();
  const journalRows: UsageRow[] = [
    { ...usageRowDefaults, day: today(), agent: null, provider: "opencode.ai", model: "beam-free", cwd: "/projetos/meu app", tasks: 4, failed: 0, cost_usd: 0.4, duration_s: 0, source: "journal" },
    { ...usageRowDefaults, day: today(), agent: "claude_code", provider: "cli:claude_code", model: null, cwd: "/projetos/meu app", tasks: 1, failed: 0, cost_usd: 0.1, duration_s: 0, source: "journal" },
  ];
  const usage = vi.spyOn(api, "usage").mockImplementation(async (_days, source = "tasks") => (source === "journal" ? journalRows : []));
  localStorage.setItem("av.usage", JSON.stringify({ group: "agent" }));
  renderAt("/usage");

  const totals = within((await screen.findByText("Custo total")).closest("dl")!);
  {
    const result = await agent.act({ steps: [{ ref: "Origem", action: "setValue", args: ["Diário"] }] });
    expect(result.ok, result.error?.message).toBe(true);
  }
  await waitFor(() => expect(totals.getByText("US$ 0,50")).toBeTruthy());
  expect(usage).toHaveBeenCalledWith(365, "journal");
  expect(totals.getByText("Resumos e falas")).toBeTruthy();
  // Sem "Atualizar sessões": o diário não vem do indexador.
  const view = within(screen.getByRole("heading", { name: "Uso e custo" }).closest("section")!);
  expect(view.queryByRole("button", { name: "Atualizar sessões" })).toBeNull();
  // Agrupado por agent, a linha da API aparece pelo provedor.
  expect((await screen.findAllByText("opencode.ai")).length).toBeGreaterThan(0);
  expect(screen.getAllByText("Claude Code").length).toBeGreaterThan(0);
});

test("a sessão mostra modelos, custo estimado, equivalente em API, tokens e ferramentas", async () => {
  setup();
  vi.spyOn(api, "sessionStats").mockResolvedValue([stats]);
  const stat = vi.spyOn(api, "sessionStat").mockResolvedValue(stats);
  renderAt("/sessions/codex/s1");

  const panel = within(await screen.findByLabelText("Estatísticas da sessão"));
  const value = (label: string) =>
    panel.getByText(label, { selector: "dt" }).nextElementSibling?.textContent?.replace(/\u00a0/g, " ");
  expect(value("Modelos")).toBe("gpt-5.5, gpt-5.5-mini");
  // Custo = gasto estimado + equivalente em API, com as duas partes ao lado.
  expect(value("Custo")).toBe("~US$ 1,92");
  expect(value("Gasto")).toBe("~US$ 0,42 (estimado pelos tokens)");
  expect(value("Equivalente em API")).toBe("US$ 1,50 (assinatura, não é gasto)");
  expect(panel.getByText("12 mil ent.")).toBeTruthy();
  expect(panel.getByText("3 mil cache")).toBeTruthy();
  expect(panel.getByTitle("800 de saída")).toBeTruthy();
  expect(value("Mensagens")).toBe("14");
  expect(value("Chamadas de ferramenta")).toBe("9 · 2 erros");
  expect(value("Duração")).toBe("5 min 0 s");
  expect(value("Plano")).toBe("plus");
  expect(stat).toHaveBeenCalledWith("codex", "s1");
});

test("a sessão tem o painel de detalhes do chat: ambiente, modelos e custo, alterações e servidores", async () => {
  setup();
  vi.spyOn(api, "sessionStats").mockResolvedValue([stats]);
  vi.spyOn(api, "sessionStat").mockResolvedValue(stats);
  vi.spyOn(api, "projectGit").mockResolvedValue({
    root: project.path, branch: "main", head: null, upstream: null, ahead: 0, behind: 0, staged: 0, unstaged: 1, untracked: 0, conflicted: 0,
  });
  const projectChanges = vi.spyOn(api, "projectChanges").mockResolvedValue({
    files: [{ path: "src/login.ts", change: "modified", old_path: null, additions: 2, deletions: 1, binary: false, truncated: false, patch: "" }],
    omitted: 0, additions: 2, deletions: 1, target_branch: "main",
  });
  vi.spyOn(api, "sessionConversation").mockResolvedValue([
    { type: "user_message", text: "arruma o login", ts: null },
    { type: "tool_call", id: "e1", name: "Edit", input: { file_path: `${project.path}/src/login.ts`, old_string: "a", new_string: "b" }, ts: null },
    { type: "tool_result", id: "e1", output: "ok", is_error: false, ts: null },
  ]);
  vi.spyOn(api, "services").mockResolvedValue([{
    id: "s1", project_id: project.id, name: "API", command: "pnpm dev", cwd: "", env: {}, created_at: "", updated_at: "",
    status: "ready", exit_code: null, pid: 10, port: 5173, started_at: null, started_by: "outra",
  }]);
  renderAt("/sessions/codex/s1");

  const details = await screen.findByRole("complementary", { name: "Detalhes da sessão" });
  expect(within(details).getByText(project.path)).toBeTruthy();
  expect(await within(details).findByText("main")).toBeTruthy();
  expect(within(details).getByRole("button", { name: "Copiar diretório" })).toBeTruthy();
  expect(within(details).getByRole("button", { name: "Copiar branch" })).toBeTruthy();
  expect(within(details).getByLabelText("Estatísticas da sessão")).toBeTruthy();
  const edits = await within(details).findByRole("button", { name: /^Alterações.*Mudou 1 arquivo/ });
  expect(edits.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(edits);
  expect(within(within(details).getByRole("list", { name: "Arquivos que a conversa mudou" })).getByText("src/login.ts")).toBeTruthy();
  fireEvent.click(within(details).getByRole("button", { name: "1 mudança fora de commit na pasta" }));
  const pending = await within(details).findByRole("list", { name: "Arquivos com mudanças fora de commit" });
  expect(within(pending).getByText("src/login.ts")).toBeTruthy();
  expect(projectChanges).toHaveBeenCalledWith(project.id);
  const servers = await within(details).findByRole("list", { name: "Serviços do projeto" });
  expect(within(servers).getByText("API")).toBeTruthy();
  expect(within(servers).queryByText(/iniciado por esta conversa/)).toBeNull();

  fireEvent.click(within(details).getByRole("button", { name: "Esconder os detalhes da sessão" }));
  await waitFor(() => expect(screen.queryByRole("complementary", { name: "Detalhes da sessão" })).toBeNull());
  fireEvent.click(screen.getByRole("button", { name: "Mostrar os detalhes da sessão" }));
  expect(await screen.findByRole("complementary", { name: "Detalhes da sessão" })).toBeTruthy();
});

test("na sessão do terminal o rascunho de serviço do agent também vira cartão, pelo projeto da pasta", async () => {
  setup();
  vi.spyOn(api, "sessionStats").mockResolvedValue([stats]);
  vi.spyOn(api, "sessionStat").mockResolvedValue(stats);
  vi.spyOn(api, "services").mockResolvedValue([]);
  vi.spyOn(api, "system").mockResolvedValue({ shell: "/bin/bash", shell_kind: "posix" } as Awaited<ReturnType<typeof api.system>>);
  vi.spyOn(api, "serviceSuggestions").mockResolvedValue([]);
  vi.spyOn(api, "serviceProfiles").mockResolvedValue([]);
  const service = { name: "Front", command: "pnpm dev", cwd: "web", env: {}, env_file: null, health_url: null, prepare: null };
  const create = vi.spyOn(api, "createService").mockResolvedValue({
    ...service, id: "s9", project_id: project.id, created_at: "", updated_at: "",
    status: "stopped", exit_code: null, pid: null, port: null, started_at: null, started_by: null,
  });
  vi.spyOn(api, "sessionConversation").mockResolvedValue([
    { type: "user_message", text: "sobe o front", ts: null },
    { type: "tool_call", id: "p1", name: "mcp__agent-vision__service_propose", input: { name: "Front", command: "pnpm dev" }, ts: null },
    { type: "tool_result", id: "p1", is_error: false, ts: null, output: JSON.stringify({ message: "Rascunho", service, existing: false, notes: null }) },
  ]);
  renderAt("/sessions/codex/s1");

  const card = await screen.findByRole("region", { name: "Rascunho do serviço Front" });
  expect(within(card).getByText(/meu app/)).toBeTruthy();
  fireEvent.click(await within(card).findByRole("button", { name: "Revisar e salvar" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo serviço" }));
  fireEvent.click(dialog.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(create).toHaveBeenCalled());
  expect(create.mock.calls[0]).toEqual([project.id, service]);
});

test("com \"só o gasto real\", a sessão mostra só o gasto como custo", async () => {
  setup();
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", costDisplay: "spent" }));
  vi.spyOn(api, "sessionStats").mockResolvedValue([stats]);
  vi.spyOn(api, "sessionStat").mockResolvedValue(stats);
  renderAt("/sessions/codex/s1");

  const panel = within(await screen.findByLabelText("Estatísticas da sessão"));
  const value = (label: string) =>
    panel.getByText(label, { selector: "dt" }).nextElementSibling?.textContent?.replace(/\u00a0/g, " ");
  expect(value("Custo")).toBe("~US$ 0,42 (estimado pelos tokens)");
  expect(value("Equivalente em API")).toBe("US$ 1,50 (assinatura, não é gasto)");
  expect(panel.queryByText("Gasto", { selector: "dt" })).toBeNull();
});

test("a sessão ainda não indexada avisa em vez de mostrar estatísticas", async () => {
  setup();
  vi.spyOn(api, "sessionStats").mockResolvedValue([]);
  vi.spyOn(api, "sessionStat").mockRejectedValue(new ApiError("não encontrada", 404));
  renderAt("/sessions/codex/s1");

  expect(await screen.findByText("Ainda não indexada")).toBeTruthy();
  expect(screen.queryByLabelText("Estatísticas da sessão")).toBeNull();
});

test("a lista de sessões mostra o custo de quem tem, com uma consulta só", async () => {
  setup();
  const all = vi.spyOn(api, "sessionStats").mockResolvedValue([stats, { ...stats, agent: "claude_code", id: "s2", cost_usd: null, api_equivalent_usd: null }]);
  const one = vi.spyOn(api, "sessionStat");
  localStorage.setItem("av.sidebar", JSON.stringify({ open: { p1: true } }));
  renderAt("/");

  const list = await screen.findByRole("listbox", { name: /sessões/i });
  const item = within(list).getByRole("option", { name: /Corrigir o login/ });
  expect(await within(item).findByLabelText("Custo da sessão: ~US$ 1,92")).toBeTruthy();
  expect(within(item).getByText("~US$ 1,92")).toBeTruthy();
  const other = within(list).getByRole("option", { name: /Sem custo/ });
  expect(within(other).queryByText(/US\$/)).toBeNull();
  expect(all).toHaveBeenCalledTimes(1);
  expect(one).not.toHaveBeenCalled();
});

test("o ao vivo lista as sessões ativas e abre a sessão ao clicar", async () => {
  setup();
  vi.spyOn(api, "sessionStats").mockResolvedValue([]);
  vi.spyOn(api, "sessionStat").mockResolvedValue(stats);
  const active = vi.spyOn(api, "activeSessions").mockResolvedValue([
    { ...activeSessionDefaults, agent: "codex", id: "s1", cwd: "/projetos/meu app", title: "Corrigir o login", last_event_at: new Date(Date.now() - 3 * 60_000).toISOString() },
    { ...activeSessionDefaults, agent: "claude_code", id: "s9", cwd: null, title: null, last_event_at: new Date().toISOString() },
  ]);
  const router = renderAt("/live");

  const list = await screen.findByRole("list", { name: "Mural ao vivo" });
  const first = await within(list).findByRole("link", { name: /Corrigir o login/ });
  expect(first.textContent).toContain("Codex");
  const card = within(list).getByRole("listitem", { name: "Corrigir o login" });
  expect(card.textContent).toContain("meu app");
  expect(card.textContent).toContain("há 3 min");
  const second = within(list).getByRole("listitem", { name: "Sessão sem título" });
  expect(second.textContent).toContain("agora");
  expect(active).toHaveBeenCalledWith(5);

  fireEvent.click(first);
  await waitFor(() => expect(router.state.location.pathname).toBe("/sessions/codex/s1"));
});
