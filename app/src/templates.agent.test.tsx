import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider, createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@ui-sdk/react/toast";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Task, type TaskTemplate } from "@/api";
import { runAction } from "@/lib/actions";
import { createAppRouter } from "@/router";
import { taskDefaults, taskCountsDefaults } from "@/test/fixtures";

const agent = createAgent();

const project = { id: "p1", name: "meu app", path: "/projetos/meu app", created_at: "2026-11-24T00:00:00Z" };

const template: TaskTemplate = {
  id: "tpl1",
  name: "Rodar testes",
  agent: "codex",
  prompt: "rode a suíte inteira e conserte o que quebrar",
  project_id: "p1",
  preset_id: null,
  role: "testador",
  model: null,
  effort: null,
  autonomy: "read_only",
  isolated: false,
  created_at: "2026-11-24T00:00:00Z",
  updated_at: "2026-11-24T00:00:00Z",
};

const started: Task = { ...taskDefaults,
  id: "abcdef12-2222-3333-4444-555555555555",
  agent: "codex",
  prompt: template.prompt,
  cwd: project.path,
  role: "testador",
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
  turns: 1,
};

function setup(templates: TaskTemplate[]) {
  vi.spyOn(api, "tasks").mockResolvedValue([]);
  vi.spyOn(api, "task").mockResolvedValue(started);
  vi.spyOn(api, "events").mockResolvedValue([]);
  vi.spyOn(api, "taskTree").mockResolvedValue([started]);
  vi.spyOn(api, "taskCounts").mockResolvedValue(taskCountsDefaults);
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "presets").mockResolvedValue([]);
  vi.spyOn(api, "projectGit").mockResolvedValue(null);
  vi.spyOn(api, "projectIntegrations").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue([]);
  vi.spyOn(api, "agents").mockResolvedValue([
    { kind: "claude_code", label: "Claude Code", binary: "claude", path: "/bin/claude", available: true },
    { kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true },
    { kind: "omp", label: "Oh My Pi", binary: "omp", path: "/bin/omp", available: true },
  ]);
  vi.spyOn(api, "templates").mockResolvedValue(templates);
  vi.stubGlobal("WebSocket", class {
    onopen?: () => void;
    constructor() { queueMicrotask(() => this.onopen?.()); }
    close() {}
  });
  localStorage.setItem("av.settings", JSON.stringify({ language: "pt-BR", delegateOptionsOpen: true }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createAppRouter(createMemoryHistory());
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("salvar como modelo guarda o formulário do Delegar", async () => {
  setup([]);
  const create = vi.spyOn(api, "createTemplate").mockResolvedValue(template);
  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  {
    const result = await agent.act({
      steps: [
        { ref: "Agent", action: "setValue", args: ["codex"] },
        { ref: "Preset ou função", action: "setValue", args: ["testador"] },
        { ref: "Autonomia", action: "setValue", args: ["read_only"] },
        { ref: "Instruções", action: "setValue", args: ["rode os testes"] },
      ],
    });
    expect(result.ok, result.error?.message).toBe(true);
  }
  fireEvent.click(dialog.getByRole("button", { name: "Salvar como modelo" }));
  const name = await screen.findByRole("textbox", { name: "Nome do modelo" });
  fireEvent.change(name, { target: { value: "Rodar testes" } });
  fireEvent.click(screen.getByRole("button", { name: "Salvar modelo" }));
  await waitFor(() => expect(create).toHaveBeenCalled());
  expect(create.mock.calls[0][0]).toMatchObject({
    name: "Rodar testes",
    agent: "codex",
    prompt: "rode os testes",
    project_id: "p1",
    role: "testador",
    autonomy: "read_only",
    preset_id: null,
  });
});

test("usar modelo preenche o Delegar, e a paleta roda o modelo com um clique", async () => {
  const router = setup([template]);
  const run = vi.spyOn(api, "runTemplate").mockResolvedValue(started);
  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delegar tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  fireEvent.click(await dialog.findByRole("button", { name: "Usar modelo" }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Rodar testes" }));
  await waitFor(() =>
    expect(dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Instruções" }).value).toBe(template.prompt),
  );
  expect(dialog.getByRole("radio", { name: /Codex/ }).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));

  fireEvent.click(screen.getByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  fireEvent.click(await palette.findByRole("option", { name: "Rodar “Rodar testes”" }));
  await waitFor(() => expect(run).toHaveBeenCalledWith("tpl1", "p1", undefined));
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${started.id}`));
});

test("modelo com variáveis pede os valores antes de rodar", async () => {
  setup([{ ...template, prompt: "revise {{arquivo}} com foco em {{foco}}" }]);
  const run = vi.spyOn(api, "runTemplate").mockResolvedValue(started);
  fireEvent.click(await screen.findByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  fireEvent.click(await palette.findByRole("option", { name: "Rodar “Rodar testes”" }));
  const vars = within(await screen.findByRole("dialog", { name: "Rodar “Rodar testes”" }));
  expect(run).not.toHaveBeenCalled();
  const runButton = vars.getByRole("button", { name: "Rodar" });
  expect(runButton).toHaveProperty("disabled", true);
  fireEvent.change(vars.getByRole("textbox", { name: "arquivo" }), { target: { value: "src/a.ts" } });
  fireEvent.change(vars.getByRole("textbox", { name: "foco" }), { target: { value: "erros" } });
  fireEvent.click(runButton);
  await waitFor(() => expect(run).toHaveBeenCalledWith("tpl1", "p1", { arquivo: "src/a.ts", foco: "erros" }));
});

test("duplicar um modelo cria a cópia no daemon e já a abre para edição", async () => {
  setup([template]);
  const list = [template];
  vi.spyOn(api, "templates").mockImplementation(async () => [...list]);
  const copy: TaskTemplate = { ...template, id: "tpl2", name: "Rodar testes (cópia)" };
  const duplicate = vi.spyOn(api, "duplicateTemplate").mockImplementation(async () => {
    list.push(copy);
    return copy;
  });
  const update = vi.spyOn(api, "updateTemplate").mockImplementation(async (id, input) => ({ ...copy, ...input, id }));

  fireEvent.click(await screen.findByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  fireEvent.click(await palette.findByRole("option", { name: "Modelos de tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Modelos de tarefa" }));
  fireEvent.click(await dialog.findByRole("button", { name: "Duplicar o modelo Rodar testes" }));
  await waitFor(() => expect(duplicate).toHaveBeenCalledWith("tpl1"));

  const form = within(await dialog.findByRole("form", { name: "Editando Rodar testes (cópia)" }));
  expect(form.getByRole<HTMLInputElement>("textbox", { name: "Nome do modelo" }).value).toBe("Rodar testes (cópia)");
  fireEvent.input(form.getByRole("textbox", { name: "Nome do modelo" }), { target: { value: "Rodar testes rápidos" } });
  fireEvent.input(form.getByRole("textbox", { name: "Instruções" }), { target: { value: "rode só os testes rápidos" } });
  fireEvent.click(form.getByRole("button", { name: "Salvar" }));
  await waitFor(() => expect(update).toHaveBeenCalled());
  expect(update.mock.calls[0][0]).toBe("tpl2");
  expect(update.mock.calls[0][1]).toMatchObject({
    name: "Rodar testes rápidos",
    prompt: "rode só os testes rápidos",
    agent: "codex",
    project_id: "p1",
    role: "testador",
    autonomy: "read_only",
  });
  expect(update.mock.calls[0][1]).not.toHaveProperty("id");
  await waitFor(() => expect(dialog.queryByRole("form")).toBeNull());
});

test("excluir um modelo pede confirmação, e a falha aparece", async () => {
  setup([template]);
  const remove = vi.spyOn(api, "deleteTemplate").mockRejectedValue(new Error("banco ocupado"));
  const error = vi.spyOn(toast, "error");
  fireEvent.click(await screen.findByRole("button", { name: "Paleta de comandos" }));
  const palette = within(await screen.findByRole("dialog", { name: "Paleta de comandos" }));
  fireEvent.click(await palette.findByRole("option", { name: "Modelos de tarefa" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Modelos de tarefa" }));
  const ask = async () => {
    fireEvent.click(await dialog.findByRole("button", { name: "Excluir o modelo Rodar testes" }));
    return within(await screen.findByRole("alertdialog", { name: "Excluir o modelo Rodar testes?" }));
  };
  fireEvent.click((await ask()).getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(remove).not.toHaveBeenCalled();
  // Cancelar volta à lista, com o diálogo aberto.
  expect(dialog.getByRole("button", { name: "Excluir o modelo Rodar testes" })).toBeTruthy();

  fireEvent.click((await ask()).getByRole("button", { name: "Excluir" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith("tpl1"));
  await waitFor(() => expect(error).toHaveBeenCalledWith("Não deu para excluir o modelo", { description: "banco ocupado" }));
});

test("a exclusão de modelo pedida fora do diálogo também confirma", async () => {
  setup([template]);
  const remove = vi.spyOn(api, "deleteTemplate").mockResolvedValue(undefined);
  await screen.findByRole("button", { name: "Paleta de comandos" });
  act(() => { runAction("template.delete", { kind: "template", template }); });
  const sure = within(await screen.findByRole("alertdialog", { name: "Excluir o modelo Rodar testes?" }));
  expect(remove).not.toHaveBeenCalled();
  fireEvent.click(sure.getByRole("button", { name: "Excluir" }));
  await waitFor(() => expect(remove).toHaveBeenCalledWith("tpl1"));
});

test("Enter no nome do modelo salva o modelo, sem delegar a tarefa", async () => {
  setup([]);
  const create = vi.spyOn(api, "createTemplate").mockResolvedValue(template);
  const trigger = await screen.findByRole("button", { name: "Novo trabalho" });
  await waitFor(() => expect(trigger).toHaveProperty("disabled", false));
  act(() => { runAction("tasks.delegate", { kind: "prefill", prompt: "rode os testes", cwd: project.path }); });
  const dialog = within(await screen.findByRole("dialog", { name: "Delegar tarefa" }));
  await waitFor(() => expect(dialog.getByRole("button", { name: "Salvar como modelo" })).toHaveProperty("disabled", false));
  fireEvent.click(dialog.getByRole("button", { name: "Salvar como modelo" }));
  const name = await screen.findByRole<HTMLInputElement>("textbox", { name: "Nome do modelo" });
  // O campo está dentro do formulário do Delegar: sem segurar o Enter, o navegador envia a tarefa.
  expect(name.form).toBeTruthy();
  expect(fireEvent.keyDown(name, { key: "Enter" })).toBe(false);
  expect(create).not.toHaveBeenCalled();
  fireEvent.change(name, { target: { value: "Rodar testes" } });
  // Confirmar a composição de um acento ou ideograma não salva.
  fireEvent.keyDown(name, { key: "Enter", isComposing: true });
  expect(create).not.toHaveBeenCalled();
  act(() => {
    expect(fireEvent.keyDown(name, { key: "Enter" })).toBe(false);
    expect(fireEvent.keyDown(name, { key: "Enter" })).toBe(false);
  });
  await waitFor(() => expect(create).toHaveBeenCalledWith(expect.objectContaining({ name: "Rodar testes", prompt: "rode os testes" })));
  await waitFor(() => expect(screen.queryByRole("textbox", { name: "Nome do modelo" })).toBeNull());
  expect(create).toHaveBeenCalledTimes(1);
});

test("rodar um modelo com variáveis pela lista de modelos fecha a lista", async () => {
  const router = setup([{ ...template, prompt: "revise {{arquivo}}" }]);
  const run = vi.spyOn(api, "runTemplate").mockResolvedValue(started);
  await screen.findByRole("button", { name: "Paleta de comandos" });
  act(() => { runAction("tasks.templates"); });
  const list = within(await screen.findByRole("dialog", { name: "Modelos de tarefa" }));
  fireEvent.click(await list.findByRole("button", { name: /^Rodar/ }));
  const vars = within(await screen.findByRole("dialog", { name: "Rodar “Rodar testes”" }));
  fireEvent.change(vars.getByRole("textbox", { name: "arquivo" }), { target: { value: "src/a.ts" } });
  fireEvent.click(vars.getByRole("button", { name: "Rodar" }));
  await waitFor(() => expect(run).toHaveBeenCalled());
  await waitFor(() => expect(router.state.location.pathname).toBe(`/tasks/${started.id}`));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Modelos de tarefa" })).toBeNull());
});
