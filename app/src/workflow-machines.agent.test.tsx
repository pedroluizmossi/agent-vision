import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { api, type MachineCatalog, type RemoteTask, type SharedProject, type StepRemote, type Task, type WorkflowRunDetail, type WorkflowStepRun } from "@/api";
import { Notifications } from "@/components/Notifications";
import { remoteAsks, remoteWaits } from "@/lib/attention";
import { mayStillRun } from "@/lib/remote-tasks";
import { createAppRouter } from "@/router";
import { taskDefaults } from "@/test/fixtures";
import { FakeSocket, MACHINE, PROJECT, REMOTE, copy, fakeDaemon, machine, overview, remoteTask } from "@/test/remote";

const ts = "2026-12-30T10:00:00Z";
const NOTEBOOK = "dddddddd-0000-4000-8000-000000000004";
const OTHER = "eeeeeeee-0000-4000-8000-000000000005";
const KEPT = "ffffffff-0000-4000-8000-000000000006";
const local = [{ id: "p1", name: "site", path: "/projetos/site", created_at: ts }];
const machines = [machine(), machine({ id: NOTEBOOK, name: "notebook" })];

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", openFiles: false, textAnimation: "off", notifyChannel: "app" }));
  // O preparo geral troca esta por uma lista vazia; aqui quem responde é o daemon de mentira.
  vi.mocked(api.workflowRuns).mockRestore();
});
afterEach(() => {
  toast.dismiss();
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function open(path: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}
const send = (kind: string, data?: unknown) => act(async () => FakeSocket.send(kind, data));

// --- Editor ----------------------------------------------------------------------------------------------------------

const shared = (patch: Partial<SharedProject> = {}): SharedProject => ({ id: PROJECT, name: "site", git: true, permissions: ["talk", "review"], full: false, ...patch });
const catalog = (projects: SharedProject[], online = true): MachineCatalog => ({
  machine_id: MACHINE, online, fetched_at: ts,
  catalog: {
    projects, presets: [{ id: "k", name: "revisor de lá", agent: "codex" }],
    agents: [{ kind: "codex", label: "Codex", accounts: [], models: [{ id: "gpt-x", label: "GPT X", efforts: ["high"] }] }],
  },
});
const source = (step: string) => `version: 3
name: w
title: Partes
inputs:
  - { id: onde, prompt: Onde rodar, type: string }
steps:
  - id: api
    name: Fazer a API
${step}    prompt: Faça.
`;

async function editor(step: string, routes: Record<string, unknown> = {}) {
  const daemon = fakeDaemon({
    "GET /projects": local, "GET /machines": overview({ machines }), [`GET /machines/${MACHINE}/catalog`]: catalog([shared()]),
    "GET /agents": [{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }],
    "GET /workflows": [], "GET /workflows/w": { name: "w", source: source(step), hash: "h1", diagnostics: [] }, "POST /workflow-check": [],
    "PUT /workflows/w": ({ body }: { body: unknown }) => ({ name: "w", hash: "h2", diagnostics: [], source: (body as { source: string }).source }), ...routes,
  });
  open("/workflows/w");
  fireEvent.click(await screen.findByRole("button", { name: /Fazer a API/, pressed: false }));
  const fields = within(await screen.findByRole("region", { name: "Passo Fazer a API" }));
  const saved = async () => {
    const before = daemon.sent("PUT", "/workflows/w").length;
    await waitFor(() => expect(screen.getByRole("button", { name: "Salvar" })).toHaveProperty("disabled", false));
    fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
    await waitFor(() => expect(daemon.sent("PUT", "/workflows/w")).toHaveLength(before + 1));
    return (daemon.sent("PUT", "/workflows/w").at(-1)!.body as { source: string }).source;
  };
  return { daemon, fields, saved };
}
type Fields = ReturnType<typeof within>;
const options = async (fields: Fields, field: string) => {
  fireEvent.click(fields.getByRole("combobox", { name: field }));
  return (await screen.findAllByRole("option")).map((option) => option.textContent);
};
const pick = async (fields: Fields, field: string, option: string) => {
  await options(fields, field);
  fireEvent.click(screen.getByRole("option", { name: option }));
  await waitFor(() => expect(screen.queryByRole("option")).toBeNull());
};
const value = (fields: Fields, field: string) => fields.getByRole("combobox", { name: field }).textContent;

test("sem máquina pareada, o editor não fala em máquina", async () => {
  const { fields } = await editor("    agent: codex\n", { "GET /machines": overview({ machines: [] }) });
  expect(fields.getByRole("combobox", { name: "Quem faz" })).toBeTruthy();
  expect(fields.queryByRole("combobox", { name: "Máquina" })).toBeNull();
});

test("escolher a máquina troca as listas pelas dela e diz na hora o que falta liberar, com o comando", async () => {
  const { fields, saved } = await editor("    agent: codex\n    permission: full\n");
  await waitFor(() => expect(value(fields, "Máquina")).toBe("Este computador"));
  expect(await options(fields, "Máquina")).toEqual(["Este computador", "servidor", "notebook", "Da entrada: Onde rodar"]);
  fireEvent.click(screen.getByRole("option", { name: "servidor" }));
  expect(await fields.findByText("Em site, falta servidor liberar: trocar commits, aceitar acesso total.")).toBeTruthy();
  // O que já estava liberado vai junto: liberar de novo troca tudo.
  expect((fields.getByRole("textbox", { name: "Rode em servidor" }) as HTMLTextAreaElement).value).toBe("av machine share site --allow talk,review,code --full");
  expect(fields.getByText(/Skills e anexos ficam de fora/)).toBeTruthy();
  const who = await options(fields, "Quem faz");
  expect(who).toContain("Codex");
  expect(who).toContain("revisor de lá (preset)");
  expect(who).not.toContain("Claude Code");
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("option")).toBeNull());
  await pick(fields, "Modelo", "GPT X");
  await pick(fields, "Esforço", "Alto");
  const text = await saved();
  for (const line of ["    machine: servidor\n", "    model: gpt-x\n", "    effort: high\n"]) expect(text).toContain(line);
  expect(text).not.toContain("machine_project");
});

