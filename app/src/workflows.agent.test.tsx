import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import {
  api, type AgentInfo, type Project, type Task, type WorkflowInfo, type WorkflowRunDetail, type WorkflowRunItem, type WorkflowStepRun, type WorkflowText,
} from "@/api";
import { createAppRouter } from "@/router";
import { setProjectScope } from "@/lib/workspaces";
import { taskCountsDefaults, taskDefaults } from "@/test/fixtures";

const agent = createAgent();
const now = new Date().toISOString();
const projects: Project[] = [
  { id: "p-loja", name: "Loja", path: "/src/loja", created_at: now },
  { id: "p-site", name: "Site", path: "/src/site", created_at: now },
];
const agents: AgentInfo[] = [{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }];

const SOURCE = `version: 3
name: propor
title: Propor e aplicar
inputs:
  - { id: pedido, prompt: O que mudar, type: text, required: true }
steps:
  - id: propor
    name: Propor a mudança
    level: strong
    permission: read-only
    prompt: Proponha.
  - id: confirmar
    name: Você confirma
    type: confirm
    message: Pode aplicar?
    reviews: propor
  - id: aplicar
    name: Aplicar
    level: standard
    permission: full
    worktree: true # numa cópia
    prompt: Aplique {{ steps.propor.output }}
`;

const info: WorkflowInfo = {
  name: "propor", title: "Propor e aplicar", description: "Um agent propõe e outro aplica.", steps: 3, permission: "full", errors: [],
  inputs: [{ id: "pedido", prompt: "O que mudar", type: "text", required: true, choices: [] }],
};
const text = (source = SOURCE, hash = "h1"): WorkflowText => ({ name: "propor", source, hash, diagnostics: [] });

const step = (key: string, over: Partial<WorkflowStepRun> = {}): WorkflowStepRun => ({
  run: "r1", step: key, status: "pending", task: null, output: null, output_json: null, output_hash: null, truncated: false, started_at: null, finished_at: null,
  error: null, attempt: 0, corrections: 0, outputs: null, round: 0, feedback: null, ask: null, resumed_from: null, ...over,
});
const waiting: WorkflowRunDetail = {
  run: {
    id: "r1", workflow: "propor", title: "Propor e aplicar", hash: "h1", source: SOURCE, project: "p-loja", inputs: { pedido: "Cobrar frete" },
    status: "waiting_human", started_at: now, finished_at: null, error: null, waited_secs: 0, waiting_since: now, resumed_from: null,
  },
  steps: [
    step("propor", { status: "succeeded", task: "t1", started_at: now, finished_at: now, output: "Mudar **frete.js**" }),
    step("confirmar", { status: "running", started_at: now, ask: { message: "Pode aplicar?", reviews: "propor" } }),
    step("aplicar"),
  ],
};
const item = (detail: WorkflowRunDetail): WorkflowRunItem => {
  const { source: _, ...run } = detail.run;
  return { ...run, progress: { total: 3, done: 1, failed: 0, running: ["confirmar"] } };
};

let runs: WorkflowRunDetail[];
let push: (message: unknown) => void;

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  runs = [];
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    onmessage?: (event: { data: string }) => void;
    constructor() {
      queueMicrotask(() => this.onopen?.());
      push = (message) => this.onmessage?.({ data: JSON.stringify(message) });
    }
    send() {}
    close() {}
  });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue(projects);
  vi.spyOn(api, "workspaces").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue(agents);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "workflows").mockResolvedValue([info]);
  vi.spyOn(api, "workflow").mockResolvedValue(text());
  vi.spyOn(api, "checkWorkflow").mockResolvedValue([]);
  vi.spyOn(api, "workflowTools").mockResolvedValue({ tools: [], skipped: [] });
  vi.spyOn(api, "workflowRuns").mockImplementation(async (query) =>
    runs.filter((r) => !query?.open || r.run.status === "waiting_human" || r.run.status === "running").map(item));
  vi.spyOn(api, "workflowRun").mockImplementation(async (id) => runs.find((r) => r.run.id === id)!);
});

