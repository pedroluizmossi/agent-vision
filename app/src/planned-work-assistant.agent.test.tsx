import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createAgent } from "@ui-sdk/react/agent";
import { afterEach, expect, test, vi } from "vitest";
import { api, type Attachment, type EventKind, type PlannedWorkItem, type Project, type Task, type TaskEvent } from "@/api";
import { PlannedWorkEditor } from "@/components/PlannedWorkEditor";
import { keys } from "@/lib/daemon";
import i18n from "@/lib/i18n";
import { taskDefaults } from "@/test/fixtures";

const agent = createAgent({ allow: () => true });

const date = "2026-12-03T12:00:00Z";
const project: Project = { id: "project", name: "Catálogo", path: "/projetos/catalogo", created_at: date };
const feature: PlannedWorkItem = {
  id: "feature", project_id: project.id, title: "Busca do catálogo", kind: "feature", status: "open",
  parent_id: null, description: "", criteria: [], dependencies: [], review_required: false,
  integration_required: false, revision: 1, execution_id: null, note: null, evidence: [], accepted_at: null,
};

afterEach(() => vi.restoreAllMocks());

test("refina na mesma sessão, protege edições manuais e só grava ao salvar", async () => {
  await i18n.changeLanguage("pt-BR");
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  let task: Task = {
    ...taskDefaults, id: "assistant", agent: "codex", cwd: project.path, autonomy: "read_only", prompt: "",
    status: "queued", created_at: date, started_at: null, finished_at: null, summary: null, turns: 1,
    exit_code: null, session_id: "cli-session", cost_usd: null, retry_of: null, chat: true,
  };
  const events: TaskEvent[] = [];
  const publish = (...payloads: EventKind[]) => {
    for (const payload of payloads) events.push({ task_id: task.id, seq: events.length + 1, ts: date, ...payload });
    act(() => {
      client.setQueryData(keys.events(task.id), [...events]);
      client.setQueryData(keys.task(task.id), task);
    });
  };
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true }]);
  vi.spyOn(api, "task").mockImplementation(async () => task);
  vi.spyOn(api, "events").mockImplementation(async () => [...events]);
  const submit = vi.spyOn(api, "submit").mockImplementation(async (spec) => (task = { ...task, prompt: spec.prompt }));
  const send = vi.spyOn(api, "sendMessage").mockImplementation(async () => (task = { ...task, status: "queued", turns: 2 }));
  const create = vi.spyOn(api, "createPlannedWork").mockImplementation(async (_id, fields) => ({ ...feature, ...fields, id: "item" }));

  render(<QueryClientProvider client={client}>
    <PlannedWorkEditor projectId={project.id} items={[feature]} onSaved={() => {}} />
  </QueryClientProvider>);
  fireEvent.click(screen.getByRole("button", { name: "Novo item de trabalho" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo item de trabalho" }));
  const title = dialog.getByRole("textbox", { name: "Título" });
  const question = await dialog.findByRole("textbox", { name: "Mensagem para o assistente de planejamento" });
  const sendButton = dialog.getByRole<HTMLButtonElement>("button", { name: "Enviar ao assistente" });
  fireEvent.input(title, { target: { value: "Buscar produtos" } });
  fireEvent.input(question, { target: { value: "Como detalhar a busca?" } });
  await waitFor(() => expect(sendButton.disabled).toBe(false));
  fireEvent.click(sendButton);
  expect(await dialog.findByText("Como detalhar a busca?")).toBeTruthy();
  expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    cwd: project.path, chat: true, agent: "codex", autonomy: "read_only", delegates_to: [], connections: [],
    prompt: expect.stringContaining('"title":"Buscar produtos"'),
  }));
  expect(sendButton.disabled).toBe(true);

  fireEvent.input(title, { target: { value: "Busca por SKU" } });
  task = { ...task, status: "completed" };
  publish({ type: "user_message", text: task.prompt }, { type: "message", text: [
    "Podemos começar pelo código do produto.", "```planned-work",
    '{"title":"Busca por nome","description":"Buscar pelo código informado.","parent_id":"feature","dependencies":["feature"]}', "```",
  ].join("\n") }, { type: "status", status: "completed" });

  expect(await dialog.findByText("Podemos começar pelo código do produto.")).toBeTruthy();
  expect(dialog.getByText(/O rascunho mudou depois desta pergunta/)).toBeTruthy();
  expect(dialog.queryByRole("button", { name: "Aplicar sugestão: Título" })).toBeNull();
  expect(dialog.queryByRole("button", { name: "Aplicar sugestão: Dependências" })).toBeNull();
  expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Título" }).value).toBe("Busca por SKU");
  expect(dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Descrição" }).value).toBe("");
  fireEvent.click(dialog.getByRole("button", { name: "Aplicar sugestão: Descrição" }));
  fireEvent.click(dialog.getByRole("button", { name: "Aplicar sugestão: Item pai" }));
  expect(create).not.toHaveBeenCalled();

  fireEvent.input(question, { target: { value: "E os critérios?" } });
  fireEvent.click(sendButton);
  expect(await dialog.findByText("E os critérios?")).toBeTruthy();
  expect(submit).toHaveBeenCalledTimes(1);
  expect(send).toHaveBeenCalledWith(task.id, expect.stringContaining('"title":"Busca por SKU","description":"Buscar pelo código informado.","parent_id":"feature"'), {});
  task = { ...task, status: "completed" };
  publish({ type: "user_message", text: send.mock.calls[0][1] }, {
    type: "result", text: '```planned-work\n{"criteria":["Encontra o produto por SKU"]}\n```', is_error: false, duration_ms: 10, cost_usd: null,
  }, { type: "status", status: "completed" });
  fireEvent.click(await dialog.findByRole("button", { name: "Aplicar sugestão: Critérios de aceite" }));
  expect(dialog.getByText("Podemos começar pelo código do produto.")).toBeTruthy();
  expect(create).not.toHaveBeenCalled();

  fireEvent.click(dialog.getByRole("button", { name: "Salvar item de trabalho" }));
  await waitFor(() => expect(create).toHaveBeenCalledWith(project.id, expect.objectContaining({
    kind: "task", title: "Busca por SKU", description: "Buscar pelo código informado.", parent_id: feature.id,
    criteria: ["Encontra o produto por SKU"], dependencies: [],
  })));
});