test("com tudo liberado não há aviso, e um passo que só lê não pede acesso total", async () => {
  const { fields } = await editor("    agent: codex\n    machine: servidor\n    permission: read-only\n", {
    [`GET /machines/${MACHINE}/catalog`]: catalog([shared({ permissions: ["talk", "code"] })]),
  });
  await waitFor(() => expect(value(fields, "Quem faz")).toBe("Codex"));
  expect(await fields.findByRole("combobox", { name: "Modelo" })).toBeTruthy();
  expect(fields.queryByText(/falta servidor liberar/)).toBeNull();
  await pick(fields, "Acesso", "Acesso total");
  expect(await fields.findByText("Em site, falta servidor liberar: aceitar acesso total.")).toBeTruthy();
});

test("a máquina que sumiu continua à vista e no YAML até a pessoa trocar", async () => {
  const { fields, saved } = await editor("    agent: claude\n    machine: antiga # a de antes\n    machine_project: loja\n");
  await waitFor(() => expect(value(fields, "Máquina")).toBe("antiga"));
  expect(await fields.findByText(/Nenhuma máquina ligada tem este nome/)).toBeTruthy();
  expect(value(fields, "Projeto naquela máquina")).toBe("loja");
  fireEvent.change(fields.getByRole("textbox", { name: "Nome do passo" }), { target: { value: "API" } });
  expect(await saved()).toContain("    machine: antiga # a de antes\n    machine_project: loja\n");
  await pick(within(screen.getByRole("region", { name: "Passo API" })), "Máquina", "Este computador");
  expect(await saved()).not.toContain("machine");
});

test("quem faz e não existe na máquina fica escolhido, com o motivo, e o projeto de outro nome sai do catálogo", async () => {
  const { fields, saved } = await editor("    agent: claude\n    machine: aaaaaaaa\n", { [`GET /machines/${MACHINE}/catalog`]: catalog([shared(), shared({ id: "p9", name: "loja", permissions: ["talk", "code"] })]) });
  await waitFor(() => expect(value(fields, "Quem faz")).toBe("Claude Code (não existe em servidor)"));
  // Escrita pelo começo do id, a máquina aparece pelo nome, e o texto não muda sozinho.
  expect(value(fields, "Máquina")).toBe("servidor");
  expect(screen.getByText("w.yaml · Salvo")).toBeTruthy();
  await pick(fields, "Projeto naquela máquina", "loja");
  await waitFor(() => expect(fields.queryByText(/falta servidor liberar/)).toBeNull());
  expect(await saved()).toContain("    machine: aaaaaaaa\n");
});