afterEach(() => {
  setProjectScope("all");
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function renderApp(path: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });

test("a biblioteca mostra o acesso e o que impede de rodar, e apagar pede confirmação", async () => {
  const problem = { code: "x", severity: "error" as const, message: "o passo `a` não diz a CLI", fix: "Diga a CLI.", path: "steps[0]", line: 7, col: 1 };
  vi.spyOn(api, "workflows").mockResolvedValue([info, { ...info, name: "quebrado", title: "Quebrado", permission: "read-only", errors: [problem] }]);
  const remove = vi.spyOn(api, "deleteWorkflow").mockResolvedValue(undefined);
  renderApp("/workflows");
  const card = within(await screen.findByRole("listitem", { name: "Propor e aplicar" }));
  expect(card.getByText("3 passos · Acesso total")).toBeTruthy();
  const broken = within(screen.getByRole("listitem", { name: "Quebrado" }));
  expect(broken.getByText("Linha 7:")).toBeTruthy();
  expect((broken.getByRole("button", { name: "Rodar Quebrado" }) as HTMLButtonElement).disabled).toBe(true);

  fireEvent.click(broken.getByRole("button", { name: "Mais de Quebrado" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Apagar" }));
  const dialog = within(await screen.findByRole("alertdialog", { name: "Apagar Quebrado?" }));
  fireEvent.click(dialog.getByRole("button", { name: "Apagar workflow" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith("quebrado"));
});

test("novo workflow nasce de um modelo, com um nome livre, e abre no editor", async () => {
  vi.spyOn(api, "workflowTemplates").mockResolvedValue([
    { id: "blank", title: "Novo workflow", description: "Um passo.", steps: 1, source: "version: 3\nname: modelo\ntitle: Novo workflow\nsteps: []\n" },
    { id: "propose-apply", title: "Propor e aplicar", description: "Três passos.", steps: 3, source: SOURCE },
  ]);
  const create = vi.spyOn(api, "createWorkflow").mockImplementation(async (name, source) => ({ name, source, hash: "h", diagnostics: [] }));
  const router = renderApp("/workflows");
  fireEvent.click(await screen.findByRole("button", { name: "Novo workflow" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo workflow" }));
  fireEvent.click(await dialog.findByRole("radio", { name: "Propor e aplicar" }));
  // Já existe um `propor`, mas não um `propor-e-aplicar`: o nome do modelo está livre.
  const name = dialog.getByRole("textbox", { name: "Nome" }) as HTMLInputElement;
  expect(name.value).toBe("Propor e aplicar");
  type(name, "Propor");
  expect(dialog.getByText("Já existe um workflow com este nome.")).toBeTruthy();
  expect((dialog.getByRole("button", { name: "Criar e abrir" }) as HTMLButtonElement).disabled).toBe(true);
  type(name, "Revisão da loja");
  expect(dialog.getByText("Guardado como revisao-da-loja.yaml")).toBeTruthy();
  fireEvent.click(dialog.getByRole("button", { name: "Criar e abrir" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/workflows/revisao-da-loja"));
  expect(create.mock.calls[0]![0]).toBe("revisao-da-loja");
  expect(create.mock.calls[0]![1]).toContain("title: Revisão da loja\n");
});

test("rodar pede o projeto e as entradas obrigatórias, e leva para a execução", async () => {
  runs = [];
  const run = vi.spyOn(api, "runWorkflow").mockImplementation(async () => {
    runs = [waiting];
    return waiting.run;
  });
  const router = renderApp("/workflows");
  fireEvent.click(await screen.findByRole("button", { name: "Rodar Propor e aplicar" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Rodar Propor e aplicar" }));
  expect(dialog.getByText("Algum passo edita arquivos e roda comandos sem perguntar.")).toBeTruthy();
  const submit = dialog.getByRole("button", { name: "Rodar" }) as HTMLButtonElement;
  type(dialog.getByRole("textbox", { name: "O que mudar" }), "Cobrar frete");
  expect(submit.disabled, "com dois projetos, a pessoa escolhe").toBe(true);
  expect((await agent.act({ steps: [{ ref: "Projeto", action: "setValue", args: ["p-loja"] }] })).ok).toBe(true);
  await waitFor(() => expect(submit.disabled).toBe(false));
  fireEvent.click(submit);
  await waitFor(() => expect(run).toHaveBeenCalledWith("propor", "p-loja", { pedido: "Cobrar frete" }, [], []));
  await screen.findByRole("region", { name: "Confirmação: Você confirma" });
  expect(router.state.location.search).toEqual({ tab: "runs", run: "r1" });
});

test("a confirmação aparece no Aguardando você e se responde na execução", async () => {
  runs = [waiting];
  const answer = vi.spyOn(api, "answerWorkflow").mockResolvedValue(waiting);
  renderApp("/usage");
  fireEvent.click(await screen.findByRole("button", { name: "1 aguardando você" }));
  fireEvent.click(await screen.findByRole("button", { name: "Abrir Propor e aplicar" }));
  const card = within(await screen.findByRole("region", { name: "Confirmação: Você confirma" }));
  expect(card.getByText("Pode aplicar?")).toBeTruthy();
  expect(card.getByText("O que Propor a mudança respondeu")).toBeTruthy();
  expect(card.getByText("frete.js").tagName).toBe("SPAN");
  // Refazer sem dizer o quê só repetiria a resposta.
  const redo = card.getByRole("button", { name: "Refazer" }) as HTMLButtonElement;
  expect(redo.disabled).toBe(true);
  type(card.getByRole("textbox", { name: "O que refazer" }), " mais curto ");
  fireEvent.click(redo);
  await waitFor(() => expect(answer).toHaveBeenLastCalledWith("r1", "confirmar", "redo", "mais curto", undefined));
  // Aprovar não leva o comentário: ninguém o leria.
  await waitFor(() => expect((card.getByRole("button", { name: "Aprovar" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(card.getByRole("button", { name: "Aprovar" }));
  await waitFor(() => expect(answer).toHaveBeenLastCalledWith("r1", "confirmar", "approve", undefined, undefined));
});

test("a parte que espera você diz qual é, mostra a ficha e aceita refazer", async () => {
  const form = { approved: false, checked: ["cargo test"], findings: [{ severity: "high" as const, problem: "Perde o frete", file: "frete.js", line: 3, fix: null }] };
  const review = { phase: "asking" as const, task: "t9", rounds: 2, form, reopened: false };
  runs = [{ run: waiting.run, steps: [
    waiting.steps[0]!, step("aplicar", { status: "running" }),
    step("aplicar[0]", { status: "running", label: "API", task: "t8", output: "Feito.", review, ask: { message: "**Aplicar: API**", reviews: "aplicar[0]" } }),
    step("aplicar[1]", { status: "running", label: "Tela", task: "t7", review: { ...review, phase: "fixing", rounds: 1, form: null } }),
  ] }];
  // O motivo vem do daemon como dado, e a tela o diz no idioma dela.
  runs[0]!.steps[2]!.ask!.reason = { kind: "rejected", rounds: 2 };
  const answer = vi.spyOn(api, "answerWorkflow").mockResolvedValue(waiting);
  renderApp("/workflows?tab=runs");
  const article = within(await screen.findByRole("article", { name: "Propor e aplicar" }));
  const card = within(article.getByRole("region", { name: "Confirmação: Aplicar: API" }));
  expect(within(card.getByRole("region", { name: "Resultado da revisão" })).getByText("Perde o frete")).toBeTruthy();
  expect(card.getByText("Feito.")).toBeTruthy();
  expect(card.getByText("A revisão ainda aponta problemas depois de 2 correções.")).toBeTruthy();
  type(card.getByRole("textbox", { name: "O que refazer" }), "trate o frete grátis");
  fireEvent.click(card.getByRole("button", { name: "Refazer" }));
  await waitFor(() => expect(answer).toHaveBeenLastCalledWith("r1", "aplicar[0]", "redo", "trate o frete grátis", undefined));
  const items = within(article.getByRole("list", { name: "Itens de Aplicar" }));
  expect(items.getByText(/corrigindo · 1 correção pela revisão/)).toBeTruthy();
  expect(items.getByRole("link", { name: "Abrir a revisão de API" }).getAttribute("href")).toContain("/tasks/t9");
});

test("a execução que o assistente pediu em seu nome leva à conversa, e a que você abriu não diz quem pediu", async () => {
  const asked = (id: string, over: Partial<WorkflowRunDetail["run"]>) => ({ ...waiting, run: { ...waiting.run, id, title: id, origin: "user" as const, ...over } });
  runs = [asked("Pelo assistente", { origin_id: "c9" }), asked("Por mim", {})];
  renderApp("/workflows?tab=runs");
  const mine = within(await screen.findByRole("article", { name: "Pelo assistente" }));
  expect(mine.getByRole("link", { name: "pedida numa conversa" }).getAttribute("href")).toContain("/chat/c9");
  fireEvent.click(screen.getByRole("button", { name: /Por mim/ }));
  const other = within(await screen.findByRole("article", { name: "Por mim" }));
  expect(other.queryByText(/pedida/)).toBeNull();
});

test("a pergunta de um agent aparece na execução e leva à conversa dele", async () => {
  runs = [{ run: { ...waiting.run, status: "running" }, steps: [step("propor", { status: "running", task: "t8", question: "t8", started_at: now })] }];
  renderApp("/workflows?tab=runs");
  const article = within(await screen.findByRole("article", { name: "Propor e aplicar" }));
  expect(article.getByRole("link", { name: "Responder à pergunta de Propor a mudança" }).getAttribute("href")).toContain("/tasks/t8");
  expect(article.getAllByText("Espera você")).toHaveLength(2);
  expect(article.queryByText("Rodando")).toBeNull();
});

test("a execução anda ao vivo pelo barramento, com os itens do laço, e termina apontando o que mesclar", async () => {
  runs = [{ run: { ...waiting.run, status: "running", waiting_since: null }, steps: [step("propor", { status: "running", started_at: now }), step("confirmar"), step("aplicar")] }];
  vi.spyOn(api, "task").mockResolvedValue({ ...taskDefaults, id: "t2", status: "review", prompt: "x", agent: "claude_code", cwd: "/w", created_at: now } as unknown as Task);
  renderApp("/workflows?tab=runs");
  const article = within(await screen.findByRole("article", { name: "Propor e aplicar" }));
  expect(article.getByRole("button", { name: "Cancelar execução" })).toBeTruthy();
  runs = [{
    run: { ...waiting.run, status: "succeeded", finished_at: now, waiting_since: null },
    steps: [
      waiting.steps[0]!, step("confirmar", { status: "succeeded", output: "Aprovado" }),
      step("aplicar", { status: "succeeded", output: "Feito.", worktrees: ["t2"] }),
      step("aplicar[1]", { status: "succeeded" }), step("aplicar[0]", { status: "failed", error: "quebrou" }),
    ],
  }];
  act(() => push({ kind: "workflow_run_changed", data: { run: "r1" } }));
  expect(await article.findByRole("link", { name: "Revisar e mesclar" })).toBeTruthy();
  expect(article.queryByRole("button", { name: "Cancelar execução" })).toBeNull();
  expect(article.getByText("Aprovada")).toBeTruthy();
  expect(article.getByText("Feito.")).toBeTruthy();
  const items = within(article.getByRole("list", { name: "Itens de Aplicar" }));
  expect(items.getAllByRole("listitem").map((li) => li.textContent)).toEqual([expect.stringMatching(/^Item 1.*quebrou$/), expect.stringMatching(/^Item 2/)]);
});

test("cancelar pede confirmação, e a que falhou se retoma numa execução nova", async () => {
  runs = [waiting];
  const cancel = vi.spyOn(api, "cancelWorkflowRun").mockImplementation(async () => {
    runs = [{ ...waiting, run: { ...waiting.run, status: "cancelled", error: "cancelada pelo usuário", finished_at: now } }];
    return runs[0]!.run;
  });
  const resume = vi.spyOn(api, "resumeWorkflowRun").mockImplementation(async () => {
    runs = [...runs, { ...waiting, run: { ...waiting.run, id: "r2", resumed_from: "r1" } }];
    return runs[1]!.run;
  });
  const router = renderApp("/workflows?tab=runs&run=r1");
  fireEvent.click(await screen.findByRole("button", { name: "Cancelar execução" }));
  const dialog = within(await screen.findByRole("alertdialog"));
  fireEvent.click(dialog.getByRole("button", { name: "Parar a execução" }));
  await waitFor(() => expect(cancel).toHaveBeenCalledWith("r1"));
  fireEvent.click(await screen.findByRole("button", { name: "Retomar" }));
  await waitFor(() => expect(resume).toHaveBeenCalledWith("r1"));
  await waitFor(() => expect(router.state.location.search).toEqual({ tab: "runs", run: "r2" }));
  expect(await screen.findByRole("button", { name: "continua a execução r1" })).toBeTruthy();
});

test("a tarefa de um passo volta para a execução, e o trabalho dela não espera a pessoa enquanto o workflow roda", async () => {
  runs = [{ ...waiting, run: { ...waiting.run, status: "running" } }];
  const task = { ...taskDefaults, id: "t1", status: "review", prompt: "Proponha", agent: "claude_code", cwd: "/src/loja", autonomy: "full", created_at: now,
    meta: { "workflow-run.id": "r1", "workflow-run.name": "Propor e aplicar" } } as unknown as Task;
  vi.spyOn(api, "tasks").mockResolvedValue([task]);
  vi.spyOn(api, "task").mockResolvedValue(task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  renderApp("/tasks/t1");
  const link = await screen.findByRole("link", { name: /Passo do workflow Propor e aplicar/ });
  expect(link.getAttribute("href")).toContain("run=r1");
  expect(screen.getByRole("button", { name: "Aguardando você" })).toBeTruthy();
});

test("a resposta do último passo abre automaticamente quando a execução termina ao vivo", async () => {
  runs = [{
    run: { ...waiting.run, status: "running", waiting_since: null },
    steps: [
      step("propor", { status: "succeeded", started_at: now, finished_at: now, output: "Plano final pronto." }),
      step("confirmar", { status: "running", started_at: now }),
      step("aplicar"),
    ],
  }];
  renderApp("/workflows?tab=runs&run=r1");
  const article = within(await screen.findByRole("article", { name: "Propor e aplicar" }));
  const trigger = article.getByRole("button", { name: "Resposta de Propor a mudança" });
  expect(trigger.getAttribute("aria-expanded")).toBe("false");
  runs = [{
    run: { ...waiting.run, status: "succeeded", finished_at: now, waiting_since: null },
    steps: [
      step("propor", { status: "succeeded", started_at: now, finished_at: now, output: "Plano final pronto." }),
      step("confirmar", { status: "succeeded", output: "Aprovado" }),
      step("aplicar", { status: "skipped" }),
    ],
  }];
  act(() => push({ kind: "workflow_run_changed", data: { run: "r1" } }));
  await waitFor(() => expect(trigger.getAttribute("aria-expanded")).toBe("true"));
  expect(article.getByText("Plano final pronto.")).toBeTruthy();
});

test("trocar o espaço de trabalho atualiza a execução exibida automaticamente em WorkflowRuns", async () => {
  const runLoja: WorkflowRunDetail = {
    ...waiting,
    run: { ...waiting.run, id: "r-loja", title: "Fluxo Loja", project: "p-loja", status: "succeeded", finished_at: now, waiting_since: null },
  };
  const runSite: WorkflowRunDetail = {
    ...waiting,
    run: { ...waiting.run, id: "r-site", title: "Fluxo Site", project: "p-site", status: "succeeded", finished_at: now, waiting_since: null },
  };
  runs = [runLoja, runSite];
  setProjectScope("project:p-loja");
  renderApp("/workflows?tab=runs");
  expect(await screen.findByRole("article", { name: "Fluxo Loja" })).toBeTruthy();
  act(() => setProjectScope("project:p-site"));
  expect(await screen.findByRole("article", { name: "Fluxo Site" })).toBeTruthy();
});

const SPLIT = SOURCE.replace("    permission: read-only\n    prompt: Proponha.", `    output:
      format: json
      schema:
        properties:
          partes: { type: array, minItems: 1, items: { properties: { nivel: { enum: [light, strong] } } } }
    prompt: Proponha.`).replace("    level: standard\n", `    level: "{{ item.nivel }}"
    for_each: "{{ steps.propor.json.partes }}"
    item_id: nome
    item_needs: depende_de
`);
const parts = { resumo: "Duas partes.", partes: [
  { nome: "API", nivel: "light", depende_de: [], pedido: "Crie a rota.", pronto_quando: ["cargo test"] },
  { nome: "Tela", nivel: "strong", depende_de: ["API"], pedido: "Mostre a lista.", pronto_quando: ["pnpm test"] },
] };
const splitRun = (): WorkflowRunDetail => ({
  run: { ...waiting.run, source: SPLIT },
  steps: [step("propor", { status: "succeeded", output: JSON.stringify(parts), output_json: parts }), waiting.steps[1]!, step("aplicar")],
});

test("a divisão aparece em cartões, e a pessoa tira ou muda uma parte antes de aprovar", async () => {
  runs = [splitRun()];
  const answer = vi.spyOn(api, "answerWorkflow").mockResolvedValue(waiting);
  renderApp("/workflows?tab=runs");
  const card = within(await screen.findByRole("region", { name: "Confirmação: Você confirma" }));
  const list = within(card.getByRole("list", { name: "Partes" }));
  const screenPart = within(list.getByRole("listitem", { name: "Tela" }));
  expect(screenPart.getByText("Forte")).toBeTruthy();
  expect(screenPart.getByText("depois de API")).toBeTruthy();
  expect(screenPart.getByText("Pronto quando")).toBeTruthy();
  expect(card.getByText("Duas partes.")).toBeTruthy();
  expect(card.queryByText(/"partes"/), "sem JSON cru").toBeNull();

  // Sem mexer em nada, aprovar não manda uma divisão.
  fireEvent.click(card.getByRole("button", { name: "Tirar API" }));
  expect(list.queryByRole("listitem", { name: "API" })).toBeNull();
  expect((list.getByRole("button", { name: "Tirar Tela" }) as HTMLButtonElement).disabled, "a última fica").toBe(true);
  fireEvent.click(card.getByRole("button", { name: "Desfazer as minhas mudanças" }));
  expect(card.getByRole("button", { name: "Aprovar" })).toBeTruthy();

  fireEvent.click(card.getByRole("button", { name: "Tirar API" }));
  fireEvent.click(card.getByRole("button", { name: "Mudar Tela" }));
  expect(card.getByRole("combobox", { name: "Nível do modelo" })).toBeTruthy();
  type(card.getByRole("textbox", { name: "Pedido" }), "Mostre a lista com filtro.");
  type(card.getByRole("textbox", { name: "Pronto quando (um por linha)" }), "pnpm test\n\npnpm lint");
  fireEvent.click(card.getByRole("button", { name: "Aprovar com as minhas mudanças" }));
  await waitFor(() => expect(answer).toHaveBeenCalledWith("r1", "confirmar", "approve", undefined, { resumo: "Duas partes.", partes: [
    // Quem esperava pela parte tirada deixa de esperar.
    { nome: "Tela", nivel: "strong", depende_de: [], pedido: "Mostre a lista com filtro.", pronto_quando: ["pnpm test", "pnpm lint"] },
  ] }));
});

test("a execução mostra o gasto por passo e no total, e roda de novo com o que foi usado", async () => {
  const spent = (key: string, cost: number | null, input: number) => ({ step: key, cost_usd: cost, cost_estimated: false, api_equivalent_usd: null, tokens: { input, output: 0 } });
  runs = [{
    run: { ...waiting.run, status: "succeeded", finished_at: now, waiting_since: null, attachments: [{ name: `${"a".repeat(32)}-tela.txt`, path: "/x", mime: "text/plain" }] },
    steps: [waiting.steps[0]!, step("aplicar", { status: "succeeded" }), step("aplicar[0]", { status: "succeeded" }), step("aplicar[1]", { status: "succeeded" })],
    usage: [spent("propor", 0.5, 1000), spent("aplicar[0]", 1, 2000), spent("aplicar[1]", null, 3000)],
  }];
  vi.spyOn(api, "attachmentBlob").mockResolvedValue(new Blob(["x"]));
  const upload = vi.spyOn(api, "uploadPendingAttachment").mockResolvedValue({ name: "nova-tela.txt", path: "/y", mime: "text/plain" });
  const run = vi.spyOn(api, "runWorkflow").mockResolvedValue({ ...waiting.run, id: "r2" });
  renderApp("/workflows?tab=runs&run=r1");
  const article = within(await screen.findByRole("article", { name: "Propor e aplicar" }));
  expect(article.getByTitle("O que os agents desta execução gastaram até agora").textContent).toMatch(/1,50 · 6\smil tokens$/);
  expect(article.getByText(/1,00 · 5\smil tokens/), "o laço soma os itens").toBeTruthy();

  fireEvent.click(await article.findByRole("button", { name: "Rodar de novo" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Rodar Propor e aplicar" }));
  expect((dialog.getByRole("textbox", { name: "O que mudar" }) as HTMLTextAreaElement).value).toBe("Cobrar frete");
  await waitFor(() => expect((upload.mock.calls[0]?.[0] as File | undefined)?.name).toBe("tela.txt"));
  await waitFor(() => expect((dialog.getByRole("button", { name: "Rodar" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(dialog.getByRole("button", { name: "Rodar" }));
  await waitFor(() => expect(run).toHaveBeenCalledWith("propor", "p-loja", { pedido: "Cobrar frete" }, ["nova-tela.txt"], []));
});

test("o que foi citado no pedido aparece na execução, e rodar de novo o leva sem exigir texto", async () => {
  const part = { type: "reference" as const, kind: "item" as const, label: "#42 Frete errado", text: "Item 42 de GitHub: Frete errado" };
  const other = { ...part, label: "#43 Cupom", text: "Item 43 de GitHub: Cupom" };
  runs = [{ ...splitRun(), run: { ...waiting.run, status: "succeeded", finished_at: now, waiting_since: null, inputs: { pedido: "" }, parts: [part, other] } }];
  const run = vi.spyOn(api, "runWorkflow").mockResolvedValue({ ...waiting.run, id: "r2" });
  renderApp("/workflows?tab=runs");
  const article = within(await screen.findByRole("article", { name: "Propor e aplicar" }));
  expect(within(article.getByRole("list", { name: "Foi com a mensagem" })).getAllByRole("listitem")).toHaveLength(2);
  fireEvent.click(await article.findByRole("button", { name: "Rodar de novo" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Rodar Propor e aplicar" }));
  fireEvent.click(dialog.getByRole("button", { name: "Remover #43 Cupom" }));
  fireEvent.click(dialog.getByRole("button", { name: "Rodar" }));
  await waitFor(() => expect(run).toHaveBeenCalledWith("propor", "p-loja", { pedido: "" }, [], [part]));
});

test("desfazer com uma parte em edição volta também o que o campo mostra", async () => {
  runs = [splitRun()];
  renderApp("/workflows?tab=runs");
  const card = within(await screen.findByRole("region", { name: "Confirmação: Você confirma" }));
  fireEvent.click(card.getByRole("button", { name: "Mudar API" }));
  const lines = card.getByRole<HTMLTextAreaElement>("textbox", { name: "Pronto quando (um por linha)" });
  fireEvent.change(lines, { target: { value: "cargo test\ncargo clippy\n" } });
  expect(lines.value).toBe("cargo test\ncargo clippy\n");
  fireEvent.click(card.getByRole("button", { name: "Desfazer as minhas mudanças" }));
  expect(lines.value).toBe("cargo test");
});

test("novo workflow diz que carrega enquanto os modelos não chegam", async () => {
  vi.spyOn(api, "workflowTemplates").mockReturnValue(new Promise(() => {}));
  renderApp("/workflows");
  fireEvent.click(await screen.findByRole("button", { name: "Novo workflow" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo workflow" }));
  expect(dialog.getByRole("status").textContent).toBe("Carregando…");
});

test("uma releitura da execução que falha não apaga os passos que já estavam na tela", async () => {
  runs = [{ run: { ...waiting.run, status: "running", waiting_since: null }, steps: [step("propor", { status: "running", started_at: now }), step("confirmar"), step("aplicar")] }];
  renderApp("/workflows?tab=runs");
  const article = await screen.findByRole("article", { name: "Propor e aplicar" });
  vi.mocked(api.workflowRun).mockRejectedValue(new Error("daemon reiniciando"));
  act(() => push({ kind: "workflow_run_changed", data: { run: "r1" } }));
  await waitFor(() => expect(api.workflowRun).toHaveBeenCalledTimes(2));
  await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
  expect(screen.queryByText("daemon reiniciando")).toBeNull();
  expect(article.isConnected).toBe(true);
});
