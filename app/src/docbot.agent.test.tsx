import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import {
  api,
  ApiError,
  type Analysis,
  type Bot,
  type BotLink,
  type DocRequest,
  type Gap,
  type Project,
  type RequestDetail,
} from "@/api";
import { runAction } from "@/lib/actions";
import { BOT_POLL_MS } from "@/lib/daemon";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();
const now = "2026-12-01T10:00:00Z";

const projects: Project[] = [
  { id: "p-api", name: "api", path: "/src/api", created_at: now },
  { id: "p-docs", name: "docs", path: "/src/docs", created_at: now },
  { id: "p-sdk", name: "sdk", path: "/src/sdk", created_at: now },
];

const linkDocs: BotLink = {
  id: "l1",
  from_project: "p-api",
  to_project: "p-docs",
  role: "portal",
  read: ["content/**/*.md"],
  surface: ["src/auth/**"],
  edit: "propose",
  ceiling: "edit",
  publish: "on_source_release",
  instructions: "",
};
const linkSdk: BotLink = { ...linkDocs, id: "l2", to_project: "p-sdk", role: "sdk", read: [] };

const bot: Bot = {
  id: "b1",
  name: "Documentação",
  kind: "docs",
  analyst_preset_id: null,
  editor_preset_id: null,
  paused: false,
  links: [linkDocs, linkSdk],
  created_at: now,
  updated_at: now,
};

const request: DocRequest = {
  id: "r1",
  bot_id: "b1",
  pull: { owner: "acme", repo: "api", number: 42 },
  title: "Encurta o TTL do access token",
  source_project: "p-api",
  state: "open",
  head_sha: "9f3c2a1aaaaaaa",
  merge_sha: null,
  release_tag: null,
  verdict: "needs_update",
  created_at: now,
  updated_at: now,
  version: 1,
};

const analysis: Analysis = {
  id: "a1",
  request_id: "r1",
  bot_id: "b1",
  head_sha: "9f3c2a1aaaaaaa",
  base_sha: "51be7d0bbbbbbb",
  generation: 0,
  status: "done",
  targets: [
    { project_id: "p-api", name: "api", role: "", sha: "9f3c2a1aaaaaaa", files: 1, truncated: false, remote_sha: null, state: "consulted_silent", error: null },
    { project_id: "p-docs", name: "docs", role: "portal", sha: "a17e0c4ccccccc", files: 212, truncated: false, remote_sha: null, state: "needs_update", error: null },
    { project_id: "p-sdk", name: "sdk", role: "sdk", sha: null, files: 0, truncated: false, remote_sha: null, state: "unreachable", error: "commit não encontrado no checkout local" },
  ],
  report: {
    verdict: "needs_update",
    summary: "O TTL do access token caiu de 24 h para 1 h.",
    facts: [{
      subject: "Validade do access token",
      before: "24 h",
      after: "1 h",
      evidence: [{ project_id: "p-api", sha: "9f3c2a1aaaaaaa", path: "src/auth/token.rs", start_line: 40, end_line: 40, quote: "Duration::from_secs(3600)" }],
    }],
    gaps: [],
    covered: [],
    no_impact_reason: null,
    missing: [],
  },
  rejected: [{
    citation: { project_id: "p-docs", sha: "a17e0c4ccccccc", path: "content/faq.md", start_line: 3, end_line: 3, quote: "expira em 24 horas" },
    reason: "a citação não está no arquivo",
  }],
  error: null,
  agent: "claude_code",
  model: "claude-opus-5-5",
  cost_usd: 0.18,
  cost_estimated: false,
  started_at: now,
  finished_at: now,
  superseded_by: null,
};