test("a máquina de uma entrada se escolhe e se lê de volta", async () => {
  const { fields, saved } = await editor("    agent: claude\n");
  await waitFor(() => expect(value(fields, "Máquina")).toBe("Este computador"));
  await pick(fields, "Máquina", "Da entrada: Onde rodar");
  expect(await fields.findByText(/vem da entrada na hora de rodar/)).toBeTruthy();
  expect(await options(fields, "Quem faz")).toContain("Claude Code");
  expect(await saved()).toContain('machine: "{{ inputs.onde }}"');
});

// --- Execução --------------------------------------------------------------------------------------------------------

const RUN = "11111111-0000-4000-8000-000000000007";
const RUN_SOURCE = `version: 3
name: w
title: Partes
steps:
  - { id: api, name: Fazer a API, agent: codex, machine: servidor, prompt: a }
  - { id: tela, name: Fazer a tela, agent: codex, machine: notebook, prompt: b }
`;
const remote = (patch: Partial<StepRemote> = {}): StepRemote => ({
  machine: MACHINE, machine_name: "servidor", project: PROJECT, project_name: "site", phase: "running", task: REMOTE, base: "abc", tip: null, waiting: null, ...patch,
});
const step = (key: string, over: Partial<WorkflowStepRun> = {}): WorkflowStepRun => ({
  run: RUN, step: key, status: "running", task: null, output: null, output_json: null, output_hash: null, truncated: false, started_at: ts, finished_at: null,
  error: null, attempt: 0, corrections: 0, outputs: null, round: 0, feedback: null, ask: null, resumed_from: null, ...over,
});
const detail = (steps: WorkflowStepRun[], run: Partial<WorkflowRunDetail["run"]> = {}): WorkflowRunDetail => ({
  run: { id: RUN, workflow: "w", title: "Partes", hash: "h", source: RUN_SOURCE, project: "p1", inputs: {}, status: "running", started_at: ts, finished_at: null, error: null, waited_secs: 0, waiting_since: null, resumed_from: null, ...run },
  steps,
});
/** A tarefa remota de um passo, como o daemon a manda quando diz de que passo ela é. */
const ofStep = (patch: Partial<RemoteTask> = {}) => ({ ...remoteTask(patch), workflow: { run: RUN, step: "api" } });
const runRoutes = (found: () => WorkflowRunDetail, remotes: RemoteTask[], routes: Record<string, unknown> = {}) => ({
  "GET /projects": local, "GET /machines": overview({ machines }), "GET /workflows": [], "GET /remote-tasks": remotes,
  "GET /workflow-runs": () => [{ ...found().run, progress: { total: 2, done: 0, failed: 0, running: ["api"] } }], [`GET /workflow-runs/${RUN}`]: found, ...routes,
});
const article = async () => within(await screen.findByRole("article", { name: "Partes" }));
const openRun = async () => { const router = open(`/workflows?tab=runs&run=${RUN}`); return { router, page: await article() }; };

