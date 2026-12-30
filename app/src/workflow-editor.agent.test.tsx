import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, api, type WorkflowInfo, type WorkflowText } from "@/api";
import { runAction } from "@/lib/actions";
import { createAppRouter } from "@/router";
import { taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();
const now = new Date().toISOString();
const SOURCE = `version: 3
name: propor
title: Propor e aplicar
steps:
  - id: propor
    name: Propor a mudança
    level: strong
    permission: read-only
    prompt: Proponha.
  - id: aplicar
    name: Aplicar
    level: standard
    permission: full
    worktree: true # numa cópia
    prompt: Aplique {{ steps.propor.output }}
`;
const info: WorkflowInfo = { name: "propor", title: "Propor e aplicar", steps: 2, permission: "full", errors: [], inputs: [] };
const text = (source = SOURCE, hash = "h1"): WorkflowText => ({ name: "propor", source, hash, diagnostics: [] });

beforeEach(() => {
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR" }));
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    send() {}
    close() {}
  });
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([{ id: "p-loja", name: "Loja", path: "/src/loja", created_at: now }]);
  vi.spyOn(api, "workspaces").mockResolvedValue([]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "jobs").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true }]);
  vi.spyOn(api, "workflows").mockResolvedValue([info]);
  vi.spyOn(api, "workflow").mockResolvedValue(text());
  vi.spyOn(api, "checkWorkflow").mockResolvedValue([]);
  vi.spyOn(api, "workflowTools").mockResolvedValue({ tools: [], skipped: [] });
});

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function openEditor() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const router = createAppRouter(createMemoryHistory({ initialEntries: ["/workflows/propor"] }));
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  await screen.findByRole("heading", { level: 1, name: "Propor e aplicar" });
  return router;
}

const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });
const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;
/** Abre um passo pelo desenho e devolve os campos dele. */
async function openStep(name: string) {
  fireEvent.click(await screen.findByRole("button", { name: new RegExp(`${name}`), pressed: false }));
  return within(await screen.findByRole("region", { name: `Passo ${name}` }));
}
async function yaml() {
  expect((await agent.act({ steps: [{ ref: "Visão", action: "setValue", args: ["yaml"] }] })).ok).toBe(true);
  return (await screen.findByRole("textbox", { name: "YAML de Propor e aplicar" })) as HTMLTextAreaElement;
}

test("mudar um campo no desenho muda o YAML e grava com o texto de que partiu", async () => {
  const save = vi.spyOn(api, "saveWorkflow").mockImplementation(async (name, source) => ({ name, source, hash: "h2", diagnostics: [] }));
  await openEditor();
  expect(button("Salvar").disabled).toBe(true);
  const fields = await openStep("Aplicar");
  type(fields.getByRole("textbox", { name: "O que fazer" }), "Aplique e teste.\nDiga o que mudou.");
  expect((await agent.act({ steps: [{ ref: "Acesso", action: "setValue", args: ["read-only"] }] })).ok).toBe(true);
  expect(button("Rodar").disabled, "salve antes de rodar").toBe(true);
  const expected = SOURCE.replace("permission: full", "permission: read-only")
    .replace("prompt: Aplique {{ steps.propor.output }}", "prompt: |\n      Aplique e teste.\n      Diga o que mudou.");
  expect((await yaml()).value).toBe(expected);
  fireEvent.click(button("Salvar"));
  await waitFor(() => expect(save).toHaveBeenCalledWith("propor", expected, "h1"));
  await screen.findByText("propor.yaml · Salvo");
  expect(button("Rodar").disabled).toBe(false);
});

test("escolher quem faz tira as outras formas de dizer, e o menu insere o que o passo pode citar", async () => {
  await openEditor();
  const fields = await openStep("Aplicar");
  expect((await agent.act({ steps: [{ ref: "Quem faz", action: "setValue", args: ["agent:claude"] }] })).ok).toBe(true);
  fireEvent.click(fields.getByRole("button", { name: "Inserir em O que fazer" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "steps.propor.output" }));
  const { value } = await yaml();
  expect(value).toContain("agent: claude\n");
  expect(value).not.toContain("level: standard");
  expect(value.match(/\{\{ steps\.propor\.output \}\}/g)).toHaveLength(2);
});