const gap: Gap = {
  id: "g1",
  request_id: "r1",
  bot_id: "b1",
  link: linkDocs,
  target_project: "p-docs",
  path: "content/auth/tokens.md",
  start_line: 41,
  end_line: 43,
  quote: "O access token é válido por 24 horas.",
  subject: "Validade do access token",
  fingerprint: "f1",
  why: "Contradiz diretamente o novo TTL de 1 h.",
  proposal: "O access token é válido por 1 hora.",
  derived: true,
  state: "open",
  first_analysis: "a1",
  last_analysis: "a1",
  last_sha: "9f3c2a1aaaaaaa",
  target_sha: "a17e0c4ccccccc",
  work_item_id: null,
  task_id: null,
  after_gap: null,
  published: null,
  files: [],
  note: null,
  feedback: null,
  created_at: now,
  updated_at: now,
  version: 1,
};

const detail: RequestDetail = { request, analyses: [analysis], gaps: [gap] };

function setupDaemon() {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
  ]);
  vi.spyOn(api, "bots").mockResolvedValue([bot]);
  vi.spyOn(api, "bot").mockResolvedValue(bot);
  vi.spyOn(api, "botRequests").mockResolvedValue([request]);
  vi.spyOn(api, "botRequest").mockResolvedValue(detail);
  vi.spyOn(api, "botPending").mockResolvedValue([{ request, gaps: [gap] }]);
  vi.spyOn(api, "botEvents").mockResolvedValue([
    { id: 1, bot_id: "b1", request_id: "r1", gap_id: null, at: now, kind: "analysis_done", text: "precisa atualizar (1 lugar)" },
  ]);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
}

function renderApp(path = "/") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