test("dois passos em máquinas diferentes: cada um com a máquina, a fase e a conversa de lá", async () => {
  let now = detail([step("api", { remote: remote() }), step("tela", { remote: remote({ machine: NOTEBOOK, machine_name: "notebook", phase: "sending", task: null }) })]);
  const daemon = fakeDaemon(runRoutes(() => now, [remoteTask()]));
  const { page } = await openRun();
  expect(await page.findByText("Enviando o código")).toBeTruthy();
  expect(page.getByText("servidor")).toBeTruthy();
  expect(page.getByText("notebook")).toBeTruthy();
  const link = page.getByRole("link", { name: "Abrir a conversa de Fazer a API em servidor" });
  expect(link.getAttribute("href")).toContain(`/machines/${MACHINE}/tasks/${REMOTE}`);
  // Sem tarefa lá ainda, não há conversa a abrir. Nunca há uma local.
  expect(page.queryByRole("link", { name: /Fazer a tela/ })).toBeNull();
  expect(page.queryByRole("link", { name: /Abrir a tarefa/ })).toBeNull();

  now = detail([step("api", { remote: remote({ phase: "receiving" }) }), step("tela", { status: "succeeded", remote: remote({ machine: NOTEBOOK, machine_name: "notebook", phase: "done", task: OTHER }) })]);
  await send("workflow_run_changed", { run: RUN });
  expect(await page.findByText("Trazendo o trabalho")).toBeTruthy();
  expect(page.getByText("Pronto na máquina")).toBeTruthy();
  expect(daemon.calls.filter((call) => call.path.startsWith(`/tasks/${REMOTE}`))).toEqual([]);
});

test("a espera aparece com o motivo, e a máquina fora do ar, desde quando", async () => {
  const waits = step("api", { remote: remote({ phase: "sending", task: null, waiting: "a ligação caiu no meio do envio" }) });
  // O que já chegou aqui não depende mais da máquina.
  const arrived = step("tela", { remote: remote({ phase: "done", waiting: "velho" }) });
  fakeDaemon(runRoutes(() => detail([waits, arrived]), [], { "GET /machines": overview({ machines: [machine({ connected: false })] }) }));
  const { page } = await openRun();
  expect(await page.findAllByText(/^Sem contato com servidor desde .* O passo continua quando ela voltar\.$/)).toHaveLength(1);
  expect(page.getByText("À espera: a ligação caiu no meio do envio")).toBeTruthy();
  expect(page.queryByText(/velho/)).toBeNull();
});

test("o passo pronto que espera a worktree de outro diz por quê, e só enquanto espera", async () => {
  const waiting = "o passo `api` está usando a mesma worktree, e um dos dois roda em outra máquina";
  fakeDaemon(runRoutes(() => detail([step("api", { remote: remote() }), step("tela", { status: "pending", waiting }), step("fim", { status: "cancelled", waiting: "velho" })]), []));
  const { page } = await openRun();
  expect(await page.findByText(`À espera: ${waiting}`)).toBeTruthy();
  expect(page.queryByText(/velho/)).toBeNull();
});

test("o passo acabado diz que ainda traz o que foi feito depois na máquina", async () => {
  const late = remote({ phase: "done", later: { turns: 2, tip: null }, waiting: "a ligação caiu" });
  fakeDaemon(runRoutes(() => detail([step("api", { status: "succeeded", remote: late })], { status: "succeeded", finished_at: ts }), []));
  const { page } = await openRun();
  expect(await page.findByText("Trazendo o que foi feito em servidor depois do fim do passo. À espera: a ligação caiu")).toBeTruthy();
});

test("o aviso do passo fica à vista, com ele rodando e depois", async () => {
  const notice = "o projeto tem mudanças sem commit, que não foram para a outra máquina";
  fakeDaemon(runRoutes(() => detail([step("api", { remote: remote({ notice }) }), step("tela", { status: "succeeded", remote: remote({ phase: "done", notice }) })]), []));
  const { page } = await openRun();
  expect(await page.findAllByText(`Aviso: ${notice}`)).toHaveLength(2);
});

const question = { number: 2, text: "Qual banco?", options: ["Postgres", "SQLite"], state: "open", created_at: ts } as never;