test("o passo do desenho recebe o clique do mouse, mesmo com o nó parado", async () => {
  await openEditor();
  const card = await screen.findByRole("button", { name: /Aplicar/, pressed: false });
  // O jsdom não calcula quem está por baixo do ponteiro: confere a causa, o nó sem eventos e o botão que os religa.
  expect((card.closest(".react-flow__node") as HTMLElement).style.pointerEvents).toBe("none");
  expect(card.className).toContain("pointer-events-auto");
});

test("a revisão escolhe quem confere, guarda o que já foi escrito e some do YAML", async () => {
  await openEditor();
  let fields = await openStep("Aplicar");
  const choose = async (ref: string, value: string) => expect((await agent.act({ steps: [{ ref, action: "setValue", args: [value] }] })).ok).toBe(true);
  // O YAML de agora, e de volta ao desenho.
  const source = async () => {
    const { value } = await yaml();
    fireEvent.click(screen.getByRole("radio", { name: "Desenho" }));
    // O passo continua escolhido.
    fields = within(await screen.findByRole("region", { name: "Passo Aplicar" }));
    return value;
  };
  await choose("Quem revisa", "me");
  expect(await source()).toContain("confirm: true");
  await choose("Quem revisa", "level:strong");
  type(fields.getByRole("textbox", { name: "O que conferir" }), "Rode os testes");
  await choose("Se aprovar", "me");
  await choose("Se ainda houver problema", "fail");
  await choose("Quem revisa", "level:light");
  const value = await source();
  for (const line of ["level: light", "prompt: Rode os testes", "confirm: true", "on_reject: fail"]) expect(value).toContain(line);
  await choose("Quem revisa", "none");
  expect(await source()).toBe(SOURCE);
});

test("acrescentar, renomear e tirar um passo", async () => {
  await openEditor();
  await openStep("Propor a mudança");
  fireEvent.click(button("Acrescentar passo"));
  fireEvent.click(await screen.findByRole("menuitem", { name: /Confirmação/ }));
  // Entra logo depois do escolhido, revisando a resposta dele, e já fica aberto.
  const confirm = within(await screen.findByRole("region", { name: "Passo Você confirma" }));
  fireEvent.click(confirm.getByRole("button", { name: "Condições e mais" }));
  const id = confirm.getByRole("textbox", { name: "Id do passo" });
  type(id, "ok");
  fireEvent.blur(id);
  let area = await yaml();
  expect(area.value).toMatch(/- id: ok\n    name: Você confirma\n    type: confirm\n    message: Posso continuar\?\n    reviews: propor\n  - id: aplicar/);
  expect((await agent.act({ steps: [{ ref: "Visão", action: "setValue", args: ["draw"] }] })).ok).toBe(true);
  fireEvent.click(within(await screen.findByRole("region", { name: "Passo Você confirma" })).getByRole("button", { name: "Tirar passo" }));
  area = await yaml();
  expect(area.value).toBe(SOURCE);
  await screen.findByText("propor.yaml · Salvo");
});

test("um passo de plugin escolhe a ferramenta e preenche o que ela pede, com o tipo certo", async () => {
  vi.spyOn(api, "workflowTools").mockResolvedValue({
    tools: [{ name: "github__comentar", description: "Comenta num PR.", inputSchema: { type: "object", required: ["pr"], properties: { pr: { type: "integer" }, texto: { type: "string" } } } }],
    skipped: [{ source: "plugin:jira", reason: "ferramentas sem preset não autorizadas" }],
  });
  await openEditor();
  fireEvent.click(button("Acrescentar passo"));
  fireEvent.click(await screen.findByRole("menuitem", { name: /Ferramenta de plugin/ }));
  const fields = within(await screen.findByRole("region", { name: "Passo Ferramenta de plugin" }));
  expect(await fields.findByText("jira: ferramentas sem preset não autorizadas")).toBeTruthy();
  expect((await agent.act({ steps: [{ ref: "Ferramenta", action: "setValue", args: ["github__comentar"] }] })).ok).toBe(true);
  type(await fields.findByRole("textbox", { name: "pr" }), "12");
  type(fields.getByRole("textbox", { name: "texto (opcional)" }), "Pronto");
  expect((await yaml()).value).toContain("tool: github__comentar\n    inputs: { pr: 12, texto: Pronto }");
});