afterEach(() => {
  vi.useRealTimers();
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("Configurações → Bots: cria um bot com vínculo e confere o padrão antes de salvar", async () => {
  setupDaemon();
  vi.spyOn(api, "bots").mockResolvedValue([]);
  const create = vi.spyOn(api, "createBot").mockImplementation(async (input) => ({
    ...bot,
    name: input.name,
    links: input.links.map((l, i) => ({ ...l, id: `novo-${i}` })),
  }));
  renderApp();
  fireEvent.click(await screen.findByRole("button", { name: "Configurações" }));
  const settings = await screen.findByRole("dialog", { name: "Configurações" });
  fireEvent.click(within(settings).getByRole("tab", { name: "Bots" }));
  expect(await within(settings).findByText(/Nenhum bot ainda/)).toBeTruthy();

  fireEvent.click(within(settings).getByRole("button", { name: "Novo bot" }));
  const form = await screen.findByRole("dialog", { name: "Novo bot" });
  fireEvent.input(within(form).getByRole("textbox", { name: "Nome" }), { target: { value: "Docs" } });
  fireEvent.click(within(form).getByRole("button", { name: "Adicionar vínculo" }));
  const link = within(await within(form).findByRole("group", { name: "Vínculo 1" }));
  // Espera os projetos chegarem antes de escolher.
  await waitFor(() => expect(api.projects).toHaveBeenCalled());
  const chosen = await agent.act({
    steps: [
      { ref: "Vínculo 1 > Projeto de origem", action: "setValue", args: ["api"] },
      { ref: "Vínculo 1 > Projeto de destino", action: "setValue", args: ["docs"] },
    ],
  });
  expect(chosen.ok, chosen.error?.message).toBe(true);
  fireEvent.input(link.getByRole("textbox", { name: "Papel" }), { target: { value: "portal" } });

  // O padrão inválido aparece enquanto digita, com a regra do daemon.
  const read = link.getByRole("textbox", { name: "O que o analista lê no destino" });
  fireEvent.input(read, { target: { value: "content/**/*.md\n/abs/**" } });
  expect(link.getByText("O padrão é relativo à raiz do repositório, com /: /abs/**")).toBeTruthy();
  fireEvent.click(within(form).getByRole("button", { name: "Salvar" }));
  expect(create).not.toHaveBeenCalled();

  fireEvent.input(read, { target: { value: "content/**/*.md\n\ncontent/**/*.mdx" } });
  expect(link.queryByText(/relativo à raiz/)).toBeNull();
  fireEvent.click(within(form).getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(create).toHaveBeenCalledTimes(1));
  expect(create.mock.calls[0]![0]).toEqual({
    name: "Docs",
    analyst_preset_id: undefined,
    editor_preset_id: undefined,
    paused: false,
    links: [{
      from_project: "p-api",
      to_project: "p-docs",
      role: "portal",
      read: ["content/**/*.md", "content/**/*.mdx"],
      surface: [],
      edit: "propose",
      ceiling: "edit",
      publish: "on_source_release",
      instructions: "",
    }],
  });
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Novo bot" })).toBeNull());
});

test("analisar PR pela paleta abre o parecer com a lacuna e o destino não consultado", async () => {
  setupDaemon();
  const analyze = vi.spyOn(api, "analyzeDocPull").mockResolvedValue({ request, job: null });
  const router = renderApp();
  await screen.findByRole("button", { name: "Configurações" });

  expect(runAction("docbot.analyze")).toBe(true);
  const dialog = within(await screen.findByRole("dialog", { name: "Analisar PR" }));
  fireEvent.input(dialog.getByRole("textbox", { name: "URL do PR" }), { target: { value: "https://github.com/acme/api/pull/42" } });
  expect(dialog.getByText("Vai analisar acme/api#42.")).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Analisar" }));
  await waitFor(() => expect(analyze).toHaveBeenCalledWith("b1", { url: "https://github.com/acme/api/pull/42", force: undefined }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/bots/b1"));
  expect(router.state.location.search).toEqual({ request: "r1" });

  const report = within(await screen.findByRole("article", { name: "Parecer de acme/api#42" }));
  expect(report.getByText("analisado @9f3c2a1")).toBeTruthy();
  expect(report.getAllByText("Precisa atualizar").length).toBeGreaterThan(0);

  // "Não consultado" (não deu para ler) é diferente de "consultado, sem menção".
  const sdk = within(report.getByRole("listitem", { name: "sdk" }));
  expect(sdk.getByText("Não consultado")).toBeTruthy();
  expect(sdk.getByText("commit não encontrado no checkout local")).toBeTruthy();
  expect(within(report.getByRole("listitem", { name: "api" })).getByText("Consultado, sem menção")).toBeTruthy();
  expect(within(report.getByRole("listitem", { name: "docs" })).getByText("212 arquivos lidos @a17e0c4")).toBeTruthy();

  const card = within(report.getByRole("listitem", { name: "docs · Validade do access token" }));
  expect(card.getByText("content/auth/tokens.md:41-43 @a17e0c4")).toBeTruthy();
  expect(card.getByText("O access token é válido por 24 horas.")).toBeTruthy();
  expect(card.getByText("promessa derivada")).toBeTruthy();
  expect(card.getByText("O access token é válido por 1 hora.")).toBeTruthy();
  expect(report.getByText("1 citação recusada")).toBeTruthy();
  expect(await report.findByText("precisa atualizar (1 lugar)")).toBeTruthy();
});

test("preparar edição, ignorar com motivo e publicar com o aviso da política", async () => {
  setupDaemon();
  const prepare = vi.spyOn(api, "prepareGap").mockResolvedValue({ ...gap, state: "preparing", task_id: "t1" });
  const ignore = vi.spyOn(api, "ignoreGap").mockResolvedValue({ ...gap, state: "ignored", note: "texto histórico" });
  renderApp("/bots/b1?request=r1");
  const report = within(await screen.findByRole("article", { name: "Parecer de acme/api#42" }));
  const card = within(report.getByRole("listitem", { name: "docs · Validade do access token" }));

  const pressed = await agent.act({ steps: [{ ref: "Preparar edição", action: "press" }] });
  expect(pressed.ok, pressed.error?.message).toBe(true);
  await waitFor(() => expect(prepare).toHaveBeenCalledWith("g1"));

  fireEvent.click(card.getByRole("button", { name: "Ignorar" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Ignorar lacuna" }));
  const confirm = dialog.getByRole("button", { name: "Ignorar" });
  expect(confirm).toHaveProperty("disabled", true);
  fireEvent.input(dialog.getByRole("textbox", { name: "Motivo" }), { target: { value: "texto histórico" } });
  fireEvent.click(confirm);
  await waitFor(() => expect(ignore).toHaveBeenCalledWith("g1", "texto histórico"));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Ignorar lacuna" })).toBeNull());

  // Pronta para publicar: o cartão e a confirmação mostram os arquivos que vão para o PR do destino; a política
  // pede cuidado, o daemon recusa com o motivo e o usuário confirma de novo.
  const ready: Gap = {
    ...gap,
    state: "ready",
    task_id: "t1",
    files: ["content/auth/tokens.md", "content/faq.md"],
    note: "O PR do destino foi fechado sem merge: publique de novo ou ignore a lacuna.",
  };
  vi.spyOn(api, "botRequest").mockResolvedValue({ ...detail, gaps: [ready] });
  const publish = vi.spyOn(api, "publishGap")
    .mockRejectedValueOnce(new ApiError("a mudança de api ainda não está em produção", 409, "publish_warn"))
    .mockResolvedValueOnce({ ...ready, state: "published" });
  vi.spyOn(api, "refreshBotRequest").mockResolvedValue({ ...detail, gaps: [ready] });
  fireEvent.click(report.getByRole("button", { name: "Atualizar" }));
  const publishButton = await report.findByRole("button", { name: "Publicar" });
  const readyCard = within(report.getByRole("listitem", { name: "docs · Validade do access token" }));
  expect(readyCard.getByText("Arquivos da edição")).toBeTruthy();
  expect(readyCard.getByText("content/faq.md")).toBeTruthy();
  fireEvent.click(publishButton);

  const confirmPublish = within(await screen.findByRole("alertdialog", { name: "Publicar a edição?" }));
  expect(within(confirmPublish.getByRole("region", { name: "Arquivos da edição" })).getByText("content/faq.md")).toBeTruthy();
  expect(confirmPublish.getByText(/publique de novo ou ignore/)).toBeTruthy();
  expect(publish).not.toHaveBeenCalled();
  fireEvent.click(confirmPublish.getByRole("button", { name: "Publicar" }));
  await waitFor(() => expect(publish).toHaveBeenCalledWith("g1", false));
  const warn = within(await screen.findByRole("alertdialog", { name: "Publicar mesmo assim?" }));
  expect(warn.getByText("a mudança de api ainda não está em produção")).toBeTruthy();
  expect(warn.getByText("content/auth/tokens.md")).toBeTruthy();
  fireEvent.click(warn.getByRole("button", { name: "Publicar mesmo assim" }));
  await waitFor(() => expect(publish).toHaveBeenCalledWith("g1", true));
});

test("a lacuna publicada pode ser ignorada, com o aviso do PR que continua aberto", async () => {
  setupDaemon();
  const published: Gap = {
    ...gap,
    state: "published",
    task_id: "t1",
    files: ["content/auth/tokens.md"],
    published: { number: 7, url: "https://github.com/acme/docs/pull/7", branch: "av/docs-g1", state: "open" },
  };
  vi.spyOn(api, "botRequest").mockResolvedValue({ ...detail, gaps: [published] });
  const ignore = vi.spyOn(api, "ignoreGap").mockResolvedValue({ ...published, state: "ignored" });
  renderApp("/bots/b1?request=r1");
  const report = within(await screen.findByRole("article", { name: "Parecer de acme/api#42" }));
  const card = within(report.getByRole("listitem", { name: "docs · Validade do access token" }));
  fireEvent.click(card.getByRole("button", { name: "Ignorar" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Ignorar lacuna" }));
  expect(dialog.getByText(/O PR #7 do destino continua aberto no GitHub/)).toBeTruthy();
  fireEvent.input(dialog.getByRole("textbox", { name: "Motivo" }), { target: { value: "feito à mão" } });
  fireEvent.click(dialog.getByRole("button", { name: "Ignorar" }));
  await waitFor(() => expect(ignore).toHaveBeenCalledWith("g1", "feito à mão"));
});

test("o parecer é o do commit atual do pedido: a falha dele, não a análise concluída do commit anterior", async () => {
  setupDaemon();
  const failed: Analysis = {
    ...analysis,
    id: "a2",
    head_sha: "c0ffee1dddddd",
    generation: 0,
    status: "failed",
    targets: [],
    report: null,
    rejected: [],
    error: "o analista não respondeu",
    cost_usd: null,
  };
  vi.spyOn(api, "botRequest").mockResolvedValue({ ...detail, request: { ...request, head_sha: "c0ffee1dddddd" }, analyses: [failed, analysis] });
  renderApp("/bots/b1?request=r1");
  const report = within(await screen.findByRole("article", { name: "Parecer de acme/api#42" }));
  expect(report.getByText("A análise falhou: o analista não respondeu")).toBeTruthy();
  // O parecer antigo fica só em "análises anteriores", não como vigente.
  expect(report.queryByText("O TTL do access token caiu de 24 h para 1 h.")).toBeNull();
  expect(report.queryByText("analisado @9f3c2a1")).toBeNull();
  expect(report.getByText("1 análise anterior")).toBeTruthy();
});

test("em inglês o histórico mostra o rótulo do evento, sem o texto gravado em português", async () => {
  setupDaemon();
  localStorage.setItem("av.settings", JSON.stringify({ language: "en" }));
  renderApp("/bots/b1?request=r1");
  const report = within(await screen.findByRole("article", { name: "Report for acme/api#42" }));
  expect(await report.findByText("Analysis done")).toBeTruthy();
  expect(report.queryByText("precisa atualizar (1 lugar)")).toBeNull();
});

test("as telas do bot releem o que a vigia muda enquanto estão abertas", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  setupDaemon();
  renderApp("/bots/b1?request=r1");
  await screen.findByRole("article", { name: "Parecer de acme/api#42" });
  await waitFor(() => expect(api.botEvents).toHaveBeenCalled());
  const before = {
    requests: vi.mocked(api.botRequests).mock.calls.length,
    request: vi.mocked(api.botRequest).mock.calls.length,
    pending: vi.mocked(api.botPending).mock.calls.length,
    events: vi.mocked(api.botEvents).mock.calls.length,
  };
  await vi.advanceTimersByTimeAsync(BOT_POLL_MS + 100);
  await waitFor(() => {
    expect(vi.mocked(api.botRequests).mock.calls.length).toBeGreaterThan(before.requests);
    expect(vi.mocked(api.botRequest).mock.calls.length).toBeGreaterThan(before.request);
    expect(vi.mocked(api.botPending).mock.calls.length).toBeGreaterThan(before.pending);
    expect(vi.mocked(api.botEvents).mock.calls.length).toBeGreaterThan(before.events);
  });
});

test("pendências agrupadas por pedido, com o estado do PR e marcar como em produção", async () => {
  setupDaemon();
  const merged = { ...request, state: "merged" as const, merge_sha: "m1" };
  vi.spyOn(api, "botPending").mockResolvedValue([{ request: merged, gaps: [gap, { ...gap, id: "g2", target_project: "p-sdk", path: "examples/refresh.ts", start_line: 12, end_line: 14, subject: "Renovação do token" }] }]);
  const released = vi.spyOn(api, "markBotRequestReleased").mockResolvedValue({ ...merged, state: "released", release_tag: "manual" });
  const router = renderApp("/bots/b1?tab=pending");
  const group = within(await screen.findByRole("listitem", { name: "acme/api#42" }));
  expect(group.getByText("Mesclado")).toBeTruthy();
  expect(group.getByText("2 lacunas")).toBeTruthy();
  expect(group.getByText("examples/refresh.ts:12-14")).toBeTruthy();

  fireEvent.click(group.getByRole("button", { name: "Marcar como em produção" }));
  await waitFor(() => expect(released).toHaveBeenCalledWith("r1"));

  fireEvent.click(group.getByRole("button", { name: "Abrir parecer" }));
  await waitFor(() => expect(router.state.location.search).toEqual({ request: "r1" }));
  expect(await screen.findByRole("article", { name: "Parecer de acme/api#42" })).toBeTruthy();
});