test("a pergunta de lá se responde na execução, pela ação da máquina, e conta no Aguardando você uma vez só", async () => {
  const asks = ofStep({ task: copy({ questions: [question] }) });
  const daemon = fakeDaemon(runRoutes(() => detail([step("api", { remote: remote(), question: REMOTE })], { waiting_since: ts }), [asks], {
    [`POST /remote-tasks/${REMOTE}/actions`]: ofStep({ task: copy({ questions: [] }) }),
  }));
  const { page } = await openRun();
  expect(await page.findByText("Qual banco?")).toBeTruthy();
  expect(page.getAllByText("Espera você")).toHaveLength(2);
  // O id é de outra máquina: não pode virar um link daqui.
  expect(page.queryByRole("link", { name: /Responder à pergunta/ })).toBeNull();
  fireEvent.click(await screen.findByRole("button", { name: "1 aguardando você" }));
  expect(await screen.findByRole("button", { name: "Abrir Partes" })).toBeTruthy();
  expect(screen.queryByRole("link", { name: "1 tarefa em outra máquina espera você" })).toBeNull();
  fireEvent.click(page.getByRole("button", { name: /Postgres/ }));
  await waitFor(() => expect(daemon.sent("POST", `/remote-tasks/${REMOTE}/actions`)[0]?.body).toMatchObject({ action: { type: "answer", number: 2, option: "A" } }));
  await waitFor(() => expect(page.queryByText("Qual banco?")).toBeNull());
});

const request = { type: "permission_request", request_id: "r1", tool: "Bash", input: { command: "rm x" }, description: null, suggestions: [], seq: 1, ts, task_id: REMOTE };

test("o pedido de permissão de lá aparece na execução, e fora do ar diz por que não se responde", async () => {
  const waiting = (online: boolean) => ofStep({ online, last_seq: 1, task: copy({ waiting: "permission" }) });
  const daemon = fakeDaemon(runRoutes(() => detail([step("api", { remote: remote() })]), [waiting(true)], {
    [`GET /remote-tasks/${REMOTE}/events`]: [request], [`POST /remote-tasks/${REMOTE}/actions`]: waiting(true),
  }));
  const { page } = await openRun();
  expect(await page.findByRole("button", { name: "Permitir uma vez" })).toBeTruthy();
  await send("remote_task_updated", waiting(false));
  expect(await page.findByText(/servidor está sem contato/)).toBeTruthy();
  expect(page.queryByRole("button", { name: "Permitir uma vez" })).toBeNull();
  await send("remote_task_updated", waiting(true));
  fireEvent.click(await page.findByRole("button", { name: "Permitir uma vez" }));
  await waitFor(() => expect(daemon.sent("POST", `/remote-tasks/${REMOTE}/actions`)[0]?.body).toMatchObject({ action: { type: "permission", request_id: "r1", body: { decision: "allow" } } }));
});