test("envia anexos no primeiro turno e nos seguintes, sem perdê-los se o envio falhar", async () => {
  await i18n.changeLanguage("pt-BR");
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  let task: Task = {
    ...taskDefaults, id: "assistant", agent: "codex", cwd: project.path, autonomy: "read_only", prompt: "",
    status: "queued", created_at: date, started_at: null, finished_at: null, summary: null, turns: 1,
    exit_code: null, session_id: "cli-session", cost_usd: null, retry_of: null, chat: true,
  };
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "agents").mockResolvedValue([{ kind: "codex", label: "Codex", binary: "codex", path: "/bin/codex", available: true }]);
  vi.spyOn(api, "task").mockImplementation(async () => task);
  vi.spyOn(api, "events").mockResolvedValue([]);
  const blob = vi.spyOn(api, "attachmentBlob").mockResolvedValue(new Blob(["anexo"]));
  const firstFile = new File(["imagem"], "mapa.png", { type: "image/png" });
  const nextFile = new File(["SKU"], "criterios.txt", { type: "text/plain" });
  const firstAttachment = { name: "a".repeat(32) + "-mapa.png", path: "/dados/pending/mapa.png", mime: firstFile.type };
  const nextAttachment = { name: "b".repeat(32) + "-criterios.txt", path: "/dados/assistant/criterios.txt", mime: nextFile.type };
  let finishUpload!: (value: Attachment) => void;
  const uploadPending = vi.spyOn(api, "uploadPendingAttachment").mockReturnValue(new Promise((resolve) => {
    finishUpload = resolve;
  }));
  const upload = vi.spyOn(api, "uploadAttachment").mockResolvedValue(nextAttachment);
  const submit = vi.spyOn(api, "submit").mockImplementation(async (spec) => (task = { ...task, prompt: spec.prompt }));
  const send = vi.spyOn(api, "sendMessage")
    .mockRejectedValueOnce(new Error("Não foi possível enviar"))
    .mockImplementation(async () => (task = { ...task, status: "queued", turns: 2 }));
  const create = vi.spyOn(api, "createPlannedWork");

  render(<QueryClientProvider client={client}>
    <PlannedWorkEditor projectId={project.id} items={[feature]} onSaved={() => {}} />
  </QueryClientProvider>);
  fireEvent.click(screen.getByRole("button", { name: "Novo item de trabalho" }));
  const dialog = within(await screen.findByRole("dialog", { name: "Novo item de trabalho" }));
  const questionName = "Mensagem para o assistente de planejamento";
  const sendName = "Enviar ao assistente";
  const question = await dialog.findByRole<HTMLTextAreaElement>("textbox", { name: questionName });
  const sendButton = dialog.getByRole<HTMLButtonElement>("button", { name: sendName });
  const attachButton = dialog.getByRole<HTMLButtonElement>("button", { name: "Anexar arquivo" });
  await waitFor(() => expect(attachButton.disabled).toBe(false));
  const labels = agent.snapshot().filter((entry) => !entry.offPage).map((entry) => entry.label);
  expect(labels).toEqual(expect.arrayContaining([questionName, sendName, "Anexar arquivo"]));
  fireEvent.input(question, { target: { value: "Como ler o mapa?" } });
  fireEvent.paste(question, { clipboardData: { files: [firstFile] } });
  expect(uploadPending).toHaveBeenCalledWith(firstFile);
  expect(dialog.getByRole("button", { name: "Tirar mapa.png" })).toBeTruthy();
  expect(sendButton.disabled).toBe(true);
  expect(submit).not.toHaveBeenCalled();
  await act(async () => finishUpload(firstAttachment));
  await waitFor(() => expect(sendButton.disabled).toBe(false));
  fireEvent.keyDown(question, { key: "Enter", shiftKey: true });
  expect(submit).not.toHaveBeenCalled();
  fireEvent.keyDown(question, { key: "Enter" });
  expect(await dialog.findByText("Como ler o mapa? [Imagem 1]")).toBeTruthy();
  expect(submit).toHaveBeenCalledWith(expect.objectContaining({
    autonomy: "read_only", attachments: [firstAttachment.name],
  }));
  const log = within(dialog.getByRole("log"));
  expect(await log.findByRole("img", { name: "mapa.png" })).toBeTruthy();
  expect(dialog.queryByRole("button", { name: "Tirar mapa.png" })).toBeNull();

  task = { ...task, status: "completed" };
  act(() => { client.setQueryData(keys.task(task.id), task); });
  fireEvent.keyDown(question, { key: "ArrowUp" });
  expect(question.value).toBe("Como ler o mapa?");
  fireEvent.keyDown(question, { key: "ArrowDown" });
  expect(question.value).toBe("");
  fireEvent.input(question, { target: { value: "E a lista de critérios?" } });
  fireEvent.drop(question, { dataTransfer: { types: ["Files"], files: [nextFile] } });
  expect(upload).toHaveBeenCalledWith(task.id, nextFile);
  await waitFor(() => expect(sendButton.disabled).toBe(false));
  fireEvent.click(sendButton);
  expect(await dialog.findByText("Não foi possível enviar")).toBeTruthy();
  expect(question.value).toBe("E a lista de critérios?");
  expect(dialog.getByRole("button", { name: "Tirar criterios.txt" })).toBeTruthy();
  expect(log.queryByText("E a lista de critérios?")).toBeNull();

  await waitFor(() => expect(sendButton.disabled).toBe(false));
  fireEvent.click(sendButton);
  expect(await log.findByText("E a lista de critérios?")).toBeTruthy();
  expect(await log.findByRole("link", { name: "Abrir criterios.txt" })).toBeTruthy();
  expect(send).toHaveBeenCalledTimes(2);
  expect(send).toHaveBeenNthCalledWith(1, task.id, expect.stringContaining("E a lista de critérios?"), { attachments: [nextAttachment.name] });
  expect(send).toHaveBeenNthCalledWith(2, task.id, expect.stringContaining("E a lista de critérios?"), { attachments: [nextAttachment.name] });
  expect(blob).toHaveBeenCalledWith(task.id, firstAttachment.name);
  expect(blob).toHaveBeenCalledWith(task.id, nextAttachment.name);
  expect(uploadPending).toHaveBeenCalledTimes(1);
  expect(upload).toHaveBeenCalledTimes(1);
  expect(submit).toHaveBeenCalledTimes(1);
  expect(create).not.toHaveBeenCalled();
});