test("os problemas do daemon aparecem no passo e na lista, e impedem de rodar", async () => {
  vi.spyOn(api, "checkWorkflow").mockResolvedValue([
    { code: "invalid_level", severity: "error", message: "nível desconhecido", fix: "Use `light`.", path: "steps[1].level", line: 12, col: 5 },
  ]);
  await openEditor();
  const problems = within(await screen.findByRole("list", { name: "Problemas" }));
  await waitFor(() => expect(button("Rodar").disabled).toBe(true));
  fireEvent.click(problems.getByRole("button", { name: /Linha 12: nível desconhecido/ }));
  expect(await screen.findByRole("region", { name: "Passo Aplicar" })).toBeTruthy();
  expect(screen.getByRole("button", { name: /Tem erros.*Aplicar/, pressed: true })).toBeTruthy();
});

test("o workflow mudou em outro lugar: nada é gravado por cima sem a pessoa pedir", async () => {
  const theirs = text(SOURCE.replace("Proponha.", "Proponha outra coisa."), "h9");
  const save = vi.spyOn(api, "saveWorkflow").mockRejectedValueOnce(new ApiError("mudou", 409, "conflict"));
  await openEditor();
  type((await openStep("Aplicar")).getByRole("textbox", { name: "Nome do passo" }), "Meu nome");
  vi.spyOn(api, "workflow").mockResolvedValue(theirs);
  fireEvent.click(button("Salvar"));
  const alert = within((await screen.findByText(/mudou em outra janela/)).closest("[role=alert]") as HTMLElement);
  save.mockImplementation(async (name, source) => ({ name, source, hash: "h10", diagnostics: [] }));
  fireEvent.click(alert.getByRole("button", { name: "Salvar o meu por cima" }));
  await waitFor(() => expect(save).toHaveBeenLastCalledWith("propor", expect.stringContaining("Meu nome"), undefined));
  await waitFor(() => expect(screen.queryByText(/mudou em outra janela/)).toBeNull());
});