test("sem saber se o pedido chegou, o passo espera você e leva à escolha que já existe", async () => {
  fakeDaemon(runRoutes(() => detail([step("api", { remote: remote() })]), [ofStep({ delivery: "unsure", task: undefined })], { [`GET /remote-tasks/${REMOTE}/events`]: [] }));
  const { router, page } = await openRun();
  expect(await page.findByText("Espera você")).toBeTruthy();
  fireEvent.click(page.getByRole("link", { name: "Decidir o que fazer com o pedido de Fazer a API" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/machines/${MACHINE}/tasks/${REMOTE}`));
  expect(await screen.findByRole("button", { name: "Encerrar sem enviar" })).toBeTruthy();
  // O selo volta para a execução.
  expect(screen.getByRole("link", { name: /Passo do workflow Partes/ }).getAttribute("href")).toContain(`run=${RUN}`);
});

test("a execução cancelada diz quais tarefas a máquina ainda não confirmou que pararam", async () => {
  const cancel = { id: "c1", action: { type: "cancel" as const }, created_at: ts };
  const steps = [step("api", { status: "cancelled", remote: remote() }), step("tela", { status: "cancelled", remote: remote({ machine: NOTEBOOK, machine_name: "notebook", task: OTHER }) })];
  const stopped = { ...remoteTask({ id: OTHER, machine_id: NOTEBOOK, machine_name: "notebook", task: copy({ id: OTHER, status: "cancelled" }) }), workflow: { run: RUN, step: "tela" } };
  fakeDaemon(runRoutes(() => detail(steps, { status: "cancelled", finished_at: ts }), [ofStep({ online: false, pending: [cancel] }), stopped]));
  const { page } = await openRun();
  const still = within(await page.findByRole("region", { name: "Sem confirmação de que parou" }));
  expect(still.getAllByRole("listitem")).toHaveLength(1);
  expect(still.getByRole("link").textContent).toContain("Fazer a API");
  await send("remote_task_updated", ofStep({ task: copy({ status: "cancelled" }) }));
  await waitFor(() => expect(page.queryByRole("region", { name: "Sem confirmação de que parou" })).toBeNull());
});

test("a tarefa de um passo só espera você por uma resposta: a revisão é na daqui, e a falha é da execução", () => {
  const ready = { task: copy({ status: "review" }) };
  expect(remoteWaits(remoteTask(ready))).toBe(true);
  for (const patch of [ready, { task: copy({ status: "failed" }) }, { delivery: "rejected" as const, task: undefined }]) expect(remoteWaits(ofStep(patch))).toBe(false);
  for (const patch of [{ delivery: "unsure" as const, task: undefined }, { task: copy({ questions: [question] }) }, { task: copy({ waiting: "permission" }) }]) {
    expect(remoteWaits(ofStep(patch))).toBe(true);
    expect(remoteAsks(remoteTask(patch))).toBe(true);
  }
  expect(remoteAsks(remoteTask(ready))).toBe(false);
  expect([remoteTask(), remoteTask(ready), remoteTask({ delivery: "waiting", task: undefined }), remoteTask({ delivery: "cancelled", task: undefined })].map(mayStillRun)).toEqual([true, false, true, false]);
});

test("o fim da tarefa de um passo não vira aviso, mas a pergunta dela sim", async () => {
  fakeDaemon({ "GET /remote-tasks": [ofStep(), { ...remoteTask({ id: OTHER, task: copy({ id: OTHER, title: "Avulsa" }) }) }] });
  open("/");
  render(<Notifications />);
  await screen.findByRole("region", { name: "Tarefas de servidor" });
  const ended = { status: "completed" as const, finished_at: "2026-12-30T11:00:00Z" };
  await send("remote_task_updated", ofStep({ last_seq: 2, task: copy({ ...ended, title: "Do passo" }) }));
  await send("remote_task_updated", remoteTask({ id: OTHER, last_seq: 2, task: copy({ id: OTHER, title: "Avulsa", ...ended }) }));
  expect(await screen.findByText(/Avulsa.*(terminou|concluí)/i)).toBeTruthy();
  expect(screen.queryByText(/Do passo.*(terminou|concluí)/i)).toBeNull();
  await send("remote_task_updated", ofStep({ last_seq: 3, task: copy({ title: "Do passo", questions: [question] }) }));
  expect((await screen.findAllByText(/Qual banco\?/)).length).toBeGreaterThan(0);
});

// --- A tarefa que guarda o trabalho ------------------------------------------------------------------------------------

const worktree = { repo: "/projetos/site", name: "w", path: "/w", dir: "/w", branch: "av/w", base: "abc", state: "active" } as never;
const kept = (patch: Partial<Task> = {}): Task => ({
  ...taskDefaults, id: KEPT, agent: "codex", prompt: "a", title: "Partes: Fazer a API", cwd: "/projetos/site", autonomy: "full", status: "review", created_at: ts, started_at: null,
  finished_at: ts, exit_code: null, session_id: null, cost_usd: null, summary: null, retry_of: null, turns: 0, worktree,
  meta: { "workflow-run.id": RUN, "workflow-run.name": "Partes", "workflow-run.step": "api" }, ...patch,
});
const keptRoutes = (task: Task, found: () => unknown, more: Record<string, unknown> = {}) => ({
  ...runRoutes(() => detail([]), [remoteTask()]), "GET /tasks": [task], [`GET /tasks/${KEPT}`]: task, [`GET /tasks/${KEPT}/events`]: [], [`GET /workflow-runs/${RUN}`]: found, ...more,
});

test("a tarefa que só guarda o trabalho explica, leva à conversa de lá, não tem campo e deixa revisar", async () => {
  let answer!: (value: unknown) => void;
  const late = new Promise((resolve) => { answer = resolve; });
  const review = { files: [{ path: "a.ts", change: "modified", additions: 1, deletions: 0, binary: false, truncated: false, patch: "@@ -1 +1 @@\n+a" }], omitted: 0, additions: 1, deletions: 0, target_branch: "main" };
  fakeDaemon(keptRoutes(kept(), () => late, { [`GET /tasks/${KEPT}/review`]: review }));
  const router = open(`/tasks/${KEPT}`);
  expect(await screen.findByRole("heading", { level: 1, name: /Fazer a API/ })).toBeTruthy();
  // Antes de saber o que ela é, também não oferece o campo.
  expect(screen.queryByRole("textbox", { name: /Continuar a conversa|mensagem/i })).toBeNull();
  await act(async () => answer(detail([step("api", { status: "succeeded", remote: remote({ phase: "done" }), worktrees: [KEPT] })], { status: "succeeded" })));
  const notice = within(await screen.findByRole("region", { name: "Trabalho feito em servidor" }));
  expect(notice.getByText("Este passo foi feito em servidor")).toBeTruthy();
  expect(document.querySelector("form[data-scope=conversation]")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Revisar mudanças" }));
  const dialog = within(await screen.findByRole("dialog"));
  expect(await dialog.findByText("a.ts")).toBeTruthy();
  await waitFor(() => expect(dialog.getByRole("button", { name: "Mesclar em main" })).toHaveProperty("disabled", false));
  fireEvent.click(dialog.getByRole("button", { name: "Fechar" }));
  fireEvent.click(notice.getByRole("link", { name: "Abrir a conversa em servidor" }));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/machines/${MACHINE}/tasks/${REMOTE}`));
});

test("a tarefa de um passo daqui continua com o campo", async () => {
  fakeDaemon(keptRoutes(kept(), () => detail([step("api", { task: KEPT })])));
  open(`/tasks/${KEPT}`);
  await waitFor(() => expect(document.querySelector("form[data-scope=conversation]")).toBeTruthy());
  expect(screen.queryByRole("region", { name: /Trabalho feito em/ })).toBeNull();
});

test("na lateral, ela fica na linha da execução, como as outras tarefas do workflow", async () => {
  const screenTask = kept({ id: OTHER, title: "Partes: Fazer a tela", session_id: "s", worktree: null, status: "completed" });
  fakeDaemon(keptRoutes(kept(), () => detail([]), { "GET /tasks": ({ path }: { path: string }) => (path.includes("chat=true") ? [] : [kept(), screenTask]) }));
  open("/usage");
  const list = within(await screen.findByRole("listbox", { name: "Tarefas — site" }));
  expect(await list.findByRole("option", { name: /^Partes/ })).toBeTruthy();
  expect(list.queryByText(/Fazer a API/)).toBeNull();
  fireEvent.click(list.getByRole("option", { name: /^Mostrar 2 tarefas da execução/ }));
  expect(await list.findByText("Fazer a API")).toBeTruthy();
});

test("o menu dela não oferece o que o daemon recusa, e o de um passo daqui continua igual", async () => {
  const meta = { ...kept().meta, "workflow-run.remote": REMOTE };
  const here = kept({ id: OTHER, title: "Partes: Fazer a tela", session_id: "s" });
  fakeDaemon(keptRoutes(kept({ meta }), () => detail([]), { "GET /tasks": ({ path }: { path: string }) => (path.includes("chat=true") ? [] : [kept({ meta }), here]) }));
  open("/usage");
  const list = within(await screen.findByRole("listbox", { name: "Tarefas — site" }));
  fireEvent.click(await list.findByRole("option", { name: /^Mostrar 2 tarefas da execução/ }));
  const menu = async (title: string) => {
    fireEvent.contextMenu(await list.findByText(title));
    await screen.findByRole("menuitem", { name: /Fixar no topo/ });
    const items = screen.getAllByRole("menuitem").map((item) => item.textContent ?? "");
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("menuitem")).toBeNull());
    return items;
  };
  const refused = [/Continuar em tarefa nova/, /Reenviar/, /terminal/i];
  const there = await menu("Fazer a API");
  const local = await menu("Fazer a tela");
  for (const name of refused) {
    expect(there.filter((item) => name.test(item))).toEqual([]);
    expect(local.some((item) => name.test(item))).toBe(true);
  }
  // Revisar e apagar continuam: o trabalho é daqui.
  expect(there.some((item) => /Revisar/.test(item)) && there.some((item) => /Apagar|Excluir/.test(item))).toBe(true);
});