test("sair com mudança por salvar pede confirmação, e Ctrl+S salva", async () => {
  const save = vi.spyOn(api, "saveWorkflow").mockImplementation(async (name, source) => ({ name, source, hash: "h2", diagnostics: [] }));
  const router = await openEditor();
  type((await openStep("Aplicar")).getByRole("textbox", { name: "Nome do passo" }), "Outro nome");
  fireEvent.click(screen.getByRole("link", { name: "Voltar aos workflows" }));
  const dialog = within(await screen.findByRole("alertdialog", { name: "Sair sem salvar?" }));
  fireEvent.click(dialog.getByRole("button", { name: "Continuar editando" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(router.state.location.pathname).toBe("/workflows/propor");
  runAction("workflows.save");
  await waitFor(() => expect(save).toHaveBeenCalled());
  await screen.findByText("propor.yaml · Salvo");
  fireEvent.click(screen.getByRole("link", { name: "Voltar aos workflows" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/workflows"));
});

test("sem passo escolhido, os campos são os do workflow: nome, limites e entradas", async () => {
  await openEditor();
  const settings = within(screen.getByRole("region", { name: "Workflow" }));
  type(settings.getByRole("textbox", { name: "Descrição" }), "Propõe e aplica.");
  fireEvent.click(settings.getByRole("button", { name: "Acrescentar entrada" }));
  const input = within(await settings.findByRole("listitem", { name: "O que perguntar ao rodar" }));
  type(input.getByRole("textbox", { name: "Pergunta" }), "Qual módulo?");
  const { value } = await yaml();
  expect(value).toContain("title: Propor e aplicar\ndescription: Propõe e aplica.\ninputs:\n  - { id: entrada, prompt: Qual módulo?, type: text, required: true }\nsteps:");
});

test("recarregar em conflito 409 busca a versão atual do daemon e descarta o rascunho local", async () => {
  const theirs = text(SOURCE.replace("Proponha.", "Versão do daemon."), "h9");
  vi.spyOn(api, "saveWorkflow").mockRejectedValueOnce(new ApiError("mudou", 409, "conflict"));
  await openEditor();
  type((await openStep("Aplicar")).getByRole("textbox", { name: "Nome do passo" }), "Meu nome");
  const fetchWorkflow = vi.spyOn(api, "workflow").mockResolvedValue(theirs);
  fireEvent.click(button("Salvar"));
  const alert = within((await screen.findByText(/mudou em outra janela/)).closest("[role=alert]") as HTMLElement);
  fireEvent.click(alert.getByRole("button", { name: "Descartar o meu e recarregar" }));
  await waitFor(() => expect(fetchWorkflow).toHaveBeenCalledWith("propor"));
  await waitFor(() => expect(screen.queryByText(/mudou em outra janela/)).toBeNull());
  expect((await yaml()).value).toContain("Versão do daemon.");
  expect((await yaml()).value).not.toContain("Meu nome");
  await screen.findByText("propor.yaml · Salvo");
});

test("campos de lista por linha preservam espaços durante a digitação e trocar tipo de entrada limpa choices e default inválido", async () => {
  await openEditor();
  const settings = within(screen.getByRole("region", { name: "Workflow" }));
  fireEvent.click(settings.getByRole("button", { name: "Acrescentar entrada" }));
  const input = within(await settings.findByRole("listitem", { name: "O que perguntar ao rodar" }));
  expect((await agent.act({ steps: [{ ref: "Tipo", action: "setValue", args: ["choice"] }] })).ok).toBe(true);
  const choices = (await input.findByRole("textbox", { name: "Opções, uma por linha" })) as HTMLTextAreaElement;
  type(choices, "Alta ");
  expect(choices.value).toBe("Alta ");
  type(choices, "Alta prioridade");
  type(input.getByRole("textbox", { name: "Valor padrão" }), "Alta prioridade");
  expect((await agent.act({ steps: [{ ref: "Tipo", action: "setValue", args: ["bool"] }] })).ok).toBe(true);
  const { value } = await yaml();
  expect(value).not.toContain("choices:");
  expect(value).not.toContain("default:");
});

test("campo Ao mesmo tempo em for_each pode ser apagado e editado sem travar em 1", async () => {
  await openEditor();
  const fields = await openStep("Aplicar");
  fireEvent.click(fields.getByRole("button", { name: "Condições e mais" }));
  type(fields.getByRole("textbox", { name: "Repetir para cada item de" }), "{{ steps.propor.json.itens }}");
  const parallel = (await fields.findByRole("textbox", { name: "Ao mesmo tempo" })) as HTMLInputElement;
  expect(parallel.value).toBe("");
  expect(parallel.placeholder).toBe("1");
  type(parallel, "3");
  expect(parallel.value).toBe("3");
  type(parallel, "");
  expect(parallel.value).toBe("");
});

test("editar um argumento de passo de plugin preserva comentários e bloco multilinha no YAML", async () => {
  const toolSource = `version: 3
name: propor
title: Propor e aplicar
steps:
  - id: comentar
    name: Comentar
    type: tool
    tool: github__comentar
    inputs:
      pr: 12 # número do PR
      texto: |
        Linha 1
        Linha 2
`;
  vi.spyOn(api, "workflow").mockResolvedValue(text(toolSource, "h1"));
  vi.spyOn(api, "workflowTools").mockResolvedValue({
    tools: [{ name: "github__comentar", description: "Comenta.", inputSchema: { type: "object", required: ["pr"], properties: { pr: { type: "integer" }, texto: { type: "string" } } } }],
    skipped: [],
  });
  await openEditor();
  const fields = await openStep("Comentar");
  type(await fields.findByRole("textbox", { name: "pr" }), "99");
  const { value } = await yaml();
  expect(value).toContain("pr: 99 # número do PR");
  expect(value).toContain("texto: |\n        Linha 1\n        Linha 2");
});
